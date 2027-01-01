//! L2 规则编译器。只在 sync-cards 中解析 TOML，按声明顺序拼接后稳定排序。
use super::{cards::Card, enums::*, program::*, rules_toml};
use std::collections::{BTreeMap, BTreeSet};

impl Card {
    pub(super) fn card_type(&self) -> CardType {
        CardType::from_u32(self.card_type.into())
    }
    fn rarity(&self) -> Rarity {
        Rarity::from_u32(self.rarity.into())
    }
    pub(super) fn set(&self) -> Option<CardSet> {
        self.set.map(CardSet::from_db_id)
    }
    pub(super) fn collectible(&self) -> bool {
        self.collectible
    }
    pub(super) fn class(&self) -> CardClass {
        CardClass::from_u32(self.class.into())
    }
    pub(super) fn multi_class_group(&self) -> MultiClassGroup {
        MultiClassGroup::from_u32(self.multi_class_group.into())
    }
    pub(super) fn race(&self) -> Race {
        Race::from_u32(self.race.into())
    }
    pub(super) fn races(&self) -> impl Iterator<Item = Race> + '_ {
        self.races.iter().copied().map(Race::from_u32)
    }
    pub(super) fn spell_school(&self) -> SpellSchool {
        SpellSchool::from_u32(self.spell_school.into())
    }
    pub(super) fn faction(&self) -> Option<GameTag> {
        (self.faction != 0).then(|| GameTag::from_u32(self.faction.into()))
    }
    pub(super) fn has_mechanic(&self, tag: GameTag) -> bool {
        self.mechanics.contains(&tag.to_u32())
    }
    pub(super) fn multiple_classes(&self) -> i32 {
        self.multiple_classes
    }
    pub(super) fn is_old_god(&self) -> bool {
        self.is_old_god
    }
    pub(super) fn overload(&self) -> i32 {
        self.overload
    }
    pub(super) fn cost_blood(&self) -> i32 {
        self.cost_blood
    }
    pub(super) fn cost_frost(&self) -> i32 {
        self.cost_frost
    }
    pub(super) fn cost_unholy(&self) -> i32 {
        self.cost_unholy
    }
}
impl Test {
    fn parse(s: &str, lookup: &impl Fn(&str) -> Result<u32, String>) -> Result<Self, String> {
        let err = || format!("未知或无效的条件 {s:?}");
        let number = |n: &str| n.parse::<i32>().map_err(|_| err());
        Ok(match s {
            "type:location" => Self::Type(CardType::Location),
            "rarity:common" => Self::Rarity(Rarity::Common),
            "rarity:rare" => Self::Rarity(Rarity::Rare),
            "rarity:epic" => Self::Rarity(Rarity::Epic),
            "own_or_neutral" => Self::OwnOrNeutral(true),
            "other_class" => Self::OwnOrNeutral(false),
            "!class:neutral" => Self::NonNeutral,
            "card_non_neutral" => Self::CardNonNeutral,
            "!tag:COLOSSAL" => Self::NotColossal,
            "multi_class" => Self::MultipleClasses,
            "multi_race" => Self::MultiRace,
            "odd_attack" => Self::OddAttack,
            "costBlood>0" => Self::Blood,
            "costFrost>0" => Self::Frost,
            "costUnholy>0" => Self::Unholy,
            _ if s.starts_with("class:") => Self::Class(
                (1..CLASS_SLOTS)
                    .map(CardClass::from_u32)
                    .find(|c| c.swift_name() == Some(&s[6..]))
                    .ok_or_else(err)?,
            ),
            "type:hero" => Self::Type(CardType::Hero),
            "type:minion" => Self::Type(CardType::Minion),
            "type:spell" => Self::Type(CardType::Spell),
            "type:weapon" => Self::Type(CardType::Weapon),
            "created" => Self::Created(true),
            "original" => Self::Created(false),
            "other" => Self::Other,
            "neutral" => Self::Neutral,
            "tribal" => Self::Tribal,
            "old_god" => Self::OldGod,
            "overload>0" => Self::Overload,
            "any" => Self::Any,
            "own_class" => Self::OwnClass,
            "never" => Self::Never,
            "played" => Self::Played,
            "kindred_target" => Self::KindredTarget,
            "top2" => Self::TopTwo,
            "bottom2" => Self::BottomTwo,
            "max:all" => Self::Highest(Group::All),
            "min:all" => Self::Lowest(Group::All),
            "max:minion" => Self::Highest(Group::Minion),
            "max:spell" => Self::Highest(Group::Spell),
            "max:dragon" => Self::Highest(Group::Dragon),
            "min:dragon" => Self::Lowest(Group::Dragon),
            "rarity:legendary" => Self::Rarity(Rarity::Legendary),
            "rarity:invalid" => Self::Rarity(Rarity::Invalid),
            "faction:protoss" => Self::Faction(GameTag::Protoss),
            "faction:zerg" => Self::Faction(GameTag::Zerg),
            "faction:terran" => Self::Faction(GameTag::Terran),
            "race:mech" => Self::Race(Race::Mechanical),
            "tag:OVERLOAD" => Self::Tag(GameTag::Overload),
            _ if s.starts_with("tag:") => Self::Tag(
                MECHANIC_NAMES
                    .iter()
                    .find(|(_, name)| *name == &s[4..])
                    .map(|(v, _)| GameTag::from_u32(*v))
                    .ok_or_else(err)?,
            ),
            _ if s.starts_with("id:") => Self::Id(lookup(&s[3..])?),
            _ if s.starts_with("race:") => Self::Race(
                [
                    Race::Beast,
                    Race::Dragon,
                    Race::Murloc,
                    Race::Demon,
                    Race::Draenei,
                    Race::Elemental,
                    Race::Naga,
                    Race::Pirate,
                    Race::Undead,
                ]
                .into_iter()
                .find(|r| r.swift_name() == Some(&s[5..]))
                .ok_or_else(err)?,
            ),
            _ if s.starts_with("school:") => Self::School(
                [
                    SpellSchool::Arcane,
                    SpellSchool::Fire,
                    SpellSchool::Frost,
                    SpellSchool::Nature,
                    SpellSchool::Holy,
                    SpellSchool::Shadow,
                    SpellSchool::Fel,
                ]
                .into_iter()
                .find(|r| r.swift_name() == Some(&s[7..]))
                .ok_or_else(err)?,
            ),
            _ if s.starts_with("cost=") => Self::Cost(number(&s[5..])?),
            _ if s.starts_with("cost>=") => Self::MinCost(number(&s[6..])?),
            _ if s.starts_with("cost<=") => Self::MaxCost(number(&s[6..])?),
            _ if s.starts_with("attack=") => Self::Attack(number(&s[7..])?),
            _ if s.starts_with("attack<=") => Self::MaxAttack(number(&s[8..])?),
            _ if s.starts_with("attack>=") => Self::MinAttack(number(&s[8..])?),
            _ => return Err(err()),
        })
    }
}
impl CostRule {
    pub(super) fn parse(s: &str) -> Result<Self, String> {
        if let Some((name, n)) = s.split_once(':') {
            if name == "companion" {
                return Ok(Self::Companion(
                    n.parse().map_err(|_| format!("动物伙伴费用偏移无效 {n}"))?,
                ));
            }
            let target = match name {
                "board" => Targets::Board,
                "enemy" => Targets::Enemy,
                "both" => Targets::Both,
                "wave" => Targets::Wave,
                "bribe" => Targets::Bribe,
                "hand" => Targets::Hand,
                "hand_spells" => Targets::HandSpells,
                "hand_minions" => Targets::HandMinions,
                "deck_spells" => Targets::DeckSpells,
                "weapon" => Targets::Weapon,
                _ => return Err(format!("未知费用目标 {name}")),
            };
            return Ok(Self::Relative(
                target,
                n.parse().map_err(|_| format!("费用偏移无效 {n}"))?,
            ));
        }
        Ok(match s {
            "corpses" => Self::Corpses,
            "void_soul" => Self::VoidSoul,
            "mana" => Self::Mana,
            "infest" => Self::Infest,
            "spell_power" => Self::SpellPower,
            "attack" => Self::Attack,
            "hand_size" => Self::HandSize,
            "leyline" => Self::Leyline,
            "script_value" => Self::ScriptValue,
            "tendril" => Self::Tendril,
            "weapon_attack" => Self::WeaponAttack,
            "imbue" => Self::Imbue,
            "overload" => Self::Overload,
            "elemental_attack" => Self::ElementalAttack,
            "armor" => Self::Armor,
            _ => return Err(format!("未知费用来源 {s}")),
        })
    }
}

