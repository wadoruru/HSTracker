//! 关联卡视图（L1 / L2 / L3）：把 [`crate::GameState`] 与两张记牌器视图喂给 `hs_rules::related`。
//!
//! 三个调用点的取数同旧版 Oracle 导出（`GoldenOracleExportTests.swift` `relatedCards`）：
//! - 我方 `player.hand`；
//! - 我方再对手的 `player.objectives`（奥秘区里带 `OBJECTIVE` 的实体）；
//! - 记牌器行：我方 `cards` + 分区 `deck` / `hand` / `played`，对手同样一份。旧版对手那份还拼了
//!   「对手可能持有」（`opponentModel.relatedCards`），与对手已知行合并去重。

use hs_carddb::{CardClass, CardIdx, db};
use hs_model::{Entity, GameTag, OpponentTrackerView, PlayerTrackerView, Side, StoredCard, Zone};
use hs_rules::predicates::{DiscoveryInput, Predicates, ProcessedCard};
use hs_rules::related::{PoolSummary, RelatedCards, refs};

use crate::GameState;

#[cfg(test)]
mod history_tests;
mod targets;

/// 三个调用点的关联卡。`player` / `opponent` 是同一状态下的 [`super::player_tracker`] /
/// [`super::opponent_tracker`]（调用方多半已经算过，免得重算）。
pub fn related_cards(
    st: &GameState,
    player: &PlayerTrackerView,
    opponent: &OpponentTrackerView,
) -> RelatedCards {
    related_cards_with_legal(st, player, opponent, None)
}

/// 离线对账传 None。调用者传入与当前玩法、赛制对应的合法卡表时，正常计算发现池。
pub fn related_cards_with_legal(
    st: &GameState,
    player: &PlayerTrackerView,
    opponent: &OpponentTrackerView,
    legal: Option<&std::collections::BTreeSet<CardIdx>>,
) -> RelatedCards {
    let objectives = [Side::Player, Side::Opponent].into_iter().flat_map(|side| {
        st.side_in_zone(side, Zone::Secret)
            .filter(|e| e.has(GameTag::Objective))
            .map(move |e| (side, e))
    });
    let player_rows = player
        .cards
        .iter()
        .chain(
            player
                .groups
                .iter()
                .flat_map(|g| g.deck.iter().chain(&g.hand).chain(&g.played)),
        )
        .map(|r| (Side::Player, r));
    let rules = Predicates::registered();
    let opponent_class = current_class(st, Side::Opponent);
    let from_dead = |side, id: &str, class| {
        let dead = st
            .side(side)
            .dead_minions
            .iter()
            .filter_map(|&id| processed_card(st, side, st.entities.get(id)?));
        rules.from_dead_minions(id, class, dead)
    };
    let player_class = current_class(st, Side::Player);
    let class_for = |side| match side {
        Side::Player => player_class,
        Side::Opponent => opponent_class,
    };
    let turn = std::cell::LazyCell::new(|| st.turn_number());
    let hook = |side: Side, card_id: CardIdx| {
        hs_rules::hooks::resolve(
            card_id,
            &hs_rules::hooks::Input {
                owner: st.side(side),
                other: st.side(side.other()),
                side,
                class: class_for(side),
                turn: *turn,
                entities: &st.entities,
                process: &|s, e| processed_card(st, s, e),
                controlled: &|s| st.side_entities(s).collect(),
                revealed: &|s| st.revealed_entities(s).collect(),
            },
        )
    };
    let possible = if st.game_ended && st.settings.clear_trackers_end {
        Vec::new()
    } else {
        hs_rules::related::opponent_possible(
            st.opponent
                .original_class
                .as_deref()
                .and_then(super::counters::class),
            legal,
            |idx| {
                let id = db().card(idx).card_id().as_str();
                from_dead(Side::Opponent, id, opponent_class).map_or_else(
                    || hook(Side::Opponent, idx).map_or(0, |v| v.len()),
                    |v| v.len(),
                )
            },
        )
    };
    let opponent_rows = opponent
        .cards
        .iter()
        .chain(
            opponent
                .groups
                .iter()
                .flat_map(|g| g.deck.iter().chain(&g.hand).chain(&g.played)),
        )
        .chain(&possible)
        .map(|r| (Side::Opponent, r));
    let flat = std::cell::LazyCell::new(|| {
        st.bound_deck
            .as_ref()
            .map(|deck| {
                super::deck_list::known_deck_rows(st, Side::Player, &deck.cards, &deck.sideboards)
            })
            .unwrap_or_default()
    });
    // 非发现牌也有实体回退。没有保存卡牌的记牌器行不必逐行重扫实体表。
    let stored_ids = std::cell::LazyCell::new(|| {
        st.entities
            .iter()
            .filter(|e| !e.info.stored_cards.is_empty())
            .filter_map(|e| e.card.log_id())
            .collect::<std::collections::BTreeSet<_>>()
    });
    let mut result = hs_rules::related::related_cards(
        st.side_in_zone(Side::Player, Zone::Hand),
        objectives,
        player_rows.chain(opponent_rows),
        |side, effect, entity| {
            let id = effect.log_id()?;
            let class = class_for(side);
            if let Some(cards) = from_dead(side, id, class).or_else(|| {
                hs_rules::related::related_for_player(id, side, class, &st.rules.counters)
            }) {
                return Some((refs(cards), None));
            }
            if !rules.is_discover(id) {
                if let Some(cards) = effect.known().and_then(|idx| hook(side, idx)) {
                    return Some((cards, None));
                }
                if entity.is_none() && !stored_ids.contains(id) {
                    return None;
                }
                return stored_cards(st, side, id, entity).map(|cards| (refs(cards), None));
            }
            let deck = match side {
                Side::Player if player.groups.is_some() => flat.as_slice(),
                Side::Player => &player.cards,
                Side::Opponent => &opponent.cards,
            };
            let input = DiscoveryInput {
                counters: &st.rules.counters,
                side,
                class: if rules.needs_hovered_class(id) {
                    hovered_class(st, side, id, entity, class)
                } else {
                    class
                },
                deck,
                legal,
            };
            let mut related = match rules.discover(id, &input) {
                Some(cards) => cards,
                None => {
                    let stored = stored_cards(st, side, id, entity)?;
                    if rules.has_dynamic_summary(id) {
                        let stats = rules.cost_rule(id).map(|_| PoolSummary::NoTargets {
                            has_minions: false,
                            count: 0,
                        });
                        return Some((refs(stored), stats));
                    }
                    stored
                }
            };
            let stats = if let Some(rule) = rules.cost_rule(id) {
                let targets = targets::targets(st, &input, id, entity, rule);
                Some(rule.select(&mut related, &targets))
            } else {
                hs_rules::pool_stats::pool_stats(&related).map(|stats| PoolSummary::Cards {
                    stats,
                    count: related.len(),
                })
            };
            Some((refs(related), stats))
        },
    );
    result.opponent_possible = possible;
    result
}

