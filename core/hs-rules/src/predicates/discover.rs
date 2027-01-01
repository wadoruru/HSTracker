//! DiscoverPoolCard / FromThePastPoolCard：费用稳定排序，先排除不能生成的牌再按名称去重。
use super::{
    Predicates,
    program::{Binary, CLASS_SLOTS, Dynamic, is_class},
};
#[cfg(test)]
use super::{lookup, rules_toml};
use crate::counters::Counters;
#[cfg(test)]
use hs_carddb::CardSet;
use hs_carddb::{Card, CardClass, CardIdx, GameTag, cards, db};
use hs_model::{CardRow, Side};
use std::collections::BTreeSet;
/// LarvaCard 的固定候选顺序；排除我方或对手当前职业。
pub(crate) fn larvae(source: &str, class: CardClass) -> Option<Vec<CardIdx>> {
    use cards::*;
    if !matches!(source, "BE_720" | "BE_722" | "BE_724") {
        return None;
    }
    Some(
        [
            BE_720t1, BE_720t2, BE_720t3, BE_720t4, BE_720t5, BE_720t6, BE_720t7, BE_720t8,
            BE_720t9, BE_720t10, BE_720t11,
        ]
        .into_iter()
        .filter(|&id| !is_class(&db().card(id), class))
        .collect(),
    )
}

/// 同一方的牌组与合法卡表。离线导出未加载合法卡表，普通池没有候选；「过去」池单独按狂野系列筛。
#[derive(Debug)]
pub struct DiscoveryInput<'a> {
    pub counters: &'a Counters,
    pub side: Side,
    pub class: CardClass,
    pub deck: &'a [CardRow],
    pub legal: Option<&'a BTreeSet<CardIdx>>,
}

#[derive(Debug)]
pub(super) struct Pool {
    dynamic: Dynamic,
    past: bool,
    filter: bool,
    // 候选直接借用内嵌卡库，不为每个职业拷贝整池。
    candidates: Vec<&'static [[u8; 4]]>,
}
impl Pool {
    pub(super) fn read(bytes: &mut &'static [u8]) -> Result<Self, String> {
        let dynamic = Dynamic::read(bytes)?;
        let past = bool::read(bytes)?;
        let filter = bool::read(bytes)?;
        let slots = u32::read(bytes)?;
        if !matches!(slots, 1 | CLASS_SLOTS) {
            return Err("发现池职业数错误".into());
        }
        let mut candidates = Vec::new();
        for _ in 0..slots {
            let count = u32::read(bytes)? as usize;
            let (pool, _) = bytes
                .split_off(..count * 4)
                .ok_or("发现池越界")?
                .as_chunks::<4>();
            candidates.push(pool);
        }
        Ok(Self {
            dynamic,
            past,
            filter,
            candidates,
        })
    }
}
impl Predicates {
    pub fn cost_rule(&self, id: &str) -> Option<super::CostRule> {
        match self.pools[*self.discover.get(id)?].dynamic {
            Dynamic::Cost(rule) => Some(rule),
            _ => None,
        }
    }

    /// 动态统计卡自己重算池，不使用实体保存的回退卡来生成统计。
    pub fn has_dynamic_summary(&self, id: &str) -> bool {
        self.discover
            .get(id)
            .is_some_and(|&i| self.pools[i].dynamic != Dynamic::Fixed)
    }

    pub fn needs_hovered_class(&self, id: &str) -> bool {
        self.discover
            .get(id)
            .is_some_and(|&i| self.pools[i].dynamic == Dynamic::HoveredClass)
    }

    pub fn is_discover(&self, id: &str) -> bool {
        self.discover.contains_key(id)
    }

