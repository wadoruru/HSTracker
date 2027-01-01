//! 关联卡：旧版 `Game.getRelatedCards` 的三个调用点（`golden-oracle-exporter.md` §4.4 `related_cards`）。
//!
//! - 我方手牌实体（`Game.swift:5449`，按拼装卡的效果半张取卡）；
//! - 双方奥秘区里的任务实体（`player.objectives`，`Game.swift:5498` / `5548`）；
//! - 记牌器卡条行（`TrackerCardHoverHandler.swift:111`，同一 `(side, card, effect)` 只算一次）。
//!
//! 先取 L1 静态卡池，其余源卡调用传入的 L2 / L3 查询，空结果可回退到实体保存的卡。
//! L1 卡的 `shouldShowForOpponent` 全部恒为 `false`（95 张逐个核过 Swift 源码），所以 L1 对
//! `opponent_tracker.related_cards`（「对手可能持有」）没有贡献，L2 / L3 共用职业和合法性门槛。

use hs_carddb::{CardIdx, CardSet, CardType, DbfId, PoolLookup};
use hs_model::{CardRow, Entity, EntityCardRef, ExtraInfo, GameTag, Side};

use crate::pool_stats::PoolStats;

/// 条目从哪个调用点来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelatedSource {
    /// 我方手牌（Oracle `source = "hand"`）。
    Hand,
    /// 奥秘区里的任务（Oracle `source = "objective"`）。
    Objective,
    /// 记牌器卡条行（Oracle `by_tracker_row`）。
    TrackerRow,
}

/// 统计取目标费用桶的并集；没有目标时旧版显示破折号和空柱状图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolSummary {
    Cards { stats: PoolStats, count: usize },
    NoTargets { has_minions: bool, count: usize },
}

impl PoolSummary {
    pub fn is_large(&self) -> bool {
        match self {
            Self::Cards { count, .. } | Self::NoTargets { count, .. } => *count > 20,
        }
    }
}

/// 一条关联卡结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedEntry {
    /// 哪一方。
    pub side: Side,
    /// 调用点。
    pub source: RelatedSource,
    /// 实体 id（只有手牌 / 任务有）。
    pub entity_id: Option<u32>,
    /// 实体或卡条行自己的卡。
    pub card: EntityCardRef,
    /// 查关联卡用的卡（拼装卡取效果半张，其余同 [`RelatedEntry::card`]）。
    pub effect_card: EntityCardRef,
    /// 取到的关联卡，保持旧版顺序、可重复；取不到的槽位（旧版 `nil`）不在里面。
    pub related: Vec<EntityCardRef>,
    /// 池统计；只有发现等统计卡才有，L1 恒为 `None`（见 [`crate::pool_stats`]）。
    pub pool_stats: Option<PoolSummary>,
}

/// 三个调用点的全部结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelatedCards {
    /// 对手按职业、赛制、死亡记录推断的可能持有行，同时作为悬停源。
    pub opponent_possible: Vec<CardRow>,
    /// 手牌与任务实体，按实体 id 升序。
    pub by_entity: Vec<RelatedEntry>,
    /// 记牌器卡条行，按传入顺序（去重后）；规范排序由投影层按 Oracle 的卡 id 写法做。
    pub by_tracker_row: Vec<RelatedEntry>,
}

/// 卡库里的规范下标（同 id 多张时取 `cardsById` 那张）：静态卡池按它存。
fn canonical(card: &EntityCardRef) -> Option<CardIdx> {
    let db = hs_carddb::db();
    match card {
        EntityCardRef::Known(idx) => db.by_card_id(db.card(*idx).card_id().as_str()),
        EntityCardRef::RawUnknown(id) => db.by_card_id(id),
        EntityCardRef::None | EntityCardRef::Fake(_) => None,
    }
}

/// 去重用的键：卡库里的牌换成规范下标（卡 id 相同即相同），其余原样。
fn id_key(card: &EntityCardRef) -> EntityCardRef {
    match card {
        EntityCardRef::Known(_) => {
            canonical(card).map_or_else(|| card.clone(), EntityCardRef::Known)
        }
        _ => card.clone(),
    }
}

