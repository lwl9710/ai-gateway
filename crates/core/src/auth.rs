//! 网关密钥哈希：落库只存 sha256，比对用哈希。

use sha2::{Digest, Sha256};

/// 返回网关密钥明文的 sha256 十六进制摘要。
pub fn hash_gateway_key(plain: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(plain.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable() {
        let a = hash_gateway_key("gw-dev-123456");
        let b = hash_gateway_key("gw-dev-123456");
        assert_eq!(a, b);
        assert_ne!(a, hash_gateway_key("gw-other"));
        assert_eq!(a.len(), 64); // sha256 hex
    }
}
