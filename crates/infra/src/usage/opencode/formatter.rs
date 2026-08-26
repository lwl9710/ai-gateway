//! 格式化（formatter）：倒计时秒→"XdYh/XhYm/Xm"、模板渲染。
//!
//! 模板渲染未知占位符原样保留（对齐 Python _SafeDict）。

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use super::{Usage, DEFAULT_DATA_TEMPLATE, SECTIONS};

const FIELDS: [&str; 3] = ["percent", "reset", "status"];
const MISSING: &str = "—";

/// 倒计时展示：优先格式化秒数，否则使用 DOM 兜底文本（对齐 fmt_reset）。
pub fn fmt_reset(u: &Usage) -> String {
    match u.reset_in_sec {
        Some(mut sec) => {
            if sec < 0 {
                sec = 0;
            }
            let days = sec / 86400;
            let rem = sec % 86400;
            let hours = rem / 3600;
            let minutes = (rem % 3600) / 60;
            if days > 0 {
                format!("{days}d{hours}h")
            } else if hours > 0 {
                if minutes > 0 {
                    format!("{hours}h{minutes}m")
                } else {
                    format!("{hours}h")
                }
            } else {
                format!("{minutes}m")
            }
        }
        None => u.reset_text.clone().unwrap_or_else(|| "?".to_string()),
    }
}

/// 占位符正则：`{...}`，内文不含花括号。
fn placeholder_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\{([^{}]*)\}").unwrap())
}

/// 按模板渲染：未知占位符原样保留（对齐 Python _SafeDict）。
fn render_template(template: &str, values: &HashMap<String, String>) -> String {
    let re = placeholder_re();
    re.replace_all(template, |caps: &regex::Captures<'_>| {
        let key = caps.get(1).unwrap().as_str();
        values
            .get(key)
            .cloned()
            .unwrap_or_else(|| format!("{{{key}}}"))
    })
    .into_owned()
}

/// 构造 9 个 `{section}_{field}` 值；缺失 section 填 "—"（对齐 _build_values）。
fn build_values(usages: &HashMap<String, Usage>) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for section in SECTIONS {
        match usages.get(section) {
            None => {
                for field in FIELDS {
                    values.insert(format!("{section}_{field}"), MISSING.to_string());
                }
            }
            Some(u) => {
                values.insert(format!("{section}_percent"), u.percent.to_string());
                values.insert(format!("{section}_reset"), fmt_reset(u));
                values.insert(format!("{section}_status"), u.status.clone().unwrap_or(MISSING.to_string()));
            }
        }
    }
    values
}

