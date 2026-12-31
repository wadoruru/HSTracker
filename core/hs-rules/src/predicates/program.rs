//! L2 字节码。xtask 和运行期只在卡片数据来源和对局上下文上不同。
//! 枚举码显式固定，数组以 u32 长度开头，整数均小端。只读来自 lock 校验过的卡库。
use super::{Card, enums::*};

pub(crate) trait Binary: Sized {
    #[allow(dead_code, reason = "写端只由 xtask 和字节码测试使用，hs-rules 只读")]
    fn write(&self, out: &mut Vec<u8>);
    fn read(input: &mut &[u8]) -> Result<Self, String>;
}
impl Binary for u32 {
    fn write(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn read(input: &mut &[u8]) -> Result<Self, String> {
        let b = input.split_off(..4).ok_or("字节码截断")?;
        Ok(Self::from_le_bytes(b.try_into().expect("已取四字节")))
    }
}
impl Binary for i32 {
    fn write(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn read(input: &mut &[u8]) -> Result<Self, String> {
        Ok(u32::read(input)? as i32)
    }
}
impl Binary for bool {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn read(input: &mut &[u8]) -> Result<Self, String> {
        match input.split_off_first() {
            Some(0) => Ok(false),
            Some(1) => Ok(true),
            _ => Err("无效布尔值".into()),
        }
    }
}
impl<T: Binary> Binary for Vec<T> {
    fn write(&self, out: &mut Vec<u8>) {
        u32::try_from(self.len())
            .expect("规则数组长度超过 u32")
            .write(out);
        for x in self {
            x.write(out);
        }
    }
    fn read(input: &mut &[u8]) -> Result<Self, String> {
        let n = u32::read(input)? as usize;
        if n > input.len() {
            return Err("规则数组越界".into());
        }
        (0..n).map(|_| T::read(input)).collect()
    }
}

macro_rules! card_enums {
    ($($ty:ty),*) => {$(
        impl Binary for $ty {
            fn write(&self,out:&mut Vec<u8>){self.to_u32().write(out);}
            fn read(input:&mut &[u8])->Result<Self,String>{Ok(Self::from_u32(u32::read(input)?))}
        }
    )*};
}
card_enums!(CardClass, CardType, GameTag, Race, Rarity, SpellSchool);

// 一处声明同时生成指令与读写，防止两端操作码或参数顺序漂移。
macro_rules! instructions {
    ($vis:vis enum $name:ident { $($code:literal => $variant:ident $(($($arg:ident: $ty:ty),+))?,)* }) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        $vis enum $name { $($variant $(($($ty),+))?,)* }
        impl Binary for $name {
            fn write(&self, out:&mut Vec<u8>){
                match self {$(Self::$variant $(($($arg),+))? => { out.push($code); $($($arg.write(out);)+)? })*}
            }
            fn read(input:&mut &[u8])->Result<Self,String>{
                match *input.split_off_first().ok_or("缺少操作码")? {
                    $($code=>Ok(Self::$variant $(($(<$ty>::read(input)?),+))?),)*
                    n=>Err(format!("未知 {} 操作码 {n}",stringify!($name))),
                }
            }
        }
    }
}
instructions! { pub(crate) enum Group {
    0 => All,
    1 => Minion,
    2 => Spell,
    3 => Dragon,
}}
instructions! { pub(crate) enum Test {
    0 => Type(a: CardType),
    1 => Race(a: Race),
    2 => School(a: SpellSchool),
    3 => Tag(a: GameTag),
    4 => Faction(a: GameTag),
    5 => Id(a: u32),
    6 => Rarity(a: Rarity),
    7 => Created(a: bool),
    8 => Other,
    9 => Neutral,
    10 => Tribal,
    11 => OldGod,
    12 => Overload,
    13 => Any,
    14 => Never,
    15 => OwnClass,
    16 => Class(a: CardClass),
    17 => OwnOrNeutral(a: bool),
    18 => NonNeutral,
    19 => CardNonNeutral,
    20 => NotColossal,
    21 => MultipleClasses,
    22 => MultiRace,
    23 => OddAttack,
    24 => Blood,
    25 => Frost,
    26 => Unholy,
    27 => MaxAttack(a: i32),
    28 => Cost(a: i32),
    29 => MinCost(a: i32),
    30 => MaxCost(a: i32),
    31 => Attack(a: i32),
    32 => MinAttack(a: i32),
    33 => Highest(a: Group),
    34 => Lowest(a: Group),
    35 => TopTwo,
    36 => BottomTwo,
    37 => Played,
    38 => KindredTarget,
}}
instructions! { pub enum Targets {
    0 => Board,
    1 => Enemy,
    2 => Both,
    3 => Wave,
    4 => Bribe,
    5 => Hand,
    6 => HandSpells,
    7 => HandMinions,
    8 => DeckSpells,
    9 => Weapon,
}}
instructions! { pub enum CostRule {
    0 => Relative(a: Targets, b: i32),
    1 => Companion(a: i32),
    2 => Corpses,
    3 => VoidSoul,
    4 => Mana,
    5 => Infest,
    6 => SpellPower,
    7 => Attack,
    8 => HandSize,
    9 => Leyline,
    10 => ScriptValue,
    11 => Tendril,
    12 => WeaponAttack,
    13 => Imbue,
    14 => Overload,
    15 => ElementalAttack,
    16 => Armor,
}}
instructions! { pub(crate) enum Mode {
    0 => All,
    1 => Distinct,
    2 => DistinctAscending,
}}
instructions! { pub(crate) enum Dynamic {
    0 => Fixed,
    1 => UnplayedSchool,
    2 => UnplayedRace,
    3 => HoveredClass,
    4 => Cost(a: CostRule),
}}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CardFilterExpr(pub(crate) Vec<Vec<Test>>);
impl Binary for CardFilterExpr {
    fn write(&self, out: &mut Vec<u8>) {
        self.0.write(out);
    }
    fn read(input: &mut &[u8]) -> Result<Self, String> {
        let groups = Vec::<Vec<Test>>::read(input)?;
        if groups.is_empty() || groups.iter().any(Vec::is_empty) {
            return Err("空谓词".into());
        }
        Ok(Self(groups))
    }
}

/// 费用、攻击、机制可能被组件或运行时状态覆盖。虚构行可能没有卡库记录。
pub(crate) struct Subject<'a> {
    pub card: Option<&'a Card>,
    pub class: CardClass,
    pub kind: Option<CardType>,
    pub rarity: Option<Rarity>,
    pub mechanics: Option<&'a [GameTag]>,
    pub cost: i32,
    pub attack: i32,
}
impl CardFilterExpr {
    pub(crate) fn evaluate(&self, row: &Subject<'_>, live: impl Fn(Test) -> bool) -> bool {
        self.0
            .iter()
            .any(|g| g.iter().all(|t| t.evaluate(row, &live)))
    }
}

