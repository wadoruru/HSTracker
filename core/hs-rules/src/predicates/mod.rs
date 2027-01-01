//! L2 共享筛选条件。高亮按颜色顺序首次命中，复活池按死亡记录筛选。

mod cost;
pub(crate) mod program;
use program::{Binary, CardFilterExpr, Group, Subject, Test};
pub use program::{CostRule, Targets};
mod dead;
mod discover;
pub use dead::ProcessedCard;
pub use discover::DiscoveryInput;
pub(crate) use discover::larvae;
pub(crate) use program::is_class;

use crate::has_race;
#[cfg(test)]
use crate::rules_toml;
use hs_carddb::{Card, enums};
use hs_carddb::{CardClass, CardIdx, CardType, GameTag, Race, Rarity, SpellSchool, db};
use hs_model::{CardRow, EntityCardRef, PlayerTrackerView};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Color {
    Teal,
    Orange,
    Green,
}
const COLORS: [Color; 3] = [Color::Teal, Color::Orange, Color::Green];

#[derive(Debug)]
pub struct Highlight<'a> {
    pub source: &'static str,
    pub matches: Vec<(&'a EntityCardRef, Color)>,
}

impl Group {
    fn contains(self, row: &CardRow) -> bool {
        match self {
            Self::All => true,
            Self::Spell => kind(row) == Some(CardType::Spell),
            Self::Minion => kind(row) == Some(CardType::Minion),
            Self::Dragon => row.card.card().is_some_and(|c| has_race(&c, Race::Dragon)),
        }
    }
}

fn kind(row: &CardRow) -> Option<CardType> {
    match &row.card {
        EntityCardRef::Fake(spec) => spec.card_type,
        _ => row.card.card().map(|c| c.card_type()),
    }
}

#[cfg(test)]
fn lookup(id: &str) -> Result<CardIdx, String> {
    db().by_card_id(id)
        .ok_or_else(|| format!("卡库不存在 {id}"))
}

struct Context<'a> {
    source: &'static str,
    class: CardClass,
    mechanics: Option<&'a [GameTag]>,
    deck: &'a [CardRow],
    played: &'a [&'a EntityCardRef],
}

impl CardFilterExpr {
    fn matches(&self, row: &CardRow, ctx: &Context<'_>) -> bool {
        let c = row.card.card();
        let live = || ctx.deck.iter().filter(|r| r.count > 0);
        let subject = Subject {
            card: c.as_ref(),
            kind: kind(row),
            cost: row.cost,
            attack: row.attack,
            class: ctx.class,
            mechanics: ctx.mechanics,
            rarity: match &row.card {
                EntityCardRef::Fake(spec) => Some(spec.rarity.unwrap_or(Rarity::Invalid)),
                _ => c.map(|c| c.rarity()),
            },
        };
        self.evaluate(&subject, |test| match test {
            Test::Id(id) => row.card.log_id() == Some(db().card(CardIdx(id)).card_id().as_str()),
            Test::Other => row.card.log_id() != Some(ctx.source),
            Test::Created(want) => row.is_created == want,
            Test::Highest(g) => live().filter(|r| g.contains(r)).all(|r| r.cost <= row.cost),
            Test::Lowest(g) => live().filter(|r| g.contains(r)).all(|r| r.cost >= row.cost),
            // Chronogor 取前两行的费用，等费并列、同一行有多张都按行处理。
            Test::TopTwo => live().filter(|r| r.cost > row.cost).nth(1).is_none(),
            Test::BottomTwo => live().filter(|r| r.cost < row.cost).nth(1).is_none(),
            Test::Played => ctx.played.iter().any(|p| p.log_id() == row.card.log_id()),
            Test::KindredTarget => c.is_some_and(|c| {
                live().filter_map(|r| r.card.card()).any(|k| {
                    k.has_mechanic(GameTag::Kindred)
                        && k.card_type() == c.card_type()
                        && match c.card_type() {
                            CardType::Minion => {
                                k.races().any(|r| r != Race::Invalid && has_race(&c, r))
                            }
                            CardType::Spell => {
                                k.spell_school() != SpellSchool::None
                                    && k.spell_school() == c.spell_school()
                            }
                            _ => false,
                        }
                })
            }),

            _ => unreachable!("静态条件已由共享求值器处理"),
        })
    }
}

#[derive(Debug, Default)]
pub struct Predicates {
    sources: BTreeMap<&'static str, usize>,
    rules: Vec<Vec<CardFilterExpr>>,
    discover: BTreeMap<&'static str, usize>,
    pools: Vec<discover::Pool>,
    collectible: BTreeMap<&'static str, Vec<CardIdx>>,
    dead: BTreeMap<&'static str, dead::Pool>,
}

