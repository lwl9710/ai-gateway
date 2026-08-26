//! 网关密钥模型（客户端调用网关所用密钥）。

use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, FromRow)]
pub struct GatewayKeyRow {
    pub id: String,
    pub name: String,
    pub key_hash: String,
    pub prefix: String,
    pub enabled: bool,
    pub created_at: i64,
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
