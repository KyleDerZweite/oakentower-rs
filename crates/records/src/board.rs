use serde::Serialize;
use std::collections::HashSet;

use oakentower_model::Rotation;

use crate::check::{Issue, check_finite, check_observed_finite, check_slot_index};
use crate::observed::Observed;
use crate::wire::{BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, WireError};

impl BinaryEncode for Rotation {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u8(self.as_u8());
        Ok(())
    }
}

impl BinaryDecode for Rotation {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        let tag = reader.read_u8()?;
        Self::from_u8(tag).ok_or(WireError::InvalidEnumTag {
            kind: "Rotation",
            tag,
        })
    }
}

/// Captured WELL512 PRNG state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct PrngSnapshot {
    pub words: Observed<[u32; 16]>,
    pub cursor: Observed<u8>,
    pub saved_seed: Observed<u32>,
}

impl BinaryEncode for PrngSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        self.words.encode(writer)?;
        self.cursor.encode(writer)?;
        self.saved_seed.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for PrngSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            words: Observed::decode(reader)?,
            cursor: Observed::decode(reader)?,
            saved_seed: Observed::decode(reader)?,
        })
    }
}

/// Snapshot of a single board slot.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct SlotSnapshot {
    pub index: u16,
    /// Catalog slug of the slot bonus, `normal` for a slot without one.
    pub slot_kind: Observed<String>,
    /// Size of the slot bonus, e.g. `11` for a Damage slot on day 3.
    pub stat: Observed<f64>,
    pub position: Observed<(f64, f64)>,
}

impl BinaryEncode for SlotSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u16(self.index);
        self.slot_kind.encode(writer)?;
        self.stat.encode(writer)?;
        self.position.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for SlotSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            index: reader.read_u16()?,
            slot_kind: Observed::decode(reader)?,
            stat: Observed::decode(reader)?,
            position: Observed::decode(reader)?,
        })
    }
}

/// Key/value numeric metadata tag attached to an item snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NumericTag {
    pub key: String,
    pub value: f64,
}

impl BinaryEncode for NumericTag {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_str(&self.key)?;
        writer.write_f64(self.value);
        Ok(())
    }
}

impl BinaryDecode for NumericTag {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            key: reader.read_str()?,
            value: reader.read_f64()?,
        })
    }
}

macro_rules! recorded_stats {
    ($($(#[$doc:meta])* $field:ident,)+) => {
        /// Item stats at capture time, without the bonus of the slot.
        ///
        /// The simulator takes a stat that was not observed from the catalog. An observed `0`
        /// stays `0`.
        #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
        pub struct RecordedStats {
            $($(#[$doc])* pub $field: Observed<f64>,)+
        }

        impl RecordedStats {
            /// Field names in the order they are stored.
            pub const KEYS: &'static [&'static str] = &[$(stringify!($field)),+];

            /// The stat called `key`, or `None` when there is no such field.
            pub fn get(&self, key: &str) -> Option<Observed<f64>> {
                match key {
                    $(stringify!($field) => Some(self.$field),)+
                    _ => None,
                }
            }

            fn get_mut(&mut self, key: &str) -> Option<&mut Observed<f64>> {
                match key {
                    $(stringify!($field) => Some(&mut self.$field),)+
                    _ => None,
                }
            }
        }

        impl BinaryEncode for RecordedStats {
            fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
                $(self.$field.encode(writer)?;)+
                Ok(())
            }
        }

        impl BinaryDecode for RecordedStats {
            fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
                Ok(Self {
                    $($field: Observed::decode(reader)?,)+
                })
            }
        }
    };
}

recorded_stats! {
    shield,
    heal,
    bleed,
    burn,
    poison,
    shock,
    haste,
    slow,
    multicast,
    lifesteal,
    /// Unavailable for items without charges. `0` means they are used up.
    charges,
    /// Charges the item refills to. Without it, the catalog value or `charges` applies,
    /// whichever is higher.
    max_charges,
    /// Current price of the item, including increases.
    price,
    /// Counter the item itself keeps between fights, e.g. the stone-stacks of Whetstone.
    stacks,
    /// `1` for a ranged item, `0` for a melee item.
    ranged,
}

/// Snapshot of an equipped item instance.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ItemSnapshot {
    pub instance_id: u64,
    pub slug: String,
    pub slot_index: u16,
    /// 1-based: `1` is an item without stars.
    pub tier: u8,
    pub cooldown: f64,
    pub base_cooldown: f64,
    pub damage: f64,
    pub crit_percent: f64,
    pub position: Observed<(f64, f64)>,
    /// Direction the item faces. The default direction applies when it was not observed.
    pub rotation: Observed<Rotation>,
    /// Item types gained in addition to those in the catalog.
    pub granted_tags: Observed<Vec<String>>,
    pub stats: RecordedStats,
    /// Values without a field of their own, e.g. `projectile_speed`.
    pub extra_tags: Vec<NumericTag>,
}

