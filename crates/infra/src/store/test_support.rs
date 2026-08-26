//! 测试共享的内存库建表 helper（与 db.rs 保持一致的仅测试需要的列）。

use sqlx::SqlitePool;

pub(super) async fn models_schema(pool: &SqlitePool) {
    // 与 db.rs 保持一致的建表（仅测试需要的列）
    for stmt in [
        "CREATE TABLE providers (id TEXT PRIMARY KEY, name TEXT NOT NULL, protocol TEXT NOT NULL,
         base_url TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, weight INTEGER NOT NULL DEFAULT 1,
         timeout_ms INTEGER NOT NULL DEFAULT 60000, environment_id TEXT, created_at INTEGER NOT NULL)",
        "CREATE TABLE route_rules (id TEXT PRIMARY KEY, alias TEXT NOT NULL UNIQUE,
         strategy TEXT NOT NULL DEFAULT 'fallback', enabled INTEGER NOT NULL DEFAULT 1,
         created_at INTEGER NOT NULL)",
        "CREATE TABLE route_targets (id TEXT PRIMARY KEY, rule_id TEXT NOT NULL, provider_id TEXT NOT NULL,
         model TEXT NOT NULL, weight INTEGER NOT NULL DEFAULT 1, position INTEGER NOT NULL DEFAULT 0,
         created_at INTEGER NOT NULL)",
        // least-used 聚合按 (provider_id, model, success) 查 usage_records
        "CREATE TABLE usage_records (id TEXT PRIMARY KEY, provider_id TEXT, model TEXT, upstream_model TEXT, success INTEGER NOT NULL DEFAULT 0, is_final INTEGER NOT NULL DEFAULT 1)",
    ] {
        sqlx::query(stmt).execute(pool).await.unwrap();
    }
}
