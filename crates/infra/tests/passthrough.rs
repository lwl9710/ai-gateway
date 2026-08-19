//! 端到端：同协议转发时客户端请求体应"原样透传"——仅 model 别名被改写为上游
//! 模型名，其余字段（含 IR 白名单之外的 cache_control / metadata / user 等）
//! 原样到达上游，不做 IR 往返重建。
//!
//! 结构：mock 上游（记录收到的 body 并回一个合法 OpenAI 响应）+ 真实网关，
//! provider.protocol 与客户端入口协议相同 → 断言上游收到的 JSON。

use std::sync::Arc;

use axum::{routing::post, Router};
use gateway_infra::crypto::Crypto;
use gateway_infra::{db, store, AppState};
use serde_json::{json, Value};

#[tokio::test]
async fn same_protocol_forwards_client_body_verbatim_except_model() {
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-passthrough-test-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-passthrough-test-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);

    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();

    // ---- mock 上游：记录 body，回最小合法响应 ----
    let received: Arc<tokio::sync::Mutex<Option<Value>>> = Arc::new(tokio::sync::Mutex::new(None));
    let received_up = received.clone();
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move |body: String| {
            let received = received_up.clone();
            async move {
                *received.lock().await = serde_json::from_str(&body).ok();
                axum::Json(json!({
                    "id": "chatcmpl-mock", "object": "chat.completion", "created": 0u64,
                    "model": "upstream-model-x",
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                }))
            }
        }),
    );
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = mock_listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(mock_listener, mock_app).await.ok(); });

    // ---- 配置：provider 指向 mock 上游 + 路由别名 passthrough-alias → upstream-model-x ----
    // base_url 不带 /chat/completions：网关 upstream_path 会自动拼接该后缀
    let provider_id = store::create_provider(&pool, "mock", "openai", &format!("http://{mock_addr}/v1"), None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "passthrough-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();

    // ---- 起网关 ----
    let state = Arc::new(AppState::new(pool, crypto, std::env::temp_dir()));
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(gw_listener, app).await.ok(); });

    // ---- 客户端请求：携带 IR 白名单之外的字段（cache_control/user/metadata） ----
    let client_body = json!({
        "model": "passthrough-alias",
        "stream": false,
        "user": "environment-user-id",
        "metadata": {"user_id": "env-meta"},
        "messages": [{
            "role": "user",
            "content": [{
                "type": "text",
                "text": "hi",
                "cache_control": {"type": "ephemeral"}
            }]
        }],
        "temperature": 0.7
    });
    let resp = reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&client_body)
        .send()
        .await
        .unwrap();

    let status = resp.status();
    let resp_body: Value = resp.json().await.unwrap_or(Value::Null);

    assert_eq!(status, 200, "网关应转发成功，resp={resp_body}");
    let got = received.lock().await.clone().expect("mock 上游应收到请求");
    // model 别名被改写为上游模型名
    assert_eq!(got["model"], "upstream-model-x", "model 应改写为上游名");
    // IR 白名单之外的字段原样到达（原样透传的核心断言）
    assert_eq!(got["user"], "environment-user-id", "user 字段应原样透传");
    assert_eq!(got["metadata"]["user_id"], "env-meta", "metadata 应原样透传");
    assert_eq!(
        got["messages"][0]["content"][0]["cache_control"],
        json!({"type": "ephemeral"}),
        "cache_control 应原样透传（IR 往返会丢）"
    );
    // 已知字段仍保真
    assert_eq!(got["temperature"], 0.7);
    assert_eq!(got["messages"][0]["content"][0]["text"], "hi");

    // 清理临时文件
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
}
