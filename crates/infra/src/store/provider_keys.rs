//! 上游供应商密钥池：选取（含冷却自动恢复）、状态流转与 CRUD。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::crypto::Crypto;
use crate::models::{ProviderKeyDto, ProviderKeyRow};

use super::util::{epoch_nanos, epoch_secs, mask_secret};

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

/// 递增某把上游密钥的使用次数（请求成功完成时调用）。
pub async fn incr_key_usage(db: &SqlitePool, key_id: &str) -> Result<()> {
    sqlx::query("UPDATE provider_keys SET usage_count = usage_count + 1 WHERE id = ?")
        .bind(key_id)
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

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
