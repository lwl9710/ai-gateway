//! 路由规则 command。

use gateway_infra::models::{RouteRuleDto, RouteTargetInput};
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::CmdResult;

#[tauri::command]
pub async fn list_routes(state: tauri::State<'_, std::sync::Arc<AppState>>) -> CmdResult<Vec<RouteRuleDto>> {
    store::list_routes(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn create_route(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    alias: String,
    strategy: String,
    targets: Vec<RouteTargetInput>,
) -> CmdResult<()> {
    let t: Vec<(String, String, i64)> = targets.into_iter().map(|x| (x.provider_id, x.model, x.weight)).collect();
    store::create_route(&state.db, &alias, &strategy, &t).await.map(|_| ()).map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn update_route(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    id: String,
    alias: String,
    strategy: String,
    enabled: bool,
    targets: Vec<RouteTargetInput>,
) -> CmdResult<()> {
    let t: Vec<(String, String, i64)> = targets.into_iter().map(|x| (x.provider_id, x.model, x.weight)).collect();
    store::update_route(&state.db, &id, &alias, &strategy, enabled, &t)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn delete_route(state: tauri::State<'_, std::sync::Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_route(&state.db, &id).await.map_err(|e| e.to_string())
}
