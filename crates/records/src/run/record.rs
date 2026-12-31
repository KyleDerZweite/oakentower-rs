//! OakenTower Run Record (`.otrr`) data types and binary section layout.

use serde::Serialize;
use std::fmt;

use oakentower_model::{ProductKind, Rotation};

use crate::board::{BoardSnapshot, EncounterChoice, NumericTag, PrngSnapshot, SlotSnapshot};
use crate::check::Issue;
use crate::fight::{FightRecord, FinalState, diff_outcome};
use crate::observed::Observed;
use crate::provenance::BuildHeader;
use crate::run::codec::{record_enum, record_struct, record_struct_wire};
use crate::run::diff::diff_struct;
use crate::run::validate::validate_run;
use crate::wire::{
    CHECKSUM_LEN, FormatVersion, Record, SectionReader, SectionWriter, WireError, encode,
};

/// Four-byte file magic identifying an OakenTower Run Record (`.otrr`).
pub const OTRR_MAGIC: [u8; 4] = *b"OTRR";

/// Current binary `.otrr` format version (major.minor.patch).
pub const OTRR_FORMAT_VERSION: FormatVersion = FormatVersion::new(0, 2, 0);

/// Section tags inside an `.otrr` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ProgressSnapshot {
    pub gold: Observed<f64>,
    /// Gold gained each day.
    pub income: Observed<f64>,
    /// XP gathered towards the next level.
    pub xp: Observed<f64>,
    /// Level of the tower.
    pub level: Observed<u16>,
    pub max_hp: Observed<f64>,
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
    /// Gold cost of the next pass to the teammate that is neither free nor cheaper.
    pub pass_cost: Observed<f64>,
    pub free_passes: Observed<u32>,
    pub cheap_passes: Observed<u32>,
    /// Counters without a field of their own, e.g. the candy level.
    pub extra: Observed<Vec<NumericTag>>,
}

record_struct!(ProgressSnapshot {
    gold,
    income,
    xp,
    level,
    max_hp,
    lives,
    trophies,
    luck,
    reroll_cost,
    free_rerolls,
    cheap_rerolls,
    lucky_rerolls,
    pass_cost,
    free_passes,
    cheap_passes,
    extra,
});

/// Catalog collection that the slug of a [`RunItem`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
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

impl From<ProductKind> for RunItemKind {
    fn from(kind: ProductKind) -> Self {
        match kind {
            ProductKind::Item => Self::Item,
            ProductKind::Potion => Self::Potion,
            ProductKind::Candy => Self::Candy,
            ProductKind::Chest => Self::Chest,
            ProductKind::Present => Self::Present,
            ProductKind::Slot => Self::Slot,
        }
    }
}

/// Anything a player can be offered, own or use outside of a fight.
///
/// Items on the tower are stored as [`ItemSnapshot`](crate::ItemSnapshot) in a [`BoardSnapshot`].
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct InventoryItem {
    pub index: Observed<u16>,
    pub item: RunItem,
}

record_struct!(InventoryItem { index, item });

/// Lasting or pending effect that is not tied to a board slot.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunEffect {
    /// Slug of what caused the effect, e.g. `elder2`.
    pub source: String,
    /// Day on which a pending effect happens. Unavailable for a lasting effect.
    pub due_day: Observed<u16>,
    /// Item the effect applies to, e.g. for a delayed upgrade.
    pub instance_id: Observed<u64>,
    pub value: Observed<f64>,
}

record_struct!(RunEffect {
    source,
    due_day,
    instance_id,
    value,
});

/// Everything the player has at one moment of the run.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunState {
    pub progress: ProgressSnapshot,
    pub board: Observed<BoardSnapshot>,
    pub inventory: Observed<Vec<InventoryItem>>,
    /// Active and pending effects. An effect that is used up is left out.
    pub effects: Observed<Vec<RunEffect>>,
}

record_struct!(RunState {
    progress,
    board,
    inventory,
    effects,
});

/// Goal that the run was played for, e.g. to own an item at a certain star level.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunObjective {
    /// E.g. `item_tier`, `opponent_board` or `custom`.
    pub kind: String,
    /// Slug of the target item or entity.
    pub slug: String,
    /// 1-based: `1` is an item without stars, `4` an item with 3 stars.
    pub target_tier: Observed<u8>,
    /// Whether the item must not go beyond `target_tier`.
    pub exact_tier: Observed<bool>,
}

record_struct!(RunObjective {
    kind,
    slug,
    target_tier,
    exact_tier,
});

