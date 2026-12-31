//! Diagnostics for a [`RunRecord`]: how much it covers, suspicious transitions and linked fights.
//!
//! Unlike [`validate_run`](crate::validate_run), nothing here rejects a record.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::ops::AddAssign;
use std::path::{Component, Path, PathBuf};

use crate::board::BoardSnapshot;
use crate::check::{Issue, floats_match};
use crate::fight::FightRecord;
use crate::observed::Observed;
use crate::run::record::{
    FightReference, InventoryItem, ItemChange, ProgressSnapshot, RunAction, RunDay, RunItem,
    RunItemKind, RunRecord, RunState, RunStep, ShopSnapshot,
};
use crate::wire::read_from_path;

/// Folder below the fight folder that can hold the post-run fight.
const POST_RUN_DIR: &str = "the_oak";

/// Largest difference between two counters that still counts as equal.
const COUNTER_TOL: f64 = 1e-6;

/// How much of a day or run was observed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunCoverage {
    pub steps: usize,
    pub steps_with_timestamp: usize,
    pub steps_with_decision: usize,
    /// Steps with at least one counter in `after`.
    pub steps_with_progress: usize,
    /// Shops of which every offer was observed.
    pub complete_shops: usize,
    /// Shops of which some offers may have been missed.
    pub partial_shops: usize,
    /// Rerolls without the resulting shop.
    pub unobserved_shops: usize,
    /// All [`RunState`]s of the player: one per day, plus the start and outcome of the run.
    pub states: usize,
    pub states_with_board: usize,
    pub states_with_inventory: usize,
    /// States with at least one counter.
    pub states_with_progress: usize,
    pub gaps: usize,
    /// Number of gaps for each reason.
    pub gap_reasons: BTreeMap<String, usize>,
    /// Fights on the days of the run, without the post-run fight.
    pub fights: usize,
}

impl RunCoverage {
    fn add_state(&mut self, state: &RunState) {
        self.states += 1;
        self.states_with_board += usize::from(state.board.is_observed());
        self.states_with_inventory += usize::from(state.inventory.is_observed());
        self.states_with_progress += usize::from(has_counter(&state.progress));
    }

    fn add_shop(&mut self, shop: &ShopSnapshot) {
        if shop.complete {
            self.complete_shops += 1;
        } else {
            self.partial_shops += 1;
        }
    }

    fn add_step(&mut self, step: &RunStep) {
        self.steps += 1;
        self.steps_with_timestamp += usize::from(step.timestamp_ms.is_observed());
        self.steps_with_decision += usize::from(step.decision.is_observed());
        self.steps_with_progress += usize::from(has_counter(&step.after));
        match &step.action {
            RunAction::ShowShop { shop, .. }
            | RunAction::Reroll {
                shop: Observed::Observed(shop),
                ..
            } => self.add_shop(shop),
            RunAction::Reroll {
                shop: Observed::Unavailable,
                ..
            } => self.unobserved_shops += 1,
            RunAction::Gap { reason, .. } => {
                self.gaps += 1;
                *self.gap_reasons.entry(reason.clone()).or_default() += 1;
            }
            RunAction::Fight { .. } => self.fights += 1,
            _ => {}
        }
    }
}

impl AddAssign<&Self> for RunCoverage {
    fn add_assign(&mut self, other: &Self) {
        let Self {
            steps,
            steps_with_timestamp,
            steps_with_decision,
            steps_with_progress,
            complete_shops,
            partial_shops,
            unobserved_shops,
            states,
            states_with_board,
            states_with_inventory,
            states_with_progress,
            gaps,
            gap_reasons,
            fights,
        } = other;
        self.steps += steps;
        self.steps_with_timestamp += steps_with_timestamp;
        self.steps_with_decision += steps_with_decision;
        self.steps_with_progress += steps_with_progress;
        self.complete_shops += complete_shops;
        self.partial_shops += partial_shops;
        self.unobserved_shops += unobserved_shops;
        self.states += states;
        self.states_with_board += states_with_board;
        self.states_with_inventory += states_with_inventory;
        self.states_with_progress += states_with_progress;
        self.gaps += gaps;
        for (reason, count) in gap_reasons {
            *self.gap_reasons.entry(reason.clone()).or_default() += count;
        }
        self.fights += fights;
    }
}

