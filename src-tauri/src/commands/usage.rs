//! 用量统计与供应商列表 command。

use gateway_infra::models::{BreakdownRow, ProviderDto, UsageDailyPoint, UsageTotals};
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::CmdResult;

#[tauri::command]
pub async fn list_providers(state: tauri::State<'_, std::sync::Arc<AppState>>) -> CmdResult<Vec<ProviderDto>> {
    store::list_providers(&state.db).await.map_err(|e| e.to_string())
}
/// 统计筛选参数：models 为上游模型口径（多选，空/None = 不限）；from_ts/to_ts 为区间 [from, to) 的 epoch 秒，None = 不限。
#[tauri::command]
pub async fn usage_totals(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    models: Option<Vec<String>>,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> CmdResult<UsageTotals> {
    store::usage_totals(&state.db, models.as_deref().unwrap_or(&[]), from_ts, to_ts).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn usage_daily(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    models: Option<Vec<String>>,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> CmdResult<Vec<UsageDailyPoint>> {
    store::usage_daily(&state.db, models.as_deref().unwrap_or(&[]), from_ts, to_ts).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn usage_by_model(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    models: Option<Vec<String>>,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> CmdResult<Vec<BreakdownRow>> {
    store::usage_by_model(&state.db, models.as_deref().unwrap_or(&[]), from_ts, to_ts).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn usage_by_provider(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    models: Option<Vec<String>>,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> CmdResult<Vec<BreakdownRow>> {
    store::usage_by_provider(&state.db, models.as_deref().unwrap_or(&[]), from_ts, to_ts).await.map_err(|e| e.to_string())
}
/// 总览模型筛选器的选项列表（去重的上游模型）。
#[tauri::command]
pub async fn usage_models(state: tauri::State<'_, std::sync::Arc<AppState>>) -> CmdResult<Vec<String>> {
    store::usage_models(&state.db).await.map_err(|e| e.to_string())
}
