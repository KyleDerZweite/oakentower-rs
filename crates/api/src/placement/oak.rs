//! Finds the orders of the items that take the most HP from the Oak, early and over a whole fight.

use super::{LayoutBlock, MAX_LAYOUTS, PlacedAt, Placer};
use crate::error::in_range;
use crate::fight::{
    FightSetup, FightSide, Opponent, Prepared, SupportNote, SupportRequest, item_id,
};
use crate::random::sample_stream;
use crate::{ApiError, ErrorCode, Request, Rotation, Tower, TowerSlot};
use oakentower_catalog::RunRule;
use oakentower_records::OutcomeWinner;
use oakentower_search::{Layouts, Placement};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Best layouts per goal that go on to the final pass.
const FINALISTS: usize = 24;
/// Fights per finalist, samples 0 to 31 of seed 0.
const FINAL_FIGHTS: u32 = 32;
/// Game time of the opening at 1x speed. At 2x, it passes in half of the ticks.
const OPENING_SECONDS: u32 = 30;

/// Fights the Oak with a part of all layouts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OakScoreRequest {
    /// The setup of a fight against the Oak. The player's items turn only if `encounters` has the
    /// option that allows it.
    pub setup: FightSetup,
    /// Every request lists all layouts first, so large blocks take less time per layout.
    pub block: LayoutBlock,
}

impl Request for OakScoreRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OakScoredBlock {
    /// Number of all layouts of the tower. The search is done once the blocks cover them.
    pub layouts: u32,
    /// Layouts this block simulated.
    pub scored: u32,
    /// The best ones of the block for each goal, enough to find the best ones of all.
    pub candidates: Vec<OakScore>,
}

/// Mean HP the Oak lost, with Sudden Death.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OakScore {
    /// Number of the layout. The current one is 0.
    pub layout: u32,
    /// In the first 30 seconds of game time: at 60 FPS up to and including tick 1800 at 1x speed
    /// and 900 at 2x. The same as `total_damage` if the tower fell before.
    pub opening_damage: f64,
    /// Until the tower fell.
    pub total_damage: f64,
}

/// Compares a part of the best candidates in all fights of the final pass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OakCompareRequest {
    /// The same as for the blocks.
    pub setup: FightSetup,
    /// The same joined candidates for every block, in any order.
    pub candidates: Vec<OakScore>,
    /// Counts the finalists, not the layouts.
    pub block: LayoutBlock,
}

