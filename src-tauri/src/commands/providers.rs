//! 供应商与供应商密钥 command。

use gateway_infra::models::ProviderKeyDto;
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::CmdResult;

#[tauri::command]
pub async fn create_provider(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    name: String,
    protocol: String,
    base_url: String,
    environment_id: Option<String>,
) -> CmdResult<String> {
    store::create_provider(&state.db, &name, &protocol, &base_url, environment_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn update_provider(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    id: String,
    name: String,
    protocol: String,
    base_url: String,
    weight: i64,
    timeout_ms: i64,
    environment_id: Option<String>,
) -> CmdResult<()> {
    store::update_provider(&state.db, &id, &name, &protocol, &base_url, weight, timeout_ms, environment_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn set_provider_enabled(state: tauri::State<'_, std::sync::Arc<AppState>>, id: String, enabled: bool) -> CmdResult<()> {
    store::set_provider_enabled(&state.db, &id, enabled).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn delete_provider(state: tauri::State<'_, std::sync::Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_provider(&state.db, &id).await.map_err(|e| e.to_string())
}

/// 拉取供应商上游的模型列表（供路由表单选模型）：取供应商 → 密钥池挑一把可用密钥
/// 解密 → 按协议调 /models。只读操作，供应商处于停用状态也允许拉取。
#[tauri::command]
pub async fn fetch_provider_models(
    state: tauri::State<'_, std::sync::Arc<AppState>>,
    provider_id: String,
) -> CmdResult<Vec<String>> {
    let provider = store::get_provider(&state.db, &provider_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("供应商不存在：{provider_id}"))?;
    let key = store::pick_key_for_provider(&state.db, &provider_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "该供应商没有可用密钥（冷却中或未配置），请先在密钥池添加".to_string())?;
    let secret = String::from_utf8(state.crypto.decrypt(&key.secret_cipher, &key.secret_nonce).map_err(|e| e.to_string())?)
        .map_err(|_| "密钥不是合法 UTF-8".to_string())?;
    gateway_infra::server::fetch_upstream_models(&state.http, &provider, &secret)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reactivate_provider_keys(state: tauri::State<'_, std::sync::Arc<AppState>>, provider_id: String) -> CmdResult<()> {
    store::reactivate_provider_keys(&state.db, &provider_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn list_provider_keys(state: tauri::State<'_, std::sync::Arc<AppState>>, provider_id: String) -> CmdResult<Vec<ProviderKeyDto>> {
    store::list_provider_keys(&state.db, &state.crypto, &provider_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn add_provider_key(state: tauri::State<'_, std::sync::Arc<AppState>>, provider_id: String, label: String, plaintext: String) -> CmdResult<String> {
    store::add_provider_key(&state.db, &state.crypto, &provider_id, &label, &plaintext)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn delete_provider_key(state: tauri::State<'_, std::sync::Arc<AppState>>, key_id: String) -> CmdResult<()> {
    store::delete_provider_key(&state.db, &key_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn disable_provider_key(state: tauri::State<'_, std::sync::Arc<AppState>>, key_id: String) -> CmdResult<()> {
    store::mark_key_disabled(&state.db, &key_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn enable_provider_key(state: tauri::State<'_, std::sync::Arc<AppState>>, key_id: String) -> CmdResult<()> {
    store::mark_key_active(&state.db, &key_id).await.map_err(|e| e.to_string())
}
