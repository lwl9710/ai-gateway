//! 数据访问：供应商列表、网关密钥校验、选取上游 provider+key。

use std::collections::BTreeMap;

use anyhow::Result;
use regex::Regex;
use sqlx::SqlitePool;

use crate::{crypto::Crypto, models::*};

/// 前端用：返回所有 provider（含各状态密钥数 + 最早冷却恢复时间）。
pub async fn list_providers(db: &SqlitePool) -> Result<Vec<ProviderDto>> {
    let now = epoch_secs();
    let dtos = sqlx::query_as::<_, ProviderDto>(
        "SELECT p.id, p.name, p.protocol, p.base_url, p.enabled, p.weight, p.timeout_ms,
                p.environment_id, f.name AS environment_name,
                SUM(CASE WHEN k.status='active'
                       OR (k.status='cooldown' AND (k.cooldown_until IS NULL OR k.cooldown_until <= ?))
                      THEN 1 ELSE 0 END) AS active_keys,
                SUM(CASE WHEN k.status='cooldown' AND k.cooldown_until > ? THEN 1 ELSE 0 END) AS cooldown_keys,
                SUM(CASE WHEN k.status='disabled' THEN 1 ELSE 0 END) AS disabled_keys,
                MIN(CASE WHEN k.status='cooldown' AND k.cooldown_until > ? THEN k.cooldown_until END) AS cooldown_until
         FROM providers p
         LEFT JOIN provider_keys k ON k.provider_id = p.id
         LEFT JOIN environments f ON f.id = p.environment_id
         GROUP BY p.id
         ORDER BY p.weight DESC, p.name",
    )
    .bind(now)
    .bind(now)
    .bind(now)
    .fetch_all(db)
    .await?;
    Ok(dtos)
}

/// 校验网关密钥（hash 比对），返回命中的网关密钥行（含 id）。
pub async fn verify_gateway_key(db: &SqlitePool, plain: &str) -> Result<Option<GatewayKeyRow>> {
    let hash = gateway_core::hash_gateway_key(plain);
    let row = sqlx::query_as::<_, GatewayKeyRow>(
        "SELECT * FROM gateway_keys WHERE key_hash = ? AND enabled = 1",
    )
    .bind(hash)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// 模型别名是否已配置（存在启用的路由规则）。用于请求入口的模型校验。
pub async fn model_is_configured(db: &SqlitePool, alias: &str) -> Result<bool> {
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM route_rules WHERE alias = ? AND enabled = 1 LIMIT 1")
            .bind(alias)
            .fetch_optional(db)
            .await?;
    Ok(row.is_some())
}

/// 解析模型别名 → 有序候选 (provider, 上游模型)。
/// 无匹配规则时回退到「首个启用 provider + 原模型」。
/// 解析候选 + 该请求命中的路由策略。
///
/// 返回 `(候选列表, 策略)`：策略 `Some(...)` 表示命中启用规则（weighted/round-robin/
/// least-used/fallback），`None` 表示无规则回退首个 provider。
/// - weighted：core 加权随机不放回排序（首候选按权重比例随机）。
/// - round-robin：position 升序基序列（起点轮转由 server.rs 内存计数器完成）。
/// - least-used：按 `usage_records` 各候选 (provider_id, model) 累计成功调用数升序。
/// - fallback/未知：position 升序。
///
/// 无匹配规则时回退到「首个启用 provider + 原模型」，策略返回 None。
pub async fn resolve_candidates(
    db: &SqlitePool,
    requested_model: &str,
) -> Result<(Vec<(ProviderRow, String)>, Option<String>)> {
    use gateway_core::{order_targets, RouteTargetRef};

    // 1) 匹配路由规则
    let rule = sqlx::query_as::<_, RouteRuleRow>(
        "SELECT * FROM route_rules WHERE alias = ? AND enabled = 1 LIMIT 1",
    )
    .bind(requested_model)
    .fetch_optional(db)
    .await?;
    if let Some(rule) = rule {
        let rows = sqlx::query_as::<_, RouteTargetRow>(
            "SELECT provider_id, model, weight, position FROM route_targets WHERE rule_id = ?",
        )
        .bind(&rule.id)
        .fetch_all(db)
        .await?;
        let refs: Vec<RouteTargetRef> = rows
            .into_iter()
            .map(|r| RouteTargetRef {
                provider_id: r.provider_id,
                model: r.model,
                weight: r.weight,
                position: r.position,
            })
            .collect();
        // 命中规则即视为「已配置」：候选为空（provider 全被禁用/删除）时
        // 不回退到首个 provider，否则会把别名当真实模型名发给无关上游（静默误路由）。
        // 上层据空结果返回 no_provider / 503。
        let ordered = if rule.strategy == "least-used" {
            least_used_order(db, &refs).await?.into_iter().map(|i| refs[i].clone()).collect()
        } else {
            order_targets(&rule.strategy, refs)
        };
        let mut out = Vec::new();
        for t in ordered {
            if let Some(p) =
                sqlx::query_as::<_, ProviderRow>("SELECT * FROM providers WHERE id = ? AND enabled = 1")
                    .bind(&t.provider_id)
                    .fetch_optional(db)
                    .await?
            {
                out.push((p, t.model));
            }
        }
        return Ok((out, Some(rule.strategy)));
    }

    // 2) 无规则：首个启用 provider，模型原样
    if let Some(p) =
        sqlx::query_as::<_, ProviderRow>("SELECT * FROM providers WHERE enabled = 1 ORDER BY weight DESC LIMIT 1")
            .fetch_optional(db)
            .await?
    {
        return Ok((vec![(p, requested_model.to_string())], None));
    }
    Ok((vec![], None))
}

/// least-used 策略：按各候选 (provider_id, model) 在 usage_records 的累计成功调用数
/// 升序得到原 refs 的索引排列；并列按 position 升序兜底。无记录者记 0（最优先）。
/// 仅统计成功调用（success=1），避免瞬时失败把候选 indefinitely 顶到末尾。
async fn least_used_order(db: &SqlitePool, refs: &[gateway_core::RouteTargetRef]) -> Result<Vec<usize>> {
    let mut counted: Vec<(usize, i64, i64)> = Vec::with_capacity(refs.len()); // (原索引, 成功调用数, position)
    for (i, t) in refs.iter().enumerate() {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) AS n FROM usage_records WHERE provider_id = ? AND model = ? AND success = 1",
        )
        .bind(&t.provider_id)
        .bind(&t.model)
        .fetch_one(db)
        .await?;
        counted.push((i, n, t.position));
    }
    counted.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
    Ok(counted.into_iter().map(|(i, _, _)| i).collect())
}

