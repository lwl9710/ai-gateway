//! 流式协议转换（Phase 2B）。
//!
//! 管线：上游 SSE 字节流 → `SseParser` → `SseEvent` → `StreamDecoder`（按上游协议）
//! → `ChatEvent` → `StreamEncoder`（按客户端协议）→ 客户端 SSE 字节流。
//!
//! 难点：两种协议事件模型不同；工具调用增量分片；Anthropic 编码器有状态
//! （每个 content_block 需先 content_block_start 再 delta，块索引需映射）。

use std::collections::{HashMap, HashSet};

use bytes::Bytes;
use gateway_core::{ChatEvent, Protocol, StopReason};
use serde_json::{json, Value};

// ============ SSE 解析 ============

/// 一个 SSE 事件（event 行 + data 行）。
#[derive(Debug, Clone)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// 增量 SSE 解析器：吃字节，吐完整事件（以 `\n\n` 分隔）。
pub struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        // 丢弃 \r，统一以 \n 处理
        self.buf.extend(bytes.iter().copied().filter(|&b| b != b'\r'));
        let mut out = Vec::new();
        loop {
            let pos = match self.buf.windows(2).position(|w| w == b"\n\n") {
                Some(p) => p,
                None => break,
            };
            let mut raw: Vec<u8> = self.buf.drain(..pos + 2).collect();
            raw.truncate(raw.len() - 2); // 去掉结尾 \n\n
            let text = std::str::from_utf8(&raw).unwrap_or("");

            let mut event = None;
            let mut data = String::new();
            for line in text.split('\n') {
                if let Some(v) = line.strip_prefix("event:") {
                    event = Some(v.trim().to_string());
                } else if let Some(v) = line.strip_prefix("data:") {
                    if !data.is_empty() {
                        data.push('\n');
                    }
                    data.push_str(v.trim());
                }
            }
            if event.is_some() || !data.is_empty() {
                out.push(SseEvent { event, data });
            }
        }
        out
    }
}

// ============ 编解码 trait ============

pub trait StreamDecoder: Send {
    fn push(&mut self, ev: &SseEvent) -> Vec<ChatEvent>;
}

pub trait StreamEncoder: Send {
    fn push(&mut self, ev: ChatEvent) -> Vec<Bytes>;
    fn finish(&mut self) -> Vec<Bytes>;
}

pub fn decoder(protocol: Protocol) -> Box<dyn StreamDecoder> {
    match protocol {
        Protocol::Openai => Box::new(OpenAiDecoder::new()),
        Protocol::Anthropic => Box::new(AnthropicDecoder::new()),
    }
}

pub fn encoder(protocol: Protocol) -> Box<dyn StreamEncoder> {
    match protocol {
        Protocol::Openai => Box::new(OpenAiEncoder::new()),
        Protocol::Anthropic => Box::new(AnthropicEncoder::new()),
    }
}

// ============ OpenAI 解码 ============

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
        if let Some(usage) = v.get("usage") {
            out.push(ChatEvent::Usage {
                prompt: usage["prompt_tokens"].as_u64().unwrap_or(0),
                completion: usage["completion_tokens"].as_u64().unwrap_or(0),
            });
        }
        out
    }
}

// ============ Anthropic 解码 ============

pub struct AnthropicDecoder {
    prompt_tokens: u64,
    block_to_tool: HashMap<usize, usize>,
    next_tool: usize,
}

impl AnthropicDecoder {
    pub fn new() -> Self {
        Self { prompt_tokens: 0, block_to_tool: HashMap::new(), next_tool: 0 }
    }
}

