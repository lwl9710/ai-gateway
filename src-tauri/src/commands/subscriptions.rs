//! 订阅账号与订阅用量查询 command（多平台统一：opencode / kimi / volcengine）。

use std::collections::BTreeMap;
use std::sync::Arc;

use gateway_infra::models::{SubscriptionAccountDto, SubscriptionUsageResult};
use gateway_infra::server::AppState;
use gateway_infra::{store, usage};

use super::util::CmdResult;

#[tauri::command]
pub async fn list_subscription_accounts(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<SubscriptionAccountDto>> {
    store::list_subscription_accounts(&state.db, &state.crypto).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn add_subscription_account(
    state: tauri::State<'_, Arc<AppState>>,
    platform: String,
    label: String,
    credential: String,
    meta: BTreeMap<String, String>,
    is_default: bool,
) -> CmdResult<String> {
    store::add_subscription_account(&state.db, &state.crypto, &platform, &label, &credential, &meta, is_default)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn update_subscription_account(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
    label: String,
    credential: Option<String>,
    meta: BTreeMap<String, String>,
    is_default: bool,
) -> CmdResult<()> {
    store::update_subscription_account(
        &state.db,
        &state.crypto,
        &id,
        &label,
        credential.as_deref(),
        &meta,
        is_default,
    )
    .await
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn delete_subscription_account(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_subscription_account(&state.db, &id).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn set_default_subscription_account(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::set_default_subscription_account(&state.db, &id).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn query_subscription_usage(state: tauri::State<'_, Arc<AppState>>, account_id: String) -> CmdResult<SubscriptionUsageResult> {
    usage::query_subscription_usage(&state.db, &state.crypto, &state.http, &state.oc_http, &account_id)
        .await
        .map_err(|e| e.to_string())
}
