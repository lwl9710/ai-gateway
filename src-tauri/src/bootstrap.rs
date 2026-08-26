//! 启动装配辅助：日志初始化。

/// 初始化日志：stderr 始终输出；仅当 log_to_file 为真时，额外写入
/// `<data_dir>/logs/ai-gateway.log`（daily rolling）。在 setup 中、数据库初始化后调用
/// （log_to_file 存在 settings 表，需先有库），覆盖后续所有网关运行日志。
pub(crate) fn init_tracing(log_dir: &std::path::Path, log_to_file: bool) {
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
