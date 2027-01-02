//! A tower as input, shared by all modules that fight with one.

use crate::error::in_range;
use crate::pools::unknown_product;
use crate::{ApiError, ErrorCode};
use oakentower_catalog::{
    Catalog, RunEffect, RunRule, TypedEncounterCatalog, TypedItemCatalog, TypedPerkCatalog,
    TypedShopPools,
};
use oakentower_combat::effects::theme;
use oakentower_model::{ItemDef, ProductRef, SLOT_COUNT, SlotKind};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, ItemSnapshot, Observed, RecordedStats, SlotSnapshot,
};
use serde::{Deserialize, Serialize};

/// Upper limit for item stats, slot bonuses and shock damage. Far above any game.
const MAX_AMOUNT: f64 = 1e9;
/// Largest integer that is exact in `f64` and JavaScript (`Number.MAX_SAFE_INTEGER`).
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
/// Upper limit for tower `max_hp`, `hp` and `start_shield`. Covers the game's `1e15` player
/// cap plus unguarded level-up overshoot while staying exact in `f64` and JavaScript.
pub(crate) const MAX_HP: f64 = MAX_SAFE_INTEGER as f64;
/// Largest ID that is exact in JavaScript.
const MAX_ID: u64 = MAX_SAFE_INTEGER;
const MAX_LEVEL: u16 = 200;
const MAX_DAY: u16 = 1000;

/// A tower at the start of a fight, before any Start of Combat effect.
///
/// The simulator adds the bonus of each slot itself. Item stats must not contain it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tower {
    pub max_hp: f64,
    /// HP at the start. Full HP if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp: Option<f64>,
    /// Shield at the start, for example from Heavy Armor. It is never added from `encounters`.
    #[serde(default)]
    pub start_shield: f64,
    /// Only Moon Knife reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u16>,
    /// Total damage of each Shock trigger this tower causes. If left out, it is 20, or 25 with
    /// the Electric perk from day 3 on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shock_damage: Option<f64>,
    /// Catalog IDs, for example `perk4`. Any number of them.
    #[serde(default)]
    pub perks: Vec<String>,
    #[serde(default)]
    pub encounters: Vec<TowerEncounter>,
    /// Up to six slots, from left to right and top to bottom. Missing ones are normal and empty.
    #[serde(default)]
    pub slots: Vec<TowerSlot>,
}

/// An encounter option the player chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TowerEncounter {
    /// Locale key of the option in the catalog, for example `priest1`.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TowerSlot {
    /// Catalog ID, for example `poison`.
    #[serde(default = "normal")]
    pub kind: String,
    /// Size of the bonus. If left out, it is the one of a slot of this kind on the day of the
    /// fight. When the player got the slot does not matter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<TowerItem>,
}

fn normal() -> String {
    SlotKind::Normal.as_slug().to_owned()
}