fn parse_expr(
    s: &str,
    lookup: &impl Fn(&str) -> Result<u32, String>,
) -> Result<CardFilterExpr, String> {
    s.split('|')
        .map(|group| group.split('&').map(|s| Test::parse(s, lookup)).collect())
        .collect::<Result<_, _>>()
        .map(CardFilterExpr)
}

pub(super) fn compile(text: &str, cards: &[Card]) -> Result<Vec<u8>, String> {
    let index: BTreeMap<_, _> = cards
        .iter()
        .enumerate()
        .map(|(i, c)| (c.card_id.as_str(), i as u32))
        .collect();
    let lookup = |id: &str| {
        index
            .get(id)
            .copied()
            .ok_or_else(|| format!("卡库不存在 {id}"))
    };
    let candidates: Vec<_> = cards
        .iter()
        .enumerate()
        .filter(|(_, c)| listed_collectible(c))
        .collect();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for table in rules_toml::parse(text)? {
        compile_table(&table, &lookup, cards, &candidates, &mut seen, &mut out)
            .map_err(|e| format!("rules/predicates.toml 第 {} 行：{e}", table.line))?;
    }
    if out.is_empty() {
        return Err("L2 规则为空".into());
    }
    Ok(out)
}

// 同一张牌可以同时提供高亮和关联牌，每一类内部只能注册一次。
fn compile_table(
    table: &rules_toml::Table,
    lookup: &impl Fn(&str) -> Result<u32, String>,
    cards: &[Card],
    candidates: &[(usize, &Card)],
    seen: &mut BTreeSet<(bool, String)>,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let kind = match table.header.as_str() {
        "highlight" => HIGHLIGHT,
        "dead_minions" => DEAD,
        "discover" => DISCOVER,
        "collectible" => COLLECTIBLE,
        k => return Err(format!("未知表 {k}")),
    };
    let sources = table.arr("sources")?;
    if sources.is_empty() {
        return Err("缺少源卡".into());
    }
    out.push(kind);
    let mut ids = Vec::new();
    for id in sources {
        if !seen.insert((kind == HIGHLIGHT, id.clone())) {
            return Err(format!("重复注册 {id}"));
        }
        ids.push(lookup(id)?);
    }
    ids.write(out);
    if kind == DEAD {
        if table
            .kv
            .keys()
            .any(|k| !matches!(k.as_str(), "sources" | "condition" | "mode"))
        {
            return Err("死亡记录规则包含未知字段".into());
        }
        let mode = match table.str("mode")? {
            "all" => Mode::All,
            "distinct" => Mode::Distinct,
            "distinct_asc" => Mode::DistinctAscending,
            m => return Err(format!("未知死亡记录模式 {m}")),
        };

        mode.write(out);
        parse_expr(table.str("condition")?, lookup)?.write(out);
        return Ok(());
    }
    let conditions = table
        .arr("conditions")?
        .iter()
        .map(|e| parse_expr(e, lookup))
        .collect::<Result<Vec<_>, _>>()?;
    if kind == HIGHLIGHT {
        if table
            .kv
            .keys()
            .any(|s| !matches!(s.as_str(), "sources" | "conditions"))
            || !(1..=3).contains(&conditions.len())
        {
            return Err("高亮需要 1～3 个条件且不能包含未知字段".into());
        }
        conditions.write(out);
        return Ok(());
    }

    bake_pool(table, kind, &conditions, cards, candidates, out)
}

