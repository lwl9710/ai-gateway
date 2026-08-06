//! OpenAI 协议适配器（非流式）。
//! ingress: OpenAI 请求 → IR；egress: IR → OpenAI 请求；
//! response decode/encode: OpenAI completion ⇄ ChatResponse。

use anyhow::Result;
use gateway_core::*;
use serde_json::{json, Map, Value};

fn parse_stop(v: &Value) -> Vec<String> {
    match v.get("stop") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_content_blocks(m: &Value) -> Vec<ContentBlock> {
    let mut blocks = Vec::new();
    if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
        for tc in tcs {
            let id = tc["id"].as_str().unwrap_or("").to_string();
            let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
            let input = tc["function"]["arguments"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| Value::Object(Default::default()));
            blocks.push(ContentBlock::ToolUse { id, name, input });
        }
    }
    if let Some(content) = m.get("content") {
        match content {
            Value::String(s) => {
                if !s.is_empty() {
                    blocks.push(ContentBlock::Text(s.clone()));
                }
            }
            Value::Array(arr) => {
                let mut text = String::new();
                for part in arr {
                    if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                        if let Some(t) = part["text"].as_str() {
                            text.push_str(t);
                        }
                    }
                    // image_url 多模态：Phase 2B+ 处理
                }
                if !text.is_empty() {
                    blocks.push(ContentBlock::Text(text));
                }
            }
            _ => {}
        }
    }
    blocks
}

/// OpenAI 请求 → IR。
pub fn parse_request(v: &Value) -> Result<ChatRequest> {
    let model = v["model"].as_str().unwrap_or("").to_string();
    let stream = v["stream"].as_bool().unwrap_or(false);

    let mut system: Option<String> = None;
    let mut messages = Vec::new();
    for m in v["messages"].as_array().into_iter().flatten() {
        let role = match m["role"].as_str() {
            Some("system") => Role::System,
            Some("assistant") => Role::Assistant,
            Some("tool") => Role::Tool,
            _ => Role::User,
        };
        if role == Role::Tool {
            let tool_use_id = m["tool_call_id"].as_str().unwrap_or("").to_string();
            let content = m["content"].as_str().unwrap_or("").to_string();
            messages.push(Message {
                role,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error: false,
                }],
            });
            continue;
        }
        let content = parse_content_blocks(m);
        if role == Role::System {
            let text: String = content.iter().filter_map(|b| b.text().map(String::from)).collect();
            if !text.is_empty() {
                system = Some(match system {
                    Some(s) => s + "\n" + &text,
                    None => text,
                });
            }
        } else {
            messages.push(Message { role, content });
        }
    }

    let tools = v
        .get("tools")
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let f = t.get("function")?;
                    Some(ToolDef {
                        name: f["name"].as_str().unwrap_or("").to_string(),
                        description: f["description"].as_str().map(String::from),
                        input_schema: f.get("parameters").cloned().unwrap_or(Value::Object(Default::default())),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let params = Params {
        temperature: v["temperature"].as_f64(),
        top_p: v["top_p"].as_f64(),
        max_tokens: v["max_tokens"].as_u64().map(|n| n as u32),
        stop: parse_stop(v),
    };

    Ok(ChatRequest { model, system, messages, tools, params, stream })
}

fn concat_text(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|b| b.text().map(String::from))
        .collect::<Vec<_>>()
        .join("")
}

