use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, RunEvent, WindowEvent,
};
use tokio::net::TcpListener;
use tokio::sync::watch;

use gateway_infra::{
    crypto::Crypto, db,
    models::{BreakdownRow, ConfigSnapshot, EnvironmentDto, GatewayKeyDto, ListLogsQuery, LogPage, OcAccountDto, OcUsageResult, ProviderDto, ProviderKeyDto, RouteRuleDto, RouteTargetInput, SettingsRow, UsageDailyPoint, UsageTotals},
    oc_usage, serve_gateway, server::{probe_health, AppState}, store,
};

type CmdResult<T> = Result<T, String>;

// ===== 网关监听生命周期托管（运行时热重载地址/端口）=====

struct GatewayTask {
    shutdown_tx: watch::Sender<bool>,
    join: tauri::async_runtime::JoinHandle<()>,
    addr: String,
}

/// 托管网关监听：持有当前监听的关停信号 + 任务句柄 + 地址，支持运行时重启。
/// 单实例放入 Tauri managed state；内部用 Mutex 可变，无需重复 manage 同类型。
#[derive(Clone)]
struct GatewaySupervisor {
    state: Arc<AppState>,
    task: Arc<Mutex<Option<GatewayTask>>>,
}

impl GatewaySupervisor {
    fn new(state: Arc<AppState>) -> Self {
        Self { state, task: Arc::new(Mutex::new(None)) }
    }

    /// 绑定 listener → 起 serve 任务 → 记录句柄。绑定失败返回 Err（不影响既有监听）。
    async fn start(&self, addr: String) -> Result<(), String> {
        let listener = TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("监听 {addr} 失败：{e}"))?;
        let (tx, rx) = watch::channel(false);
        let st = self.state.clone();
        let join = tauri::async_runtime::spawn(async move {
            serve_gateway(st, rx, listener).await;
        });
        *self.task.lock().unwrap() = Some(GatewayTask { shutdown_tx: tx, join, addr });
        tracing::info!("gateway listening");
        Ok(())
    }

    /// 触发优雅停机并等待旧任务真正结束（释放端口）。
    async fn stop(&self) {
        // 锁仅持有到本语句结束；take 出句柄后立即释放，不跨 await
        let prev = self.task.lock().unwrap().take();
        if let Some(t) = prev {
            let _ = t.shutdown_tx.send(true);
            let _ = t.join.await; // 等端口释放，避免重绑同端口竞争
        }
    }

    /// 读最新 settings → 停旧 → 起新；新地址绑定失败则回退旧地址。
    async fn restart_from_settings(&self) -> Result<String, String> {
        let new_addr = store::get_settings(&self.state.db)
            .await
            .map(|s| format!("{}:{}", s.listen_host, s.port))
            .unwrap_or_else(|_| "127.0.0.1:8787".to_string());
        let old_addr = self.task.lock().unwrap().as_ref().map(|t| t.addr.clone());
        self.stop().await;
        match self.start(new_addr.clone()).await {
            Ok(()) => Ok(new_addr),
            Err(e) => {
                if let Some(old) = old_addr {
                    tracing::warn!(error = %e, new = %new_addr, old = %old, "新地址绑定失败，回退旧地址");
                    if self.start(old.clone()).await.is_ok() {
                        return Err(format!("{e}（已回退到 {old}）"));
                    }
                }
                Err(e)
            }
        }
    }

    /// 应用退出时仅发信号（不等 drain）。
    fn signal_shutdown(&self) {
        if let Some(t) = self.task.lock().unwrap().as_ref() {
            let _ = t.shutdown_tx.send(true);
        }
    }
}

