//! Board input, validation and simulator coverage warnings.

use std::fmt;

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::{AbilitySupport, ability_support, slot_support};
use oakentower_model::{ItemStats, Rotation, SLOT_COUNT, SlotKind};
use oakentower_records::NumericTag;

use crate::optimizer::SearchConfig;

/// Slots on a tower.
pub(crate) const SLOTS: usize = SLOT_COUNT as usize;

/// An item with its current stats and position.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlacedItem {
    /// Caller-defined ID, unique on the board.
    pub id: u64,
    /// Catalog ID, e.g. `time_pendant`.
    pub slug: String,
    /// Star level `0..=3`.
    pub star: u8,
    /// Slot index `0..=5`, counted left to right, then top to bottom.
    pub slot: u8,
    /// Direction the item faces. `None` means the item's default direction.
    pub rotation: Option<Rotation>,
    /// Current stats, including everything the item gained during the run.
    ///
    /// A cooldown of `0` falls back to the catalog value.
    pub stats: ItemStats,
    /// Types gained in addition to those in the catalog.
    pub granted_types: Vec<String>,
    /// Values without a field in [`ItemStats`], by their key in a fight record, e.g. `price` and
    /// `stacks`.
    pub further_stats: Vec<NumericTag>,
}

impl PlacedItem {
    /// Creates an item with plain catalog stats. Returns `None` for an unknown item or star level.
    pub fn from_catalog(
        id: u64,
        slug: &str,
        star: u8,
        slot: u8,
        catalog: &TypedItemCatalog,
    ) -> Option<Self> {
        let stats = *catalog.get(slug)?.stats_for_star(star)?;
        Some(Self {
            id,
            slug: slug.to_owned(),
            star,
            slot,
            stats,
            ..Self::default()
        })
    }
}

/// A tower to optimize.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    /// Current day, used by slots that scale over the run.
    pub day: u16,
    pub slots: [SlotKind; SLOTS],
    /// Size of each slot bonus. `None` means the usual one of the day.
    pub slot_stats: [Option<f64>; SLOTS],
    /// Level of the tower, for Moon Knife.
    pub level: Option<u16>,
    /// Total damage of each Shock trigger. `None` means 20, or 25 with Electric from day 3 on.
    pub shock_damage: Option<f64>,
    /// Slugs of the packs in this run, for random Types.
    pub packs: Vec<String>,
    /// Up to six items.
    pub items: Vec<PlacedItem>,
    /// Catalog perk IDs, e.g. `perk4`.
    pub perks: Vec<String>,
}

/// Invalid optimizer input.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchError {
    TooManyItems(usize),
    SlotOutOfRange {
        id: u64,
        slot: u8,
    },
    SlotOccupied {
        slot: u8,
    },
    DuplicateId(u64),
    InvalidStar {
        id: u64,
        star: u8,
    },
    /// A stat is not finite, or is negative where that has no meaning.
    InvalidStat {
        id: u64,
        stat: &'static str,
    },
    /// A number of the tower is not finite or negative.
    InvalidBoard(&'static str),
    /// A config weight is not finite, or `finalists`, `seeds` or a seed count is zero.
    InvalidConfig(&'static str),
    /// The board has fewer layouts.
    UnknownLayout(usize),
    Simulation(String),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyItems(count) => write!(f, "{count} items on a tower with {SLOTS} slots"),
            Self::SlotOutOfRange { id, slot } => {
                write!(
                    f,
                    "item {id} is in slot {slot} (expected 0..={})",
                    SLOTS - 1
                )
            }
            Self::SlotOccupied { slot } => write!(f, "slot {slot} holds more than one item"),
            Self::DuplicateId(id) => write!(f, "item ID {id} is used more than once"),
            Self::InvalidStar { id, star } => {
                write!(f, "item {id} has star level {star} (expected 0..=3)")
            }
            Self::InvalidStat { id, stat } => write!(f, "item {id} has an invalid {stat} value"),
            Self::InvalidBoard(field) => write!(f, "the tower has an invalid {field}"),
            Self::InvalidConfig(field) => write!(f, "invalid search config: {field}"),
            Self::UnknownLayout(number) => write!(f, "there is no layout {number}"),
            Self::Simulation(message) => write!(f, "simulation failed: {message}"),
        }
    }
}

impl std::error::Error for SearchError {}