    pub fn discover(&self, id: &str, input: &DiscoveryInput<'_>) -> Option<Vec<CardIdx>> {
        let pool = &self.pools[*self.discover.get(id)?];
        if !pool.past && input.legal.is_none() {
            return None;
        }
        let source = db().card(db().by_card_id(id)?);
        let base = |class: CardClass| {
            pool.candidates
                .get(class.to_u32() as usize)
                .unwrap_or(&pool.candidates[0])
                .iter()
                .map(|&b| CardIdx(u32::from_le_bytes(b)))
                .filter(|idx| pool.past || input.legal.is_some_and(|legal| legal.contains(idx)))
        };
        let fallback = source.class();
        let class = if pool.dynamic == Dynamic::Fixed
            && fallback != CardClass::Neutral
            && fallback != input.class
            && source.multiple_classes() == 0
            && base(input.class).next().is_none()
        {
            fallback
        } else {
            input.class
        };
        let played = (pool.dynamic == Dynamic::UnplayedSchool)
            .then(|| input.counters.played_spell_schools(input.side));
        let unplayed = (pool.dynamic == Dynamic::UnplayedRace)
            .then(|| input.counters.unplayed_minion_types(input.side));
        let mut names = BTreeSet::new();
        let allowed = Generation::from_deck(input.deck);
        let result: Vec<_> = base(class)
            .filter(|&idx| {
                let c = db().card(idx);
                (pool.dynamic != Dynamic::Fixed || c.name_zh() != source.name_zh())
                    && played.as_ref().is_none_or(|seen| {
                        c.spell_school() != hs_carddb::SpellSchool::None
                            && !seen.contains(&c.spell_school())
                    })
                    && unplayed.as_ref().is_none_or(|left| {
                        crate::has_race(&c, hs_carddb::Race::All)
                            || c.races().any(|r| left.contains(&r))
                    })
                    && (!pool.filter || allowed.allows(c))
                    && names.insert(c.name_zh())
            })
            .collect();
        (!result.is_empty()).then_some(result)
    }
}

// CardUtils.isAllowedInGenerationPool。只有牌组已有的机制或阵营才能进入生成池。
const MECHANICS: [GameTag; 4] = [
    GameTag::Imbue,
    GameTag::Galakrond,
    GameTag::Herald,
    GameTag::Excavate,
];
const FACTIONS: [GameTag; 3] = [GameTag::Zerg, GameTag::Terran, GameTag::Protoss];
struct Generation {
    mechanics: [bool; 4],
    factions: [bool; 3],
}
impl Generation {
    fn from_deck(deck: &[CardRow]) -> Self {
        let cards = || deck.iter().filter_map(|r| r.card.card());
        Self {
            mechanics: MECHANICS.map(|tag| cards().any(|c| c.has_mechanic(tag))),
            factions: FACTIONS.map(|f| cards().any(|c| c.faction() == Some(f))),
        }
    }
    fn allows(&self, c: Card) -> bool {
        use GameTag as T;
        if [c.cost_blood(), c.cost_frost(), c.cost_unholy()].contains(&3)
            || BLOCKED.contains(&c.idx())
        {
            return false;
        }
        for tag in c.mechanics() {
            if matches!(
                tag,
                T::Fabled
                    | T::FabledPlus
                    | T::Colossal
                    | T::Titan
                    | T::Quest
                    | T::Questline
                    | T::SideboardType
            ) {
                return false;
            }
            if let Some(i) = MECHANICS.iter().position(|&v| v == tag)
                && !self.mechanics[i]
            {
                return false;
            }
        }
        FACTIONS
            .iter()
            .position(|&v| Some(v) == c.faction())
            .is_none_or(|i| self.factions[i])
    }
}