/// 旧版 `Cards.by(cardId:)` 取不到的牌：英雄技能，以及英雄皮肤系列的英雄。
pub(crate) fn hidden_from_by_card_id(idx: CardIdx) -> bool {
    let c = hs_carddb::db().card(idx);
    match c.card_type() {
        CardType::HeroPower => true,
        CardType::Hero => c.set() == Some(CardSet::HeroSkins),
        _ => false,
    }
}

/// L1 静态卡池：这张卡注册了就返回取到的关联卡（可能为空：所有槽位都取不到），没注册返回 `None`。
///
/// 旧版 `getRelatedCards` 只在列表长度为 0 时才落到实体存的卡上；L1 列表烘焙时已保证非空，
/// 所以注册了的 L1 卡一定出条目，哪怕一张都取不到。
pub fn static_related(card: &EntityCardRef) -> Option<Vec<CardIdx>> {
    let pool = hs_carddb::db().static_pool(canonical(card)?)?;
    let by = pool.lookup() == PoolLookup::By;
    Some(
        pool.targets()
            .filter(|&t| !(by && hidden_from_by_card_id(t)))
            .collect(),
    )
}

/// 同时有高亮和固定关联卡的处理器，以及按职业、计数器筛选的小型卡池。
pub fn related_for_player(
    id: &str,
    side: Side,
    class: hs_carddb::CardClass,
    counters: &crate::counters::Counters,
) -> Option<Vec<CardIdx>> {
    use hs_carddb::cards::*;

    let fixed: &[CardIdx] = match id {
        "TIME_619" | "TIME_619t2" => &[TIME_619t3, TIME_619t4, TIME_619t5],
        "SC_410" => &[SC_403a, SC_403b, SC_403c, SC_403d, SC_403f],
        "BE_703" => &[BE_009, BE_013, BE_017, BE_784],
        "TIME_870" => &[TIME_870t],
        // DirdraRebelCaptain 和 VoroneiRecruiter 共用 CrewmateGenerator。
        "GDB_117" => return static_related(&GDB_471.into()),
        "CORE_NEW1_031" | "NEW1_031" | "VAN_NEW1_031" | "EDR_853" | "OG_211" | "CORE_OG_211"
        | "DMF_123" | "TOY_353" | "MEND_301" | "LOOT_217" => {
            return (side == Side::Player).then(|| counters.companions(side).to_vec());
        }
        "GDB_102" | "GDB_876" => {
            let schematic = id == "GDB_102";
            if schematic && class == hs_carddb::CardClass::Invalid {
                return None;
            }
            let mut pieces = Vec::new();
            for idx in [
                GDB_466, GDB_105, GDB_110, GDB_103, GDB_108, GDB_106, GDB_112, GDB_104, GDB_109,
                GDB_111, GDB_107, SC_409, SC_405, SC_406,
            ] {
                if crate::predicates::is_class(&hs_carddb::db().card(idx), class) {
                    continue;
                }
                pieces.push(idx);
                // StarshipSchematic.swift 的 SpecimenClaw 有两个槽位，保留重复和原顺序。
                if schematic && idx == GDB_107 {
                    pieces.push(idx)
                }
            }
            if !schematic {
                pieces.sort_by_key(|&i| hs_carddb::db().card(i).cost())
            }
            return Some(pieces);
        }
        _ => {
            return crate::predicates::larvae(id, class)
                .or_else(|| crate::predicates::Predicates::registered().collectible(id));
        }
    };
    Some(fixed.to_vec())
}

/// 按 `dbfId` 取卡（旧版 `Cards.by(dbfId:collectible: false)`：文档顺序第一张）。
fn by_dbf(dbf: i64) -> Option<EntityCardRef> {
    let dbf = u32::try_from(dbf).ok()?;
    hs_carddb::db()
        .by_dbf_id(DbfId(dbf))
        .map(EntityCardRef::Known)
}

