//! 订阅账号 CRUD（多平台统一；credential 加密落盘，同 provider_keys 范式）。

use std::collections::BTreeMap;

use anyhow::Result;
use regex::Regex;
use sqlx::SqlitePool;

use crate::crypto::Crypto;
use crate::models::{SubscriptionAccountDto, SubscriptionAccountRow, SubscriptionPlatform, UsageSnapshot};

use super::util::{epoch_nanos, epoch_secs, mask_secret};

/// workspace_id 校验（移植 example `_ACCOUNT_ID_RE`）：
/// 1-64 位，仅字母/数字/下划线/连字符，首位须字母/数字，大小写敏感。
/// 必须锚定 ^...$：is_match 是任意位置搜索，不锚定时 "../../etc/passwd" 等串也能通过，
/// 而 fetcher 会把它直接拼进 https://opencode.ai/workspace/{id}/go。
pub(super) fn valid_workspace_id(id: &str) -> bool {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$").unwrap());
    re.is_match(id)
}

/// 按平台校验凭据与 meta；返回归一化后的 meta（opencode 取 workspace_id）。
fn validate_subscription_credential(
    platform: SubscriptionPlatform,
    credential: Option<&str>,
    meta: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    match platform {
        SubscriptionPlatform::Opencode => {
            let workspace_id = meta.get("workspace_id").map(String::as_str).unwrap_or("");
            if !valid_workspace_id(workspace_id) {
                return Err(anyhow::anyhow!(
                    "workspace_id 非法：仅允许 1-64 位字母/数字/下划线/连字符，首位须为字母或数字"
                ));
            }
            // 与 kimi/volcengine 对齐：新增/覆盖时拒绝空凭据，避免入库后查询才报"凭证已失效"
            if let Some(c) = credential {
                if c.trim().is_empty() {
                    return Err(anyhow::anyhow!("认证 Cookie 不能为空"));
                }
            }
            Ok(BTreeMap::from([(
                "workspace_id".to_string(),
                workspace_id.to_string(),
            )]))
        }
        SubscriptionPlatform::Kimi => {
            // 编辑时 credential=None 表示保留原密文，此处只校验新增/覆盖的场景
            if let Some(c) = credential {
                if c.trim().is_empty() {
                    return Err(anyhow::anyhow!("Bearer Token 不能为空"));
                }
            }
            Ok(BTreeMap::new())
        }
        SubscriptionPlatform::Volcengine => {
            // 编辑时 credential=None 表示保留原密文，此处只校验新增/覆盖的场景
            if let Some(c) = credential {
                if c.trim().is_empty() {
                    return Err(anyhow::anyhow!("控制台 Cookie 不能为空"));
                }
            }
            Ok(BTreeMap::new())
        }
    }
}

/// 列出全部订阅账号（含掩码凭据 + 上次查询快照），供前端展示。
pub async fn list_subscription_accounts(
    db: &SqlitePool,
    crypto: &Crypto,
) -> Result<Vec<SubscriptionAccountDto>> {
    let rows = sqlx::query_as::<_, SubscriptionAccountRow>(
        "SELECT id, platform, label, credential_cipher, credential_nonce, credential_meta, is_default,
                created_at, updated_at, last_query_at, last_query_ok, last_error, last_snapshot
         FROM subscription_accounts ORDER BY platform, is_default DESC, created_at",
    )
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let masked = crypto
            .decrypt(&r.credential_cipher, &r.credential_nonce)
            .ok()
            .and_then(|b| mask_secret(&String::from_utf8_lossy(&b)));
        let snapshot = r
            .last_snapshot
            .as_deref()
            .and_then(|s| serde_json::from_str::<UsageSnapshot>(s).ok());
        out.push(SubscriptionAccountDto {
            id: r.id,
            platform: r.platform,
            label: r.label,
            meta: serde_json::from_str(&r.credential_meta).unwrap_or_default(),
            is_default: r.is_default,
            created_at: r.created_at,
            updated_at: r.updated_at,
            last_query_at: r.last_query_at,
            last_query_ok: r.last_query_ok,
            last_error: r.last_error,
            last_data: snapshot.as_ref().map(|s| s.data.clone()),
            last_groups: snapshot.as_ref().map(|s| s.groups.clone()),
            last_extra: snapshot.map(|s| s.extra),
            masked_credential: masked,
        });
    }
    Ok(out)
}

