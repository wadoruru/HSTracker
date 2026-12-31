//! RelativeCostPoolCard 与 StateValuePoolCard。相对费用保留完整网格，只根据目标取统计桶；
//! 由状态确定费用的卡同时收窄网格。离线统计按桶并集计算，每档只取一次。
use crate::pool_stats::pool_stats;
use crate::related::PoolSummary;
use hs_carddb::{CardIdx, CardType, db};
use std::collections::BTreeSet;

use super::CostRule;
impl CostRule {
    /// 牌池已按费用升序。要求费用不存在时升级向下找、降级向上找，超出两端取边界。
    pub fn select(self, pool: &mut Vec<CardIdx>, targets: &[(i64, i32)]) -> PoolSummary {
        let cost = |i: CardIdx| i64::from(db().card(i).cost());
        let mut selected = BTreeSet::new();
        for &(base, offset) in targets {
            let desired = base.saturating_add(i64::from(offset));
            let idx = if offset >= 0 {
                pool.partition_point(|&i| cost(i) <= desired)
                    .saturating_sub(1)
            } else {
                pool.partition_point(|&i| cost(i) < desired)
                    .min(pool.len().saturating_sub(1))
            };
            if let Some(&i) = pool.get(idx) {
                selected.insert(cost(i));
            }
        }
        let bucket: Vec<_> = pool
            .iter()
            .copied()
            .filter(|&i| selected.contains(&cost(i)))
            .collect();
        let Some(stats) = pool_stats(&bucket) else {
            return PoolSummary::NoTargets {
                has_minions: pool
                    .iter()
                    .any(|&i| db().card(i).card_type() != CardType::Spell),
                count: pool.len(),
            };
        };
        let count = bucket.len();
        if !matches!(self, Self::Relative(..)) {
            *pool = bucket
        }
        PoolSummary::Cards { stats, count }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Targets;
    use super::*;
    use hs_carddb::cards::*;
    #[test]
    fn buckets_follow_offset_direction_and_count_each_cost_once() {
        let mut cards = vec![CS2_231, CS2_029, CS2_200];
        let all = cards.clone();
        let rule = CostRule::Relative(Targets::Board, 1);
        let PoolSummary::Cards { stats, count } =
            rule.select(&mut cards, &[(1, 1), (1, 1), (4, -1)])
        else {
            panic!()
        };
        assert_eq!(count, 2);
        // 目标 2 向下取 0 费小精灵，目标 3 向上取 4 费火球术。
        assert_eq!(stats.median_cost_x10, 20);
        assert_eq!(cards, all);
        assert!(matches!(
            rule.select(&mut cards, &[]),
            PoolSummary::NoTargets {
                has_minions: true,
                count: 3
            }
        ));
        CostRule::Mana.select(&mut cards, &[(99, 0)]);
        assert_eq!(cards, [CS2_200]);
    }
}
