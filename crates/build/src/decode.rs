use std::collections::BTreeMap;

use oakentower_model::{SLOT_COUNT, SlotKind};
use serde_json::{Map, Value};

use crate::build::{Build, BuildItem, BuildStats, RunStats};
use crate::error::{DecodeError, Warning};
use crate::names::Names;
use crate::text;

/// Fields of the player's profile and the date of the copy. They are dropped.
const PROFILE_FIELDS: [&str; 9] = [
    "name",
    "avatar",
    "title",
    "towerskin",
    "rank",
    "rating",
    "day",
    "month",
    "year",
];
const RUN_FIELDS: [&str; 7] = [
    "maxhp", "level", "shockdmg", "luck", "lives", "trophies", "miriel",
];
const ITEM_FIELDS: [&str; 4] = ["item", "slot", "triple", "rotation"];

/// `type1` to `type11` hold the Types an item gained.
pub(crate) const MAX_GRANTED_TYPES: usize = 11;

/// The option of King Midas that leads to a blessing.
const BLESSING_OPTION: &str = "kingmidas2";

/// A build and what could not be carried over.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub build: Build,
    pub warnings: Vec<Warning>,
}

/// Reads a build code. Whitespace inside the code is ignored.
pub fn decode(code: &str) -> Result<Decoded, DecodeError> {
    let (fields, checksum_matches) = text::read(code)?;
    let mut warnings = Vec::new();
    if !checksum_matches {
        warnings.push(Warning::WrongChecksum);
    }

    let mut records = BTreeMap::new();
    let mut sections = BTreeMap::new();
    for (key, value) in &fields {
        if let Ok(number) = key.parse::<i64>() {
            let slot = slot_index(number).ok_or_else(|| unsupported(key))?;
            records.insert(slot, Section::new(key, value)?);
        } else if ["stats", "encounters", "slotBuffs"].contains(&key.as_str()) {
            sections.insert(key.as_str(), Section::new(key, value)?);
        } else {
            warnings.push(Warning::UnknownField { field: key.clone() });
        }
    }
    let mut section = |name: &str| {
        sections.remove(name).unwrap_or_else(|| {
            warnings.push(missing(name));
            Section::empty(name)
        })
    };
    let (stats, encounters, slot_buffs) = (
        section("stats"),
        section("encounters"),
        section("slotBuffs"),
    );

    let choices = read_choices(&encounters, &mut warnings)?;
    let slots = read_slots(&slot_buffs, &mut warnings)?;
    let mut items = BTreeMap::new();
    for (slot, record) in records {
        items.insert(slot, read_item(slot, &record, &choices, &mut warnings)?);
    }

    for key in stats.fields.keys() {
        if !PROFILE_FIELDS.contains(&key.as_str()) && !RUN_FIELDS.contains(&key.as_str()) {
            let field = stats.path(key);
            warnings.push(Warning::UnknownField { field });
        }
    }
    let max_hp = stats.required("maxhp", Section::number)?;
    if max_hp <= 0.0 {
        return Err(unsupported(&stats.path("maxhp")));
    }
    let build = Build {
        max_hp,
        level: stats.optional("level", Section::whole, &mut warnings)?,
        shock_damage: stats.optional("shockdmg", Section::positive, &mut warnings)?,
        run: RunStats {
            luck: stats.optional("luck", Section::number, &mut warnings)?,
            lives: stats.optional("lives", Section::whole, &mut warnings)?,
            trophies: stats.optional("trophies", Section::whole, &mut warnings)?,
            revived: stats
                .optional("miriel", Section::whole, &mut warnings)?
                .map(|flag| flag != 0),
        },
        items,
        slots,
        choices,
    };
    Ok(Decoded { build, warnings })
}

fn read_choices(
    encounters: &Section,
    warnings: &mut Vec<Warning>,
) -> Result<BTreeMap<u16, String>, DecodeError> {
    let mut choices = BTreeMap::new();
    for key in encounters.fields.keys() {
        let day = key.parse().ok().filter(|day| *day > 0);
        let day: u16 = day.ok_or_else(|| unsupported(&encounters.path(key)))?;
        let name = encounters.required(key, Section::text)?;
        match Names::get().choice(name) {
            Some(slug) => {
                encounters.check_name(key, name, warnings);
                choices.insert(day, slug.to_owned());
            }
            None => warnings.push(encounters.unknown_name(key, name)),
        }
    }
    Ok(choices)
}

fn read_slots(
    slot_buffs: &Section,
    warnings: &mut Vec<Warning>,
) -> Result<[SlotKind; SLOT_COUNT as usize], DecodeError> {
    let mut slots = std::array::from_fn(|_| SlotKind::Normal);
    for key in slot_buffs.fields.keys() {
        let number = key.strip_prefix("slot").and_then(|n| n.parse().ok());
        let slot = number.and_then(slot_index);
        let slot = slot.ok_or_else(|| unsupported(&slot_buffs.path(key)))?;
        let name = slot_buffs.required(key, Section::text)?;
        match Names::get().slot(name) {
            Some(slug) => {
                let kind = SlotKind::parse(slug);
                if matches!(kind, SlotKind::Damage | SlotKind::Shield) {
                    warnings.push(Warning::UnknownSlotAge { slot: slot + 1 });
                }
                slots[usize::from(slot)] = kind;
            }
            None => warnings.push(slot_buffs.unknown_name(key, name)),
        }
    }
    Ok(slots)
}

