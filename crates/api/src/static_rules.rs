//! Everything that needs no input, as one value.
//!
//! A build step can write it to a file, so a website shows it without loading the simulators.

use crate::build_code::BuildCode;
use crate::encounters::Encounters;
use crate::fight::{Fight, MissingInput, Recorded, needed_input};
use crate::loot::Loot;
use crate::placement::Placer;
use crate::rules::RuleInfo;
use crate::run::Run;
use crate::shop::Shop;
use crate::{ApiError, game_version, health};
use oakentower_catalog::{Catalog, TypedItemCatalog, TypedSlotCatalog};
use oakentower_combat::GameQuirk;
use oakentower_combat::effects::{AbilitySupport, ability_support, slot_support};
use oakentower_environment::economy::{ENDLESS_LAST_DAY, MAX_LUCK, scheduled_luck_gain};
use oakentower_shop::shop_odds;
use serde::Serialize;

/// Goes up when a field changes its meaning or goes away.
const SCHEMA: u32 = 1;
/// The odds stay the same from this level on.
const LAST_ODDS_LEVEL: u8 = 7;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StaticRules {
    pub schema: u32,
    pub game_version: &'static str,
    /// The last row also counts for all higher levels.
    pub shop_odds: Vec<ShopOdds>,
    pub luck: LuckSchedule,
    /// Sorted by ID, like `items`.
    pub slots: Vec<SlotRules>,
    pub items: Vec<ItemRules>,
    pub quirks: Vec<QuirkRules>,
    pub modules: Vec<ModuleRules>,
}

/// Chance of each rarity per ordinary offer in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ShopOdds {
    pub level: u8,
    pub common: u8,
    pub rare: u8,
    pub epic: u8,
    pub legendary: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LuckSchedule {
    pub max: i64,
    /// Days that give Luck.
    pub days: Vec<LuckDay>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LuckDay {
    pub day: u16,
    pub gain: i64,
    /// Luck on this day without any from encounters, perks or items.
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlotRules {
    pub id: String,
    pub support: Support,
    /// Public recorded fights with an item in such a slot. The simulator reproduces them.
    pub recorded_fights: u32,
    /// Size of the bonus, with a new entry for each day that changes it, up to day 100. Empty
    /// for slots without a number.
    pub values: Vec<SlotValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SlotValue {
    pub from_day: u16,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemRules {
    pub id: String,
    /// Star 0 to 3.
    pub stars: Vec<StarRules>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct StarRules {
    pub star: u8,
    pub support: Support,
    /// Input without which the ability does nothing.
    pub needs: Option<MissingInput>,
    /// Public recorded fights with this item at this star. The simulator reproduces them.
    pub recorded_fights: u32,
}

/// Whether the fight simulator covers an ability or a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// The item has no ability at this star. Its stats are simulated.
    NoAbility,
    Simulated,
    /// It pays off outside of the fight.
    OutOfCombat,
    /// It acts in the fight and is missing.
    Unsupported,
}

impl From<AbilitySupport> for Support {
    fn from(support: AbilitySupport) -> Self {
        match support {
            AbilitySupport::Modelled => Self::Simulated,
            AbilitySupport::OutOfCombat => Self::OutOfCombat,
            AbilitySupport::Unmodelled => Self::Unsupported,
        }
    }
}

/// Unintended behavior of the game that the fight simulator reproduces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct QuirkRules {
    /// For `disabled_quirks` of a fight.
    pub id: &'static str,
    pub current: &'static str,
    pub intended: &'static str,
    /// Last game version in which it was confirmed.
    pub confirmed_in: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModuleRules {
    pub module: &'static str,
    pub rules: Vec<RuleInfo>,
}

/// Collects all fixed numbers and rules. The same catalog always gives the same value.
pub fn static_rules(catalog: &Catalog) -> Result<StaticRules, ApiError> {
    let recorded = Recorded::load();
    Ok(StaticRules {
        schema: SCHEMA,
        game_version: game_version(),
        shop_odds: (1..=LAST_ODDS_LEVEL)
            .map(|level| {
                let [common, rare, epic, legendary] = shop_odds(level.into());
                ShopOdds {
                    level,
                    common,
                    rare,
                    epic,
                    legendary,
                }
            })
            .collect(),
        luck: luck(),
        slots: TypedSlotCatalog::from_catalog(catalog)?
            .iter()
            .map(|(id, slot)| SlotRules {
                id: id.to_owned(),
                support: slot_support(&slot.kind).into(),
                recorded_fights: recorded.slot(id),
                values: slot_values(|day| slot.stat_value(day)),
            })
            .collect(),
        items: TypedItemCatalog::from_catalog(catalog)?
            .iter()
            .map(|(id, def)| ItemRules {
                id: id.to_owned(),
                stars: (0..)
                    .zip(&def.abilities)
                    .map(|(star, ability)| star_rules(id, star, ability.is_some(), &recorded))
                    .collect(),
            })
            .collect(),
        quirks: GameQuirk::ALL
            .iter()
            .map(|quirk| quirk_rules(*quirk))
            .collect(),
        modules: vec![
            module("shop", &Shop::rules()),
            module("loot", Loot::rules()),
            module("health", health::rules()),
            module("fight", Fight::rules()),
            module("placement", Placer::rules()),
            module("encounters", Encounters::rules()),
            module("run", Run::rules()),
            module("build_code", BuildCode::rules()),
        ],
    })
}

fn module(module: &'static str, rules: &[RuleInfo]) -> ModuleRules {
    ModuleRules {
        module,
        rules: rules.to_vec(),
    }
}

fn luck() -> LuckSchedule {
    let mut total = 0;
    let mut days = Vec::new();
    for day in 1..=ENDLESS_LAST_DAY {
        let gain = scheduled_luck_gain(day, total);
        if gain > 0 {
            total += gain;
            days.push(LuckDay { day, gain, total });
        }
    }
    LuckSchedule {
        max: MAX_LUCK,
        days,
    }
}

fn slot_values(value: impl Fn(u16) -> Option<f64>) -> Vec<SlotValue> {
    let mut values: Vec<SlotValue> = Vec::new();
    for from_day in 1..=ENDLESS_LAST_DAY {
        let Some(value) = value(from_day) else {
            continue;
        };
        if values.last().is_none_or(|last| last.value != value) {
            values.push(SlotValue { from_day, value });
        }
    }
    values
}

fn star_rules(id: &str, star: u8, has_ability: bool, recorded: &Recorded) -> StarRules {
    let needs = needed_input(id, star);
    let support = if !has_ability {
        Support::NoAbility
    } else if needs.is_some() {
        Support::Simulated
    } else {
        ability_support(id, star, |_| true).into()
    };
    StarRules {
        star,
        support,
        needs,
        recorded_fights: recorded.item(id, star),
    }
}

fn quirk_rules(quirk: GameQuirk) -> QuirkRules {
    let info = quirk.info();
    QuirkRules {
        id: info.slug,
        current: info.current,
        intended: info.intended,
        confirmed_in: info.confirmed_in,
    }
}