impl ItemSnapshot {
    /// The stat `key`, or the extra tag of that name when it is not a field of
    /// [`RecordedStats`].
    pub fn stat(&self, key: &str) -> Observed<f64> {
        self.stats.get(key).unwrap_or_else(|| {
            let tag = self.extra_tags.iter().find(|tag| tag.key == key);
            Observed::from_option(tag.map(|tag| tag.value))
        })
    }

    /// Sets the stat `key`, or the extra tag of that name when it is not a field of
    /// [`RecordedStats`].
    pub fn set_stat(&mut self, key: &str, value: f64) {
        if let Some(stat) = self.stats.get_mut(key) {
            *stat = Observed::Observed(value);
            return;
        }
        self.extra_tags.retain(|tag| tag.key != key);
        self.extra_tags.push(NumericTag {
            key: key.to_owned(),
            value,
        });
    }

    /// Like [`Self::set_stat`] for several stats.
    pub fn with_stats<'a>(mut self, stats: impl IntoIterator<Item = (&'a str, f64)>) -> Self {
        for (key, value) in stats {
            self.set_stat(key, value);
        }
        self
    }
}

impl BinaryEncode for ItemSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u64(self.instance_id);
        writer.write_str(&self.slug)?;
        writer.write_u16(self.slot_index);
        writer.write_u8(self.tier);
        writer.write_f64(self.cooldown);
        writer.write_f64(self.base_cooldown);
        writer.write_f64(self.damage);
        writer.write_f64(self.crit_percent);
        self.position.encode(writer)?;
        self.rotation.encode(writer)?;
        self.granted_tags.encode(writer)?;
        self.stats.encode(writer)?;
        writer.write_vec(&self.extra_tags)?;
        Ok(())
    }
}

impl BinaryDecode for ItemSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            instance_id: reader.read_u64()?,
            slug: reader.read_str()?,
            slot_index: reader.read_u16()?,
            tier: reader.read_u8()?,
            cooldown: reader.read_f64()?,
            base_cooldown: reader.read_f64()?,
            damage: reader.read_f64()?,
            crit_percent: reader.read_f64()?,
            position: Observed::decode(reader)?,
            rotation: Observed::decode(reader)?,
            granted_tags: Observed::decode(reader)?,
            stats: RecordedStats::decode(reader)?,
            extra_tags: reader.read_vec()?,
        })
    }
}

/// Encounter option chosen during the run, e.g. the perk `perk4`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct EncounterChoice {
    /// Day of the choice.
    pub day: Observed<u16>,
    /// Catalog slug of the option.
    pub slug: String,
}

impl EncounterChoice {
    /// A choice made on an unknown day.
    pub fn new(slug: impl Into<String>) -> Self {
        Self {
            day: Observed::Unavailable,
            slug: slug.into(),
        }
    }
}

impl BinaryEncode for EncounterChoice {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        self.day.encode(writer)?;
        writer.write_str(&self.slug)
    }
}

impl BinaryDecode for EncounterChoice {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            day: Observed::decode(reader)?,
            slug: reader.read_str()?,
        })
    }
}

/// Snapshot of one side's board and vitals.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct BoardSnapshot {
    pub hp: f64,
    pub max_hp: f64,
    pub shield: f64,
    /// Level of the tower.
    pub level: Observed<u16>,
    /// Total damage of each Shock trigger this tower causes.
    pub shock_damage: Observed<f64>,
    pub slots: Vec<SlotSnapshot>,
    pub items: Vec<ItemSnapshot>,
    /// Encounter options chosen so far, perks included.
    pub encounters: Observed<Vec<EncounterChoice>>,
}

impl BoardSnapshot {
    /// Whether the encounter option or perk `slug` was chosen. `false` when the choices were not
    /// observed.
    pub fn has_encounter(&self, slug: &str) -> bool {
        self.choices()
            .iter()
            .any(|choice| choice.slug.trim().eq_ignore_ascii_case(slug))
    }

    /// Slugs of the chosen perks, e.g. `perk4`.
    pub fn perks(&self) -> impl Iterator<Item = &str> {
        self.choices()
            .iter()
            .map(|choice| choice.slug.as_str())
            .filter(|slug| {
                slug.strip_prefix("perk").is_some_and(|number| {
                    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
                })
            })
    }

    fn choices(&self) -> &[EncounterChoice] {
        match &self.encounters {
            Observed::Observed(choices) => choices,
            Observed::Unavailable => &[],
        }
    }
}

impl BinaryEncode for BoardSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_f64(self.hp);
        writer.write_f64(self.max_hp);
        writer.write_f64(self.shield);
        self.level.encode(writer)?;
        self.shock_damage.encode(writer)?;
        writer.write_vec(&self.slots)?;
        writer.write_vec(&self.items)?;
        self.encounters.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for BoardSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            hp: reader.read_f64()?,
            max_hp: reader.read_f64()?,
            shield: reader.read_f64()?,
            level: Observed::decode(reader)?,
            shock_damage: Observed::decode(reader)?,
            slots: reader.read_vec()?,
            items: reader.read_vec()?,
            encounters: Observed::decode(reader)?,
        })
    }
}