/// [`RunCoverage`] of a single day.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DayCoverage {
    pub day: u16,
    pub coverage: RunCoverage,
}

/// Change between two steps that the recorded action does not explain.
///
/// This is a hint, not an error: an item can have an effect that was recorded with another action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionNote {
    pub day: u16,
    /// 0-based position in the steps of the day.
    pub step: usize,
    /// Counter or item that changed, e.g. `gold` or `item.instance_id`.
    pub field: String,
    pub message: String,
}

impl fmt::Display for TransitionNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "day {} step {} {}: {}",
            self.day, self.step, self.field, self.message
        )
    }
}

/// Result of [`analyze_run_completeness`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunCompletenessReport {
    /// Number of recorded days.
    pub total_days: usize,
    /// `final_day` of the outcome.
    pub expected_final_day: Option<u16>,
    /// Days without a record, up to the final day or else the last recorded one.
    pub missing_days: Vec<u16>,
    /// `false` as well when this was not observed.
    pub attached_mid_run: bool,
    /// Whether the result of the run was observed.
    pub has_outcome: bool,
    pub incomplete_reason: Option<String>,
    /// Whether every day from 1 to the final day was recorded without a gap, up to an observed
    /// result.
    pub is_complete: bool,
    /// Sum of all days plus the states at the start and end of the run.
    pub coverage: RunCoverage,
    pub days: Vec<DayCoverage>,
    pub transitions: Vec<TransitionNote>,
}

/// Reports how much of a run was recorded and which transitions look wrong.
///
/// Transitions are only checked within a day, never across a [`RunAction::Gap`] or a value that
/// was not observed.
pub fn analyze_run_completeness(record: &RunRecord) -> RunCompletenessReport {
    let mut coverage = RunCoverage::default();
    coverage.add_state(&record.start.state);
    coverage.add_state(&record.outcome.state);

    let mut days = Vec::with_capacity(record.days.len());
    let mut transitions = Vec::new();
    for day in &record.days {
        let mut day_coverage = RunCoverage::default();
        day_coverage.add_state(&day.start);
        for step in &day.steps {
            day_coverage.add_step(step);
        }
        coverage += &day_coverage;
        days.push(DayCoverage {
            day: day.day,
            coverage: day_coverage,
        });
        check_transitions(day, &mut transitions);
    }

    let recorded: HashSet<u16> = record.days.iter().map(|day| day.day).collect();
    let expected_final_day = record.outcome.final_day.into_option();
    let last_day = expected_final_day
        .or(recorded.iter().max().copied())
        .unwrap_or(0);
    let missing_days: Vec<u16> = (1..=last_day)
        .filter(|day| !recorded.contains(day))
        .collect();
    let attached_mid_run = record.start.attached_mid_run.unwrap_or(false);
    let has_outcome = record.outcome.result.is_observed();
    let incomplete_reason = record.outcome.incomplete_reason.clone().into_option();

    RunCompletenessReport {
        total_days: record.days.len(),
        expected_final_day,
        attached_mid_run,
        has_outcome,
        is_complete: expected_final_day.is_some_and(|day| day > 0)
            && missing_days.is_empty()
            && coverage.gaps == 0
            && has_outcome
            && incomplete_reason.is_none()
            && !attached_mid_run,
        missing_days,
        incomplete_reason,
        coverage,
        days,
        transitions,
    }
}

fn has_counter(progress: &ProgressSnapshot) -> bool {
    *progress != ProgressSnapshot::default()
}

fn check_transitions(day: &RunDay, notes: &mut Vec<TransitionNote>) {
    let mut before = &day.start.progress;
    let mut owned = OwnedItems::from_state(&day.start);
    for (step_idx, step) in day.steps.iter().enumerate() {
        let mut note = |field: &str, message: String| {
            notes.push(TransitionNote {
                day: day.day,
                step: step_idx,
                field: field.to_owned(),
                message,
            });
        };
        if matches!(step.action, RunAction::Gap { .. }) {
            owned = OwnedItems(None);
        } else {
            check_counters(day, step_idx, before, &mut note);
            owned.apply(step, &mut note);
        }
        before = &step.after;
    }
}

