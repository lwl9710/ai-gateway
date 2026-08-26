//! 环境管理 command。

use std::collections::BTreeMap;
use std::sync::Arc;

use gateway_infra::models::EnvironmentDto;
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::CmdResult;

#[tauri::command]
pub async fn list_environments(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<EnvironmentDto>> {
    store::list_environments(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn create_environment(
    state: tauri::State<'_, Arc<AppState>>,
    name: String,
    headers: BTreeMap<String, String>,
) -> CmdResult<String> {
    store::create_environment(&state.db, &name, &headers)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn update_environment(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
    name: String,
    headers: BTreeMap<String, String>,
) -> CmdResult<()> {
    store::update_environment(&state.db, &id, &name, &headers)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn delete_environment(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_environment(&state.db, &id).await.map_err(|e| e.to_string())
}
