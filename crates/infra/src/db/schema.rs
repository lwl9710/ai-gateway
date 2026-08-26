//! schema：CREATE TABLE IF NOT EXISTS + 旧库裸 ALTER 迁移补丁。
//! Phase 1 用 CREATE TABLE IF NOT EXISTS；后续切换到版本化迁移（sqlx::migrate!）。

use anyhow::Result;
use sqlx::SqlitePool;

pub(super) async fn apply(db: &SqlitePool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS providers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            protocol TEXT NOT NULL,
            base_url TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            weight INTEGER NOT NULL DEFAULT 1,
            timeout_ms INTEGER NOT NULL DEFAULT 60000,
            created_at INTEGER NOT NULL
        )",
    )
    .execute(db)
    .await?;

    // providers.environment_id（环境管理新增；列已存在则忽略错误）。
    // 必须放在 providers 的 CREATE TABLE IF NOT EXISTS 之后：全新安装时先建表再加列，
    // 顺序颠倒会导致 ALTER 静默失败、表永久缺列。
    let _ = sqlx::query("ALTER TABLE providers ADD COLUMN environment_id TEXT")
        .execute(db)
        .await;

    // 环境：命名的自定义出站请求头集合（用户自建，无内置预设）。
    // headers 为 JSON 对象字符串。
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS environments (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            headers TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )",
    )
    .execute(db)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS provider_keys (
            id TEXT PRIMARY KEY,
            provider_id TEXT NOT NULL,
            label TEXT NOT NULL,
            secret_cipher BLOB NOT NULL,
            secret_nonce BLOB NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            usage_count INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            FOREIGN KEY (provider_id) REFERENCES providers(id) ON DELETE CASCADE
        )",
    )
    .execute(db)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS gateway_keys (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            key_hash TEXT NOT NULL,
            prefix TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL
        )",
    )
    .execute(db)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS route_rules (
            id TEXT PRIMARY KEY,
            alias TEXT NOT NULL UNIQUE,
            strategy TEXT NOT NULL DEFAULT 'fallback',
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL
        )",
    )
    .execute(db)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS route_targets (
            id TEXT PRIMARY KEY,
            rule_id TEXT NOT NULL,
            provider_id TEXT NOT NULL,
            model TEXT NOT NULL,
            weight INTEGER NOT NULL DEFAULT 1,
            position INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            FOREIGN KEY (rule_id) REFERENCES route_rules(id) ON DELETE CASCADE
        )",
    )
    .execute(db)
    .await?;

    // provider_keys.cooldown_until（Phase 3 新增；列已存在则忽略错误）
    let _ = sqlx::query("ALTER TABLE provider_keys ADD COLUMN cooldown_until INTEGER")
        .execute(db)
        .await;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS model_pricing (
            id TEXT PRIMARY KEY,
            model TEXT NOT NULL UNIQUE,
            input_per_1k REAL NOT NULL,
            output_per_1k REAL NOT NULL,
            cache_creation_input_per_1k REAL NOT NULL DEFAULT 0,
            cache_read_input_per_1k REAL NOT NULL DEFAULT 0,
            currency TEXT NOT NULL DEFAULT 'USD',
            updated_at INTEGER NOT NULL
        )",
    )
    .execute(db)
    .await?;
    // 旧版本库（建表时无 cache 单价列）补列。
    let _ = sqlx::query("ALTER TABLE model_pricing ADD COLUMN cache_creation_input_per_1k REAL NOT NULL DEFAULT 0")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE model_pricing ADD COLUMN cache_read_input_per_1k REAL NOT NULL DEFAULT 0")
        .execute(db)
        .await;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS usage_records (
            id TEXT PRIMARY KEY,
            ts INTEGER NOT NULL,
            gateway_key_id TEXT,
            provider_id TEXT,
            provider_name TEXT,
            provider_protocol TEXT,
            model TEXT,
            protocol TEXT,
            prompt_tokens INTEGER NOT NULL DEFAULT 0,
            completion_tokens INTEGER NOT NULL DEFAULT 0,
            cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
            cache_read_tokens INTEGER NOT NULL DEFAULT 0,
            cost_usd REAL NOT NULL DEFAULT 0,
            latency_ms INTEGER NOT NULL DEFAULT 0,
            status INTEGER NOT NULL DEFAULT 0,
            success INTEGER NOT NULL DEFAULT 0,
            stream INTEGER NOT NULL DEFAULT 0,
            error TEXT
        )",
    )
    .execute(db)
    .await?;
    // 为旧版本库（建表时无此列）补列。必须在 CREATE TABLE 之后执行：
    // 首次建库时表尚不存在，提前 ALTER 会静默失败，导致全新安装的表永久缺
    // provider_protocol 列，所有引用该列的 SQL（record_usage / list_logs）报 no such column。
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN provider_protocol TEXT")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN error TEXT")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN cache_creation_tokens INTEGER NOT NULL DEFAULT 0")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN cache_read_tokens INTEGER NOT NULL DEFAULT 0")
        .execute(db)
        .await;
    // 候选级记录（Phase 5）：model 列语义变为「客户端请求的模型（别名）」，
    // upstream_model 存实际发给上游的模型名；is_final=1 表示该客户端请求的最终结果行
    // （中间候选失败行为 0）。旧行默认 is_final=1、upstream_model 为 NULL，统计口径无缝兼容。
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN upstream_model TEXT")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN is_final INTEGER NOT NULL DEFAULT 1")
        .execute(db)
        .await;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY DEFAULT 1,
            listen_host TEXT NOT NULL DEFAULT '127.0.0.1',
            port INTEGER NOT NULL DEFAULT 8787,
            log_body INTEGER NOT NULL DEFAULT 0,
            log_retention_days INTEGER NOT NULL DEFAULT 14,
            key_cooldown_enabled INTEGER NOT NULL DEFAULT 1,
            log_to_file INTEGER NOT NULL DEFAULT 0,
            retry_max INTEGER NOT NULL DEFAULT 2,
            retry_base_ms INTEGER NOT NULL DEFAULT 500,
            health_check_interval_secs INTEGER NOT NULL DEFAULT 30
        )",
    )
    .execute(db)
    .await?;

    // settings.key_cooldown_enabled（新增；列已存在则忽略错误）
    let _ = sqlx::query("ALTER TABLE settings ADD COLUMN key_cooldown_enabled INTEGER NOT NULL DEFAULT 1")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE settings ADD COLUMN log_to_file INTEGER NOT NULL DEFAULT 0")
        .execute(db)
        .await;
    // 重试与指数退避（5xx/超时/网络错时同候选重试；429 走冷却不重试，见 server::policy）。
    let _ = sqlx::query("ALTER TABLE settings ADD COLUMN retry_max INTEGER NOT NULL DEFAULT 2")
        .execute(db)
        .await;
    let _ = sqlx::query("ALTER TABLE settings ADD COLUMN retry_base_ms INTEGER NOT NULL DEFAULT 500")
        .execute(db)
        .await;
    // 头部状态灯探活间隔（秒，默认 30）：纯前端轮询消费。
    let _ = sqlx::query("ALTER TABLE settings ADD COLUMN health_check_interval_secs INTEGER NOT NULL DEFAULT 30")
        .execute(db)
        .await;

    // 订阅账号（多平台统一：opencode / kimi）：credential 用 AES-256-GCM 加密落盘（同 provider_keys 范式），
    // 非敏感平台字段（如 opencode 的 workspace_id）放 credential_meta 明文 JSON，list 免解密展示。
    // 用量查询频率低（用户点按钮触发），上次查询的快照内联在本行（last_snapshot 为
    // {"data","groups","extra"} JSON），list 一次查全即可展示，免 JOIN / 免独立 cache 表。
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS subscription_accounts (
            id TEXT PRIMARY KEY,
            platform TEXT NOT NULL,
            label TEXT NOT NULL,
            credential_cipher BLOB NOT NULL,
            credential_nonce BLOB NOT NULL,
            credential_meta TEXT NOT NULL DEFAULT '{}',
            is_default INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            last_query_at INTEGER,
            last_query_ok INTEGER,
            last_error TEXT,
            last_snapshot TEXT
        )",
    )
    .execute(db)
    .await?;
    // 默认账号「每平台唯一」：部分唯一索引，每个 platform 下只允许一行 is_default=1
    let _ = sqlx::query(
        "CREATE UNIQUE INDEX IF NOT EXISTS subscription_accounts_single_default ON subscription_accounts(platform) WHERE is_default = 1",
    )
    .execute(db)
    .await;

    // 旧版 oc_accounts（OpenCode 单平台）→ subscription_accounts 数据迁移：
    // 探测旧表存在才迁移；INSERT OR IGNORE 幂等，迁移成功才 DROP（失败保留旧表下次启动重试）。
    let has_oc: bool = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='oc_accounts'",
    )
    .fetch_one(db)
    .await
    .unwrap_or(0)
        > 0;
    if has_oc {
        let mut tx = db.begin().await?;
        // 旧 last_data/last_groups 两列合成新 last_snapshot 单 JSON 列（SQLite JSON1，sqlx bundled 自带）；
        // 旧 group 形状 {name,percent,reset_in_sec,reset_text,status} 是 UsageGroup 子集，原样兼容。
        sqlx::query(
            "INSERT OR IGNORE INTO subscription_accounts
             (id, platform, label, credential_cipher, credential_nonce, credential_meta,
              is_default, created_at, updated_at, last_query_at, last_query_ok, last_error, last_snapshot)
             SELECT id, 'opencode', label, auth_cookie_cipher, auth_cookie_nonce,
                    json_object('workspace_id', workspace_id),
                    is_default, created_at, updated_at, last_query_at, last_query_ok, last_error,
                    CASE WHEN last_data IS NULL AND last_groups IS NULL THEN NULL
                         ELSE json_object('data', COALESCE(last_data,''), 'groups', json(COALESCE(last_groups,'[]')), 'extra', json_object())
                    END
             FROM oc_accounts",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query("DROP TABLE oc_accounts").execute(&mut *tx).await?;
        tx.commit().await?;
    }

    // least-used 路由策略按 (provider_id, COALESCE(upstream_model, model)) 聚合 usage_records
    // 累计用量；provider_id 前缀可用此索引缩小扫描范围（COALESCE 表达式本身不走索引，
    // 单机日志量下可接受，不为表达式另建索引）。
    let _ = sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_usage_provider_model ON usage_records(provider_id, model)",
    )
    .execute(db)
    .await;

    // 日志分页 ORDER BY ts DESC 与保留期清理 DELETE WHERE ts < 都按时间过滤，
    // 无索引时全表扫描。
    let _ = sqlx::query("CREATE INDEX IF NOT EXISTS idx_usage_ts ON usage_records(ts)")
        .execute(db)
        .await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    /// 旧版 oc_accounts（OpenCode 单平台）→ subscription_accounts 的容错迁移：
    /// 数据完整搬移（含快照合成）、旧表删除、二次执行幂等。
    #[tokio::test]
    async fn migrates_oc_accounts_into_subscription_accounts() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE oc_accounts (
                id TEXT PRIMARY KEY, label TEXT NOT NULL,
                auth_cookie_cipher BLOB NOT NULL, auth_cookie_nonce BLOB NOT NULL,
                workspace_id TEXT NOT NULL, is_default INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                last_query_at INTEGER, last_query_ok INTEGER, last_error TEXT,
                last_data TEXT, last_groups TEXT)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO oc_accounts
             (id,label,auth_cookie_cipher,auth_cookie_nonce,workspace_id,is_default,created_at,updated_at,last_query_at,last_query_ok,last_data,last_groups)
             VALUES ('oc-1','主账号',x'00',x'00','wrk_abc',1,111,222,333,1,'滚动 40%',
                     '[{\"name\":\"rolling\",\"percent\":40,\"reset_in_sec\":null,\"reset_text\":null,\"status\":null}]')",
        )
        .execute(&pool)
        .await
        .unwrap();

        apply(&pool).await.unwrap();

        let row: (String, String, String, bool, Option<String>) = sqlx::query_as(
            "SELECT platform, label, credential_meta, is_default, last_snapshot
             FROM subscription_accounts WHERE id = 'oc-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.0, "opencode");
        assert_eq!(row.1, "主账号");
        assert!(row.2.contains("wrk_abc"), "workspace_id 应进 credential_meta");
        assert!(row.3, "默认标记应保留");
        let snap = row.4.expect("last_data/last_groups 应合成 last_snapshot");
        assert!(snap.contains("滚动 40%"));
        assert!(snap.contains("rolling"), "旧 group JSON 应原样嵌入");

        let has_oc: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='oc_accounts'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(has_oc, 0, "迁移成功后旧表应删除");

        // 二次执行幂等：不报错、不重复插入
        apply(&pool).await.unwrap();
        let cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subscription_accounts")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(cnt, 1);
    }
}