/// Action that was considered for a [`DecisionTrace`].
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct DecisionCandidate {
    /// E.g. `buy_offer`, `train`, `reroll`, `freeze`, `sell`, `merge`, `encounter`,
    /// `encounter_option`, `reward` or `leave_shop`.
    pub kind: String,
    /// Slug of the item, encounter or option. Empty when the action has none.
    pub slug: String,
    /// 1-based: `1` is an item without stars.
    pub tier: Observed<u8>,
    /// Position in the current shop.
    pub offer_index: Observed<u16>,
    /// Gold cost of the action.
    pub price: Observed<f64>,
    /// Rating by whoever decided. Only comparable within one trace.
    pub score: Observed<f64>,
    /// Copies on the tower at the time of the decision.
    pub owned_board_copies: Observed<u16>,
    /// Copies in the inventory at the time of the decision.
    pub owned_bench_copies: Observed<u16>,
    pub selected: bool,
    pub rejection_reason: Observed<String>,
}

record_struct!(DecisionCandidate {
    kind,
    slug,
    tier,
    offer_index,
    price,
    score,
    owned_board_copies,
    owned_bench_copies,
    selected,
    rejection_reason,
});

/// Why an action was chosen over its alternatives.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct DecisionTrace {
    /// E.g. `shop`, `encounter`, `encounter_option`, `chest_reward` or `loadout`.
    pub context: String,
    /// Short summary of the chosen action or option.
    pub chosen: String,
    /// Tag of the main reason.
    pub reason: String,
    /// Gold that could be spent.
    pub budget_gold: Observed<f64>,
    /// Rules that limited the decision, e.g. `objective_max_tier:iron_sword:2`.
    pub constraints: Vec<String>,
    pub candidates: Vec<DecisionCandidate>,
    /// Attempts before the action was confirmed. `0` when the first one worked.
    pub retries: Observed<u16>,
}

record_struct!(DecisionTrace {
    context,
    chosen,
    reason,
    budget_gold,
    constraints,
    candidates,
    retries,
});

/// State in which the recording starts.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunStart {
    /// Game mode tag, e.g. `casual`, `ranked`, `endless`, `custom` or `duos`.
    /// The vocabulary is open and unknown recorder tags are preserved.
    pub mode: Observed<String>,
    /// `match_id` of the run record of the teammate in Duos.
    pub teammate_run_id: Observed<String>,
    /// Slugs of the item packs in this run, e.g. `fairy`.
    pub packs: Observed<Vec<String>>,
    /// Perks and encounter options chosen before the first recorded day.
    pub choices: Observed<Vec<EncounterChoice>>,
    pub prng: PrngSnapshot,
    pub state: RunState,
    /// Unix time in milliseconds.
    pub started_at_ms: Observed<u64>,
    /// Whether the opponents were picked by hand instead of by the game.
    pub custom_opponents: Observed<bool>,
    /// Group for statistics. The documented tags are `standard`,
    /// `objective_capture`, `custom_opponents` and `custom_objective`, but the
    /// vocabulary is open and unknown recorder tags are preserved.
    pub cohort: Observed<String>,
    /// Revision of the program that recorded the run.
    pub recorder_revision: Observed<String>,
    pub objectives: Observed<Vec<RunObjective>>,
    /// Whether the recording started after the run did.
    pub attached_mid_run: Observed<bool>,
}

record_struct_wire!(RunStart {
    mode,
    teammate_run_id,
    packs,
    choices,
    prng,
    state,
    started_at_ms,
    custom_opponents,
    cohort,
    recorder_revision,
    objectives,
    attached_mid_run,
});

// Wall-clock start time and recorder revision are capture metadata, not run gameplay.
diff_struct!(RunStart {
    mode,
    teammate_run_id,
    packs,
    choices,
    prng,
    state,
    custom_opponents,
    cohort,
    objectives,
    attached_mid_run,
});

/// Single offer of a shop.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ShopOffer {
    /// Position in the shop. It stays the same when other offers are bought.
    pub index: u16,
    pub item: RunItem,
    /// Price to pay, including a sale.
    pub price: Observed<f64>,
    pub on_sale: Observed<bool>,
    /// Whether the offer stays for the next day.
    pub frozen: Observed<bool>,
    /// Whether the Deep Freeze ability holds the offer. It then survives rerolls too.
    pub deep_frozen: Observed<bool>,
}

record_struct!(ShopOffer {
    index,
    item,
    price,
    on_sale,
    frozen,
    deep_frozen,
});

