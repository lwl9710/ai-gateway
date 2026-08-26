//! 系统设置与配置导入/导出 command。

use gateway_infra::models::{ConfigSnapshot, SettingsRow};
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::CmdResult;

#[tauri::command]
pub async fn get_settings(state: tauri::State<'_, std::sync::Arc<AppState>>) -> CmdResult<SettingsRow> {
    store::get_settings(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_settings(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    listen_host: String,
    port: i64,
    log_body: bool,
    log_retention_days: i64,
    key_cooldown_enabled: bool,
    log_to_file: bool,
    retry_max: i64,
    retry_base_ms: i64,
    health_check_interval_secs: i64,
) -> CmdResult<()> {
    store::update_settings(&state.db, &listen_host, port, log_body, log_retention_days, key_cooldown_enabled, log_to_file, retry_max, retry_base_ms, health_check_interval_secs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_config(state: tauri::State<'_, std::sync::Arc<AppState>>) -> CmdResult<ConfigSnapshot> {
    store::export_config(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn import_config(state: tauri::State<'_, std::sync::Arc<AppState>>, config: String) -> CmdResult<()> {
    let snap: ConfigSnapshot = serde_json::from_str(&config).map_err(|e| e.to_string())?;
    store::import_config(&state.db, &state.crypto, &snap).await.map_err(|e| e.to_string())
}
