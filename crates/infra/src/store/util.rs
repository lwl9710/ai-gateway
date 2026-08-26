//! store 内部共享的小工具：时间戳、主键生成、密钥掩码。

/// 当前 Unix 时间戳（秒）。server 侧转发/冷却逻辑同样复用此处实现。
pub(crate) fn epoch_secs() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(super) fn epoch_nanos() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// usage_records 主键：毫秒时间戳 + 16 位十六进制随机后缀。
/// 纯纳秒在多线程并发下可能撞车（PK 冲突导致 INSERT 失败丢一条），随机后缀消除该可能。
pub(super) fn record_id() -> String {
    use rand::Rng;
    let ms = epoch_nanos() as i64 / 1_000_000;
    let suffix: u64 = rand::thread_rng().gen();
    format!("u-{ms:x}-{suffix:016x}")
}

/// 密钥掩码：保留前 7 + 后 4，便于区分多把密钥，且不足以还原密钥。
pub(super) fn mask_secret(s: &str) -> Option<String> {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if n == 0 {
        return None;
    }
    if n <= 8 {
        let head: String = chars.iter().take(n.min(3)).collect();
        let stars = "*".repeat(n.saturating_sub(n.min(3)));
        Some(format!("{head}{stars}"))
    } else {
        let head: String = chars.iter().take(7).collect();
        let tail: String = chars.iter().skip(n.saturating_sub(4)).collect();
        Some(format!("{head}…{tail}"))
    }
}