/// 手牌实体的效果卡（旧版 `RelatedCardsManager.getEffectCardId`）：`CRAFTABLE_SECOND_HALF_DBID > 1`
/// 时取那张卡，取不到或没有就是实体自己的卡。
fn entity_effect_card(e: &Entity) -> EntityCardRef {
    let dbf = e.tag(GameTag::CraftableSecondHalfDbid);
    if dbf <= 1 {
        return e.card.clone();
    }
    by_dbf(dbf).unwrap_or_else(|| e.card.clone())
}

/// 卡条行的效果卡（旧版 `AssembledHalves.effectCardId`）：后半 `dbfId > 0` 时取那张卡。
fn row_effect_card(r: &CardRow) -> EntityCardRef {
    match r.extra_info {
        ExtraInfo::Assembled {
            second_half_dbf_id, ..
        } if second_half_dbf_id.0 > 0 => {
            by_dbf(i64::from(second_half_dbf_id.0)).unwrap_or_else(|| r.card.clone())
        }
        _ => r.card.clone(),
    }
}

/// 默认可见性下，按原始职业、合法卡表及对应处理器的关联张数判断。
pub fn opponent_possible(
    original: Option<hs_carddb::CardClass>,
    legal: Option<&std::collections::BTreeSet<CardIdx>>,
    related_count: impl Fn(CardIdx) -> usize,
) -> Vec<CardRow> {
    use hs_carddb::cards::*;
    let Some(legal) = legal else {
        return Vec::new();
    };
    [
        (VAC_948, 2),
        (ETC_208, 2),
        (TOY_607, 1),
        (BAR_334, 1),
        (EDR_455, 1),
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
        // ChogallWONDERS (WON_105) 覆盖了父类的 shouldShowForOpponent，恒为 false。
    ]
    .into_iter()
    .filter(|(idx, min)| {
        legal.contains(idx)
            // Velen 只看合法性，不要求已知对手职业。
            && (*idx == GDB_131 || original.is_some_and(|class| crate::matches_player_class(*idx, class, false)))
            && related_count(*idx) >= *min
    })
    .map(|(idx, _)| {
        let mut row = CardRow::new(idx.into());
        row.count = 1;
        row
    })
    .collect()
}

/// 卡库卡池与可能包含未知英雄分隔位的历史记录共用一种结果。
pub fn refs(cards: impl IntoIterator<Item = CardIdx>) -> Vec<EntityCardRef> {
    cards.into_iter().map(EntityCardRef::Known).collect()
}

