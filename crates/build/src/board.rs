//! Conversion between a build and the board of a fight.

use std::collections::BTreeMap;

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::default_rotation;
use oakentower_model::{ItemStats, Rotation, SLOT_COUNT, SlotKind};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, ItemSnapshot, Observed, RecordedStats, SlotSnapshot,
};

use crate::build::{Build, BuildItem, BuildStats, RunStats};
use crate::error::ExportError;

/// Heavy Armor, which gives a tenth of max HP as Shield at the start of each fight.
///
/// The one recorded fight started with 2824 Shield at 28234 max HP, so the game rounds up.
const HEAVY_ARMOR: &str = "blacksmith1";

/// Lives at the start of a run.
const START_LIVES: u16 = 10;

impl Build {
    /// The tower at the start of the fight on `run_day`.
    ///
    /// Codes do not contain the day of the run, but the bonus of a slot grows with it. The amount
    /// is the one of a slot the tower has had from the start. Damage and Shield slots that the
    /// player got later give less, which a code does not show.
    ///
    /// Items get the IDs from `first_id` on, in slot order. IDs have to differ between the two
    /// boards of a fight. Stats that the code lacks come from the catalog.
    pub fn to_board(&self, items: &TypedItemCatalog, run_day: u16, first_id: u64) -> BoardSnapshot {
        let armored = self.choices.values().any(|choice| choice == HEAVY_ARMOR);
        let shield = if armored {
            (self.max_hp / 10.0).ceil()
        } else {
            0.0
        };
        let slots = (0..).zip(&self.slots).map(|(index, kind)| SlotSnapshot {
            index,
            slot_kind: Observed::Observed(kind.as_slug().to_owned()),
            stat: kind.stat_value(run_day).into(),
            ..SlotSnapshot::default()
        });
        let choices = self.choices.iter().map(|(day, slug)| EncounterChoice {
            day: Observed::Observed(*day),
            slug: slug.clone(),
        });
        let numbered = (first_id..).zip(&self.items);
        BoardSnapshot {
            hp: self.max_hp,
            max_hp: self.max_hp,
            shield,
            level: self.level.into(),
            shock_damage: self.shock_damage.into(),
            slots: slots.collect(),
            items: numbered
                .map(|(id, (slot, item))| item_snapshot(id, *slot, item, items))
                .collect(),
            encounters: Observed::Observed(choices.collect()),
        }
    }

    /// The build of a tower at the start of a fight. A price that was not recorded stays `None`.
    ///
    /// The run values that a board lacks are those of a new run. Codes have no place for current
    /// HP, Shield, the amount of a slot bonus, item IDs and the counters of items.
    pub fn from_board(
        board: &BoardSnapshot,
        items: &TypedItemCatalog,
    ) -> Result<Self, ExportError> {
        let mut slots: [SlotKind; SLOT_COUNT as usize] = std::array::from_fn(|_| SlotKind::Normal);
        for slot in &board.slots {
            let place = slots.get_mut(usize::from(slot.index));
            let place = place.ok_or_else(|| ExportError::InvalidValue {
                field: format!("slotBuffs.slot{}", u32::from(slot.index) + 1),
            })?;
            if let Observed::Observed(kind) = &slot.slot_kind {
                *place = SlotKind::parse(kind);
            }
        }
        let mut build_items = BTreeMap::new();
        for item in &board.items {
            let slot = item.slot_index;
            if build_items.insert(slot, build_item(item, items)).is_some() {
                return Err(ExportError::SharedSlot { slot });
            }
        }
        Ok(Self {
            max_hp: board.max_hp,
            level: board.level.into(),
            shock_damage: board.shock_damage.into(),
            run: RunStats {
                luck: Some(0.0),
                lives: Some(START_LIVES),
                trophies: Some(0),
                revived: Some(false),
            },
            items: build_items,
            slots,
            choices: board_choices(board)?,
        })
    }
}

