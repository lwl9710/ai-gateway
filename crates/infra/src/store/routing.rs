//! 路由：模型别名 → 候选解析（含策略排序）、对外模型列表与路由规则 CRUD。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::{ModelEntryRow, RouteRuleDto, RouteRuleRow, RouteTargetDto, RouteTargetRow};

use super::util::{epoch_nanos, epoch_secs};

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
) -> Result<(Vec<(crate::models::ProviderRow, String)>, Option<String>)> {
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
                sqlx::query_as::<_, crate::models::ProviderRow>("SELECT * FROM providers WHERE id = ? AND enabled = 1")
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
        sqlx::query_as::<_, crate::models::ProviderRow>("SELECT * FROM providers WHERE enabled = 1 ORDER BY weight DESC LIMIT 1")
            .fetch_optional(db)
            .await?
    {
        return Ok((vec![(p, requested_model.to_string())], None));
    }
    Ok((vec![], None))
}

/// least-used 策略：按各候选 (provider_id, 上游模型) 在 usage_records 的累计成功调用数
/// 升序得到原 refs 的索引排列；并列按 position 升序兜底。无记录者记 0（最优先）。
/// 仅统计成功调用（success=1），避免瞬时失败把候选 indefinitely 顶到末尾。
/// 路由目标的 model 是上游模型名，而记录行的 model 列存请求别名、上游名在 upstream_model，
/// 故用 COALESCE(upstream_model, model) 匹配（旧行 upstream_model 为 NULL 时回退 model）。
async fn least_used_order(db: &SqlitePool, refs: &[gateway_core::RouteTargetRef]) -> Result<Vec<usize>> {
    let mut counted: Vec<(usize, i64, i64)> = Vec::with_capacity(refs.len()); // (原索引, 成功调用数, position)
    for (i, t) in refs.iter().enumerate() {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) AS n FROM usage_records WHERE provider_id = ? AND COALESCE(upstream_model, model) = ? AND success = 1",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_support::models_schema;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn mem_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        models_schema(&pool).await;
        pool
    }

    #[tokio::test]
    async fn list_models_returns_enabled_aliases_with_first_provider() {
        let pool = mem_pool().await;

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
        let pool = mem_pool().await;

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
        let pool = mem_pool().await;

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
        let pool = mem_pool().await;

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
}
