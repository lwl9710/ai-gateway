//! 请求日志：分页查询（含筛选）与过期清理。

use anyhow::Result;
use sqlx::SqlitePool;

use crate::models::{ListLogsQuery, LogPage, LogRow};

use super::settings::get_settings;
use super::util::epoch_secs;

/// 给日志分页查询追加筛选条件（protocol / success / search）。
fn push_log_filters(qb: &mut sqlx::QueryBuilder<'_, sqlx::Sqlite>, q: &ListLogsQuery) {
    if let Some(p) = &q.protocol {
        qb.push(" AND protocol = ").push_bind(p.clone());
    }
    if let Some(s) = q.success {
        qb.push(" AND success = ").push_bind(s as i64);
    }
    if let Some(s) = &q.search {
        let like = format!("%{s}%");
        qb.push(" AND (model LIKE ")
            .push_bind(like.clone())
            .push(" OR upstream_model LIKE ")
            .push_bind(like.clone())
            .push(" OR provider_name LIKE ")
            .push_bind(like)
            .push(")");
    }
}

/// 分页查询请求日志（含筛选与总数）。
pub async fn list_logs_paged(db: &SqlitePool, q: &ListLogsQuery) -> Result<LogPage> {
    let page = q.page.max(1);
    let page_size = q.page_size.clamp(1, 500);
    let offset = (page - 1) * page_size;

    let mut cqb =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COUNT(*) FROM usage_records WHERE 1=1");
    push_log_filters(&mut cqb, q);
    let (total,): (i64,) = cqb.build_query_as::<(i64,)>().fetch_one(db).await?;

    let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT id, ts, gateway_key_id, provider_name, provider_protocol, model, upstream_model, protocol,
                prompt_tokens, completion_tokens, cache_creation_tokens, cache_read_tokens,
                cost_usd, latency_ms, status, success, stream, error, is_final
         FROM usage_records WHERE 1=1",
    );
    push_log_filters(&mut qb, q);
    qb.push(" ORDER BY ts DESC, id DESC LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind(offset);
    let list: Vec<LogRow> = qb.build_query_as::<LogRow>().fetch_all(db).await?;

    Ok(LogPage { list, total, page, page_size })
}

/// 按设置里的保留天数清理过期日志，返回删除行数。
pub async fn clear_expired_logs(db: &SqlitePool) -> Result<u64> {
    let s = get_settings(db).await?;
    let cutoff = epoch_secs() - s.log_retention_days * 86400;
    let r = sqlx::query("DELETE FROM usage_records WHERE ts < ?")
        .bind(cutoff)
        .execute(db)
        .await?;
    Ok(r.rows_affected())
}