/// 列出网关对外暴露的模型：即启用的路由别名。
/// `owned_by` 取每个别名按其策略排序后的首个启用 target 的 provider 名，
/// 与 `resolve_candidates` 的故障转移「首选」候选一致：
/// weighted 取 weight 最大者、其余取 position 最小者（确定性，避免随机排序导致
/// /v1/models 的 owned_by 抖动）。
pub async fn list_models(db: &SqlitePool) -> Result<Vec<ModelEntryRow>> {
    use gateway_core::{primary_target_index, RouteTargetRef};

    // (alias, rule_id, strategy, created_at)，按 alias 升序输出
    let rules: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT alias, id, strategy, created_at FROM route_rules WHERE enabled = 1 ORDER BY alias",
    )
    .fetch_all(db)
    .await?;

    let mut out = Vec::with_capacity(rules.len());
    for (alias, rule_id, strategy, created) in rules {
        let rows = sqlx::query_as::<_, RouteTargetRow>(
            "SELECT provider_id, model, weight, position FROM route_targets WHERE rule_id = ?",
        )
        .bind(&rule_id)
        .fetch_all(db)
        .await?;
        let refs: Vec<RouteTargetRef> = rows
            .iter()
            .map(|r| RouteTargetRef {
                provider_id: r.provider_id.clone(),
                model: r.model.clone(),
                weight: r.weight,
                position: r.position,
            })
            .collect();
        // 首选 target 的 provider（确定性）：owned_by 展示尽量稳定，
        // 故不参与加权随机；跳过被禁用/删除的 provider，与 resolve_candidates 的 enabled 过滤一致。
        let mut owned_by: Option<String> = None;
        if let Some(idx) = primary_target_index(&strategy, &refs) {
            // 首选可能被禁用，往下按 position 顺序兜底找首个启用的 provider。
            // 简单起见：把首选放到队首，再顺序取首个启用 provider。
            let mut order: Vec<usize> = (0..refs.len()).collect();
            order.swap(0, idx);
            for i in order {
                if let Some((name,)) = sqlx::query_as::<_, (String,)>(
                    "SELECT name FROM providers WHERE id = ? AND enabled = 1",
                )
                .bind(&refs[i].provider_id)
                .fetch_optional(db)
                .await?
                {
                    owned_by = Some(name);
                    break;
                }
            }
        }
        out.push(ModelEntryRow { id: alias, created, owned_by });
    }
    Ok(out)
}

/// 取该 provider 的一个可用密钥：优先 active，其次已过冷却期的 cooldown（自动恢复）。
pub async fn pick_key_for_provider(db: &SqlitePool, provider_id: &str) -> Result<Option<ProviderKeyRow>> {
    let now = epoch_secs();
    let row = sqlx::query_as::<_, ProviderKeyRow>(
        "SELECT * FROM provider_keys
         WHERE provider_id = ?
           AND (status = 'active' OR (status = 'cooldown' AND (cooldown_until IS NULL OR cooldown_until <= ?)))
         ORDER BY CASE WHEN status = 'active' THEN 0 ELSE 1 END
         LIMIT 1",
    )
    .bind(provider_id)
    .bind(now)
    .fetch_optional(db)
    .await?;

    // 自动恢复：选中已过冷却期的 cooldown 密钥时回写为 active，
    // 否则 status 会永远停在 cooldown，UI 持续显示"冷却中"（即便功能上早已可用）。
    if let Some(k) = &row {
        if k.status == "cooldown" {
            let _ = sqlx::query(
                "UPDATE provider_keys SET status = 'active', cooldown_until = NULL WHERE id = ?",
            )
            .bind(&k.id)
            .execute(db)
            .await;
        }
    }

    Ok(row)
}

/// 标记密钥冷却（429 / 5xx / 超时）。`until_secs` 为绝对 Unix 时间戳（秒）。
pub async fn mark_key_cooldown(db: &SqlitePool, key_id: &str, until_secs: i64) -> Result<()> {
    sqlx::query("UPDATE provider_keys SET status = 'cooldown', cooldown_until = ? WHERE id = ?")
        .bind(until_secs)
        .bind(key_id)
        .execute(db)
        .await?;
    Ok(())
}

/// 手动禁用密钥（前端主动标记，不参与转发）。
pub async fn mark_key_disabled(db: &SqlitePool, key_id: &str) -> Result<()> {
    sqlx::query("UPDATE provider_keys SET status = 'disabled' WHERE id = ?")
        .bind(key_id)
        .execute(db)
        .await?;
    Ok(())
}

/// 手动启用密钥（从 disabled 恢复为 active）。
pub async fn mark_key_active(db: &SqlitePool, key_id: &str) -> Result<()> {
    sqlx::query("UPDATE provider_keys SET status = 'active', cooldown_until = NULL WHERE id = ?")
        .bind(key_id)
        .execute(db)
        .await?;
    Ok(())
}

/// 手动重置：把指定 provider 的冷却密钥恢复为 active（不必等冷却到期）。
pub async fn reactivate_provider_keys(db: &SqlitePool, provider_id: &str) -> Result<()> {
    sqlx::query(
        "UPDATE provider_keys SET status = 'active', cooldown_until = NULL WHERE provider_id = ? AND status = 'cooldown'",
    )
    .bind(provider_id)
    .execute(db)
    .await?;
    Ok(())
}

// ===== 用量 / 费用 =====

fn epoch_secs() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn epoch_nanos() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// usage_records 主键：毫秒时间戳 + 16 位十六进制随机后缀。
/// 纯纳秒在多线程并发下可能撞车（PK 冲突导致 INSERT 失败丢一条），随机后缀消除该可能。
fn record_id() -> String {
    use rand::Rng;
    let ms = epoch_nanos() as i64 / 1_000_000;
    let suffix: u64 = rand::thread_rng().gen();
    format!("u-{ms:x}-{suffix:016x}")
}

/// 查询单价（每 1K token），无则 None。
pub async fn get_pricing(db: &SqlitePool, model: &str) -> Result<Option<gateway_core::Pricing>> {
    let row = sqlx::query_as::<_, ModelPricingRow>(
        "SELECT model, input_per_1k, output_per_1k, cache_creation_input_per_1k, cache_read_input_per_1k
         FROM model_pricing WHERE model = ?",
    )
    .bind(model)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| gateway_core::Pricing {
        input_per_1k: r.input_per_1k,
        output_per_1k: r.output_per_1k,
        cache_creation_input_per_1k: r.cache_creation_input_per_1k,
        cache_read_input_per_1k: r.cache_read_input_per_1k,
    }))
}