/// Offers of one shop. Empty positions are left out.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ShopSnapshot {
    /// Whether the shop came from a lucky reroll.
    pub lucky: Observed<bool>,
    /// Slug of the lucky roll, e.g. `roll19`.
    pub lucky_roll: Observed<String>,
    /// Whether `offers` holds every offer. `false` when some may have been missed.
    pub complete: bool,
    pub offers: Vec<ShopOffer>,
}

record_struct!(ShopSnapshot {
    lucky,
    lucky_roll,
    complete,
    offers,
});

/// How a reroll or pass was paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum CostKind {
    Normal,
    Cheap,
    Free,
}

record_enum!(CostKind {
    0 => Normal {},
    1 => Cheap {},
    2 => Free {},
});

/// What a [`RunAction::Freeze`] applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum FreezeTarget {
    Shop,
    Offer { index: u16 },
}

record_enum!(FreezeTarget {
    0 => Shop {},
    1 => Offer { index },
});

/// What a [`RunAction::Use`] or [`RunAction::Choose`] applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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
    /// Position in the current shop.
    Offer {
        index: u16,
    },
}

record_enum!(UseTarget {
    0 => Player {},
    1 => Item { instance_id },
    2 => Slot { index },
    3 => Offer { index },
});

/// Kind of a [`RunAction::Choose`] decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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

/// What an option of a [`RunAction::Choose`] stands for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum ChoiceValue {
    /// Slug of a pack, perk or encounter option.
    Named {
        slug: String,
    },
    Reward {
        item: RunItem,
    },
}

record_enum!(ChoiceValue {
    0 => Named { slug },
    1 => Reward { item },
});

/// Single option of a [`RunAction::Choose`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChoiceOption {
    pub value: ChoiceValue,
    pub picked: Observed<bool>,
}

record_struct!(ChoiceOption { value, picked });

/// Change to the items or slots of the player during a step.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum ItemChange {
    Added {
        item: RunItem,
        to: Observed<ItemLocation>,
    },
    /// The item after an upgrade, transformation or new stats. It keeps its `instance_id`.
    Updated {
        item: RunItem,
    },
    Removed {
        item: RunItem,
    },
    /// Slot of the player's tower after the change.
    Slot {
        slot: SlotSnapshot,
    },
}

record_enum!(ItemChange {
    0 => Added { item, to },
    1 => Updated { item },
    2 => Removed { item },
    3 => Slot { slot },
});

