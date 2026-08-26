//! 网关密钥 command。

use gateway_infra::models::GatewayKeyDto;
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::CmdResult;

#[tauri::command]
pub async fn list_gateway_keys(state: tauri::State<'_, std::sync::Arc<AppState>>) -> CmdResult<Vec<GatewayKeyDto>> {
    store::list_gateway_keys(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn create_gateway_key(state: tauri::State<'_, std::sync::Arc<AppState>>, name: String) -> CmdResult<String> {
    store::create_gateway_key(&state.db, &name).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn set_gateway_key_enabled(state: tauri::State<'_, std::sync::Arc<AppState>>, id: String, enabled: bool) -> CmdResult<()> {
    store::set_gateway_key_enabled(&state.db, &id, enabled).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn delete_gateway_key(state: tauri::State<'_, std::sync::Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_gateway_key(&state.db, &id).await.map_err(|e| e.to_string())
}