/// Change of a counter that an action explains.
#[derive(Clone, Copy)]
enum Expected {
    Exactly(f64),
    AtLeast(f64),
    OneOf(&'static [f64]),
    Anything,
}

impl Expected {
    /// The change is known as soon as the amount was observed.
    fn amount(amount: Observed<f64>, sign: f64) -> Self {
        match amount {
            Observed::Observed(amount) => Self::Exactly(sign * amount),
            Observed::Unavailable => Self::Anything,
        }
    }
}

struct ExpectedChanges {
    gold: Expected,
    /// Only applies while the level stays the same, because a new level uses up XP.
    xp: Expected,
    trophies: Expected,
    lives: Expected,
}

fn expected_changes(action: &RunAction) -> ExpectedChanges {
    use Expected::{Anything, AtLeast, Exactly};

    // Actions in the shop and on the tower only change what they state.
    let only_gold = |gold| ExpectedChanges {
        gold,
        xp: Exactly(0.0),
        trophies: Exactly(0.0),
        lives: Exactly(0.0),
    };
    // The result depends on the item, option or cause.
    let depends = |gold| ExpectedChanges {
        gold,
        xp: Anything,
        trophies: Anything,
        lives: Anything,
    };
    match action {
        RunAction::Move { .. } | RunAction::Rotate { .. } => only_gold(Exactly(0.0)),
        RunAction::Freeze { deep, .. } => only_gold(if *deep { Anything } else { Exactly(0.0) }),
        RunAction::ShowShop { .. } | RunAction::Merge { .. } | RunAction::Remove { .. } => {
            only_gold(AtLeast(0.0))
        }
        RunAction::Buy { price, .. } => only_gold(Expected::amount(*price, -1.0)),
        RunAction::Sell { price, .. } => only_gold(Expected::amount(*price, 1.0)),
        RunAction::Reroll { cost, .. } | RunAction::Pass { cost, .. } => {
            only_gold(Expected::amount(*cost, -1.0))
        }
        RunAction::Train { cost, xp } => ExpectedChanges {
            xp: Expected::amount(*xp, 1.0),
            ..only_gold(Expected::amount(*cost, -1.0))
        },
        RunAction::Fight { .. } => ExpectedChanges {
            gold: AtLeast(0.0),
            xp: AtLeast(0.0),
            trophies: AtLeast(0.0),
            lives: Anything,
        },
        // The picked option can give gold on top of its cost.
        RunAction::Choose { cost, .. } => depends(match cost {
            Observed::Observed(cost) => AtLeast(-cost),
            Observed::Unavailable => Anything,
        }),
        RunAction::Use { .. }
        | RunAction::Effect { .. }
        | RunAction::Custom { .. }
        | RunAction::Gap { .. } => depends(Anything),
    }
}

// An immediate merge can hide the acquired copy. The next step then gives the
// tier that triggered the acquisition bonus, with the same settled counters.
fn acquisition_xp(item: &RunItem, next: Option<&RunStep>) -> Expected {
    if item.kind != RunItemKind::Item || item.slug != "moon_knife" {
        return Expected::Exactly(0.0);
    }
    let tier = item.tier.into_option().or_else(|| {
        let next = next?;
        let RunAction::Merge { result, .. } = &next.action else {
            return None;
        };
        if result.kind != item.kind || result.slug != item.slug || next.decision.is_observed() {
            return None;
        }
        result.tier.into_option()
    });
    match tier {
        Some(1) => Expected::Exactly(16.0),
        Some(2) => Expected::Exactly(24.0),
        Some(3) => Expected::Exactly(32.0),
        // A three-star copy grants a level instead of a fixed XP bonus.
        Some(4) => Expected::Exactly(0.0),
        _ => Expected::OneOf(&[0.0, 16.0, 24.0, 32.0]),
    }
}

// Older recordings can put the first automatic merge and the daily payout
// in the same step. Only recognize the payout when the income matches.
fn opening_payout(day: &RunDay, index: usize, step: &RunStep) -> bool {
    if day.day <= 1 || index != 0 || step.decision.is_observed() {
        return false;
    }
    let start = &day.start.progress;
    let (Observed::Observed(gold), Observed::Observed(income), Observed::Observed(after)) =
        (start.gold, start.income, step.after.gold)
    else {
        return false;
    };
    income > 0.0 && floats_match(after - gold, income, COUNTER_TOL)
}

/// XP of a new day: 8 after a loss, 12 after a win, and 16 more with the daily XP
/// of an encounter.
const DAILY_XP: [f64; 4] = [8.0, 12.0, 24.0, 28.0];

/// Whether the recorder marked this step as the payout of a new day.
fn is_day_start(action: &RunAction) -> bool {
    matches!(action, RunAction::Effect { source: Observed::Observed(source) } if source == "day_start")
}

fn check_counters(
    day: &RunDay,
    index: usize,
    before: &ProgressSnapshot,
    note: &mut impl FnMut(&str, String),
) {
    let step = &day.steps[index];
    let after = &step.after;
    let expected = expected_changes(&step.action);
    let same_level = before.level.is_observed() && before.level == after.level;
    let xp = match &step.action {
        _ if !same_level => Expected::Anything,
        RunAction::Buy { item, .. } => {
            let next = day
                .steps
                .get(index + 1)
                .filter(|next| next.after.xp == after.xp && next.after.level == after.level);
            acquisition_xp(item, next)
        }
        RunAction::Merge { .. } if opening_payout(day, index, step) => {
            // The XP can also settle in another step.
            Expected::OneOf(&[0.0, 8.0, 12.0, 24.0, 28.0])
        }
        action if is_day_start(action) => Expected::OneOf(&DAILY_XP),
        _ => expected.xp,
    };
    let gold = if is_day_start(&step.action) {
        Expected::amount(day.start.progress.income, 1.0)
    } else {
        expected.gold
    };
    for (field, before, after, expected) in [
        ("gold", before.gold, after.gold, gold),
        ("xp", before.xp, after.xp, xp),
        (
            "trophies",
            before.trophies.map(f64::from),
            after.trophies.map(f64::from),
            expected.trophies,
        ),
        (
            "lives",
            before.lives.map(f64::from),
            after.lives.map(f64::from),
            expected.lives,
        ),
    ] {
        let (Observed::Observed(before), Observed::Observed(after)) = (before, after) else {
            continue;
        };
        let change = after - before;
        let wanted = match expected {
            Expected::Exactly(amount) if !floats_match(amount, change, COUNTER_TOL) => {
                format!("a change of {amount}")
            }
            Expected::OneOf(amounts)
                if !amounts
                    .iter()
                    .any(|&v| floats_match(v, change, COUNTER_TOL)) =>
            {
                let amounts: Vec<String> = amounts.iter().map(f64::to_string).collect();
                format!("a change of one of {}", amounts.join(", "))
            }
            Expected::AtLeast(amount) if change < amount - COUNTER_TOL => {
                format!("a change of at least {amount}")
            }
            _ => continue,
        };
        let action = step.action.variant_name();
        note(
            field,
            format!("{action} explains {wanted}, but it went from {before} to {after}"),
        );
    }
}

/// Instance IDs the player owns, or `None` as soon as an item could be missing.
///
/// Used items stay in the set, because not every use consumes the item.
struct OwnedItems(Option<HashSet<u64>>);

impl OwnedItems {
    fn from_state(state: &RunState) -> Self {
        let (Observed::Observed(board), Observed::Observed(inventory)) =
            (&state.board, &state.inventory)
        else {
            return Self(None);
        };
        Self(Self::collect(board, inventory))
    }

