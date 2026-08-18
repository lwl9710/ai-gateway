//! 流式转换 golden 测试：OpenAI SSE ⇄ Anthropic SSE（文本 + 工具调用增量）。

use gateway_core::{ChatEvent, Protocol, StopReason, Usage};
use gateway_protocols::stream::{decoder, encoder, SseParser};
use serde_json::{json, Value};

fn decode_all(protocol: Protocol, sse: &str) -> Vec<ChatEvent> {
    let mut p = SseParser::new();
    let mut d = decoder(protocol);
    let mut out = Vec::new();
    for ev in p.push(sse.as_bytes()) {
        out.extend(d.push(&ev));
    }
    out
}

fn encode_all(protocol: Protocol, events: Vec<ChatEvent>) -> String {
    let mut e = encoder(protocol);
    let mut s = String::new();
    for ev in events {
        for b in e.push(ev) {
            s.push_str(std::str::from_utf8(&b).unwrap());
        }
    }
    for b in e.finish() {
        s.push_str(std::str::from_utf8(&b).unwrap());
    }
    s
}

// 用 json! 构造 SSE，避免手写转义
fn openai_data(v: Value) -> String {
    format!("data: {v}\n\n")
}
fn anthropic_ev(event: &str, v: Value) -> String {
    format!("event: {event}\ndata: {v}\n\n")
}

fn text_of(events: &[ChatEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::TextDelta(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}
fn frag_of(events: &[ChatEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::ToolUseDelta { fragment, .. } => Some(fragment.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn openai_text_to_anthropic() {
    let sse = openai_data(json!({"model":"gpt-4o","choices":[{"index":0,"delta":{"role":"assistant"},"finish_reason":null}]}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{"content":"Hello"}}]}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{"content":" world"}}]}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}))
        + "data: [DONE]\n\n";

    let events = decode_all(Protocol::Openai, &sse);
    assert!(matches!(events[0], ChatEvent::Start { .. }));
    assert_eq!(text_of(&events), "Hello world");
    assert!(matches!(events.last().unwrap(), ChatEvent::Finish { reason: StopReason::Stop }));

    let out = encode_all(Protocol::Anthropic, events);
    assert!(out.contains("event: message_start"));
    assert!(out.contains("\"text\":\"Hello\""));
    assert!(out.contains("\"text\":\" world\""));
    assert!(out.contains("event: message_delta"));
    assert!(out.contains("\"stop_reason\":\"end_turn\""));
    assert!(out.contains("event: message_stop"));
}

#[test]
fn anthropic_text_to_openai() {
    let sse = anthropic_ev("message_start", json!({"type":"message_start","message":{"model":"claude","usage":{"input_tokens":3}}}))
        + &anthropic_ev("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}))
        + &anthropic_ev("content_block_stop", json!({"type":"content_block_stop","index":0}))
        + &anthropic_ev("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    assert_eq!(text_of(&events), "Hi");

    let out = encode_all(Protocol::Openai, events);
    assert!(out.contains("\"role\":\"assistant\""));
    assert!(out.contains("\"content\":\"Hi\""));
    assert!(out.contains("\"finish_reason\":\"stop\""));
    assert!(out.contains("data: [DONE]"));
}

#[test]
fn openai_tool_call_to_anthropic() {
    let args = json!({"city":"NYC"}).to_string(); // {"city":"NYC"}
    let sse = openai_data(json!({"model":"gpt-4o","choices":[{"index":0,"delta":{"role":"assistant"}}]}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"get_weather","arguments":""}}]}}]}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":args}}]}}]}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}))
        + "data: [DONE]\n\n";

    let events = decode_all(Protocol::Openai, &sse);
    assert_eq!(frag_of(&events), "{\"city\":\"NYC\"}");
    assert!(events.iter().any(|e| matches!(e,
        ChatEvent::ToolUseStart { tool_index: 0, id, name } if id == "call_1" && name == "get_weather")));

    let out = encode_all(Protocol::Anthropic, events);
    assert!(out.contains("\"type\":\"tool_use\""));
    assert!(out.contains("\"name\":\"get_weather\""));
    assert!(out.contains("\"id\":\"call_1\""));
    assert!(out.contains("input_json_delta"));
    assert!(out.contains("\"stop_reason\":\"tool_use\""));
    assert!(out.contains("content_block_stop"), "tool_use 块未关闭");
}

