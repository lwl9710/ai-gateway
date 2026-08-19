//! SQLite 持久化：连接池、schema、首次 seed。
//! Phase 1 用 CREATE TABLE IF NOT EXISTS；后续切换到版本化迁移（sqlx::migrate!）。

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use gateway_core::hash_gateway_key;
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};

use crate::crypto::Crypto;

pub async fn init_db(path: &str, crypto: &Crypto) -> Result<SqlitePool> {
    // Windows 路径反斜杠 → 正斜杠，避免破坏 sqlite: URL
    let norm = path.replace('\\', "/");
    let url = format!("sqlite://{norm}?mode=rwc");
    // 仅在数据库文件不存在（首次安装）时 seed 默认供应商/密钥；已有库绝不复活用户手动删除的配置。
    // 须在 connect（mode=rwc 会自动建文件）之前判断。
    let is_new = !std::path::Path::new(path).exists();
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await?;
    // WAL：读写不互斥，多连接并发写小事务（usage_records 每请求一条）几乎不再碰锁。
    // journal_mode 持久化在库文件里，设一次即可，重复执行也无害。
    let _ = sqlx::query("PRAGMA journal_mode=WAL")
        .execute(&pool)
        .await?;
    schema(&pool).await?;
    if is_new {
        seed(&pool, crypto).await?;
    }
    Ok(pool)
}

async fn schema(db: &SqlitePool) -> Result<()> {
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
    // 重试与指数退避（5xx/超时/网络错时同候选重试；429 走冷却不重试，见 server.rs）。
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

    // OpenCode Go 订阅账号：auth_cookie 用 AES-256-GCM 加密落盘（同 provider_keys 范式）。
    // 用量查询频率低（用户点按钮触发），上次查询的快照内联在本行，list 一次查全即可展示，
    // 免 JOIN / 免独立 cache 表。last_groups 存 serde_json 序列化的用量组数组字符串。
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS oc_accounts (
            id TEXT PRIMARY KEY,
            label TEXT NOT NULL,
            auth_cookie_cipher BLOB NOT NULL,
            auth_cookie_nonce BLOB NOT NULL,
            workspace_id TEXT NOT NULL,
            is_default INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            last_query_at INTEGER,
            last_query_ok INTEGER,
            last_error TEXT,
            last_data TEXT,
            last_groups TEXT
        )",
    )
    .execute(db)
    .await?;
    // 默认账号唯一：部分唯一索引，允许多行 is_default=0 但只允许一行 is_default=1
    let _ = sqlx::query(
        "CREATE UNIQUE INDEX IF NOT EXISTS oc_accounts_single_default ON oc_accounts(is_default) WHERE is_default = 1",
    )
    .execute(db)
    .await;

    // least-used 路由策略按 (provider_id, model) 聚合 usage_records 累计用量，
    // 建组合索引避免每次路由全表扫描。
    let _ = sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_usage_provider_model ON usage_records(provider_id, model)",
    )
    .execute(db)
    .await;

    Ok(())
}

