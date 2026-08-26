//! 用量记录与统计模型。

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ModelPricingRow {
    pub model: String,
    pub input_per_1k: f64,
    pub output_per_1k: f64,
    #[serde(default)]
    pub cache_creation_input_per_1k: f64,
    #[serde(default)]
    pub cache_read_input_per_1k: f64,
}

/// 一次请求的用量记录（落 usage_records）。
#[derive(Debug, Clone)]
pub struct UsageRecord {
    /// 请求到达时刻（Unix 秒），由调用方传入，见 server::record_one。
    pub ts: i64,
    pub gateway_key_id: Option<String>,
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub provider_protocol: Option<String>,
    /// 客户端请求的模型（路由别名）。
    pub model: Option<String>,
    /// 实际发给上游的模型名（按候选；前置错误未达候选时为 None）。
    pub upstream_model: Option<String>,
    pub protocol: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub cost_usd: f64,
    pub latency_ms: i64,
    pub status: i64,
    pub success: bool,
    pub stream: bool,
    pub error: Option<String>,
    /// 是否为该客户端请求的最终结果行：中间候选失败行=false，统计聚合只计 final 行。
    pub is_final: bool,
}

/// 今日用量汇总（给前端 Dashboard）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct UsageTotals {
    pub requests: i64,
    pub tokens: i64,
    /// 输入 / 输出 / 缓存（写入+命中）明细，tokens 为四列之和
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cache_creation_tokens: i64,
    pub cache_read_tokens: i64,
    pub cost_usd: f64,
    pub success_count: i64,
}

/// 每日用量点（给趋势图）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct UsageDailyPoint {
    pub day: String,
    pub requests: i64,
    pub tokens: i64,
    pub cost_usd: f64,
}

/// 分类用量（按 model / provider）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BreakdownRow {
    pub label: String,
    pub requests: i64,
    pub tokens: i64,
    pub cost_usd: f64,
}
