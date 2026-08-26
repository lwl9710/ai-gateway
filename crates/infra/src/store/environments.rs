//! 环境管理：一组附加请求头的集合，供 provider 绑定。

use std::collections::BTreeMap;

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::{EnvironmentDto, EnvironmentRow};

use super::util::{epoch_nanos, epoch_secs};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::providers::update_provider;
    use crate::store::test_support::models_schema;
    use sqlx::sqlite::SqlitePoolOptions;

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