impl Test {
    fn evaluate(self, row: &Subject<'_>, live: &impl Fn(Test) -> bool) -> bool {
        let c = row.card;
        match self {
            Self::Type(t) => row.kind == Some(t),
            Self::Race(r) => c.is_some_and(|c| has_race(c, r)),
            Self::School(s) => c.is_some_and(|c| c.spell_school() == s),
            Self::Tag(t) => row.mechanics.map_or_else(
                || c.is_some_and(|c| c.has_mechanic(t)),
                |tags| tags.contains(&t),
            ),
            Self::Faction(t) => c.is_some_and(|c| c.faction() == Some(t)),
            Self::Rarity(r) => row.rarity == Some(r),
            Self::Neutral => {
                c.is_some_and(|c| c.class() == CardClass::Neutral && c.multiple_classes() == 0)
            }
            Self::Tribal => c.is_some_and(|c| match c.races().count() {
                0 => c.race() != Race::Invalid,
                1 | 2 => c.races().any(|r| r != Race::Invalid),
                _ => true,
            }),
            Self::OldGod => c.is_some_and(|c| c.is_old_god()),
            Self::Overload => c.is_some_and(|c| c.overload() > 0),
            Self::Any => true,
            Self::Never => false,
            Self::MaxAttack(n) => row.attack <= n,
            Self::OwnClass => c.is_some_and(|c| is_class(c, row.class)),
            Self::Class(k) => c.is_some_and(|c| is_class(c, k)),
            Self::OwnOrNeutral(want) => c.is_some_and(|c| {
                (is_class(c, row.class) || is_class(c, CardClass::Neutral)) == want
            }),
            Self::NonNeutral => c.is_some_and(|c| !is_class(c, CardClass::Neutral)),
            Self::CardNonNeutral => c.is_some_and(|c| c.class() != CardClass::Neutral),
            Self::NotColossal => c.is_some_and(|c| !c.has_mechanic(GameTag::Colossal)),
            Self::MultipleClasses => c.is_some_and(|c| c.multiple_classes() > 0),
            Self::MultiRace => {
                c.is_some_and(|c| c.races().count() > 1 || c.races().any(|r| r == Race::All))
            }
            Self::OddAttack => row.attack % 2 != 0,
            Self::Blood => c.is_some_and(|c| c.cost_blood() > 0),
            Self::Frost => c.is_some_and(|c| c.cost_frost() > 0),
            Self::Unholy => c.is_some_and(|c| c.cost_unholy() > 0),
            Self::Cost(n) => row.cost == n,
            Self::MinCost(n) => row.cost >= n,
            Self::MaxCost(n) => row.cost <= n,
            Self::Attack(n) => row.attack == n,
            Self::MinAttack(n) => row.attack >= n,
            Self::Id(_)
            | Self::Other
            | Self::Created(_)
            | Self::Highest(_)
            | Self::Lowest(_)
            | Self::TopTwo
            | Self::BottomTwo
            | Self::Played
            | Self::KindredTarget => live(self),
        }
    }
}