impl StreamDecoder for AnthropicDecoder {
    fn push(&mut self, ev: &SseEvent) -> Vec<ChatEvent> {
        let mut out = Vec::new();
        let typ = ev.event.as_deref().unwrap_or("");
        let v: Value = match serde_json::from_str(&ev.data) {
            Ok(v) => v,
            Err(_) => return out,
        };
        match typ {
            "message_start" => {
                let model = v["message"]["model"].as_str().unwrap_or("").to_string();
                self.prompt_tokens = v["message"]["usage"]["input_tokens"].as_u64().unwrap_or(0);
                out.push(ChatEvent::Start { model });
            }
            "content_block_start" => {
                let index = v["index"].as_u64().unwrap_or(0) as usize;
                if v["content_block"]["type"] == "tool_use" {
                    let id = v["content_block"]["id"].as_str().unwrap_or("").to_string();
                    let name = v["content_block"]["name"].as_str().unwrap_or("").to_string();
                    let tool_index = self.next_tool;
                    self.next_tool += 1;
                    self.block_to_tool.insert(index, tool_index);
                    out.push(ChatEvent::ToolUseStart { tool_index, id, name });
                }
            }
            "content_block_delta" => {
                let index = v["index"].as_u64().unwrap_or(0) as usize;
                match v["delta"]["type"].as_str() {
                    Some("text_delta") => {
                        if let Some(t) = v["delta"]["text"].as_str() {
                            out.push(ChatEvent::TextDelta(t.to_string()));
                        }
                    }
                    Some("input_json_delta") => {
                        if let Some(t) = v["delta"]["partial_json"].as_str() {
                            if let Some(&tool_index) = self.block_to_tool.get(&index) {
                                out.push(ChatEvent::ToolUseDelta { tool_index, fragment: t.to_string() });
                            }
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let index = v["index"].as_u64().unwrap_or(0) as usize;
                if let Some(&tool_index) = self.block_to_tool.get(&index) {
                    out.push(ChatEvent::ToolUseEnd { tool_index });
                }
            }
            "message_delta" => {
                if let Some(reason) = v["delta"]["stop_reason"].as_str() {
                    out.push(ChatEvent::Finish { reason: stop_from_anthropic(reason) });
                }
                let completion = v["usage"]["output_tokens"].as_u64().unwrap_or(0);
                out.push(ChatEvent::Usage { prompt: self.prompt_tokens, completion });
            }
            _ => {}
        }
        out
    }
}

// ============ OpenAI 编码 ============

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
            ChatEvent::Usage { prompt, completion } => {
                out.push(self.data(json!({
                    "id": self.id, "object":"chat.completion.chunk", "model": self.model, "choices":[],
                    "usage":{"prompt_tokens":prompt,"completion_tokens":completion,"total_tokens":prompt+completion}
                })));
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<Bytes> {
        vec![Bytes::from_static(b"data: [DONE]\n\n")]
    }
}

// ============ Anthropic 编码 ============

pub struct AnthropicEncoder {
    model: String,
    msg_id: String,
    next_block: usize,
    text_index: Option<usize>,
    tool_block: HashMap<usize, usize>, // tool_index -> content_block index
    pending_stop: Option<StopReason>,  // Finish 暂存，与 Usage 合并成一条 message_delta
}

impl AnthropicEncoder {
    pub fn new() -> Self {
        Self {
            model: String::new(),
            msg_id: format!("msg_{}", now_hex()),
            next_block: 0,
            text_index: None,
            tool_block: HashMap::new(),
            pending_stop: None,
        }
    }

    fn raw(&self, event: &str, data: Value) -> Bytes {
        Bytes::from(format!("event: {event}\ndata: {data}\n\n").into_bytes())
    }

    fn close_all(&mut self, out: &mut Vec<Bytes>) {
        if let Some(idx) = self.text_index.take() {
            out.push(self.raw("content_block_stop", json!({"type":"content_block_stop","index":idx})));
        }
        // 关闭所有未关的 tool_use 块（OpenAI 流式无显式结束信号，统一在 Finish 关闭）
        let blocks: Vec<usize> = self.tool_block.drain().map(|(_, v)| v).collect();
        for block_index in blocks {
            out.push(self.raw("content_block_stop", json!({"type":"content_block_stop","index":block_index})));
        }
    }
}

impl StreamEncoder for AnthropicEncoder {
    fn push(&mut self, ev: ChatEvent) -> Vec<Bytes> {
        let mut out = Vec::new();
        match ev {
            ChatEvent::Start { model } => {
                self.model = model;
                out.push(self.raw("message_start", json!({
                    "type":"message_start",
                    "message":{"id":self.msg_id,"type":"message","role":"assistant","model":self.model,
                        "content":[],"stop_reason":null,"stop_sequence":null,
                        "usage":{"input_tokens":0,"output_tokens":0}}
                })));
            }
            ChatEvent::TextDelta(s) => {
                if self.text_index.is_none() {
                    let idx = self.next_block;
                    self.next_block += 1;
                    self.text_index = Some(idx);
                    out.push(self.raw(
                        "content_block_start",
                        json!({"type":"content_block_start","index":idx,"content_block":{"type":"text","text":""}}),
                    ));
                }
                let idx = self.text_index.unwrap();
                out.push(self.raw(
                    "content_block_delta",
                    json!({"type":"content_block_delta","index":idx,"delta":{"type":"text_delta","text":s}}),
                ));
            }
            ChatEvent::ToolUseStart { tool_index, id, name } => {
                let block_index = self.next_block;
                self.next_block += 1;
                self.tool_block.insert(tool_index, block_index);
                out.push(self.raw(
                    "content_block_start",
                    json!({"type":"content_block_start","index":block_index,
                        "content_block":{"type":"tool_use","id":id,"name":name,"input":{}}}),
                ));
            }
            ChatEvent::ToolUseDelta { tool_index, fragment } => {
                if let Some(&block_index) = self.tool_block.get(&tool_index) {
                    out.push(self.raw(
                        "content_block_delta",
                        json!({"type":"content_block_delta","index":block_index,
                            "delta":{"type":"input_json_delta","partial_json":fragment}}),
                    ));
                }
            }
            ChatEvent::ToolUseEnd { tool_index } => {
                if let Some(block_index) = self.tool_block.remove(&tool_index) {
                    out.push(self.raw(
                        "content_block_stop",
                        json!({"type":"content_block_stop","index":block_index}),
                    ));
                }
            }
            ChatEvent::Finish { reason } => {
                self.close_all(&mut out);
                self.pending_stop = Some(reason);
            }
            ChatEvent::Usage { prompt: _, completion } => {
                let stop = self.pending_stop.take().map(stop_to_anthropic).unwrap_or("end_turn");
                out.push(self.raw(
                    "message_delta",
                    json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},
                        "usage":{"output_tokens":completion}}),
                ));
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<Bytes> {
        let mut out = Vec::new();
        self.close_all(&mut out);
        if self.pending_stop.is_some() {
            let stop = self.pending_stop.take().map(stop_to_anthropic).unwrap_or("end_turn");
            out.push(self.raw(
                "message_delta",
                json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":{"output_tokens":0}}),
            ));
        }
        out.push(Bytes::from_static(b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"));
        out
    }
}

// ============ 映射工具 ============

fn stop_from_openai(s: &str) -> StopReason {
    match s {
        "length" => StopReason::Length,
        "tool_calls" => StopReason::ToolUse,
        "content_filter" => StopReason::ContentFilter,
        _ => StopReason::Stop,
    }
}
fn stop_from_anthropic(s: &str) -> StopReason {
    match s {
        "max_tokens" => StopReason::Length,
        "tool_use" => StopReason::ToolUse,
        "stop_sequence" => StopReason::StopSequence,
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
fn stop_to_anthropic(r: StopReason) -> &'static str {
    match r {
        StopReason::Stop => "end_turn",
        StopReason::Length => "max_tokens",
        StopReason::ToolUse => "tool_use",
        StopReason::StopSequence => "stop_sequence",
        StopReason::ContentFilter => "end_turn",
    }
}

fn now_hex() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{n:x}")
}