/// 三个调用点一起算。
///
/// - `player_hand`：我方手牌实体（旧版 `player.hand`）；
/// - `objectives`：双方奥秘区里带 `OBJECTIVE` 的实体（旧版 `player.objectives`）；
/// - `tracker_rows`：我方再对手，各自 `cards` + 分区 `deck` / `hand` / `played` 的卡条行，按旧版拼接顺序。
pub fn related_cards<'a>(
    player_hand: impl IntoIterator<Item = &'a Entity>,
    objectives: impl IntoIterator<Item = (Side, &'a Entity)>,
    tracker_rows: impl IntoIterator<Item = (Side, &'a CardRow)>,
    dynamic: impl Fn(
        Side,
        &EntityCardRef,
        Option<&Entity>,
    ) -> Option<(Vec<EntityCardRef>, Option<PoolSummary>)>,
) -> RelatedCards {
    let mut out = RelatedCards::default();
    let resolve = |side, effect: &EntityCardRef, entity: Option<&Entity>| {
        static_related(effect)
            .map(|cards| (refs(cards), None))
            .or_else(|| dynamic(side, effect, entity))
    };
    let entity_entry = |side, source, e: &Entity, effect: EntityCardRef| {
        resolve(side, &effect, Some(e)).map(|(related, pool_stats)| RelatedEntry {
            side,
            source,
            entity_id: Some(e.id),
            card: e.card.clone(),
            effect_card: effect,
            related,
            pool_stats,
        })
    };
    for e in player_hand {
        out.by_entity.extend(entity_entry(
            Side::Player,
            RelatedSource::Hand,
            e,
            entity_effect_card(e),
        ));
    }
    for (side, e) in objectives {
        out.by_entity.extend(entity_entry(
            side,
            RelatedSource::Objective,
            e,
            e.card.clone(),
        ));
    }
    out.by_entity.sort_by_key(|e| e.entity_id);

    // 旧版按 `(side, 卡 id 字符串, 效果卡 id 字符串)` 去重：同 id 的多张卡库条目算同一张
    let mut seen: Vec<(Side, EntityCardRef, EntityCardRef)> = Vec::new();
    for (side, row) in tracker_rows {
        let effect = row_effect_card(row);
        let key = (side, id_key(&row.card), id_key(&effect));
        if seen.contains(&key) {
            continue;
        }
        let related = resolve(side, &effect, None);
        seen.push(key);
        if let Some((related, pool_stats)) = related {
            out.by_tracker_row.push(RelatedEntry {
                side,
                source: RelatedSource::TrackerRow,
                entity_id: None,
                card: row.card.clone(),
                effect_card: effect,
                related,
                pool_stats,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards;
    use hs_model::Zone;

    fn card(id: &str) -> EntityCardRef {
        EntityCardRef::from_log(id)
    }

    fn pool_ids(v: &[CardIdx]) -> Vec<&'static str> {
        let db = hs_carddb::db();
        v.iter().map(|&i| db.card(i).card_id().as_str()).collect()
    }

    fn ids(v: &[EntityCardRef]) -> Vec<&str> {
        v.iter().map(|c| c.log_id().unwrap()).collect()
    }

    fn entity(id: u32, card_id: &str) -> Entity {
        let mut e = Entity::new(id);
        e.card = card(card_id);
        e.set_tag(GameTag::Zone, i64::from(Zone::Hand.to_u32()));
        e
    }

    #[test]
    fn protoss_pools_follow_swift_collectible_order() {
        use hs_carddb::{GameTag, db};
        for (id, kind) in [("SC_760", CardType::Spell), ("SC_762", CardType::Minion)] {
            let mut expected: Vec<_> = db()
                .iter()
                .filter(crate::listed_collectible)
                .filter(|c| {
                    c.faction() == Some(GameTag::Protoss)
                        && c.card_type() == kind
                        && c.card_id().as_str() != id
                })
                .map(|c| c.idx())
                .collect();
            expected.sort_by_key(|&i| db().card(i).cost());
            assert!(!expected.is_empty());
            assert_eq!(
                related_for_player(
                    id,
                    Side::Player,
                    hs_carddb::CardClass::Mage,
                    &Default::default()
                ),
                Some(expected)
            );
        }
    }

    #[test]
    fn player_rules_keep_order_and_side() {
        use hs_carddb::CardClass;
        let counters = crate::counters::Counters::default();
        let cards = |id, side| related_for_player(id, side, CardClass::Rogue, &counters);
        assert_eq!(
            cards("OG_211", Side::Player).unwrap(),
            counters.companions(Side::Player)
        );
        assert!(cards("OG_211", Side::Opponent).is_none());
        assert_eq!(cards("GDB_117", Side::Player).unwrap().len(), 8);
        assert_eq!(
            cards("TIME_619t2", Side::Player).unwrap(),
            [cards::TIME_619t3, cards::TIME_619t4, cards::TIME_619t5]
        );
        let pieces = cards("GDB_102", Side::Player).unwrap();
        assert_eq!(pieces.iter().filter(|&&i| i == cards::GDB_107).count(), 2);
        assert!(!pieces.contains(&cards::GDB_466));
        let sorted = cards("GDB_876", Side::Player).unwrap();
        assert_eq!(sorted.len() + 1, pieces.len());
        assert!(sorted.is_sorted_by_key(|&i| hs_carddb::db().card(i).cost()));
    }

    #[test]
    fn static_lookup_keeps_order_and_duplicates() {
        // 灵质泥浆 1 张、恐魂 3 张（顺序照旧版）、加兹鲁维的 9 张审判。
        assert_eq!(
            pool_ids(&static_related(&card("CAP_805")).unwrap()),
            ["CAP_805t"]
        );
        assert_eq!(
            pool_ids(&static_related(&card("EDR_840")).unwrap()),
            ["EDR_840t1", "EDR_840t", "EDR_840t2"]
        );
        assert_eq!(
            pool_ids(&static_related(&card("TLC_237")).unwrap()),
            ["TLC_237t"; 4]
        );
        assert_eq!(static_related(&card("CAP_405")).unwrap().len(), 9);
        // 不是 L1 卡 / 未知 / 占位牌：不出条目
        assert_eq!(static_related(&EntityCardRef::from(cards::CS2_231)), None);
        assert_eq!(static_related(&EntityCardRef::None), None);
        assert_eq!(static_related(&card("NO_SUCH_CARD_X")), None);
    }

    #[test]
    fn by_lookup_hides_hero_powers() {
        assert!(!hidden_from_by_card_id(cards::CS2_231));
        let hp = hs_carddb::db()
            .iter()
            .find(|c| c.card_type() == CardType::HeroPower)
            .expect("卡库里有英雄技能");
        assert!(hidden_from_by_card_id(hp.idx()));
    }

    #[test]
    fn three_call_sites() {
        let hand = [
            entity(30, "CAP_805"),
            entity(12, "CS2_231"),
            entity(20, "EDR_840"),
        ];
        let mut objective = entity(5, "BE_726");
        objective.set_tag(GameTag::Zone, i64::from(Zone::Secret.to_u32()));
        let rows = [
            CardRow::new(card("CAP_107")),
            CardRow::new(card("CAP_107")),
            CardRow::new(card("CS2_231")),
        ];
        let out = related_cards(
            hand.iter(),
            [(Side::Opponent, &objective)],
            [
                (Side::Player, &rows[0]),
                (Side::Player, &rows[1]),
                (Side::Opponent, &rows[0]),
                (Side::Player, &rows[2]),
            ],
            |_, _, _| None,
        );
        let by_entity: Vec<_> = out
            .by_entity
            .iter()
            .map(|e| (e.entity_id, e.side, e.source))
            .collect();
        assert_eq!(
            by_entity,
            [
                (Some(5), Side::Opponent, RelatedSource::Objective),
                (Some(20), Side::Player, RelatedSource::Hand),
                (Some(30), Side::Player, RelatedSource::Hand),
            ]
        );
        assert_eq!(ids(&out.by_entity[0].related).len(), 4);
        // 同一 (side, card, effect) 只算一次；不同方各算一次；非 L1 不出条目
        let rows: Vec<_> = out
            .by_tracker_row
            .iter()
            .map(|e| (e.side, ids(&e.related)))
            .collect();
        assert_eq!(
            rows,
            [
                (Side::Player, vec!["CAP_107t"]),
                (Side::Opponent, vec!["CAP_107t"])
            ]
        );
        assert!(out.by_entity.iter().all(|e| e.pool_stats.is_none()));
    }

    #[test]
    fn assembled_effect_half_decides() {
        let db = hs_carddb::db();
        let effect = db.card(db.by_card_id("CAP_805").unwrap()).dbf_id();
        // 手牌：CRAFTABLE_SECOND_HALF_DBID > 1 取效果半张
        let mut e = entity(7, "CS2_231");
        e.set_tag(GameTag::CraftableSecondHalfDbid, i64::from(effect.0));
        let out = related_cards([&e], [], [], |_, _, _| None);
        assert_eq!(out.by_entity.len(), 1);
        assert_eq!(out.by_entity[0].card, EntityCardRef::from(cards::CS2_231));
        assert_eq!(ids(&out.by_entity[0].related), ["CAP_805t"]);
        // 值 1 是「还在挑」，不是卡
        e.set_tag(GameTag::CraftableSecondHalfDbid, 1);
        assert!(
            related_cards([&e], [], [], |_, _, _| None)
                .by_entity
                .is_empty()
        );
        // 卡条行：后半 dbfId > 0 取那张
        let mut row = CardRow::new(EntityCardRef::from(cards::CS2_231));
        row.extra_info = ExtraInfo::Assembled {
            first_half_dbf_id: DbfId(0),
            second_half_dbf_id: effect,
        };
        let out = related_cards([], [], [(Side::Player, &row)], |_, _, _| None);
        assert_eq!(ids(&out.by_tracker_row[0].related), ["CAP_805t"]);
    }
}