impl Default for TowerSlot {
    fn default() -> Self {
        Self {
            kind: normal(),
            value: None,
            item: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TowerItem {
    /// Any number from 1 on, unique in this tower. Results name items by it. Copies of an item
    /// act from the lowest ID to the highest, so the oldest copy needs the lowest one.
    pub id: u64,
    /// Catalog ID.
    pub item: String,
    /// 0 to 3. The tier in the game is one higher.
    #[serde(default)]
    pub star: u8,
    /// Direction the item faces. If left out, the item is not turned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Rotation>,
    /// Types gained in addition to those in the catalog.
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub stats: StatOverrides,
    /// Center in room pixels. Only a recorded fight has it. If left out, it follows from the slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    Up,
    Right,
    Down,
    Left,
}

impl From<oakentower_model::Rotation> for Rotation {
    fn from(rotation: oakentower_model::Rotation) -> Self {
        use oakentower_model::Rotation as Model;
        match rotation {
            Model::Up => Self::Up,
            Model::Right => Self::Right,
            Model::Down => Self::Down,
            Model::Left => Self::Left,
        }
    }
}

impl From<Rotation> for oakentower_model::Rotation {
    fn from(rotation: Rotation) -> Self {
        match rotation {
            Rotation::Up => Self::Up,
            Rotation::Right => Self::Right,
            Rotation::Down => Self::Down,
            Rotation::Left => Self::Left,
        }
    }
}

macro_rules! stat_overrides {
    (
        own { $($(#[$own_doc:meta])* $own:ident,)+ }
        recorded { $($(#[$doc:meta])* $field:ident,)+ }
    ) => {
        /// Stats of an item that differ from the catalog, as they are outside of fights.
        ///
        /// They include everything the item gained during the run, but neither the bonus of its
        /// slot nor anything that lasts for one fight. A stat that is left out has the value of
        /// the catalog for the star. `0` stays `0`, except for cooldowns.
        #[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields, default)]
        pub struct StatOverrides {
            $($(#[$own_doc])* #[serde(skip_serializing_if = "Option::is_none")]
            pub $own: Option<f64>,)+
            $($(#[$doc])* #[serde(skip_serializing_if = "Option::is_none")]
            pub $field: Option<f64>,)+
            /// Whether the item shoots.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub ranged: Option<bool>,
            /// Whether the item acts at the start of combat.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub start_of_combat: Option<bool>,
            /// Place in the turn order. Lower numbers act first.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub activation_priority: Option<u32>,
        }

        impl StatOverrides {
            /// Stats with the same name in a fight record.
            fn recorded(&self) -> impl Iterator<Item = (&'static str, f64)> {
                [$((stringify!($field), self.$field)),+]
                    .into_iter()
                    .filter_map(|(key, value)| Some((key, value?)))
            }

            fn numbers(&self) -> impl Iterator<Item = (&'static str, f64)> {
                [$((stringify!($own), self.$own)),+]
                    .into_iter()
                    .filter_map(|(key, value)| Some((key, value?)))
                    .chain(self.recorded())
            }

            fn of(item: &ItemSnapshot) -> Self {
                let stat = |key: &str| item.stat(key).into_option();
                Self {
                    cooldown: Some(item.cooldown),
                    base_cooldown: Some(item.base_cooldown),
                    damage: Some(item.damage),
                    crit: Some(item.crit_percent),
                    $($field: stat(stringify!($field)),)+
                    ranged: stat("ranged").map(|value| value > 0.0),
                    start_of_combat: stat("has_start_of_combat").map(|value| value > 0.0),
                    activation_priority: stat("activation_priority").map(|value| value as u32),
                }
            }
        }
    };
}

stat_overrides! {
    own {
        /// Seconds at 1x speed with which the fight starts. `0` counts as left out.
        cooldown,
        /// Lasting cooldown. Same as `cooldown` if left out.
        base_cooldown,
        damage,
        /// Percent.
        crit,
    }
    recorded {
        shield,
        heal,
        bleed,
        burn,
        poison,
        shock,
        multicast,
        lifesteal,
        /// Charges left. `0` means they are used up.
        charges,
        /// Charges the item refills to.
        max_charges,
        /// Current price. Midas' Goblet gains no damage without it.
        price,
        /// Counter that an item keeps between fights, such as the stone-stacks of Whetstone.
        stacks,
        /// Pixels per 1/120 s.
        projectile_speed,
        projectile_scale,
    }
}

impl Tower {
    /// Reads a tower from a fight record. It holds everything the simulator reads.
    pub fn from_board(board: &BoardSnapshot) -> Result<Self, ApiError> {
        let mut slots = vec![TowerSlot::default(); usize::from(SLOT_COUNT)];
        let place = |index: u16| {
            in_range("slot index", index, 0, SLOT_COUNT - 1).map(|()| usize::from(index))
        };
        for slot in &board.slots {
            let target = &mut slots[place(slot.index)?];
            if let Observed::Observed(kind) = &slot.slot_kind {
                target.kind = SlotKind::parse(kind).as_slug().to_owned();
            }
            target.value = slot.stat.into_option();
        }
        for item in &board.items {
            let target = &mut slots[place(item.slot_index)?];
            if target.item.is_some() {
                return Err(ApiError::new(
                    ErrorCode::InvalidInput,
                    format!("slot {} holds two items", item.slot_index),
                ));
            }
            in_range("tier", item.tier, 1, 4)?;
            let slot = board.slots.iter().find(|s| s.index == item.slot_index);
            let slot_position = slot.and_then(|slot| slot.position.into_option());
            target.item = Some(TowerItem {
                id: item.instance_id,
                item: item.slug.clone(),
                star: item.tier - 1,
                rotation: item.rotation.into_option().map(Rotation::from),
                types: item.granted_tags.clone().unwrap_or(Vec::new()),
                stats: StatOverrides::of(item),
                position: item.position.into_option().or(slot_position),
            });
        }
        let is_perk = |id: &str| board.perks().any(|perk| perk == id);
        let choices = board.encounters.clone().unwrap_or(Vec::new());
        let (perks, encounters): (Vec<_>, Vec<_>) = choices
            .into_iter()
            .partition(|choice| is_perk(&choice.slug));
        Ok(Self {
            max_hp: board.max_hp,
            hp: Some(board.hp),
            start_shield: board.shield,
            level: board.level.into_option(),
            shock_damage: board.shock_damage.into_option(),
            perks: perks.into_iter().map(|perk| perk.slug).collect(),
            encounters: encounters
                .into_iter()
                .map(|choice| TowerEncounter {
                    id: choice.slug,
                    day: choice.day.into_option(),
                })
                .collect(),
            slots,
        })
    }

    /// Items with their slot.
    pub(crate) fn items(&self) -> impl Iterator<Item = (u8, &TowerItem)> {
        (0..)
            .zip(&self.slots)
            .filter_map(|(slot, content)| Some((slot, content.item.as_ref()?)))
    }
}

/// Records a tower refers to.
#[derive(Debug, Clone)]
pub(crate) struct TowerCatalog {
    pub items: TypedItemCatalog,
    perks: TypedPerkCatalog,
    encounters: TypedEncounterCatalog,
}

impl TowerCatalog {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            items: TypedItemCatalog::from_catalog(catalog)?,
            perks: TypedPerkCatalog::from_catalog(catalog)?,
            encounters: TypedEncounterCatalog::from_catalog(catalog)?,
        })
    }

    /// Effects of an encounter option. `None` if the catalog has no such option.
    fn option_effects(&self, id: &str) -> Option<&[RunEffect]> {
        let mut options = self.encounters.iter().flat_map(|(_, def)| &def.options);
        options
            .find(|option| option.locale_key == id)
            .map(|option| &option.effects[..])
    }

    /// Chosen encounter options that turn on a rule.
    pub fn options_with(&self, tower: &Tower, rule: RunRule) -> Vec<String> {
        let gives = |id: &str| {
            let mut effects = self.option_effects(id).into_iter().flatten();
            effects.any(|effect| *effect == RunEffect::Rule { rule })
        };
        let ids = tower.encounters.iter().map(|choice| &choice.id);
        ids.filter(|id| gives(id)).cloned().collect()
    }

    fn item(&self, id: &str) -> Result<&ItemDef, ApiError> {
        let unknown = || unknown_product(&ProductRef::item(id));
        self.items.get(id).ok_or_else(unknown)
    }

    fn has_type(&self, name: &str) -> bool {
        theme(name).is_some() || self.items.iter().any(|(_, def)| def.has_tag(name))
    }

    /// Checks a tower. `name` starts the field names in errors.
    pub fn check(&self, name: &str, tower: &Tower) -> Result<(), ApiError> {
        let amount =
            |field: &str, value: f64| in_range(&format!("{name}.{field}"), value, 0.0, MAX_AMOUNT);
        in_range(&format!("{name}.max_hp"), tower.max_hp, 1.0, MAX_HP)?;
        if let Some(hp) = tower.hp {
            in_range(&format!("{name}.hp"), hp, 1.0, MAX_HP)?;
        }
        in_range(
            &format!("{name}.start_shield"),
            tower.start_shield,
            0.0,
            MAX_HP,
        )?;
        amount("shock_damage", tower.shock_damage.unwrap_or(0.0))?;
        if let Some(level) = tower.level {
            in_range(&format!("{name}.level"), level, 1, MAX_LEVEL)?;
        }
        in_range(
            &format!("number of {name}.slots"),
            tower.slots.len(),
            0,
            usize::from(SLOT_COUNT),
        )?;
        for perk in &tower.perks {
            if self.perks.get(perk).is_none() {
                return Err(unknown(ErrorCode::UnknownPerk, "perk", perk));
            }
        }
        for choice in &tower.encounters {
            if self.option_effects(&choice.id).is_none() {
                let code = ErrorCode::UnknownEncounter;
                return Err(unknown(code, "encounter option", &choice.id));
            }
            if let Some(day) = choice.day {
                check_day(day)?;
            }
        }
        for (index, slot) in tower.slots.iter().enumerate() {
            let kind = SlotKind::parse(&slot.kind);
            if matches!(kind, SlotKind::Unknown(_)) || kind.as_slug() != slot.kind {
                return Err(unknown(ErrorCode::UnknownSlot, "slot", &slot.kind));
            }
            amount(&format!("slots[{index}].value"), slot.value.unwrap_or(0.0))?;
            let Some(item) = &slot.item else { continue };
            self.item(&item.item)?;
            in_range(
                &format!("{name}.slots[{index}].item.id"),
                item.id,
                1,
                MAX_ID,
            )?;
            in_range(&format!("{name}.slots[{index}].item.star"), item.star, 0, 3)?;
            for (stat, value) in item.stats.numbers() {
                amount(&format!("slots[{index}].item.stats.{stat}"), value)?;
            }
            if let Some((x, y)) = item.position {
                amount(&format!("slots[{index}].item.position[0]"), x)?;
                amount(&format!("slots[{index}].item.position[1]"), y)?;
            }
            if let Some(name) = item.types.iter().find(|name| !self.has_type(name)) {
                return Err(unknown(ErrorCode::UnknownType, "Type", name));
            }
            let earlier = tower.slots[..index].iter().filter_map(|s| s.item.as_ref());
            if earlier.into_iter().any(|other| other.id == item.id) {
                return Err(ApiError::new(
                    ErrorCode::DuplicateItemId,
                    format!("two items in {name} have the ID {}", item.id),
                ));
            }
        }
        Ok(())
    }

    /// The tower as the simulator takes it. `instance_id` turns an item ID into the one to use.
    pub fn board(
        &self,
        tower: &Tower,
        instance_id: impl Fn(u64) -> u64,
    ) -> Result<BoardSnapshot, ApiError> {
        let slots = (0..).zip(&tower.slots).map(|(index, slot)| SlotSnapshot {
            index,
            slot_kind: Observed::Observed(slot.kind.clone()),
            stat: slot.value.into(),
            position: Observed::Unavailable,
        });
        let perks = tower.perks.iter().map(EncounterChoice::new);
        let encounters = tower.encounters.iter().map(|choice| EncounterChoice {
            day: choice.day.into(),
            slug: choice.id.clone(),
        });
        let items = tower.items().map(|(slot, item)| {
            let mut snapshot = self.item_snapshot(slot, item)?;
            snapshot.instance_id = instance_id(item.id);
            Ok(snapshot)
        });
        Ok(BoardSnapshot {
            hp: tower.hp.unwrap_or(tower.max_hp),
            max_hp: tower.max_hp,
            shield: tower.start_shield,
            level: tower.level.into(),
            shock_damage: tower.shock_damage.into(),
            slots: slots.collect(),
            items: items.collect::<Result<_, ApiError>>()?,
            encounters: Observed::Observed(perks.chain(encounters).collect()),
        })
    }

    pub fn item_snapshot(&self, slot: u8, item: &TowerItem) -> Result<ItemSnapshot, ApiError> {
        let base = &self.item(&item.item)?.star_stats[usize::from(item.star)];
        let stats = &item.stats;
        let base_cooldown = stats.base_cooldown.or(stats.cooldown);
        let base_cooldown = base_cooldown.unwrap_or(base.cooldown);
        let flag = |value: bool| f64::from(u8::from(value));
        let mut snapshot = ItemSnapshot {
            instance_id: item.id,
            slug: item.item.clone(),
            slot_index: slot.into(),
            tier: item.star + 1,
            cooldown: stats.cooldown.unwrap_or(base_cooldown),
            base_cooldown,
            damage: stats.damage.unwrap_or(base.damage),
            crit_percent: stats.crit.unwrap_or(base.crit),
            position: item.position.into(),
            rotation: item.rotation.map(Into::into).into(),
            granted_tags: Observed::Observed(item.types.clone()),
            stats: RecordedStats::default(),
            extra_tags: Vec::new(),
        }
        .with_stats(stats.recorded());
        if let Some(ranged) = stats.ranged {
            snapshot.set_stat("ranged", flag(ranged));
        }
        if let Some(starts) = stats.start_of_combat {
            snapshot.set_stat("has_start_of_combat", flag(starts));
        }
        if let Some(priority) = stats.activation_priority {
            snapshot.set_stat("activation_priority", priority.into());
        }
        Ok(snapshot)
    }
}

pub(crate) fn check_day(day: u16) -> Result<(), ApiError> {
    in_range("day", day, 1, MAX_DAY)
}

pub(crate) fn pack_ids(catalog: &Catalog) -> Result<Vec<String>, ApiError> {
    let pools = TypedShopPools::from_catalog(catalog)?;
    Ok(pools.packs.into_iter().map(|pack| pack.pack).collect())
}

pub(crate) fn check_packs(known: &[String], packs: &[String]) -> Result<(), ApiError> {
    for (index, pack) in packs.iter().enumerate() {
        if !known.contains(pack) {
            return Err(unknown(ErrorCode::UnknownPack, "pack", pack));
        }
        if packs[..index].contains(pack) {
            return Err(ApiError::new(
                ErrorCode::DuplicatePack,
                format!("pack '{pack}' is listed twice"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn unknown(code: ErrorCode, what: &str, id: &str) -> ApiError {
    ApiError::new(code, format!("unknown {what} '{id}'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::LazyLock;

    static CATALOG: LazyLock<TowerCatalog> = LazyLock::new(|| {
        let catalog = Catalog::load_default().expect("load catalog");
        TowerCatalog::new(&catalog).expect("tower catalog")
    });

    fn tower_with(max_hp: f64, hp: Option<f64>, start_shield: f64) -> Tower {
        Tower {
            max_hp,
            hp,
            start_shield,
            ..Tower::default()
        }
    }

    #[test]
    fn max_hp_hp_and_start_shield_accept_values_up_to_max_safe_integer() {
        assert_eq!(MAX_HP, 9_007_199_254_740_991.0);

        for (max_hp, hp, start_shield) in [
            (1.0, Some(1.0), 0.0),
            (1_000_000_000_001_240.0, None, 0.0),
            (
                1_000_000_000_001_240.0,
                Some(1_000_000_000_001_240.0),
                100_000_000_000_124.0,
            ),
            (MAX_HP, Some(MAX_HP), MAX_HP),
        ] {
            let tower = tower_with(max_hp, hp, start_shield);
            assert!(
                CATALOG.check("tower", &tower).is_ok(),
                "expected valid tower for ({max_hp}, {hp:?}, {start_shield})"
            );
        }
    }

    #[test]
    fn max_hp_hp_and_start_shield_reject_out_of_range_and_non_finite_values() {
        let above_limit = MAX_HP + 1.0;
        assert_eq!(above_limit, 9_007_199_254_740_992.0);

        for bad in [
            0.0,
            -1.0,
            0.5,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            above_limit,
        ] {
            let err = CATALOG
                .check("tower", &tower_with(bad, None, 0.0))
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::OutOfRange, "max_hp={bad}");

            let err = CATALOG
                .check("tower", &tower_with(500.0, Some(bad), 0.0))
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::OutOfRange, "hp={bad}");
        }

        for bad_shield in [
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            above_limit,
        ] {
            let err = CATALOG
                .check("tower", &tower_with(500.0, None, bad_shield))
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::OutOfRange, "start_shield={bad_shield}");
        }

        // Other tower stats keep the 1e9 upper limit.
        let mut high_shock = tower_with(500.0, None, 0.0);
        high_shock.shock_damage = Some(MAX_AMOUNT + 1.0);
        assert_eq!(
            CATALOG.check("tower", &high_shock).unwrap_err().code,
            ErrorCode::OutOfRange
        );
    }
}