/// 新增订阅账号；is_default=true 时先清同平台旧默认。返回新 id。
pub async fn add_subscription_account(
    db: &SqlitePool,
    crypto: &Crypto,
    platform: &str,
    label: &str,
    credential: &str,
    meta: &BTreeMap<String, String>,
    is_default: bool,
) -> Result<String> {
    let platform = SubscriptionPlatform::parse(platform)
        .ok_or_else(|| anyhow::anyhow!("未知平台：{platform}"))?;
    let meta = validate_subscription_credential(platform, Some(credential), meta)?;
    let (cipher, nonce) = crypto.encrypt(credential.as_bytes())?;
    let meta_json = serde_json::to_string(&meta)?;
    let id = format!("sa-{}", epoch_nanos());
    let now = epoch_secs();
    let label = label.trim();
    let label = if label.is_empty() { "默认" } else { label };

    let mut tx = db.begin().await?;
    if is_default {
        sqlx::query("UPDATE subscription_accounts SET is_default = 0 WHERE platform = ?")
            .bind(platform.as_str())
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO subscription_accounts
         (id,platform,label,credential_cipher,credential_nonce,credential_meta,is_default,created_at,updated_at)
         VALUES (?,?,?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(platform.as_str())
    .bind(label)
    .bind(&cipher)
    .bind(&nonce)
    .bind(&meta_json)
    .bind(is_default)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// 编辑订阅账号；credential=Some 时重新加密覆盖，None 时保留原密文。平台不可变。
pub async fn update_subscription_account(
    db: &SqlitePool,
    crypto: &Crypto,
    id: &str,
    label: &str,
    credential: Option<&str>,
    meta: &BTreeMap<String, String>,
    is_default: bool,
) -> Result<()> {
    let row = get_subscription_account_row(db, id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("账号不存在"))?;
    let platform = SubscriptionPlatform::parse(&row.platform)
        .ok_or_else(|| anyhow::anyhow!("未知平台：{}", row.platform))?;
    let meta = validate_subscription_credential(platform, credential, meta)?;
    let meta_json = serde_json::to_string(&meta)?;
    let now = epoch_secs();
    let label = label.trim();
    let label = if label.is_empty() { "默认" } else { label };

    let mut tx = db.begin().await?;
    if is_default {
        sqlx::query(
            "UPDATE subscription_accounts SET is_default = 0 WHERE platform = ? AND id <> ?",
        )
        .bind(platform.as_str())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    match credential {
        Some(c) => {
            let (cipher, nonce) = crypto.encrypt(c.as_bytes())?;
            let res = sqlx::query(
                "UPDATE subscription_accounts SET label=?, credential_cipher=?, credential_nonce=?,
                 credential_meta=?, is_default=?, updated_at=? WHERE id=?",
            )
            .bind(label)
            .bind(&cipher)
            .bind(&nonce)
            .bind(&meta_json)
            .bind(is_default)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            // 上面存在性读取在事务外：窗口期行被删时 UPDATE 影响 0 行，若照常提交
            // 会给前端"已更新"的假成功。事务将被丢弃（回滚）。
            if res.rows_affected() == 0 {
                anyhow::bail!("账号不存在");
            }
        }
        None => {
            let res = sqlx::query(
                "UPDATE subscription_accounts SET label=?, credential_meta=?, is_default=?, updated_at=? WHERE id=?",
            )
            .bind(label)
            .bind(&meta_json)
            .bind(is_default)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            if res.rows_affected() == 0 {
                anyhow::bail!("账号不存在");
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

pub async fn delete_subscription_account(db: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM subscription_accounts WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// 设默认：事务内先清同平台默认再置目标（受按平台唯一索引约束）。
pub(super) async fn set_default_subscription_account_inner(db: &SqlitePool, id: &str) -> Result<()> {
    let platform: Option<(String,)> =
        sqlx::query_as("SELECT platform FROM subscription_accounts WHERE id = ?")
            .bind(id)
            .fetch_optional(db)
            .await?;
    let Some((platform,)) = platform else {
        return Err(anyhow::anyhow!("账号不存在"));
    };
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE subscription_accounts SET is_default = 0 WHERE platform = ?")
        .bind(&platform)
        .execute(&mut *tx)
        .await?;
    let res = sqlx::query("UPDATE subscription_accounts SET is_default = 1, updated_at = ? WHERE id = ?")
        .bind(epoch_secs())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if res.rows_affected() == 0 {
        // 同上：存在性读取与 UPDATE 之间的窗口期行被删，提交前归一为"账号不存在"
        anyhow::bail!("账号不存在");
    }
    tx.commit().await?;
    Ok(())
}

pub async fn set_default_subscription_account(db: &SqlitePool, id: &str) -> Result<()> {
    set_default_subscription_account_inner(db, id).await
}

/// 取账号原始行（含密文），仅供 query_subscription_usage 内部用。
pub async fn get_subscription_account_row(
    db: &SqlitePool,
    id: &str,
) -> Result<Option<SubscriptionAccountRow>> {
    Ok(sqlx::query_as::<_, SubscriptionAccountRow>(
        "SELECT id, platform, label, credential_cipher, credential_nonce, credential_meta, is_default,
                created_at, updated_at, last_query_at, last_query_ok, last_error, last_snapshot
         FROM subscription_accounts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// 落库上次查询的结果快照；snapshot=None（查询失败）时 COALESCE 保留旧快照。
/// last_query_at 与快照同生命周期：失败时一并保留旧值——它是前端倒计时的折算基准
/// （reset_in_sec 相对"快照生成时刻"），若失败时刷新成失败时刻，基准与快照错位会让
/// 倒计时偏长（窗口实际已重置仍显示有余量）。"最后尝试时间"无处展示，不另存。
pub async fn update_subscription_last_query(
    db: &SqlitePool,
    id: &str,
    ok: bool,
    error: Option<&str>,
    snapshot_json: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "UPDATE subscription_accounts SET last_query_at = COALESCE(?, last_query_at),
         last_query_ok = ?, last_error = ?, last_snapshot = COALESCE(?, last_snapshot) WHERE id = ?",
    )
    .bind(if ok { Some(epoch_secs()) } else { None })
    .bind(ok)
    .bind(error)
    .bind(snapshot_json)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}