impl Request for OakCompareRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OakComparedBlock {
    /// Number of all finalists. The comparison is done once the blocks cover them.
    pub finalists: u32,
    /// Results of `oak_finish` for the finalists, in their order.
    pub compared: Vec<OakScore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OakFinishRequest {
    /// The same as for the blocks.
    pub setup: FightSetup,
    /// Joined candidates of all blocks in any order, or only the two winners of `oak_compare`.
    /// After a stop, those of the finished blocks.
    pub candidates: Vec<OakScore>,
}

impl Request for OakFinishRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OakPlacements {
    pub current: OakPlacement,
    /// Most `opening_damage`. Equals `current` if nothing deals more.
    pub best_opening: OakPlacement,
    /// Most `total_damage`. Equals `current` if nothing deals more.
    pub best_total: OakPlacement,
    /// What the fights leave out or no recorded fight confirms.
    pub notes: Vec<SupportNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OakPlacement {
    pub layout: u32,
    /// In the slot order of the request.
    pub items: Vec<PlacedAt>,
    /// As in [`OakScore`], from the samples 0 to 31 of seed 0 of a fight batch.
    pub opening_damage: f64,
    pub total_damage: f64,
    /// Fights that reached the limit of 120 seconds. Their damage is cut off there.
    pub unfinished: u32,
}

#[derive(Clone, Copy)]
enum Goal {
    Opening,
    Total,
}

impl Goal {
    /// Better scores come first. In a tie, these are the current layout, the one that is better
    /// for the other goal and the one with the lower number.
    fn order(self, a: &OakScore, b: &OakScore) -> Ordering {
        let values = |score: &OakScore| match self {
            Self::Opening => (score.opening_damage, score.total_damage),
            Self::Total => (score.total_damage, score.opening_damage),
        };
        let ((a_value, a_other), (b_value, b_other)) = (values(a), values(b));
        b_value
            .total_cmp(&a_value)
            .then((a.layout != 0).cmp(&(b.layout != 0)))
            .then(b_other.total_cmp(&a_other))
            .then(a.layout.cmp(&b.layout))
    }
}

/// The best scores for the opening, then those that are only among the best for the whole fight.
fn best_of_each_goal(scores: &[OakScore]) -> Vec<OakScore> {
    let mut scores = scores.to_vec();
    // A layout that is listed twice does not push another one out.
    scores.sort_by(|a, b| a.layout.cmp(&b.layout).then(Goal::Total.order(a, b)));
    scores.dedup_by_key(|score| score.layout);
    let mut best: Vec<OakScore> = Vec::new();
    for goal in [Goal::Opening, Goal::Total] {
        scores.sort_by(|a, b| goal.order(a, b));
        for score in scores.iter().take(FINALISTS) {
            if best.iter().all(|other| other.layout != score.layout) {
                best.push(*score);
            }
        }
    }
    best
}

/// The layouts of the final pass. The current one is not among them, because it always takes part.
fn finalists(candidates: &[OakScore]) -> Vec<u32> {
    let best = best_of_each_goal(candidates).into_iter();
    let layouts = best.map(|score| score.layout);
    layouts.filter(|&layout| layout != 0).collect()
}

/// The tower with its items at other places. Slots keep their kind and value.
fn rearrange(tower: &Tower, placements: &[Placement]) -> Tower {
    let mut moved = tower.clone();
    for slot in &mut moved.slots {
        slot.item = None;
    }
    for ((old_slot, item), place) in tower.items().zip(placements) {
        let mut item = item.clone();
        item.rotation = place.rotation.map(Rotation::from);
        if place.slot != old_slot {
            // The recorded center belongs to the old slot.
            item.position = None;
        }
        let index = usize::from(place.slot);
        if moved.slots.len() <= index {
            moved.slots.resize(index + 1, TowerSlot::default());
        }
        moved.slots[index].item = Some(item);
    }
    moved
}

/// Fights of one setup with any layout.
struct OakSearch<'a> {
    placer: &'a Placer,
    setup: &'a FightSetup,
    layouts: Layouts<'a>,
    prepared: Prepared,
}

impl OakSearch<'_> {
    fn count(&self) -> u32 {
        self.layouts.len() as u32
    }

    /// Fights with the samples 0 to `fights - 1` of seed 0.
    fn simulate(&mut self, layout: u32, fights: u32) -> Result<OakPlacement, ApiError> {
        let fight = &self.placer.fight;
        let placements = self.layouts.placements(layout as usize)?;
        let tower = rearrange(&self.setup.player, &placements);
        // Nothing else in the prepared fight depends on the order of the items.
        self.prepared.initial.player = fight.board(&tower, FightSide::Player)?;

        let cutoff = OPENING_SECONDS * self.setup.fps / u32::from(self.setup.speed);
        let (mut opening, mut total, mut unfinished) = (0.0, 0.0, 0);
        let template = if fights > 0 {
            Some(fight.engine(&mut self.prepared, &sample_stream(0, 0))?)
        } else {
            None
        };
        for index in 0..fights {
            let template = template.as_ref().expect("fights > 0");
            let mut engine = if index == 0 {
                template.clone()
            } else {
                template.clone_with_rng(sample_stream(0, index))
            };
            engine.state.tick = 0;
            let limit = cutoff.min(engine.config.max_ticks);
            let ended = engine.step_to(limit);
            let hp_at_cutoff = if !ended && engine.state.tick == cutoff {
                Some(engine.state.opponent.health.hp)
            } else {
                None
            };
            if !ended {
                engine.step_to(engine.config.max_ticks);
            }
            // The Oak starts at 0 HP and only loses some.
            let end = engine.state.opponent.health.hp;
            let is_draw = engine.state.winner.unwrap_or(OutcomeWinner::Draw) == OutcomeWinner::Draw;
            let repeat = index == 0 && engine.first_decision().is_none();
            for _ in 0..if repeat { fights } else { 1 } {
                opening += 0.0 - hp_at_cutoff.unwrap_or(end);
                total += 0.0 - end;
                unfinished += u32::from(is_draw);
            }
            if repeat {
                break;
            }
        }
        let items = placements.iter().map(|place| PlacedAt {
            id: item_id(place.id),
            slot: place.slot,
            rotation: place.rotation.map(Rotation::from),
        });
        Ok(OakPlacement {
            layout,
            items: items.collect(),
            opening_damage: opening / f64::from(fights),
            total_damage: total / f64::from(fights),
            unfinished,
        })
    }

