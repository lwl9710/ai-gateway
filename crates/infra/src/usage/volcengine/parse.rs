//! 火山方舟响应结构体与结果构建（纯函数，便于单测）。

use serde::Deserialize;

use crate::models::{SubscriptionUsageResult, UsageExtra, UsageGroup};

use crate::usage::fail;

/// ResetTimestamp 无重置时间（session 档未开启窗口）的哨兵值。
const NO_RESET_TS: i64 = -1;

#[derive(Debug, Deserialize)]
pub(super) struct VolcResponse {
    #[serde(default, rename = "Result")]
    pub(super) result: Option<VolcResult>,
}

// 注意：serde 的 PascalCase 容器级 rename 对 snake_case 字段名（quota_usage）不会转成
// QuotaUsage（仅首字母大写），这里逐字段显式 rename 更可靠。
#[derive(Debug, Deserialize)]
pub(super) struct VolcResult {
    #[serde(default, rename = "Status")]
    status: Option<String>,
    #[serde(default, rename = "QuotaUsage")]
    quota_usage: Vec<VolcQuota>,
}

#[derive(Debug, Deserialize)]
pub(super) struct VolcQuota {
    #[serde(rename = "Level")]
    level: Option<String>,
    /// 已是百分数（0-100，可能带小数）
    #[serde(rename = "Percent")]
    percent: Option<f64>,
    #[serde(rename = "ResetTimestamp")]
    reset_timestamp: Option<i64>,
}

/// Level → 组机器名：session 复用 rolling（前端「5小时」短名与排序逻辑通用），
/// weekly/monthly 与 opencode 同名同序。
fn group_name(level: &str) -> Option<&'static str> {
    match level {
        "session" => Some("rolling"),
        "weekly" => Some("weekly"),
        "monthly" => Some("monthly"),
        _ => None,
    }
}

fn group_label(name: &str) -> &'static str {
    match name {
        "rolling" => "5小时用量",
        "weekly" => "每周用量",
        "monthly" => "每月用量",
        _ => "",
    }
}

/// 重置剩余秒：ResetTimestamp<=0 视为无重置时间（None）；否则相对 now，负值钳 0。
fn reset_in(reset_ts: Option<i64>, now: i64) -> Option<i64> {
    let ts = reset_ts?;
    if ts <= NO_RESET_TS {
        return None;
    }
    Some((ts - now).max(0))
}

