//! axum handler：薄壳，模型列表直接组装，聊天入口转调 forward。

use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use gateway_core::Protocol;
use serde_json::Value;

use crate::server::AppState;
use crate::store;

use super::forward::forward;

pub(super) async fn models(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    // 外部工具（Cursor / Cline / ChatBox 等）拉取模型列表：返回网关实际可路由的别名，
    // 而非写死。模型 = 启用的路由规则别名（见 resolve_candidates 的匹配逻辑）。
    let entries = store::list_models(&state.db).await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "list models failed; 返回空列表");
        Vec::new()
    });
    let data: Vec<Value> = entries
        .into_iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id,
                "object": "model",
                "created": m.created,
                "owned_by": m.owned_by.unwrap_or_else(|| "gateway".to_string()),
            })
        })
        .collect();
    let body = serde_json::json!({ "object": "list", "data": data });
    ([(header::CONTENT_TYPE, "application/json")], body.to_string())
}

pub(super) async fn chat_completions(
    state: State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward(state, headers, body, Protocol::Openai).await
}

pub(super) async fn messages(
    state: State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward(state, headers, body, Protocol::Anthropic).await
}
