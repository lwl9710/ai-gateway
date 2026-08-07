use std::sync::Arc;

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, RunEvent, WindowEvent,
};
use tokio::sync::watch;

use gateway_infra::{
    crypto::Crypto, db,
    models::{BreakdownRow, ConfigSnapshot, GatewayKeyDto, ListLogsQuery, LogPage, ProviderDto, RouteRuleDto, RouteTargetInput, SettingsRow, UsageDailyPoint, UsageTotals},
    run_gateway, server::AppState, store,
};

type CmdResult<T> = Result<T, String>;

/// 关闭信号：触发网关优雅停机。
struct GatewayShutdown(watch::Sender<bool>);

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
async fn set_provider_key(state: tauri::State<'_, Arc<AppState>>, provider_id: String, plaintext: String) -> CmdResult<()> {
    store::set_provider_key(&state.db, &state.crypto, &provider_id, &plaintext)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn reactivate_provider_keys(state: tauri::State<'_, Arc<AppState>>, provider_id: String) -> CmdResult<()> {
    store::reactivate_provider_keys(&state.db, &provider_id).await.map_err(|e| e.to_string())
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
async fn update_settings(
    state: tauri::State<'_, Arc<AppState>>,
    listen_host: String,
    port: i64,
    log_body: bool,
    log_retention_days: i64,
) -> CmdResult<()> {
    store::update_settings(&state.db, &listen_host, port, log_body, log_retention_days)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn export_config(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<ConfigSnapshot> {
    store::export_config(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn import_config(state: tauri::State<'_, Arc<AppState>>, config: String) -> CmdResult<()> {
    let snap: ConfigSnapshot = serde_json::from_str(&config).map_err(|e| e.to_string())?;
    store::import_config(&state.db, &snap).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn create_provider(
    state: tauri::State<'_, Arc<AppState>>,
    name: String,
    protocol: String,
    base_url: String,
) -> CmdResult<String> {
    store::create_provider(&state.db, &name, &protocol, &base_url)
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
) -> CmdResult<()> {
    store::update_provider(&state.db, &id, &name, &protocol, &base_url, weight, timeout_ms)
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,gateway_infra=debug")),
        )
        .init();

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_providers, usage_totals, usage_daily, usage_by_model, usage_by_provider,
            list_gateway_keys, create_gateway_key, set_gateway_key_enabled, delete_gateway_key,
            set_provider_key, reactivate_provider_keys, list_routes, list_logs, clear_logs, clear_expired_logs, get_settings, update_settings,
            export_config, import_config,
            create_provider, update_provider, set_provider_enabled, delete_provider,
            create_route, update_route, delete_route
        ])
        .setup(|app| {
            // 1) 数据库：app_data_dir/ai-gateway.db
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("ai-gateway.db");
            let db_path = db_path.to_str().unwrap().to_string();

            // 2) 加密（主密钥存 app_data_dir/master.key）+ 建库 + seed
            let crypto = Crypto::init(&data_dir.join("master.key"))?;
            let db_pool = tauri::async_runtime::block_on(async {
                db::init_db(&db_path, &crypto).await
            })?;

            // 启动时后台按保留天数清理过期请求日志（不阻塞启动；失败仅告警）
            {
                let pool = db_pool.clone();
                tauri::async_runtime::spawn(async move {
                    match store::clear_expired_logs(&pool).await {
                        Ok(n) if n > 0 => tracing::info!(removed = n, "启动清理过期请求日志"),
                        Ok(_) => {}
                        Err(e) => tracing::warn!(error = %e, "启动清理过期请求日志失败"),
                    }
                });
            }

            // 读 settings 取监听地址
            let addr = tauri::async_runtime::block_on(async {
                match store::get_settings(&db_pool).await {
                    Ok(s) => format!("{}:{}", s.listen_host, s.port),
                    Err(_) => "127.0.0.1:8787".to_string(),
                }
            });

            // 3) 共享状态
            let state = Arc::new(AppState::new(db_pool, crypto));
            app.manage(state.clone());

            // 4) 启动内嵌网关
            let (tx, rx) = watch::channel(false);
            app.manage(GatewayShutdown(tx));
            tauri::async_runtime::spawn(async move {
                run_gateway(state, rx, addr).await;
            });

            // 5) 系统托盘：显示 / 退出
            let show = MenuItem::with_id(app, "show", "显示窗口", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .tooltip("AI Gateway")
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
        if let RunEvent::ExitRequested { .. } = event {
            if let Some(gs) = app_handle.try_state::<GatewayShutdown>() {
                let _ = gs.0.send(true);
            }
        }
    });
}
