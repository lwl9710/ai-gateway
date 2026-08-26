//! 路由：模型别名 → 有序候选。
//! 纯逻辑，便于单测；DB 取数在 infra/store。

use rand::Rng;

/// 一条路由目标（解析自 route_targets）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteTargetRef {
    pub provider_id: String,
    pub model: String,
    pub weight: i64,
    pub position: i64,
}

/// 按策略排序候选。
///
/// - `fallback` / 未知：position 升序（确定性故障转移顺序）。
/// - `round-robin`：position 升序（起点轮转由 server.rs 维护内存计数器实现，此处仅给稳定基序列）。
/// - `weighted`：按 weight **加权随机不放回采样**——高权重候选优先被抽中作为首候选，
///   抽中后从剩余集合继续按权重抽取，产出完整故障转移序列。每次请求的序列随机，
///   长期趋于按权重比例分布（而非确定性永远打最高权重）。
/// - `least-used`：不在此处理（需 DB 用量聚合），由 store::least_used_order 排序；
///   此处退化为 position 升序，仅在不带用量的回退场景使用。
///
/// 生产入口用 `thread_rng()`；测试用 `order_targets_with_rng` 传入固定种子以可复现。
pub fn order_targets(strategy: &str, targets: Vec<RouteTargetRef>) -> Vec<RouteTargetRef> {
    order_targets_with_rng(strategy, targets, &mut rand::thread_rng())
}

/// 带可注入 RNG 的排序入口（测试用固定种子复现 weighted 分布）。
pub fn order_targets_with_rng(
    strategy: &str,
    mut targets: Vec<RouteTargetRef>,
    rng: &mut impl Rng,
) -> Vec<RouteTargetRef> {
    match strategy {
        "weighted" => weighted_shuffle(&mut targets, rng),
        _ => targets.sort_by_key(|t| t.position),
    }
    targets
}

/// 加权随机不放回采样：每轮按剩余候选 weight 成比例抽一个放到位置 i，
/// 最终序列里**靠前位置的候选是被抽中概率更高的**（首候选权重大）。
/// weight ≤ 0 按 1 处理（全 0 等价于全 1，即均匀随机顺序，仍保证总会选出）。
fn weighted_shuffle(targets: &mut [RouteTargetRef], rng: &mut impl Rng) {
    let n = targets.len();
    // 用原地选择排序：第 i 轮从 [i..n) 中按权重抽一个索引 j，与 i 交换。
    for i in 0..n.saturating_sub(1) {
        // weight 来自 DB 的 i64 且无范围校验：逐个 max(1) 转 u64 后，3 个接近
        // i64::MAX 的权重普通 sum 会溢出（debug panic / release 回绕，回绕到 0 时
        // gen_range(0..0) 也 panic）。饱和求和封顶即可：极端权重下分布略有偏置，
        // 但不 panic、不改变正常取值的分布。
        let weights: Vec<u64> = targets[i..n]
            .iter()
            .map(|t| t.weight.max(1) as u64)
            .collect();
        let total: u64 = weights.iter().fold(0u64, |acc, w| acc.saturating_add(*w));
        debug_assert!(total >= 1, "每个权重 >= 1，饱和和必 >= 1");
        let pick = rng.gen_range(0..total);
        let mut acc: u64 = 0;
        let mut chosen_rel = 0usize;
        for (k, w) in weights.iter().enumerate() {
            // 与 total 同款饱和加法：total 饱和到 u64::MAX 后，pick 可能落在裸加法
            // 会溢出的尾部区间；acc 饱和后 pick < acc 恒成立，选中逻辑不变
            acc = acc.saturating_add(*w);
            if pick < acc {
                chosen_rel = k;
                break;
            }
        }
        targets.swap(i, i + chosen_rel);
    }
}

