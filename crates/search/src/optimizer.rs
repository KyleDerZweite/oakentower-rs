//! Exhaustive placement search with screening and final evaluation passes.

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::{Rotation, SlotKind};
use oakentower_records::BoardSnapshot;

use crate::build::{Board, SearchError, Warning, validate, validate_rival, warnings};
use crate::candidate::{Layout, layouts};
use crate::evaluation::{
    CRN_MIN_SEEDS, Score, score, score_passive_racing, score_passive_recorded, score_rival_until,
};

/// Minimum layout count to trigger 3-stage successive halving on noisy boards.
const HALVING_MIN_LAYOUTS: usize = 256;
/// Seconds simulated per layout in the quick first pass of successive halving.
const HALVING_SECONDS: u32 = 15;
/// Seconds simulated per layout in the first pass.
const SCREENING_SECONDS: u32 = 20;
/// Seconds simulated per finalist.
const FINAL_SECONDS: u32 = 30;
/// Crit chance, summed over the board, from which one screening seed is too noisy.
const CRIT_HEAVY_PERCENT: f64 = 50.0;
const CRIT_HEAVY_SEEDS: u32 = 4;
/// One fight against a rival is either won or lost, which says little about the win rate.
const RIVAL_SEEDS: u32 = 4;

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
    /// Tower to win against. The score is then the win rate, a tie goes to the larger HP lead, and
    /// the weights do not matter. Its item IDs must differ from those of the board.
    ///
    /// `None` scores damage against a target that never acts.
    pub rival: Option<BoardSnapshot>,
    /// Speed setting of the game, 1 or 2. It changes results, because timers count whole frames.
    pub speed: u8,
    /// Frame rate setting of the game.
    pub fps: u32,
    /// Allows statistical Common Random Numbers (CRN) early stopping in [`Search::finish`] for
    /// passive targets with at least 16 seeds.
    ///
    /// Off by default so [`Search::finish`] stays exact and matches calling [`Search::evaluate`]
    /// on every finalist followed by [`Search::report`].
    pub approximate_finish: bool,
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
            rival: None,
            speed: 1,
            fps: 60,
            approximate_finish: false,
        }
    }
}

fn is_listed(perks: &[String], perk: &str) -> bool {
    let mut perks = perks.iter();
    perks.any(|id| id.trim().eq_ignore_ascii_case(perk.trim()))
}

