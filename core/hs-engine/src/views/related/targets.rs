//! 取费用池的输入。战场用实时费用；手牌筛选用印刷费用；状态值按悬停的具体副本取。
use crate::GameState;
use hs_carddb::{CardType, db};
use hs_model::{Entity, GameTag as T, Side, Zone};
use hs_rules::counters::CounterId;
use hs_rules::predicates::{CostRule, DiscoveryInput, Targets};

pub(super) fn targets(
    st: &GameState,
    input: &DiscoveryInput<'_>,
    id: &str,
    hovered: Option<&Entity>,
    rule: CostRule,
) -> Vec<(i64, i32)> {
    use CostRule as R;
    let side = input.side;
    let hand = || st.side_in_zone(side, Zone::Hand);
    let board = |s| st.side_in_zone(s, Zone::Play);
    let local = side == Side::Player;
    let player = if local {
        st.player_entity()
    } else {
        st.opponent_entity()
    };
    let counter = |key| input.counters.value(key, side);
    let printed = || db().card(db().by_card_id(id).expect("已校验的费用池源卡"));
    let cost = match rule {
        R::Relative(target, offset) => {
            let mut out = Vec::new();
            let minions = |s, delta| {
                board(s)
                    .filter(|e| e.is_minion())
                    .map(move |e| (e.tag(T::Cost), delta))
            };
            match target {
                Targets::Board | Targets::Bribe | Targets::Both | Targets::Wave => {
                    out.extend(minions(side, offset));
                    match target {
                        Targets::Bribe => out.extend([(2, offset); 2]),
                        Targets::Both => out.extend(minions(Side::Opponent, offset)),
                        Targets::Wave => out.extend(minions(Side::Opponent, -offset)),
                        _ => {}
                    }
                }
                Targets::Enemy => out.extend(minions(Side::Opponent, offset)),
                Targets::Weapon => out.extend(
                    board(side)
                        .filter(|e| e.is_weapon())
                        .map(|e| (e.tag(T::Cost), offset)),
                ),
                Targets::Hand | Targets::HandMinions | Targets::HandSpells => {
                    out.extend(
                        hand()
                            .filter(|e| {
                                e.has_card_id()
                                    && match target {
                                        Targets::HandMinions => e.is_minion(),
                                        Targets::HandSpells => e.is_spell(),
                                        _ => true,
                                    }
                            })
                            .filter_map(|e| Some((i64::from(e.card.card()?.cost()), offset))),
                    );
                }
                // 离线统计只取费用桶并集，同费用的多次抽取不改变柱状图。
                Targets::DeckSpells => out.extend(
                    input
                        .deck
                        .iter()
                        .filter(|r| {
                            r.card
                                .card()
                                .is_some_and(|c| c.card_type() == CardType::Spell)
                        })
                        .map(|r| (i64::from(r.cost), offset)),
                ),
            }
            return out;
        }
        R::Companion(offset) => {
            Some(counter(CounterId::AnimalCompanion) + if local { i64::from(offset) } else { 0 })
        }
        R::Corpses => player.and_then(|p| {
            p.tags()
                .iter()
                .find(|(t, _)| *t == T::Corpses)
                .map(|&(_, n)| n.min(8))
        }),
        R::VoidSoul => Some(counter(CounterId::VoidSoul)),
        R::Mana if local => {
            let mana = player.map_or(0, |p| {
                p.tag(T::Resources) + p.tag(T::TempResources) - p.tag(T::ResourcesUsed)
            });
            let cost = hovered.map_or_else(|| i64::from(printed().cost()), |e| e.tag(T::Cost));
            Some((mana - cost).max(0))
        }
        R::Infest => Some((counter(CounterId::InfestTheScullery) + 2).min(10)),
        R::SpellPower => {
            let who = if hovered.is_some_and(|e| e.is_controlled_by(st.player.id)) {
                st.player_entity()
            } else {
                st.opponent_entity()
            };
            let power = |e: Option<&Entity>| e.map_or(0, |e| e.tag(T::CurrentSpellpower));
            Some((1 + power(who) + power(hovered)).max(1))
        }
        R::Attack => Some(hovered.map_or_else(|| i64::from(printed().attack()), |e| e.tag(T::Atk))),
        R::HandSize => Some((hand().count() as i64 - i64::from(hovered.is_some())).max(0)),
        R::Leyline => Some(6 + counter(CounterId::LeylineEffectIncrease)),
        R::ScriptValue => Some(hovered.map_or(1, |e| e.tag(T::TagScriptDataNum1).max(1))),
        R::Tendril => Some((counter(CounterId::ChaoticTendril) + 1).min(10)),
        R::WeaponAttack if local => board(side).find(|e| e.is_weapon()).map(|e| e.tag(T::Atk)),
        R::Imbue => Some(counter(CounterId::Imbue)),
        R::Overload if local => Some(1 + counter(CounterId::OverloadThisGame)),
        R::ElementalAttack => Some(
            hovered
                .filter(|e| e.has(T::Atk))
                .map_or(2, |e| e.tag(T::Atk)),
        ),
        R::Armor if local => Some(
            player
                .and_then(|p| st.entities.get_i64(p.tag(T::HeroEntity)))
                .map_or(0, |e| e.tag(T::Armor).min(10)),
        ),
        R::Armor | R::Mana | R::WeaponAttack | R::Overload => None,
    };
    cost.into_iter().map(|v| (v, 0)).collect()
}
