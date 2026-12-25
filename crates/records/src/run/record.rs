//! OakenTower Run Record (`.otrr`) data types and binary section layout.

use std::fmt;

use oakentower_model::Rotation;

use crate::board::{BoardSnapshot, EncounterChoice, NumericTag, PrngSnapshot};
use crate::check::Issue;
use crate::fight::{FightRecord, FinalState, diff_outcome};
use crate::observed::Observed;
use crate::provenance::BuildHeader;
use crate::run::codec::{record_enum, record_struct};
use crate::run::validate::validate_run;
use crate::wire::{CHECKSUM_LEN, Record, SectionReader, SectionWriter, WireError, encode};

/// Four-byte file magic identifying an OakenTower Run Record (`.otrr`).
pub const OTRR_MAGIC: [u8; 4] = *b"OTRR";

/// Current binary `.otrr` format version.
pub const OTRR_FORMAT_VERSION: u16 = 1;

/// Section tags inside an `.otrr` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RunSection {
    Header = 0x01,
    Start = 0x02,
    Days = 0x03,
    Outcome = 0x04,
}

impl RunSection {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, WireError> {
        match tag {
            0x01 => Ok(Self::Header),
            0x02 => Ok(Self::Start),
            0x03 => Ok(Self::Days),
            0x04 => Ok(Self::Outcome),
            other => Err(WireError::InvalidSectionTag(other)),
        }
    }
}

impl fmt::Display for RunSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Economy and progression counters at one moment of the run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProgressSnapshot {
    pub gold: Observed<f64>,
    /// XP gathered towards the next level.
    pub xp: Observed<f64>,
    /// Level of the tower.
    pub level: Observed<u16>,
    pub lives: Observed<u16>,
    pub trophies: Observed<u16>,
    /// Chance of a lucky reroll in percent.
    pub luck: Observed<f64>,
    /// Gold cost of the next reroll that is neither free nor cheaper.
    pub reroll_cost: Observed<f64>,
    pub free_rerolls: Observed<u32>,
    pub cheap_rerolls: Observed<u32>,
    /// Guaranteed lucky rerolls that are left.
    pub lucky_rerolls: Observed<u32>,
}

record_struct!(ProgressSnapshot {
    gold,
    xp,
    level,
    lives,
    trophies,
    luck,
    reroll_cost,
    free_rerolls,
    cheap_rerolls,
    lucky_rerolls,
});

/// Catalog collection that the slug of a [`RunItem`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RunItemKind {
    #[default]
    Item,
    Potion,
    Candy,
    Chest,
    Present,
    Slot,
}

record_enum!(RunItemKind {
    0 => Item {},
    1 => Potion {},
    2 => Candy {},
    3 => Chest {},
    4 => Present {},
    5 => Slot {},
});

/// Anything a player can be offered, own or use outside of a fight.
///
/// Items on the tower are stored as [`ItemSnapshot`](crate::ItemSnapshot) in a [`BoardSnapshot`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunItem {
    pub kind: RunItemKind,
    pub slug: String,
    /// Matches the `instance_id` of the same item on the board.
    pub instance_id: Observed<u64>,
    /// 1-based: `1` is an item without stars.
    pub tier: Observed<u8>,
    pub rotation: Observed<Rotation>,
    /// Item types gained in addition to those in the catalog.
    pub granted_tags: Observed<Vec<String>>,
    /// Stats that differ from the catalog, under the keys of
    /// [`ItemSnapshot`](crate::ItemSnapshot), e.g. `damage`.
    pub stats: Observed<Vec<NumericTag>>,
}

impl RunItem {
    /// An item of which only the collection and slug are known.
    pub fn new(kind: RunItemKind, slug: impl Into<String>) -> Self {
        Self {
            kind,
            slug: slug.into(),
            ..Self::default()
        }
    }
}

record_struct!(RunItem {
    kind,
    slug,
    instance_id,
    tier,
    rotation,
    granted_tags,
    stats,
});