const BLOCKED: &[CardIdx] = {
    use cards::*;
    &[
        REV_018,
        CORE_REV_018,
        GIL_692,
        CORE_GIL_692,
        GIL_826,
        CORE_GIL_826,
        SW_448,
        CORE_SW_448,
        BOT_914,
        TOY_700,
        DAL_800,
        CS3_035,
        YOG_530,
        KAR_096,
        SW_050,
        RLK_214,
        DMF_254,
        CATA_EVENT_110,
        EDR_845,
        GDB_234,
        DRG_600,
        DRG_610,
        DRG_620,
        DRG_650,
        DRG_660,
        VAC_336,
        VAC_340,
        VAC_413,
        VAC_424,
        VAC_437,
        VAC_450,
        VAC_501,
        VAC_503,
        VAC_507,
        VAC_519,
        VAC_957,
        WORK_013,
        WORK_063,
        ETC_079,
        JAIL_500,
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legality_and_player_class_do_not_leak_between_calls() {
        let rules = Predicates::registered();
        let legal = BTreeSet::from([
            cards::EX1_116,
            cards::EX1_559,
            cards::TTN_429,
            cards::GIL_692,
            cards::CS2_231,
        ]);
        let mut input = DiscoveryInput {
            side: Side::Player,
            counters: &Counters::default(),
            class: CardClass::Priest,
            deck: &[],
            legal: None,
        };
        assert_eq!(rules.discover("TTN_429", &input), None);
        input.legal = Some(&legal);
        assert_eq!(
            rules.discover("TTN_429", &input),
            Some(vec![cards::EX1_116, cards::EX1_559])
        );
        let empty = BTreeSet::new();
        input.legal = Some(&empty);
        assert_eq!(rules.discover("TTN_429", &input), None);
        input.class = CardClass::Mage;
        let mage = rules.discover("TIME_861", &input).unwrap();
        assert!(mage.iter().all(|&i| {
            let c = db().card(i);
            c.set().is_some_and(CardSet::is_wild_set)
                && (is_class(&c, CardClass::Mage) || is_class(&c, CardClass::Neutral))
        }));
        input.class = CardClass::Priest;
        let priest = rules.discover("TIME_861", &input).unwrap();
        assert_ne!(mage, priest);
        assert!(
            priest
                .iter()
                .all(|&i| is_class(&db().card(i), CardClass::Priest)
                    || is_class(&db().card(i), CardClass::Neutral))
        );
    }

    #[test]
    fn rewind_checks_the_candidates_class_even_for_a_neutral_player() {
        // RewindCardPool.swift 的 $0.playerClass 指候选牌，不能读悬停者的职业。
        let rules = Predicates::registered();
        let legal = db().iter().map(|c| c.idx()).collect();
        let mut input = DiscoveryInput {
            counters: &Counters::default(),
            side: Side::Player,
            class: CardClass::Neutral,
            deck: &[],
            legal: Some(&legal),
        };
        for id in ["END_036", "TIME_035"] {
            input.class = CardClass::Neutral;
            let pool = rules.discover(id, &input).expect("职业回溯牌");
            assert!(!pool.is_empty());
            assert!(
                pool.iter()
                    .all(|&idx| db().card(idx).class() != CardClass::Neutral)
            );
            input.class = CardClass::Mage;
            assert_eq!(rules.discover(id, &input), Some(pool));
        }
    }

    #[test]
    fn larva_order_and_exclusion() {
        let all = larvae("BE_722", CardClass::Invalid).unwrap();
        assert_eq!(all.len(), 11);
        for source in ["BE_720", "BE_724"] {
            let result = larvae(source, CardClass::Rogue).unwrap();
            assert_eq!(
                result,
                all.iter()
                    .copied()
                    .filter(|&i| i != cards::BE_720t3)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    #[ignore = "全量档：逐个发现池用全卡表核对顺序、去重和生成限制"]
    fn all_discovery_sources_with_legal_cards() {
        let rules = Predicates::registered();
        let legal = db().iter().map(|c| c.idx()).collect();
        let mut expected = BTreeSet::new();
        for t in rules_toml::parse(include_str!("../../../../rules/inventory.toml")).unwrap() {
            if t.header == "rule"
                && t.str("layer").unwrap() == "L2"
                && t.str("kind").unwrap() == "card"
                && (t.str("reason").unwrap().contains("发现池")
                    || t.str("reason").unwrap().contains("PoolCard"))
            {
                expected.extend(t.arr("card_ids").unwrap().iter().cloned());
            }
        }
        expected.extend(["TTN_476", "VAC_308", "TLC_464", "CATA_614"].map(str::to_owned));
        assert_eq!(
            rules.discover.keys().copied().collect::<Vec<_>>(),
            expected.into_iter().collect::<Vec<_>>()
        );
        let mut empty = Vec::new();
        for &id in rules.discover.keys() {
            let source = db().card(lookup(id).unwrap());
            let input = DiscoveryInput {
                side: Side::Player,
                counters: &Counters::default(),
                class: if source.class() == CardClass::Neutral {
                    CardClass::Shaman
                } else {
                    source.class()
                },
                deck: &[],
                legal: Some(&legal),
            };
            let Some(pool) = rules.discover(id, &input) else {
                empty.push(id);
                continue;
            };

            let mut names = BTreeSet::new();
            let mut last = i32::MIN;
            for i in pool {
                let c = db().card(i);
                assert!(crate::listed_collectible(&c) && last <= c.cost(), "{id}");
                last = c.cost();
                assert!(
                    names.insert(c.name_zh())
                        && (rules.cost_rule(id).is_some() || c.name_zh() != source.name_zh()),
                    "{id}"
                );
                if !matches!(id, "CATA_EVENT_000" | "TID_715") {
                    assert!(
                        !c.has_mechanic(GameTag::Titan)
                            && !c.has_mechanic(GameTag::Colossal)
                            && !BLOCKED.contains(&i),
                        "{id}"
                    );
                }
            }
        }
        // 这两张按 Swift mechanics.contains("OVERLOAD") 匹配，旧卡库只导出数值，不导出同名机制。
        assert_eq!(empty, ["CFM_313", "YOG_524"]);
    }
}