/// Validates a [`PrngSnapshot`] under `prefix`.
pub fn validate_prng(prefix: &str, prng: &PrngSnapshot, issues: &mut Vec<Issue>) {
    if let Observed::Observed(cursor) = prng.cursor
        && cursor >= 16
    {
        issues.push(Issue::new(
            format!("{prefix}.cursor"),
            format!("PRNG cursor must be < 16, found {cursor}"),
        ));
    }
}

/// Validates a [`BoardSnapshot`] under `prefix`.
pub fn validate_board(prefix: &str, board: &BoardSnapshot, issues: &mut Vec<Issue>) {
    validate_board_with_hp_rule(prefix, board, false, issues);
}

pub(crate) fn validate_board_with_hp_rule(
    prefix: &str,
    board: &BoardSnapshot,
    allow_zero: bool,
    issues: &mut Vec<Issue>,
) {
    check_finite(format!("{prefix}.hp"), board.hp, issues);
    check_finite(format!("{prefix}.max_hp"), board.max_hp, issues);
    check_finite(format!("{prefix}.shield"), board.shield, issues);

    for (name, value) in [("hp", board.hp), ("max_hp", board.max_hp)] {
        if value < 0.0 || (!allow_zero && value == 0.0) {
            let bound = if allow_zero { ">=" } else { ">" };
            issues.push(Issue::new(
                format!("{prefix}.{name}"),
                format!("{name} must be {bound} 0, found {value}"),
            ));
        }
    }
    if board.shield.is_finite() && board.shield < 0.0 {
        issues.push(Issue::new(
            format!("{prefix}.shield"),
            format!("shield must be >= 0, found {}", board.shield),
        ));
    }

    let shock_field = format!("{prefix}.shock_damage");
    check_observed_finite(&shock_field, board.shock_damage, issues);
    if let Observed::Observed(damage) = board.shock_damage
        && damage < 0.0
    {
        issues.push(Issue::new(
            shock_field,
            format!("shock_damage must be >= 0, found {damage}"),
        ));
    }

    let mut seen_slots = HashSet::new();
    for (idx, slot) in board.slots.iter().enumerate() {
        check_slot_index(format!("{prefix}.slots[{idx}].index"), slot.index, issues);
        if !seen_slots.insert(slot.index) {
            issues.push(Issue::new(
                format!("{prefix}.slots[{idx}].index"),
                format!("duplicate slot index {}", slot.index),
            ));
        }
        check_observed_finite(format!("{prefix}.slots[{idx}].stat"), slot.stat, issues);
        if let Observed::Observed((x, y)) = slot.position {
            check_finite(format!("{prefix}.slots[{idx}].position.x"), x, issues);
            check_finite(format!("{prefix}.slots[{idx}].position.y"), y, issues);
        }
    }

    for (idx, item) in board.items.iter().enumerate() {
        let item_prefix = format!("{prefix}.items[{idx}]");
        check_slot_index(format!("{item_prefix}.slot_index"), item.slot_index, issues);
        if item.slug.trim().is_empty() {
            issues.push(Issue::new(
                format!("{item_prefix}.slug"),
                "slug must not be empty",
            ));
        }
        if !(1..=4).contains(&item.tier) {
            issues.push(Issue::new(
                format!("{item_prefix}.tier"),
                format!("tier must be 1 to 4, found {}", item.tier),
            ));
        }
        check_finite(format!("{item_prefix}.cooldown"), item.cooldown, issues);
        check_finite(
            format!("{item_prefix}.base_cooldown"),
            item.base_cooldown,
            issues,
        );
        if item.cooldown < 0.0 {
            issues.push(Issue::new(
                format!("{item_prefix}.cooldown"),
                format!("cooldown must be >= 0, found {}", item.cooldown),
            ));
        }
        if item.base_cooldown.is_finite() && item.base_cooldown < 0.0 {
            issues.push(Issue::new(
                format!("{item_prefix}.base_cooldown"),
                format!("base_cooldown must be >= 0, found {}", item.base_cooldown),
            ));
        }
        check_finite(format!("{item_prefix}.damage"), item.damage, issues);
        check_finite(
            format!("{item_prefix}.crit_percent"),
            item.crit_percent,
            issues,
        );
        if let Observed::Observed((x, y)) = item.position {
            check_finite(format!("{item_prefix}.position.x"), x, issues);
            check_finite(format!("{item_prefix}.position.y"), y, issues);
        }
        for key in RecordedStats::KEYS {
            check_observed_finite(format!("{item_prefix}.stats.{key}"), item.stat(key), issues);
        }
        let mut seen_tags = HashSet::new();
        for (tag_idx, tag) in item.extra_tags.iter().enumerate() {
            let key = tag.key.as_str();
            // `ItemSnapshot::stat` would never read either of them.
            if RecordedStats::KEYS.contains(&key) || !seen_tags.insert(key) {
                issues.push(Issue::new(
                    format!("{item_prefix}.extra_tags[{tag_idx}].key"),
                    format!("'{key}' is a field of stats or a duplicate"),
                ));
            }
            check_finite(
                format!("{item_prefix}.extra_tags[{tag_idx}].value"),
                tag.value,
                issues,
            );
        }
    }
}
