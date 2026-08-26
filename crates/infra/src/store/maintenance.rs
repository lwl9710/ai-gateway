//! 数据库维护：清空日志、VACUUM、在线备份、重置业务数据。

use anyhow::Result;
use sqlx::SqlitePool;

/// 清空全部请求日志。
pub async fn clear_logs(db: &SqlitePool) -> Result<()> {
    sqlx::query("DELETE FROM usage_records").execute(db).await?;
    Ok(())
}

/// 压缩数据库（VACUUM），回收已删除记录占用的空间。VACUUM 不能在事务中执行。
pub async fn vacuum_db(db: &SqlitePool) -> Result<()> {
    sqlx::query("VACUUM").execute(db).await?;
    Ok(())
}

/// 在线一致性备份到 dst（dst 必须不存在，已存在会报错——恰好防同名静默覆盖）。
/// 库以 WAL 运行且连接池常驻：std::fs::copy 裸拷主文件会丢 -wal 中未 checkpoint 的
/// 事务、撞上 checkpoint 还会撕裂页，产出静默损坏的备份；VACUUM INTO 由 SQLite
/// 产出一致性单文件快照（顺带紧凑化），也不阻塞 async runtime。
pub async fn backup_db(db: &SqlitePool, dst: &str) -> Result<()> {
    sqlx::query("VACUUM INTO ?1").bind(dst).execute(db).await?;
    Ok(())
}

/// 重置业务数据：清空供应商/密钥/路由/网关密钥/用量/单价。
/// 保留网络设置(settings)与主密钥文件(master.key)，避免重置后端口丢失连不上。
pub async fn reset_all_data(db: &SqlitePool) -> Result<()> {
    let mut tx = db.begin().await?;
    for t in ["providers", "provider_keys", "route_rules", "route_targets", "gateway_keys", "usage_records", "model_pricing", "subscription_accounts", "environments"] {
        sqlx::query(&format!("DELETE FROM {t}")).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