/// ShadowedInformant：只在未指定实体时才回查手牌，不能拿另一张同名牌覆盖当前副本。
fn hovered_class(
    st: &GameState,
    side: Side,
    id: &str,
    entity: Option<&Entity>,
    fallback: CardClass,
) -> CardClass {
    use hs_model::TagClass;
    let tag = entity
        .or_else(|| {
            st.side_in_zone(side, Zone::Hand)
                .find(|e| e.card.log_id() == Some(id))
        })
        .map_or(0, |e| e.tag(GameTag::TagScriptDataNum1));
    if tag <= 0 {
        return fallback;
    }
    match TagClass::from_u32(tag as u32) {
        TagClass::Dream | TagClass::Whizbang | TagClass::Invalid => CardClass::Neutral,
        t => t
            .swift_name()
            .and_then(super::counters::class)
            .unwrap_or(CardClass::Invalid),
    }
}

fn current_class(st: &GameState, side: Side) -> CardClass {
    let player = match side {
        Side::Player => st.player_entity(),
        Side::Opponent => st.opponent_entity(),
    };
    player
        .and_then(|p| st.entities.get_i64(p.tag(GameTag::HeroEntity)))
        .and_then(|hero| hero.card.card())
        .map(|card| card.class())
        .filter(|&c| c != CardClass::Invalid)
        .or_else(|| {
            st.side(side)
                .original_class
                .as_deref()
                .and_then(super::counters::class)
        })
        .unwrap_or(CardClass::Invalid)
}

/// CardUtils.getProcessedCardFromEntity：变形后按最新卡 ID，星舰和奇利亚斯用组件重建。
fn processed_card(st: &GameState, side: Side, e: &Entity) -> Option<ProcessedCard> {
    use super::rows::listable;
    use crate::cards::{ZILLIAX_DELUXE_3000, is_starship};
    let id = listable(e.latest_card())?;
    if is_starship(id) {
        let pieces = e.info.stored_cards.iter().filter_map(|piece| match piece {
            StoredCard::Card(card) => listable(card),
            StoredCard::Entity(id) => listable(&st.entities.get(*id)?.card),
        });
        return Some(ProcessedCard::assembled(listable(&e.card)?, pieces, 10));
    }
    if side == Side::Player
        && db()
            .card(id)
            .card_id()
            .as_str()
            .starts_with(db().card(ZILLIAX_DELUXE_3000).card_id().as_str())
        && let Some(board) = st
            .bound_deck
            .iter()
            .flat_map(|d| &d.sideboards)
            .find(|s| s.owner.is(ZILLIAX_DELUXE_3000) && !s.cards.is_empty())
    {
        let modules = || {
            board
                .cards
                .iter()
                .filter(|c| c.count > 0)
                .filter_map(|c| listable(&c.card))
        };
        let display = modules()
            .find(|&i| !db().card(i).zilliax_functional_module())
            .unwrap_or(id);
        return Some(ProcessedCard::assembled(
            display,
            modules().filter(|&i| db().card(i).zilliax_functional_module()),
            0,
        ));
    }
    Some(ProcessedCard::new(id))
}