/// 首次运行 seed 默认 OpenAI provider + 默认网关密钥。
/// 支持 env 覆盖，便于本地联调（仅在首次创建数据库时生效）：
///   OPENAI_API_KEY —— 默认 provider 的上游密钥
///   GATEWAY_KEY    —— 默认网关密钥（默认 gw-dev-123456）
async fn seed(db: &SqlitePool, crypto: &Crypto) -> Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    // 默认设置行
    sqlx::query("INSERT OR IGNORE INTO settings (id) VALUES (1)")
        .execute(db)
        .await?;

    // 默认 provider：OpenAI（base_url 可用 OPENAI_BASE_URL 覆盖，便于联调 / 兼容端点）
    let base_url =
        std::env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
    sqlx::query(
        "INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at)
         VALUES ('p-openai','OpenAI','openai',?,1,1,60000,?)
         ON CONFLICT(id) DO UPDATE SET base_url=excluded.base_url",
    )
    .bind(&base_url)
    .bind(now)
    .execute(db)
    .await?;

    // 默认 provider key（每次启动用当前 OPENAI_API_KEY 重新加密，方便联调）
    let api_key = std::env::var("OPENAI_API_KEY")
        .unwrap_or_else(|_| "sk-replace-me".to_string());
    let (cipher, nonce) = crypto.encrypt(api_key.as_bytes())?;
    sqlx::query(
        "INSERT INTO provider_keys (id,provider_id,label,secret_cipher,secret_nonce,status,usage_count,created_at)
         VALUES ('pk-default','p-openai','默认',?,?, 'active',0,?)
         ON CONFLICT(id) DO UPDATE SET secret_cipher=excluded.secret_cipher, secret_nonce=excluded.secret_nonce, status='active'",
    )
    .bind(&cipher)
    .bind(&nonce)
    .bind(now)
    .execute(db)
    .await?;

    // 默认网关密钥
    let gw = std::env::var("GATEWAY_KEY").unwrap_or_else(|_| "gw-dev-123456".to_string());
    let hash = hash_gateway_key(&gw);
    let prefix: String = gw.chars().take(7).collect();
    sqlx::query(
        "INSERT INTO gateway_keys (id,name,key_hash,prefix,enabled,created_at)
         VALUES ('gk-default','默认',?,?,1,?)
         ON CONFLICT(id) DO UPDATE SET key_hash=excluded.key_hash, prefix=excluded.prefix",
    )
    .bind(&hash)
    .bind(&prefix)
    .bind(now)
    .execute(db)
    .await?;

    // 默认路由规则示例：gpt-4o-mini -> p-openai
    sqlx::query(
        "INSERT OR IGNORE INTO route_rules (id,alias,strategy,enabled,created_at)
         VALUES ('r-default','gpt-4o-mini','fallback',1,?)",
    )
    .bind(now)
    .execute(db)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at)
         VALUES ('rt-default','r-default','p-openai','gpt-4o-mini',1,0,?)",
    )
    .bind(now)
    .execute(db)
    .await?;

    // 故障转移联调：BAD_BASE_URL 设置时，加一个死端口 provider + resilient 规则 [p-broken, p-openai]
    if let Ok(bad_url) = std::env::var("BAD_BASE_URL") {
        sqlx::query(
            "INSERT OR IGNORE INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,created_at)
             VALUES ('p-broken','Broken(死端口)','openai',?,1,0,5000,?)",
        )
        .bind(&bad_url)
        .bind(now)
        .execute(db)
        .await?;
        let (cipher, nonce) = crypto.encrypt(b"sk-broken")?;
        sqlx::query(
            "INSERT OR IGNORE INTO provider_keys (id,provider_id,label,secret_cipher,secret_nonce,status,usage_count,created_at)
             VALUES ('pk-broken','p-broken','默认',?,?, 'active',0,?)",
        )
        .bind(&cipher)
        .bind(&nonce)
        .bind(now)
        .execute(db)
        .await?;
        sqlx::query(
            "INSERT OR IGNORE INTO route_rules (id,alias,strategy,enabled,created_at)
             VALUES ('r-resilient','resilient','fallback',1,?)",
        )
        .bind(now)
        .execute(db)
        .await?;
        sqlx::query(
            "INSERT OR IGNORE INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at)
             VALUES ('rt-r1','r-resilient','p-broken','gpt-4o-mini',9,0,?)",
        )
        .bind(now)
        .execute(db)
        .await?;
        sqlx::query(
            "INSERT OR IGNORE INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at)
             VALUES ('rt-r2','r-resilient','p-openai','gpt-4o-mini',1,1,?)",
        )
        .bind(now)
        .execute(db)
        .await?;
    }

    // 内置默认模型单价（开箱即计费，可在 UI 覆盖）。
    // cache 单价仅 Anthropic prompt caching 适用（cache_creation ≈ 1.25x input，cache_read ≈ 0.1x input）。
    for (model, inp, out, cc, cr) in [
        ("gpt-4o", 0.0025, 0.01, 0.0, 0.0),
        ("gpt-4o-mini", 0.00015, 0.0006, 0.0, 0.0),
        ("claude-sonnet-4", 0.003, 0.015, 0.00375, 0.0003),
        ("claude-haiku-4", 0.001, 0.005, 0.00125, 0.0001),
        ("deepseek-chat", 0.00027, 0.0011, 0.0, 0.0),
        ("mock-model", 0.0, 0.0, 0.0, 0.0),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO model_pricing (id, model, input_per_1k, output_per_1k, cache_creation_input_per_1k, cache_read_input_per_1k, currency, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, 'USD', ?)",
        )
        .bind(format!("mp-{model}"))
        .bind(model)
        .bind(inp)
        .bind(out)
        .bind(cc)
        .bind(cr)
        .bind(now)
        .execute(db)
        .await?;
    }

    // 旧库回填：claude 系列 cache 单价此前为 0，仅当仍为默认 0 时补，避免覆盖用户自定义值。
    for (model, cc, cr) in [
        ("claude-sonnet-4", 0.00375, 0.0003),
        ("claude-haiku-4", 0.00125, 0.0001),
    ] {
        sqlx::query(
            "UPDATE model_pricing SET cache_creation_input_per_1k = ?, cache_read_input_per_1k = ?
             WHERE model = ? AND cache_creation_input_per_1k = 0 AND cache_read_input_per_1k = 0",
        )
        .bind(cc)
        .bind(cr)
        .bind(model)
        .execute(db)
        .await?;
    }

    Ok(())
}