impl SearchConfig {
    pub(crate) fn is_rotation_perk(&self, perk: &str) -> bool {
        is_listed(&self.rotation_perks, perk)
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
        if !(1..=2).contains(&self.speed) {
            return Err(SearchError::InvalidConfig("speed"));
        }
        if !matches!(self.fps, 60 | 90 | 120) {
            return Err(SearchError::InvalidConfig("fps"));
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

fn check(board: &Board, config: &SearchConfig) -> Result<(), SearchError> {
    validate(board)?;
    config.validate()?;
    match &config.rival {
        Some(rival) => validate_rival(board, rival),
        None => Ok(()),
    }
}

/// Scores the board as given, with the same seeds as the final pass of [`optimize`].
pub fn evaluate(
    board: &Board,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Result<Evaluation, SearchError> {
    check(board, config)?;
    let current = board.items.iter().map(|i| (i.slot, i.rotation)).collect();
    finalize(board, &current, catalog, config)
}

/// Finds the layout with the highest score.
///
/// Every distinct layout is screened for 20 seconds (large crit-heavy passive boards with more
/// than 256 layouts first run a quick 1-seed, 15-second pass to narrow down to the top
/// `max(4 * finalists, 96)` layouts). The best `finalists` and the current layout are then
/// simulated for 30 seconds with `seeds` shared seeds. Fights against a rival run to their end in
/// both passes.
pub fn optimize(
    board: &Board,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Result<Report, SearchError> {
    let search = Search::new(board, catalog, config)?;
    if config.rival.is_none()
        && search.layouts() > HALVING_MIN_LAYOUTS
        && search.screening_seeds > 1
    {
        let mut stage1 = (0..search.layouts())
            .map(|layout| {
                let score = search.screen_quick(layout)?;
                Ok(Candidate { layout, score })
            })
            .collect::<Result<Vec<_>, SearchError>>()?;
        stage1.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.layout.cmp(&b.layout)));
        let mid_cut = config
            .finalists
            .saturating_mul(4)
            .max(96)
            .min(search.layouts());
        stage1.truncate(mid_cut);
        let stage2 = stage1
            .into_iter()
            .map(|candidate| {
                let score = search.screen(candidate.layout)?;
                Ok(Candidate {
                    layout: candidate.layout,
                    score,
                })
            })
            .collect::<Result<Vec<_>, SearchError>>()?;
        return search.finish(&stage2);
    }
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

/// Every distinct layout of a board, for callers that simulate them in their own way.
///
/// The same board and rotation perks always give the same list.
#[derive(Debug)]
pub struct Layouts<'a> {
    board: &'a Board,
    list: Vec<Layout>,
}

impl<'a> Layouts<'a> {
    /// Items turn only if the board has one of the `rotation_perks`, as in
    /// [`SearchConfig::rotation_perks`].
    pub fn new(
        board: &'a Board,
        catalog: &'a TypedItemCatalog,
        rotation_perks: &[String],
    ) -> Result<Self, SearchError> {
        Self::with_wild_magic(board, catalog, rotation_perks, false)
    }

    /// Like [`Self::new`], keeping Wild Magic directional when transform pools are active.
    pub fn with_wild_magic(
        board: &'a Board,
        catalog: &'a TypedItemCatalog,
        rotation_perks: &[String],
        wild_magic_active: bool,
    ) -> Result<Self, SearchError> {
        Self::with_options(board, catalog, rotation_perks, wild_magic_active, true)
    }

    pub(crate) fn with_options(
        board: &'a Board,
        catalog: &'a TypedItemCatalog,
        rotation_perks: &[String],
        wild_magic_active: bool,
        prune_dominated: bool,
    ) -> Result<Self, SearchError> {
        validate(board)?;
        let can_rotate = board.perks.iter().any(|p| is_listed(rotation_perks, p));
        Ok(Self {
            board,
            list: layouts(
                board,
                catalog,
                can_rotate,
                wild_magic_active,
                prune_dominated,
            ),
        })
    }

    /// Number of distinct layouts, at least 1.
    #[allow(
        clippy::len_without_is_empty,
        reason = "the current layout always exists"
    )]
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Placements of a layout in the order of `Board::items`. Layout 0 is the current one.
    pub fn placements(&self, layout: usize) -> Result<Vec<Placement>, SearchError> {
        Ok(placements(self.board, self.get(layout)?))
    }

    /// Seeds per layout for a first pass without a rival. Many crits need more than one.
    pub fn screening_seeds(&self) -> u32 {
        let board = self.board;
        let slots = board.slots.iter().zip(board.slot_stats);
        let slot_crit = slots
            .filter(|(kind, _)| **kind == SlotKind::Crit)
            .filter_map(|(kind, stat)| stat.or_else(|| kind.stat_value(board.day)));
        let crit = board.items.iter().map(|i| i.stats.crit).sum::<f64>() + slot_crit.sum::<f64>();
        if crit >= CRIT_HEAVY_PERCENT {
            CRIT_HEAVY_SEEDS
        } else {
            1
        }
    }

    fn get(&self, number: usize) -> Result<&Layout, SearchError> {
        let layout = self.list.get(number);
        layout.ok_or(SearchError::UnknownLayout(number))
    }
}

/// The steps of [`optimize`] for callers that show progress, stop early or use several threads.
#[derive(Debug)]
pub struct Search<'a> {
    board: &'a Board,
    catalog: &'a TypedItemCatalog,
    config: &'a SearchConfig,
    layouts: Layouts<'a>,
    screening_seeds: u32,
}

impl<'a> Search<'a> {
    pub fn new(
        board: &'a Board,
        catalog: &'a TypedItemCatalog,
        config: &'a SearchConfig,
    ) -> Result<Self, SearchError> {
        check(board, config)?;
        let prune_dominated = config.rival.is_some()
            || (config.burst_weight >= 0.0
                && config.sustained_weight >= 0.0
                && config.carry_weight >= 0.0);
        let layouts = Layouts::with_options(
            board,
            catalog,
            &config.rotation_perks,
            false,
            prune_dominated,
        )?;
        Ok(Self {
            board,
            catalog,
            config,
            screening_seeds: if config.rival.is_some() {
                RIVAL_SEEDS
            } else {
                layouts.screening_seeds()
            },
            layouts,
        })
    }

    /// Number of distinct layouts.
    pub fn layouts(&self) -> usize {
        self.layouts.len()
    }