/// 校验模板语法：未闭合花括号 / 裸 `}` / 含 `.` 属性访问 → 报错。
/// 未知占位符允许并保留（对齐 validate_template 三个测试锚点）。
pub fn validate_template(template: &str) -> Result<(), String> {
    let bytes = template.as_bytes();
    let mut depth: i32 = 0;
    let mut hold_start: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'{' => {
                // 嵌套 `{`（已处于占位符内）→ Python format 视为错误
                if hold_start.is_some() {
                    return Err("未闭合花括号".to_string());
                }
                hold_start = Some(i);
                depth = 1;
            }
            b'}' => {
                if let Some(start) = hold_start.take() {
                    let inner = &template[start + 1..i];
                    if inner.is_empty() {
                        return Err("未闭合花括号".to_string());
                    }
                    if inner.contains('.') {
                        return Err("不支持属性访问".to_string());
                    }
                    depth = 0;
                } else {
                    // 裸 `}`（此前无 `{`）
                    return Err("未闭合花括号".to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    if hold_start.is_some() || depth != 0 {
        return Err("未闭合花括号".to_string());
    }
    Ok(())
}

/// 按指定模板渲染 data 字段；模板非法时回退默认模板（对齐 build_data 的 except 回退）。
pub fn build_data(usages: &HashMap<String, Usage>, template: &str) -> String {
    let values = build_values(usages);
    let rendered = render_template(template, &values);
    // 渲染后若仍含未替换的 `{...}`（未知占位符），属预期保留，不算失败；
    // 这里用 validate_template 二次确认模板本身是否非法，非法才回退默认模板。
    if validate_template(template).is_err() {
        return render_template(DEFAULT_DATA_TEMPLATE, &values);
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(percent: i64, reset_in_sec: Option<i64>, status: Option<&str>, reset_text: Option<&str>) -> Usage {
        Usage {
            percent,
            reset_in_sec,
            status: status.map(|s| s.to_string()),
            reset_text: reset_text.map(|s| s.to_string()),
        }
    }

    // ---------- fmt_reset ----------
    #[test]
    fn fmt_reset_days_and_hours() {
        assert_eq!(fmt_reset(&usage(0, Some(90000), None, None)), "1d1h");
    }
    #[test]
    fn fmt_reset_hours_and_minutes() {
        assert_eq!(fmt_reset(&usage(0, Some(5400), None, None)), "1h30m");
    }
    #[test]
    fn fmt_reset_hours_only() {
        assert_eq!(fmt_reset(&usage(0, Some(7200), None, None)), "2h");
    }
    #[test]
    fn fmt_reset_minutes_only() {
        assert_eq!(fmt_reset(&usage(0, Some(300), None, None)), "5m");
    }
    #[test]
    fn fmt_reset_zero() {
        assert_eq!(fmt_reset(&usage(0, Some(0), None, None)), "0m");
    }
    #[test]
    fn fmt_reset_negative_clamped() {
        assert_eq!(fmt_reset(&usage(0, Some(-100), None, None)), "0m");
    }
    #[test]
    fn fmt_reset_none_uses_text() {
        assert_eq!(
            fmt_reset(&usage(0, None, None, Some("重置于 2 天 7 小时"))),
            "重置于 2 天 7 小时"
        );
    }
    #[test]
    fn fmt_reset_none_no_text() {
        assert_eq!(fmt_reset(&usage(0, None, None, None)), "?");
    }

    // ---------- build_data ----------
    #[test]
    fn build_data_default_template_full() {
        let mut u = HashMap::new();
        u.insert("rolling".to_string(), usage(10, Some(18000), None, None));
        u.insert("weekly".to_string(), usage(25, Some(200674), None, None));
        u.insert("monthly".to_string(), usage(50, Some(1864311), None, None));
        let s = build_data(&u, DEFAULT_DATA_TEMPLATE);
        assert!(s.contains("10%"));
        assert!(s.contains("25%"));
        assert!(s.contains("50%"));
        assert!(s.contains("5h"));
        assert!(s.contains("2d7h"));
        assert!(s.contains("21d13h"));
    }
    #[test]
    fn build_data_custom_template() {
        let mut u = HashMap::new();
        u.insert("rolling".to_string(), usage(42, Some(3600), None, None));
        u.insert("weekly".to_string(), usage(0, Some(86400), None, None));
        u.insert("monthly".to_string(), usage(0, Some(86400 * 30), None, None));
        assert_eq!(build_data(&u, "R:{rolling_percent}% W:{weekly_percent}%"), "R:42% W:0%");
    }
    #[test]
    fn build_data_missing_section_dash() {
        let mut u = HashMap::new();
        u.insert("rolling".to_string(), usage(5, Some(100), None, None));
        let s = build_data(&u, DEFAULT_DATA_TEMPLATE);
        assert!(s.contains("5%"));
        assert!(s.contains("—"));
    }
    #[test]
    fn build_data_unknown_placeholder_preserved() {
        let mut u = HashMap::new();
        u.insert("rolling".to_string(), usage(1, Some(60), None, None));
        let s = build_data(&u, "{unknown_field} {rolling_percent}%");
        assert!(s.contains("{unknown_field}"));
        assert!(s.contains("1%"));
    }
    #[test]
    fn build_data_broken_template_falls_back() {
        let mut u = HashMap::new();
        u.insert("rolling".to_string(), usage(10, Some(60), None, None));
        u.insert("weekly".to_string(), usage(20, Some(120), None, None));
        u.insert("monthly".to_string(), usage(30, Some(180), None, None));
        let s = build_data(&u, "{rolling_percent.attr}");
        assert!(s.contains("10%"));
    }

    // ---------- validate_template ----------
    #[test]
    fn validate_template_ok() {
        assert!(validate_template(DEFAULT_DATA_TEMPLATE).is_ok());
    }
    #[test]
    fn validate_template_unknown_placeholder_ok() {
        assert!(validate_template("{rolling_percent}% {custom_thing}").is_ok());
    }
    #[test]
    fn validate_template_broken_brace_err() {
        assert!(validate_template("broken {").is_err());
    }
    #[test]
    fn validate_template_attribute_access_err() {
        assert!(validate_template("{rolling_percent.nonexistent_attr}").is_err());
    }
}