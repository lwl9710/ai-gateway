//! 网关生命周期 command：重启与探活。

use gateway_infra::server::probe_health;

use super::util::CmdResult;
use crate::supervisor::GatewaySupervisor;

#[tauri::command]
pub async fn restart_gateway(sup: tauri::State<'_, GatewaySupervisor>) -> CmdResult<String> {
    sup.restart_from_settings().await
}

/// 头部状态灯探活：读 supervisor 当前实际监听地址，Rust 侧 reqwest 探 /health，
/// 绕开 webview 的 CORS 限制。task 为 None（端口被占/从未绑成功）直接判离线。
#[tauri::command]
pub async fn check_gateway_health(sup: tauri::State<'_, GatewaySupervisor>) -> CmdResult<bool> {
    match sup.listening_addr() {
        Some(a) => Ok(probe_health(&sup.state.http, &a).await),
        None => Ok(false),
    }
}
