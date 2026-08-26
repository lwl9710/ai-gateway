//! 用量：单价查询、请求用量落库与多维统计（今日汇总/日趋势/按模型/按供应商）。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::{BreakdownRow, ModelPricingRow, UsageDailyPoint, UsageRecord, UsageTotals};

use super::util::record_id;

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
         (id,ts,gateway_key_id,provider_id,provider_name,provider_protocol,model,upstream_model,protocol,
          prompt_tokens,completion_tokens,cache_creation_tokens,cache_read_tokens,
          cost_usd,latency_ms,status,success,stream,error,is_final)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(record_id())
    .bind(rec.ts)
    .bind(&rec.gateway_key_id)
    .bind(&rec.provider_id)
    .bind(&rec.provider_name)
    .bind(&rec.provider_protocol)
    .bind(&rec.model)
    .bind(&rec.upstream_model)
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
    .bind(rec.is_final as i64)
    .execute(db)
    .await?;
    Ok(())
}

/// 模型多选过滤参数：空切片 = 不过滤（绑定 NULL）；否则序列化为 JSON 数组，
/// SQL 侧用 json_each 展开做 IN 匹配（模型名可含逗号/引号，不能拼字符串）。
fn models_json(models: &[String]) -> Option<String> {
    if models.is_empty() {
        None
    } else {
        // Vec<String> 的序列化不会失败
        Some(serde_json::to_string(models).expect("serialize models"))
    }
}

