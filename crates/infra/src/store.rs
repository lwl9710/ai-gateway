//! 数据访问：供应商列表、网关密钥校验、选取上游 provider+key。

use anyhow::Result;
use gateway_core::Protocol;
use sqlx::SqlitePool;

use crate::{crypto::Crypto, models::*};

/// 前端用：返回所有 provider（含各状态密钥数 + 最早冷却恢复时间）。
pub async fn list_providers(db: &SqlitePool) -> Result<Vec<ProviderDto>> {
    let now = epoch_secs();
    let dtos = sqlx::query_as::<_, ProviderDto>(
        "SELECT p.id, p.name, p.protocol, p.base_url, p.enabled,
                SUM(CASE WHEN k.status='active'
                       OR (k.status='cooldown' AND (k.cooldown_until IS NULL OR k.cooldown_until <= ?))
                      THEN 1 ELSE 0 END) AS active_keys,
                SUM(CASE WHEN k.status='cooldown' AND k.cooldown_until > ? THEN 1 ELSE 0 END) AS cooldown_keys,
                SUM(CASE WHEN k.status='disabled' THEN 1 ELSE 0 END) AS disabled_keys,
                MIN(CASE WHEN k.status='cooldown' AND k.cooldown_until > ? THEN k.cooldown_until END) AS cooldown_until
         FROM providers p
         LEFT JOIN provider_keys k ON k.provider_id = p.id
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

/// 选取 provider + 解密密钥。优先返回 `prefer` 协议的 provider；找不到则取任意启用的。
/// 返回 (provider, 上游密钥明文, provider 协议)。
pub async fn pick_provider_with_key(
    db: &SqlitePool,
    crypto: &Crypto,
    prefer: Option<Protocol>,
) -> Result<Option<(ProviderRow, String, Protocol)>> {
    let provider = if let Some(p) = prefer {
        sqlx::query_as::<_, ProviderRow>(
            "SELECT * FROM providers WHERE enabled = 1 AND protocol = ? ORDER BY weight DESC LIMIT 1",
        )
        .bind(p.as_str())
        .fetch_optional(db)
        .await?
    } else {
        None
    };
    let provider = match provider {
        Some(p) => Some(p),
        None => {
            sqlx::query_as::<_, ProviderRow>(
                "SELECT * FROM providers WHERE enabled = 1 ORDER BY weight DESC LIMIT 1",
            )
            .fetch_optional(db)
            .await?
        }
    };
    let Some(provider) = provider else {
        return Ok(None);
    };

    let key = sqlx::query_as::<_, ProviderKeyRow>(
        "SELECT * FROM provider_keys WHERE provider_id = ? AND status = 'active' LIMIT 1",
    )
    .bind(&provider.id)
    .fetch_optional(db)
    .await?;
    let Some(key) = key else {
        return Ok(None);
    };

    let plaintext = crypto.decrypt(&key.secret_cipher, &key.secret_nonce)?;
    let secret = String::from_utf8(plaintext)?;
    let protocol = Protocol::parse(&provider.protocol).unwrap_or(Protocol::Openai);
    Ok(Some((provider, secret, protocol)))
}

/// 解析模型别名 → 有序候选 (provider, 上游模型)。
/// 无匹配规则时回退到「首个启用 provider + 原模型」。
pub async fn resolve_candidates(
    db: &SqlitePool,
    requested_model: &str,
) -> Result<Vec<(ProviderRow, String)>> {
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
        let ordered = order_targets(&rule.strategy, refs);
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
        if !out.is_empty() {
            return Ok(out);
        }
    }

    // 2) 无规则：首个启用 provider，模型原样
    if let Some(p) =
        sqlx::query_as::<_, ProviderRow>("SELECT * FROM providers WHERE enabled = 1 ORDER BY weight DESC LIMIT 1")
            .fetch_optional(db)
            .await?
    {
        return Ok(vec![(p, requested_model.to_string())]);
    }
    Ok(vec![])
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

/// 标记密钥禁用（401 / 403）。
pub async fn mark_key_disabled(db: &SqlitePool, key_id: &str) -> Result<()> {
    sqlx::query("UPDATE provider_keys SET status = 'disabled' WHERE id = ?")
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

/// 查询单价（每 1K token），无则 None。
pub async fn get_pricing(db: &SqlitePool, model: &str) -> Result<Option<(f64, f64)>> {
    let row = sqlx::query_as::<_, ModelPricingRow>(
        "SELECT model, input_per_1k, output_per_1k FROM model_pricing WHERE model = ?",
    )
    .bind(model)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| (r.input_per_1k, r.output_per_1k)))
}

/// 记录一次请求用量。
pub async fn record_usage(db: &SqlitePool, rec: &UsageRecord) -> Result<()> {
    sqlx::query(
        "INSERT INTO usage_records
         (id,ts,gateway_key_id,provider_id,provider_name,provider_protocol,model,protocol,
          prompt_tokens,completion_tokens,cost_usd,latency_ms,status,success,stream,error)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(format!("u-{}", epoch_nanos()))
    .bind(epoch_secs())
    .bind(&rec.gateway_key_id)
    .bind(&rec.provider_id)
    .bind(&rec.provider_name)
    .bind(&rec.provider_protocol)
    .bind(&rec.model)
    .bind(&rec.protocol)
    .bind(rec.prompt_tokens as i64)
    .bind(rec.completion_tokens as i64)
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
                COALESCE(SUM(prompt_tokens + completion_tokens), 0) AS tokens,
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
                COALESCE(SUM(prompt_tokens + completion_tokens), 0) AS tokens,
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
        "SELECT listen_host, port, log_body, log_retention_days FROM settings WHERE id = 1",
    )
    .fetch_one(db)
    .await?)
}

