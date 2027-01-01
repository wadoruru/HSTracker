//! 从记牌器行进入真实的关联卡查询。每个 L3 来源至少一例，并用盘点反查遗漏。
use super::*;
use hs_carddb::{CardType, cards::*};
use hs_model::{CardRow, EntityCardRef};
use std::collections::BTreeSet;

fn add(st: &mut GameState, id: u32, card: CardIdx, controller: i64) -> &mut Entity {
    let e = st.entities.get_or_insert(id);
    e.card = card.into();
    e.set_tag(GameTag::Controller, controller);
    e.set_tag(
        GameTag::Cardtype,
        db().card(card).card_type().to_u32().into(),
    );
    e
}

fn history() -> GameState {
    let mut st = GameState::default();
    st.player.id = 1;
    st.opponent.id = 2;
    st.player.original_class = Some("mage".into());
    for (id, card) in [
        (10, CS2_189),
        (11, CS2_182),
        (12, EX1_096),
        (13, EX1_029),
        (14, RLK_958),
        (15, EX1_319),
        (16, GDB_135),
        (17, GDB_131),
        (18, TTN_481),
        (20, CS2_004),
        (21, CS2_029),
        (22, CS2_032),
        (23, EX1_302),
        (24, BT_801),
        (25, ETC_532),
        (26, EX1_611),
        (27, EX1_287),
    ] {
        let e = add(&mut st, id, card, 1);
        e.info.created = matches!(id, 11 | 15 | 18 | 21 | 24);
        if matches!(id, 20..=23) {
            e.set_tag(
                GameTag::SpellSchool,
                db().card(card).spell_school().to_u32().into(),
            );
        }
        if matches!(id, 10 | 11) {
            e.set_tag(GameTag::HasBeenReborn, 1);
        }
        if matches!(id, 21 | 22) {
            e.set_tag(GameTag::IsNightmareBonus, 1);
        }
    }
    st.entities.get_mut(12).unwrap().info.turn = 4;
    st.entities
        .get_mut(22)
        .unwrap()
        .set_tag(GameTag::Zone, Zone::Setaside.to_u32().into());
    add(&mut st, 30, RLK_214, 1).info.stored_cards = vec![
        StoredCard::Card(CS2_189.into()),
        StoredCard::Card(CS2_182.into()),
    ];
    add(&mut st, 40, EX1_015, 2);
    add(&mut st, 41, CS2_032, 2);
    add(&mut st, 42, HERO_09, 2).set_tag(GameTag::Zone, Zone::Play.to_u32().into());
    let p = &mut st.player;
    p.cards_played_this_match = vec![10, 11, 12, 13, 12, 15, 16, 17, 18, 22, 20];
    p.cards_played_this_turn = vec![20, 11, 21];
    p.cards_played_last_turn = vec![20, 11, 22];
    p.dead_minions = vec![14, 12, 13, 11, 11];
    p.spells_played = vec![22, 21, 20, 23, 24, 25, 21];
    p.spells_played_on_friendly = vec![20, 20];
    p.spells_played_on_enemy = vec![21, 22];
    p.secrets_triggered = vec![26, 27, 26];
    p.starting_hand = vec![20, 11];
    p.discarded_from_hand = vec![13, 12, 13];
    p.launched_starships = vec![SC_400.into(), EntityCardRef::None, GDB_135.into()];
    st.opponent.cards_played_this_match = vec![40, 41, 40];
    st.opponent.cards_played_last_turn = vec![40, 41];
    st.opponent.dead_minions = vec![40];
    st
}

fn rows(st: &GameState, sources: &[CardIdx]) -> RelatedCards {
    let player = PlayerTrackerView {
        cards: sources
            .iter()
            .map(|&idx| CardRow::new(idx.into()))
            .collect(),
        ..Default::default()
    };
    related_cards(st, &player, &Default::default())
}