/// 记录一次请求用量。id 带随机后缀防并发撞车，ts 由调用方传入（请求到达时刻）。
pub async fn record_usage(db: &SqlitePool, rec: &UsageRecord) -> Result<()> {
    sqlx::query(
        "INSERT INTO usage_records
         (id,ts,gateway_key_id,provider_id,provider_name,provider_protocol,model,protocol,
          prompt_tokens,completion_tokens,cache_creation_tokens,cache_read_tokens,
          cost_usd,latency_ms,status,success,stream,error)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(record_id())
    .bind(rec.ts)
    .bind(&rec.gateway_key_id)
    .bind(&rec.provider_id)
    .bind(&rec.provider_name)
    .bind(&rec.provider_protocol)
    .bind(&rec.model)
    .bind(&rec.protocol)
    .bind(rec.prompt_tokens as i64)
    .bind(rec.completion_tokens as i64)
    .bind(rec.cache_creation_tokens as i64)
    .bind(rec.cache_read_tokens as i64)
    .bind(rec.cost_usd)
    .bind(rec.latency_ms)
    .bind(rec.status)
    .bind(rec.success as i64)
    .bind(rec.stream as i64)
    .bind(&rec.error)
    .execute(db)
    .await?;
    Ok(())
}

/// 今日用量汇总。
pub async fn usage_totals(db: &SqlitePool) -> Result<UsageTotals> {
    let now = epoch_secs();
    let start = now - (now % 86400);
    let tot = sqlx::query_as::<_, UsageTotals>(
        "SELECT COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(prompt_tokens), 0) AS prompt_tokens,
                COALESCE(SUM(completion_tokens), 0) AS completion_tokens,
                COALESCE(SUM(cache_creation_tokens), 0) AS cache_creation_tokens,
                COALESCE(SUM(cache_read_tokens), 0) AS cache_read_tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd,
                COALESCE(SUM(success), 0) AS success_count
         FROM usage_records WHERE ts >= ?",
    )
    .bind(start)
    .fetch_one(db)
    .await?;
    Ok(tot)
}

/// 近 `days` 天每日用量（趋势图）。
pub async fn usage_daily(db: &SqlitePool, days: i64) -> Result<Vec<UsageDailyPoint>> {
    let now = epoch_secs();
    let start = now - days * 86400;
    let rows = sqlx::query_as::<_, UsageDailyPoint>(
        "SELECT strftime('%m-%d', ts, 'unixepoch') AS day,
                COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records WHERE ts >= ?
         GROUP BY day ORDER BY day",
    )
    .bind(start)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

// ===== 设置 / 网关密钥 / 路由 / 日志 / 细分 =====

pub async fn get_settings(db: &SqlitePool) -> Result<SettingsRow> {
    Ok(sqlx::query_as::<_, SettingsRow>(
        "SELECT listen_host, port, log_body, log_retention_days, key_cooldown_enabled, log_to_file, retry_max, retry_base_ms, health_check_interval_secs FROM settings WHERE id = 1",
    )
    .fetch_one(db)
    .await?)
}

/// 系统设置字段较多且一一对应 settings 列，集中签名清晰胜于包一层 struct。
/// 透传 Tauri 命令同形签名（见 lib.rs::update_settings），二者保持一致。
#[allow(clippy::too_many_arguments)]
pub async fn update_settings(
    db: &SqlitePool,
    host: &str,
    port: i64,
    log_body: bool,
    retention: i64,
    cooldown: bool,
    log_to_file: bool,
    retry_max: i64,
    retry_base_ms: i64,
    health_check_interval_secs: i64,
) -> Result<()> {
    sqlx::query("UPDATE settings SET listen_host=?, port=?, log_body=?, log_retention_days=?, key_cooldown_enabled=?, log_to_file=?, retry_max=?, retry_base_ms=?, health_check_interval_secs=? WHERE id=1")
        .bind(host)
        .bind(port)
        .bind(log_body)
        .bind(retention)
        .bind(cooldown)
        .bind(log_to_file)
        .bind(retry_max)
        .bind(retry_base_ms)
        .bind(health_check_interval_secs)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn list_gateway_keys(db: &SqlitePool) -> Result<Vec<GatewayKeyDto>> {
    Ok(sqlx::query_as::<_, GatewayKeyDto>(
        "SELECT g.id, g.name, g.prefix, g.enabled, g.created_at,
                COUNT(u.id) AS requests,
                COALESCE(SUM(u.prompt_tokens + u.completion_tokens + u.cache_creation_tokens + u.cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(u.prompt_tokens), 0) AS prompt_tokens,
                COALESCE(SUM(u.completion_tokens), 0) AS completion_tokens,
                COALESCE(SUM(u.cache_creation_tokens), 0) AS cache_creation_tokens,
                COALESCE(SUM(u.cache_read_tokens), 0) AS cache_read_tokens,
                COALESCE(SUM(u.cost_usd), 0.0) AS cost_usd
         FROM gateway_keys g LEFT JOIN usage_records u ON u.gateway_key_id = g.id
         GROUP BY g.id ORDER BY g.created_at DESC",
    )
    .fetch_all(db)
    .await?)
}

pub async fn create_gateway_key(db: &SqlitePool, name: &str) -> Result<String> {
    use rand::Rng;
    let token: String = (0..24)
        .map(|_| {
            let c = rand::thread_rng().gen_range(0..36u8);
            if c < 10 { (b'0' + c) as char } else { (b'a' + c - 10) as char }
        })
        .collect();
    let key = format!("gw-{token}");
    let hash = gateway_core::hash_gateway_key(&key);
    let prefix: String = key.chars().take(7).collect();
    let id = format!("gk-{}", epoch_nanos());
    sqlx::query(
        "INSERT INTO gateway_keys (id,name,key_hash,prefix,enabled,created_at) VALUES (?,?,?,?,1,?)",
    )
    .bind(&id)
    .bind(name)
    .bind(&hash)
    .bind(&prefix)
    .bind(epoch_secs())
    .execute(db)
    .await?;
    Ok(key)
}

pub async fn set_gateway_key_enabled(db: &SqlitePool, id: &str, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE gateway_keys SET enabled=? WHERE id=?")
        .bind(enabled)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn delete_gateway_key(db: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM gateway_keys WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// 列出某 provider 的全部密钥（元数据 + 掩码预览，不含完整明文）。
pub async fn list_provider_keys(
    db: &SqlitePool,
    crypto: &Crypto,
    provider_id: &str,
) -> Result<Vec<ProviderKeyDto>> {
    let rows = sqlx::query_as::<_, ProviderKeyRow>(
        "SELECT * FROM provider_keys WHERE provider_id = ? ORDER BY created_at",
    )
    .bind(provider_id)
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for k in rows {
        let masked = crypto
            .decrypt(&k.secret_cipher, &k.secret_nonce)
            .ok()
            .and_then(|b| mask_secret(&String::from_utf8_lossy(&b)));
        out.push(ProviderKeyDto {
            id: k.id,
            label: k.label,
            status: k.status,
            usage_count: k.usage_count,
            created_at: k.created_at,
            cooldown_until: k.cooldown_until,
            masked,
        });
    }
    Ok(out)
}

/// 密钥掩码：保留前 7 + 后 4，便于区分多把密钥，且不足以还原密钥。
fn mask_secret(s: &str) -> Option<String> {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if n == 0 {
        return None;
    }
    if n <= 8 {
        let head: String = chars.iter().take(n.min(3)).collect();
        let stars = "*".repeat(n.saturating_sub(n.min(3)));
        Some(format!("{head}{stars}"))
    } else {
        let head: String = chars.iter().take(7).collect();
        let tail: String = chars.iter().skip(n.saturating_sub(4)).collect();
        Some(format!("{head}…{tail}"))
    }
}

/// 新增一把密钥（唯一 id + 自定义 label，加密入库）。返回新 id。
pub async fn add_provider_key(
    db: &SqlitePool,
    crypto: &Crypto,
    provider_id: &str,
    label: &str,
    plaintext: &str,
) -> Result<String> {
    let (cipher, nonce) = crypto.encrypt(plaintext.as_bytes())?;
    let id = format!("pk-{}", epoch_nanos());
    let label = label.trim();
    let label = if label.is_empty() { "默认" } else { label };
    sqlx::query(
        "INSERT INTO provider_keys (id,provider_id,label,secret_cipher,secret_nonce,status,usage_count,created_at)
         VALUES (?, ?, ?, ?, ?, 'active', 0, ?)",
    )
    .bind(&id)
    .bind(provider_id)
    .bind(label)
    .bind(&cipher)
    .bind(&nonce)
    .bind(epoch_secs())
    .execute(db)
    .await?;
    Ok(id)
}

/// 删除指定密钥。
pub async fn delete_provider_key(db: &SqlitePool, key_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM provider_keys WHERE id = ?")
        .bind(key_id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn list_routes(db: &SqlitePool) -> Result<Vec<RouteRuleDto>> {
    let rules = sqlx::query_as::<_, RouteRuleRow>("SELECT * FROM route_rules ORDER BY alias")
        .fetch_all(db)
        .await?;
    let mut out = Vec::new();
    for r in rules {
        let rows = sqlx::query_as::<_, (String, String, i64, i64)>(
            "SELECT provider_id, model, weight, position FROM route_targets WHERE rule_id=? ORDER BY position",
        )
        .bind(&r.id)
        .fetch_all(db)
        .await?;
        let mut targets = Vec::new();
        for (pid, model, w, pos) in rows {
            let pname = sqlx::query_as::<_, (String,)>("SELECT name FROM providers WHERE id=?")
                .bind(&pid)
                .fetch_optional(db)
                .await?
                .map(|x| x.0)
                .unwrap_or_default();
            targets.push(RouteTargetDto {
                provider_id: pid,
                provider_name: pname,
                model,
                weight: w,
                position: pos,
            });
        }
        out.push(RouteRuleDto {
            id: r.id,
            alias: r.alias,
            strategy: r.strategy,
            enabled: r.enabled,
            targets,
        });
    }
    Ok(out)
}

/// 给日志分页查询追加筛选条件（protocol / success / search）。
fn push_log_filters(qb: &mut sqlx::QueryBuilder<'_, sqlx::Sqlite>, q: &ListLogsQuery) {
    if let Some(p) = &q.protocol {
        qb.push(" AND protocol = ").push_bind(p.clone());
    }
    if let Some(s) = q.success {
        qb.push(" AND success = ").push_bind(s as i64);
    }
    if let Some(s) = &q.search {
        let like = format!("%{s}%");
        qb.push(" AND (model LIKE ")
            .push_bind(like.clone())
            .push(" OR provider_name LIKE ")
            .push_bind(like)
            .push(")");
    }
}

/// 分页查询请求日志（含筛选与总数）。
pub async fn list_logs_paged(db: &SqlitePool, q: &ListLogsQuery) -> Result<LogPage> {
    let page = q.page.max(1);
    let page_size = q.page_size.clamp(1, 500);
    let offset = (page - 1) * page_size;

    let mut cqb =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COUNT(*) FROM usage_records WHERE 1=1");
    push_log_filters(&mut cqb, q);
    let (total,): (i64,) = cqb.build_query_as::<(i64,)>().fetch_one(db).await?;

    let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT id, ts, gateway_key_id, provider_name, provider_protocol, model, protocol,
                prompt_tokens, completion_tokens, cache_creation_tokens, cache_read_tokens,
                cost_usd, latency_ms, status, success, stream, error
         FROM usage_records WHERE 1=1",
    );
    push_log_filters(&mut qb, q);
    qb.push(" ORDER BY ts DESC, id DESC LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind(offset);
    let list: Vec<LogRow> = qb.build_query_as::<LogRow>().fetch_all(db).await?;

    Ok(LogPage { list, total, page, page_size })
}

/// 递增某把上游密钥的使用次数（请求成功完成时调用）。
pub async fn incr_key_usage(db: &SqlitePool, key_id: &str) -> Result<()> {
    sqlx::query("UPDATE provider_keys SET usage_count = usage_count + 1 WHERE id = ?")
        .bind(key_id)
        .execute(db)
        .await?;
    Ok(())
}

/// 清空全部请求日志。
pub async fn clear_logs(db: &SqlitePool) -> Result<()> {
    sqlx::query("DELETE FROM usage_records").execute(db).await?;
    Ok(())
}

/// 压缩数据库（VACUUM），回收已删除记录占用的空间。VACUUM 不能在事务中执行。
pub async fn vacuum_db(db: &SqlitePool) -> Result<()> {
    sqlx::query("VACUUM").execute(db).await?;
    Ok(())
}

/// 重置业务数据：清空供应商/密钥/路由/网关密钥/用量/单价。
/// 保留网络设置(settings)与主密钥文件(master.key)，避免重置后端口丢失连不上。
pub async fn reset_all_data(db: &SqlitePool) -> Result<()> {
    let mut tx = db.begin().await?;
    for t in ["providers", "provider_keys", "route_rules", "route_targets", "gateway_keys", "usage_records", "model_pricing", "oc_accounts", "environments"] {
        sqlx::query(&format!("DELETE FROM {t}")).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 按设置里的保留天数清理过期日志，返回删除行数。
pub async fn clear_expired_logs(db: &SqlitePool) -> Result<u64> {
    let s = get_settings(db).await?;
    let cutoff = epoch_secs() - s.log_retention_days * 86400;
    let r = sqlx::query("DELETE FROM usage_records WHERE ts < ?")
        .bind(cutoff)
        .execute(db)
        .await?;
    Ok(r.rows_affected())
}

pub async fn usage_by_model(db: &SqlitePool) -> Result<Vec<BreakdownRow>> {
    Ok(sqlx::query_as::<_, BreakdownRow>(
        "SELECT COALESCE(model,'?') AS label, COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records GROUP BY model ORDER BY requests DESC",
    )
    .fetch_all(db)
    .await?)
}

pub async fn usage_by_provider(db: &SqlitePool) -> Result<Vec<BreakdownRow>> {
    Ok(sqlx::query_as::<_, BreakdownRow>(
        "SELECT COALESCE(provider_name,'?') AS label, COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records GROUP BY provider_name ORDER BY requests DESC",
    )
    .fetch_all(db)
    .await?)
}

// ===== 配置导入/导出（不含密钥）=====

pub async fn export_config(db: &SqlitePool) -> Result<ConfigSnapshot> {
    let providers = sqlx::query_as::<_, ProviderExport>(
        "SELECT id, name, protocol, base_url, enabled, weight, timeout_ms, environment_id FROM providers ORDER BY weight DESC",
    )
    .fetch_all(db)
    .await?;
    let routes = list_routes(db).await?;
    let settings = get_settings(db).await?;
    let pricing = sqlx::query_as::<_, ModelPricingRow>(
        "SELECT model, input_per_1k, output_per_1k, cache_creation_input_per_1k, cache_read_input_per_1k
         FROM model_pricing ORDER BY model",
    )
    .fetch_all(db)
    .await?;
    let oc_accounts = sqlx::query_as::<_, OcAccountExport>(
        "SELECT label, workspace_id, is_default FROM oc_accounts ORDER BY is_default DESC, label",
    )
    .fetch_all(db)
    .await?;
    // 环境导出：headers 反序列化为 map 形态（快照里可读性更好）
    let environments = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id, name, headers FROM environments ORDER BY name",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(id, name, headers)| EnvironmentExport {
        id,
        name,
        headers: serde_json::from_str(&headers).unwrap_or_default(),
    })
    .collect();
    Ok(ConfigSnapshot { version: 1, providers, routes, settings, pricing, oc_accounts, environments })
}

pub async fn import_config(db: &SqlitePool, crypto: &Crypto, snap: &ConfigSnapshot) -> Result<()> {
    let now = epoch_secs();
    // 先导环境再导 providers：providers.environment_id 引用先落库才不悬空
    for f in &snap.environments {
        let headers_json = serde_json::to_string(&f.headers)?;
        sqlx::query(
            "INSERT INTO environments (id,name,headers,created_at) VALUES (?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name,headers=excluded.headers",
        )
        .bind(&f.id)
        .bind(&f.name)
        .bind(&headers_json)
        .bind(now)
        .execute(db)
        .await?;
    }
    for p in &snap.providers {
        sqlx::query(
            "INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,environment_id,created_at)
             VALUES (?,?,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name,protocol=excluded.protocol,
             base_url=excluded.base_url,enabled=excluded.enabled,weight=excluded.weight,timeout_ms=excluded.timeout_ms,environment_id=excluded.environment_id",
        )
        .bind(&p.id)
        .bind(&p.name)
        .bind(&p.protocol)
        .bind(&p.base_url)
        .bind(p.enabled)
        .bind(p.weight)
        .bind(p.timeout_ms)
        .bind(&p.environment_id)
        .bind(now)
        .execute(db)
        .await?;
    }
    sqlx::query("DELETE FROM route_targets").execute(db).await?;
    sqlx::query("DELETE FROM route_rules").execute(db).await?;
    for r in &snap.routes {
        let rid = if r.id.is_empty() { format!("r-{}", epoch_nanos()) } else { r.id.clone() };
        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES (?,?,?,?,?)")
            .bind(&rid)
            .bind(&r.alias)
            .bind(&r.strategy)
            .bind(r.enabled)
            .bind(now)
            .execute(db)
            .await?;
        for t in &r.targets {
            sqlx::query(
                "INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES (?,?,?,?,?,?,?)",
            )
            .bind(format!("rt-{}", epoch_nanos()))
            .bind(&rid)
            .bind(&t.provider_id)
            .bind(&t.model)
            .bind(t.weight)
            .bind(t.position)
            .bind(now)
            .execute(db)
            .await?;
        }
    }
    update_settings(
        db,
        &snap.settings.listen_host,
        snap.settings.port,
        snap.settings.log_body,
        snap.settings.log_retention_days,
        snap.settings.key_cooldown_enabled,
        snap.settings.log_to_file,
        snap.settings.retry_max,
        snap.settings.retry_base_ms,
        snap.settings.health_check_interval_secs,
    )
    .await?;
    for p in &snap.pricing {
        sqlx::query(
            "INSERT INTO model_pricing (id,model,input_per_1k,output_per_1k,cache_creation_input_per_1k,cache_read_input_per_1k,currency,updated_at)
             VALUES (?, ?, ?, ?, ?, ?, 'USD', ?)
             ON CONFLICT(model) DO UPDATE SET input_per_1k=excluded.input_per_1k, output_per_1k=excluded.output_per_1k,
             cache_creation_input_per_1k=excluded.cache_creation_input_per_1k, cache_read_input_per_1k=excluded.cache_read_input_per_1k",
        )
        .bind(format!("mp-{}", p.model))
        .bind(&p.model)
        .bind(p.input_per_1k)
        .bind(p.output_per_1k)
        .bind(p.cache_creation_input_per_1k)
        .bind(p.cache_read_input_per_1k)
        .bind(now)
        .execute(db)
        .await?;
    }
    // 订阅账号导入：仅元数据（label/workspace_id/is_default），auth_cookie 已剥离，
    // 用空串加密占位，导入后需在页面补凭据。默认账号唯一由 set_default_oc_account 保障。
    for acc in &snap.oc_accounts {
        let id = format!("oc-{}", epoch_nanos());
        let (cipher, nonce) = crypto.encrypt(b"")?;
        sqlx::query(
            "INSERT OR IGNORE INTO oc_accounts
             (id,label,auth_cookie_cipher,auth_cookie_nonce,workspace_id,is_default,created_at,updated_at)
             VALUES (?,?,?,?,?,?,?,?)",
        )
        .bind(&id)
        .bind(&acc.label)
        .bind(&cipher)
        .bind(&nonce)
        .bind(&acc.workspace_id)
        .bind(false) // 默认标记稍后统一处理，避免唯一索引冲突
        .bind(now)
        .bind(now)
        .execute(db)
        .await?;
    }
    // 导出的默认账号若有多个，仅保留第一个设默认（避免唯一索引报错）
    if let Some(default) = snap.oc_accounts.iter().find(|a| a.is_default) {
        let target: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM oc_accounts WHERE label = ? AND workspace_id = ? ORDER BY created_at LIMIT 1",
        )
        .bind(&default.label)
        .bind(&default.workspace_id)
        .fetch_optional(db)
        .await?;
        if let Some((id,)) = target {
            let _ = set_default_oc_account_inner(db, &id).await;
        }
    }
    Ok(())
}

// ===== 供应商 CRUD =====

pub async fn create_provider(db: &SqlitePool, name: &str, protocol: &str, base_url: &str, environment_id: Option<&str>) -> Result<String> {
    let id = format!("p-{}", epoch_nanos());
    sqlx::query(
        "INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,environment_id,created_at)
         VALUES (?,?,?,?,1,1,0,?,?)",
    )
    .bind(&id)
    .bind(name)
    .bind(protocol)
    .bind(base_url)
    .bind(environment_id)
    .bind(epoch_secs())
    .execute(db)
    .await?;
    Ok(id)
}

pub async fn update_provider(
    db: &SqlitePool,
    id: &str,
    name: &str,
    protocol: &str,
    base_url: &str,
    weight: i64,
    timeout_ms: i64,
    environment_id: Option<&str>,
) -> Result<()> {
    // environment_id 为 None 时置 NULL = 清除环境绑定
    sqlx::query(
        "UPDATE providers SET name=?, protocol=?, base_url=?, weight=?, timeout_ms=?, environment_id=? WHERE id=?",
    )
    .bind(name)
    .bind(protocol)
    .bind(base_url)
    .bind(weight)
    .bind(timeout_ms)
    .bind(environment_id)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn set_provider_enabled(db: &SqlitePool, id: &str, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE providers SET enabled=? WHERE id=?")
        .bind(enabled)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn delete_provider(db: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM providers WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

// ===== 环境管理 =====

/// 前端用：所有环境（含被多少供应商引用）。
pub async fn list_environments(db: &SqlitePool) -> Result<Vec<EnvironmentDto>> {
    let rows = sqlx::query_as::<_, (String, String, String, i64, i64)>(
        "SELECT f.id, f.name, f.headers, f.created_at,
                (SELECT COUNT(*) FROM providers p WHERE p.environment_id = f.id) AS usage_count
         FROM environments f ORDER BY f.name",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, headers, created_at, usage_count)| EnvironmentDto {
            id,
            name,
            // DB 中 headers 为 JSON 对象字符串；异常时回退空 map（不应发生）
            headers: serde_json::from_str(&headers).unwrap_or_default(),
            created_at,
            usage_count,
        })
        .collect())
}

/// 按 id 取环境行（网关按候选 provider 加载；id 为 None 直接返回 None 短路）。
pub async fn get_environment(db: &SqlitePool, id: Option<&str>) -> Result<Option<EnvironmentRow>> {
    let Some(id) = id else { return Ok(None) };
    let row = sqlx::query_as::<_, EnvironmentRow>(
        "SELECT id, name, headers, created_at FROM environments WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn create_environment(
    db: &SqlitePool,
    name: &str,
    headers: &BTreeMap<String, String>,
) -> Result<String> {
    let id = format!("env-{}", epoch_nanos());
    let headers_json = serde_json::to_string(headers)?;
    sqlx::query(
        "INSERT INTO environments (id,name,headers,created_at) VALUES (?,?,?,?)",
    )
    .bind(&id)
    .bind(name)
    .bind(&headers_json)
    .bind(epoch_secs())
    .execute(db)
    .await?;
    Ok(id)
}

pub async fn update_environment(
    db: &SqlitePool,
    id: &str,
    name: &str,
    headers: &BTreeMap<String, String>,
) -> Result<()> {
    let headers_json = serde_json::to_string(headers)?;
    sqlx::query("UPDATE environments SET name=?, headers=? WHERE id=?")
        .bind(name)
        .bind(&headers_json)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// 删除环境：事务内先清空引用该环境的 providers.environment_id，再删行。
/// 无 FK 机制（providers 侧可自由删除），手动清引用保证不悬空。
pub async fn delete_environment(db: &SqlitePool, id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE providers SET environment_id=NULL WHERE environment_id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM environments WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

// ===== 路由 CRUD =====

pub async fn create_route(
    db: &SqlitePool,
    alias: &str,
    strategy: &str,
    targets: &[(String, String, i64)],
) -> Result<String> {
    let id = format!("r-{}", epoch_nanos());
    let now = epoch_secs();
    sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES (?,?,?,1,?)")
        .bind(&id)
        .bind(alias)
        .bind(strategy)
        .bind(now)
        .execute(db)
        .await?;
    for (i, (pid, model, weight)) in targets.iter().enumerate() {
        sqlx::query(
            "INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES (?,?,?,?,?,?,?)",
        )
        .bind(format!("rt-{}", epoch_nanos()))
        .bind(&id)
        .bind(pid)
        .bind(model)
        .bind(weight)
        .bind(i as i64)
        .bind(now)
        .execute(db)
        .await?;
    }
    Ok(id)
}

pub async fn update_route(
    db: &SqlitePool,
    id: &str,
    alias: &str,
    strategy: &str,
    enabled: bool,
    targets: &[(String, String, i64)],
) -> Result<()> {
    let now = epoch_secs();
    sqlx::query("UPDATE route_rules SET alias=?, strategy=?, enabled=? WHERE id=?")
        .bind(alias)
        .bind(strategy)
        .bind(enabled)
        .bind(id)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM route_targets WHERE rule_id=?")
        .bind(id)
        .execute(db)
        .await?;
    for (i, (pid, model, weight)) in targets.iter().enumerate() {
        sqlx::query(
            "INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES (?,?,?,?,?,?,?)",
        )
        .bind(format!("rt-{}", epoch_nanos()))
        .bind(id)
        .bind(pid)
        .bind(model)
        .bind(weight)
        .bind(i as i64)
        .bind(now)
        .execute(db)
        .await?;
    }
    Ok(())
}

pub async fn delete_route(db: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM route_targets WHERE rule_id=?")
        .bind(id)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM route_rules WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

// ===== OpenCode Go 订阅账号 CRUD（auth_cookie 加密落盘，同 provider_keys 范式）=====

/// workspace_id 校验（移植 example `_ACCOUNT_ID_RE`）：
/// 1-64 位，仅字母/数字/下划线/连字符，首位须字母/数字，大小写敏感。
fn valid_workspace_id(id: &str) -> bool {
    let re = Regex::new(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}").unwrap();
    re.is_match(id)
}

/// 列出全部账号（含掩码 cookie + 上次查询快照），供前端展示。
pub async fn list_oc_accounts(db: &SqlitePool, crypto: &Crypto) -> Result<Vec<OcAccountDto>> {
    let rows = sqlx::query_as::<_, OcAccountRow>(
        "SELECT id, label, auth_cookie_cipher, auth_cookie_nonce, workspace_id, is_default,
                created_at, updated_at, last_query_at, last_query_ok, last_error, last_data, last_groups
         FROM oc_accounts ORDER BY is_default DESC, created_at",
    )
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let masked = crypto
            .decrypt(&r.auth_cookie_cipher, &r.auth_cookie_nonce)
            .ok()
            .and_then(|b| mask_secret(&String::from_utf8_lossy(&b)));
        let last_groups = r
            .last_groups
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<OcUsageGroup>>(s).ok());
        out.push(OcAccountDto {
            id: r.id,
            label: r.label,
            workspace_id: r.workspace_id,
            is_default: r.is_default,
            created_at: r.created_at,
            updated_at: r.updated_at,
            last_query_at: r.last_query_at,
            last_query_ok: r.last_query_ok,
            last_error: r.last_error,
            last_data: r.last_data,
            last_groups,
            masked_cookie: masked,
        });
    }
    Ok(out)
}

/// 新增账号；is_default=true 时先清旧默认。返回新 id。
pub async fn add_oc_account(
    db: &SqlitePool,
    crypto: &Crypto,
    label: &str,
    auth_cookie: &str,
    workspace_id: &str,
    is_default: bool,
) -> Result<String> {
    if !valid_workspace_id(workspace_id) {
        return Err(anyhow::anyhow!(
            "workspace_id 非法：仅允许 1-64 位字母/数字/下划线/连字符，首位须为字母或数字"
        ));
    }
    let (cipher, nonce) = crypto.encrypt(auth_cookie.as_bytes())?;
    let id = format!("oc-{}", epoch_nanos());
    let now = epoch_secs();
    let label = label.trim();
    let label = if label.is_empty() { "默认" } else { label };

    let mut tx = db.begin().await?;
    if is_default {
        sqlx::query("UPDATE oc_accounts SET is_default = 0").execute(&mut *tx).await?;
    }
    sqlx::query(
        "INSERT INTO oc_accounts
         (id,label,auth_cookie_cipher,auth_cookie_nonce,workspace_id,is_default,created_at,updated_at)
         VALUES (?,?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(label)
    .bind(&cipher)
    .bind(&nonce)
    .bind(workspace_id)
    .bind(is_default)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// 编辑账号；auth_cookie=Some 时重新加密覆盖，None 时保留原密文。
pub async fn update_oc_account(
    db: &SqlitePool,
    crypto: &Crypto,
    id: &str,
    label: &str,
    auth_cookie: Option<&str>,
    workspace_id: &str,
    is_default: bool,
) -> Result<()> {
    if !valid_workspace_id(workspace_id) {
        return Err(anyhow::anyhow!(
            "workspace_id 非法：仅允许 1-64 位字母/数字/下划线/连字符，首位须为字母或数字"
        ));
    }
    let now = epoch_secs();
    let label = label.trim();
    let label = if label.is_empty() { "默认" } else { label };

    let mut tx = db.begin().await?;
    if is_default {
        sqlx::query("UPDATE oc_accounts SET is_default = 0 WHERE id <> ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    match auth_cookie {
        Some(cookie) => {
            let (cipher, nonce) = crypto.encrypt(cookie.as_bytes())?;
            sqlx::query(
                "UPDATE oc_accounts SET label=?, auth_cookie_cipher=?, auth_cookie_nonce=?,
                 workspace_id=?, is_default=?, updated_at=? WHERE id=?",
            )
            .bind(label)
            .bind(&cipher)
            .bind(&nonce)
            .bind(workspace_id)
            .bind(is_default)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query(
                "UPDATE oc_accounts SET label=?, workspace_id=?, is_default=?, updated_at=? WHERE id=?",
            )
            .bind(label)
            .bind(workspace_id)
            .bind(is_default)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub async fn delete_oc_account(db: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM oc_accounts WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// 设默认：事务内先全置 0 再置目标（受唯一索引约束时保证唯一）。
async fn set_default_oc_account_inner(db: &SqlitePool, id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE oc_accounts SET is_default = 0").execute(&mut *tx).await?;
    sqlx::query("UPDATE oc_accounts SET is_default = 1, updated_at = ? WHERE id = ?")
        .bind(epoch_secs())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn set_default_oc_account(db: &SqlitePool, id: &str) -> Result<()> {
    set_default_oc_account_inner(db, id).await
}

/// 取账号原始行（含密文），仅供 query_oc_usage 内部用。
pub async fn get_oc_account_row(db: &SqlitePool, id: &str) -> Result<Option<OcAccountRow>> {
    Ok(sqlx::query_as::<_, OcAccountRow>(
        "SELECT id, label, auth_cookie_cipher, auth_cookie_nonce, workspace_id, is_default,
                created_at, updated_at, last_query_at, last_query_ok, last_error, last_data, last_groups
         FROM oc_accounts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// 落库上次查询的结果快照。
pub async fn update_oc_last_query(
    db: &SqlitePool,
    id: &str,
    ok: bool,
    error: Option<&str>,
    data: Option<&str>,
    groups_json: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "UPDATE oc_accounts SET last_query_at = ?, last_query_ok = ?, last_error = ?,
         last_data = ?, last_groups = ? WHERE id = ?",
    )
    .bind(epoch_secs())
    .bind(ok)
    .bind(error)
    .bind(data)
    .bind(groups_json)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn create_and_verify_gateway_key() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE gateway_keys (id TEXT PRIMARY KEY, name TEXT NOT NULL, key_hash TEXT NOT NULL,
             prefix TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE usage_records (id TEXT PRIMARY KEY, gateway_key_id TEXT,
             prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
             cache_creation_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
             cost_usd REAL NOT NULL DEFAULT 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let key = create_gateway_key(&pool, "测试").await.unwrap();
        assert!(key.starts_with("gw-"));
        assert!(
            verify_gateway_key(&pool, &key).await.unwrap().is_some(),
            "新建的密钥必须能通过校验"
        );
        assert!(verify_gateway_key(&pool, "gw-wrong").await.unwrap().is_none());
        // 零用量密钥的 list_gateway_keys 不应因 cost_usd 类型崩溃
        let keys = list_gateway_keys(&pool).await.unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].cost_usd, 0.0);
    }

    #[tokio::test]
    async fn pick_key_recovers_expired_cooldown() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE provider_keys (id TEXT PRIMARY KEY, provider_id TEXT NOT NULL, label TEXT NOT NULL,
             secret_cipher BLOB NOT NULL, secret_nonce BLOB NOT NULL, status TEXT NOT NULL DEFAULT 'active',
             usage_count INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, cooldown_until INTEGER)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let now = epoch_secs();
        // 已过期 60s 的 cooldown 密钥：应被 pick 选中（视为可用）
        sqlx::query(
            "INSERT INTO provider_keys (id,provider_id,label,secret_cipher,secret_nonce,status,usage_count,created_at,cooldown_until)
             VALUES ('pk-1','p-1','k',x'00',x'00','cooldown',0,0,?)",
        )
        .bind(now - 60)
        .execute(&pool)
        .await
        .unwrap();

        let picked = pick_key_for_provider(&pool, "p-1")
            .await
            .unwrap()
            .expect("过期的 cooldown 密钥应被选中（视为可用）");
        assert_eq!(picked.status, "cooldown", "返回的是回写前的快照");

        // 关键：pick 后必须回写为 active，否则 UI 会永久显示"冷却中"
        let row: (String,) = sqlx::query_as("SELECT status FROM provider_keys WHERE id='pk-1'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row.0, "active", "pick 后必须回写为 active");

        // 未过期的 cooldown 不应被选中
        sqlx::query(
            "INSERT INTO provider_keys (id,provider_id,label,secret_cipher,secret_nonce,status,usage_count,created_at,cooldown_until)
             VALUES ('pk-2','p-2','k',x'00',x'00','cooldown',0,0,?)",
        )
        .bind(now + 60)
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            pick_key_for_provider(&pool, "p-2").await.unwrap().is_none(),
            "未过期的 cooldown 不应被选中"
        );
    }

    async fn models_schema(pool: &SqlitePool) {
        // 与 db.rs 保持一致的建表（仅测试需要的列）
        for stmt in [
            "CREATE TABLE providers (id TEXT PRIMARY KEY, name TEXT NOT NULL, protocol TEXT NOT NULL,
             base_url TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, weight INTEGER NOT NULL DEFAULT 1,
             timeout_ms INTEGER NOT NULL DEFAULT 60000, environment_id TEXT, created_at INTEGER NOT NULL)",
            "CREATE TABLE route_rules (id TEXT PRIMARY KEY, alias TEXT NOT NULL UNIQUE,
             strategy TEXT NOT NULL DEFAULT 'fallback', enabled INTEGER NOT NULL DEFAULT 1,
             created_at INTEGER NOT NULL)",
            "CREATE TABLE route_targets (id TEXT PRIMARY KEY, rule_id TEXT NOT NULL, provider_id TEXT NOT NULL,
             model TEXT NOT NULL, weight INTEGER NOT NULL DEFAULT 1, position INTEGER NOT NULL DEFAULT 0,
             created_at INTEGER NOT NULL)",
            // least-used 聚合按 (provider_id, model, success) 查 usage_records
            "CREATE TABLE usage_records (id TEXT PRIMARY KEY, provider_id TEXT, model TEXT, success INTEGER NOT NULL DEFAULT 0)",
        ] {
            sqlx::query(stmt).execute(pool).await.unwrap();
        }
    }

    #[tokio::test]
    async fn record_usage_writes_columns_without_shift() {
        // 回归：record_usage 曾多 bind 一个参数导致 SQLite 按位错绑、整行右移一列
        // （prompt_tokens 存进字符串 "anthropic"，读回报 mismatched types）。
        // 写入后读回逐列断言，确保绑定顺序与列序严格一致。
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        // 与 db.rs 完整列序一致的建表
        sqlx::query(
            "CREATE TABLE usage_records (
                id TEXT PRIMARY KEY, ts INTEGER NOT NULL,
                gateway_key_id TEXT, provider_id TEXT, provider_name TEXT, provider_protocol TEXT,
                model TEXT, protocol TEXT,
                prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
                cache_creation_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                cost_usd REAL NOT NULL DEFAULT 0, latency_ms INTEGER NOT NULL DEFAULT 0,
                status INTEGER NOT NULL DEFAULT 0, success INTEGER NOT NULL DEFAULT 0,
                stream INTEGER NOT NULL DEFAULT 0, error TEXT)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let rec = UsageRecord {
            ts: 1700000000,
            gateway_key_id: Some("gk-1".into()),
            provider_id: Some("p-1".into()),
            provider_name: Some("TestProvider".into()),
            provider_protocol: Some("openai".into()),
            model: Some("m-1".into()),
            protocol: "anthropic".into(),
            prompt_tokens: 111,
            completion_tokens: 22,
            cache_creation_tokens: 33,
            cache_read_tokens: 44,
            cost_usd: 0.5,
            latency_ms: 6789,
            status: 200,
            success: true,
            stream: false,
            error: None,
        };
        record_usage(&pool, &rec).await.unwrap();

        // sqlx 元组 FromRow 上限 16 列，分两段读回断言（列绑定错位会让任何一段立刻失配）。
        let a: (i64, String, String, String, String, String, String, i64, i64, i64, i64, f64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT ts, COALESCE(gateway_key_id,''), COALESCE(provider_id,''), COALESCE(provider_name,''),
                    COALESCE(provider_protocol,''), COALESCE(model,''), protocol,
                    prompt_tokens, completion_tokens, cache_creation_tokens, cache_read_tokens,
                    cost_usd, latency_ms, status, success, stream
             FROM usage_records LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(a.0, 1700000000);
        assert_eq!(a.1, "gk-1");
        assert_eq!(a.2, "p-1");
        assert_eq!(a.3, "TestProvider");
        assert_eq!(a.4, "openai");
        assert_eq!(a.5, "m-1");
        assert_eq!(a.6, "anthropic");
        assert_eq!(a.7, 111, "prompt_tokens 应为整数 111（曾经错位存成字符串）");
        assert_eq!(a.8, 22);
        assert_eq!(a.9, 33);
        assert_eq!(a.10, 44);
        assert_eq!(a.11, 0.5);
        assert_eq!(a.12, 6789);
        assert_eq!(a.13, 200);
        assert_eq!(a.14, 1);
        assert_eq!(a.15, 0);
        let err: Option<String> = sqlx::query_scalar("SELECT error FROM usage_records LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(err.is_none());
    }

    #[tokio::test]
    async fn list_models_returns_enabled_aliases_with_first_provider() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        models_schema(&pool).await;

        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-1','OpenAI','openai','x',1,1,60000,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-2','Anthropic','anthropic','x',1,1,60000,0)").execute(&pool).await.unwrap();

        // 启用别名：两个 target，position=0 命中 OpenAI
        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES ('r-fast','fast','fallback',1,111)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t1','r-fast','p-2','claude',1,1,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t0','r-fast','p-1','gpt-4o-mini',1,0,0)").execute(&pool).await.unwrap();
        // 禁用别名：不应出现
        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES ('r-off','off','fallback',0,222)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('to','r-off','p-1','gpt-4o',1,0,0)").execute(&pool).await.unwrap();

        let models = list_models(&pool).await.unwrap();
        assert_eq!(models.len(), 1, "只应返回启用的别名");
        assert_eq!(models[0].id, "fast");
        assert_eq!(models[0].created, 111);
        assert_eq!(models[0].owned_by.as_deref(), Some("OpenAI"), "owned_by 应取 position 最小的 target provider");
    }

    #[tokio::test]
    async fn resolve_candidates_no_fallback_when_rule_providers_disabled() {
        // 命中已启用规则、但其候选 provider 全被禁用时，不应回退到「首个启用 provider + 原模型」，
        // 否则会把别名当真实模型名发给无关上游（静默误路由）。应返回空 → 上层报 no_provider。
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        models_schema(&pool).await;

        // p-1 启用（作为「首个启用 provider」回退陷阱），p-2 禁用（规则唯一候选）
        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-1','OpenAI','openai','x',1,9,60000,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-2','Anthropic','anthropic','x',0,1,60000,0)").execute(&pool).await.unwrap();

        // 启用规则 alias=fast，唯一 target 指向被禁用的 p-2
        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES ('r-fast','fast','fallback',1,111)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t0','r-fast','p-2','claude',1,0,0)").execute(&pool).await.unwrap();

        let (cands, _strategy) = resolve_candidates(&pool, "fast").await.unwrap();
        assert!(cands.is_empty(), "候选 provider 全禁用时应返回空，而非回退到 p-1 并把 'fast' 当模型名发出");
    }

    #[tokio::test]
    async fn list_models_owned_by_follows_weighted_strategy() {
        // weighted 策略下，owned_by 应取 weight 最大的 target（确定性首次选，不随 weighted 随机抖动），
        // 而非旧的「position 最小」。p-2 weight=9 但 position=1，p-1 weight=1 position=0。
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        models_schema(&pool).await;

        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-1','OpenAI','openai','x',1,1,60000,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-2','Anthropic','anthropic','x',1,9,60000,0)").execute(&pool).await.unwrap();

        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES ('r-fast','fast','weighted',1,111)").execute(&pool).await.unwrap();
        // p-1 position=0 weight=1；p-2 position=1 weight=9 → owned_by 应是 p-2（weight 最大）
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t0','r-fast','p-1','gpt-4o-mini',1,0,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t1','r-fast','p-2','claude',9,1,0)").execute(&pool).await.unwrap();

        let models = list_models(&pool).await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].owned_by.as_deref(), Some("Anthropic"), "owned_by 取 weight 最大者（确定性），不应被 weighted 随机排序影响");

        // resolve_candidates 现为加权随机：两候选都被返回、不丢；首候选多数应为高权重 p-2（留余量）。
        for _ in 0..20 {
            let (cands, strategy) = resolve_candidates(&pool, "fast").await.unwrap();
            assert_eq!(cands.len(), 2, "不放回采样返回全部候选");
            assert_eq!(strategy.as_deref(), Some("weighted"));
        }
    }

    #[tokio::test]
    async fn resolve_candidates_least_used_orders_by_success_count() {
        // least-used：按各候选 (provider_id, model) 成功调用累计升序。
        // p-a 已成功 5 次、p-b 已成功 0 次 → 首候选应是 p-b（最少用）。
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        models_schema(&pool).await;

        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-a','A','openai','x',1,1,60000,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-b','B','openai','x',1,1,60000,0)").execute(&pool).await.unwrap();

        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES ('r-lu','lu','least-used',1,111)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t0','r-lu','p-a','m',1,0,0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES ('t1','r-lu','p-b','m',1,1,0)").execute(&pool).await.unwrap();

        // p-a 有 5 次成功调用，p-b 0 次；再混一条 p-a 的失败记录（不应计入 least-used）
        for k in 0..5 {
            sqlx::query(&format!("INSERT INTO usage_records (id,provider_id,model,success) VALUES ('u{k}','p-a','m',1)"))
                .execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO usage_records (id,provider_id,model,success) VALUES ('u-f','p-a','m',0)")
            .execute(&pool).await.unwrap();

        let (cands, strategy) = resolve_candidates(&pool, "lu").await.unwrap();
        assert_eq!(strategy.as_deref(), Some("least-used"));
        assert_eq!(cands.len(), 2);
        assert_eq!(cands[0].0.id, "p-b", "least-used 首候选应是成功调用最少的 p-b");
        assert_eq!(cands[1].0.id, "p-a");
    }

    #[tokio::test]
    async fn environment_crud_links_providers() {
        // 环境 CRUD 全链路：创建 → 挂到 provider（usage_count 变 1）→
        // 更新 → 删除（provider 引用自动清空，不悬空）
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        models_schema(&pool).await;
        sqlx::query(
            "CREATE TABLE environments (id TEXT PRIMARY KEY, name TEXT NOT NULL,
             headers TEXT NOT NULL, created_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at) VALUES ('p-1','P','openai','x',1,1,60000,0)")
            .execute(&pool)
            .await
            .unwrap();

        let mut headers = BTreeMap::new();
        headers.insert("User-Agent".to_string(), "cli/1.0".to_string());
        headers.insert("x-stainless-lang".to_string(), "rust".to_string());

        // 创建：usage_count 0
        let env_id = create_environment(&pool, "cli 环境", &headers).await.unwrap();
        let list = list_environments(&pool).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "cli 环境");
        assert_eq!(list[0].headers, headers, "headers 应原样往返");
        assert_eq!(list[0].usage_count, 0);

        // get_environment：Some(id) 命中，None 短路
        let row = get_environment(&pool, Some(&env_id)).await.unwrap();
        assert!(row.is_some());
        assert!(get_environment(&pool, None).await.unwrap().is_none());
        assert!(get_environment(&pool, Some("env-不存在")).await.unwrap().is_none());

        // 挂载到 provider → usage_count 1
        update_provider(&pool, "p-1", "P", "openai", "x", 1, 0, Some(&env_id))
            .await
            .unwrap();
        let list = list_environments(&pool).await.unwrap();
        assert_eq!(list[0].usage_count, 1);

        // 更新名称
        update_environment(&pool, &env_id, "改名", &headers).await.unwrap();
        let list = list_environments(&pool).await.unwrap();
        assert_eq!(list[0].name, "改名");

        // 删除：provider 引用自动清空
        delete_environment(&pool, &env_id).await.unwrap();
        assert!(list_environments(&pool).await.unwrap().is_empty());
        let (pid, ref_env): (String, Option<String>) =
            sqlx::query_as("SELECT id, environment_id FROM providers WHERE id='p-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(pid, "p-1");
        assert!(ref_env.is_none(), "删除环境后 provider 引用应清空为 NULL");
    }
}