#[test]
fn anthropic_tool_call_to_openai() {
    let pj = json!({"x":1}).to_string(); // {"x":1}
    let sse = anthropic_ev("message_start", json!({"type":"message_start","message":{"model":"claude","usage":{"input_tokens":2}}}))
        + &anthropic_ev("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"run","input":{}}}))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":pj}}))
        + &anthropic_ev("content_block_stop", json!({"type":"content_block_stop","index":0}))
        + &anthropic_ev("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    assert_eq!(frag_of(&events), "{\"x\":1}");

    let out = encode_all(Protocol::Openai, events);
    assert!(out.contains("\"id\":\"t1\""));
    assert!(out.contains("\"name\":\"run\""));
    assert!(out.contains("\"finish_reason\":\"tool_calls\""));
}

#[test]
fn sse_parser_splits_events() {
    let mut p = SseParser::new();
    let mut got = p.push(b"event: message_start\ndata: {\"a\":1}\n\nevent: message_del");
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].event.as_deref(), Some("message_start"));
    got.extend(p.push(b"ta\ndata: {\"b\":2}\n\n"));
    assert_eq!(got.len(), 2);
    assert_eq!(got[1].data, "{\"b\":2}");
}

#[test]
fn anthropic_cache_tokens_propagated() {
    // message_start 携带 cache_creation/cache_read 字段，应被 AnthropicDecoder 带出到 ChatEvent::Usage。
    let sse = anthropic_ev("message_start", json!({
        "type":"message_start",
        "message":{"model":"claude","usage":{"input_tokens":100,"cache_creation_input_tokens":4000,"cache_read_input_tokens":8000}}
    }))
        + &anthropic_ev("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}))
        + &anthropic_ev("content_block_stop", json!({"type":"content_block_stop","index":0}))
        + &anthropic_ev("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":50}}))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    let usage = events.iter().find_map(|e| match e {
        ChatEvent::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let usage = usage.expect("应有 ChatEvent::Usage");
    assert_eq!(usage.prompt_tokens, 100);
    assert_eq!(usage.completion_tokens, 50);
    assert_eq!(usage.cache_creation_tokens, 4000);
    assert_eq!(usage.cache_read_tokens, 8000);
}

#[test]
fn anthropic_cache_absent_defaults_zero() {
    // 旧上游不返回 cache 字段时，Usage 的 cache 部分应为 0（unwrap_or 兼容）。
    let sse = anthropic_ev("message_start", json!({
        "type":"message_start","message":{"model":"claude","usage":{"input_tokens":3}}
    }))
        + &anthropic_ev("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    let usage = events.iter().find_map(|e| match e {
        ChatEvent::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let usage: Usage = usage.expect("应有 ChatEvent::Usage");
    assert_eq!(usage.cache_creation_tokens, 0);
    assert_eq!(usage.cache_read_tokens, 0);
}

#[test]
fn anthropic_usage_in_message_delta_when_start_empty() {
    // GLM 等上游把 input / cache 全放在 message_delta（message_start 不带 usage 字段），
    // 解码器应从 message_delta 补齐，否则 prompt_tokens / cache_read 会落库为 0（token 列严重偏小）。
    let sse = anthropic_ev("message_start", json!({
        "type":"message_start",
        "message":{"model":"glm-5.2","usage":{"input_tokens":0,"output_tokens":0}}
    }))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}))
        + &anthropic_ev("message_delta", json!({
            "type":"message_delta","delta":{"stop_reason":"end_turn"},
            "usage":{"input_tokens":163,"cache_read_input_tokens":13056,"output_tokens":89}
        }))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    let usage = events.iter().find_map(|e| match e {
        ChatEvent::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let usage: Usage = usage.expect("应有 ChatEvent::Usage");
    assert_eq!(usage.prompt_tokens, 163, "delta 里的 input_tokens 应被补齐");
    assert_eq!(usage.cache_read_tokens, 13056, "delta 里的 cache_read 应被补齐");
    assert_eq!(usage.completion_tokens, 89);
}

#[test]
fn anthropic_usage_start_and_delta_merged_without_double_count() {
    // 标准 Anthropic：input/cache 在 message_start，output 在 message_delta。
    // delta 不带 input/cache（None），不应覆盖 start 的值；确认修复未破坏标准路径。
    let sse = anthropic_ev("message_start", json!({
        "type":"message_start",
        "message":{"model":"claude","usage":{"input_tokens":100,"cache_read_input_tokens":8000}}
    }))
        + &anthropic_ev("message_delta", json!({
            "type":"message_delta","delta":{"stop_reason":"end_turn"},
            "usage":{"output_tokens":50}
        }))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));
    let events = decode_all(Protocol::Anthropic, &sse);
    let usage = events.iter().find_map(|e| match e {
        ChatEvent::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let usage: Usage = usage.expect("应有 ChatEvent::Usage");
    assert_eq!(usage.prompt_tokens, 100);
    assert_eq!(usage.cache_read_tokens, 8000);
    assert_eq!(usage.completion_tokens, 50);
}

#[test]
fn anthropic_encoder_delta_carries_input_and_cache_roundtrip() {
    // 客户端走 anthropic 协议：网关在 message_start 拿不到 usage（Start 时还没数据），input/cache 只能放进 message_delta。
    // 编码后再解码应能还原（依赖 decoder 的 message_delta 补读），证明客户端侧能拿到真实 input/cache 而非恒 0。
    let events = vec![
        ChatEvent::Start { model: "claude".into() },
        ChatEvent::Usage(Usage {
            prompt_tokens: 163,
            completion_tokens: 89,
            cache_read_tokens: 13056,
            ..Default::default()
        }),
        ChatEvent::Finish { reason: StopReason::Stop },
    ];
    let sse = encode_all(Protocol::Anthropic, events);
    let decoded = decode_all(Protocol::Anthropic, &sse);
    let usage = decoded.iter().find_map(|e| match e {
        ChatEvent::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let usage: Usage = usage.expect("应有 ChatEvent::Usage");
    assert_eq!(usage.prompt_tokens, 163, "encoder 应把 input 带入 message_delta 供客户端读取");
    assert_eq!(usage.completion_tokens, 89);
    assert_eq!(usage.cache_read_tokens, 13056);
}

#[test]
fn openai_stream_null_usage_ignored_final_usage_kept() {
    // OpenAI 规范：未请求 include_usage 时每个 chunk 的 usage 为 null。
    // null 不得产生全零 Usage 事件（StreamCollector last-wins 会用 0 覆盖真实值，
    // 且每 chunk 刷一行 upstream_usage 日志）；末 chunk 的真实 usage 应被采集。
    let sse = openai_data(json!({"model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Hi"},"finish_reason":null}],"usage":null}))
        + &openai_data(json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":null}))
        + &openai_data(json!({"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":7,"total_tokens":107,"prompt_tokens_details":{"cached_tokens":40}}}))
        + "data: [DONE]\n\n";

    let events = decode_all(Protocol::Openai, &sse);
    let usages: Vec<&Usage> = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::Usage(u) => Some(u),
            _ => None,
        })
        .collect();
    assert_eq!(usages.len(), 1, "usage:null 的 chunk 不应产生 Usage 事件");
    let u = usages[0];
    assert_eq!(u.prompt_tokens, 60, "prompt 应为总量减缓存命中（100-40）");
    assert_eq!(u.completion_tokens, 7);
    assert_eq!(u.cache_read_tokens, 40);
}