impl Predicates {
    pub fn registered() -> &'static Predicates {
        static RULES: OnceLock<Predicates> = OnceLock::new();
        RULES.get_or_init(|| {
            Self::decode(
                db().predicates()
                    .expect("卡库缺 L2 规则，请重跑 scripts/build-rust.sh xtask sync-cards"),
            )
            .expect("卡库 L2 规则无效")
        })
    }

    fn decode(mut bytes: &'static [u8]) -> Result<Self, String> {
        let mut out = Self::default();
        while let Some(&kind) = bytes.split_off_first() {
            let sources = Vec::<u32>::read(&mut bytes)?;
            if sources.is_empty() || sources.iter().any(|&i| i as usize >= db().len()) {
                return Err("无效规则源卡".into());
            }
            let ids = sources
                .into_iter()
                .map(|i| db().card(CardIdx(i)).card_id().as_str());
            match kind {
                program::HIGHLIGHT => {
                    let exprs = Vec::<CardFilterExpr>::read(&mut bytes)?;
                    if !(1..=COLORS.len()).contains(&exprs.len()) {
                        return Err("高亮条件数量错误".into());
                    }
                    for id in ids {
                        out.sources.insert(id, out.rules.len());
                    }
                    out.rules.push(exprs);
                }
                program::DEAD => {
                    let mode = program::Mode::read(&mut bytes)?;
                    let condition = CardFilterExpr::read(&mut bytes)?;
                    for id in ids {
                        out.dead.insert(
                            id,
                            dead::Pool {
                                mode,
                                condition: condition.clone(),
                            },
                        );
                    }
                }
                program::COLLECTIBLE => {
                    let cards = Vec::<u32>::read(&mut bytes)?
                        .into_iter()
                        .map(CardIdx)
                        .collect();
                    out.collectible
                        .insert(ids.into_iter().next().expect("已检查非空源卡"), cards);
                }
                program::DISCOVER => {
                    let pool = discover::Pool::read(&mut bytes)?;
                    for id in ids {
                        out.discover.insert(id, out.pools.len());
                    }
                    out.pools.push(pool);
                }
                _ => return Err(format!("未知 L2 规则类型 {kind}")),
            }
        }
        Ok(out)
    }

    pub(crate) fn collectible(&self, id: &str) -> Option<Vec<CardIdx>> {
        self.collectible.get(id).cloned()
    }

    /// 源卡和目标行取法见 GoldenOracleExportTests.highlights。
    pub fn highlights<'a>(
        &self,
        view: &'a PlayerTrackerView,
        hand: impl Iterator<Item = &'a EntityCardRef>,
        played: &[&EntityCardRef],
    ) -> Vec<Highlight<'a>> {
        let mut sources = BTreeMap::new();
        let rows = view.cards.iter().chain(
            view.groups
                .iter()
                .flat_map(|g| g.deck.iter().chain(&g.hand).chain(&g.played)),
        );
        for id in hand
            .chain(rows.map(|r| &r.card))
            .filter_map(EntityCardRef::log_id)
        {
            if let Some((&source, &rule)) = self.sources.get_key_value(id) {
                sources.insert(source, rule);
            }
        }
        let deck = view
            .groups
            .as_ref()
            .map_or(view.cards.as_slice(), |g| &g.deck);
        sources
            .into_iter()
            .map(|(source, rule)| {
                let ctx = Context {
                    source,
                    class: CardClass::Invalid,
                    mechanics: None,
                    deck,
                    played,
                };
                let matches = deck
                    .iter()
                    .filter(|r| r.count > 0 && !r.jousted)
                    .filter_map(|row| {
                        self.rules[rule]
                            .iter()
                            .position(|expr| expr.matches(row, &ctx))
                            .map(|i| (&row.card, COLORS[i]))
                    })
                    .collect();
                Highlight { source, matches }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_model::CardZoneGroups;

    fn row(id: &str, cost: i32) -> CardRow {
        let mut r = CardRow::new(lookup(id).unwrap().into());
        r.count = 1;
        r.cost = cost;
        r
    }

    #[test]
    fn matches_inventory_including_aggregate_handlers() {
        let tables = rules_toml::parse(include_str!("../../../../rules/inventory.toml")).unwrap();
        let rules = Predicates::registered();
        let mut high = Vec::new();
        let counters = crate::counters::Counters::default();
        for t in tables.iter().filter(|t| t.header == "rule") {
            let fields = t.arr("fields").unwrap();
            for id in t.arr("card_ids").unwrap() {
                // 同文件的衍生牌只有关联卡，完整继承链在 static_pools 集成测试核对。
                if fields.iter().any(|f| f == "highlights") && id != "TIME_619t2" {
                    high.push(id.as_str())
                }
                if t.str("layer").unwrap() == "L2" && fields.iter().any(|f| f == "related_cards") {
                    let small = crate::related::related_for_player(
                        id,
                        hs_model::Side::Player,
                        CardClass::Rogue,
                        &counters,
                    );
                    let count = [
                        rules.dead.contains_key(id.as_str()),
                        rules.is_discover(id),
                        small.is_some(),
                    ]
                    .into_iter()
                    .filter(|b| *b)
                    .count();
                    assert_eq!(count, 1, "{id} 关联卡规则应当唯一");
                    assert!(
                        db().static_pool(lookup(id).unwrap()).is_none(),
                        "{id} 与 L1 重复"
                    );
                }
            }
        }
        high.sort();
        assert_eq!(high, rules.sources.keys().copied().collect::<Vec<_>>());
    }

    #[test]
    fn brochure_sides_highlight_different_types() {
        let view = PlayerTrackerView {
            cards: vec![row("CS2_231", 0), row("CS2_029", 4)],
            ..Default::default()
        };
        let hand = ["WORK_050", "WORK_050t"].map(EntityCardRef::from_log);
        let entries = Predicates::registered().highlights(&view, hand.iter(), &[]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].matches, [(&view.cards[0].card, Color::Teal)]);
        assert_eq!(entries[1].matches, [(&view.cards[1].card, Color::Teal)]);
    }

    #[test]
    fn related_only_token_does_not_register_highlights() {
        // 两个类在同一文件，只有本体实现 ICardWithHighlight。
        let registry = Predicates::registered();
        assert!(registry.sources.contains_key("TIME_619"));
        assert!(!registry.sources.contains_key("TIME_619t2"));
    }

    #[test]
    fn grouped_sources_keep_empty_results_and_filter_targets() {
        let source = row("ETC_085t2", 2);
        let mut highest = row("CS2_231", 7);
        highest.jousted = true;
        let mut view = PlayerTrackerView {
            groups: Some(CardZoneGroups {
                deck: vec![highest, row("CS2_231", 3)],
                hand: vec![source.clone()],
                played: vec![source.clone()],
            }),
            ..Default::default()
        };
        let entries =
            Predicates::registered().highlights(&view, std::iter::once(&source.card), &[]);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].matches.is_empty());
        view.groups.as_mut().unwrap().deck[0].count = 0;
        let entries = Predicates::registered().highlights(&view, std::iter::empty(), &[]);
        assert_eq!(
            entries[0].matches,
            vec![(&view.groups.as_ref().unwrap().deck[1].card, Color::Teal)]
        );
    }

    #[test]
    fn flat_rows_preserve_color_and_play_history() {
        let mut created = row("CS2_029", 4);
        created.is_created = true;
        let view = PlayerTrackerView {
            cards: vec![created, row("CS2_029", 4), row("CS2_231", 1)],
            ..Default::default()
        };
        let sources = ["EDR_251", "TIME_103", "DMF_515"].map(EntityCardRef::from_log);
        let results =
            Predicates::registered().highlights(&view, sources.iter(), &[&view.cards[2].card]);
        let colors = |i: usize| results[i].matches.iter().map(|p| p.1).collect::<Vec<_>>();
        assert_eq!(
            results.iter().map(|h| h.source).collect::<Vec<_>>(),
            ["DMF_515", "EDR_251", "TIME_103"]
        );
        assert_eq!(colors(0), [Color::Teal, Color::Teal, Color::Orange]);
        assert_eq!(colors(1), [Color::Teal, Color::Orange]);
        assert_eq!(results[2].matches, vec![(&view.cards[2].card, Color::Teal)]);
    }

    #[test]
    fn chronogor_counts_rows_and_prefers_first_color_on_ties() {
        let mut view = PlayerTrackerView {
            cards: [5, 4, 4, 2, 1].map(|n| row("CS2_231", n)).to_vec(),
            ..Default::default()
        };
        view.cards[0].count = 2;
        let source = EntityCardRef::from_log("TIME_032");
        let colors = |v: &PlayerTrackerView| {
            Predicates::registered().highlights(v, std::iter::once(&source), &[])[0]
                .matches
                .iter()
                .map(|p| p.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            colors(&view),
            [
                Color::Teal,
                Color::Teal,
                Color::Teal,
                Color::Orange,
                Color::Orange
            ]
        );
        view.cards.truncate(3);
        assert_eq!(colors(&view), [Color::Teal; 3]);
    }
}
