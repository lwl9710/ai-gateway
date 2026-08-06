//! 费用计算：纯逻辑，便于单测。

/// 按 token 量与单价计算费用（USD）。
/// `input_per_1k` / `output_per_1k` 为每 1000 token 单价。
pub fn compute_cost(input_per_1k: f64, output_per_1k: f64, prompt: u64, completion: u64) -> f64 {
    (prompt as f64 / 1000.0) * input_per_1k + (completion as f64 / 1000.0) * output_per_1k
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cost_basic() {
        // gpt-4o: $2.5/1k in, $10/1k out；1000 in + 500 out
        let c = compute_cost(0.0025, 0.01, 1000, 500);
        assert!((c - (0.0025 + 0.005)).abs() < 1e-9);
    }

    #[test]
    fn cost_zero() {
        assert_eq!(compute_cost(0.0, 0.0, 9999, 9999), 0.0);
    }
}
