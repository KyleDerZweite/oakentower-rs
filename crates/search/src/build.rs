//! Board input, validation and simulator coverage warnings.

use std::fmt;

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::{AbilitySupport, NeededInput, ability_support, slot_support};
use oakentower_model::{ItemStats, Rotation, SLOT_COUNT, SlotKind};
use oakentower_records::{
    BoardSnapshot, InitialState, ItemSnapshot, NumericTag, Observed, RecordedStats, validate_board,
};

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
    /// Lasting cooldown, if the fight starts with a different one. `None` means `stats.cooldown`.
    pub base_cooldown: Option<f64>,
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

    /// Takes an item over from a fight record, with every value the simulator reads except its
    /// position. A stat that was not observed has its catalog value.
    pub fn from_snapshot(item: &ItemSnapshot, catalog: &TypedItemCatalog) -> Self {
        let star = item.tier.saturating_sub(1);
        let def = catalog.get(&item.slug);
        let base = def.and_then(|def| def.stats_for_star(star));
        let base = base.copied().unwrap_or_default();
        let known = &item.stats;
        let own = [
            "shield",
            "heal",
            "bleed",
            "burn",
            "poison",
            "shock",
            "multicast",
            "lifesteal",
            "charges",
        ];
        let further = RecordedStats::KEYS.iter().filter(|key| !own.contains(key));
        let further = further.filter_map(|&key| {
            Some(NumericTag {
                key: key.to_owned(),
                value: item.stat(key).into_option()?,
            })
        });
        Self {
            id: item.instance_id,
            slug: item.slug.clone(),
            star,
            slot: u8::try_from(item.slot_index).unwrap_or(u8::MAX),
            rotation: item.rotation.into_option(),
            stats: ItemStats {
                cooldown: item.cooldown,
                damage: item.damage,
                crit: item.crit_percent,
                shield: known.shield.unwrap_or(base.shield),
                heal: known.heal.unwrap_or(base.heal),
                bleed: known.bleed.unwrap_or(base.bleed),
                burn: known.burn.unwrap_or(base.burn),
                poison: known.poison.unwrap_or(base.poison),
                shock: known.shock.unwrap_or(base.shock),
                multicast: known.multicast.unwrap_or(base.multicast),
                lifesteal: known.lifesteal.unwrap_or(base.lifesteal),
                cost: base.cost,
                charges: known
                    .charges
                    .into_option()
                    .or(known.max_charges.into_option())
                    .or(base.charges),
            },
            base_cooldown: Some(item.base_cooldown),
            granted_types: item.granted_tags.clone().unwrap_or(Vec::new()),
            further_stats: further.chain(item.extra_tags.iter().cloned()).collect(),
        }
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
    /// Required against a rival. Ignored without one, like the next two fields.
    pub max_hp: Option<f64>,
    /// HP at the start. `None` means full HP.
    pub hp: Option<f64>,
    /// Shield at the start.
    pub start_shield: f64,
}

