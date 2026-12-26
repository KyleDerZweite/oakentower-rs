//! Names of items, slot bonuses, choices and Types in codes.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde::Deserialize;

/// The reviewed table of this game version. `scripts/validate.py` checks it against the catalog.
static NAMES: LazyLock<Names> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../data/build-code-names/names.json"))
        .expect("the name table is valid")
});

/// Every map leads from the name in a code to the catalog.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Names {
    items: HashMap<String, String>,
    /// Items that a choice turns into another item, although their name stays the same.
    items_after_choice: HashMap<String, HashMap<String, String>>,
    slots: HashMap<String, String>,
    choices: HashMap<String, String>,
    types: HashMap<String, String>,
    /// Names whose record is likely but was not confirmed.
    unconfirmed: HashSet<String>,
}

impl Names {
    pub(crate) fn get() -> &'static Self {
        &NAMES
    }

    pub(crate) fn item<'a>(
        &self,
        name: &str,
        mut choices: impl Iterator<Item = &'a String>,
    ) -> Option<&str> {
        let changed = choices.find_map(|choice| self.items_after_choice.get(choice)?.get(name));
        changed.or_else(|| self.items.get(name)).map(String::as_str)
    }

    pub(crate) fn slot(&self, name: &str) -> Option<&str> {
        self.slots.get(name).map(String::as_str)
    }

    pub(crate) fn choice(&self, name: &str) -> Option<&str> {
        self.choices.get(name).map(String::as_str)
    }

    pub(crate) fn granted_type(&self, name: &str) -> Option<&str> {
        self.types.get(name).map(String::as_str)
    }

    pub(crate) fn is_unconfirmed(&self, name: &str) -> bool {
        self.unconfirmed.contains(name)
    }

    /// The name of an item, whatever choices it needs.
    pub(crate) fn of_item(&self, slug: &str) -> Option<&str> {
        let changed = self.items_after_choice.values();
        find(&self.items, slug).or_else(|| changed.into_iter().find_map(|map| find(map, slug)))
    }

    pub(crate) fn of_slot(&self, slug: &str) -> Option<&str> {
        find(&self.slots, slug)
    }

    pub(crate) fn of_choice(&self, slug: &str) -> Option<&str> {
        find(&self.choices, slug)
    }

    pub(crate) fn of_type(&self, tag: &str) -> Option<&str> {
        find(&self.types, tag)
    }
}

fn find<'a>(map: &'a HashMap<String, String>, id: &str) -> Option<&'a str> {
    let mut entries = map.iter();
    entries.find_map(|(name, value)| value.eq_ignore_ascii_case(id).then_some(name.as_str()))
}
