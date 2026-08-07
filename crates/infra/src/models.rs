//! 数据库行模型与前端 DTO。

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, FromRow)]
pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub enabled: bool,
    pub weight: i64,
    pub timeout_ms: i64,
    pub created_at: i64,
}

#[derive(Debug, FromRow)]
pub struct ProviderKeyRow {
    pub id: String,
    pub provider_id: String,
    pub label: String,
    pub secret_cipher: Vec<u8>,
    pub secret_nonce: Vec<u8>,
    pub status: String,
    pub usage_count: i64,
}

#[derive(Debug, FromRow)]
pub struct GatewayKeyRow {
    pub id: String,
    pub name: String,
    pub key_hash: String,
    pub prefix: String,
    pub enabled: bool,
    pub created_at: i64,
}

/// 给前端的供应商视图（不含任何密钥明文/密文）。
#[derive(Debug, Serialize, FromRow)]
pub struct ProviderDto {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub enabled: bool,
    pub active_keys: i64,
    pub cooldown_keys: i64,
    pub disabled_keys: i64,
    pub cooldown_until: Option<i64>,
}

#[derive(Debug, FromRow)]
pub struct RouteRuleRow {
    pub id: String,
    pub alias: String,
    pub strategy: String,
    pub enabled: bool,
}

#[derive(Debug, FromRow)]
pub struct RouteTargetRow {
    pub provider_id: String,
    pub model: String,
    pub weight: i64,
    pub position: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ModelPricingRow {
    pub model: String,
    pub input_per_1k: f64,
    pub output_per_1k: f64,
}

/// 一次请求的用量记录（落 usage_records）。
#[derive(Debug, Clone)]
pub struct UsageRecord {
    pub gateway_key_id: Option<String>,
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub provider_protocol: Option<String>,
    pub model: Option<String>,
    pub protocol: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cost_usd: f64,
    pub latency_ms: i64,
    pub status: i64,
    pub success: bool,
    pub stream: bool,
    pub error: Option<String>,
}

/// 今日用量汇总（给前端 Dashboard）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct UsageTotals {
    pub requests: i64,
    pub tokens: i64,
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

/// 系统设置（单行）。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SettingsRow {
    pub listen_host: String,
    pub port: i64,
    pub log_body: bool,
    pub log_retention_days: i64,
}

/// 网关密钥视图（含用量）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct GatewayKeyDto {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub enabled: bool,
    pub created_at: i64,
    pub requests: i64,
    pub tokens: i64,
    pub cost_usd: f64,
}

/// 日志行（取自 usage_records）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct LogRow {
    pub id: String,
    pub ts: i64,
    pub gateway_key_id: Option<String>,
    pub provider_name: Option<String>,
    pub provider_protocol: Option<String>,
    pub model: Option<String>,
    pub protocol: Option<String>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cost_usd: f64,
    pub latency_ms: i64,
    pub status: i64,
    pub success: bool,
    pub stream: bool,
    pub error: Option<String>,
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

/// 分类用量（按 model / provider）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BreakdownRow {
    pub label: String,
    pub requests: i64,
    pub tokens: i64,
    pub cost_usd: f64,
}

/// 路由目标 DTO。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteTargetDto {
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
    pub weight: i64,
    pub position: i64,
}

/// 路由规则 DTO（含目标）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteRuleDto {
    pub id: String,
    pub alias: String,
    pub strategy: String,
    pub enabled: bool,
    pub targets: Vec<RouteTargetDto>,
}

/// 供应商导出项（不含密钥）。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderExport {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub enabled: bool,
    pub weight: i64,
    pub timeout_ms: i64,
}

/// 配置快照（导入/导出；不含任何密钥）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub version: u32,
    pub providers: Vec<ProviderExport>,
    pub routes: Vec<RouteRuleDto>,
    pub settings: SettingsRow,
    pub pricing: Vec<ModelPricingRow>,
}

/// 路由目标输入（前端创建/编辑路由时传入）。
#[derive(Debug, Clone, Deserialize)]
pub struct RouteTargetInput {
    pub provider_id: String,
    pub model: String,
    pub weight: i64,
}