#[test]
fn every_l3_source_matches_its_swift_history_and_order() {
    let st = history();
    let other_class = &[EX1_319, CS2_004, TTN_481];
    let cases: &[(CardIdx, &[CardIdx])] = &[
        (TIME_616, &[RLK_958]),
        (WW_001t26, &[CS2_182, CS2_182]),
        (CORE_CATA_002, &[CS2_182, CS2_182]),
        (RLK_214t, &[CS2_189, CS2_182]),
        (SW_044, &[BT_801]),
        (MIS_102, &[GDB_131, TTN_481, EX1_096, EX1_029]),
        (VAC_407, &[CS2_032]),
        (CATA_560, &[CS2_189, EX1_029, EX1_319]),
        (VAC_961, &[CS2_004]),
        (MIS_914, &[EX1_287, EX1_611]),
        (VAC_415, &[CS2_032, CS2_182, CS2_004]),
        (
            TRL_065,
            &[CS2_032, CS2_029, CS2_029, BT_801, ETC_532, CS2_004, EX1_302],
        ),
        (RLK_803, &[CS2_029, BT_801, CS2_029]),
        (DED_515, &[CS2_032]),
        (AV_200, &[CS2_029, CS2_032, CS2_004, EX1_302]),
        (ETC_532, &[CS2_032, CS2_029, BT_801, CS2_004, EX1_302]),
        (
            TOY_378,
            &[CS2_004, EX1_302, ETC_532, BT_801, CS2_029, CS2_032],
        ),
        (SC_400, &[SC_400, GDB_135]),
        (TTN_859, &[EX1_015]),
        (TOY_960, &[CS2_189, EX1_096, EX1_029, EX1_096]),
        (TTN_718, &[CS2_004, CS2_182]),
        (TIME_706, &[CS2_004, CS2_182]),
        (GDB_131, &[GDB_135]),
        (TLC_430, &[CS2_004]),
        (BT_334, &[CS2_004, CS2_004]),
        (CORE_BT_334, &[CS2_004, CS2_004]),
        (TTN_481, &[CS2_182, EX1_319]),
        (CAP_806, &[CS2_182, CS2_189]),
        (TOT_343, &[CS2_032, EX1_015]),
        (WW_053, &[CS2_032, EX1_015]),
        (AV_405, other_class),
        (GIL_598, other_class),
        (CORE_GIL_598, other_class),
        (ETC_074, &[EX1_015, CS2_032]),
        (JAIL_500, &[CS2_182, CS2_029, CS2_004]),
        (
            EDR_540,
            &[
                CS2_189, EX1_029, EX1_319, EX1_096, CS2_182, GDB_135, TTN_481, GDB_131,
            ],
        ),
        (DED_509, &[]),
        (TRL_345, &[CS2_032, CS2_004]),
        (CORE_TRL_345, &[CS2_032, CS2_004]),
        (GIL_820, &[CS2_189, EX1_319, GDB_135, GDB_131]),
        (EDR_491, &[EX1_029]),
        (GDB_128, &[EX1_319]),
        (OG_121, &[EX1_029, EX1_096, EX1_029]),
        (WON_105, &[EX1_029, EX1_096, EX1_029]),
        (REV_373, &[EX1_302]),
        (CORE_REV_373, &[EX1_302]),
        (EDR_487, &[CS2_029]),
    ];
    let mut sources = vec![VAC_457];
    sources.extend(cases.iter().map(|c| c.0));
    let mut inventory = BTreeSet::new();
    for t in
        hs_rules::rules_toml::parse(include_str!("../../../../../rules/inventory.toml")).unwrap()
    {
        if t.header == "rule"
            && t.str("layer").unwrap() == "L3"
            && t.arr("fields")
                .unwrap()
                .iter()
                .any(|f| f == "related_cards")
        {
            for id in t.arr("card_ids").unwrap() {
                assert!(inventory.insert(db().by_card_id(id).unwrap()));
            }
        }
    }
    assert_eq!(inventory.len(), sources.len());
    assert_eq!(inventory, sources.iter().copied().collect());
    let result = rows(&st, &sources);
    assert_eq!(result.by_tracker_row.len(), sources.len() - 1);
    let entry = |id| {
        result
            .by_tracker_row
            .iter()
            .find(|r| r.card.is(id))
            .map(|r| r.related.as_slice())
            .unwrap_or_default()
    };
    for &(id, expected) in cases {
        assert_eq!(
            entry(id),
            refs(expected.iter().copied()),
            "{}",
            db().card(id).card_id().as_str()
        );
    }
    assert_eq!(
        entry(VAC_457),
        [
            EntityCardRef::None,
            CS2_182.into(),
            CS2_182.into(),
            HERO_09.into(),
            EX1_015.into()
        ]
    );
}

