//! 环境模型（命名的自定义出站请求头集合）。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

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