/// Place of an owned item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemLocation {
    /// Slot of the player's tower, 0 (top left) to 5 (bottom right).
    Board {
        slot: u16,
    },
    Inventory {
        index: Observed<u16>,
    },
}

record_enum!(ItemLocation {
    0 => Board { slot },
    1 => Inventory { index },
});

/// Owned item that is not on the tower.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InventoryItem {
    pub index: Observed<u16>,
    pub item: RunItem,
}

record_struct!(InventoryItem { index, item });

/// Everything the player has at one moment of the run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunState {
    pub progress: ProgressSnapshot,
    pub board: Observed<BoardSnapshot>,
    pub inventory: Observed<Vec<InventoryItem>>,
}

record_struct!(RunState {
    progress,
    board,
    inventory,
});

/// State in which the recording starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunStart {
    /// Game mode, e.g. `solo`.
    pub mode: Observed<String>,
    /// Slugs of the item packs in this run, e.g. `fairy`.
    pub packs: Observed<Vec<String>>,
    /// Perks and encounter options chosen before the first recorded day.
    pub choices: Observed<Vec<EncounterChoice>>,
    pub prng: PrngSnapshot,
    pub state: RunState,
}

record_struct!(RunStart {
    mode,
    packs,
    choices,
    prng,
    state,
});

/// Single offer of a shop.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShopOffer {
    /// Position in the shop. It stays the same when other offers are bought.
    pub index: u16,
    pub item: RunItem,
    /// Price to pay, including a sale.
    pub price: Observed<f64>,
    pub on_sale: Observed<bool>,
    pub frozen: Observed<bool>,
}

record_struct!(ShopOffer {
    index,
    item,
    price,
    on_sale,
    frozen,
});

/// All offers of one shop. Empty positions are left out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShopSnapshot {
    /// Whether the shop came from a lucky reroll.
    pub lucky: Observed<bool>,
    pub offers: Vec<ShopOffer>,
}

record_struct!(ShopSnapshot { lucky, offers });

/// What a [`RunAction::Freeze`] applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FreezeTarget {
    Shop,
    Offer { index: u16 },
}

record_enum!(FreezeTarget {
    0 => Shop {},
    1 => Offer { index },
});

/// What a [`RunAction::Use`] applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UseTarget {
    /// The effect has no target, e.g. more gold.
    Player,
    Item {
        instance_id: u64,
    },
    /// Slot of the player's tower, 0 (top left) to 5 (bottom right).
    Slot {
        index: u16,
    },
}

record_enum!(UseTarget {
    0 => Player {},
    1 => Item { instance_id },
    2 => Slot { index },
});

/// Kind of a [`RunAction::Choose`] decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChoiceKind {
    Pack,
    Perk,
    /// Option of an encounter, e.g. `priest1`.
    Encounter,
    /// Reward to pick, e.g. from a chest.
    Discover,
}

record_enum!(ChoiceKind {
    0 => Pack {},
    1 => Perk {},
    2 => Encounter {},
    3 => Discover {},
});

/// Link to a fight of the run together with its result.
///
/// The event stream stays in the `.otfr` file of the fight.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FightReference {
    /// `match_id` in the header of the `.otfr` file. Unique within the run.
    pub fight_id: String,
    /// CRC32 stored in the last four bytes of the `.otfr` file. Unavailable without such a file.
    ///
    /// This is not the CRC32 of the whole file. That value is the same for every valid file,
    /// because the file ends with its own checksum.
    pub otfr_crc32: Observed<u32>,
    pub outcome: FinalState,
}

record_struct!(FightReference {
    fight_id,
    otfr_crc32,
    outcome,
});

impl FightReference {
    /// Links to `fight` and copies its outcome.
    pub fn from_fight(fight: &FightRecord) -> Result<Self, WireError> {
        Ok(Self {
            fight_id: fight.header.match_id.clone(),
            otfr_crc32: Observed::Observed(otfr_crc32(fight)?),
            outcome: fight.outcome.clone(),
        })
    }