/// Something the score does not fully account for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// The item is missing from the catalog. Only its stats are simulated.
    UnknownItem { slug: String },
    /// The item's ability affects combat and is not simulated.
    UnmodelledItem { slug: String, star: u8 },
    /// The item's ability pays off outside the fight and is not scored.
    OutOfCombatItem { slug: String, star: u8 },
    /// The slot affects combat and is not simulated.
    UnmodelledSlot { slot: u8, kind: String },
    /// The slot changes its item between fights and is not scored.
    OutOfCombatSlot { slot: u8, kind: String },
    /// The perk ID is not in the known catalog range.
    UnknownPerk { perk: String },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownItem { slug } => {
                write!(
                    f,
                    "{slug}: not in the catalog, only its stats are simulated"
                )
            }
            Self::UnmodelledItem { slug, star } => {
                write!(f, "{slug} (star {star}): ability is not simulated")
            }
            Self::OutOfCombatItem { slug, star } => {
                write!(
                    f,
                    "{slug} (star {star}): ability works outside combat and is not scored"
                )
            }
            Self::UnmodelledSlot { slot, kind } => {
                write!(f, "slot {slot} ({kind}): effect is not simulated")
            }
            Self::OutOfCombatSlot { slot, kind } => {
                write!(
                    f,
                    "slot {slot} ({kind}): works between fights and is not scored"
                )
            }
            Self::UnknownPerk { perk } => write!(f, "{perk}: unknown perk, ignored"),
        }
    }
}

pub(crate) fn validate(board: &Board) -> Result<(), SearchError> {
    if board.items.len() > SLOTS {
        return Err(SearchError::TooManyItems(board.items.len()));
    }
    let mut taken = [false; SLOTS];
    for (index, item) in board.items.iter().enumerate() {
        let id = item.id;
        match taken.get_mut(usize::from(item.slot)) {
            None => {
                return Err(SearchError::SlotOutOfRange {
                    id,
                    slot: item.slot,
                });
            }
            Some(true) => return Err(SearchError::SlotOccupied { slot: item.slot }),
            Some(free) => *free = true,
        }
        if board.items[..index].iter().any(|other| other.id == id) {
            return Err(SearchError::DuplicateId(id));
        }
        if item.star > 3 {
            return Err(SearchError::InvalidStar {
                id,
                star: item.star,
            });
        }
        let s = &item.stats;
        let stats = [
            ("cooldown", s.cooldown),
            ("cost", s.cost),
            ("damage", s.damage),
            ("crit", s.crit),
            ("shield", s.shield),
            ("heal", s.heal),
            ("bleed", s.bleed),
            ("burn", s.burn),
            ("poison", s.poison),
            ("shock", s.shock),
            ("multicast", s.multicast),
            ("lifesteal", s.lifesteal),
            ("charges", s.charges.unwrap_or(0.0)),
        ];
        if let Some((stat, _)) = stats.into_iter().find(|(_, v)| !v.is_finite() || *v < 0.0) {
            return Err(SearchError::InvalidStat { id, stat });
        }
        let mut further = item.further_stats.iter();
        if further.any(|tag| !tag.value.is_finite() || tag.value < 0.0) {
            return Err(SearchError::InvalidStat {
                id,
                stat: "further_stats",
            });
        }
    }
    let bonuses = board.slot_stats.iter().chain([&board.shock_damage]);
    if bonuses.flatten().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(SearchError::InvalidBoard("slot_stats or shock_damage"));
    }
    Ok(())
}

pub(crate) fn warnings(
    board: &Board,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Vec<Warning> {
    let mut found = Vec::new();
    let mut push = |warning: Warning| {
        if !found.contains(&warning) {
            found.push(warning);
        }
    };

    for item in &board.items {
        let (slug, star) = (item.slug.clone(), item.star);
        let Some(def) = catalog.get(&slug) else {
            push(Warning::UnknownItem { slug });
            continue;
        };
        if def.abilities[usize::from(star)].is_none() {
            continue;
        }
        let known = match slug.as_str() {
            "midas_goblet" => item.further_stats.iter().any(|tag| tag.key == "price"),
            "moon_knife" => star >= 3 && board.level.is_some(),
            _ => false,
        };
        if known {
            continue;
        }
        match ability_support(&slug, star) {
            AbilitySupport::Modelled => {}
            AbilitySupport::OutOfCombat => push(Warning::OutOfCombatItem { slug, star }),
            AbilitySupport::Unmodelled => push(Warning::UnmodelledItem { slug, star }),
        }
    }

    for (slot, kind) in (0u8..).zip(&board.slots) {
        let name = kind.as_slug().to_owned();
        match slot_support(kind) {
            AbilitySupport::Modelled => {}
            AbilitySupport::Unmodelled => push(Warning::UnmodelledSlot { slot, kind: name }),
            AbilitySupport::OutOfCombat => push(Warning::OutOfCombatSlot { slot, kind: name }),
        }
    }

    for perk in &board.perks {
        let id = perk.trim().to_ascii_lowercase();
        let number = id.strip_prefix("perk").and_then(|n| n.parse::<u8>().ok());
        match number {
            Some(0..=31) => {}
            _ if config.is_rotation_perk(perk) => {}
            _ => push(Warning::UnknownPerk { perk: perk.clone() }),
        }
    }
    found
}
