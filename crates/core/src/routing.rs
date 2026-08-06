//! 路由：模型别名 → 有序候选。
//! 纯逻辑，便于单测；DB 取数在 infra/store。

/// 一条路由目标（解析自 route_targets）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteTargetRef {
    pub provider_id: String,
    pub model: String,
    pub weight: i64,
    pub position: i64,
}

/// 按策略排序候选：
/// - `fallback` / `round-robin`：按 position 升序（故障转移顺序）
/// - `weighted`：按 weight 降序，再按 position
pub fn order_targets(strategy: &str, mut targets: Vec<RouteTargetRef>) -> Vec<RouteTargetRef> {
    match strategy {
        "weighted" => targets.sort_by(|a, b| b.weight.cmp(&a.weight).then(a.position.cmp(&b.position))),
        _ => targets.sort_by_key(|t| t.position),
    }
    targets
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
    fn weighted_orders_by_weight_desc() {
        let targets = vec![t("a", "m", 1, 0), t("b", "m", 9, 1), t("c", "m", 5, 2)];
        let ordered = order_targets("weighted", targets);
        assert_eq!(ordered.iter().map(|x| x.provider_id.as_str()).collect::<Vec<_>>(), vec!["b", "c", "a"]);
    }
}