    fn collect(board: &BoardSnapshot, inventory: &[InventoryItem]) -> Option<HashSet<u64>> {
        let on_board = board.items.iter().map(|item| Some(item.instance_id));
        let in_inventory = inventory
            .iter()
            .map(|entry| entry.item.instance_id.into_option());
        on_board.chain(in_inventory).collect()
    }

    fn add(&mut self, item: &RunItem) {
        match (item.instance_id, &mut self.0) {
            (Observed::Observed(id), Some(ids)) => {
                ids.insert(id);
            }
            (Observed::Unavailable, _) => self.0 = None,
            (_, None) => {}
        }
    }

    fn remove(&mut self, id: Observed<u64>) {
        if let (Observed::Observed(id), Some(ids)) = (id, &mut self.0) {
            ids.remove(&id);
        }
    }

    /// Adds an unknown item after reporting it, so that it is only reported once.
    fn require(&mut self, field: &str, id: Observed<u64>, note: &mut impl FnMut(&str, String)) {
        if let (Observed::Observed(id), Some(ids)) = (id, &mut self.0)
            && ids.insert(id)
        {
            note(field, format!("item {id} was not owned before this step"));
        }
    }

    fn apply(&mut self, step: &RunStep, note: &mut impl FnMut(&str, String)) {
        match &step.action {
            RunAction::Buy { item, .. } => self.add(item),
            RunAction::Move { item, .. }
            | RunAction::Rotate { item, .. }
            | RunAction::Use { item, .. } => {
                self.require("item.instance_id", item.instance_id, note);
            }
            RunAction::Sell { item, .. }
            | RunAction::Pass { item, .. }
            | RunAction::Remove { item } => {
                self.require("item.instance_id", item.instance_id, note);
                self.remove(item.instance_id);
            }
            RunAction::Merge {
                sources, result, ..
            } => {
                if let Observed::Observed(sources) = sources {
                    for (idx, &id) in sources.iter().enumerate() {
                        let id = Observed::Observed(id);
                        self.require(&format!("sources[{idx}]"), id, note);
                        self.remove(id);
                    }
                }
                self.add(result);
            }
            _ => {}
        }

        match &step.changes {
            Observed::Observed(changes) => {
                for change in changes {
                    match change {
                        ItemChange::Added { item, .. } | ItemChange::Updated { item } => {
                            self.add(item);
                        }
                        ItemChange::Removed { item } => self.remove(item.instance_id),
                        ItemChange::Slot { .. } => {}
                    }
                }
            }
            // These actions can add items that only `changes` would show.
            Observed::Unavailable => {
                if matches!(
                    step.action,
                    RunAction::Use { .. }
                        | RunAction::Choose { .. }
                        | RunAction::Effect { .. }
                        | RunAction::Fight { .. }
                        | RunAction::Custom { .. }
                ) {
                    self.0 = None;
                }
            }
        }
    }
}

/// Result of comparing a [`FightReference`] with its `.otfr` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FightLinkStatus {
    Matched,
    /// The reference has a checksum, but there is no such file.
    Missing,
    Mismatched(Vec<Issue>),
    /// The link cannot be verified, e.g. because the file is damaged or the reference has no
    /// checksum.
    Unavailable(String),
}

