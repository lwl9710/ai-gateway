//! 网关监听生命周期托管（运行时热重载地址/端口）。

use std::sync::{Arc, Mutex};

use tokio::net::TcpListener;
use tokio::sync::watch;

use gateway_infra::{serve_gateway, server::AppState, store};

struct GatewayTask {
    shutdown_tx: watch::Sender<bool>,
    join: tauri::async_runtime::JoinHandle<()>,
    addr: String,
}

/// 托管网关监听：持有当前监听的关停信号 + 任务句柄 + 地址，支持运行时重启。
/// 单实例放入 Tauri managed state；内部用 Mutex 可变，无需重复 manage 同类型。
#[derive(Clone)]
pub(crate) struct GatewaySupervisor {
    pub(crate) state: Arc<AppState>,
    task: Arc<Mutex<Option<GatewayTask>>>,
    /// 重启流程（读地址→停→起，含失败回退）全程持锁串行化：并发 restart 的
    /// stop/start 交错会把彼此的关停句柄覆盖丢失，留下无法停止的孤儿监听。
    restart_lock: Arc<tokio::sync::Mutex<()>>,
}

impl GatewaySupervisor {
    pub(crate) fn new(state: Arc<AppState>) -> Self {
        Self {
            state,
            task: Arc::new(Mutex::new(None)),
            restart_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// 绑定 listener → 起 serve 任务 → 记录句柄。绑定失败返回 Err（不影响既有监听）。
    pub(crate) async fn start(&self, addr: String) -> Result<(), String> {
        // 防御：已有监听时先停再覆盖，避免句柄被覆盖后旧监听孤儿化
        // （正常流程 restart 已先 stop，这里兜底绕过 restart 的调用方）。
        self.stop().await;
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

    /// 触发优雅停机并限时等待旧任务结束。优雅停机会等**所有**在途连接（典型负载是
    /// 数分钟的 SSE 长流），无限等会让 restart_gateway 挂死、且旧端口停 accept 到新端口
    /// bind 之间全网关不可用；端口随 shutdown 信号即释放，限时 3s 足够重绑，超时放弃
    /// 等待不阻止进程退出（旧任务 drain 完自行结束）。
    pub(crate) async fn stop(&self) {
        // 锁仅持有到本语句结束；take 出句柄后立即释放，不跨 await
        let prev = self.task.lock().unwrap().take();
        if let Some(t) = prev {
            let _ = t.shutdown_tx.send(true);
            // 3s 内未退出时保留 abort 兜底：旧任务要等全部在途连接结束才退（SSE 长流 +
            // timeout_ms=0 时可能永不退），句柄被丢弃后僵尸任务连同连接/旁路写库会无限
            // 驻留、多次重启累积；再给 60s 硬期限，到期强制 abort。
            // AbortHandle 可脱离 JoinHandle 单独持有/移动，正好用于延迟强杀
            let abort = t.join.inner().abort_handle();
            if tokio::time::timeout(std::time::Duration::from_secs(3), t.join)
                .await
                .is_err()
            {
                tracing::warn!("gateway drain 超时（可能仍有长流式连接），放弃等待旧任务退出");
                let _ = tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    abort.abort();
                });
            }
        }
    }

    /// 读最新 settings → 停旧 → 起新；新地址绑定失败则回退旧地址。
    pub(crate) async fn restart_from_settings(&self) -> Result<String, String> {
        let _guard = self.restart_lock.lock().await;
        let new_addr = store::get_settings(&self.state.db)
            .await
            .map(|s| format!("{}:{}", s.listen_host, s.port))
            .unwrap_or_else(|_| "127.0.0.1:8787".to_string());
        let old_addr = self.listening_addr();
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

    /// 当前实际监听地址（None = 端口被占/从未绑成功）。
    /// 锁仅持有到本语句结束：只 clone addr 字符串即释放，不跨 await（同 stop() 写法）。
    pub(crate) fn listening_addr(&self) -> Option<String> {
        self.task.lock().unwrap().as_ref().map(|t| t.addr.clone())
    }

    /// 应用退出时仅发信号（不等 drain）。
    pub(crate) fn signal_shutdown(&self) {
        if let Some(t) = self.task.lock().unwrap().as_ref() {
            let _ = t.shutdown_tx.send(true);
        }
    }
}
