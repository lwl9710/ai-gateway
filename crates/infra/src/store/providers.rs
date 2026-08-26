//! 供应商：列表（含密钥状态汇总）与 CRUD。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::{ProviderDto, ProviderRow};

use super::util::{epoch_nanos, epoch_secs};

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

/// 按 id 取单个供应商原始行（不过滤 enabled；出站调用等场景用）。
pub async fn get_provider(db: &SqlitePool, id: &str) -> Result<Option<ProviderRow>> {
    let row = sqlx::query_as::<_, ProviderRow>("SELECT * FROM providers WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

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