/// Status of a single linked fight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FightLink {
    pub fight_id: String,
    /// Day of the fight, or `None` for the post-run fight.
    pub day: Option<u16>,
    pub status: FightLinkStatus,
}

/// Result of [`verify_fight_links`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FightLinkReport {
    /// All links in the order of the run. The post-run fight comes last.
    pub links: Vec<FightLink>,
}

impl FightLinkReport {
    fn count(&self, matches: impl Fn(&FightLinkStatus) -> bool) -> usize {
        self.links
            .iter()
            .filter(|link| matches(&link.status))
            .count()
    }

    pub fn matched(&self) -> usize {
        self.count(|status| matches!(status, FightLinkStatus::Matched))
    }

    pub fn missing(&self) -> usize {
        self.count(|status| matches!(status, FightLinkStatus::Missing))
    }

    pub fn mismatched(&self) -> usize {
        self.count(|status| matches!(status, FightLinkStatus::Mismatched(_)))
    }

    pub fn unavailable(&self) -> usize {
        self.count(|status| matches!(status, FightLinkStatus::Unavailable(_)))
    }

    /// Whether no link is missing or mismatched. Unavailable links do not count as failures.
    pub fn is_ok(&self) -> bool {
        self.missing() == 0 && self.mismatched() == 0
    }
}

