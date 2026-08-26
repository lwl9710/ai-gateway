//! SQLite 持久化：连接池初始化、schema（`schema.rs`）、首次 seed（`seed.rs`）。

mod schema;
mod seed;

use anyhow::Result;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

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
    schema::apply(&pool).await?;
    if is_new {
        seed::run(&pool, crypto).await?;
    }
    Ok(pool)
}
