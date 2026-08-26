//! 日志 command：DB 请求日志分页/清理 + 磁盘日志文件列表/清理。

use serde::Serialize;
use std::sync::Arc;

use gateway_infra::models::{ListLogsQuery, LogPage};
use gateway_infra::server::AppState;
use gateway_infra::store;

use super::util::{CmdResult, epoch_secs};

#[tauri::command]
pub async fn list_logs(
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
pub async fn clear_logs(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<()> {
    store::clear_logs(&state.db).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn clear_expired_logs(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<i64> {
    store::clear_expired_logs(&state.db).await.map(|n| n as i64).map_err(|e| e.to_string())
}

// ===== 诊断日志文件管理（tracing 文件 appender 落盘的 ai-gateway.log*）=====

#[derive(Serialize)]
pub struct LogFileEntry {
    name: String,
    size_bytes: u64,
    modified_ts: i64,
}

#[derive(Serialize)]
pub struct LogFilesInfo {
    dir: String,
    total_bytes: u64,
    files: Vec<LogFileEntry>,
}

#[derive(Serialize)]
pub struct ClearResult {
    removed: u64,
    freed_bytes: u64,
}

#[tauri::command]
pub async fn list_log_files(state: tauri::State<'_, Arc<AppState>>) -> CmdResult<LogFilesInfo> {
    Ok(list_log_files_inner(&state.log_dir))
}

#[tauri::command]
pub async fn clear_log_files(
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

/// 删除归档日志文件（文件名带日期后缀 ai-gateway.log.*）；当天正在写的
/// ai-gateway.log（无后缀）一律保留。all=true 删全部归档，否则只删早于 cutoff 的。
pub(crate) fn purge_log_files(log_dir: &std::path::Path, all: bool, cutoff_secs: i64) -> (u64, u64) {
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