fn bake_pool(
    t: &rules_toml::Table,
    kind: u8,
    conditions: &[CardFilterExpr],
    cards: &[Card],
    candidates: &[(usize, &Card)],
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let sources = t.arr("sources")?;
    if kind == COLLECTIBLE && (sources.len() != 1 || t.kv.len() != 2) {
        return Err("可收藏池只接受单个源卡和筛选条件".into());
    }
    if t.kv.keys().any(|k| {
        !matches!(
            k.as_str(),
            "sources" | "set" | "conditions" | "generation_filter" | "dynamic"
        )
    }) {
        return Err("发现池包含未知字段".into());
    }
    let dynamic = if t.kv.contains_key("dynamic") {
        match t.str("dynamic")? {
            "unplayed_school" => Dynamic::UnplayedSchool,
            "unplayed_race" => Dynamic::UnplayedRace,
            "hovered_class" => Dynamic::HoveredClass,
            k if k.starts_with("cost:") => Dynamic::Cost(CostRule::parse(&k[5..])?),
            k => return Err(format!("未知动态发现条件 {k}")),
        }
    } else {
        Dynamic::Fixed
    };
    let past = kind == DISCOVER
        && match t.str("set")? {
            "past" => true,
            "legal" => false,
            k => return Err(format!("未知系列条件 {k}")),
        };
    let filter = match t.kv.get("generation_filter") {
        None => true,
        Some((_, rules_toml::Value::Bool(v))) => *v,
        _ => return Err("generation_filter 必须是布尔值".into()),
    };
    if conditions.is_empty() {
        return Err("发现池缺少条件".into());
    }

    let mut class_dependent = false;
    for test in conditions.iter().flat_map(|e| e.0.iter().flatten()) {
        match test {
            Test::OwnClass | Test::OwnOrNeutral(_) => class_dependent = true,
            Test::Created(_)
            | Test::Other
            | Test::Played
            | Test::KindredTarget
            | Test::TopTwo
            | Test::BottomTwo
            | Test::Highest(_)
            | Test::Lowest(_) => return Err("静态发现池不能依赖对局历史或牌库行".into()),
            _ => {}
        }
    }

    let slots = if class_dependent { CLASS_SLOTS } else { 1 };
    if kind == DISCOVER {
        dynamic.write(out);
        past.write(out);
        filter.write(out);
        slots.write(out);
    } else if class_dependent {
        return Err("可收藏池不能依赖玩家职业".into());
    }
    for slot in 0..slots {
        let mut pool = Vec::new();
        for expr in conditions {
            for &(i, c) in candidates {
                if kind == COLLECTIBLE && c.card_id == sources[0] {
                    continue;
                }
                if past && !c.set().is_some_and(CardSet::is_wild_set) {
                    continue;
                }
                let row = Subject {
                    card: Some(c),
                    class: CardClass::from_u32(slot),
                    kind: Some(c.card_type()),
                    rarity: Some(c.rarity()),
                    mechanics: None,
                    cost: c.cost,
                    attack: c.attack,
                };
                if expr.evaluate(&row, |t| match t {
                    Test::Id(idx) => c.card_id == cards[idx as usize].card_id,
                    _ => unreachable!("已拒绝所有对局条件"),
                }) {
                    pool.push(i as u32);
                }
            }
        }
        pool.sort_by_key(|&idx| cards[idx as usize].cost);
        pool.write(out);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compile_sample(text: &str) -> Result<Vec<u8>, String> {
        let cards = ["DMF_515", "TTN_429"].map(|id| Card {
            card_id: id.into(),
            ..Card::default()
        });
        compile(text, &cards)
    }
    #[test]
    fn rejects_malformed_rules() {
        let valid = "[[highlight]]\nsources = [\"DMF_515\"]\nconditions = [\"type:spell\"]\n";
        assert!(compile_sample(valid).is_ok());
        for bad in [
            valid.repeat(2),
            valid.replace("DMF_515", "BAD_ID"),
            valid.replace("type:spell", "id:BAD_ID"),
            valid.replace("type:spell", "type:spall"),
            valid.replace("type:spell", "type:spell|"),
            valid.replace("conditions", "condition"),
        ] {
            assert!(compile_sample(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_deck_dependent_candidates_and_duplicate_sources() {
        let table = "[[discover]]\nsources = [\"TTN_429\"]\nset = \"legal\"\nconditions = [\"type:minion\"]\n";
        assert!(compile_sample(table).is_ok());
        for bad in [
            table.repeat(2),
            table.replace("type:minion", "played"),
            table.replace("legal", "unknown"),
            table.replace("type:minion", "tag:MISSPELLED"),
        ] {
            assert!(compile_sample(&bad).is_err(), "{bad}");
        }
    }
}
