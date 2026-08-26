//! 网关密钥：校验（hash 比对）与 CRUD。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::{GatewayKeyDto, GatewayKeyRow};

use super::util::{epoch_nanos, epoch_secs};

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
         FROM gateway_keys g LEFT JOIN usage_records u
              ON u.gateway_key_id = g.id AND u.is_final = 1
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
             cost_usd REAL NOT NULL DEFAULT 0, is_final INTEGER NOT NULL DEFAULT 1)",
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
}
