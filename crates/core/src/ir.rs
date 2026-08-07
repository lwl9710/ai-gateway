//! 中间表示（IR）：所有协议的"公共语言"。
//! 转换走 `协议 → IR → 协议`，新增协议只需加两个适配器。
//! 覆盖 OpenAI + Anthropic 的能力并集。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 上游 / 入口协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Openai,
    Anthropic,
}

impl Protocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Anthropic => "anthropic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "openai" => Some(Self::Openai),
            "anthropic" => Some(Self::Anthropic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone)]
pub enum ContentBlock {
    Text(String),
    ToolUse { id: String, name: String, input: Value },
    ToolResult { tool_use_id: String, content: String, is_error: bool },
}

impl ContentBlock {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentBlock>,
    /// OpenAI/DeepSeek 扩展：assistant 的 reasoning_content（思考过程），需原样回传上游。
    pub reasoning: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ToolDef {
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub max_tokens: Option<u32>,
    pub stop: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub system: Option<String>,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDef>,
    pub params: Params,
    pub stream: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    Stop,
    Length,
    ToolUse,
    ContentFilter,
    StopSequence,
}

#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// 聚合后的非流式响应。流式响应（Phase 2B）将基于事件流 IR。
#[derive(Debug, Clone)]
pub struct ChatResponse {
    pub model: String,
    pub content: Vec<ContentBlock>,
    pub finish_reason: StopReason,
    pub usage: Usage,
    /// OpenAI/DeepSeek 扩展：assistant 的 reasoning_content，透传给客户端以便回传。
    pub reasoning: Option<String>,
}

/// 流式事件（Phase 2B）。非流式响应可视为这些事件的聚合。
/// tool_index 是「工具调用」在所有工具调用中的序号（与 OpenAI tool_calls.index 语义一致）。
#[derive(Debug, Clone)]
pub enum ChatEvent {
    /// 流开始（携带模型名）
    Start { model: String },
    /// 文本增量
    TextDelta(String),
    /// 思考过程增量（DeepSeek reasoning_content / Anthropic thinking）
    ReasoningDelta(String),
    /// 开始一个工具调用（首次出现该 tool_index 时）
    ToolUseStart { tool_index: usize, id: String, name: String },
    /// 工具调用入参增量（JSON 片段，需累积）
    ToolUseDelta { tool_index: usize, fragment: String },
    /// 一个工具调用结束（块边界）
    ToolUseEnd { tool_index: usize },
    /// 用量
    Usage { prompt: u64, completion: u64 },
    /// 结束原因
    Finish { reason: StopReason },
}
