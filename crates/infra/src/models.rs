//! 数据库行模型与前端 DTO。

use std::collections::BTreeMap;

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
    /// 出站请求头环境引用（NULL = 不套用环境）。
    pub environment_id: Option<String>,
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
    pub created_at: i64,
    pub cooldown_until: Option<i64>,
}

/// 供应商单把密钥的元数据视图（不含密文/明文）。
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ProviderKeyDto {
    pub id: String,
    pub label: String,
    pub status: String,
    pub usage_count: i64,
    pub created_at: i64,
    pub cooldown_until: Option<i64>,
    pub masked: Option<String>,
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
    pub weight: i64,
    pub timeout_ms: i64,
    pub environment_id: Option<String>,
    /// 环境名（LEFT JOIN 取得，未挂载为 None），卡片展示用。
    pub environment_name: Option<String>,
}

/// 环境数据库行（headers 为 JSON 对象字符串，后端内部使用）。
#[derive(Debug, FromRow)]
pub struct EnvironmentRow {
    pub id: String,
    pub name: String,
    pub headers: String,
    pub created_at: i64,
}

/// 环境前端视图：headers 已解析为 map，附引用计数。
/// 不用 FromRow（usage_count 来自标量子查询，headers 需反序列化，手工构建）。
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentDto {
    pub id: String,
    pub name: String,
    pub headers: BTreeMap<String, String>,
    pub created_at: i64,
    /// 引用该环境的供应商数（含停用，供删除前参考）。
    pub usage_count: i64,
}

/// 环境导出项（配置快照；headers 直接以 map 形态序列化）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentExport {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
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

/// `/v1/models` 的一个条目：路由别名（客户端可请求的模型名）+ 归属 provider。
/// `owned_by` 取该别名 position 最小的 target 的 provider 名，无 target 时为 None。
#[derive(Debug, FromRow)]
pub struct ModelEntryRow {
    pub id: String,
    pub created: i64,
    pub owned_by: Option<String>,
}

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
    pub model: Option<String>,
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

/// 系统设置（单行）。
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
    /// 输入 / 输出 / 缓存（写入+命中）明细，tokens 为四列之和
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cache_creation_tokens: i64,
    pub cache_read_tokens: i64,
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
    pub cache_creation_tokens: i64,
    pub cache_read_tokens: i64,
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
    /// 出站环境引用（导出文件无此字段时取 None）。
    #[serde(default)]
    pub environment_id: Option<String>,
}

/// 配置快照（导入/导出；不含任何密钥）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub version: u32,
    pub providers: Vec<ProviderExport>,
    pub routes: Vec<RouteRuleDto>,
    pub settings: SettingsRow,
    pub pricing: Vec<ModelPricingRow>,
    /// 订阅账号导出项（剥离 auth_cookie；旧导出文件无此字段时取空，向后兼容）。
    #[serde(default)]
    pub oc_accounts: Vec<OcAccountExport>,
    /// 环境导出项（导出文件无此字段时取空）。
    #[serde(default)]
    pub environments: Vec<EnvironmentExport>,
}

/// 路由目标输入（前端创建/编辑路由时传入）。
#[derive(Debug, Clone, Deserialize)]
pub struct RouteTargetInput {
    pub provider_id: String,
    pub model: String,
    pub weight: i64,
}

// ===== OpenCode Go 订阅用量 =====

/// 单组用量展示项（rolling / weekly / monthly）。
/// `reset_in_sec` 来自内联 JSON（精确秒数）；`reset_text` 来自 DOM 兜底
/// （页面上「重置于 X 天 Y 小时」原文），二者至少一个为 None 时由展示方回退。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcUsageGroup {
    pub name: String,
    pub percent: i64,
    pub reset_in_sec: Option<i64>,
    pub reset_text: Option<String>,
    pub status: Option<String>,
}

/// 一次用量查询的结果（对齐 example 项目的 response 形状 + 带 groups 明细）。
#[derive(Debug, Clone, Serialize)]
pub struct OcUsageResult {
    pub success: bool,
    pub reason: String,
    pub data: String,
    pub groups: Vec<OcUsageGroup>,
}

/// OpenCode 账号数据库行（含密文/nonce，仅供后端内部使用，不暴露给前端）。
#[derive(Debug, FromRow)]
pub struct OcAccountRow {
    pub id: String,
    pub label: String,
    pub auth_cookie_cipher: Vec<u8>,
    pub auth_cookie_nonce: Vec<u8>,
    pub workspace_id: String,
    pub is_default: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_query_at: Option<i64>,
    pub last_query_ok: Option<bool>,
    pub last_error: Option<String>,
    pub last_data: Option<String>,
    pub last_groups: Option<String>,
}

/// OpenCode 账号前端视图（不含密文/明文；masked_cookie 为掩码预览，
/// last_groups 已反序列化为结构体）。
#[derive(Debug, Clone, Serialize)]
pub struct OcAccountDto {
    pub id: String,
    pub label: String,
    pub workspace_id: String,
    pub is_default: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_query_at: Option<i64>,
    pub last_query_ok: Option<bool>,
    pub last_error: Option<String>,
    pub last_data: Option<String>,
    pub last_groups: Option<Vec<OcUsageGroup>>,
    pub masked_cookie: Option<String>,
}

/// 配置导出项：剥离 auth_cookie（仅元数据，导入后需在页面补凭据）。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct OcAccountExport {
    pub label: String,
    pub workspace_id: String,
    pub is_default: bool,
}
