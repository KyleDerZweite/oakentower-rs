use oakentower_model::{SLOT_COUNT, SlotKind};
use serde::Serializer;

use crate::build::{Build, BuildItem};
use crate::decode::MAX_GRANTED_TYPES;
use crate::error::ExportError;
use crate::names::Names;
use crate::text;

/// The day a code was made. The game stores it in every code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

/// Profile values that stand for no real player.
const NEUTRAL_PROFILE: [(&str, &str); 6] = [
    ("name", "Build"),
    ("avatar", "1"),
    ("title", "1"),
    ("towerskin", "1"),
    ("rank", "0"),
    ("rating", "0"),
];

// The order in which the game writes the fields.
const ORDER: [&str; 9] = [
    "1",
    "5",
    "stats",
    "3",
    "encounters",
    "4",
    "slotBuffs",
    "6",
    "2",
];
const STATS_ORDER: [&str; 16] = [
    "maxhp",
    "rank",
    "luck",
    "day",
    "towerskin",
    "title",
    "trophies",
    "shockdmg",
    "lives",
    "year",
    "miriel",
    "avatar",
    "rating",
    "level",
    "name",
    "month",
];
const CHOICES_ORDER: [&str; 7] = ["1", "3", "9", "11", "4", "6", "8"];
const SLOTS_ORDER: [&str; 6] = ["slot4", "slot2", "slot6", "slot5", "slot1", "slot3"];
// No copied code has more than five gained types. `encode` writes further ones at the end.
const ITEM_ORDER: [&str; 22] = [
    "rotation",
    "shield",
    "bleed",
    "cooldown",
    "price",
    "heal",
    "type3",
    "type5",
    "type1",
    "triple",
    "damage",
    "slot",
    "poison",
    "shock",
    "multicast",
    "type2",
    "lifesteal",
    "item",
    "charges",
    "crit",
    "burn",
    "type4",
];

/// Writes `build` as a code with a neutral profile. Values that are `None` are left out.
///
/// Numbers keep two decimals, as in the game. The game accepts codes in this format that were
/// generated from recorded boards. Codes from this function were not tried in the game.
pub fn encode(build: &Build, date: CodeDate) -> Result<String, ExportError> {
    let mut stats = Fields::new("stats");
    for (key, value) in NEUTRAL_PROFILE {
        stats.text(key, value);
    }
    stats.number("year", Some(f64::from(date.year)))?;
    stats.number("month", Some(f64::from(date.month)))?;
    stats.number("day", Some(f64::from(date.day)))?;
    if build.max_hp <= 0.0 {
        return Err(invalid("stats.maxhp"));
    }
    stats.number("maxhp", Some(build.max_hp))?;
    stats.number("level", build.level.map(f64::from))?;
    if build.shock_damage.is_some_and(|damage| damage < 0.0) {
        return Err(invalid("stats.shockdmg"));
    }
    stats.number("shockdmg", build.shock_damage)?;
    stats.number("luck", build.run.luck)?;
    stats.number("lives", build.run.lives.map(f64::from))?;
    stats.number("trophies", build.run.trophies.map(f64::from))?;
    stats.number("miriel", build.run.revived.map(f64::from))?;

    let names = Names::get();
    let mut encounters = Fields::new("encounters");
    for (day, slug) in &build.choices {
        if *day == 0 {
            return Err(invalid("encounters.0"));
        }
        encounters.text(&day.to_string(), named(names.of_choice(slug), slug)?);
    }
    let mut slot_buffs = Fields::new("slotBuffs");
    for (number, kind) in (1..).zip(&build.slots) {
        if *kind != SlotKind::Normal {
            let slug = kind.as_slug();
            slot_buffs.text(&format!("slot{number}"), named(names.of_slot(slug), slug)?);
        }
    }

    let mut code = Fields::new("");
    for (slot, item) in &build.items {
        let number = slot + 1;
        if *slot >= SLOT_COUNT {
            return Err(invalid(&number.to_string()));
        }
        let record = item_fields(number, item, build)?;
        code.text(&number.to_string(), &record.into_json(&ITEM_ORDER));
    }
    code.text("stats", &stats.into_json(&STATS_ORDER));
    code.text("encounters", &encounters.into_json(&CHOICES_ORDER));
    code.text("slotBuffs", &slot_buffs.into_json(&SLOTS_ORDER));
    Ok(text::write(&code.into_json(&ORDER)))
}

fn item_fields(number: u16, item: &BuildItem, build: &Build) -> Result<Fields, ExportError> {
    let names = Names::get();
    let mut record = Fields::new(&number.to_string());
    let name = named(names.of_item(&item.slug), &item.slug)?;
    let read_back = names.item(name, build.choices.values());
    if read_back != Some(item.slug.as_str()) {
        return Err(match item.slug.as_str() {
            "midas_goblet" => ExportError::MissingBlessing,
            // The blessing turned every Goblet into a Midas' Goblet.
            _ => invalid(&record.path("item")),
        });
    }
    record.text("item", name);
    record.number("slot", Some(f64::from(number)))?;
    for (key, value) in [
        ("triple", Some(item.star)),
        ("rotation", item.quarter_turns),
    ] {
        if value.is_some_and(|value| value > 3) {
            return Err(invalid(&record.path(key)));
        }
        record.number(key, value.map(f64::from))?;
    }
    if item.stats.cooldown.is_some_and(|cooldown| cooldown < 0.0) {
        return Err(invalid(&record.path("cooldown")));
    }
    for (key, value) in item.stats.entries() {
        record.number(key, value)?;
    }
    if item.granted_types.len() > MAX_GRANTED_TYPES {
        return Err(invalid(
            &record.path(&format!("type{}", MAX_GRANTED_TYPES + 1)),
        ));
    }
    for (position, tag) in (1..).zip(&item.granted_types) {
        record.text(&format!("type{position}"), named(names.of_type(tag), tag)?);
    }
    Ok(record)
}

fn named<'a>(name: Option<&'a str>, slug: &str) -> Result<&'a str, ExportError> {
    name.ok_or_else(|| ExportError::NoName {
        slug: slug.to_owned(),
    })
}

fn invalid(field: &str) -> ExportError {
    ExportError::InvalidValue {
        field: field.to_owned(),
    }
}

/// An object of a code. All values are text.
struct Fields {
    name: String,
    fields: Vec<(String, String)>,
}

impl Fields {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            fields: Vec::new(),
        }
    }

    fn path(&self, key: &str) -> String {
        format!("{}.{key}", self.name)
    }

    fn text(&mut self, key: &str, value: &str) {
        self.fields.push((key.to_owned(), value.to_owned()));
    }

    fn number(&mut self, key: &str, value: Option<f64>) -> Result<(), ExportError> {
        let Some(value) = value else {
            return Ok(());
        };
        if !value.is_finite() {
            return Err(invalid(&self.path(key)));
        }
        let text = format!("{value:.2}");
        self.text(key, text.strip_suffix(".00").unwrap_or(&text));
        Ok(())
    }

    /// The fields in the order of `keys`, then the others.
    fn into_json(mut self, keys: &[&str]) -> String {
        self.fields.sort_by_key(|(key, _)| {
            let place = keys.iter().position(|other| other == key);
            place.unwrap_or(keys.len())
        });
        let fields = self.fields.iter().map(|(key, value)| (key, value));
        let mut json = Vec::new();
        serde_json::Serializer::new(&mut json)
            .collect_map(fields)
            .expect("text always has a JSON form");
        String::from_utf8(json).expect("JSON is UTF-8")
    }
}
