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
    let search = Search::new(board, catalog, config)?;
    let screened = (0..search.layouts())
        .map(|layout| {
            let score = search.screen(layout)?;
            Ok(Candidate { layout, score })
        })
        .collect::<Result<Vec<_>, SearchError>>()?;
    search.finish(&screened)
}

/// A screened layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    /// Number of the layout. The current one is 0.
    pub layout: usize,
    /// Score of the short simulation. Only good for a comparison with other candidates.
    pub score: f64,
}

/// The steps of [`optimize`] for callers that show progress, stop early or use several threads.
#[derive(Debug)]
pub struct Search<'a> {
    board: &'a Board,
    catalog: &'a TypedItemCatalog,
    config: &'a SearchConfig,
    /// Always the same list for the same board and config.
    layouts: Vec<Layout>,
    screening_seeds: u32,
}

impl<'a> Search<'a> {
    pub fn new(
        board: &'a Board,
        catalog: &'a TypedItemCatalog,
        config: &'a SearchConfig,
    ) -> Result<Self, SearchError> {
        validate(board)?;
        config.validate()?;
        let can_rotate = board.perks.iter().any(|perk| config.is_rotation_perk(perk));
        let slots = board.slots.iter().zip(board.slot_stats);
        let slot_crit = slots
            .filter(|(kind, _)| **kind == SlotKind::Crit)
            .filter_map(|(kind, stat)| stat.or_else(|| kind.stat_value(board.day)));
        let crit = board.items.iter().map(|i| i.stats.crit).sum::<f64>() + slot_crit.sum::<f64>();
        Ok(Self {
            board,
            catalog,
            config,
            layouts: layouts(board, can_rotate),
            screening_seeds: if crit >= CRIT_HEAVY_PERCENT {
                CRIT_HEAVY_SEEDS
            } else {
                1
            },
        })
    }

    /// Number of distinct layouts.
    pub fn layouts(&self) -> usize {
        self.layouts.len()
    }

    /// Scores a layout with a short simulation. Layouts can be screened in any order.
    pub fn screen(&self, layout: usize) -> Result<f64, SearchError> {
        let layout = self.layout(layout)?;
        let seeds = 0..self.screening_seeds;
        let seconds = SCREENING_SECONDS;
        let score = score(
            self.board,
            layout,
            self.catalog,
            self.config,
            seconds,
            seeds,
        )?;
        Ok(score.total)
    }

    /// Simulates the best candidates and the current layout in full. Only the best
    /// [`SearchConfig::finalists`] matter, and their order does not.
    pub fn finish(&self, screened: &[Candidate]) -> Result<Report, SearchError> {
        let mut candidates = screened.to_vec();
        // Ties keep enumeration order, which starts with the current layout.
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.layout.cmp(&b.layout)));
        candidates.dedup_by_key(|candidate| candidate.layout);

        let full = |layout| finalize(self.board, layout, self.catalog, self.config);
        let current = full(self.layout(0)?)?;
        let mut best = current.clone();
        for candidate in candidates.iter().take(self.config.finalists) {
            if candidate.layout == 0 {
                continue;
            }
            let evaluation = full(self.layout(candidate.layout)?)?;
            if evaluation.score.total > best.score.total {
                best = evaluation;
            }
        }
        Ok(Report {
            current,
            best,
            warnings: warnings(self.board, self.catalog, self.config),
        })
    }

    fn layout(&self, number: usize) -> Result<&Layout, SearchError> {
        self.layouts
            .get(number)
            .ok_or(SearchError::UnknownLayout(number))
    }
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
