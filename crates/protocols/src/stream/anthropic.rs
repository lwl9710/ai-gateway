//! Anthropic 流式编解码：事件流 ↔ ChatEvent。
//!
//! 编码器有状态：每个 content_block 需先 content_block_start 再 delta，
//! thinking/text/tool 块索引需映射，Finish 暂存与 Usage 合并成一条 message_delta。

use std::collections::HashMap;

use bytes::Bytes;
use gateway_core::{ChatEvent, StopReason, Usage};
use serde_json::{json, Value};

use super::{SseEvent, StreamDecoder, StreamEncoder, now_hex};

// ============ 解码 ============

pub struct AnthropicDecoder {
    prompt_tokens: u64,
    cache_creation_tokens: u64,
    cache_read_tokens: u64,
    block_to_tool: HashMap<usize, usize>,
    next_tool: usize,
}

impl AnthropicDecoder {
    pub fn new() -> Self {
        Self {
            prompt_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            block_to_tool: HashMap::new(),
            next_tool: 0,
        }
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
                // cache 字段仅在 message_start 的 message.usage 中携带（message_delta 无）。
                let u = &v["message"]["usage"];
                self.prompt_tokens = u["input_tokens"].as_u64().unwrap_or(0);
                self.cache_creation_tokens = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                self.cache_read_tokens = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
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
                    // thinking 增量 → ReasoningDelta：此前落入 `_ => {}`，开启思考的流式
                    // 响应整段思考内容被静默丢弃（token 照常计费）。signature 由
                    // ReasoningSignature 单独成事件，thinking 工具循环需要它随内容回传。
                    Some("thinking_delta") => {
                        if let Some(t) = v["delta"]["thinking"].as_str() {
                            out.push(ChatEvent::ReasoningDelta(t.to_string()));
                        }
                    }
                    Some("signature_delta") => {
                        if let Some(s) = v["delta"]["signature"].as_str() {
                            out.push(ChatEvent::ReasoningSignature(s.to_string()));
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
                let u = &v["usage"];
                // 常驻：记录上游 message_delta 的原始 usage（思考/缓存档位核对用）。
                // target=upstream_usage 便于过滤；每流仅一条，量低。
                if !u.is_null() {
                    tracing::info!(target: "upstream_usage",
                        upstream = "anthropic", usage = %u, "上游 message_delta usage 原文");
                }
                // 部分上游（如 GLM 的 anthropic 端点）把 input / cache 字段放在 message_delta，
                // 而非标准的 message_start。delta 携带某字段即视为最终计费口径，直接覆盖 start
                // 暂存值：GLM 的 start 报 0，覆盖后即 delta 值；Kimi 等端点 start 报缓存拆分
                // 前的全量 prompt、delta 报拆分口径（新鲜输入+缓存命中不重叠），若取 max 会把
                // 同一批输入按两种口径都保留，输入侧重复计费。标准上游 delta 不带这些字段
                // （as_u64 为 None），保留 start 的值不受影响。
                if let Some(it) = u["input_tokens"].as_u64() {
                    self.prompt_tokens = it;
                }
                if let Some(cc) = u["cache_creation_input_tokens"].as_u64() {
                    self.cache_creation_tokens = cc;
                }
                if let Some(cr) = u["cache_read_input_tokens"].as_u64() {
                    self.cache_read_tokens = cr;
                }
                let completion = u["output_tokens"].as_u64().unwrap_or(0);
                out.push(ChatEvent::Usage(Usage {
                    prompt_tokens: self.prompt_tokens,
                    completion_tokens: completion,
                    cache_creation_tokens: self.cache_creation_tokens,
                    cache_read_tokens: self.cache_read_tokens,
                }));
            }
            _ => {}
        }
        out
    }
}

// ============ 编码 ============