    /// Scores a layout with a short simulation. Layouts can be screened in any order.
    pub fn screen(&self, layout: usize) -> Result<f64, SearchError> {
        let layout = self.layouts.get(layout)?;
        let seeds = self.screening_seeds;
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

    /// Scores a layout with a quick 1-seed simulation for successive halving.
    fn screen_quick(&self, layout: usize) -> Result<f64, SearchError> {
        let layout = self.layouts.get(layout)?;
        let score = score(
            self.board,
            layout,
            self.catalog,
            self.config,
            HALVING_SECONDS,
            1,
        )?;
        Ok(score.total)
    }

    /// Simulates the best candidates and the current layout in full. Only the best
    /// [`SearchConfig::finalists`] matter, and their order does not.
    ///
    /// This is [`Self::finalists`], [`Self::evaluate`] and [`Self::report`] in one piece.
    pub fn finish(&self, screened: &[Candidate]) -> Result<Report, SearchError> {
        let finalists = self.finalists(screened);
        if self.config.rival.is_some() {
            let current = self.evaluate(0)?;
            let mut best = current.clone();
            let mut best_wins = best.score.rival.map_or(0, |r| {
                (r.win_rate * f64::from(self.config.seeds)).round() as u32
            });
            for layout in finalists {
                let layout_spec = self.layouts.get(layout)?;
                if let Some(score) = score_rival_until(
                    self.board,
                    layout_spec,
                    self.catalog,
                    self.config,
                    self.config.seeds,
                    best_wins,
                )? && score.total > best.score.total
                {
                    best_wins = score.rival.map_or(0, |r| {
                        (r.win_rate * f64::from(self.config.seeds)).round() as u32
                    });
                    best = Evaluation {
                        items: placements(self.board, layout_spec),
                        score,
                    };
                }
            }
            return Ok(Report {
                current,
                best,
                warnings: warnings(self.board, self.catalog, self.config),
            });
        }
        if self.config.approximate_finish && self.config.seeds >= CRN_MIN_SEEDS {
            let layout_0 = self.layouts.get(0)?;
            let (current_score, mut best_per_seed) = score_passive_recorded(
                self.board,
                layout_0,
                self.catalog,
                self.config,
                FINAL_SECONDS,
                self.config.seeds,
            )?;
            let current = Evaluation {
                items: placements(self.board, layout_0),
                score: current_score,
            };
            let mut best = current.clone();
            for layout in finalists {
                let layout_spec = self.layouts.get(layout)?;
                if let Some((score, per_seed)) = score_passive_racing(
                    self.board,
                    layout_spec,
                    self.catalog,
                    self.config,
                    FINAL_SECONDS,
                    self.config.seeds,
                    &best_per_seed,
                )? && score.total > best.score.total
                {
                    best = Evaluation {
                        items: placements(self.board, layout_spec),
                        score,
                    };
                    best_per_seed = per_seed;
                }
            }
            return Ok(Report {
                current,
                best,
                warnings: warnings(self.board, self.catalog, self.config),
            });
        }
        let current = self.evaluate(0)?;
        let others = finalists.into_iter().map(|layout| self.evaluate(layout));
        Ok(self.report(current, others.collect::<Result<Vec<_>, _>>()?))
    }

    /// The layouts of the final pass, best first. The current layout is not among them, because it
    /// is always part of the final pass.
    pub fn finalists(&self, screened: &[Candidate]) -> Vec<usize> {
        let mut candidates = screened.to_vec();
        // Ties keep enumeration order, which starts with the current layout.
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.layout.cmp(&b.layout)));
        candidates.dedup_by_key(|candidate| candidate.layout);
        candidates.truncate(self.config.finalists);
        let layouts = candidates.iter().map(|candidate| candidate.layout);
        layouts.filter(|&layout| layout != 0).collect()
    }

    /// Simulates one layout in full. Layout 0 is the current one.
    pub fn evaluate(&self, layout: usize) -> Result<Evaluation, SearchError> {
        finalize(
            self.board,
            self.layouts.get(layout)?,
            self.catalog,
            self.config,
        )
    }

    /// Picks the best layout. After a stop, `others` are the finalists evaluated so far. The
    /// current layout wins a tie, then the earlier finalist.
    pub fn report(
        &self,
        current: Evaluation,
        others: impl IntoIterator<Item = Evaluation>,
    ) -> Report {
        let mut best = current.clone();
        for evaluation in others {
            if evaluation.score.total > best.score.total {
                best = evaluation;
            }
        }
        Report {
            current,
            best,
            warnings: warnings(self.board, self.catalog, self.config),
        }
    }
}

fn placements(board: &Board, layout: &Layout) -> Vec<Placement> {
    let items = board.items.iter().zip(layout);
    let placements = items.map(|(item, &(slot, rotation))| Placement {
        id: item.id,
        slot,
        rotation,
    });
    placements.collect()
}

fn finalize(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
) -> Result<Evaluation, SearchError> {
    let score = score(board, layout, catalog, config, FINAL_SECONDS, config.seeds)?;
    Ok(Evaluation {
        items: placements(board, layout),
        score,
    })
}
