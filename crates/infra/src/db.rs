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
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await?;
    schema(&pool).await?;
    seed(&pool, crypto).await?;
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
    // usage_records.provider_protocol（后续新增；列已存在则忽略）
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN provider_protocol TEXT")
        .execute(db)
        .await;
    // usage_records.error（失败原因；列已存在则忽略错误）
    let _ = sqlx::query("ALTER TABLE usage_records ADD COLUMN error TEXT")
        .execute(db)
        .await;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS model_pricing (
            id TEXT PRIMARY KEY,
            model TEXT NOT NULL UNIQUE,
            input_per_1k REAL NOT NULL,
            output_per_1k REAL NOT NULL,
            currency TEXT NOT NULL DEFAULT 'USD',
            updated_at INTEGER NOT NULL
        )",
    )
    .execute(db)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS usage_records (
            id TEXT PRIMARY KEY,
            ts INTEGER NOT NULL,
            gateway_key_id TEXT,
            provider_id TEXT,
            provider_name TEXT,
            model TEXT,
            protocol TEXT,
            prompt_tokens INTEGER NOT NULL DEFAULT 0,
            completion_tokens INTEGER NOT NULL DEFAULT 0,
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
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY DEFAULT 1,
            listen_host TEXT NOT NULL DEFAULT '127.0.0.1',
            port INTEGER NOT NULL DEFAULT 8787,
            log_body INTEGER NOT NULL DEFAULT 0,
            log_retention_days INTEGER NOT NULL DEFAULT 14
        )",
    )
    .execute(db)
    .await?;

    Ok(())
}

/// 首次运行 seed 默认 OpenAI provider + 默认网关密钥。
/// 支持 env 覆盖，便于本地联调：
///   OPENAI_API_KEY —— 默认 provider 的上游密钥（每次启动以当前值加密入库）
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

    // 内置默认模型单价（开箱即计费，可在 UI 覆盖）
    for (model, inp, out) in [
        ("gpt-4o", 0.0025, 0.01),
        ("gpt-4o-mini", 0.00015, 0.0006),
        ("claude-sonnet-4", 0.003, 0.015),
        ("claude-haiku-4", 0.001, 0.005),
        ("deepseek-chat", 0.00027, 0.0011),
        ("mock-model", 0.0, 0.0),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO model_pricing (id, model, input_per_1k, output_per_1k, currency, updated_at)
             VALUES (?, ?, ?, ?, 'USD', ?)",
        )
        .bind(format!("mp-{model}"))
        .bind(model)
        .bind(inp)
        .bind(out)
        .bind(now)
        .execute(db)
        .await?;
    }

    Ok(())
}