/// IR → OpenAI 请求。
pub fn build_request(ir: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    if let Some(sys) = &ir.system {
        messages.push(json!({"role":"system","content":sys}));
    }
    for m in &ir.messages {
        match m.role {
            Role::System => {}
            Role::User => {
                let text = concat_text(&m.content);
                if !text.is_empty() {
                    messages.push(json!({"role":"user","content":text}));
                }
                // Anthropic user 消息里的 tool_result → OpenAI role:tool
                for b in &m.content {
                    if let ContentBlock::ToolResult { tool_use_id, content, .. } = b {
                        messages.push(json!({"role":"tool","tool_call_id":tool_use_id,"content":content}));
                    }
                }
            }
            Role::Assistant => {
                let text = concat_text(&m.content);
                let tool_calls: Vec<Value> = m
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::ToolUse { id, name, input } => Some(json!({
                            "id": id, "type":"function",
                            "function":{"name":name,"arguments": input.to_string()}
                        })),
                        _ => None,
                    })
                    .collect();
                let mut msg = Map::new();
                msg.insert("role".into(), json!("assistant"));
                if !text.is_empty() {
                    msg.insert("content".into(), Value::String(text));
                }
                if !tool_calls.is_empty() {
                    msg.insert("tool_calls".into(), Value::Array(tool_calls));
                }
                messages.push(Value::Object(msg));
            }
            Role::Tool => {
                for b in &m.content {
                    if let ContentBlock::ToolResult { tool_use_id, content, .. } = b {
                        messages.push(json!({"role":"tool","tool_call_id":tool_use_id,"content":content}));
                    }
                }
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(ir.model));
    body.insert("messages".into(), Value::Array(messages));
    if let Some(t) = ir.params.temperature {
        body.insert("temperature".into(), json!(t));
    }
    if let Some(t) = ir.params.top_p {
        body.insert("top_p".into(), json!(t));
    }
    if let Some(m) = ir.params.max_tokens {
        body.insert("max_tokens".into(), json!(m));
    }
    if !ir.params.stop.is_empty() {
        body.insert("stop".into(), json!(ir.params.stop));
    }
    if !ir.tools.is_empty() {
        let tools: Vec<Value> = ir
            .tools
            .iter()
            .map(|t| {
                json!({"type":"function","function":{"name":t.name,"description":t.description,"parameters":t.input_schema}})
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    }
    if ir.stream {
        body.insert("stream".into(), json!(true));
    }
    Value::Object(body)
}

/// OpenAI completion 响应 → IR。
pub fn parse_response(v: &Value) -> Result<ChatResponse> {
    let model = v["model"].as_str().unwrap_or("").to_string();
    let choice = v["choices"].get(0);
    let mut content = Vec::new();
    if let Some(m) = choice.and_then(|c| c.get("message")) {
        if let Some(t) = m["content"].as_str() {
            if !t.is_empty() {
                content.push(ContentBlock::Text(t.to_string()));
            }
        }
        if let Some(tcs) = m["tool_calls"].as_array() {
            for tc in tcs {
                let id = tc["id"].as_str().unwrap_or("").to_string();
                let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                let input = tc["function"]["arguments"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or_else(|| Value::Object(Default::default()));
                content.push(ContentBlock::ToolUse { id, name, input });
            }
        }
    }
    let finish = match choice.and_then(|c| c["finish_reason"].as_str()) {
        Some("length") => StopReason::Length,
        Some("tool_calls") => StopReason::ToolUse,
        Some("content_filter") => StopReason::ContentFilter,
        _ => StopReason::Stop,
    };
    let usage = Usage {
        prompt_tokens: v["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
        completion_tokens: v["usage"]["completion_tokens"].as_u64().unwrap_or(0),
    };
    Ok(ChatResponse { model, content, finish_reason: finish, usage })
}

fn now_hex() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{s:x}")
}

/// IR → OpenAI completion 响应。
pub fn build_response(ir: &ChatResponse) -> Value {
    let text = concat_text(&ir.content);
    let tool_calls: Vec<Value> = ir
        .content
        .iter()
        .filter_map(|b| match b {
            ContentBlock::ToolUse { id, name, input } => Some(json!({
                "id": id, "type":"function",
                "function":{"name":name,"arguments": input.to_string()}
            })),
            _ => None,
        })
        .collect();

    let mut message = Map::new();
    message.insert("role".into(), json!("assistant"));
    if !text.is_empty() {
        message.insert("content".into(), Value::String(text));
    } else {
        message.insert("content".into(), Value::Null);
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".into(), Value::Array(tool_calls));
    }

    let finish = match ir.finish_reason {
        StopReason::Stop => "stop",
        StopReason::Length => "length",
        StopReason::ToolUse => "tool_calls",
        StopReason::ContentFilter => "content_filter",
        StopReason::StopSequence => "stop",
    };

    json!({
        "id": format!("chatcmpl-{}", now_hex()),
        "object": "chat.completion",
        "model": ir.model,
        "choices":[{"index":0,"message":Value::Object(message),"finish_reason":finish}],
        "usage":{
            "prompt_tokens": ir.usage.prompt_tokens,
            "completion_tokens": ir.usage.completion_tokens,
            "total_tokens": ir.usage.prompt_tokens + ir.usage.completion_tokens,
        }
    })
}