pub struct AnthropicEncoder {
    model: String,
    msg_id: String,
    next_block: usize,
    think_index: Option<usize>,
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
            think_index: None,
            text_index: None,
            tool_block: HashMap::new(),
            pending_stop: None,
        }
    }

    fn raw(&self, event: &str, data: Value) -> Bytes {
        Bytes::from(format!("event: {event}\ndata: {data}\n\n").into_bytes())
    }

    fn close_all(&mut self, out: &mut Vec<Bytes>) {
        if let Some(idx) = self.think_index.take() {
            out.push(self.raw("content_block_stop", json!({"type":"content_block_stop","index":idx})));
        }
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
                // 正文开始前关闭未关的 thinking 块
                if let Some(idx) = self.think_index.take() {
                    out.push(self.raw("content_block_stop", json!({"type":"content_block_stop","index":idx})));
                }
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
            ChatEvent::ReasoningDelta(s) => {
                if self.think_index.is_none() {
                    let idx = self.next_block;
                    self.next_block += 1;
                    self.think_index = Some(idx);
                    out.push(self.raw(
                        "content_block_start",
                        json!({"type":"content_block_start","index":idx,"content_block":{"type":"thinking","thinking":""}}),
                    ));
                }
                let idx = self.think_index.unwrap();
                out.push(self.raw(
                    "content_block_delta",
                    json!({"type":"content_block_delta","index":idx,"delta":{"type":"thinking_delta","thinking":s}}),
                ));
            }
            ChatEvent::ReasoningSignature(s) => {
                // 签名随 thinking 块输出（上游在 content_block_stop 前下发 signature_delta）；
                // 无打开中的 thinking 块时丢弃（正常流不会出现孤立签名）。
                if let Some(idx) = self.think_index {
                    out.push(self.raw(
                        "content_block_delta",
                        json!({"type":"content_block_delta","index":idx,"delta":{"type":"signature_delta","signature":s}}),
                    ));
                }
            }
            ChatEvent::ToolUseStart { tool_index, id, name } => {
                // 正文块（text）开启前会关闭未关的 thinking 块，这里保持同样语义：
                // Anthropic 流的 content block 是严格顺序序列化的，若不关闭，块序会变成
                // start(thinking)…start(tool)…stop(tool)…stop(thinking)（stop 被推迟到
                // Finish 的 close_all），按"当前活跃块"状态机解析的第三方客户端会出错。
                // signature_delta 总在 tool 块开始前到达，先关再开安全。
                if let Some(idx) = self.think_index.take() {
                    out.push(self.raw("content_block_stop", json!({"type":"content_block_stop","index":idx})));
                }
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
            ChatEvent::Usage(u) => {
                let stop = self.pending_stop.take().map(stop_to_anthropic).unwrap_or("end_turn");
                // output_tokens 是 Anthropic 规范 message_delta 的标准字段；input/cache 本属 message_start，
                // 但网关在 Start 时还未拿到 usage（decoder 要等 message_delta 才 emit Usage），message_start 只能填 0。
                // 这里把 input/cache 一并写入 message_delta，让读取 usage 的 anthropic 客户端能拿到真实输入/缓存值，
                // 否则客户端侧 input_tokens 恒为 0（与 DB 侧记录不一致）。
                let mut usage = serde_json::Map::new();
                usage.insert("input_tokens".into(), json!(u.prompt_tokens));
                usage.insert("output_tokens".into(), json!(u.completion_tokens));
                if u.cache_creation_tokens > 0 {
                    usage.insert("cache_creation_input_tokens".into(), json!(u.cache_creation_tokens));
                }
                if u.cache_read_tokens > 0 {
                    usage.insert("cache_read_input_tokens".into(), json!(u.cache_read_tokens));
                }
                out.push(self.raw(
                    "message_delta",
                    json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},
                        "usage": Value::Object(usage)}),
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

fn stop_from_anthropic(s: &str) -> StopReason {
    match s {
        "max_tokens" => StopReason::Length,
        "tool_use" => StopReason::ToolUse,
        "stop_sequence" => StopReason::StopSequence,
        _ => StopReason::Stop,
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