impl Board {
    /// Takes over the player's tower from the start of a fight, the input of
    /// [`simulate_seeds`](oakentower_combat::simulate_seeds). For the same fights, set
    /// [`SearchConfig::rival`] to `initial.opponent`, [`SearchConfig::speed`] to
    /// `initial.speedup` and [`SearchConfig::fps`] to `initial.room_speed`.
    pub fn from_initial(initial: &InitialState, catalog: &TypedItemCatalog) -> Self {
        let tower = &initial.player;
        let items = tower.items.iter();
        let choices = tower.encounters.as_ref().into_option();
        let mut board = Self {
            day: initial.day.unwrap_or(1),
            level: tower.level.into_option(),
            shock_damage: tower.shock_damage.into_option(),
            packs: initial.packs.clone().unwrap_or(Vec::new()),
            items: items
                .map(|item| PlacedItem::from_snapshot(item, catalog))
                .collect(),
            perks: choices
                .into_iter()
                .flatten()
                .map(|choice| choice.slug.clone())
                .collect(),
            max_hp: Some(tower.max_hp),
            hp: Some(tower.hp),
            start_shield: tower.shield,
            ..Self::default()
        };
        for slot in &tower.slots {
            let index = usize::from(slot.index);
            if let (Some(kind), Observed::Observed(name)) =
                (board.slots.get_mut(index), &slot.slot_kind)
            {
                *kind = SlotKind::parse(name);
                board.slot_stats[index] = slot.stat.into_option();
            }
        }
        board
    }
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
    /// A number of the tower is not finite or negative, or `max_hp` is missing against a rival.
    InvalidBoard(&'static str),
    /// What is wrong with the rival's tower.
    InvalidRival(String),
    /// A config weight is not finite, `finalists` or `seeds` is zero, `speed` is not 1 or 2, or
    /// `fps` is not 60, 90 or 120.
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
            Self::InvalidRival(problem) => write!(f, "invalid rival: {problem}"),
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
    /// The same about the tower of the rival.
    Rival(Box<Warning>),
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
            Self::Rival(warning) => write!(f, "rival: {warning}"),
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
            ("base_cooldown", item.base_cooldown.unwrap_or(0.0)),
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
    for (field, hp) in [("max_hp", board.max_hp), ("hp", board.hp)] {
        if hp.is_some_and(|hp| !hp.is_finite() || hp <= 0.0) {
            return Err(SearchError::InvalidBoard(field));
        }
    }
    if !board.start_shield.is_finite() || board.start_shield < 0.0 {
        return Err(SearchError::InvalidBoard("start_shield"));
    }
    Ok(())
}

/// Checks the rival of a valid `board`.
pub(crate) fn validate_rival(board: &Board, rival: &BoardSnapshot) -> Result<(), SearchError> {
    if board.max_hp.is_none() {
        return Err(SearchError::InvalidBoard("max_hp"));
    }
    let mut issues = Vec::new();
    validate_board("rival", rival, &mut issues);
    if let Some(issue) = issues.first() {
        return Err(SearchError::InvalidRival(issue.to_string()));
    }
    // The simulator looks items up by ID on both towers together.
    let ids = rival.items.iter().map(|item| item.instance_id);
    for id in ids {
        if board.items.iter().any(|item| item.id == id) {
            return Err(SearchError::DuplicateId(id));
        }
    }
    Ok(())
}

/// Collects warnings without repeats.
fn push(found: &mut Vec<Warning>, warning: Warning) {
    if !found.contains(&warning) {
        found.push(warning);
    }
}

pub(crate) fn warnings(
    board: &Board,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Vec<Warning> {
    let mut found = Vec::new();
    let level_known = board.level.is_some();
    for item in &board.items {
        let has_price = item.further_stats.iter().any(|tag| tag.key == "price");
        let warning = item_warning(&item.slug, item.star, has_price, level_known, catalog);
        warning.into_iter().for_each(|w| push(&mut found, w));
    }
    for (slot, kind) in (0u8..).zip(&board.slots) {
        let warning = slot_warning(slot, kind);
        warning.into_iter().for_each(|w| push(&mut found, w));
    }

    for perk in &board.perks {
        let id = perk.trim().to_ascii_lowercase();
        let number = id.strip_prefix("perk").and_then(|n| n.parse::<u8>().ok());
        match number {
            Some(0..=31) => {}
            _ if config.is_rotation_perk(perk) => {}
            _ => push(&mut found, Warning::UnknownPerk { perk: perk.clone() }),
        }
    }

    let Some(rival) = &config.rival else {
        return found;
    };
    let items = rival.items.iter().filter_map(|item| {
        let has_price = item.stats.price.into_option().is_some();
        let star = item.tier.saturating_sub(1);
        // In the game, Moon Knife reads the player's level on both towers.
        item_warning(&item.slug, star, has_price, level_known, catalog)
    });
    let slots = rival.slots.iter().filter_map(|slot| {
        let kind = slot.slot_kind.as_ref().into_option()?;
        slot_warning(slot.index as u8, &SlotKind::parse(kind))
    });
    for warning in items.chain(slots) {
        push(&mut found, Warning::Rival(Box::new(warning)));
    }
    found
}

fn item_warning(
    slug: &str,
    star: u8,
    has_price: bool,
    level_known: bool,
    catalog: &TypedItemCatalog,
) -> Option<Warning> {
    let name = slug.to_owned();
    let Some(def) = catalog.get(slug) else {
        return Some(Warning::UnknownItem { slug: name });
    };
    let known = |input| match input {
        NeededInput::Price => has_price,
        NeededInput::Level => level_known,
        // The search API takes only `TypedItemCatalog`, not shop pools for Wild Magic.
        NeededInput::Pools => false,
    };
    match ability_support(def, star, known) {
        AbilitySupport::NoAbility | AbilitySupport::Modelled => None,
        AbilitySupport::OutOfCombat => Some(Warning::OutOfCombatItem { slug: name, star }),
        AbilitySupport::Unmodelled => Some(Warning::UnmodelledItem { slug: name, star }),
    }
}

fn slot_warning(slot: u8, kind: &SlotKind) -> Option<Warning> {
    let name = kind.as_slug().to_owned();
    match slot_support(kind) {
        AbilitySupport::NoAbility | AbilitySupport::Modelled => None,
        AbilitySupport::Unmodelled => Some(Warning::UnmodelledSlot { slot, kind: name }),
        AbilitySupport::OutOfCombat => Some(Warning::OutOfCombatSlot { slot, kind: name }),
    }
}
