//! Tauri 应用装配：command 注册、setup（数据目录/DB/日志/托盘/网关监听）与事件循环。
//!
//! command 按领域拆分在 `commands/`，网关监听生命周期在 `supervisor`，日志初始化在 `bootstrap`。

mod bootstrap;
mod commands;
mod supervisor;

use std::sync::Arc;

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, RunEvent, WindowEvent,
};

use gateway_infra::{crypto::Crypto, db, server::AppState, store};

use commands::logs::purge_log_files;
use commands::util::epoch_secs;
use supervisor::GatewaySupervisor;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::usage::list_providers, commands::usage::usage_totals, commands::usage::usage_daily, commands::usage::usage_by_model, commands::usage::usage_by_provider, commands::usage::usage_models,
            commands::keys::list_gateway_keys, commands::keys::create_gateway_key, commands::keys::set_gateway_key_enabled, commands::keys::delete_gateway_key,
            commands::providers::reactivate_provider_keys, commands::providers::list_provider_keys, commands::providers::add_provider_key, commands::providers::delete_provider_key, commands::providers::disable_provider_key, commands::providers::enable_provider_key,
            commands::routes::list_routes, commands::routes::create_route, commands::routes::update_route, commands::routes::delete_route,
            commands::logs::list_logs, commands::logs::clear_logs, commands::logs::clear_expired_logs,
            commands::settings::get_settings, commands::settings::update_settings,
            commands::settings::export_config, commands::settings::import_config,
            commands::providers::create_provider, commands::providers::update_provider, commands::providers::set_provider_enabled, commands::providers::delete_provider, commands::providers::fetch_provider_models,
            commands::environments::list_environments, commands::environments::create_environment, commands::environments::update_environment, commands::environments::delete_environment,
            commands::logs::list_log_files, commands::logs::clear_log_files,
            commands::files::data_files_info, commands::files::open_dir, commands::files::reveal_path, commands::files::backup_db, commands::files::vacuum_db, commands::files::reset_all_data,
            commands::gateway::restart_gateway, commands::gateway::check_gateway_health,
            commands::subscriptions::list_subscription_accounts, commands::subscriptions::add_subscription_account, commands::subscriptions::update_subscription_account, commands::subscriptions::delete_subscription_account, commands::subscriptions::set_default_subscription_account, commands::subscriptions::query_subscription_usage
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
            let db_pool = match tauri::async_runtime::block_on(async {
                db::init_db(&db_path, &crypto).await
            }) {
                Ok(pool) => pool,
                Err(e) => {
                    // 初始化/迁移失败 = setup 失败 = 应用闪退（外层 run().expect）。此时
                    // tracing 尚未挂载、错误只进 stderr，双击启动的用户完全看不到原因：
                    // 写进数据目录固定文件留痕（保留最近一次，覆盖写）。
                    let _ = std::fs::write(
                        data_dir.join("startup-error.log"),
                        format!("db: {db_path}\nerror: {e}\n"),
                    );
                    return Err(e.into());
                }
            };

            // 3) 读 settings：日志文件开关 + 监听地址
            let (log_to_file, addr) = tauri::async_runtime::block_on(async {
                match store::get_settings(&db_pool).await {
                    Ok(s) => (s.log_to_file, format!("{}:{}", s.listen_host, s.port)),
                    Err(_) => (false, "127.0.0.1:8787".to_string()),
                }
            });

            // 4) 初始化日志：stderr 始终；仅 log_to_file 为真才写文件（默认关闭，由设置控制）
            bootstrap::init_tracing(&log_dir, log_to_file);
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