/// Link to a fight of the run together with its result.
///
/// The event stream stays in the `.otfr` file of the fight.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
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
    /// Links to `fight` and copies its outcome. Fails when the fight has no `match_id`.
    pub fn from_fight(fight: &FightRecord) -> Result<Self, Issue> {
        if fight.header.match_id.trim().is_empty() {
            return Err(Issue::new(
                "header.match_id",
                "a fight needs a match_id to be linked",
            ));
        }
        let checksum =
            otfr_crc32(fight).map_err(|err| Issue::new("otfr_crc32", err.to_string()))?;
        Ok(Self {
            fight_id: fight.header.match_id.clone(),
            otfr_crc32: Observed::Observed(checksum),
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
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum RunAction {
    /// The player sees a shop without a reroll, e.g. at the start of a day.
    ///
    /// Also recorded when the offers change for another reason than a purchase.
    ShowShop {
        /// Slug of an encounter that opened the shop. Unavailable for the regular shop.
        source: Observed<String>,
        shop: ShopSnapshot,
    },
    Reroll {
        kind: Observed<CostKind>,
        /// Whether a guaranteed lucky reroll was used up.
        guaranteed_lucky: Observed<bool>,
        /// Gold paid. `0` for a free reroll.
        cost: Observed<f64>,
        /// Offers after the reroll.
        shop: Observed<ShopSnapshot>,
    },
    Freeze {
        target: FreezeTarget,
        /// Whether the player used the Deep Freeze ability.
        deep: bool,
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
        /// Where the result ends up.
        to: Observed<ItemLocation>,
    },
    /// The player uses a consumable, opens a chest or present, places a slot or feeds an item to
    /// another one.
    Use {
        item: RunItem,
        target: Observed<UseTarget>,
    },
    Choose {
        kind: ChoiceKind,
        /// Slug of what offers the choice, e.g. the encounter `priest` or the chest `rare`.
        source: Observed<String>,
        /// Instance ID of the opened chest or present.
        source_instance_id: Observed<u64>,
        /// Options in the order shown. None is picked when the player skipped.
        options: Vec<ChoiceOption>,
        /// Whether `options` holds every option. `false` when some may have been missed.
        complete: bool,
        /// Gold paid for the choice.
        cost: Observed<f64>,
        /// What the player applied the picked option to, e.g. the item to upgrade.
        target: Observed<UseTarget>,
    },
    /// Something happens without a decision, e.g. at the start of a day.
    ///
    /// The result is in the `changes` and `after` of the step.
    Effect {
        /// Slug of the cause, e.g. the item `potion_belt`. `teammate` for a received pass.
        source: Observed<String>,
    },
    /// The player passes an item to the teammate in Duos.
    Pass {
        item: RunItem,
        kind: Observed<CostKind>,
        /// Gold paid. `0` for a free pass.
        cost: Observed<f64>,
        from: Observed<ItemLocation>,
    },
    /// The player deletes an item without selling it.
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
    /// Recording gap, lost observation, unconfirmed input, or missing or rejected fight.
    ///
    /// Anything can have happened in between, e.g. a reroll.
    Gap {
        /// Short tag that is the same for every gap of this kind.
        reason: String,
        details: String,
    },
}

record_enum!(RunAction {
    0 => ShowShop { source, shop },
    1 => Reroll { kind, guaranteed_lucky, cost, shop },
    2 => Freeze { target, deep, frozen },
    3 => Buy { offer, item, price, to },
    4 => Sell { item, price, from },
    5 => Train { cost, xp },
    6 => Move { item, from, to },
    7 => Rotate { item, to },
    8 => Merge { sources, result, to },
    9 => Use { item, target },
    10 => Choose { kind, source, source_instance_id, options, complete, cost, target },
    11 => Effect { source },
    12 => Pass { item, kind, cost, from },
    13 => Remove { item },
    14 => Fight { fight },
    15 => Custom { name, value, note },
    16 => Gap { reason, details },
});

/// One [`RunAction`] with the state around it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunStep {
    /// Random state before the action.
    pub prng: PrngSnapshot,
    pub action: RunAction,
    /// Changes to items and slots that the action itself does not state, in order.
    pub changes: Observed<Vec<ItemChange>>,
    /// Counters after the action.
    pub after: ProgressSnapshot,
    /// Unix time in milliseconds.
    pub timestamp_ms: Observed<u64>,
    pub decision: Observed<DecisionTrace>,
}

impl RunStep {
    /// A step of which only the action was observed.
    pub fn new(action: RunAction) -> Self {
        Self {
            prng: PrngSnapshot::default(),
            action,
            changes: Observed::Unavailable,
            after: ProgressSnapshot::default(),
            timestamp_ms: Observed::Unavailable,
            decision: Observed::Unavailable,
        }
    }
}

record_struct_wire!(RunStep {
    prng,
    action,
    changes,
    after,
    timestamp_ms,
    decision,
});

// Step timestamps are capture metadata and skipped so two recordings of one run compare equal.
diff_struct!(RunStep {
    prng,
    action,
    changes,
    after,
    decision,
});

/// All recorded steps of one day in the order they happened.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunDay {
    /// 1-based day of the run.
    pub day: u16,
    /// State before the first step, and so before any effect at the start of the day.
    pub start: RunState,
    /// Last known state of the teammate in Duos at that time.
    pub teammate: Observed<RunState>,
    pub steps: Vec<RunStep>,
}

record_struct!(RunDay {
    day,
    start,
    teammate,
    steps,
});

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RunOutcome {
    pub result: Observed<RunResult>,
    pub final_day: Observed<u16>,
    pub state: RunState,
    /// Unix time in milliseconds.
    pub ended_at_ms: Observed<u64>,
    /// Why the recording is incomplete, e.g. `interrupted_recovered` or `abandoned_before_end`.
    /// Unavailable when it ended normally.
    pub incomplete_reason: Observed<String>,
    /// Bonus fight after the run was decided, e.g. against The Oak. It belongs to no day.
    pub post_run_fight: Observed<FightReference>,
}

record_struct_wire!(RunOutcome {
    result,
    final_day,
    state,
    ended_at_ms,
    incomplete_reason,
    post_run_fight,
});

// End timestamps are capture metadata and skipped in diff_runs.
diff_struct!(RunOutcome {
    result,
    final_day,
    state,
    incomplete_reason,
    post_run_fight,
});

/// Complete `.otrr` run record document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunRecord {
    pub header: BuildHeader,
    pub start: RunStart,
    pub days: Vec<RunDay>,
    pub outcome: RunOutcome,
}

impl RunRecord {
    /// References to all fights on the days of the run in order.
    ///
    /// Does not include [`RunOutcome::post_run_fight`].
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
    const FORMAT_VERSION: FormatVersion = OTRR_FORMAT_VERSION;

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
