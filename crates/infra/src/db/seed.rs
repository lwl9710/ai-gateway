//! 首次运行 seed 默认 OpenAI provider + 默认网关密钥。
//! 支持 env 覆盖，便于本地联调（仅在首次创建数据库时生效）：
//!   OPENAI_API_KEY —— 默认 provider 的上游密钥
//!   GATEWAY_KEY    —— 默认网关密钥（默认 gw-dev-123456）

use anyhow::Result;
use gateway_core::hash_gateway_key;
use sqlx::SqlitePool;

use crate::crypto::Crypto;
use crate::store::util::epoch_secs;

pub(super) async fn run(db: &SqlitePool, crypto: &Crypto) -> Result<()> {
    let now = epoch_secs();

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
