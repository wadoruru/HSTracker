//! 复活类关联卡。按死亡事件取牌，不能从当前坟场区反推死亡记录。
use super::{CardFilterExpr, Context, Predicates, program::Mode};
#[cfg(test)]
use crate::rules_toml;
use hs_carddb::{CardClass, CardIdx, GameTag, db};
use hs_model::CardRow;
use std::collections::BTreeSet;

/// 星舰与奇利亚斯按组件重算身材和机制。空组件列表也会覆盖原机制。
#[derive(Debug)]
pub struct ProcessedCard {
    pub row: CardRow,
    pub mechanics: Option<Vec<GameTag>>,
}

impl ProcessedCard {
    pub(crate) fn card(&self) -> hs_carddb::Card {
        self.row.card.card().expect("还原后的牌一定来自卡库")
    }
    pub(crate) fn has(&self, tag: GameTag) -> bool {
        self.mechanics
            .as_ref()
            .map_or_else(|| self.card().has_mechanic(tag), |tags| tags.contains(&tag))
    }

    pub fn new(id: CardIdx) -> Self {
        Self {
            row: CardRow::new(id.into()),
            mechanics: None,
        }
    }
    pub fn assembled(
        id: CardIdx,
        pieces: impl Iterator<Item = CardIdx>,
        minimum_cost: i32,
    ) -> Self {
        let mut row = CardRow::new(id.into());
        row.cost = 0;
        row.attack = 0;
        row.health = 0;
        let mut tags = Vec::new();
        for idx in pieces {
            let part = db().card(idx);
            row.cost += part.cost();
            row.attack += part.attack();
            row.health += part.health();
            tags.extend(part.mechanics());
        }
        row.cost = row.cost.max(minimum_cost);
        Self {
            row,
            mechanics: Some(tags),
        }
    }
}

#[derive(Debug)]
pub(super) struct Pool {
    pub(super) condition: CardFilterExpr,
    pub(super) mode: Mode,
}

impl Predicates {
    /// 先查源卡再消费迭代器；普通卡不会遍历死亡记录。
    pub fn from_dead_minions(
        &self,
        source: &str,
        class: CardClass,
        dead: impl Iterator<Item = ProcessedCard>,
    ) -> Option<Vec<CardIdx>> {
        let (&source, pool) = self.dead.get_key_value(source)?;
        let mut seen = BTreeSet::new();
        let mut cards = Vec::new();
        for m in dead {
            let Some(card) = m.row.card.card() else {
                continue;
            };
            let ctx = Context {
                source,
                class,
                mechanics: m.mechanics.as_deref(),
                deck: &[],
                played: &[],
            };
            if pool.condition.matches(&m.row, &ctx)
                && (pool.mode == Mode::All || seen.insert(card.card_id()))
            {
                cards.push((card.idx(), m.row.cost));
            }
        }
        // Swift sorted 保留同费的死亡顺序。
        if pool.mode == Mode::DistinctAscending {
            cards.sort_by_key(|c| c.1);
        } else {
            cards.sort_by_key(|c| std::cmp::Reverse(c.1));
        }
        (!cards.is_empty()).then(|| cards.into_iter().map(|c| c.0).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards::*;

    #[test]
    fn inventory_and_death_rules_cover_the_same_sources() {
        let mut expected = Vec::new();
        for t in rules_toml::parse(include_str!("../../../../rules/inventory.toml")).unwrap() {
            if t.header == "rule" && t.str("reason").unwrap().contains("dead_minions") {
                expected.extend(t.arr("card_ids").unwrap().iter().cloned());
            }
        }
        expected.sort();
        assert_eq!(
            Predicates::registered()
                .dead
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn duplicates_cost_order_and_latest_mechanics() {
        let p = Predicates::registered();
        let dead = || {
            [CS2_231, CS2_200, CS2_231]
                .into_iter()
                .map(ProcessedCard::new)
        };
        let pool = |id| p.from_dead_minions(id, CardClass::Priest, dead());
        assert_eq!(pool("SCH_514"), Some(vec![CS2_200, CS2_231, CS2_231]));
        assert_eq!(pool("ICC_213"), Some(vec![CS2_200, CS2_231]));
        assert_eq!(pool("RLK_812"), Some(vec![CS2_231]));
        assert_eq!(pool("DED_512"), None);
        let assembled = ProcessedCard::assembled(CS2_231, [EX1_029].into_iter(), 10);
        assert_eq!(assembled.row.cost, 10);
        assert_eq!(
            p.from_dead_minions("DED_512", CardClass::Priest, [assembled].into_iter()),
            Some(vec![CS2_231])
        );
    }
}