pub async fn update_settings(
    db: &SqlitePool,
    host: &str,
    port: i64,
    log_body: bool,
    retention: i64,
) -> Result<()> {
    sqlx::query("UPDATE settings SET listen_host=?, port=?, log_body=?, log_retention_days=? WHERE id=1")
        .bind(host)
        .bind(port)
        .bind(log_body)
        .bind(retention)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn list_gateway_keys(db: &SqlitePool) -> Result<Vec<GatewayKeyDto>> {
    Ok(sqlx::query_as::<_, GatewayKeyDto>(
        "SELECT g.id, g.name, g.prefix, g.enabled, g.created_at,
                COUNT(u.id) AS requests,
                COALESCE(SUM(u.prompt_tokens + u.completion_tokens), 0) AS tokens,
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

pub async fn set_provider_key(
    db: &SqlitePool,
    crypto: &Crypto,
    provider_id: &str,
    plaintext: &str,
) -> Result<()> {
    let (cipher, nonce) = crypto.encrypt(plaintext.as_bytes())?;
    sqlx::query(
        "INSERT INTO provider_keys (id,provider_id,label,secret_cipher,secret_nonce,status,usage_count,created_at)
         VALUES (?, ?, '默认', ?, ?, 'active', 0, ?)
         ON CONFLICT(id) DO UPDATE SET secret_cipher=excluded.secret_cipher, secret_nonce=excluded.secret_nonce, status='active'",
    )
    .bind(format!("pk-{provider_id}"))
    .bind(provider_id)
    .bind(&cipher)
    .bind(&nonce)
    .bind(epoch_secs())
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
                prompt_tokens, completion_tokens, cost_usd, latency_ms, status, success, stream, error
         FROM usage_records WHERE 1=1",
    );
    push_log_filters(&mut qb, q);
    qb.push(" ORDER BY ts DESC LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind(offset);
    let list: Vec<LogRow> = qb.build_query_as::<LogRow>().fetch_all(db).await?;

    Ok(LogPage { list, total, page, page_size })
}

/// 清空全部请求日志。
pub async fn clear_logs(db: &SqlitePool) -> Result<()> {
    sqlx::query("DELETE FROM usage_records").execute(db).await?;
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
                COALESCE(SUM(prompt_tokens + completion_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records GROUP BY model ORDER BY requests DESC",
    )
    .fetch_all(db)
    .await?)
}

pub async fn usage_by_provider(db: &SqlitePool) -> Result<Vec<BreakdownRow>> {
    Ok(sqlx::query_as::<_, BreakdownRow>(
        "SELECT COALESCE(provider_name,'?') AS label, COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records GROUP BY provider_name ORDER BY requests DESC",
    )
    .fetch_all(db)
    .await?)
}

// ===== 配置导入/导出（不含密钥）=====

pub async fn export_config(db: &SqlitePool) -> Result<ConfigSnapshot> {
    let providers = sqlx::query_as::<_, ProviderExport>(
        "SELECT id, name, protocol, base_url, enabled, weight, timeout_ms FROM providers ORDER BY weight DESC",
    )
    .fetch_all(db)
    .await?;
    let routes = list_routes(db).await?;
    let settings = get_settings(db).await?;
    let pricing = sqlx::query_as::<_, ModelPricingRow>(
        "SELECT model, input_per_1k, output_per_1k FROM model_pricing ORDER BY model",
    )
    .fetch_all(db)
    .await?;
    Ok(ConfigSnapshot { version: 1, providers, routes, settings, pricing })
}

pub async fn import_config(db: &SqlitePool, snap: &ConfigSnapshot) -> Result<()> {
    let now = epoch_secs();
    for p in &snap.providers {
        sqlx::query(
            "INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at)
             VALUES (?,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name,protocol=excluded.protocol,
             base_url=excluded.base_url,enabled=excluded.enabled,weight=excluded.weight,timeout_ms=excluded.timeout_ms",
        )
        .bind(&p.id)
        .bind(&p.name)
        .bind(&p.protocol)
        .bind(&p.base_url)
        .bind(p.enabled)
        .bind(p.weight)
        .bind(p.timeout_ms)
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
    )
    .await?;
    for p in &snap.pricing {
        sqlx::query(
            "INSERT INTO model_pricing (id,model,input_per_1k,output_per_1k,currency,updated_at)
             VALUES (?, ?, ?, ?, 'USD', ?)
             ON CONFLICT(model) DO UPDATE SET input_per_1k=excluded.input_per_1k, output_per_1k=excluded.output_per_1k",
        )
        .bind(format!("mp-{}", p.model))
        .bind(&p.model)
        .bind(p.input_per_1k)
        .bind(p.output_per_1k)
        .bind(now)
        .execute(db)
        .await?;
    }
    Ok(())
}

// ===== 供应商 CRUD =====

pub async fn create_provider(db: &SqlitePool, name: &str, protocol: &str, base_url: &str) -> Result<String> {
    let id = format!("p-{}", epoch_nanos());
    sqlx::query(
        "INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at)
         VALUES (?,?,?,?,1,1,60000,?)",
    )
    .bind(&id)
    .bind(name)
    .bind(protocol)
    .bind(base_url)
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
) -> Result<()> {
    sqlx::query(
        "UPDATE providers SET name=?, protocol=?, base_url=?, weight=?, timeout_ms=? WHERE id=?",
    )
    .bind(name)
    .bind(protocol)
    .bind(base_url)
    .bind(weight)
    .bind(timeout_ms)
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
        .bind(&id)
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
}
