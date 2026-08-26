//! 订阅用量查询（多平台统一入口）：取账号 → 解密凭据 → 按平台分发到适配器 → 落库缓存快照。
//!
//! 平台适配器：
//! - `opencode`：抓取工作区页面解析用量（HTML 抓取，需禁重定向的专用 client）。
//! - `kimi`：JSON API 直查（GET /coding/v1/usages + Bearer 令牌）。
//! - `volcengine`：控制台 JSON API 直查（POST GetCodingPlanUsage + 控制台 Cookie）。

pub mod kimi;
pub mod opencode;
pub mod volcengine;

use std::collections::BTreeMap;

use sqlx::SqlitePool;

use crate::crypto::Crypto;
use crate::models::{SubscriptionPlatform, SubscriptionUsageResult, UsageSnapshot};
use crate::store;

/// 归一化失败结果：任何业务失败统一为 success:false + reason（各平台适配器共用）。
pub(super) fn fail(reason: &str) -> SubscriptionUsageResult {
    SubscriptionUsageResult {
        success: false,
        reason: reason.to_string(),
        data: String::new(),
        groups: vec![],
        extra: Default::default(),
    }
}

/// 读取响应体并限制大小：content-length 预检 + 逐 chunk 累积封顶。`resp.text()`
/// 无上限全量入内存，异常/恶意上游可在超时窗口内灌大体量 body 占内存（各适配器
/// 有 10s 总超时兜底时间维度，这里补空间维度）。
pub(super) async fn read_body_limited(
    resp: reqwest::Response,
    limit: usize,
) -> Result<String, String> {
    let mut resp = resp;
    if let Some(len) = resp.content_length() {
        if len as usize > limit {
            return Err(format!("响应体过大（{len} 字节，超出上限 {limit} 字节）"));
        }
    }
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("读取响应失败：{e}"))?
    {
        if buf.len() + chunk.len() > limit {
            return Err(format!("响应体超出上限 {limit} 字节"));
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).map_err(|e| format!("响应不是合法 UTF-8：{e}"))
}

/// 实时查询一个订阅账号并落库缓存上次结果。任何业务失败归一为 success:false。
pub async fn query_subscription_usage(
    db: &SqlitePool,
    crypto: &Crypto,
    http: &reqwest::Client,
    oc_http: &reqwest::Client,
    account_id: &str,
) -> anyhow::Result<SubscriptionUsageResult> {
    let row = store::get_subscription_account_row(db, account_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("账号不存在"))?;
    let platform = SubscriptionPlatform::parse(&row.platform)
        .ok_or_else(|| anyhow::anyhow!("未知平台：{}", row.platform))?;
    // 解密失败单独报错（master.key 更换/库文件损坏等）：吞成空串会把问题伪装成
    // "未配置令牌/凭证已失效"，把用户引向重新贴凭据以外的排查方向。
    let secret = String::from_utf8(
        crypto
            .decrypt(&row.credential_cipher, &row.credential_nonce)
            .map_err(|e| anyhow::anyhow!("凭据解密失败（master.key 可能已更换或库损坏）：{e}"))?,
    )
    .map_err(|e| anyhow::anyhow!("凭据不是合法 UTF-8：{e}"))?;
    let meta: BTreeMap<String, String> =
        serde_json::from_str(&row.credential_meta).unwrap_or_default();

    let result = match platform {
        SubscriptionPlatform::Opencode => {
            opencode::query(
                oc_http,
                &secret,
                meta.get("workspace_id").map(String::as_str).unwrap_or(""),
            )
            .await
        }
        SubscriptionPlatform::Kimi => kimi::query(http, &secret).await,
        SubscriptionPlatform::Volcengine => volcengine::query(http, &secret).await,
    };

    // 落缓存：不阻断响应，失败仅告警。
    // 行为说明：查询失败时不覆盖旧快照与 last_query_at（update_subscription_last_query
    // 内 COALESCE 保留），前端可继续展示上次成功数据 + 本次失败原因（旧实现失败会清空
    // groups）；last_query_at 保持为"快照生成时刻"，是前端倒计时的折算基准。
    let snapshot = UsageSnapshot {
        data: result.data.clone(),
        groups: result.groups.clone(),
        extra: result.extra.clone(),
    };
    let snap_json = serde_json::to_string(&snapshot).unwrap_or_default();
    let _ = store::update_subscription_last_query(
        db,
        account_id,
        result.success,
        if result.success {
            None
        } else {
            Some(&result.reason)
        },
        if result.success {
            Some(&snap_json)
        } else {
            None
        },
    )
    .await;

    Ok(result)
}
