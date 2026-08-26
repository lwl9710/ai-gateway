//! Kimi 响应结构体与结果构建（纯函数，便于单测）。

use serde::Deserialize;

use crate::models::{SubscriptionUsageResult, UsageExtra, UsageGroup};

use crate::usage::fail;

// ===== 响应结构（字符串数字字段用 String 收，转 i64 时容错）=====

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct KimiResponse {
    user: Option<KimiUser>,
    usage: Option<KimiDetail>,
    #[serde(default)]
    limits: Vec<KimiLimit>,
    parallel: Option<KimiParallel>,
    authentication: Option<KimiAuth>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KimiUser {
    region: Option<String>,
    membership: Option<KimiMembership>,
}

#[derive(Debug, Deserialize)]
struct KimiMembership {
    level: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KimiDetail {
    limit: Option<String>,
    used: Option<String>,
    remaining: Option<String>,
    reset_time: Option<String>,
}

#[derive(Debug, Deserialize)]
struct KimiLimit {
    window: Option<KimiWindow>,
    detail: Option<KimiDetail>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KimiWindow {
    duration: Option<i64>,
    time_unit: Option<String>,
}

#[derive(Debug, Deserialize)]
struct KimiParallel {
    limit: Option<String>,
}

#[derive(Debug, Deserialize)]
struct KimiAuth {
    scope: Option<String>,
}

// ===== 结果构建 =====

/// 数值字段解析：缺失/畸形（小数、千分位等非 i64 形态）→ None。
/// 不静默归 0：limit 畸形会被算成"用量 0%"、used+remaining 双缺失被推算成"100% 用满"，
/// 异常数据伪装成确定值展示。调用方对 None 跳过该组。
fn parse_num(s: &Option<String>) -> Option<i64> {
    s.as_deref()
        .map(str::trim)
        .and_then(|v| v.parse::<i64>().ok())
}

/// used/limit → 已用百分比；limit<=0 时防除零返回 0。
/// used 来自远端 API 字符串直转 i64：saturating_mul 防极大值在 debug panic / release 回绕。
fn percent_of(used: i64, limit: i64) -> i64 {
    if limit <= 0 {
        return 0;
    }
    (used.saturating_mul(100) / limit).clamp(0, 100)
}

/// resetTime（RFC3339）→ 相对 now 的剩余秒数（负值钳 0）；解析失败为 None。
fn reset_in(reset_time: &Option<String>, now: i64) -> Option<i64> {
    reset_time
        .as_deref()
        .and_then(parse_rfc3339_unix)
        .map(|t| (t - now).max(0))
}

/// 窗口人性化：duration=300 + TIME_UNIT_MINUTE → "5小时额度"。
fn window_label(w: Option<&KimiWindow>) -> String {
    let Some(w) = w else {
        return "窗口限流".to_string();
    };
    match (w.duration, w.time_unit.as_deref()) {
        // 整小时的分钟窗口按小时展示（300 分钟 = 5 小时额度）
        (Some(d), Some("TIME_UNIT_MINUTE")) if d % 60 == 0 => format!("{}小时额度", d / 60),
        (Some(d), Some("TIME_UNIT_MINUTE")) => format!("{d}分钟额度"),
        (Some(d), Some("TIME_UNIT_HOUR")) => format!("{d}小时额度"),
        (Some(d), Some("TIME_UNIT_SECOND")) => format!("{d}秒额度"),
        (Some(d), Some("TIME_UNIT_DAY")) => format!("{d}天额度"),
        // 未知单位原样拼，不丢信息
        (Some(d), Some(other)) => format!("窗口限流 {d} {other}"),
        (Some(d), None) => format!("窗口限流 {d}"),
        (None, _) => "窗口限流".to_string(),
    }
}

/// 窗口组机器名：window_300m / window_5m 等（m=分钟, s=秒, h=小时, d=天）。
fn window_name(idx: usize, w: Option<&KimiWindow>) -> String {
    let Some(w) = w else {
        return format!("window_{idx}");
    };
    let suffix = match w.time_unit.as_deref() {
        Some("TIME_UNIT_SECOND") => "s",
        Some("TIME_UNIT_MINUTE") => "m",
        Some("TIME_UNIT_HOUR") => "h",
        Some("TIME_UNIT_DAY") => "d",
        _ => "",
    };
    match w.duration {
        Some(d) => format!("window_{d}{suffix}"),
        None => format!("window_{idx}"),
    }
}

pub(super) fn build_result(
    resp: &KimiResponse,
    now: i64,
) -> Result<SubscriptionUsageResult, SubscriptionUsageResult> {
    let mut groups: Vec<UsageGroup> = Vec::new();
    let mut extra: UsageExtra = UsageExtra::default();

    // 窗口限流在前（5小时额度优先展示；detail.used 缺省时按 limit-remaining 推算）。
    // limit 缺失/畸形、或 used 与 remaining 均无法解析时跳过该组：数值不明时强行
    // 展示会把异常数据算成 0% / 100% 的确定值。
    for (idx, l) in resp.limits.iter().enumerate() {
        let Some(d) = &l.detail else { continue };
        let Some(limit) = parse_num(&d.limit) else { continue };
        let used = parse_num(&d.used).or_else(|| {
            parse_num(&d.remaining).map(|remaining| limit - remaining)
        });
        let Some(used) = used else { continue };
        groups.push(UsageGroup {
            name: window_name(idx, l.window.as_ref()),
            label: window_label(l.window.as_ref()),
            percent: percent_of(used, limit),
            detail: None,
            reset_in_sec: reset_in(&d.reset_time, now),
            reset_text: None,
            status: None,
        });
    }

    // 周期额度（周额度）；数值明细只进单行摘要，不进组（前端不展示）
    let mut period_summary: Option<String> = None;
    if let Some(u) = &resp.usage {
        if let Some(limit) = parse_num(&u.limit) {
            // 与窗口组同口径：used 缺省按 remaining 推算，两者均无法解析时跳过
            let used = parse_num(&u.used).or_else(|| {
                parse_num(&u.remaining).map(|remaining| limit - remaining)
            });
            if let Some(used) = used {
                let remaining = parse_num(&u.remaining).unwrap_or(limit - used);
                period_summary = Some(format!("已用 {used} / {limit}，剩余 {remaining}"));
                groups.push(UsageGroup {
                    name: "period".to_string(),
                    label: "周额度".to_string(),
                    percent: percent_of(used, limit),
                    detail: None,
                    reset_in_sec: reset_in(&u.reset_time, now),
                    reset_text: None,
                    status: None,
                });
            }
        }
    }

    if groups.is_empty() {
        return Err(fail("响应中未包含用量数据（接口结构可能已变更）"));
    }

    // 附加信息（机器键，前端映射中文）
    if let Some(user) = &resp.user {
        if let Some(level) = user.membership.as_ref().and_then(|m| m.level.clone()) {
            extra.insert("membership_level".to_string(), level);
        }
        if let Some(region) = &user.region {
            extra.insert("region".to_string(), region.clone());
        }
    }
    if let Some(p) = &resp.parallel {
        if let Some(limit) = &p.limit {
            extra.insert("parallel_limit".to_string(), limit.clone());
        }
    }
    if let Some(a) = &resp.authentication {
        if let Some(scope) = &a.scope {
            extra.insert("auth_scope".to_string(), scope.clone());
        }
    }

    // 单行摘要：周期额度 + 并发上限
    let mut parts: Vec<String> = Vec::new();
    if let Some(s) = &period_summary {
        parts.push(format!("额度 {s}"));
    }
    if let Some(p) = extra.get("parallel_limit") {
        parts.push(format!("并发上限 {p}"));
    }

    Ok(SubscriptionUsageResult {
        success: true,
        reason: String::new(),
        data: parts.join(" | "),
        groups,
        extra,
    })
}

// ===== RFC3339 解析（不引入 chrono/time 新依赖）=====

/// 解析 RFC3339 时间戳（容忍小数秒与 Z/+08:00 偏移）为 Unix 秒。
/// 支持形如 "2026-08-28T12:30:45.634392Z"、"2026-08-28T12:30:45+08:00"。
fn parse_rfc3339_unix(s: &str) -> Option<i64> {
    let s = s.trim();
    // 至少 "YYYY-MM-DDTHH:MM:SS" 19 字符
    if s.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let minute: i64 = s.get(14..16)?.parse().ok()?;
    let second: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    // day 按月份实际天数校验（含闰年）：不校验时 "2026-02-30" 会顺延成 3 月初的时间戳
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month: i64 = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    // 时分秒范围：不校验时 "99:99:99" 会产出偏大 355 小时的时间戳透传给倒计时
    if !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    // 时区偏移：Z | +HH:MM | -HH:MM（小数秒在偏移之前，先跳过）
    let rest = &s[19..];
    let rest = match rest.find(['Z', '+', '-']) {
        Some(i) => &rest[i..],
        None if rest.is_empty() || rest.starts_with('.') => "Z",
        None => return None,
    };
    let offset_sec: i64 = if rest == "Z" {
        0
    } else {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let h: i64 = rest.get(1..3)?.parse().ok()?;
        let m: i64 = rest.get(4..6)?.parse().ok()?;
        sign * (h * 3600 + m * 60)
    };

    // days-from-civil（Howard Hinnant 算法）：公历日期 → 1970-01-01 起天数
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (month + 9) % 12; // [0, 11]，3 月=0
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;

    Some(days * 86400 + hour * 3600 + minute * 60 + second - offset_sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// required.md 的完整样例响应
    const SAMPLE: &str = r#"{
        "user": {
            "userId": "da43vfnqmogt67obbf00",
            "region": "REGION_CN",
            "membership": { "level": "LEVEL_INTERMEDIATE" },
            "businessId": ""
        },
        "usage": {
            "limit": "100", "used": "6", "remaining": "94",
            "resetTime": "2026-08-28T12:30:45.634392Z"
        },
        "limits": [
            {
                "window": { "duration": 300, "timeUnit": "TIME_UNIT_MINUTE" },
                "detail": { "limit": "100", "remaining": "100", "resetTime": "2026-08-22T03:30:45.634392Z" }
            }
        ],
        "parallel": { "limit": "20" },
        "totalQuota": {},
        "authentication": { "method": "METHOD_API_KEY", "scope": "FEATURE_CODING" },
        "subType": "TYPE_PURCHASE",
        "domain": "DOMAIN_NEXUS"
    }"#;

    #[test]
    fn parses_sample_response() {
        let resp: KimiResponse = serde_json::from_str(SAMPLE).unwrap();
        // now 取周期 resetTime 前 6 天，便于断言 reset_in_sec
        let now = parse_rfc3339_unix("2026-08-22T12:30:45Z").unwrap();
        let r = build_result(&resp, now).ok().unwrap();
        assert!(r.success);

        assert_eq!(r.groups.len(), 2);
        // 窗口组在前
        let window = &r.groups[0];
        assert_eq!(window.name, "window_300m");
        assert_eq!(window.label, "5小时额度");
        // detail 无 used 字段：按 limit-remaining 推算百分比
        assert_eq!(window.percent, 0);
        assert_eq!(window.detail, None, "数值明细不进组");

        let period = &r.groups[1];
        assert_eq!(period.name, "period");
        assert_eq!(period.label, "周额度");
        assert_eq!(period.percent, 6);
        assert_eq!(period.detail, None);
        assert_eq!(period.reset_in_sec, Some(6 * 86400));

        assert_eq!(
            r.extra.get("membership_level").map(String::as_str),
            Some("LEVEL_INTERMEDIATE")
        );
        assert_eq!(r.extra.get("region").map(String::as_str), Some("REGION_CN"));
        assert_eq!(r.extra.get("parallel_limit").map(String::as_str), Some("20"));
        assert_eq!(
            r.extra.get("auth_scope").map(String::as_str),
            Some("FEATURE_CODING")
        );
        assert!(r.data.contains("并发上限 20"));
    }

    #[test]
    fn zero_limit_does_not_divide_by_zero() {
        let json = r#"{ "usage": { "limit": "0", "used": "0", "remaining": "0" } }"#;
        let resp: KimiResponse = serde_json::from_str(json).unwrap();
        let r = build_result(&resp, 0).ok().unwrap();
        assert_eq!(r.groups[0].percent, 0);
    }

    #[test]
    fn empty_usage_fails() {
        let resp: KimiResponse = serde_json::from_str("{}").unwrap();
        let r = build_result(&resp, 0);
        assert!(r.is_err(), "无用量组应归一为失败");
        let err = r.err().unwrap();
        assert!(!err.success);
        assert!(err.reason.contains("未包含用量数据"));
    }

    #[test]
    fn parses_rfc3339_variants() {
        // 与已知 Unix 时间对拍：2026-08-28T12:30:45Z
        let expected = 1787920245i64;
        assert_eq!(
            parse_rfc3339_unix("2026-08-28T12:30:45.634392Z"),
            Some(expected)
        );
        assert_eq!(parse_rfc3339_unix("2026-08-28T12:30:45Z"), Some(expected));
        // +08:00 偏移：同一时刻的东八区表示
        assert_eq!(
            parse_rfc3339_unix("2026-08-28T20:30:45+08:00"),
            Some(expected)
        );
        // 负偏移
        assert_eq!(
            parse_rfc3339_unix("2026-08-28T07:30:45-05:00"),
            Some(expected)
        );
        // 非法输入
        assert_eq!(parse_rfc3339_unix("not-a-time"), None);
        assert_eq!(parse_rfc3339_unix("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn rfc3339_rejects_out_of_range_time_and_invalid_day() {
        // 时分秒越界：不得产出偏大时间戳（否则倒计时显示异常大的剩余）
        assert_eq!(parse_rfc3339_unix("2026-08-28T99:99:99Z"), None);
        assert_eq!(parse_rfc3339_unix("2026-08-28T12:60:45Z"), None);
        assert_eq!(parse_rfc3339_unix("2026-08-28T12:30:61Z"), None);
        // 日期不在当月天数内：不得顺延成下月时间戳
        assert_eq!(parse_rfc3339_unix("2026-02-30T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_unix("2026-04-31T00:00:00Z"), None);
        // 2026 非闰年 / 2024 闰年
        assert_eq!(parse_rfc3339_unix("2026-02-29T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_unix("2024-02-29T00:00:00Z"), Some(1709164800));
    }

    #[test]
    fn malformed_numbers_skip_group_instead_of_faking_values() {
        // limit 畸形（小数）：跳过该组，不得展示假的 0%
        let json = r#"{ "limits": [ { "window": { "duration": 300, "timeUnit": "TIME_UNIT_MINUTE" },
            "detail": { "limit": "8.5", "remaining": "1" } } ] }"#;
        let resp: KimiResponse = serde_json::from_str(json).unwrap();
        let r = build_result(&resp, 0);
        assert!(r.is_err(), "畸形数值全部跳过后应归一为失败");

        // used 与 remaining 均缺失：跳过（旧实现 remaining 缺失归 0 会推算成 100% 用满）
        let json = r#"{ "limits": [ { "window": { "duration": 300, "timeUnit": "TIME_UNIT_MINUTE" },
            "detail": { "limit": "100" } } ],
            "usage": { "limit": "100", "used": "6", "remaining": "94" } }"#;
        let resp: KimiResponse = serde_json::from_str(json).unwrap();
        let r = build_result(&resp, 0).ok().unwrap();
        assert_eq!(r.groups.len(), 1, "窗口组被跳过，仅剩周期组");
        assert_eq!(r.groups[0].name, "period");
    }

    #[test]
    fn reset_clamps_negative_to_zero() {
        let reset_time = Some("2020-01-01T00:00:00Z".to_string());
        let now = parse_rfc3339_unix("2026-08-22T00:00:00Z").unwrap();
        assert_eq!(reset_in(&reset_time, now), Some(0), "过去的重置时间应钳为 0");
    }
}
