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
fn anthropic_usage_delta_overrides_start_full_prompt_measurement() {
    // Kimi 等端点：message_start 的 input_tokens 是缓存拆分前的全量 prompt 测量值，
    // message_delta 才是最终计费口径（新鲜输入 + 缓存命中，两者不重叠）。
    // delta 携带 input/cache 字段时必须覆盖 start，取 max 会保留两份大数、输入侧重复计费。
    let sse = anthropic_ev("message_start", json!({
        "type":"message_start",
        "message":{"model":"kimi-for-coding","usage":{"input_tokens":12372,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":0}}
    }))
        + &anthropic_ev("message_delta", json!({
            "type":"message_delta","delta":{"stop_reason":"end_turn"},
            "usage":{"input_tokens":157,"cache_creation_input_tokens":0,"cache_read_input_tokens":12352,"output_tokens":119}
        }))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    let usage = events.iter().find_map(|e| match e {
        ChatEvent::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let usage: Usage = usage.expect("应有 ChatEvent::Usage");
    assert_eq!(usage.prompt_tokens, 157, "delta 的拆分口径应覆盖 start 的全量测量值");
    assert_eq!(usage.cache_read_tokens, 12352);
    assert_eq!(usage.completion_tokens, 119);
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

#[test]
fn anthropic_thinking_stream_decoded_and_reencoded() {
    // 流式响应方向：thinking_delta / signature_delta 此前被 decoder 丢弃（`_ => {}`），
    // 开启思考的流整段思考内容静默消失。应解码为 ReasoningDelta/ReasoningSignature，
    // anthropic 出口重编码为 thinking_delta + signature_delta，openai 出口为
    // reasoning_content（签名无对应字段，忽略）。
    let sse = anthropic_ev("message_start", json!({"type":"message_start","message":{"model":"claude","usage":{"input_tokens":3}}}))
        + &anthropic_ev("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"思考中"}}))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig-1"}}))
        + &anthropic_ev("content_block_stop", json!({"type":"content_block_stop","index":0}))
        + &anthropic_ev("content_block_start", json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}))
        + &anthropic_ev("content_block_delta", json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hi"}}))
        + &anthropic_ev("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9}}))
        + &anthropic_ev("message_stop", json!({"type":"message_stop"}));

    let events = decode_all(Protocol::Anthropic, &sse);
    let reasoning: String = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::ReasoningDelta(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(reasoning, "思考中");
    assert!(events.iter().any(|e| matches!(e, ChatEvent::ReasoningSignature(s) if s == "sig-1")));
    assert_eq!(text_of(&events), "Hi");

    // 同协议重编码：思考内容 + 签名都要回到 SSE
    let out = encode_all(Protocol::Anthropic, events);
    assert!(out.contains("\"type\":\"thinking_delta\""));
    assert!(out.contains("思考中"));
    assert!(out.contains("\"type\":\"signature_delta\""));
    assert!(out.contains("sig-1"));
    assert!(out.contains("\"type\":\"text_delta\""));

    // 跨协议编码：reasoning_content 有值、无签名概念
    let events2 = decode_all(Protocol::Anthropic, &sse);
    let out_oai = encode_all(Protocol::Openai, events2);
    assert!(out_oai.contains("reasoning_content"));
    assert!(out_oai.contains("思考中"));
    assert!(!out_oai.contains("signature"));

    // 聚合为非流式：reasoning + signature 进 ChatResponse
    let mut col = gateway_protocols::stream::StreamCollector::new();
    for ev in decode_all(Protocol::Anthropic, &sse) {
        col.push(ev);
    }
    let cr = col.finish();
    assert_eq!(cr.reasoning.as_deref(), Some("思考中"));
    assert_eq!(cr.reasoning_signature.as_deref(), Some("sig-1"));
}

#[test]
fn anthropic_encoder_closes_thinking_block_before_tool_start() {
    // 块序回归：thinking 未显式结束就开启 tool_use 时，编码器需先补 content_block_stop
    // 再 start(tool)。Anthropic 流的 content block 是严格顺序序列化的，交错块序
    // （start(tool)…stop(tool)…stop(thinking)）会被按"当前活跃块"解析的客户端拒收。
    // 来源：OpenAI 流式（ReasoningDelta 后直接 ToolUseStart，无显式块结束）转 Anthropic。
    let events = vec![
        ChatEvent::Start { model: "claude".into() },
        ChatEvent::ReasoningDelta("先想".into()),
        ChatEvent::ReasoningSignature("sig-t".into()),
        ChatEvent::ToolUseStart { tool_index: 0, id: "t1".into(), name: "f".into() },
        ChatEvent::ToolUseDelta { tool_index: 0, fragment: "{}".into() },
        ChatEvent::ToolUseEnd { tool_index: 0 },
        ChatEvent::Finish { reason: StopReason::ToolUse },
    ];
    let out = encode_all(Protocol::Anthropic, events);
    // 解析出事件对序列，断言 stop(thinking) 先于 start(tool_use)
    let seq: Vec<(String, usize)> = {
        let mut v = Vec::new();
        for line in out.lines() {
            if !line.starts_with("data: ") {
                continue;
            }
            let d: serde_json::Value = serde_json::from_str(line[6..].trim()).unwrap();
            match d["type"].as_str() {
                Some("content_block_start") => {
                    v.push((format!("start:{}", d["content_block"]["type"].as_str().unwrap()), d["index"].as_u64().unwrap() as usize));
                }
                Some("content_block_stop") => {
                    v.push(("stop".to_string(), d["index"].as_u64().unwrap() as usize));
                }
                _ => {}
            }
        }
        v
    };
    let stop_think = seq
        .iter()
        .position(|(e, _)| e == "stop")
        .expect("thinking 块应在 tool 开始前收到 content_block_stop");
    let start_tool = seq
        .iter()
        .position(|(e, _)| e == "start:tool_use")
        .expect("tool_use 块应正常开启");
    assert!(stop_think < start_tool, "实际块序：{seq:?}");
    // 结束时不应再补多余的 thinking stop（think_index 已被 take）
    assert_eq!(seq.iter().filter(|(e, _)| e == "stop").count(), 2, "thinking 与 tool 各一次 stop：{seq:?}");
}
