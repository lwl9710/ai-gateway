//! 解析（parser）：内联 JSON 主用 + DOM 兜底。
//!
//! 先三键 inline 三块（rollingUsage/weeklyUsage/monthlyUsage），缺项再走 data-slot DOM。
//! DOM 解析按结构定位（顺序 rolling→weekly→monthly），与 locale 无关。

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use super::Usage;

/// 内联 JSON 三个用量块对应的键名。
const INLINE_KEYS: [(&str, &str); 3] = [
    ("rolling", "rollingUsage"),
    ("weekly", "weeklyUsage"),
    ("monthly", "monthlyUsage"),
];

/// 内联 JSON 值块的起始模式：`<key>:` 后可带 `$R[n]=` hydration 前缀，再紧跟 `{`。
/// `monthlyUsage: null`（订阅信息块）因 null 后不是 `{` 而不会命中，正则会继续
/// 向后搜索命中真正的用量块 `<key>:$R[n]={...}`，对齐 example parser。
fn usage_block_re(key: &str) -> Regex {
    let pat = format!(r"{}\s*:\s*(?:\$R\[\d+\]\s*=\s*)?\{{", regex::escape(key));
    Regex::new(&pat).unwrap()
}

/// 花括号配平截出 `{...}` 块（`{`/`}` 单字节 ASCII，字节扫描切片安全）。
fn extract_usage_block<'a>(html: &'a str, key: &str) -> Option<&'a str> {
    let re = usage_block_re(key);
    let m = re.find(html)?;
    // m.end() 落在 `{` 的下一个位置，block 开括号在 m.end()-1
    let brace_start = m.end() - 1;
    let bytes = html.as_bytes();
    let mut depth = 0;
    let mut i = brace_start;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // 在 ASCII 边界切片（{ 与 } 均单字节）
                    return Some(&html[brace_start..=i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn parse_int_field(block: &str, field: &str) -> Option<i64> {
    let re = Regex::new(&format!(r"{}\s*:\s*(-?\d+)", regex::escape(field))).ok()?;
    let caps = re.captures(block)?;
    caps.get(1).and_then(|m| m.as_str().parse().ok())
}

fn parse_str_field(block: &str, field: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"{}\s*:\s*"([^"]*)""#, regex::escape(field))).ok()?;
    let caps = re.captures(block)?;
    caps.get(1).map(|m| m.as_str().to_string())
}

/// 从内联脚本解析三组用量；usagePercent 缺失的项不放入结果（对齐 parse_inline）。
pub fn parse_inline(html: &str) -> HashMap<String, Usage> {
    let mut result = HashMap::new();
    for (name, key) in INLINE_KEYS {
        let Some(block) = extract_usage_block(html, key) else {
            continue;
        };
        let Some(percent) = parse_int_field(block, "usagePercent") else {
            continue;
        };
        result.insert(
            name.to_string(),
            Usage {
                percent,
                reset_in_sec: parse_int_field(block, "resetInSec"),
                status: parse_str_field(block, "status"),
                reset_text: None,
            },
        );
    }
    result
}

fn usage_item_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"data-slot="usage-item""#).unwrap())
}

/// 清理 reset-time span 内文：去 SSR 注释、压空白（对齐 _clean_reset_text）。
fn clean_reset_text(raw: &str) -> Option<String> {
    let comment_re = Regex::new(r"(?s)<!--.*?-->").unwrap();
    let ws_re = Regex::new(r"\s+").unwrap();
    let cleaned = comment_re.replace_all(raw, "");
    let cleaned = ws_re.replace_all(&cleaned, " ").trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// 从渲染后 DOM 解析三组用量（顺序 rolling→weekly→monthly，结构定位，与 locale 无关）。
pub fn parse_dom(html: &str) -> HashMap<String, Usage> {
    let re = usage_item_re();
    let item_starts: Vec<usize> = re.find_iter(html).map(|m| m.start()).collect();
    let mut result = HashMap::new();
    let value_re = Regex::new(r#"(?s)data-slot="usage-value">\s*(?:<!--.*?-->)?\s*(\d+)"#).unwrap();
    let width_re = Regex::new(r"width:\s*(\d+)%").unwrap();
    let reset_re = Regex::new(r#"(?s)data-slot="reset-time">\s*(.*?)</span>"#).unwrap();

    for (idx, name) in super::SECTIONS.iter().enumerate() {
        if idx >= item_starts.len() {
            break;
        }
        let seg_start = item_starts[idx];
        let seg_end = if idx + 1 < item_starts.len() {
            item_starts[idx + 1]
        } else {
            // +800 是字节偏移，可能落在多字节字符中间（页面含 CJK 文案），直接切片
            // 会 panic；回退到最近的字符边界（seg_start 本身是匹配起点，必为边界）。
            let mut end = seg_start.saturating_add(800).min(html.len());
            while end > seg_start && !html.is_char_boundary(end) {
                end -= 1;
            }
            end
        };
        let segment = &html[seg_start..seg_end];

        // 优先 usage-value slot 抽百分比，退一步 progress-bar 的 width:N%
        let percent = value_re
            .captures(segment)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            .or_else(|| width_re.captures(segment).and_then(|c| c.get(1)).map(|m| m.as_str()))
            .and_then(|s| s.parse::<i64>().ok());
        let Some(percent) = percent else {
            continue;
        };
        let reset_text = reset_re
            .captures(segment)
            .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
            .and_then(|raw| clean_reset_text(&raw));
        result.insert(
            name.to_string(),
            Usage {
                percent,
                reset_in_sec: None,
                status: None,
                reset_text,
            },
        );
    }
    result
}

/// 先内联后 DOM；内联缺失的单项用 DOM 补齐（对齐 parse_usage）。
pub fn parse_usage(html: &str) -> HashMap<String, Usage> {
    let inline = parse_inline(html);
    if inline.len() == 3 {
        return inline;
    }
    let dom = parse_dom(html);
    // 合并：内联优先覆盖 DOM 中同名项
    let mut merged = dom;
    for (k, v) in inline {
        merged.insert(k, v);
    }
    merged
}

/// 识别「无 Go 订阅」页面：用量块整体缺失时的稳定兜底判定（对齐 is_no_subscription）。
/// 主判据：DOM 存在「订阅 Go」按钮 subscribe-button；辅以内联 lite:null + liteSubscriptionID:null。
pub fn is_no_subscription(html: &str) -> bool {
    if !html.contains(r#"data-slot="subscribe-button""#) {
        return false;
    }
    let lite_null = Regex::new(r"lite\s*:\s*null").unwrap().is_match(html);
    let sub_null = Regex::new(r"liteSubscriptionID\s*:\s*null").unwrap().is_match(html);
    lite_null && sub_null
}

#[cfg(test)]
mod tests {
    use super::*;

    // monthlyUsage 出现两次：billing 块里 null，subscription 块里真正用量
    const INLINE_HTML: &str = r#"<script>
self.$R = self.$R || [];
$R[28]($R[18], $R[31] = {
    mine: !0,
    useBalance: !1,
    region: $R[32] = ["us", "eu", "sg", "cn"],
    rollingUsage: $R[33] = {
        status: "ok",
        resetInSec: 18000,
        usagePercent: 0
    },
    weeklyUsage: $R[34] = {
        status: "ok",
        resetInSec: 189112,
        usagePercent: 5
    },
    monthlyUsage: $R[35] = {
        status: "ok",
        resetInSec: 2547316,
        usagePercent: 2
    }
});
</script>"#;

    const INLINE_DUPLICATE_MONTHLY: &str = r#"<script>
$R[28]($R[22], $R[29] = {
    customerID: "cus_TEST000000001",
    paymentMethodType: "alipay",
    balance: 0,
    monthlyLimit: null,
    monthlyUsage: null,
    timeMonthlyUsageUpdated: null,
    subscription: null,
    subscriptionID: null,
    lite: $R[30] = {},
    liteSubscriptionID: "sub_TEST000000000000000000001"
});
$R[28]($R[18], $R[31] = {
    mine: !0,
    useBalance: !1,
    region: $R[32] = ["us", "eu", "sg", "cn"],
    rollingUsage: $R[33] = {
        status: "ok",
        resetInSec: 5400,
        usagePercent: 3
    },
    weeklyUsage: $R[34] = {
        status: "ok",
        resetInSec: 86400,
        usagePercent: 20
    },
    monthlyUsage: $R[35] = {
        status: "ok",
        resetInSec: 2547316,
        usagePercent: 60
    }
});
</script>"#;

    const DOM_HTML_ZH: &str = r#"<div data-slot="usage">
    <div data-hk="x" data-slot="usage-item">
        <div data-slot="usage-header">
            <span data-slot="usage-label">滚动用量</span>
            <span data-slot="usage-value">
            <!--$-->
            0
            <!--/-->
            %</span>
        </div>
        <div data-slot="progress">
            <div data-slot="progress-bar" style="width:0%"></div>
        </div>
        <span data-slot="reset-time">
        <!--$-->
        重置于
        <!--/-->
        <!--$-->
        5 小时 0 分钟
        <!--/-->
        </span>
    </div>
    <div data-hk="x" data-slot="usage-item">
        <div data-slot="usage-header">
            <span data-slot="usage-label">每周用量</span>
            <span data-slot="usage-value">
            <!--$-->
            5
            <!--/-->
            %</span>
        </div>
        <div data-slot="progress"><div data-slot="progress-bar" style="width:5%"></div></div>
        <span data-slot="reset-time"><!--$-->重置于<!--/--><!--$-->2 天 4 小时<!--/--></span>
    </div>
    <div data-hk="x" data-slot="usage-item">
        <div data-slot="usage-header">
            <span data-slot="usage-label">每月用量</span>
            <span data-slot="usage-value"><!--$-->2<!--/-->%</span>
        </div>
        <div data-slot="progress"><div data-slot="progress-bar" style="width:2%"></div></div>
        <span data-slot="reset-time"><!--$-->重置于<!--/--><!--$-->29 天 11 小时<!--/--></span>
    </div>
</div>"#;

    const NO_SUBSCRIPTION_HTML: &str = r#"<section class="_root">
    <p data-slot="promo-description">OpenCode Go 起价为 <strong>首月 $5</strong>，之后 $10/月。</p>
    <div data-slot="subscribe-actions">
        <button data-slot="subscribe-button" data-color="primary">订阅 Go</button>
    </div>
</section>
<script>
$R[28]($R[22], $R[31] = {
    customerID: "cus_TEST000000002",
    paymentMethodType: "alipay",
    balance: 0,
    subscription: null,
    subscriptionID: null,
    lite: null,
    liteSubscriptionID: null
});
$R[28]($R[18], null);
$R[28]($R[20], null);
</script>"#;

    const HAS_SUBSCRIPTION_HTML: &str = r#"<section class="_root">
    <div data-slot="section-title">
        <div data-slot="title-row">
            <p>您已订阅 OpenCode Go。</p>
            <button data-color="primary">管理订阅</button>
        </div>
    </div>
</section>
<script>
$R[28]($R[22], $R[29] = {
    customerID: "cus_TEST000000001",
    paymentMethodType: "alipay",
    balance: 0,
    subscription: null,
    subscriptionID: null,
    lite: $R[30] = {},
    liteSubscriptionID: "sub_TEST000000000000000000001"
});
</script>"#;

    // ---------- parse_inline ----------
    #[test]
    fn inline_parses_all_three() {
        let r = parse_inline(INLINE_HTML);
        assert_eq!(r.len(), 3);
        assert_eq!(r["rolling"].percent, 0);
        assert_eq!(r["rolling"].reset_in_sec, Some(18000));
        assert_eq!(r["rolling"].status.as_deref(), Some("ok"));
        assert_eq!(r["weekly"].percent, 5);
        assert_eq!(r["weekly"].reset_in_sec, Some(189112));
        assert_eq!(r["monthly"].percent, 2);
        assert_eq!(r["monthly"].reset_in_sec, Some(2547316));
    }

    #[test]
    fn inline_duplicate_monthly_skips_null_block() {
        let r = parse_inline(INLINE_DUPLICATE_MONTHLY);
        assert_eq!(r.len(), 3);
        assert_eq!(r["monthly"].percent, 60, "monthlyUsage 后块不应被 null 块抢断");
        assert_eq!(r["rolling"].percent, 3);
    }

    // ---------- parse_dom ----------
    #[test]
    fn dom_parses_three_in_order_with_reset_text() {
        let r = parse_dom(DOM_HTML_ZH);
        assert_eq!(r.len(), 3);
        assert_eq!(r["rolling"].percent, 0);
        assert_eq!(r["weekly"].percent, 5);
        assert_eq!(r["monthly"].percent, 2);
        // DOM 无精确秒数；reset_text 应清洗出原文
        assert_eq!(r["rolling"].reset_in_sec, None);
        assert!(r["weekly"].reset_text.as_deref().unwrap_or("").contains("2 天 4 小时"));
    }

    #[test]
    fn dom_last_segment_multibyte_boundary_no_panic() {
        // 末段结束偏移是 seg_start+800 的裸字节值：页面含 CJK 文案时该偏移可落在
        // 多字节字符中间，修复前 `&html[a..b]` 直接 panic（byte index not a char
        // boundary）。构造纯 CJK 尾巴并把 ASCII 前缀对齐到 3 字节的倍数，
        // 使 seg_start+800（800 % 3 = 2）必为非边界。
        let mut html = String::from(r#"<div data-hk="x" data-slot="usage-item">"#);
        html.push_str(r#"<span data-slot="usage-value"><!--$-->7<!--/-->%</span>"#);
        while html.len() % 3 != 0 {
            html.push(' ');
        }
        while html.len() < 1600 {
            html.push('汉');
        }
        let r = parse_dom(&html);
        assert_eq!(r["rolling"].percent, 7, "截断回退到字符边界后仍应解析出末段");
    }

    // ---------- parse_usage 合并 ----------
    #[test]
    fn parse_usage_inline_complete() {
        let r = parse_usage(INLINE_HTML);
        assert_eq!(r.len(), 3);
        assert_eq!(r["rolling"].percent, 0);
    }

    // ---------- is_no_subscription ----------
    #[test]
    fn no_subscription_detected() {
        assert!(is_no_subscription(NO_SUBSCRIPTION_HTML));
    }

    #[test]
    fn has_subscription_not_flagged() {
        assert!(!is_no_subscription(HAS_SUBSCRIPTION_HTML));
        assert!(!is_no_subscription(INLINE_HTML));
    }
}