    /// Checks that `fight` is the fight this reference links to.
    ///
    /// Fields that are unavailable in the reference are skipped.
    pub fn check_fight(&self, fight: &FightRecord) -> Result<(), Vec<Issue>> {
        let mut issues = Vec::new();
        if self.fight_id != fight.header.match_id {
            issues.push(Issue::new(
                "fight_id",
                format!(
                    "expected {:?}, found {:?}",
                    self.fight_id, fight.header.match_id
                ),
            ));
        }
        if let Observed::Observed(expected) = self.otfr_crc32 {
            match otfr_crc32(fight) {
                Ok(found) if found == expected => {}
                Ok(found) => issues.push(Issue::new(
                    "otfr_crc32",
                    format!("expected 0x{expected:08x}, found 0x{found:08x}"),
                )),
                Err(err) => issues.push(Issue::new("otfr_crc32", err.to_string())),
            }
        }
        if let Some(div) = diff_outcome(&self.outcome, &fight.outcome, 0.0) {
            issues.push(Issue::new(
                div.field,
                format!("expected {}, found {}", div.expected, div.actual),
            ));
        }
        if issues.is_empty() {
            Ok(())
        } else {
            Err(issues)
        }
    }
}

fn otfr_crc32(fight: &FightRecord) -> Result<u32, WireError> {
    let bytes = encode(fight)?;
    let mut checksum = [0; CHECKSUM_LEN];
    checksum.copy_from_slice(&bytes[bytes.len() - CHECKSUM_LEN..]);
    Ok(u32::from_le_bytes(checksum))
}

/// Single decision or event of a run.
#[derive(Debug, Clone, PartialEq)]
pub enum RunAction {
    /// The player sees a shop without a reroll, e.g. at the start of a day.
    ///
    /// Also recorded when the offers change for another reason than a purchase.
    ShowShop {
        shop: ShopSnapshot,
    },
    Reroll {
        /// Gold paid. `0` for a free reroll.
        cost: Observed<f64>,
        /// Offers after the reroll.
        shop: Observed<ShopSnapshot>,
    },
    Freeze {
        target: FreezeTarget,
        /// `false` when the player lifts the freeze.
        frozen: bool,
    },
    Buy {
        /// Position in the last shop shown on this day.
        offer: Observed<u16>,
        item: RunItem,
        price: Observed<f64>,
        /// Where the item ends up.
        to: Observed<ItemLocation>,
    },
    Sell {
        item: RunItem,
        price: Observed<f64>,
        from: Observed<ItemLocation>,
    },
    /// The player pays for XP.
    Train {
        cost: Observed<f64>,
        xp: Observed<f64>,
    },
    /// Placement on the tower or in the inventory. A swap is one move per item.
    Move {
        item: RunItem,
        from: Observed<ItemLocation>,
        to: ItemLocation,
    },
    Rotate {
        item: RunItem,
        /// Direction the item faces afterwards.
        to: Rotation,
    },
    /// Copies combine into an item of the next star level.
    Merge {
        /// Instance IDs of all copies used, including one that lives on as `result`.
        sources: Observed<Vec<u64>>,
        result: RunItem,
    },
    /// The player uses a consumable, opens a chest or places a slot.
    Use {
        item: RunItem,
        target: Observed<UseTarget>,
    },
    Choose {
        kind: ChoiceKind,
        /// Slug of what offers the choice, e.g. the encounter `priest` or the chest `rare`.
        source: Observed<String>,
        /// Slugs of all options in the order shown.
        options: Observed<Vec<String>>,
        /// Slugs of the chosen options. Empty when the player skipped.
        picked: Observed<Vec<String>>,
    },
    /// The player gains an item without buying it.
    Gain {
        item: RunItem,
        /// Slug of what granted the item.
        source: Observed<String>,
        to: Observed<ItemLocation>,
    },
    /// An item is removed without being sold, e.g. a deleted potion.
    Remove {
        item: RunItem,
    },
    Fight {
        fight: FightReference,
    },
    Custom {
        name: String,
        value: Observed<f64>,
        note: String,
    },
}

