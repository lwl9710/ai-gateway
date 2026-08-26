//! 流式协议转换（Phase 2B）：管线骨架与编解码分发。
//!
//! 管线：上游 SSE 字节流 → `SseParser` → `SseEvent` → `StreamDecoder`（按上游协议）
//! → `ChatEvent` → `StreamEncoder`（按客户端协议）→ 客户端 SSE 字节流。
//!
//! 难点：两种协议事件模型不同；工具调用增量分片；Anthropic 编码器有状态
//! （每个 content_block 需先 content_block_start 再 delta，块索引需映射）。
//!
//! 各协议的解码/编码实现按「该协议的一切在这个文件」惯例拆分：
//! - `openai`：OpenAI SSE chunk ↔ ChatEvent
//! - `anthropic`：Anthropic 事件流 ↔ ChatEvent（有状态块映射）
//! - `collector`：ChatEvent 流聚合为非流式 `ChatResponse`

mod anthropic;
mod collector;
mod openai;

pub use anthropic::{AnthropicDecoder, AnthropicEncoder};
pub use collector::StreamCollector;
pub use openai::{OpenAiDecoder, OpenAiEncoder};

use bytes::Bytes;
use gateway_core::{ChatEvent, Protocol};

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

// ============ 编解码 trait 与工厂 ============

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

// ============ 共享工具 ============

/// 十六进制纳秒时间戳（响应 id 后缀）。openai.rs 非流式响应 id 同样复用此处。
pub(crate) fn now_hex() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{n:x}")
}
