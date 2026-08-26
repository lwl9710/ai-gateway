//! 系统设置读写。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::SettingsRow;

pub async fn get_settings(db: &SqlitePool) -> Result<SettingsRow> {
    Ok(sqlx::query_as::<_, SettingsRow>(
        "SELECT listen_host, port, log_body, log_retention_days, key_cooldown_enabled, log_to_file, retry_max, retry_base_ms, health_check_interval_secs FROM settings WHERE id = 1",
    )
    .fetch_one(db)
    .await?)
}

/// 系统设置字段较多且一一对应 settings 列，集中签名清晰胜于包一层 struct。
/// 透传 Tauri 命令同形签名（见 commands::settings::update_settings），二者保持一致。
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