record_enum!(RunAction {
    0 => ShowShop { shop },
    1 => Reroll { cost, shop },
    2 => Freeze { target, frozen },
    3 => Buy { offer, item, price, to },
    4 => Sell { item, price, from },
    5 => Train { cost, xp },
    6 => Move { item, from, to },
    7 => Rotate { item, to },
    8 => Merge { sources, result },
    9 => Use { item, target },
    10 => Choose { kind, source, options, picked },
    11 => Gain { item, source, to },
    12 => Remove { item },
    13 => Fight { fight },
    14 => Custom { name, value, note },
});

/// One [`RunAction`] with the state around it.
#[derive(Debug, Clone, PartialEq)]
pub struct RunStep {
    /// Random state before the action.
    pub prng: PrngSnapshot,
    pub action: RunAction,
    /// Counters after the action.
    pub after: ProgressSnapshot,
}

impl RunStep {
    /// A step of which only the action was observed.
    pub fn new(action: RunAction) -> Self {
        Self {
            prng: PrngSnapshot::default(),
            action,
            after: ProgressSnapshot::default(),
        }
    }
}

record_struct!(RunStep {
    prng,
    action,
    after,
});

/// All recorded steps of one day in the order they happened.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunDay {
    /// 1-based day of the run.
    pub day: u16,
    /// State before the first step.
    pub start: RunState,
    pub steps: Vec<RunStep>,
}

record_struct!(RunDay { day, start, steps });

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunResult {
    Victory,
    Defeat,
    /// The player left the run before it was decided.
    Abandoned,
}

record_enum!(RunResult {
    0 => Victory {},
    1 => Defeat {},
    2 => Abandoned {},
});

/// End of the run. All fields are unavailable when the recording stopped earlier.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunOutcome {
    pub result: Observed<RunResult>,
    pub final_day: Observed<u16>,
    pub state: RunState,
}

record_struct!(RunOutcome {
    result,
    final_day,
    state,
});

/// Complete `.otrr` run record document.
#[derive(Debug, Clone, PartialEq)]
pub struct RunRecord {
    pub header: BuildHeader,
    pub start: RunStart,
    pub days: Vec<RunDay>,
    pub outcome: RunOutcome,
}

impl RunRecord {
    /// References to all fights of the run in order.
    pub fn fights(&self) -> impl Iterator<Item = &FightReference> {
        self.days
            .iter()
            .flat_map(|day| &day.steps)
            .filter_map(|step| match &step.action {
                RunAction::Fight { fight } => Some(fight),
                _ => None,
            })
    }
}

impl Record for RunRecord {
    const MAGIC: [u8; 4] = OTRR_MAGIC;
    const VERSION: u16 = OTRR_FORMAT_VERSION;

    fn write_sections(&self, writer: &mut SectionWriter) -> Result<(), WireError> {
        writer.write_encoded(RunSection::Header.to_u8(), &self.header)?;
        writer.write_encoded(RunSection::Start.to_u8(), &self.start)?;
        writer.write_encoded(RunSection::Days.to_u8(), &self.days)?;
        writer.write_encoded(RunSection::Outcome.to_u8(), &self.outcome)?;
        Ok(())
    }

    fn read_sections(reader: &mut SectionReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            header: reader.read_decoded(RunSection::Header.to_u8())?,
            start: reader.read_decoded(RunSection::Start.to_u8())?,
            days: reader.read_decoded(RunSection::Days.to_u8())?,
            outcome: reader.read_decoded(RunSection::Outcome.to_u8())?,
        })
    }

    fn validate(&self) -> Result<(), Vec<Issue>> {
        validate_run(self)
    }
}
