//! 数据文件与目录 command：数据库/主密钥信息、打开/定位目录、备份/压缩/重置。

use serde::Serialize;
use std::sync::Arc;
use tauri::Manager;

use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::{CmdResult, epoch_millis};

#[derive(Serialize)]
pub struct DataFilesInfo {
    data_dir: String,
    db_path: String,
    db_size_bytes: u64,
    key_path: String,
}

#[tauri::command]
pub async fn data_files_info(app: tauri::AppHandle) -> CmdResult<DataFilesInfo> {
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

/// 路径预校验：命令参数来自 webview，不能直接交给 open/explorer/xdg-open——
/// macOS 的 `open` 还接受 URL 与任意已注册 scheme。canonicalize 要求路径真实存在，
/// URL 形态的串会被自然拒绝；顺带消除 ../ 与符号链接歧义。
fn resolve_local_path(path: &str) -> Result<std::path::PathBuf, String> {
    let p = std::fs::canonicalize(path).map_err(|_| format!("路径不存在或不可访问：{path}"))?;
    Ok(strip_verbatim_prefix(p))
}

/// Windows 上 canonicalize 返回 verbatim 路径（`\\?\C:\...` / `\\?\UNC\server\share\...`），
/// explorer.exe 与 Shell API 不认该前缀会静默打不开窗口。剥离成普通形态后再交给子进程；
/// 非该前缀（含 macOS/Linux）原样返回。仅去前缀、不做其他重规范化。
fn strip_verbatim_prefix(p: std::path::PathBuf) -> std::path::PathBuf {
    let s = p.as_os_str().to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        std::path::PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        std::path::PathBuf::from(rest.to_string())
    } else {
        p
    }
}

#[tauri::command]
pub async fn open_dir(path: String) -> CmdResult<()> {
    let path = resolve_local_path(&path)?;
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
pub async fn reveal_path(path: String) -> CmdResult<()> {
    let path = resolve_local_path(&path)?;
    let res = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(&path).spawn()
    } else if cfg!(target_os = "windows") {
        std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()
    } else {
        let parent = path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| path.clone());
        std::process::Command::new("xdg-open").arg(&parent).spawn()
    };
    res.map_err(|e| format!("定位失败：{e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn backup_db(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
) -> CmdResult<String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let backup_dir = data_dir.join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
    // 毫秒级命名：秒级同名会在连点时静默覆盖前一份；VACUUM INTO 对已存在文件报错，
    // 双保险防覆盖。
    let dst = backup_dir.join(format!("ai-gateway-{}.db", epoch_millis()));
    store::backup_db(&state.db, &dst.to_string_lossy())
        .await
        .map_err(|e| format!("备份失败：{e}"))?;
    Ok(dst.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn vacuum_db(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<()> {
    store::vacuum_db(&state.db).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reset_all_data(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<()> {
    store::reset_all_data(&state.db).await.map_err(|e| e.to_string())
}