fn read_item(
    slot: u16,
    record: &Section,
    choices: &BTreeMap<u16, String>,
    warnings: &mut Vec<Warning>,
) -> Result<BuildItem, DecodeError> {
    let number = slot + 1;
    let name = record.required("item", Section::text)?;
    let slug =
        Names::get()
            .item(name, choices.values())
            .ok_or_else(|| DecodeError::UnknownItem {
                slot: number,
                name: name.to_owned(),
            })?;
    record.check_name("item", name, warnings);
    if slug == "goblet" && choices.values().any(|choice| choice == BLESSING_OPTION) {
        warnings.push(Warning::UnclearGoblet { slot: number });
    }
    if slug == "whetstone" {
        warnings.push(Warning::MissingCounter { slot: number });
    }

    let inner_slot: Option<u16> = record.optional("slot", Section::whole, warnings)?;
    if inner_slot.is_some_and(|inner| inner != number) {
        return Err(unsupported(&record.path("slot")));
    }
    let up_to_three = |field: &str, value: Option<u16>| match value {
        Some(value @ 0..=3) => Ok(Some(value as u8)),
        Some(_) => Err(unsupported(&record.path(field))),
        None => Ok(None),
    };
    let star = up_to_three("triple", Some(record.required("triple", Section::whole)?))?;
    let turns = record.optional("rotation", Section::whole, warnings)?;
    let quarter_turns = up_to_three("rotation", turns)?;
    let stats = BuildStats::try_from_fn(|key| match key {
        "cooldown" => record.optional(key, Section::positive, warnings),
        _ => record.optional(key, Section::number, warnings),
    })?;

    let mut granted = BTreeMap::new();
    for key in record.fields.keys() {
        let position = key.strip_prefix("type").and_then(|n| n.parse().ok());
        if let Some(position) = position.filter(|n| (1..=MAX_GRANTED_TYPES).contains(n)) {
            let name = record.required(key, Section::text)?;
            match Names::get().granted_type(name) {
                Some(tag) => {
                    granted.insert(position, tag.to_owned());
                }
                None => warnings.push(record.unknown_name(key, name)),
            }
        } else if !ITEM_FIELDS.contains(&key.as_str()) && !BuildStats::KEYS.contains(&key.as_str())
        {
            let field = record.path(key);
            warnings.push(Warning::UnknownField { field });
        }
    }
    Ok(BuildItem {
        slug: slug.to_owned(),
        star: star.unwrap_or_default(),
        quarter_turns,
        stats,
        granted_types: granted.into_values().collect(),
    })
}

/// Codes count slots from 1.
fn slot_index(number: i64) -> Option<u16> {
    let slot = u16::try_from(number).ok()?.checked_sub(1)?;
    (slot < SLOT_COUNT).then_some(slot)
}

fn unsupported(field: &str) -> DecodeError {
    DecodeError::UnsupportedValue {
        field: field.to_owned(),
    }
}

fn missing(field: &str) -> Warning {
    Warning::MissingField {
        field: field.to_owned(),
    }
}

/// An object of a code. The game stores each of them as text inside the outer JSON.
struct Section {
    name: String,
    fields: Map<String, Value>,
}

impl Section {
    fn new(name: &str, value: &Value) -> Result<Self, DecodeError> {
        let fields = match value {
            Value::Object(fields) => Some(fields.clone()),
            Value::String(text) => serde_json::from_str(text).ok(),
            _ => None,
        };
        Ok(Self {
            name: name.to_owned(),
            fields: fields.ok_or_else(|| unsupported(name))?,
        })
    }

    fn empty(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            fields: Map::new(),
        }
    }

    fn path(&self, key: &str) -> String {
        format!("{}.{key}", self.name)
    }

    fn check_name(&self, key: &str, name: &str, warnings: &mut Vec<Warning>) {
        if Names::get().is_unconfirmed(name) {
            warnings.push(Warning::UnconfirmedName {
                field: self.path(key),
                name: name.to_owned(),
            });
        }
    }

    fn unknown_name(&self, key: &str, name: &str) -> Warning {
        Warning::UnknownName {
            field: self.path(key),
            name: name.to_owned(),
        }
    }

    /// `read` gives `None` for a value that the field cannot have.
    fn required<'a, T>(
        &'a self,
        key: &str,
        read: impl Fn(&'a Value) -> Option<T>,
    ) -> Result<T, DecodeError> {
        let value = self.fields.get(key);
        let value = value.ok_or_else(|| DecodeError::MissingField {
            field: self.path(key),
        })?;
        read(value).ok_or_else(|| unsupported(&self.path(key)))
    }

    /// Warns when the field is missing.
    fn optional<'a, T>(
        &'a self,
        key: &str,
        read: impl Fn(&'a Value) -> Option<T>,
        warnings: &mut Vec<Warning>,
    ) -> Result<Option<T>, DecodeError> {
        if self.fields.contains_key(key) {
            return self.required(key, read).map(Some);
        }
        warnings.push(missing(&self.path(key)));
        Ok(None)
    }

    fn text(value: &Value) -> Option<&str> {
        value.as_str()
    }

    /// The game writes numbers as text.
    fn number(value: &Value) -> Option<f64> {
        let number = match value {
            Value::String(text) => text.trim().parse().ok(),
            _ => value.as_f64(),
        };
        number.filter(|number: &f64| number.is_finite())
    }

    fn positive(value: &Value) -> Option<f64> {
        Self::number(value).filter(|number| *number >= 0.0)
    }

    fn whole(value: &Value) -> Option<u16> {
        let number = Self::number(value)?;
        let whole = number.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(&number);
        whole.then_some(number as u16)
    }
}
