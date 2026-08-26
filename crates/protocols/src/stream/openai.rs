//! OpenAI 流式编解码：SSE chunk ↔ ChatEvent。

use std::collections::HashSet;

use bytes::Bytes;
use gateway_core::{ChatEvent, StopReason, Usage};
use serde_json::{json, Value};

use super::{SseEvent, StreamDecoder, StreamEncoder, now_hex};

// ============ 解码 ============

pub struct OpenAiDecoder {
    started: bool,
    tool_seen: HashSet<usize>,
}

impl OpenAiDecoder {
    pub fn new() -> Self {
        Self { started: false, tool_seen: HashSet::new() }
    }
}

impl StreamDecoder for OpenAiDecoder {
    fn push(&mut self, ev: &SseEvent) -> Vec<ChatEvent> {
        let mut out = Vec::new();
        if ev.data == "[DONE]" {
            return out;
        }
        let v: Value = match serde_json::from_str(&ev.data) {
            Ok(v) => v,
            Err(_) => return out,
        };
        if !self.started {
            let model = v.get("model").and_then(|m| m.as_str()).unwrap_or("").to_string();
            out.push(ChatEvent::Start { model });
            self.started = true;
        }
        if let Some(choice) = v.get("choices").and_then(|c| c.get(0)) {
            if let Some(delta) = choice.get("delta") {
                if let Some(rc) = delta.get("reasoning_content").and_then(|c| c.as_str()) {
                    if !rc.is_empty() {
                        out.push(ChatEvent::ReasoningDelta(rc.to_string()));
                    }
                }
                if let Some(content) = delta.get("content").and_then(|c| c.as_str()) {
                    if !content.is_empty() {
                        out.push(ChatEvent::TextDelta(content.to_string()));
                    }
                }
                if let Some(tcs) = delta.get("tool_calls").and_then(|t| t.as_array()) {
                    for tc in tcs {
                        let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                        let id = tc.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let name = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .to_string();
                        let args = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(|a| a.as_str())
                            .unwrap_or("")
                            .to_string();
                        if !id.is_empty() && self.tool_seen.insert(idx) {
                            out.push(ChatEvent::ToolUseStart { tool_index: idx, id, name });
                        }
                        if !args.is_empty() {
                            out.push(ChatEvent::ToolUseDelta { tool_index: idx, fragment: args });
                        }
                    }
                }
            }
            if let Some(fr) = choice.get("finish_reason").and_then(|f| f.as_str()) {
                out.push(ChatEvent::Finish { reason: stop_from_openai(fr) });
            }
        }
        // OpenAI 规范：未请求 include_usage 时每个 chunk 的 usage 为 null；
        // 部分兼容端点（vLLM 等）末 chunk 前 usage 也可能为 null。null 不产生事件，
        // 否则全零 Usage 会覆盖真实值（StreamCollector last-wins）且每 chunk 刷一行日志。
        if let Some(usage) = v.get("usage").filter(|u| !u.is_null()) {
            // 常驻：记录上游流末原始 usage，与 anthropic 路径对照。
            // OpenAI 惯例 completion_tokens 含 reasoning（completion_tokens_details.reasoning_tokens 为其子集）。
            tracing::info!(target: "upstream_usage",
                upstream = "openai",
                model = ?v.get("model").and_then(|m| m.as_str()),
                usage = %usage, "上游流末 usage 原文");
            // 与 openai::parse_response 一致：拆出 cached_tokens，prompt_tokens 只留未缓存部分，
            // 避免 compute_cost 把缓存命中按 input 单价重复计费。
            let total_prompt = usage["prompt_tokens"].as_u64().unwrap_or(0);
            let cached = usage["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
            out.push(ChatEvent::Usage(Usage {
                prompt_tokens: total_prompt.saturating_sub(cached),
                completion_tokens: usage["completion_tokens"].as_u64().unwrap_or(0),
                cache_read_tokens: cached,
                ..Default::default()
            }));
        }
        out
    }
}

// ============ 编码 ============

pub struct OpenAiEncoder {
    model: String,
    id: String,
}

impl OpenAiEncoder {
    pub fn new() -> Self {
        Self { model: String::new(), id: format!("chatcmpl-{}", now_hex()) }
    }

    fn data(&self, obj: Value) -> Bytes {
        Bytes::from(format!("data: {obj}\n\n").into_bytes())
    }
}

impl StreamEncoder for OpenAiEncoder {
    fn push(&mut self, ev: ChatEvent) -> Vec<Bytes> {
        let mut out = Vec::new();
        match ev {
            ChatEvent::Start { model } => {
                self.model = model;
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model,
                    "choices":[{"index":0,"delta":{"role":"assistant"},"finish_reason":null}]
                })));
            }
            ChatEvent::TextDelta(s) => {
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model,
                    "choices":[{"index":0,"delta":{"content":s},"finish_reason":null}]
                })));
            }
            ChatEvent::ReasoningDelta(s) => {
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model,
                    "choices":[{"index":0,"delta":{"reasoning_content":s},"finish_reason":null}]
                })));
            }
            ChatEvent::ReasoningSignature(_) => {} // OpenAI 协议无签名字段
            ChatEvent::ToolUseStart { tool_index, id, name } => {
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model,
                    "choices":[{"index":0,"delta":{"tool_calls":[{
                        "index":tool_index,"id":id,"type":"function","function":{"name":name,"arguments":""}
                    }]},"finish_reason":null}]
                })));
            }
            ChatEvent::ToolUseDelta { tool_index, fragment } => {
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model,
                    "choices":[{"index":0,"delta":{"tool_calls":[{
                        "index":tool_index,"function":{"arguments":fragment}
                    }]},"finish_reason":null}]
                })));
            }
            ChatEvent::ToolUseEnd { .. } => {} // OpenAI 无对应
            ChatEvent::Finish { reason } => {
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model,
                    "choices":[{"index":0,"delta":{},"finish_reason":stop_to_openai(reason)}]
                })));
            }
            ChatEvent::Usage(u) => {
                // 重组 openai 客户端语义：prompt_tokens 为输入总量（未缓存+缓存命中），cached_tokens 放 details。
                // 跨协议 Anthropic→OpenAI 时不再丢 cache 信息。
                let total_prompt = u.prompt_tokens + u.cache_creation_tokens + u.cache_read_tokens;
                let completion = u.completion_tokens;
                let mut usage = serde_json::Map::new();
                usage.insert("prompt_tokens".into(), json!(total_prompt));
                usage.insert("completion_tokens".into(), json!(completion));
                usage.insert("total_tokens".into(), json!(total_prompt + completion));
                if u.cache_read_tokens > 0 {
                    usage.insert(
                        "prompt_tokens_details".into(),
                        json!({"cached_tokens": u.cache_read_tokens}),
                    );
                }
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model, "choices":[],
                    "usage": Value::Object(usage)
                })));
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<Bytes> {
        vec![Bytes::from_static(b"data: [DONE]\n\n")]
    }
}

fn stop_from_openai(s: &str) -> StopReason {
    match s {
        "length" => StopReason::Length,
        "tool_calls" => StopReason::ToolUse,
        "content_filter" => StopReason::ContentFilter,
        _ => StopReason::Stop,
    }
}

fn stop_to_openai(r: StopReason) -> &'static str {
    match r {
        StopReason::Stop => "stop",
        StopReason::Length => "length",
        StopReason::ToolUse => "tool_calls",
        StopReason::ContentFilter => "content_filter",
        StopReason::StopSequence => "stop",
    }
}
