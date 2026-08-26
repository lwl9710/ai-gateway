//! 重试与冷却策略：纯函数，便于单测。

use crate::store::util::epoch_secs;

pub(super) const MAX_ATTEMPTS: usize = 4;
pub(super) const COOLDOWN_SECS: i64 = 30;

/// 计算密钥冷却到期时间戳（Unix 秒）。
/// 优先取上游 429 的 `Retry-After` 头：支持秒数与 HTTP-date 两种形式，
/// 均上限 COOLDOWN_SECS 以免上游返回异常值导致密钥被过长冻结；
/// 无该头或解析失败则用固定 COOLDOWN_SECS。
pub(super) fn cooldown_until(resp: &reqwest::Response) -> i64 {
    let now = epoch_secs();
    if let Some(ra) = resp.headers().get(reqwest::header::RETRY_AFTER) {
        if let Ok(s) = ra.to_str() {
            let trimmed = s.trim();
            // 秒数形式（最常见）
            if let Ok(secs) = trimmed.parse::<i64>() {
                return now + secs.clamp(1, COOLDOWN_SECS);
            }
            // HTTP-date 形式（RFC 7231）
            if let Ok(t) = httpdate::parse_http_date(trimmed) {
                if let Ok(dur) = t.duration_since(std::time::UNIX_EPOCH) {
                    return now + (dur.as_secs() as i64 - now).clamp(1, COOLDOWN_SECS);
                }
            }
        }
    }
    now + COOLDOWN_SECS
}

/// 判断该 HTTP 状态码是否应冷却密钥。
/// 仅在"密钥可能有问题 / 被限流"时冷却，避免请求格式等客户端错误（400/404 等）
/// 误冻密钥——这类错误换密钥重试结果相同，且非密钥责任，冷却会牵连正当请求。
/// - 401/403：鉴权失败（密钥失效/越权）→ 冷却
/// - 408：上游请求超时 → 冷却
/// - 429：限流 → 冷却（尊重 Retry-After）
/// - 5xx：上游/网关错误 → 冷却
/// - 其它（400/404/422 等）：客户端请求问题 → 不冷却
pub(super) fn should_cooldown_status(code: u16) -> bool {
    matches!(code, 401 | 403 | 408 | 429) || (500..=599).contains(&code)
}

/// 判断该 HTTP 状态码是否值得**同候选重试**（区别于跨候选故障转移）。
/// - 5xx：上游/网关瞬时错误，换同 key 重试可能恢复 → 可重试
/// - 429：限流，需尊重 Retry-After 冷却而非立即重打 → 不重试（走冷却）
/// - 4xx 其它（400/404/401/403 等）：请求/密钥问题，重试结果相同 → 不重试
pub(super) fn retryable_status(code: u16) -> bool {
    (500..=599).contains(&code)
}

/// 第 `attempt` 次重试（1-based）前的指数退避时长：`base * 2^(attempt-1)` 毫秒。
/// attempt=0 表示首次发送，不退避。u64 溢出时回退到 base（实际 config 不会触达）。
pub(super) fn backoff_ms(base: u64, attempt: u32) -> u64 {
    if attempt == 0 || base == 0 {
        return 0;
    }
    base.saturating_mul(2u64.saturating_pow(attempt.saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::{backoff_ms, retryable_status, should_cooldown_status};

    #[test]
    fn backoff_progression_is_exponential() {
        // 首次发送不退避；重试按 base * 2^(attempt-1) 翻倍
        assert_eq!(backoff_ms(500, 0), 0);
        assert_eq!(backoff_ms(500, 1), 500);
        assert_eq!(backoff_ms(500, 2), 1000);
        assert_eq!(backoff_ms(500, 3), 2000);
        assert_eq!(backoff_ms(0, 3), 0);
        // 防溢出：saturating_mul 在极大 attempt 下封顶为 u64::MAX 而不回绕成小值
        assert_eq!(backoff_ms(1_000_000, 30), 1_000_000u64.saturating_mul(1 << 29));
    }

    #[test]
    fn retryable_only_5xx() {
        // 5xx 可重试
        assert!(retryable_status(500));
        assert!(retryable_status(502));
        assert!(retryable_status(599));
        // 429 走冷却不重试（尊重 Retry-After）
        assert!(!retryable_status(429));
        // 4xx 客户端错误不重试
        assert!(!retryable_status(400));
        assert!(!retryable_status(404));
        assert!(!retryable_status(401));
    }

    #[test]
    fn cooldown_vs_retryable_orthogonal() {
        // 5xx：既冷却又可重试（先重试，用尽后再冷却）
        assert!(should_cooldown_status(503) && retryable_status(503));
        // 429：冷却但不重试（直接冷却切下一候选）
        assert!(should_cooldown_status(429) && !retryable_status(429));
        // 400：既不冷却也不重试（仅切下一候选）
        assert!(!should_cooldown_status(400) && !retryable_status(400));
    }
}