/// 用量汇总。可选按模型（多选）与 ts 区间 [from_ts, to_ts) 过滤，全空 = 全部时间。
/// 候选级记录后一个客户端请求可能有多行（中间候选失败行 is_final=0），
/// 统计口径按客户端请求计：只聚合最终结果行（is_final=1）。
/// 模型筛选与 by_model 同口径：COALESCE(upstream_model, model, '?')（计费模型）。
/// 区间边界由调用方（前端按本机时区零点）算好 epoch 传入，SQL 只做 ts 比较。
pub async fn usage_totals(
    db: &SqlitePool,
    models: &[String],
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> Result<UsageTotals> {
    let mj = models_json(models);
    let tot = sqlx::query_as::<_, UsageTotals>(
        "SELECT COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(prompt_tokens), 0) AS prompt_tokens,
                COALESCE(SUM(completion_tokens), 0) AS completion_tokens,
                COALESCE(SUM(cache_creation_tokens), 0) AS cache_creation_tokens,
                COALESCE(SUM(cache_read_tokens), 0) AS cache_read_tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd,
                COALESCE(SUM(success), 0) AS success_count
         FROM usage_records
         WHERE is_final = 1
           AND (? IS NULL OR COALESCE(upstream_model, model, '?') IN (SELECT value FROM json_each(?)))
           AND (? IS NULL OR ts >= ?)
           AND (? IS NULL OR ts < ?)",
    )
    .bind(&mj)
    .bind(&mj)
    .bind(from_ts)
    .bind(from_ts)
    .bind(to_ts)
    .bind(to_ts)
    .fetch_one(db)
    .await?;
    Ok(tot)
}

/// 每日用量（趋势图，按本机时区切日），可选模型（多选）与 ts 区间 [from_ts, to_ts) 过滤。
pub async fn usage_daily(
    db: &SqlitePool,
    models: &[String],
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> Result<Vec<UsageDailyPoint>> {
    let mj = models_json(models);
    let rows = sqlx::query_as::<_, UsageDailyPoint>(
        "SELECT strftime('%m-%d', ts, 'unixepoch', 'localtime') AS day,
                COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records
         WHERE is_final = 1
           AND (? IS NULL OR COALESCE(upstream_model, model, '?') IN (SELECT value FROM json_each(?)))
           AND (? IS NULL OR ts >= ?)
           AND (? IS NULL OR ts < ?)
         GROUP BY day
         -- 按 day 字符串排序在跨年时错序（'01-01' < '12-31'），按桶内最早 ts 排序
         ORDER BY MIN(ts)",
    )
    .bind(&mj)
    .bind(&mj)
    .bind(from_ts)
    .bind(from_ts)
    .bind(to_ts)
    .bind(to_ts)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub async fn usage_by_model(
    db: &SqlitePool,
    models: &[String],
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> Result<Vec<BreakdownRow>> {
    // 按上游模型（计费模型）聚合，保持候选级记录前的口径；旧行 upstream_model 为 NULL 时回退 model。
    let mj = models_json(models);
    Ok(sqlx::query_as::<_, BreakdownRow>(
        "SELECT COALESCE(upstream_model, model, '?') AS label, COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records
         WHERE is_final = 1
           AND (? IS NULL OR COALESCE(upstream_model, model, '?') IN (SELECT value FROM json_each(?)))
           AND (? IS NULL OR ts >= ?)
           AND (? IS NULL OR ts < ?)
         GROUP BY COALESCE(upstream_model, model) ORDER BY requests DESC",
    )
    .bind(&mj)
    .bind(&mj)
    .bind(from_ts)
    .bind(from_ts)
    .bind(to_ts)
    .bind(to_ts)
    .fetch_all(db)
    .await?)
}

pub async fn usage_by_provider(
    db: &SqlitePool,
    models: &[String],
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> Result<Vec<BreakdownRow>> {
    let mj = models_json(models);
    Ok(sqlx::query_as::<_, BreakdownRow>(
        "SELECT COALESCE(provider_name,'?') AS label, COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens + completion_tokens + cache_creation_tokens + cache_read_tokens), 0) AS tokens,
                COALESCE(SUM(cost_usd), 0.0) AS cost_usd
         FROM usage_records
         WHERE is_final = 1
           AND (? IS NULL OR COALESCE(upstream_model, model, '?') IN (SELECT value FROM json_each(?)))
           AND (? IS NULL OR ts >= ?)
           AND (? IS NULL OR ts < ?)
         GROUP BY provider_name ORDER BY requests DESC",
    )
    .bind(&mj)
    .bind(&mj)
    .bind(from_ts)
    .bind(from_ts)
    .bind(to_ts)
    .bind(to_ts)
    .fetch_all(db)
    .await?)
}

/// 去重的模型列表（总览筛选器选项），口径与 by_model 一致。
pub async fn usage_models(db: &SqlitePool) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT COALESCE(upstream_model, model, '?') FROM usage_records WHERE is_final = 1 ORDER BY 1",
    )
    .fetch_all(db)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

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
                model TEXT, upstream_model TEXT, protocol TEXT,
                prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
                cache_creation_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                cost_usd REAL NOT NULL DEFAULT 0, latency_ms INTEGER NOT NULL DEFAULT 0,
                status INTEGER NOT NULL DEFAULT 0, success INTEGER NOT NULL DEFAULT 0,
                stream INTEGER NOT NULL DEFAULT 0, error TEXT, is_final INTEGER NOT NULL DEFAULT 1)",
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
            model: Some("alias-1".into()),
            upstream_model: Some("m-1".into()),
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
            is_final: true,
        };
        record_usage(&pool, &rec).await.unwrap();

        // sqlx 元组 FromRow 上限 16 列，分两段读回断言（列绑定错位会让任何一段立刻失配）。
        let a: (i64, String, String, String, String, String, String, String, i64, i64) = sqlx::query_as(
            "SELECT ts, COALESCE(gateway_key_id,''), COALESCE(provider_id,''), COALESCE(provider_name,''),
                    COALESCE(provider_protocol,''), COALESCE(model,''), COALESCE(upstream_model,''), protocol,
                    prompt_tokens, completion_tokens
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
        assert_eq!(a.5, "alias-1");
        assert_eq!(a.6, "m-1");
        assert_eq!(a.7, "anthropic");
        assert_eq!(a.8, 111, "prompt_tokens 应为整数 111（曾经错位存成字符串）");
        assert_eq!(a.9, 22);
        let b: (i64, i64, f64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT cache_creation_tokens, cache_read_tokens, cost_usd, latency_ms, status, success, stream, is_final
             FROM usage_records LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(b.0, 33);
        assert_eq!(b.1, 44);
        assert_eq!(b.2, 0.5);
        assert_eq!(b.3, 6789);
        assert_eq!(b.4, 200);
        assert_eq!(b.5, 1);
        assert_eq!(b.6, 0);
        assert_eq!(b.7, 1);
        let err: Option<String> = sqlx::query_scalar("SELECT error FROM usage_records LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(err.is_none());
    }

    /// 与 db.rs 完整列序一致的内存库（筛选测试共用）。
    async fn mem_db() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE usage_records (
                id TEXT PRIMARY KEY, ts INTEGER NOT NULL,
                gateway_key_id TEXT, provider_id TEXT, provider_name TEXT, provider_protocol TEXT,
                model TEXT, upstream_model TEXT, protocol TEXT,
                prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
                cache_creation_tokens INTEGER NOT NULL DEFAULT 0, cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                cost_usd REAL NOT NULL DEFAULT 0, latency_ms INTEGER NOT NULL DEFAULT 0,
                status INTEGER NOT NULL DEFAULT 0, success INTEGER NOT NULL DEFAULT 0,
                stream INTEGER NOT NULL DEFAULT 0, error TEXT, is_final INTEGER NOT NULL DEFAULT 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    fn rec(ts: i64, upstream_model: &str, provider: &str) -> UsageRecord {
        UsageRecord {
            ts,
            gateway_key_id: None,
            provider_id: None,
            provider_name: Some(provider.into()),
            provider_protocol: Some("openai".into()),
            model: Some("alias".into()),
            upstream_model: Some(upstream_model.into()),
            protocol: "openai".into(),
            prompt_tokens: 100,
            completion_tokens: 50,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            cost_usd: 0.01,
            latency_ms: 100,
            status: 200,
            success: true,
            stream: false,
            error: None,
            is_final: true,
        }
    }

    #[tokio::test]
    async fn usage_filter_by_model_and_range() {
        // ts 取 UTC 正午附近，远离午夜边界：任何时区下两天都不会跨日混桶。
        // d1 = 2023-11-14 12:00 UTC，d2 = 次日同时刻。
        let d1 = 1699963200;
        let d2 = d1 + 86400;
        let pool = mem_db().await;
        record_usage(&pool, &rec(d1, "m-a", "p-1")).await.unwrap();
        record_usage(&pool, &rec(d1 + 60, "m-b", "p-1")).await.unwrap();
        record_usage(&pool, &rec(d2, "m-a", "p-2")).await.unwrap();

        // 不过滤 = 全部时间全部模型
        let t = usage_totals(&pool, &[], None, None).await.unwrap();
        assert_eq!(t.requests, 3);
        assert_eq!(t.tokens, 450);
        // 仅按模型（upstream_model 口径，单选）
        let t = usage_totals(&pool, &["m-a".into()], None, None).await.unwrap();
        assert_eq!(t.requests, 2);
        assert_eq!(t.tokens, 300);
        // 模型多选
        let t = usage_totals(&pool, &["m-a".into(), "m-b".into()], None, None).await.unwrap();
        assert_eq!(t.requests, 3);
        let t = usage_totals(&pool, &["m-b".into(), "m-x".into()], None, None).await.unwrap();
        assert_eq!(t.requests, 1);
        // 仅按区间 [d2, +∞)
        let t = usage_totals(&pool, &[], Some(d2), None).await.unwrap();
        assert_eq!(t.requests, 1);
        // 区间上界排他：[d1, d2) 只含第一天两行
        let t = usage_totals(&pool, &[], Some(d1), Some(d2)).await.unwrap();
        assert_eq!(t.requests, 2);
        // 模型 + 区间组合
        let t = usage_totals(&pool, &["m-a".into()], Some(d1), Some(d2)).await.unwrap();
        assert_eq!(t.requests, 1);

        // by_provider 跟随模型过滤：m-a 命中 p-1 / p-2 各一次
        let rows = usage_by_provider(&pool, &["m-a".into()], None, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.requests == 1));
        // by_model 跟随区间过滤：[d2, +∞) 只剩 m-a
        let rows = usage_by_model(&pool, &[], Some(d2), None).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "m-a");

        // daily：两天两桶，按桶内最早 ts 升序；模型过滤后各桶一行
        let rows = usage_daily(&pool, &[], None, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].requests, 2);
        assert_eq!(rows[1].requests, 1);
        let rows = usage_daily(&pool, &["m-b".into()], None, None).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].requests, 1);

        // 筛选器选项：去重且排序
        let models = usage_models(&pool).await.unwrap();
        assert_eq!(models, vec!["m-a".to_string(), "m-b".to_string()]);
    }
}
