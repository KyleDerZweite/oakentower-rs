//! Two-stage exhaustive placement search.

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::{Rotation, SlotKind};

use crate::build::{Board, SearchError, Warning, validate, warnings};
use crate::candidate::{Layout, layouts};
use crate::evaluation::{Score, score};

/// Seconds simulated per layout in the first pass.
const SCREENING_SECONDS: u32 = 20;
/// Seconds simulated per finalist.
const FINAL_SECONDS: u32 = 30;
/// Crit chance, summed over the board, from which one screening seed is too noisy.
const CRIT_HEAVY_PERCENT: f64 = 50.0;
const CRIT_HEAVY_SEEDS: u32 = 4;

/// Search settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchConfig {
    pub burst_weight: f64,
    pub sustained_weight: f64,
    pub carry_weight: f64,
    /// Layouts simulated again in the final pass.
    pub finalists: usize,
    /// Seeds per finalist. Every layout uses the same seeds.
    pub seeds: u32,
    /// Perk IDs that let the player rotate items.
    ///
    /// Empty by default because the pinned catalog lists no such perk. Without a match, every
    /// item keeps its facing.
    pub rotation_perks: Vec<String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            burst_weight: 0.5,
            sustained_weight: 0.5,
            carry_weight: 0.25,
            finalists: 24,
            seeds: 32,
            rotation_perks: Vec::new(),
        }
    }
}

impl SearchConfig {
    pub(crate) fn is_rotation_perk(&self, perk: &str) -> bool {
        self.rotation_perks
            .iter()
            .any(|id| id.trim().eq_ignore_ascii_case(perk.trim()))
    }

    fn validate(&self) -> Result<(), SearchError> {
        for (field, weight) in [
            ("burst_weight", self.burst_weight),
            ("sustained_weight", self.sustained_weight),
            ("carry_weight", self.carry_weight),
        ] {
            if !weight.is_finite() {
                return Err(SearchError::InvalidConfig(field));
            }
        }
        if self.finalists == 0 {
            return Err(SearchError::InvalidConfig("finalists"));
        }
        if self.seeds == 0 {
            return Err(SearchError::InvalidConfig("seeds"));
        }
        Ok(())
    }
}

/// Position of one item in a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub id: u64,
    pub slot: u8,
    /// `None` means the item's default direction.
    pub rotation: Option<Rotation>,
}

/// A layout with its score.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    /// Placements in the order of `Board::items`.
    pub items: Vec<Placement>,
    pub score: Score,
}

/// Search result.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// The board as given.
    pub current: Evaluation,
    /// The best layout found. Equals `current` when nothing scores higher.
    pub best: Evaluation,
    /// Effects the scores do not account for.
    pub warnings: Vec<Warning>,
}

/// Scores the board as given, with the same seeds as the final pass of [`optimize`].
pub fn evaluate(
    board: &Board,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Result<Evaluation, SearchError> {
    validate(board)?;
    config.validate()?;
    let current = board.items.iter().map(|i| (i.slot, i.rotation)).collect();
    finalize(board, &current, catalog, config)
}

/// Finds the layout with the highest score.
///
/// Every distinct layout is screened for 20 seconds. The best `finalists` and the current
/// layout are then simulated for 30 seconds with `seeds` shared seeds.
pub fn optimize(
    board: &Board,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Result<Report, SearchError> {
    validate(board)?;
    config.validate()?;

    let can_rotate = board.perks.iter().any(|perk| config.is_rotation_perk(perk));
    let slot_crit = SlotKind::Crit.stat_value(board.day).unwrap_or(0.0);
    let crit: f64 = board.items.iter().map(|i| i.stats.crit).sum::<f64>()
        + board.slots.iter().filter(|s| **s == SlotKind::Crit).count() as f64 * slot_crit;
    let screening_seeds = if crit >= CRIT_HEAVY_PERCENT {
        CRIT_HEAVY_SEEDS
    } else {
        1
    };

    let mut candidates = Vec::new();
    for (index, layout) in layouts(board, can_rotate).into_iter().enumerate() {
        let screened = score(
            board,
            &layout,
            catalog,
            config,
            SCREENING_SECONDS,
            0..screening_seeds,
        )?;
        candidates.push((index, layout, screened.total));
    }
    let current_layout = candidates[0].1.clone();
    // Ties keep enumeration order, which starts with the current layout.
    candidates.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));

    let current = finalize(board, &current_layout, catalog, config)?;
    let mut best = current.clone();
    for (index, layout, _) in candidates.iter().take(config.finalists) {
        if *index == 0 {
            continue;
        }
        let evaluation = finalize(board, layout, catalog, config)?;
        if evaluation.score.total > best.score.total {
            best = evaluation;
        }
    }

    Ok(Report {
        current,
        best,
        warnings: warnings(board, catalog, config),
    })
}

fn finalize(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Result<Evaluation, SearchError> {
    let score = score(
        board,
        layout,
        catalog,
        config,
        FINAL_SECONDS,
        0..config.seeds,
    )?;
    let items = board
        .items
        .iter()
        .zip(layout)
        .map(|(item, &(slot, rotation))| Placement {
            id: item.id,
            slot,
            rotation,
        })
        .collect();
    Ok(Evaluation { items, score })
}