/// `Cards.collectible()`（`Cards.swift:130-136`）。
pub(crate) fn listed_collectible(c: &Card) -> bool {
    let hidden = match c.card_type() {
        CardType::HeroPower => true,
        CardType::Hero => matches!(c.set(), Some(CardSet::Expert1 | CardSet::HeroSkins)),
        _ => false,
    };
    (c.collectible() && !hidden) || c.set() == Some(CardSet::WildEvent)
}

/// 旧版 `hasRace(_:)`：只看前两个类型。
pub(crate) fn has_race(card: &Card, race: Race) -> bool {
    card.races().take(2).any(|r| r == race)
}

/// 双职业组（`Card.swift:219-244`）。
pub(crate) fn group_has_class(group: MultiClassGroup, class: CardClass) -> bool {
    use super::enums::CardClass as K;
    use super::enums::MultiClassGroup as G;
    let classes: &[K] = match group {
        G::GrimyGoons => &[K::Hunter, K::Paladin, K::Warrior],
        G::JadeLotus => &[K::Druid, K::Rogue, K::Shaman],
        G::Kabal => &[K::Mage, K::Priest, K::Warlock],
        G::PaladinPriest => &[K::Paladin, K::Priest],
        G::PriestWarlock => &[K::Priest, K::Warlock],
        G::WarlockDemonhunter => &[K::Warlock, K::Demonhunter],
        G::HunterDemonhunter => &[K::Hunter, K::Demonhunter],
        G::DruidHunter => &[K::Druid, K::Hunter],
        G::DruidShaman => &[K::Druid, K::Shaman],
        G::MageShaman => &[K::Mage, K::Shaman],
        G::MageRogue => &[K::Mage, K::Rogue],
        G::RogueWarrior => &[K::Rogue, K::Warrior],
        G::PaladinWarrior => &[K::Paladin, K::Warrior],
        G::MageHunter => &[K::Mage, K::Hunter],
        G::HunterDeathknight => &[K::Hunter, K::Deathknight],
        G::DeathknightPaladin => &[K::Deathknight, K::Paladin],
        G::PaladinShaman => &[K::Paladin, K::Shaman],
        G::ShamanWarrior => &[K::Shaman, K::Warrior],
        G::WarriorDemonhunter => &[K::Warrior, K::Demonhunter],
        G::DemonhunterRogue => &[K::Demonhunter, K::Rogue],
        G::RoguePriest => &[K::Rogue, K::Priest],
        G::PriestDruid => &[K::Priest, K::Druid],
        G::DruidWarlock => &[K::Druid, K::Warlock],
        G::WarlockMage => &[K::Warlock, K::Mage],
        _ => &[],
    };
    classes.contains(&class)
}

pub(crate) fn is_class(c: &Card, class: CardClass) -> bool {
    class != CardClass::Invalid
        && (c.class() == class || group_has_class(c.multi_class_group(), class))
}

/// 职业下标 0（未知）至 14（恶魔猎手），与卡库枚举一致。
pub(crate) const CLASS_SLOTS: u32 = CardClass::Demonhunter.to_u32() + 1;
pub(crate) const HIGHLIGHT: u8 = 1;
pub(crate) const DEAD: u8 = 2;
pub(crate) const DISCOVER: u8 = 3;
pub(crate) const COLLECTIBLE: u8 = 4;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytecode_round_trip_and_truncation() {
        let expr = CardFilterExpr(vec![
            vec![Test::Cost(-1), Test::Type(CardType::Minion)],
            vec![Test::Created(true)],
        ]);
        let mut bytes = Vec::new();
        expr.write(&mut bytes);
        for end in 0..bytes.len() {
            assert!(CardFilterExpr::read(&mut &bytes[..end]).is_err());
        }
        assert_eq!(CardFilterExpr::read(&mut bytes.as_slice()).unwrap(), expr);
        assert!(Test::read(&mut &[255][..]).is_err());
    }
}
