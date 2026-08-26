//! 路由规则与目标模型。

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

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

/// 路由目标输入（前端创建/编辑路由时传入）。
#[derive(Debug, Clone, Deserialize)]
pub struct RouteTargetInput {
    pub provider_id: String,
    pub model: String,
    pub weight: i64,
}