#[tauri::command]
async fn list_providers(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<ProviderDto>> {
    store::list_providers(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn usage_totals(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<UsageTotals> {
    store::usage_totals(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn usage_daily(state: tauri::State<'_, Arc<AppState>>, days: Option<i64>) -> CmdResult<Vec<UsageDailyPoint>> {
    store::usage_daily(&state.db, days.unwrap_or(7)).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn usage_by_model(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<BreakdownRow>> {
    store::usage_by_model(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn usage_by_provider(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<BreakdownRow>> {
    store::usage_by_provider(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn list_gateway_keys(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<GatewayKeyDto>> {
    store::list_gateway_keys(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn create_gateway_key(state: tauri::State<'_, Arc<AppState>>, name: String) -> CmdResult<String> {
    store::create_gateway_key(&state.db, &name).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn set_gateway_key_enabled(state: tauri::State<'_, Arc<AppState>>, id: String, enabled: bool) -> CmdResult<()> {
    store::set_gateway_key_enabled(&state.db, &id, enabled).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn delete_gateway_key(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_gateway_key(&state.db, &id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn reactivate_provider_keys(state: tauri::State<'_, Arc<AppState>>, provider_id: String) -> CmdResult<()> {
    store::reactivate_provider_keys(&state.db, &provider_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn list_provider_keys(state: tauri::State<'_, Arc<AppState>>, provider_id: String) -> CmdResult<Vec<ProviderKeyDto>> {
    store::list_provider_keys(&state.db, &state.crypto, &provider_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn add_provider_key(state: tauri::State<'_, Arc<AppState>>, provider_id: String, label: String, plaintext: String) -> CmdResult<String> {
    store::add_provider_key(&state.db, &state.crypto, &provider_id, &label, &plaintext)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn delete_provider_key(state: tauri::State<'_, Arc<AppState>>, key_id: String) -> CmdResult<()> {
    store::delete_provider_key(&state.db, &key_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn disable_provider_key(state: tauri::State<'_, Arc<AppState>>, key_id: String) -> CmdResult<()> {
    store::mark_key_disabled(&state.db, &key_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn enable_provider_key(state: tauri::State<'_, Arc<AppState>>, key_id: String) -> CmdResult<()> {
    store::mark_key_active(&state.db, &key_id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn list_routes(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<RouteRuleDto>> {
    store::list_routes(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn list_logs(
    state: tauri::State<'_, Arc<AppState>>,
    page: Option<i64>,
    page_size: Option<i64>,
    protocol: Option<String>,
    success: Option<bool>,
    search: Option<String>,
) -> CmdResult<LogPage> {
    let q = ListLogsQuery {
        page: page.unwrap_or(1),
        page_size: page_size.unwrap_or(50),
        protocol: protocol.filter(|s| !s.is_empty()),
        success,
        search: search
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string()),
    };
    store::list_logs_paged(&state.db, &q).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn clear_logs(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<()> {
    store::clear_logs(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn clear_expired_logs(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<i64> {
    store::clear_expired_logs(&state.db).await.map(|n| n as i64).map_err(|e| e.to_string())
}
#[tauri::command]
async fn get_settings(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<SettingsRow> {
    store::get_settings(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn update_settings(
    state: tauri::State<'_, Arc<AppState>>,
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
async fn restart_gateway(sup: tauri::State<'_, GatewaySupervisor>) -> CmdResult<String> {
    sup.restart_from_settings().await
}
/// 头部状态灯探活：读 supervisor 当前实际监听地址，Rust 侧 reqwest 探 /health，
/// 绕开 webview 的 CORS 限制。task 为 None（端口被占/从未绑成功）直接判离线。
#[tauri::command]
async fn check_gateway_health(sup: tauri::State<'_, GatewaySupervisor>) -> CmdResult<bool> {
    // 锁仅持有到本语句结束：只 clone addr 字符串即释放，不跨 await（同 stop() 写法）。
    let addr = sup.task.lock().unwrap().as_ref().map(|t| t.addr.clone());
    match addr {
        Some(a) => Ok(probe_health(&sup.state.http, &a).await),
        None => Ok(false),
    }
}
#[tauri::command]
async fn export_config(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<ConfigSnapshot> {
    store::export_config(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn import_config(state: tauri::State<'_, Arc<AppState>>, config: String) -> CmdResult<()> {
    let snap: ConfigSnapshot = serde_json::from_str(&config).map_err(|e| e.to_string())?;
    store::import_config(&state.db, &state.crypto, &snap).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn create_provider(
    state: tauri::State<'_, Arc<AppState>>,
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
async fn update_provider(
    state: tauri::State<'_, Arc<AppState>>,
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
async fn set_provider_enabled(state: tauri::State<'_, Arc<AppState>>, id: String, enabled: bool) -> CmdResult<()> {
    store::set_provider_enabled(&state.db, &id, enabled).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn delete_provider(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_provider(&state.db, &id).await.map_err(|e| e.to_string())
}
// ===== 环境管理 =====
#[tauri::command]
async fn list_environments(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<EnvironmentDto>> {
    store::list_environments(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn create_environment(
    state: tauri::State<'_, Arc<AppState>>,
    name: String,
    headers: BTreeMap<String, String>,
) -> CmdResult<String> {
    store::create_environment(&state.db, &name, &headers)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn update_environment(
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
async fn delete_environment(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_environment(&state.db, &id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn create_route(
    state: tauri::State<'_, Arc<AppState>>,
    alias: String,
    strategy: String,
    targets: Vec<RouteTargetInput>,
) -> CmdResult<()> {
    let t: Vec<(String, String, i64)> = targets.into_iter().map(|x| (x.provider_id, x.model, x.weight)).collect();
    store::create_route(&state.db, &alias, &strategy, &t).await.map(|_| ()).map_err(|e| e.to_string())
}
#[tauri::command]
async fn update_route(
    state: tauri::State<'_, Arc<AppState>>,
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
async fn delete_route(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_route(&state.db, &id).await.map_err(|e| e.to_string())
}

// ===== OpenCode Go 订阅用量管理 =====

#[tauri::command]
async fn list_oc_accounts(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<Vec<OcAccountDto>> {
    store::list_oc_accounts(&state.db, &state.crypto).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn add_oc_account(
    state: tauri::State<'_, Arc<AppState>>,
    label: String,
    auth_cookie: String,
    workspace_id: String,
    is_default: bool,
) -> CmdResult<String> {
    store::add_oc_account(&state.db, &state.crypto, &label, &auth_cookie, &workspace_id, is_default)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn update_oc_account(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
    label: String,
    auth_cookie: Option<String>,
    workspace_id: String,
    is_default: bool,
) -> CmdResult<()> {
    store::update_oc_account(
        &state.db,
        &state.crypto,
        &id,
        &label,
        auth_cookie.as_deref(),
        &workspace_id,
        is_default,
    )
    .await
    .map_err(|e| e.to_string())
}
#[tauri::command]
async fn delete_oc_account(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::delete_oc_account(&state.db, &id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn set_default_oc_account(state: tauri::State<'_, Arc<AppState>>, id: String) -> CmdResult<()> {
    store::set_default_oc_account(&state.db, &id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn query_oc_usage(state: tauri::State<'_, Arc<AppState>>, account_id: String) -> CmdResult<OcUsageResult> {
    oc_usage::query_oc_usage(&state.db, &state.crypto, &state.oc_http, &account_id)
        .await
        .map_err(|e| e.to_string())
}

// ===== 诊断日志文件管理（tracing 文件 appender 落盘的 ai-gateway.log*）=====

#[derive(Serialize)]
struct LogFileEntry {
    name: String,
    size_bytes: u64,
    modified_ts: i64,
}

#[derive(Serialize)]
struct LogFilesInfo {
    dir: String,
    total_bytes: u64,
    files: Vec<LogFileEntry>,
}

#[derive(Serialize)]
struct ClearResult {
    removed: u64,
    freed_bytes: u64,
}

#[derive(Serialize)]
struct DataFilesInfo {
    data_dir: String,
    db_path: String,
    db_size_bytes: u64,
    key_path: String,
}

#[tauri::command]
async fn list_log_files(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<LogFilesInfo> {
    Ok(list_log_files_inner(&state.log_dir))
}

#[tauri::command]
async fn clear_log_files(
    state: tauri::State<'_, Arc<AppState>>,
    mode: String,
) -> CmdResult<ClearResult> {
    let all = mode == "all";
    // 过期模式按 settings.log_retention_days 算 cutoff；全部模式 cutoff 无意义
    let cutoff = if all {
        0
    } else {
        let days = store::get_settings(&state.db)
            .await
            .map(|s| s.log_retention_days)
            .unwrap_or(14);
        epoch_secs() - days * 86400
    };
    let (removed, freed_bytes) = purge_log_files(&state.log_dir, all, cutoff);
    Ok(ClearResult { removed, freed_bytes })
}

/// 列出 log_dir 下前缀为 ai-gateway.log 的文件（含当天正在写的 ai-gateway.log），
/// 按修改时间倒序，并累加总占用。
fn list_log_files_inner(log_dir: &std::path::Path) -> LogFilesInfo {
    let dir = log_dir.to_string_lossy().to_string();
    let mut files: Vec<LogFileEntry> = Vec::new();
    let mut total_bytes: u64 = 0;
    if let Ok(rd) = std::fs::read_dir(log_dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if !name.starts_with("ai-gateway.log") {
                continue;
            }
            if let Ok(meta) = ent.metadata() {
                let size_bytes = meta.len();
                let modified_ts = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                total_bytes += size_bytes;
                files.push(LogFileEntry { name, size_bytes, modified_ts });
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.modified_ts));
    LogFilesInfo { dir, total_bytes, files }
}

// ===== 数据文件管理（数据库 / 主密钥 / 数据目录）=====

#[tauri::command]
async fn data_files_info(app: tauri::AppHandle) -> CmdResult<DataFilesInfo> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let db_path = data_dir.join("ai-gateway.db");
    let key_path = data_dir.join("master.key");
    let db_size_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
    Ok(DataFilesInfo {
        data_dir: data_dir.to_string_lossy().to_string(),
        db_path: db_path.to_string_lossy().to_string(),
        db_size_bytes,
        key_path: key_path.to_string_lossy().to_string(),
    })
}

#[tauri::command]
async fn open_dir(path: String) -> CmdResult<()> {
    let prog = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(prog)
        .arg(&path)
        .spawn()
        .map_err(|e| format!("打开目录失败：{e}"))?;
    Ok(())
}

/// 在系统文件管理器中定位（reveal）某个文件/目录。
/// macOS 用 `open -R`：对 `.app` 这类 Bundle 目录，直接 `open` 会触发"启动应用"，
/// 改为 reveal 其中的文件可正常在 Finder 打开该目录。
#[tauri::command]
async fn reveal_path(path: String) -> CmdResult<()> {
    let res = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(&path).spawn()
    } else if cfg!(target_os = "windows") {
        std::process::Command::new("explorer").arg(format!("/select,{}", path)).spawn()
    } else {
        let parent = std::path::Path::new(&path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        std::process::Command::new("xdg-open").arg(&parent).spawn()
    };
    res.map_err(|e| format!("定位失败：{e}"))?;
    Ok(())
}

#[tauri::command]
async fn backup_db(app: tauri::AppHandle) -> CmdResult<String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let src = data_dir.join("ai-gateway.db");
    let backup_dir = data_dir.join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
    let dst = backup_dir.join(format!("ai-gateway-{}.db", epoch_secs()));
    std::fs::copy(&src, &dst).map_err(|e| format!("备份失败：{e}"))?;
    Ok(dst.to_string_lossy().to_string())
}

#[tauri::command]
async fn vacuum_db(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<()> {
    store::vacuum_db(&state.db).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn reset_all_data(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<()> {
    store::reset_all_data(&state.db).await.map_err(|e| e.to_string())
}

/// 删除归档日志文件（文件名带日期后缀 ai-gateway.log.*）；当天正在写的
/// ai-gateway.log（无后缀）一律保留。all=true 删全部归档，否则只删早于 cutoff 的。
fn purge_log_files(log_dir: &std::path::Path, all: bool, cutoff_secs: i64) -> (u64, u64) {
    let mut removed: u64 = 0;
    let mut freed: u64 = 0;
    let rd = match std::fs::read_dir(log_dir) {
        Ok(r) => r,
        Err(_) => return (0, 0),
    };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name == "ai-gateway.log" || !name.starts_with("ai-gateway.log.") {
            continue;
        }
        let meta = match ent.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !all {
            let mts = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(i64::MAX);
            if mts >= cutoff_secs {
                continue;
            }
        }
        let size = meta.len();
        if std::fs::remove_file(ent.path()).is_ok() {
            removed += 1;
            freed += size;
        }
    }
    (removed, freed)
}

fn epoch_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 初始化日志：stderr 始终输出；仅当 log_to_file 为真时，额外写入
/// `<data_dir>/logs/ai-gateway.log`（daily rolling）。在 setup 中、数据库初始化后调用
/// （log_to_file 存在 settings 表，需先有库），覆盖后续所有网关运行日志。
fn init_tracing(log_dir: &std::path::Path, log_to_file: bool) {
    use tracing_subscriber::{fmt, prelude::*, EnvFilter};

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,gateway_infra=debug"));

    let stderr_layer = fmt::layer().with_writer(std::io::stderr).with_ansi(false).with_target(true);
    if log_to_file {
        let _ = std::fs::create_dir_all(log_dir);
        let appender = tracing_appender::rolling::daily(log_dir, "ai-gateway.log");
        let (writer, guard) = tracing_appender::non_blocking(appender);
        // non-blocking worker 线程在 guard drop 时才 flush 退出；app 为常驻进程，
        // forget 使其与进程同生命周期（退出时最多丢极少量尾部缓冲，桌面端可接受）。
        std::mem::forget(guard);
        tracing_subscriber::registry()
            .with(filter)
            .with(stderr_layer)
            .with(fmt::layer().with_writer(writer).with_ansi(false).with_target(true))
            .init();
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(stderr_layer)
            .init();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_providers, usage_totals, usage_daily, usage_by_model, usage_by_provider,
            list_gateway_keys, create_gateway_key, set_gateway_key_enabled, delete_gateway_key,
            reactivate_provider_keys, list_provider_keys, add_provider_key, delete_provider_key, disable_provider_key, enable_provider_key, list_routes, list_logs, clear_logs, clear_expired_logs, get_settings, update_settings,
            export_config, import_config,
            create_provider, update_provider, set_provider_enabled, delete_provider,
            list_environments, create_environment, update_environment, delete_environment,
            create_route, update_route, delete_route,
            list_log_files, clear_log_files,
            data_files_info, open_dir, reveal_path, backup_db, vacuum_db, reset_all_data,
            restart_gateway, check_gateway_health,
            list_oc_accounts, add_oc_account, update_oc_account, delete_oc_account, set_default_oc_account, query_oc_usage
        ])
        .setup(|app| {
            // 0) 窗口装饰差异化：macOS 保留系统 traffic lights（配置已设 titleBarStyle: Overlay）；
            //    Windows/Linux 关闭系统装饰，改由前端自绘窗口控件。
            #[cfg(not(target_os = "macos"))]
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_decorations(false);
            }

            // 1) 数据目录
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let log_dir = data_dir.join("logs");

            // 2) 数据库先初始化：日志文件开关(log_to_file)存在 settings 表，需先有库才能读取
            //    （此阶段尚未挂 tracing，db 启动日志走 stderr / 丢弃；失败会作为 setup 错误抛出）
            let db_path = data_dir.join("ai-gateway.db");
            let db_path = db_path.to_str().unwrap().to_string();
            let crypto = Crypto::init(&data_dir.join("master.key"))?;
            let db_pool = tauri::async_runtime::block_on(async {
                db::init_db(&db_path, &crypto).await
            })?;

            // 3) 读 settings：日志文件开关 + 监听地址
            let (log_to_file, addr) = tauri::async_runtime::block_on(async {
                match store::get_settings(&db_pool).await {
                    Ok(s) => (s.log_to_file, format!("{}:{}", s.listen_host, s.port)),
                    Err(_) => (false, "127.0.0.1:8787".to_string()),
                }
            });

            // 4) 初始化日志：stderr 始终；仅 log_to_file 为真才写文件（默认关闭，由设置控制）
            init_tracing(&log_dir, log_to_file);
            tracing::info!(data_dir = %data_dir.display(), log_to_file, "ai-gateway 启动");

            // 启动时后台按保留天数清理：DB 过期请求日志 + 过期日志文件（不阻塞启动；失败仅告警）
            {
                let pool = db_pool.clone();
                let log_dir = log_dir.clone();
                tauri::async_runtime::spawn(async move {
                    match store::clear_expired_logs(&pool).await {
                        Ok(n) if n > 0 => tracing::info!(removed = n, "启动清理过期请求日志"),
                        Ok(_) => {}
                        Err(e) => tracing::warn!(error = %e, "启动清理过期请求日志失败"),
                    }
                    if let Ok(s) = store::get_settings(&pool).await {
                        let cutoff = epoch_secs() - s.log_retention_days * 86400;
                        let (removed, freed) = purge_log_files(&log_dir, false, cutoff);
                        if removed > 0 {
                            tracing::info!(removed, freed_bytes = freed, "启动清理过期日志文件");
                        }
                    }
                });
            }

            // 3) 共享状态
            let state = Arc::new(AppState::new(db_pool, crypto, log_dir));
            app.manage(state.clone());

            // 4) 启动内嵌网关（经 supervisor，便于运行时热重载地址/端口）
            let supervisor = GatewaySupervisor::new(state.clone());
            app.manage(supervisor.clone());
            if let Err(e) = tauri::async_runtime::block_on(supervisor.start(addr)) {
                tracing::error!(error = %e, "初始网关监听失败");
            }

            // 5) 系统托盘：显示 / 退出
            let show = MenuItem::with_id(app, "show", "显示窗口", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .tooltip("AIGateway")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            // 关闭主窗口 → 缩到托盘，保持网关后台运行
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        match event {
            // macOS：点击 Dock 图标 → 重新显示已隐藏（缩到托盘）的主窗口
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => {
                if let Some(w) = app_handle.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            RunEvent::ExitRequested { .. } => {
                if let Some(sup) = app_handle.try_state::<GatewaySupervisor>() {
                    sup.signal_shutdown();
                }
            }
            _ => {}
        }
    });
}
