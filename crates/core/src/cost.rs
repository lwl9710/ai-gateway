//! 费用计算：纯逻辑，便于单测。

/// 模型单价（每 1000 token，USD）。cache 相关字段仅 Anthropic prompt caching 使用。
#[derive(Debug, Clone, Copy, Default)]
pub struct Pricing {
    pub input_per_1k: f64,
    pub output_per_1k: f64,
    /// 写入缓存的输入 token 单价（Anthropic 约 1.25x input）。
    pub cache_creation_input_per_1k: f64,
    /// 命中缓存的输入 token 单价（Anthropic 约 0.1x input）。
    pub cache_read_input_per_1k: f64,
}

/// 按单价与用量计算费用（USD）。
/// prompt/output 按各自单价；cache_creation / cache_read 按缓存档位单价。
pub fn compute_cost(p: &Pricing, u: &crate::Usage) -> f64 {
    (u.prompt_tokens as f64 / 1000.0) * p.input_per_1k
        + (u.completion_tokens as f64 / 1000.0) * p.output_per_1k
        + (u.cache_creation_tokens as f64 / 1000.0) * p.cache_creation_input_per_1k
        + (u.cache_read_tokens as f64 / 1000.0) * p.cache_read_input_per_1k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Usage;

    #[test]
    fn cost_basic() {
        // gpt-4o: $2.5/1k in, $10/1k out；1000 in + 500 out，无 cache
        let p = Pricing { input_per_1k: 0.0025, output_per_1k: 0.01, ..Default::default() };
        let u = Usage { prompt_tokens: 1000, completion_tokens: 500, ..Default::default() };
        assert!((compute_cost(&p, &u) - (0.0025 + 0.005)).abs() < 1e-9);
    }

    #[test]
    fn cost_zero() {
        let p = Pricing::default();
        let u = Usage { prompt_tokens: 9999, completion_tokens: 9999, ..Default::default() };
        assert_eq!(compute_cost(&p, &u), 0.0);
    }

    #[test]
    fn cost_cache_tiers() {
        // claude-sonnet-4: in 0.003, out 0.015, cache_creation 0.00375(1.25x), cache_read 0.0003(0.1x)
        let p = Pricing {
            input_per_1k: 0.003,
            output_per_1k: 0.015,
            cache_creation_input_per_1k: 0.00375,
            cache_read_input_per_1k: 0.0003,
        };
        let u = Usage {
            prompt_tokens: 1000,        // 1000 * 0.003 / 1000 = 0.003
            completion_tokens: 2000,    // 2000 * 0.015 / 1000 = 0.03
            cache_creation_tokens: 4000, // 4000 * 0.00375 / 1000 = 0.015
            cache_read_tokens: 8000,    // 8000 * 0.0003 / 1000 = 0.0024
        };
        assert!((compute_cost(&p, &u) - (0.003 + 0.03 + 0.015 + 0.0024)).abs() < 1e-9);
    }
}
