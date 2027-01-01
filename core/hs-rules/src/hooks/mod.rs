//! L3 特例。只在查询时读双方历史，实体按最新卡牌及组件还原，不另存一份可变状态。
#![deny(unreachable_patterns)]

use crate::predicates::{ProcessedCard, is_class};
use hs_carddb::cards::{RLK_214t as BOUND_SOUL, WW_001t26 as AZERITE_RAT};
use hs_carddb::{CardClass, CardIdx, CardType, GameTag, Race, SpellSchool, cards::*};
use hs_model::{Entity, EntityArena, EntityCardRef, PlayerState, Side, StoredCard, Zone};
use std::cmp::Reverse;
use std::collections::BTreeSet;

/// 以悬停牌的持有方为基准。需要遍历实体时才向引擎索取对应视图。
pub struct Input<'a> {
    pub owner: &'a PlayerState,
    pub other: &'a PlayerState,
    pub side: Side,
    pub class: CardClass,
    pub turn: i64,
    pub entities: &'a EntityArena,
    pub process: &'a dyn Fn(Side, &Entity) -> Option<ProcessedCard>,
    pub controlled: &'a dyn Fn(Side) -> Vec<&'a Entity>,
    pub revealed: &'a dyn Fn(Side) -> Vec<&'a Entity>,
}

impl std::fmt::Debug for Input<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input")
            .field("side", &self.side)
            .field("class", &self.class)
            .field("turn", &self.turn)
            .finish_non_exhaustive()
    }
}

impl Input<'_> {
    fn history(
        &self,
        side: Side,
        ids: &[u32],
        keep: impl Fn(&Entity) -> bool,
    ) -> Vec<ProcessedCard> {
        ids.iter()
            .filter_map(|&id| self.entities.get(id))
            .filter(|e| keep(e))
            .filter_map(|e| (self.process)(side, e))
            .collect()
    }

    fn rest_in_peace(&self) -> Vec<EntityCardRef> {
        let mut out = Vec::new();
        for (side, player) in [(self.side, self.owner), (self.side.other(), self.other)] {
            let mut dead = self.history(side, &player.dead_minions, |_| true);
            if dead.is_empty() {
                continue;
            }
            highest(&mut dead);
            // Player.hero 取场上 id 最小的英雄，缺失时 Card(id: "") 仍占一个分隔位置。
            let hero = (self.controlled)(side)
                .into_iter()
                .filter(|e| e.is_in_zone(Zone::Play) && e.is_hero())
                .min_by_key(|e| e.id);
            out.push(hero.map(|e| e.card.clone()).unwrap_or_default());
            out.extend(dead.into_iter().map(|c| c.row.card));
        }
        out
    }

    fn dark_gifts(&self) -> Vec<ProcessedCard> {
        let revealed = (self.revealed)(self.side);
        let gifts = || {
            revealed
                .iter()
                .copied()
                .filter(|e| e.has(GameTag::IsNightmareBonus))
        };
        let local = self.side == Side::Player;
        let creators: BTreeSet<_> = gifts()
            .filter(|e| !local && e.is_enchantment())
            .map(|e| e.tag(GameTag::Creator))
            .collect();
        gifts()
            .filter(|e| {
                !matches!(e.current_zone(), Zone::Setaside | Zone::Removedfromgame)
                    && (local || creators.contains(&i64::from(e.id)))
            })
            .filter_map(|e| (self.process)(self.side, e))
            .filter(|c| c.card().card_type() == CardType::Spell)
            .collect()
    }
}

fn highest(cards: &mut Vec<ProcessedCard>) {
    if let Some(cost) = cards.iter().map(|c| c.row.cost).max() {
        cards.retain(|c| c.row.cost == cost);
    }
}

fn unique(cards: &mut Vec<ProcessedCard>) {
    let mut seen = BTreeSet::new();
    cards.retain(|c| seen.insert(c.card().card_id()));
}

fn descending(cards: &mut [ProcessedCard]) {
    cards.sort_by_key(|c| Reverse(c.row.cost));
}

fn last(cards: &mut Vec<ProcessedCard>, n: usize) {
    cards.drain(..cards.len().saturating_sub(n));
}

