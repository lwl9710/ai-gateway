//! 端到端：同协议转发时客户端请求体应"原样透传"——仅 model 别名被改写为上游
//! 模型名，其余字段（含 IR 白名单之外的 cache_control / metadata / user 等）
//! 原样到达上游，不做 IR 往返重建。
//!
//! 结构：mock 上游（记录收到的 body 并回一个合法 OpenAI 响应）+ 真实网关，
//! provider.protocol 与客户端入口协议相同 → 断言上游收到的 JSON。
//! 另覆盖：流式 SSE 字节级原样转发 + 旁路用量落库；全候选失败时上游错误原样返回。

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

/// ---- stream_options.include_usage 注入（同协议透传路径）----
/// 起 mock 上游（记录每个收到的 body）+ 真实网关；OpenAI→OpenAI 流式透传时
/// 网关必须给未带 stream_options 的请求体补注入 include_usage，否则上游按规范
/// 每 chunk 回 usage:null，成功请求记 0 token；客户端已显式设置时不得覆盖。
/// tag 用于隔离并发测试的临时库文件（仅按 pid 命名会撞 route_rules 唯一约束）。
async fn spawn_gateway_with_recording_upstream(tag: &str)
-> (std::net::SocketAddr, String, Arc<tokio::sync::Mutex<Vec<Value>>>) {
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-streamopt-{tag}-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-streamopt-{tag}-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);

    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();

    let received: Arc<tokio::sync::Mutex<Vec<Value>>> = Arc::new(tokio::sync::Mutex::new(Vec::new()));
    let received_up = received.clone();
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move |body: String| {
            let received = received_up.clone();
            async move {
                if let Ok(v) = serde_json::from_str(&body) {
                    received.lock().await.push(v);
                }
                // SSE 响应：末 chunk 带 usage（include_usage 已由网关注入时真实上游才会带，
                // 这里固定带以便端到端核对网关回给客户端的 usage）
                let sse = "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-model-x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\n\
                           data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-model-x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":7,\"total_tokens\":18}}\n\n\
                           data: [DONE]\n\n";
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    sse,
                )
            }
        }),
    );
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = mock_listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(mock_listener, mock_app).await.ok(); });

    let provider_id = store::create_provider(&pool, "mock", "openai", &format!("http://{mock_addr}/v1"), None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "streamopt-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();

    let state = Arc::new(AppState::new(pool, crypto, std::env::temp_dir()));
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(gw_listener, app).await.ok(); });

    // 注意：不在此处删库——网关任务仍持有连接池，删除后同名测试互不干扰即可，
    // 临时文件由系统清理。
    (gw_addr, gw_key, received)
}

#[tokio::test]
async fn same_protocol_stream_injects_include_usage_when_absent() {
    let (gw_addr, gw_key, received) = spawn_gateway_with_recording_upstream("inject").await;
    let resp = reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({
            "model": "streamopt-alias",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .starts_with("text/event-stream"));
    let body = resp.text().await.unwrap();
    assert!(body.contains("\"usage\""), "客户端应收到末 chunk usage：{body}");

    let got = received.lock().await.last().cloned().expect("上游应收到请求");
    assert_eq!(
        got["stream_options"]["include_usage"], true,
        "透传路径应补注入 stream_options.include_usage（上游原文：{got}）"
    );
}

#[tokio::test]
async fn same_protocol_stream_respects_explicit_stream_options() {
    let (gw_addr, gw_key, received) = spawn_gateway_with_recording_upstream("respect").await;
    reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({
            "model": "streamopt-alias",
            "stream": true,
            "stream_options": {"include_usage": false},
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    let got = received.lock().await.last().cloned().expect("上游应收到请求");
    assert_eq!(
        got["stream_options"]["include_usage"], false,
        "客户端显式设置时不得覆盖：{got}"
    );

    // 非流式请求不注入 stream_options（该字段仅对流式有意义）
    reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({
            "model": "streamopt-alias",
            "stream": false,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    let got2 = received.lock().await.last().cloned().expect("上游应收到请求");
    assert!(got2.get("stream_options").is_none(), "非流式不应注入：{got2}");
}

/// 同协议流式透传：客户端收到的 SSE 字节与上游完全一致（含 id / [DONE]，
/// 不经 encoder 重编码），且旁路解析的 usage 已按上游末 chunk 落库。
#[tokio::test]
async fn same_protocol_stream_forwards_sse_bytes_verbatim_and_records_usage() {
    use axum::http::header::CONTENT_TYPE;
    use sqlx::Row;

    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-streampt-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-streampt-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();

    // 上游固定回这三段 SSE；expected 与上游字节完全一致（Rust 源码层面同字面量）
    let sse_payload = concat!(
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-model-x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-model-x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":7,\"total_tokens\":18}}\n\n",
        "data: [DONE]\n\n",
    );
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move || async move {
            (
                [(CONTENT_TYPE, "text/event-stream")],
                sse_payload.to_string(),
            )
        }),
    );
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = mock_listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(mock_listener, mock_app).await.ok(); });

    let provider_id = store::create_provider(&pool, "mock", "openai", &format!("http://{mock_addr}/v1"), None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "stream-verbatim-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();

    let state = Arc::new(AppState::new(pool.clone(), crypto, std::env::temp_dir()));
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(gw_listener, app).await.ok(); });

    let resp = reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({
            "model": "stream-verbatim-alias",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .starts_with("text/event-stream"));
    let body = resp.text().await.unwrap();
    assert_eq!(
        body, sse_payload,
        "同协议流式应字节级原样转发（含上游 id 与 [DONE]，不经 encoder 重建）"
    );

    // 旁路解析的 usage 落库（record_one 在 tx 关闭前 await，body 读完即已落库）
    let row = sqlx::query(
        "SELECT prompt_tokens, completion_tokens, success, stream FROM usage_records \
         WHERE model = 'stream-verbatim-alias' AND success = 1 ORDER BY ts DESC LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap()
    .expect("流式透传应落一条成功用量");
    assert_eq!(row.get::<i64, _>("prompt_tokens"), 11, "旁路解析应取上游 usage prompt=11");
    assert_eq!(row.get::<i64, _>("completion_tokens"), 7);
    assert_eq!(row.get::<i64, _>("stream"), 1);

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
}

/// 全候选失败：最后一个到达上游的错误（状态码 + 错误体）原样返回客户端，
/// 客户端 SDK 可解析真实上游错误格式，而非网关汇总。
#[tokio::test]
async fn all_candidates_failed_returns_last_upstream_error_verbatim() {
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-errpt-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-errpt-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();

    let error_body = r#"{"error":{"message":"rate limited, retry later","type":"rate_limit_error","code":429}}"#;
    let mock_app = Router::new().route(
        "/v1/chat/completions",
        post(move || async move {
            (
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                error_body.to_string(),
            )
        }),
    );
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = mock_listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(mock_listener, mock_app).await.ok(); });

    let provider_id = store::create_provider(&pool, "mock", "openai", &format!("http://{mock_addr}/v1"), None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "err-verbatim-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();

    let state = Arc::new(AppState::new(pool, crypto, std::env::temp_dir()));
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(gw_listener, app).await.ok(); });

    let resp = reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({"model": "err-verbatim-alias", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 429, "上游错误状态码应原样返回");
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
        "application/json"
    );
    let body = resp.text().await.unwrap();
    assert_eq!(body, error_body, "上游错误体应原样返回（网关不重写错误格式）");
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed["error"]["type"], "rate_limit_error");

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
}