#[test]
fn transformations_and_unresolved_slots_affect_fallback_differently() {
    let mut st = history();
    st.entities
        .get_mut(11)
        .unwrap()
        .set_latest_card(CS2_231.into());
    // 原卡最高 4 费，变形后已无 4 费。另一个处理器直接按最新卡算最高费。
    let result = rows(&st, &[WW_001t26, CORE_CATA_002]);
    assert_eq!(result.by_tracker_row.len(), 1);
    assert!(result.by_tracker_row[0].card.is(CORE_CATA_002));
    assert_eq!(result.by_tracker_row[0].related, refs([EX1_096]));
    st.player.starting_hand = vec![99];
    st.entities.get_or_insert(99);
    for (id, idx) in [(61, TIME_706), (62, TTN_718)] {
        let e = add(&mut st, id, idx, 1);
        e.set_tag(GameTag::Zone, Zone::Hand.to_u32().into());
        e.info.stored_cards = vec![StoredCard::Card(EX1_029.into())];
    }
    let result = rows(&st, &[]);
    assert_eq!(result.by_entity.len(), 2);
    assert!(result.by_entity[0].related.is_empty());
    assert_eq!(result.by_entity[1].related, refs([EX1_029]));
}

#[test]
fn opponent_dark_gifts_require_matching_enchantments_and_a_legal_source() {
    let mut st = history();
    st.opponent.original_class = Some("warlock".into());
    for (id, idx) in [(50, CS2_032), (51, CS2_029), (52, CS2_004)] {
        add(&mut st, id, idx, 2).set_tag(GameTag::IsNightmareBonus, 1);
    }
    let attach = |st: &mut GameState, id: u32, target: i64| {
        let e = add(st, id, CS2_004, 2);
        e.set_tag(GameTag::Cardtype, CardType::Enchantment.to_u32().into());
        e.set_tag(GameTag::Creator, target);
        e.set_tag(GameTag::IsNightmareBonus, 1);
        e.set_tag(GameTag::Zone, Zone::Setaside.to_u32().into());
    };
    let legal = BTreeSet::from([EDR_487]);
    let query = |st: &GameState| {
        related_cards_with_legal(st, &Default::default(), &Default::default(), Some(&legal))
    };
    attach(&mut st, 60, 50);
    assert!(query(&st).opponent_possible.is_empty());
    attach(&mut st, 61, 51);
    let result = query(&st);
    assert_eq!(result.opponent_possible.len(), 1);
    assert!(result.opponent_possible[0].card.is(EDR_487));
    assert_eq!(result.by_tracker_row[0].related, refs([CS2_032, CS2_029]));
    assert!(rows(&st, &[]).opponent_possible.is_empty());
    st.opponent.original_class = Some("mage".into());
    assert!(query(&st).opponent_possible.is_empty());
}

#[test]
fn opponent_thresholds_cover_the_twelve_swift_overrides() {
    use hs_rules::related::opponent_possible;
    for (id, min) in [
        (SW_044, 4),
        (MIS_102, 2),
        (RLK_803, 2),
        (AV_200, 2),
        (TOY_378, 2),
        (SC_400, 1),
        (GDB_131, 3),
        (VAC_457, 1),
        (GIL_820, 4),
        (GDB_128, 2),
        (OG_121, 3),
        (EDR_487, 2),
    ] {
        let legal = BTreeSet::from([id]);
        let class = if id == GDB_131 {
            None
        } else if id == SC_400 {
            Some(CardClass::Paladin)
        } else {
            Some(db().card(id).class())
        };
        let query = |n| opponent_possible(class, Some(&legal), |_| n);
        assert!(query(min - 1).is_empty());
        assert_eq!(query(min).len(), 1, "{}", db().card(id).card_id().as_str());
    }
    let legal = BTreeSet::from([WON_105]);
    assert!(opponent_possible(Some(CardClass::Warlock), Some(&legal), |_| 4).is_empty());
}

#[test]
fn reminisce_reads_enemy_history_but_processes_the_owners_sideboard() {
    use crate::{DeckCard, DeckSideboard, DeckSpec};
    let mut st = history();
    st.bound_deck = Some(DeckSpec {
        sideboards: vec![DeckSideboard {
            owner: TOY_330.into(),
            cards: vec![DeckCard::new("TOY_330t10", 1)],
        }],
        ..Default::default()
    });
    add(&mut st, 43, TOY_330, 2);
    st.opponent.cards_played_this_match.push(43);
    let result = rows(&st, &[TOT_343, TTN_859]);
    assert_eq!(
        result.by_tracker_row[0].related,
        refs([EX1_015, TOY_330t10])
    );
    assert_eq!(result.by_tracker_row[1].related, refs([TOY_330]));
}
