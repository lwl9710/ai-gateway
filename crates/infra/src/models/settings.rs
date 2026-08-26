//! 系统设置模型（单行）。

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SettingsRow {
    pub listen_host: String,
    pub port: i64,
    pub log_body: bool,
    pub log_retention_days: i64,
    #[serde(default = "default_true")]
    pub key_cooldown_enabled: bool,
    #[serde(default)]
    pub log_to_file: bool,
    /// 同候选重试次数上限（5xx/超时/网络错时重试；429 走冷却不重试）。
    #[serde(default = "default_retry_max")]
    pub retry_max: i64,
    /// 指数退避基数（毫秒），第 k 次重试等待 retry_base_ms * 2^(k-1)。
    #[serde(default = "default_retry_base_ms")]
    pub retry_base_ms: i64,
    /// 头部状态灯的网关探活间隔（秒），仅前端轮询消费，Rust 侧只透传存储。
    #[serde(default = "default_health_check_interval_secs")]
    pub health_check_interval_secs: i64,
}

fn default_true() -> bool {
    true
}

fn default_retry_max() -> i64 {
    2
}

fn default_retry_base_ms() -> i64 {
    500
}

fn default_health_check_interval_secs() -> i64 {
    30
}
