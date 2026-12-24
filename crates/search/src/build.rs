//! Board input, validation and simulator coverage warnings.

use std::fmt;

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::{AbilitySupport, ability_support};
use oakentower_model::{ItemStats, Rotation, SLOT_COUNT, SlotKind};

use crate::optimizer::SearchConfig;

/// Slots on a tower.
pub(crate) const SLOTS: usize = SLOT_COUNT as usize;

/// An item with its current stats and position.
#[derive(Debug, Clone, PartialEq)]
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
        let stats = *catalog.item_def(slug)?.stats_for_star(star)?;
        Some(Self {
            id,
            slug: slug.to_owned(),
            star,
            slot,
            rotation: None,
            stats,
        })
    }
}

/// A tower to optimize.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    /// Current day, used by slots that scale over the run.
    pub day: u16,
    pub slots: [SlotKind; SLOTS],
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
    /// A config weight is not finite, or `finalists`, `seeds` or a seed count is zero.
    InvalidConfig(&'static str),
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
            Self::InvalidConfig(field) => write!(f, "invalid search config: {field}"),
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
    /// The perk affects combat and is not simulated.
    UnmodelledPerk { perk: String },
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
            Self::UnmodelledPerk { perk } => write!(f, "{perk}: combat effect is not simulated"),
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
        let Some(def) = catalog.item_def(&slug) else {
            push(Warning::UnknownItem { slug });
            continue;
        };
        if def.abilities[usize::from(star)].is_none() {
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
        match kind {
            SlotKind::Frog | SlotKind::Lifesteal | SlotKind::Vitality | SlotKind::Unknown(_) => {
                push(Warning::UnmodelledSlot { slot, kind: name });
            }
            SlotKind::Hex
            | SlotKind::Midas
            | SlotKind::Pandora
            | SlotKind::Time
            | SlotKind::Wild => push(Warning::OutOfCombatSlot { slot, kind: name }),
            _ => {}
        }
    }

    for perk in &board.perks {
        let id = perk.trim().to_ascii_lowercase();
        let number = id.strip_prefix("perk").and_then(|n| n.parse::<u8>().ok());
        match number {
            // Healing Crits, Shield Crits and bonus Shock damage.
            Some(4 | 6 | 12) => push(Warning::UnmodelledPerk { perk: perk.clone() }),
            Some(0..=31) => {}
            _ if config.is_rotation_perk(perk) => {}
            _ => push(Warning::UnknownPerk { perk: perk.clone() }),
        }
    }
    found
}