/// Compares every linked fight of a run with `<fight_id>.otfr` in `fights_dir`.
///
/// The post-run fight can also be in the subfolder `the_oak`.
pub fn verify_fight_links(record: &RunRecord, fights_dir: &Path) -> FightLinkReport {
    let mut links = Vec::new();
    for day in &record.days {
        for step in &day.steps {
            if let RunAction::Fight { fight } = &step.action {
                links.push(FightLink {
                    fight_id: fight.fight_id.clone(),
                    day: Some(day.day),
                    status: check_link(record, fight, Some(day.day), fights_dir),
                });
            }
        }
    }
    if let Observed::Observed(fight) = &record.outcome.post_run_fight {
        links.push(FightLink {
            fight_id: fight.fight_id.clone(),
            day: None,
            status: check_link(record, fight, None, fights_dir),
        });
    }
    FightLinkReport { links }
}

fn check_link(
    record: &RunRecord,
    reference: &FightReference,
    day: Option<u16>,
    fights_dir: &Path,
) -> FightLinkStatus {
    let file_name = format!("{}.otfr", reference.fight_id);
    // The ID comes from the file, so it must not lead out of `fights_dir`.
    let mut components = Path::new(&file_name).components();
    let is_plain = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(name)), None) if name == file_name.as_str()
    );
    if !is_plain || file_name.contains('\\') {
        return FightLinkStatus::Unavailable("the fight ID is not a valid file name".to_owned());
    }

    let mut paths: Vec<PathBuf> = vec![fights_dir.join(&file_name)];
    if day.is_none() {
        paths.push(fights_dir.join(POST_RUN_DIR).join(&file_name));
    }
    let Some(path) = paths.into_iter().find(|path| path.exists()) else {
        return if reference.otfr_crc32.is_observed() {
            FightLinkStatus::Missing
        } else {
            FightLinkStatus::Unavailable("the fight was not recorded".to_owned())
        };
    };
    let fight: FightRecord = match read_from_path(&path) {
        Ok(fight) => fight,
        Err(err) => return FightLinkStatus::Unavailable(format!("decode failed: {err}")),
    };

    let mut issues = reference.check_fight(&fight).err().unwrap_or_default();
    check_origin(record, &fight, day, &mut issues);
    if !issues.is_empty() {
        FightLinkStatus::Mismatched(issues)
    } else if reference.otfr_crc32.is_unavailable() {
        FightLinkStatus::Unavailable("the reference has no checksum".to_owned())
    } else {
        FightLinkStatus::Matched
    }
}

/// Checks that a fight comes from the same game build and day as the run.
fn check_origin(
    record: &RunRecord,
    fight: &FightRecord,
    day: Option<u16>,
    issues: &mut Vec<Issue>,
) {
    let (run, found) = (&record.header, &fight.header);
    if run.game_version != found.game_version {
        issues.push(Issue::new(
            "header.game_version",
            format!(
                "expected {:?}, found {:?}",
                run.game_version, found.game_version
            ),
        ));
    }
    // All zeros stand for an unknown build.
    let is_known = |digest: &[u8; 32]| digest.iter().any(|&byte| byte != 0);
    if is_known(&run.build_digest)
        && is_known(&found.build_digest)
        && run.build_digest != found.build_digest
    {
        issues.push(Issue::new(
            "header.build_digest",
            "the fight comes from another build",
        ));
    }
    let Observed::Observed(found) = fight.initial.day else {
        return;
    };
    match (day, record.outcome.final_day) {
        (Some(expected), _) if expected != found => issues.push(Issue::new(
            "initial.day",
            format!("expected {expected}, found {found}"),
        )),
        // The post-run fight belongs to no day, but it cannot be earlier than the last one.
        (None, Observed::Observed(final_day)) if found < final_day => issues.push(Issue::new(
            "initial.day",
            format!("expected {final_day} or later, found {found}"),
        )),
        _ => {}
    }
}