    fn score(&mut self, layout: u32, fights: u32) -> Result<OakScore, ApiError> {
        Ok((&self.simulate(layout, fights)?).into())
    }

    fn check(&self, candidates: &[OakScore]) -> Result<(), ApiError> {
        for candidate in candidates {
            in_range("layout", candidate.layout, 0, self.count() - 1)?;
        }
        Ok(())
    }
}

impl From<&OakPlacement> for OakScore {
    fn from(placement: &OakPlacement) -> Self {
        Self {
            layout: placement.layout,
            opening_damage: placement.opening_damage,
            total_damage: placement.total_damage,
        }
    }
}

impl Placer {
    /// Fights the Oak with one block of layouts, once or a few times each.
    pub fn oak_score(&self, request: &OakScoreRequest) -> Result<OakScoredBlock, ApiError> {
        let LayoutBlock { offset, count } = request.block;
        in_range("count", count, 1, MAX_LAYOUTS)?;
        self.with_oak(&request.setup, |search| {
            let layouts = search.count();
            let numbers = offset.min(layouts)..offset.saturating_add(count).min(layouts);
            let fights = search.layouts.screening_seeds();
            let scores = numbers.map(|layout| search.score(layout, fights));
            let scores = scores.collect::<Result<Vec<_>, _>>()?;
            Ok(OakScoredBlock {
                layouts,
                scored: scores.len() as u32,
                candidates: best_of_each_goal(&scores),
            })
        })
    }

    /// Runs the final pass for one block of the best candidates, for progress during
    /// [`Self::oak_finish`].
    pub fn oak_compare(&self, request: &OakCompareRequest) -> Result<OakComparedBlock, ApiError> {
        let LayoutBlock { offset, count } = request.block;
        in_range("count", count, 1, MAX_LAYOUTS)?;
        self.with_oak(&request.setup, |search| {
            search.check(&request.candidates)?;
            let finalists = finalists(&request.candidates);
            let block = finalists.iter().skip(offset as usize).take(count as usize);
            let compared = block.map(|&layout| search.score(layout, FINAL_FIGHTS));
            Ok(OakComparedBlock {
                compared: compared.collect::<Result<_, _>>()?,
                finalists: finalists.len() as u32,
            })
        })
    }

    /// Runs the final pass for the best candidates and the current order, and picks the best
    /// order for each goal.
    pub fn oak_finish(&self, request: &OakFinishRequest) -> Result<OakPlacements, ApiError> {
        let setup = &request.setup;
        self.with_oak(setup, |search| {
            search.check(&request.candidates)?;
            let layouts = std::iter::once(0).chain(finalists(&request.candidates));
            let results = layouts.map(|layout| search.simulate(layout, FINAL_FIGHTS));
            let results = results.collect::<Result<Vec<_>, _>>()?;
            let best = |goal: Goal| {
                let order = |a: &&OakPlacement, b: &&OakPlacement| {
                    goal.order(&OakScore::from(*a), &OakScore::from(*b))
                };
                let best = results.iter().min_by(order);
                best.expect("the current order is always there").clone()
            };
            let support = self.fight.support(&SupportRequest {
                setup: setup.clone(),
            })?;
            Ok(OakPlacements {
                best_opening: best(Goal::Opening),
                best_total: best(Goal::Total),
                current: results[0].clone(),
                notes: support.notes,
            })
        })
    }

    fn with_oak<T>(
        &self,
        setup: &FightSetup,
        run: impl FnOnce(&mut OakSearch) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        if !matches!(setup.opponent, Opponent::Oak {}) {
            let message = "this search needs the Oak as opponent";
            return Err(ApiError::new(ErrorCode::InvalidInput, message));
        }
        let prepared = self.fight.prepare(setup, false)?;
        let tower = &setup.player;
        let board = self.board(setup.day, tower, &setup.packs)?;
        let turns = self.fight.towers.options_with(tower, RunRule::TurnItems);
        run(&mut OakSearch {
            placer: self,
            setup,
            layouts: Layouts::with_wild_magic(
                &board,
                &self.fight.towers.items,
                &turns,
                !setup.packs.is_empty(),
            )?,
            prepared,
        })
    }
}