/// None 表示继续尝试实体保存的卡。Swift 的 [nil] 也算有结果，导出时才略过 nil。
pub fn resolve(card_id: CardIdx, input: &Input<'_>) -> Option<Vec<EntityCardRef>> {
    let p = input.owner;
    let side = input.side;
    let other = input.other;
    let own = |ids: &[u32]| input.history(side, ids, |_| true);
    let played = || own(&p.cards_played_this_match);
    let spells = || own(&p.spells_played);
    let enemy = |ids: &[u32]| input.history(side.other(), ids, |_| true);
    let cards = match card_id {
        TIME_616 | CORE_CATA_002 => {
            let mut cards = own(&p.dead_minions);
            if card_id == TIME_616 {
                cards.retain(|c| crate::has_race(&c.card(), Race::Undead));
            }
            highest(&mut cards);
            cards
        }
        AZERITE_RAT => {
            // TheAzeriteRat 先取实体原卡的最高费用，再与还原后的费用比较。
            let max = p
                .dead_minions
                .iter()
                .filter_map(|&id| input.entities.get(id)?.card.card())
                .map(|c| c.cost())
                .max()?;
            let mut cards = own(&p.dead_minions);
            cards.retain(|c| c.row.cost == max);
            cards
        }
        VAC_457 => {
            let cards = input.rest_in_peace();
            return (!cards.is_empty()).then_some(cards);
        }
        BOUND_SOUL => {
            let scythe = (input.controlled)(side)
                .into_iter()
                .find(|e| e.card.is(RLK_214) && !e.info.stored_cards.is_empty())?;
            return Some(
                scythe
                    .info
                    .stored_cards
                    .iter()
                    .filter_map(|item| match item {
                        StoredCard::Card(c)
                            if !crate::related::hidden_from_by_card_id(c.known()?) =>
                        {
                            Some(c.clone())
                        }
                        _ => None,
                    })
                    .collect(),
            );
        }
        SW_044 => {
            let mut cards = spells();
            cards.retain(|c| c.card().spell_school() == SpellSchool::Fel);
            cards
        }
        MIS_102 => {
            let mut cards = played();
            unique(&mut cards);
            cards.retain(|c| c.has(GameTag::Deathrattle));
            descending(&mut cards);
            cards
        }
        VAC_407 => {
            let mut cards = own(&p.spells_played_on_enemy);
            last(&mut cards, 1);
            cards
        }
        CATA_560 | VAC_961 => {
            let mut cards = played();
            cards.retain(|c| {
                c.row.cost == 1 && (card_id == VAC_961 || c.card().card_type() == CardType::Minion)
            });
            if card_id == VAC_961 {
                last(&mut cards, 1);
            }
            cards
        }
        MIS_914 => {
            let mut cards = own(&p.secrets_triggered);
            unique(&mut cards);
            descending(&mut cards);
            cards
        }
        VAC_415 | TRL_345 | CORE_TRL_345 => {
            let mut cards = own(&p.cards_played_last_turn);
            if card_id != VAC_415 {
                cards.retain(|c| c.card().card_type() == CardType::Spell);
            }
            descending(&mut cards);
            cards
        }
        TRL_065 => {
            let mut cards = spells();
            descending(&mut cards);
            cards
        }
        RLK_803 => input.history(side, &p.spells_played, |e| e.info.created),
        DED_515 => {
            let mut cards = played();
            cards.retain(|c| c.card().card_type() == CardType::Spell && c.row.cost >= 6);
            last(&mut cards, 1);
            cards
        }
        AV_200 => {
            let mut cards = input.history(side, &p.spells_played, |e| e.has(GameTag::SpellSchool));
            unique(&mut cards);
            cards.sort_by_key(|c| (c.card().spell_school().to_u32(), c.row.cost));
            cards
        }
        ETC_532 | TOY_378 => {
            let mut cards = spells();
            unique(&mut cards);
            if card_id == ETC_532 {
                cards.retain(|c| !c.row.card.is(ETC_532));
                descending(&mut cards);
            } else {
                cards.sort_by_key(|c| c.row.cost);
            }
            cards
        }
        SC_400 => {
            let ships: Vec<_> = p
                .launched_starships
                .iter()
                .filter(|c| c.known().is_some())
                .cloned()
                .collect();
            return (!ships.is_empty()).then_some(ships);
        }
        TTN_859 => {
            let mut cards = enemy(&other.cards_played_this_match);
            last(&mut cards, 1);
            cards
        }
        TOT_343 => {
            // Reminisce.swift:25–27 读取对手的历史，但按追忆持有方的备牌还原实体。
            let mut cards = own(&other.cards_played_this_match);
            last(&mut cards, 2);
            cards
        }
        ETC_074 => {
            let mut cards = enemy(&other.cards_played_this_match);
            unique(&mut cards);
            cards
        }
        TOY_960 => {
            let mut cards = played();
            cards.retain(|c| {
                c.card().card_type() == CardType::Minion && (c.row.attack == 1 || c.row.health == 1)
            });
            cards
        }
        TTN_718 | TIME_706 => {
            let cards = own(&p.starting_hand);
            // TheFinsBeyondTime 用 map，StarlightWhelp 用 compactMap。
            if card_id == TIME_706 && !p.starting_hand.is_empty() && cards.is_empty() {
                return Some(Vec::new());
            }
            cards
        }
        GDB_131 => {
            let mut cards = played();
            cards.retain(|c| {
                !c.row.card.is(GDB_131)
                    && crate::has_race(&c.card(), Race::Draenei)
                    && (c.has(GameTag::Battlecry) || c.has(GameTag::Deathrattle))
            });
            cards
        }
        TLC_430 => {
            let mut cards = own(&p.cards_played_this_turn);
            cards.retain(|c| c.card().spell_school() == SpellSchool::Holy);
            cards
        }
        BT_334 | CORE_BT_334 => own(&p.spells_played_on_friendly),
        TTN_481 => {
            let mut cards = input.history(side, &p.cards_played_this_match, |e| {
                e.info.created && !e.card.is(TTN_481)
            });
            cards.retain(|c| c.card().card_type() == CardType::Minion);
            descending(&mut cards);
            cards
        }
        CAP_806 => {
            let mut cards: Vec<_> = (input.controlled)(side)
                .into_iter()
                .filter(|e| e.is_minion() && e.has(GameTag::HasBeenReborn))
                .filter_map(|e| (input.process)(side, e))
                .collect();
            descending(&mut cards);
            cards
        }
        WW_053 => {
            let mut cards = enemy(&other.cards_played_last_turn);
            descending(&mut cards);
            cards
        }
        AV_405 | GIL_598 | CORE_GIL_598 => {
            let mut cards = played();
            cards.retain(|c| {
                let card = c.card();
                let neutral = card.class() == CardClass::Neutral && card.multiple_classes() == 0;
                !is_class(&card, input.class) && !neutral
            });
            cards.sort_by_key(|c| c.row.cost);
            cards
        }
        JAIL_500 => {
            let mut cards = own(&p.cards_played_this_turn);
            descending(&mut cards);
            cards
        }
        EDR_540 => {
            let mut cards = played();
            cards.retain(|c| c.card().card_type() == CardType::Minion);
            unique(&mut cards);
            cards.sort_by_key(|c| c.row.cost);
            cards
        }
        // BrilliantMacaw.swift 区分大小写查 "Battlecry"，卡库只有 "BATTLECRY"。
        DED_509 => {
            let &(raw, _) = hs_carddb::MECHANIC_NAMES
                .iter()
                .find(|(_, name)| *name == "Battlecry")?;
            let mut cards = played();
            cards.retain(|c| c.has(GameTag::from_u32(raw)));
            last(&mut cards, 1);
            cards
        }
        GIL_820 => {
            let mut cards = played();
            cards.retain(|c| c.has(GameTag::Battlecry));
            cards
        }
        EDR_491 => {
            let mut cards = input.history(side, &p.dead_minions, |e| e.info.turn == input.turn);
            cards.retain(|c| c.has(GameTag::Deathrattle));
            descending(&mut cards);
            cards
        }
        GDB_128 => {
            let mut cards = input.history(side, &p.cards_played_this_match, |e| e.info.created);
            cards.retain(|c| crate::has_race(&c.card(), Race::Demon));
            descending(&mut cards);
            cards
        }
        OG_121 | WON_105 => own(&p.discarded_from_hand),
        REV_373 | CORE_REV_373 => {
            let mut cards = spells();
            cards.retain(|c| c.card().spell_school() == SpellSchool::Shadow);
            last(&mut cards, 1);
            cards
        }
        EDR_487 => input.dark_gifts(),
        _ => return None,
    };
    (!cards.is_empty()).then(|| cards.into_iter().map(|c| c.row.card).collect())
}
