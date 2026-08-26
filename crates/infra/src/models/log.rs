//! 请求日志模型（取自 usage_records）。

use serde::Serialize;
use sqlx::FromRow;

/// 日志行（取自 usage_records）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct LogRow {
    pub id: String,
    pub ts: i64,
    pub gateway_key_id: Option<String>,
    pub provider_name: Option<String>,
    pub provider_protocol: Option<String>,
    /// 客户端请求的模型（路由别名）。
    pub model: Option<String>,
    /// 实际发给上游的模型名（候选级）。
    pub upstream_model: Option<String>,
    pub protocol: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cache_creation_tokens: i64,
    pub cache_read_tokens: i64,
    pub cost_usd: f64,
    pub latency_ms: i64,
    pub status: i64,
    pub success: bool,
    pub stream: bool,
    pub error: Option<String>,
    /// 是否为该客户端请求的最终结果行（false = 中间候选的失败记录）。
    pub is_final: bool,
}

/// 请求日志查询参数（分页 + 筛选）。
#[derive(Debug, Clone)]
pub struct ListLogsQuery {
    pub page: i64,
    pub page_size: i64,
    pub protocol: Option<String>,
    pub success: Option<bool>,
    pub search: Option<String>,
}

/// 分页结果（给前端）。
#[derive(Debug, Clone, Serialize)]
pub struct LogPage {
    pub list: Vec<LogRow>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}
