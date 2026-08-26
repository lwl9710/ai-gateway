//! 供应商与供应商密钥模型。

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