/// 确定性地选出某策略下的「首选」候选索引（用于 /v1/models 的 owned_by 等不随机的展示）：
/// - `weighted`：weight 最大者（平局取 position 最小），**不随机**——展示尽量稳定。
/// - 其它（fallback / round-robin / least-used）：position 最小者。
///
/// 返回 None 表示 refs 为空。
pub fn primary_target_index(strategy: &str, refs: &[RouteTargetRef]) -> Option<usize> {
    if refs.is_empty() {
        return None;
    }
    if strategy == "weighted" {
        // weight 最大为首选；平局 position 最小。
        refs.iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                a.weight
                    .cmp(&b.weight)
                    .then_with(|| b.position.cmp(&a.position)) // weight 相同取 position 较小者
            })
            .map(|(i, _)| i)
    } else {
        // position 最小为首选。
        refs.iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.position.cmp(&b.position))
            .map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(provider: &str, model: &str, weight: i64, position: i64) -> RouteTargetRef {
        RouteTargetRef { provider_id: provider.into(), model: model.into(), weight, position }
    }

    #[test]
    fn fallback_orders_by_position() {
        let targets = vec![t("b", "m", 1, 1), t("a", "m", 1, 0), t("c", "m", 1, 2)];
        let ordered = order_targets("fallback", targets);
        assert_eq!(ordered.iter().map(|x| x.provider_id.as_str()).collect::<Vec<_>>(), vec!["a", "b", "c"]);
    }

    #[test]
    fn round_robin_baseline_orders_by_position() {
        // round-robin 的起点轮转在 server.rs 做内存旋转；此函数仅提供稳定基序列（position 升序）。
        let targets = vec![t("b", "m", 1, 1), t("a", "m", 1, 0), t("c", "m", 1, 2)];
        let ordered = order_targets("round-robin", targets);
        assert_eq!(ordered.iter().map(|x| x.provider_id.as_str()).collect::<Vec<_>>(), vec!["a", "b", "c"]);
    }

    #[test]
    fn weighted_high_weight_wins_first_mostly() {
        // 权重 9 vs 1：固定种子重复抽样，首候选多数应为高权重 b。
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let targets = vec![t("a", "m", 1, 0), t("b", "m", 9, 1)];
        let mut b_first = 0usize;
        for seed in 0..1000u64 {
            let mut rng = StdRng::seed_from_u64(seed);
            let ordered = order_targets_with_rng("weighted", targets.clone(), &mut rng);
            if ordered[0].provider_id == "b" {
                b_first += 1;
            }
        }
        // 期望约 90% 首候选为 b（权重 9/10）。允许 ±5% 波动。
        assert!(b_first > 850, "加权随机首候选分布偏离：{}/1000", b_first);
        assert!(b_first < 950, "加权随机意外的过于确定：{}/1000", b_first);
    }

    #[test]
    fn weighted_preserves_all_candidates() {
        // 不放回采样应遍历返回全部候选，不丢不重。
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let targets = vec![t("a", "m", 3, 0), t("b", "m", 1, 1), t("c", "m", 2, 2)];
        let mut rng = StdRng::seed_from_u64(42);
        let ordered = order_targets_with_rng("weighted", targets.clone(), &mut rng);
        let mut got: Vec<&str> = ordered.iter().map(|x| x.provider_id.as_str()).collect();
        got.sort_unstable();
        assert_eq!(got, vec!["a", "b", "c"]);
    }

    #[test]
    fn weighted_zero_weights_falls_back() {
        // 全 0 权重被 .max(1) 兜成全 1：均匀随机顺序（非 position 升序），不丢候选。
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let targets = vec![t("a", "m", 0, 0), t("b", "m", 0, 1)];
        let mut rng = StdRng::seed_from_u64(7);
        let ordered = order_targets_with_rng("weighted", targets, &mut rng);
        assert_eq!(ordered.len(), 2);
    }

    #[test]
    fn weighted_huge_weights_do_not_panic() {
        // 权重接近 i64::MAX（DB 无范围校验）：求和须饱和不溢出，release 回绕到 0 会让
        // gen_range(0..0) panic；同时不丢候选。
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let targets = vec![
            t("a", "m", i64::MAX, 0),
            t("b", "m", i64::MAX - 1, 1),
            t("c", "m", i64::MAX - 2, 2),
        ];
        let mut rng = StdRng::seed_from_u64(1);
        let ordered = order_targets_with_rng("weighted", targets, &mut rng);
        assert_eq!(ordered.len(), 3);
    }
}