pub(super) fn build_result(
    result: Option<&VolcResult>,
    now: i64,
) -> Result<SubscriptionUsageResult, SubscriptionUsageResult> {
    let Some(result) = result else {
        return Err(fail("响应中未包含用量数据（接口结构可能已变更）"));
    };

    let mut groups: Vec<UsageGroup> = Vec::new();
    for q in &result.quota_usage {
        let Some(level) = q.level.as_deref() else { continue };
        let Some(name) = group_name(level) else { continue };
        groups.push(UsageGroup {
            name: name.to_string(),
            label: group_label(name).to_string(),
            percent: q.percent.map(|p| p.round().clamp(0.0, 100.0) as i64).unwrap_or(0),
            detail: None,
            reset_in_sec: reset_in(q.reset_timestamp, now),
            reset_text: None,
            status: None,
        });
    }
    if groups.is_empty() {
        return Err(fail("响应中未包含用量数据（接口结构可能已变更）"));
    }

    let mut extra: UsageExtra = UsageExtra::default();
    if let Some(s) = result.status.as_deref() {
        extra.insert("plan_status".to_string(), s.to_string());
    }

    // 单行摘要：rolling 无重置时间 = 当前时段暂无调用（session 窗口未开启）
    let fmt = |g: &UsageGroup| match g.reset_in_sec {
        Some(_) => format!("{}%", g.percent),
        None => format!("{}%（当前时段暂无调用）", g.percent),
    };
    let parts: Vec<String> = groups.iter().map(fmt).collect();

    Ok(SubscriptionUsageResult {
        success: true,
        reason: String::new(),
        data: parts.join(" | "),
        groups,
        extra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// volengine.md 的完整样例响应（session 未开启 + weekly/monthly 有量）
    const SAMPLE: &str = r#"{
        "ResponseMetadata": {
            "RequestId": "20260822163623C08E9A626B8DF2A18BFB",
            "Action": "GetCodingPlanUsage",
            "Version": "2024-01-01",
            "Service": "ark",
            "Region": "cn-beijing"
        },
        "Result": {
            "Status": "Running",
            "UpdateTimestamp": 1787387783,
            "QuotaUsage": [
                { "Level": "session", "Percent": 0, "ResetTimestamp": -1, "Cap": 100, "RewardTotalPercent": 0 },
                { "Level": "weekly", "Percent": 8.020013466666667, "ResetTimestamp": 1787500800, "Cap": 100, "RewardTotalPercent": 0 },
                { "Level": "monthly", "Percent": 4.010006733333333, "ResetTimestamp": 1790006399, "Cap": 100, "RewardTotalPercent": 0 }
            ],
            "HasReward": false
        }
    }"#;

    #[test]
    fn parses_sample_response() {
        let resp: VolcResponse = serde_json::from_str(SAMPLE).unwrap();
        // now 取样例 UpdateTimestamp 附近，便于断言重置剩余
        let now = 1787387783i64;
        let r = build_result(resp.result.as_ref(), now).ok().unwrap();
        assert!(r.success);

        assert_eq!(r.groups.len(), 3);
        // session → rolling：Percent=0、ResetTimestamp=-1 → 无重置时间
        let rolling = &r.groups[0];
        assert_eq!(rolling.name, "rolling");
        assert_eq!(rolling.label, "5小时用量");
        assert_eq!(rolling.percent, 0);
        assert_eq!(rolling.reset_in_sec, None);
        // 摘要里 session 档带「当前时段暂无调用」
        assert!(r.data.starts_with("0%（当前时段暂无调用）"));

        let weekly = &r.groups[1];
        assert_eq!(weekly.name, "weekly");
        assert_eq!(weekly.percent, 8); // 8.02 四舍五入
        assert_eq!(weekly.reset_in_sec, Some(1787500800 - now));

        let monthly = &r.groups[2];
        assert_eq!(monthly.name, "monthly");
        assert_eq!(monthly.percent, 4); // 4.01 四舍五入
        assert_eq!(monthly.reset_in_sec, Some(1790006399 - now));

        assert_eq!(r.extra.get("plan_status").map(String::as_str), Some("Running"));
    }

    #[test]
    fn percent_clamps_and_rounds() {
        let result = VolcResult {
            status: None,
            quota_usage: vec![
                VolcQuota { level: Some("session".into()), percent: Some(123.4), reset_timestamp: Some(1000) },
                VolcQuota { level: Some("weekly".into()), percent: Some(8.6), reset_timestamp: Some(2000) },
                VolcQuota { level: Some("monthly".into()), percent: None, reset_timestamp: None },
            ],
        };
        let r = build_result(Some(&result), 0).ok().unwrap();
        assert_eq!(r.groups[0].percent, 100, "超界百分数钳到 100");
        assert_eq!(r.groups[1].percent, 9, "8.6 四舍五入 9");
        assert_eq!(r.groups[2].percent, 0, "缺 Percent 按 0");
    }

    #[test]
    fn past_reset_clamps_to_zero() {
        let result = VolcResult {
            status: None,
            quota_usage: vec![VolcQuota {
                level: Some("weekly".into()),
                percent: Some(50.0),
                reset_timestamp: Some(100),
            }],
        };
        let r = build_result(Some(&result), 1000).ok().unwrap();
        assert_eq!(r.groups[0].reset_in_sec, Some(0), "过去的重置时间钳为 0");
    }

    #[test]
    fn missing_result_or_empty_quotas_fails() {
        let r = build_result(None, 0);
        assert!(r.is_err());

        let result = VolcResult { status: None, quota_usage: vec![] };
        let r = build_result(Some(&result), 0);
        assert!(r.is_err());
        assert!(r.err().unwrap().reason.contains("未包含用量数据"));
    }

    #[test]
    fn unknown_level_skipped() {
        let result = VolcResult {
            status: None,
            quota_usage: vec![VolcQuota {
                level: Some("quarterly".into()),
                percent: Some(10.0),
                reset_timestamp: Some(100),
            }],
        };
        let r = build_result(Some(&result), 0);
        assert!(r.is_err(), "全部 Level 未知时归一为失败");
    }
}