fn board_choices(board: &BoardSnapshot) -> Result<BTreeMap<u16, String>, ExportError> {
    let mut choices = BTreeMap::new();
    let recorded = board.encounters.as_ref().into_option();
    for choice in recorded.into_iter().flatten() {
        let slug = choice.slug.clone();
        // A perk is always the choice of the first day.
        let first_day = slug.starts_with("perk").then_some(1);
        let day = choice.day.into_option().or(first_day);
        let replaced = day.map(|day| choices.insert(day, slug.clone()));
        if replaced != Some(None) {
            return Err(ExportError::UnclearDay { slug });
        }
    }
    Ok(choices)
}

fn item_snapshot(id: u64, slot: u16, item: &BuildItem, items: &TypedItemCatalog) -> ItemSnapshot {
    let base = catalog_stats(items, &item.slug, item.star);
    let base = |stat: fn(&ItemStats) -> f64| base.map_or(0.0, stat);
    let stats = &item.stats;
    // The only cooldown in a code is the current one outside of fights.
    let cooldown = stats.cooldown.unwrap_or_else(|| base(|s| s.cooldown));
    let has_charges =
        catalog_stats(items, &item.slug, item.star).is_some_and(|s| s.charges.is_some());
    // Codes store 0 charges for items that do not use any.
    let charges = stats.charges.filter(|left| *left > 0.0 || has_charges);
    let rotation = item
        .quarter_turns
        .and_then(|turns| Rotation::from_u8((default_rotation(&item.slug).as_u8() + turns) % 4));
    ItemSnapshot {
        instance_id: id,
        slug: item.slug.clone(),
        slot_index: slot,
        tier: item.star + 1,
        cooldown,
        base_cooldown: cooldown,
        damage: stats.damage.unwrap_or_else(|| base(|s| s.damage)),
        crit_percent: stats.crit.unwrap_or_else(|| base(|s| s.crit)),
        rotation: rotation.into(),
        granted_tags: Observed::Observed(item.granted_types.clone()),
        stats: RecordedStats {
            shield: stats.shield.into(),
            heal: stats.heal.into(),
            bleed: stats.bleed.into(),
            burn: stats.burn.into(),
            poison: stats.poison.into(),
            shock: stats.shock.into(),
            multicast: stats.multicast.into(),
            lifesteal: stats.lifesteal.into(),
            charges: charges.into(),
            price: stats.price.into(),
            ..RecordedStats::default()
        },
        ..ItemSnapshot::default()
    }
}

fn build_item(item: &ItemSnapshot, items: &TypedItemCatalog) -> BuildItem {
    let star = item.tier.saturating_sub(1);
    let base = catalog_stats(items, &item.slug, star);
    let stat = |recorded: Observed<f64>, stat: fn(&ItemStats) -> f64| {
        recorded.into_option().or_else(|| base.map(stat))
    };
    let default = default_rotation(&item.slug).as_u8();
    let turns = |rotation: Rotation| (rotation.as_u8() + 4 - default) % 4;
    let stats = &item.stats;
    BuildItem {
        slug: item.slug.clone(),
        star,
        quarter_turns: Some(item.rotation.into_option().map_or(0, turns)),
        stats: BuildStats {
            cooldown: Some(item.cooldown),
            damage: Some(item.damage),
            crit: Some(item.crit_percent),
            shield: stat(stats.shield, |s| s.shield),
            heal: stat(stats.heal, |s| s.heal),
            bleed: stat(stats.bleed, |s| s.bleed),
            burn: stat(stats.burn, |s| s.burn),
            poison: stat(stats.poison, |s| s.poison),
            shock: stat(stats.shock, |s| s.shock),
            multicast: stat(stats.multicast, |s| s.multicast),
            lifesteal: stat(stats.lifesteal, |s| s.lifesteal),
            charges: stat(stats.charges, |s| s.charges.unwrap_or(0.0)),
            price: stats.price.into_option(),
        },
        granted_types: item.granted_tags.clone().unwrap_or(Vec::new()),
    }
}

fn catalog_stats<'a>(items: &'a TypedItemCatalog, slug: &str, star: u8) -> Option<&'a ItemStats> {
    items.get(slug)?.star_stats.get(usize::from(star))
}
