//! 用量记录：候选级上下文与落库（查单价算费用）、日志截断、tool_calls 诊断。

use std::time::Instant;

use gateway_core::Protocol;
use sqlx::SqlitePool;

use crate::models::UsageRecord;
use crate::store;

/// 用量记录上下文。
pub(super) struct RecordCtx {
    pub(super) db: SqlitePool,
    pub(super) gk_id: Option<String>,
    pub(super) key_id: Option<String>,
    pub(super) provider_id: Option<String>,
    pub(super) provider_name: Option<String>,
    pub(super) provider_protocol: Option<String>,
    /// 客户端请求的模型（路由别名）。
    pub(super) requested_model: Option<String>,
    /// 实际发给上游的模型名（前置错误未达候选时为 None）。
    pub(super) upstream_model: Option<String>,
    pub(super) protocol: Protocol,
    /// 计时起点：成功/候选级行为候选开始时刻，前置错误行为请求到达时刻。
    pub(super) started: Instant,
    /// 请求到达时刻（Unix 秒）。落库 ts 用它而非 record_one 执行时刻，
    /// 否则跨 UTC 午夜的长流式请求会算进第二天；同请求的候选级多行共享该 ts。
    pub(super) started_ts: i64,
    /// 是否启用密钥冷却（流式任务在中途失败时据此决定是否冷却，与非流式分支保持一致）。
    pub(super) cooldown_on: bool,
    /// 是否为该客户端请求的最终结果行（统计聚合只计 final 行）。
    pub(super) is_final: bool,
}

/// 记录一条用量（查单价算费用，单价按上游模型名查、回退请求别名）。
pub(super) async fn record_one(
    rc: &RecordCtx,
    success: bool,
    status: i64,
    usage: &gateway_core::Usage,
    stream: bool,
    error: Option<String>,
) {
    let pricing_model = rc.upstream_model.as_deref().or(rc.requested_model.as_deref()).unwrap_or("");
    let cost = store::get_pricing(&rc.db, pricing_model)
        .await
        .ok()
        .flatten()
        .map(|p| gateway_core::compute_cost(&p, usage))
        .unwrap_or(0.0);
    let rec = UsageRecord {
        // ts 用请求到达时刻（started_ts）：完成时刻会把跨 UTC 午夜的长流式请求记到第二天。
        ts: rc.started_ts,
        gateway_key_id: rc.gk_id.clone(),
        provider_id: rc.provider_id.clone(),
        provider_name: rc.provider_name.clone(),
        provider_protocol: rc.provider_protocol.clone(),
        model: rc.requested_model.clone(),
        upstream_model: rc.upstream_model.clone(),
        protocol: rc.protocol.as_str().to_string(),
        prompt_tokens: usage.prompt_tokens,
        completion_tokens: usage.completion_tokens,
        cache_creation_tokens: usage.cache_creation_tokens,
        cache_read_tokens: usage.cache_read_tokens,
        cost_usd: cost,
        latency_ms: rc.started.elapsed().as_millis() as i64,
        status,
        success,
        stream,
        error,
        is_final: rc.is_final,
    };
    if let Err(e) = store::record_usage(&rc.db, &rec).await {
        // 不阻断主响应，但落日志便于排查（如 schema 列缺失、磁盘/锁问题）
        tracing::warn!(
            gateway_key = ?rc.gk_id, provider = ?rc.provider_name,
            model = ?rc.requested_model, upstream_model = ?rc.upstream_model,
            error = %e, "记录请求用量失败"
        );
    }
    // 成功完成才计入密钥使用次数（故障转移中被跳过的候选不计数）
    if success {
        if let Some(kid) = &rc.key_id {
            if let Err(e) = store::incr_key_usage(&rc.db, kid).await {
                tracing::warn!(key_id = %kid, error = %e, "递增密钥使用计数失败");
            }
        }
    }
}

/// 截断字符串用于日志（避免超大响应体刷屏），UTF-8 安全。
pub(super) fn snippet(s: &str, max: usize) -> String {
    let mut t: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        t.push_str("...(truncated)");
    }
    t
}

/// 诊断客户端请求的 tool_calls 配对（兼容 OpenAI tool_calls 与 Anthropic content 块两种格式）。
/// 返回 (消息角色序列, 无响应的 tool_call_id 列表)。
pub(super) fn request_tool_diag(v: &serde_json::Value) -> (String, String) {
    let mut roles = Vec::new();
    let mut called: Vec<String> = Vec::new();
    let mut answered = std::collections::HashSet::new();
    if let Some(msgs) = v["messages"].as_array() {
        for m in msgs {
            let role = m["role"].as_str().unwrap_or("?");
            if role == "assistant" {
                // OpenAI: assistant.tool_calls[].id
                if let Some(tcs) = m["tool_calls"].as_array() {
                    for tc in tcs {
                        if let Some(id) = tc["id"].as_str() {
                            called.push(id.to_string());
                        }
                    }
                }
                // Anthropic: assistant.content[].tool_use.id
                if let Some(arr) = m["content"].as_array() {
                    for b in arr {
                        if b.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                            if let Some(id) = b["id"].as_str() {
                                called.push(id.to_string());
                            }
                        }
                    }
                }
            }
            roles.push(role.to_string());
            // OpenAI: role=tool 的 tool_call_id
            if role == "tool" {
                if let Some(id) = m["tool_call_id"].as_str() {
                    answered.insert(id.to_string());
                }
            }
            // Anthropic: 任意消息 content[].tool_result.tool_use_id
            if let Some(arr) = m["content"].as_array() {
                for b in arr {
                    if b.get("type").and_then(|t| t.as_str()) == Some("tool_result") {
                        if let Some(id) = b["tool_use_id"].as_str() {
                            answered.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }
    let dangling: Vec<&str> = called
        .iter()
        .filter(|id| !answered.contains(id.as_str()))
        .map(|s| s.as_str())
        .collect();
    let dang = if dangling.is_empty() {
        "无".to_string()
    } else {
        format!("{} 个：{}", dangling.len(), dangling.join(","))
    };
    (format!("[{}]", roles.join(",")), dang)
}
