//! 订阅账号与订阅用量模型（多平台统一）。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// 订阅平台枚举：DB 存 as_str()，serde snake_case。
/// 各平台查询方式由 usage 模块的适配器实现（opencode 抓页面 / kimi、volcengine JSON API）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionPlatform {
    Opencode,
    Kimi,
    Volcengine,
}

impl SubscriptionPlatform {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Opencode => "opencode",
            Self::Kimi => "kimi",
            Self::Volcengine => "volcengine",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "opencode" => Some(Self::Opencode),
            "kimi" => Some(Self::Kimi),
            "volcengine" => Some(Self::Volcengine),
            _ => None,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Opencode => "OpenCode Go",
            Self::Kimi => "Kimi",
            Self::Volcengine => "火山方舟",
        }
    }
}

/// 单组用量展示项（旧 OcUsageGroup 的超集；label/detail 缺省兼容旧缓存 JSON）。
/// `name` 为机器名（rolling/weekly/monthly/period/window_xxx），`label` 为后端给的展示名。
/// `reset_in_sec` 为查询时刻算出的相对秒数；`reset_text` 为兜底原文，二者至少一个为 None 时由展示方回退。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageGroup {
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub percent: i64,
    /// 数值明细（kimi: "已用 6 / 100，剩余 94"；opencode 无）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub reset_in_sec: Option<i64>,
    pub reset_text: Option<String>,
    pub status: Option<String>,
}

/// 平台附加信息（kimi: membership_level/region/parallel_limit/auth_scope 等机器键，前端映射中文）。
pub type UsageExtra = BTreeMap<String, String>;

/// 一次用量查询的结果（字段名与旧 OcUsageResult 对齐 + extra，前端平滑迁移）。
#[derive(Debug, Clone, Serialize)]
pub struct SubscriptionUsageResult {
    pub success: bool,
    pub reason: String,
    pub data: String,
    pub groups: Vec<UsageGroup>,
    pub extra: UsageExtra,
}

/// 落库快照（subscription_accounts.last_snapshot 列的 JSON 形状）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageSnapshot {
    pub data: String,
    #[serde(default)]
    pub groups: Vec<UsageGroup>,
    #[serde(default)]
    pub extra: UsageExtra,
}

/// 订阅账号数据库行（含密文/nonce，仅供后端内部使用，不暴露给前端）。
/// credential 为纯密钥明文（opencode 的 auth cookie / kimi 的 bearer token）；
/// 非敏感平台字段（如 opencode 的 workspace_id）放 credential_meta 明文 JSON，list 免解密展示。
#[derive(Debug, FromRow)]
pub struct SubscriptionAccountRow {
    pub id: String,
    pub platform: String,
    pub label: String,
    pub credential_cipher: Vec<u8>,
    pub credential_nonce: Vec<u8>,
    pub credential_meta: String,
    pub is_default: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_query_at: Option<i64>,
    pub last_query_ok: Option<bool>,
    pub last_error: Option<String>,
    pub last_snapshot: Option<String>,
}

/// 订阅账号前端视图（不含密文/明文；masked_credential 为掩码预览，
/// last_snapshot 已反序列化并拆回 last_data/last_groups/last_extra 三字段，与旧 OcAccountDto 同形）。
#[derive(Debug, Clone, Serialize)]
pub struct SubscriptionAccountDto {
    pub id: String,
    pub platform: String,
    pub label: String,
    /// 非敏感平台字段（opencode: {"workspace_id": "..."}；kimi: {}）
    pub meta: BTreeMap<String, String>,
    pub is_default: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_query_at: Option<i64>,
    pub last_query_ok: Option<bool>,
    pub last_error: Option<String>,
    pub last_data: Option<String>,
    pub last_groups: Option<Vec<UsageGroup>>,
    pub last_extra: Option<UsageExtra>,
    pub masked_credential: Option<String>,
}

/// 配置导出项：剥离凭据（仅元数据，导入后需在页面补凭据）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionAccountExport {
    pub platform: String,
    pub label: String,
    #[serde(default)]
    pub meta: BTreeMap<String, String>,
    pub is_default: bool,
}

/// 旧版导出文件的 OpenCode 账号项：仅保留用于反序列化旧导出文件，导入时转为 opencode 订阅账号。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcAccountExport {
    pub label: String,
    pub workspace_id: String,
    pub is_default: bool,
}