/// Game.getRelatedCards：发现池为空时，手牌和任务只看悬停实体；记牌器按实体 ID 拼接。
fn stored_cards(
    st: &GameState,
    side: Side,
    id: &str,
    entity: Option<&Entity>,
) -> Option<Vec<CardIdx>> {
    let mut entities = match entity {
        Some(e) => vec![e],
        None => st
            .side_entities(side)
            .filter(|e| {
                e.card.log_id() == Some(id)
                    && (e.current_zone() == Zone::Deck
                        || (e.current_zone() == Zone::Hand && (e.info.hidden || e.info.created)))
            })
            .collect(),
    };
    entities.sort_unstable_by_key(|e| e.id);
    let cards: Vec<_> = entities
        .iter()
        .flat_map(|e| &e.info.stored_cards)
        .filter_map(|item| match item {
            StoredCard::Card(c) => super::rows::listable(c),
            StoredCard::Entity(_) => None,
        })
        .collect();
    (!cards.is_empty()).then_some(cards)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards;
    use hs_model::CardRow;

    #[test]
    fn possible_rows_require_legality_original_class_and_enough_deaths() {
        let mut st = GameState::default();
        st.opponent.original_class = Some("hunter".into());
        st.entities.get_or_insert(42).card = cards::EX1_543.into(); // 暴龙王克鲁什
        st.opponent.dead_minions = vec![42];
        let legal = std::collections::BTreeSet::from([
            cards::ETC_208,
            cards::TOY_607,
            cards::EDR_455,
            cards::VAC_948,
            cards::BAR_334,
        ]);
        let query = |s: &GameState| {
            related_cards_with_legal(s, &Default::default(), &Default::default(), Some(&legal))
        };
        assert!(query(&st).opponent_possible.is_empty());
        st.opponent.dead_minions.push(42);
        let result = query(&st);
        assert_eq!(result.opponent_possible.len(), 1);
        assert_eq!(result.opponent_possible[0].count, 1);
        assert!(result.opponent_possible[0].card.is(cards::ETC_208));
        assert_eq!(
            result.by_tracker_row[0].related,
            refs(vec![cards::EX1_543; 2])
        );
        assert_eq!(result.by_tracker_row[0].side, Side::Opponent);
        assert!(
            related_cards(&st, &Default::default(), &Default::default())
                .opponent_possible
                .is_empty()
        );
        st.opponent.original_class = Some("warrior".into());
        assert!(query(&st).opponent_possible.is_empty());
        st.entities.get_or_insert(42).card = cards::EX1_572.into();
        st.entities.get_or_insert(43).card = cards::GVG_113.into();
        st.opponent.dead_minions.push(43);
        let result = query(&st);
        assert_eq!(
            result
                .opponent_possible
                .iter()
                .filter_map(|r| r.card.known())
                .collect::<Vec<_>>(),
            [cards::TOY_607, cards::EDR_455]
        );
        st.game_ended = true;
        st.settings.clear_trackers_end = true;
        assert!(query(&st).opponent_possible.is_empty());
    }

    #[test]
    fn corpse_farm_spends_before_clamping_and_resets_with_the_player() {
        use crate::tag_actions::{invoke_queued_actions, tag_change};
        let mut st = GameState::default();
        st.player.id = 1;
        st.opponent.id = 2;
        st.log_game_type = Some("GT_RANKED".into());
        st.is_in_menu = false;
        for id in [1, 2] {
            st.entities
                .get_or_insert(id)
                .set_tag(GameTag::Controller, i64::from(id));
        }
        let legal = std::collections::BTreeSet::from([
            cards::CS2_231,
            cards::CS2_182,
            cards::EX1_298,
            cards::EX1_572,
        ]);
        let player = PlayerTrackerView {
            cards: vec![CardRow::new(cards::WW_374.into())],
            ..Default::default()
        };
        let pool = |st: &GameState| {
            related_cards_with_legal(st, &player, &Default::default(), Some(&legal))
                .by_tracker_row
                .remove(0)
                .related
        };
        assert_eq!(pool(&st).len(), 4);
        tag_change(&mut st, GameTag::Corpses, 1, 11, true);
        assert_eq!(st.player.corpses_left, None);
        invoke_queued_actions(&mut st);
        assert_eq!(pool(&st), refs(vec![cards::EX1_298]));
        tag_change(&mut st, GameTag::CorpsesSpentThisGame, 1, 7, false);
        assert_eq!(pool(&st), refs(vec![cards::CS2_182]));
        tag_change(&mut st, GameTag::Corpses, 2, 8, false);
        assert_eq!(st.opponent.corpses_left, Some(8));
        tag_change(&mut st, GameTag::CorpsesSpentThisGame, 1, 11, false);
        assert_eq!(pool(&st), refs(vec![cards::CS2_231]));
        tag_change(&mut st, GameTag::Corpses, 1, 15, false);
        assert_eq!(pool(&st), refs(vec![cards::CS2_182]));
        crate::lifecycle::reset(&mut st);
        assert_eq!(st.player.corpses_left, None);
        assert_eq!(st.opponent.corpses_left, None);
    }

    #[test]
    fn discounted_copies_use_their_own_cost_and_class() {
        let mut st = GameState::default();
        st.player.id = 1;
        let player = st.entities.get_or_insert(1);
        player.set_tag(GameTag::PlayerId, 1);
        player.set_tag(GameTag::Resources, 6);
        for (id, cost) in [(42, 0), (43, 2)] {
            let e = st.entities.get_or_insert(id);
            e.card = cards::OG_101.into();
            e.set_tag(GameTag::Zone, i64::from(Zone::Hand.to_u32()));
            e.set_tag(GameTag::Controller, 1);
            e.set_tag(GameTag::Cost, cost);
        }
        let legal = std::collections::BTreeSet::from([cards::CS2_231, cards::CS2_200]);
        let result =
            related_cards_with_legal(&st, &Default::default(), &Default::default(), Some(&legal));
        assert_eq!(result.by_entity.len(), 2);
        assert_eq!(result.by_entity[0].related, refs(vec![cards::CS2_200]));
        assert_eq!(result.by_entity[1].related, refs(vec![cards::CS2_231]));
        let mut first = Entity::new(44);
        first.card = cards::CATA_614.into();
        first.set_tag(GameTag::TagScriptDataNum1, 13);
        let mut second = first.clone();
        second.set_tag(GameTag::TagScriptDataNum1, 0);
        let class = |e| hovered_class(&st, Side::Player, "CATA_614", Some(e), CardClass::Mage);
        assert_eq!(class(&first), CardClass::Demonhunter);
        assert_eq!(class(&second), CardClass::Mage);
    }

    #[test]
    fn death_history_uses_latest_card_and_keeps_repeated_deaths() {
        let mut st = GameState::default();
        let e = st.entities.get_or_insert(42);
        e.card = cards::CS2_231.into();
        e.set_latest_card(cards::EX1_029.into());
        st.player.dead_minions = vec![42, 42];
        let player = PlayerTrackerView {
            cards: vec![
                CardRow::new(cards::DED_512.into()),
                CardRow::new(cards::BE_017.into()),
            ],
            ..Default::default()
        };
        let result = related_cards(&st, &player, &OpponentTrackerView::default());
        assert_eq!(
            result.by_tracker_row[0].related,
            refs(vec![cards::EX1_029, cards::EX1_029])
        );
        assert_eq!(result.by_tracker_row[1].related, refs(vec![cards::EX1_029]));
    }

    #[test]
    fn empty_death_and_cost_pools_fall_back_without_counting_stored_cards() {
        let mut st = GameState::default();
        st.player.id = 1;
        for (i, card) in [(42, cards::SCH_514), (43, cards::OG_101)] {
            let e = st.entities.get_or_insert(i);
            e.card = card.into();
            e.set_tag(GameTag::Controller, 1);
            e.set_tag(GameTag::Zone, Zone::Hand.to_u32().into());
            e.info.stored_cards = vec![StoredCard::Card(cards::CS2_231.into())];
        }
        let result = related_cards(&st, &Default::default(), &Default::default());
        assert_eq!(result.by_entity.len(), 2);
        for e in &result.by_entity {
            assert_eq!(e.related, refs(vec![cards::CS2_231]));
        }
        assert!(result.by_entity[0].pool_stats.is_none());
        assert!(matches!(
            result.by_entity[1].pool_stats,
            Some(PoolSummary::NoTargets { count: 0, .. })
        ));
    }

    #[test]
    fn stored_abilities_are_scoped_to_the_hovered_entity() {
        let mut st = GameState::default();
        let mut titan = Entity::new(12);
        titan.card = cards::TTN_429.into();
        titan.info.stored_cards = vec![
            StoredCard::Card(cards::TTN_429t.into()),
            StoredCard::Entity(7),
        ];
        st.entities.insert(titan.clone());
        assert_eq!(
            stored_cards(&st, Side::Player, "TTN_429", Some(&titan)),
            Some(vec![cards::TTN_429t])
        );
        assert_eq!(stored_cards(&st, Side::Player, "TTN_429", None), None);
    }
}
