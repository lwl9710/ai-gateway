//! 中间表示（IR）：所有协议的"公共语言"。
//! 转换走 `协议 → IR → 协议`，新增协议只需加两个适配器。
//! 覆盖 OpenAI + Anthropic 的能力并集。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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

/// OpenAI 兼容上游要求工具 `function.parameters` 顶层是合法 JSON Schema，且 `type`
/// 必须为 `"object"`（缺省会被某些上游校验器读成 `null` → HTTP 400，如 DeepSeek）。
/// 本函数把入参 schema 归一化：缺失/为 null 时补 `{type:object}`；`type` 缺失补上；
/// 其它字段（`properties`/`required` 等）原样保留。非 object 顶层（理论上不该出现）
/// 也强制成 object，避免被上游拒。
pub fn normalize_object_schema(schema: &Value) -> Value {
    match schema {
        Value::Null => json!({"type":"object","properties":{}}),
        Value::Object(_) => {
            let mut o = schema.clone();
            let needs_type = o
                .get("type")
                .map_or(true, |t| t.is_null() || t.as_str().is_none());
            if needs_type {
                o.as_object_mut().unwrap().insert("type".into(), json!("object"));
            }
            // 保证有 properties 字段（部分上游要求存在）
            if !o.as_object().unwrap().contains_key("properties") {
                o.as_object_mut().unwrap().insert("properties".into(), json!({}));
            }
            o
        }
        // 非 object 顶层：兜底成合法空 object schema
        _ => json!({"type":"object","properties":{}}),
    }
}

/// 判断 Anthropic 工具的 `type` 字段是否为服务端内置工具（非普通 function）。
/// Anthropic 普通 function 工具无顶层 `type`（或 type=function），内置工具形如
/// `web_search_20250305` / `computer_20250124` / `text_editor_20250124` /
/// `bash_20250124` / `web_fetch_20250910` 等。
pub fn is_anthropic_builtin_tool_type(t: &str) -> bool {
    // 已知的内置工具类型前缀；新增内置工具时在此追加。
    const BUILTIN_PREFIXES: &[&str] = &[
        "web_search_",
        "computer_",
        "text_editor_",
        "bash_",
        "web_fetch_",
        "code_execution_",
    ];
    t != "function" && (BUILTIN_PREFIXES.iter().any(|p| t.starts_with(p)))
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
    /// Anthropic thinking 块的 signature：工具循环回传时必须原样带上，否则上游以
    /// "thinking 块缺 signature" 拒绝。与响应侧 ChatResponse.reasoning_signature 对称；
    /// OpenAI 侧无对应概念恒 None（anthropic 出口仅在有签名时回传 thinking 块）。
    pub reasoning_signature: Option<String>,
}

/// 工具来源类型：自定义 function 还是 Anthropic 服务端内置工具。
///
/// 内置工具（`web_search` / `computer` / `text_editor` / `bash` / `web_fetch` …）由
/// Anthropic 后端执行，无 `input_schema`；OpenAI 兼容上游无法理解，跨协议转 OpenAI
/// 时需剔除（见 `openai::build_request`），仅保留给 Anthropic 原生上游透传。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolKind {
    /// 客户端自定义 function（有 input_schema，结果由客户端回传）。
    #[default]
    Function,
    /// Anthropic 服务端内置工具（带 `type` 字段，无 input_schema）。
    AnthropicBuiltin,
}

#[derive(Debug, Clone, Default)]
pub struct ToolDef {
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
    pub kind: ToolKind,
    /// 内置工具的原始 JSON（含 `type` 等服务端字段），同协议出口原样还原用。
    /// 仅 `AnthropicBuiltin` 有意义；`Function` 为 `None`。
    pub raw: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub max_tokens: Option<u32>,
    pub stop: Vec<String>,
    /// Anthropic 请求级思考配置（如 `{type:"adaptive"}` / `{type:"enabled",budget_tokens:N}`）。
    /// 仅同协议 anthropic 出口原样透传；跨协议转 openai 时丢弃（openai 用 reasoning_effort，语义不映射）。
    pub thinking: Option<Value>,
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
    /// Anthropic prompt caching：写入缓存的输入 token（计费 1.25x input 单价）。
    pub cache_creation_tokens: u64,
    /// Anthropic prompt caching：命中缓存的输入 token（计费 0.1x input 单价）。
    pub cache_read_tokens: u64,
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
    /// Anthropic thinking 块的 signature：thinking + 工具循环要求客户端把签名随思考
    /// 内容回传，缺失会被上游拒绝。跨协议（OpenAI）无对应字段，恒为 None。
    pub reasoning_signature: Option<String>,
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
    /// 思考块签名（Anthropic signature_delta）。跨协议无对应，OpenAI 编码器忽略。
    ReasoningSignature(String),
    /// 开始一个工具调用（首次出现该 tool_index 时）
    ToolUseStart { tool_index: usize, id: String, name: String },
    /// 工具调用入参增量（JSON 片段，需累积）
    ToolUseDelta { tool_index: usize, fragment: String },
    /// 一个工具调用结束（块边界）
    ToolUseEnd { tool_index: usize },
    /// 用量
    Usage(Usage),
    /// 结束原因
    Finish { reason: StopReason },
}
