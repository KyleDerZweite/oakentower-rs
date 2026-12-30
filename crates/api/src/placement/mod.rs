//! Finds the order of the items on a tower that deals the most damage, to a target or the Oak, or
//! beats a rival most often.

mod oak;

pub use oak::{
    OakCompareRequest, OakComparedBlock, OakFinishRequest, OakPlacement, OakPlacements, OakScore,
    OakScoreRequest, OakScoredBlock,
};

use crate::error::in_range;
use crate::fight::{
    Fight, FightSide, Known, SupportNote, check_fps, instance_id, item_id, normal_fps,
    normal_speed, notes,
};
use crate::rules::{RuleInfo, assumed};
use crate::tower::{check_day, check_packs};
use crate::{ApiError, ErrorCode, Request, Rotation, Tower};
use oakentower_catalog::{Catalog, RunRule};
use oakentower_model::SlotKind;
use oakentower_search::{
    Board, Candidate, Evaluation, PlacedItem, Score, Search, SearchConfig, SearchError,
};
use serde::{Deserialize, Serialize};

/// Most layouts in one block.
const MAX_LAYOUTS: u32 = 10_000;

/// The rules of the simulated fights are those of [`Fight`](crate::fight::Fight).
const RULES: &[RuleInfo] = &[
    assumed("without a rival, the order with the most damage to a target that never acts is best"),
    assumed("weights: half the first 10 s, half the next 20 s and a quarter of lasting gains"),
    assumed("with a rival, the order that wins most often is best, and the HP lead breaks ties"),
    assumed("against the Oak, the order with the highest mean damage in 32 fights is best"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementSetup {
    /// Day of the run. Slot bonuses grow with it.
    pub day: u16,
    /// Its items are turned only if `encounters` has the option that allows it.
    pub tower: Tower,
    /// Slugs of the active packs. Only items that give random Types read them.
    #[serde(default)]
    pub packs: Vec<String>,
    /// Tower to win against. Without one, the score is the damage to a target that never acts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rival: Option<Tower>,
    /// Speed setting of the game, 1 or 2, as in a fight.
    #[serde(default = "normal_speed")]
    pub speed: u8,
    /// Frame rate setting of the game, as in a fight.
    #[serde(default = "normal_fps")]
    pub fps: u32,
}

/// Scores a part of all layouts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreRequest {
    pub setup: PlacementSetup,
    pub block: LayoutBlock,
}

impl Request for ScoreRequest {}

/// Layouts `offset` to `offset + count - 1`. A block may reach past the last layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutBlock {
    pub offset: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScoredBlock {
    /// Number of all layouts of the tower. The search is done once the blocks cover them.
    pub layouts: u32,
    /// Layouts this block scored.
    pub scored: u32,
    /// The best ones of the block, enough to find the best ones of all.
    pub candidates: Vec<LayoutScore>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutScore {
    /// Number of the layout. The current one is 0.
    pub layout: u32,
    /// Result of a short simulation, or of a long one in [`ComparedBlock`]. Only good for a
    /// comparison with others of the same kind.
    pub score: f64,
}

/// Compares a part of the best candidates in long simulations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareRequest {
    /// The same as for the blocks.
    pub setup: PlacementSetup,
    /// The same joined candidates for every block, in any order.
    pub candidates: Vec<LayoutScore>,
    /// Counts the finalists from the best one, not the layouts.
    pub block: LayoutBlock,
}

impl Request for CompareRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedBlock {
    /// Number of all finalists. The comparison is done once the blocks cover them.
    pub finalists: u32,
    /// Results of the long simulations in the order of the finalists. The scores are those of
    /// `finish` and are not comparable with those of `score`.
    pub compared: Vec<LayoutScore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishRequest {
    /// The same as for the blocks.
    pub setup: PlacementSetup,
    /// Joined candidates of all blocks in any order. After a stop, those of the finished blocks.
    pub candidates: Vec<LayoutScore>,
}

impl Request for FinishRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Placements {
    pub current: Placement,
    /// Equals `current` if nothing scores higher.
    pub best: Placement,
    /// What the scores leave out or no recorded fight confirms.
    pub notes: Vec<SupportNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Placement {
    /// In the slot order of the request.
    pub items: Vec<PlacedAt>,
    pub score: PlacementScore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PlacedAt {
    /// [`TowerItem::id`](crate::TowerItem::id)
    pub id: u64,
    pub slot: u8,
    /// `null` if the item is not turned.
    pub rotation: Option<Rotation>,
}

/// Without a rival, damage per second at 1x speed. With one, the results of the fights.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PlacementScore {
    /// The higher one is better. Without a rival, the weighted sum of the others. With one, the
    /// win rate plus a share of the HP lead that is always worth less than a single win.
    pub total: f64,
    /// During the first 10 seconds. Only without a rival, like the next two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub burst_dps: Option<f64>,
    /// During the next 20 seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sustained_dps: Option<f64>,
    /// Added to the next fight by lasting gains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carry_gain: Option<f64>,
    /// Share of fights won, from 0 to 1. Only with a rival, like the next one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub win_rate: Option<f64>,
    /// Average HP left minus the HP the rival has left. A fallen tower counts as 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp_lead: Option<f64>,
}

impl From<Score> for PlacementScore {
    fn from(score: Score) -> Self {
        let damage = |value| score.rival.is_none().then_some(value);
        Self {
            total: score.total,
            burst_dps: damage(score.burst_dps),
            sustained_dps: damage(score.sustained_dps),
            carry_gain: damage(score.carry_gain),
            win_rate: score.rival.map(|rival| rival.win_rate),
            hp_lead: score.rival.map(|rival| rival.hp_lead),
        }
    }
}

impl From<Evaluation> for Placement {
    fn from(evaluation: Evaluation) -> Self {
        let items = evaluation.items.into_iter().map(|item| PlacedAt {
            id: item_id(item.id),
            slot: item.slot,
            rotation: item.rotation.map(Rotation::from),
        });
        Self {
            items: items.collect(),
            score: evaluation.score.into(),
        }
    }
}

impl From<SearchError> for ApiError {
    fn from(err: SearchError) -> Self {
        let code = match err {
            SearchError::UnknownLayout(_) => ErrorCode::OutOfRange,
            _ => ErrorCode::InvalidInput,
        };
        Self::new(code, err.to_string())
    }
}

/// The placement search.
#[derive(Debug, Clone)]
pub struct Placer {
    fight: Fight,
}

impl Placer {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            fight: Fight::new(catalog)?,
        })
    }

    pub fn rules() -> &'static [RuleInfo] {
        RULES
    }

    /// Scores one block of layouts with short simulations.
    pub fn score(&self, request: &ScoreRequest) -> Result<ScoredBlock, ApiError> {
        let LayoutBlock { offset, count } = request.block;
        in_range("count", count, 1, MAX_LAYOUTS)?;
        self.with_search(&request.setup, |search, config| {
            let layouts = search.layouts() as u32;
            let numbers = offset.min(layouts)..offset.saturating_add(count).min(layouts);
            let scored = numbers.len() as u32;
            let mut candidates = numbers
                .map(|layout| {
                    let score = search.screen(layout as usize)?;
                    Ok(LayoutScore { layout, score })
                })
                .collect::<Result<Vec<_>, ApiError>>()?;
            // The order of the search, which prefers the lower number in a tie.
            candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.layout.cmp(&b.layout)));
            candidates.truncate(config.finalists);
            Ok(ScoredBlock {
                layouts,
                scored,
                candidates,
            })
        })
    }

    /// Simulates one block of the best candidates in full, for progress during [`Self::finish`].
    pub fn compare(&self, request: &CompareRequest) -> Result<ComparedBlock, ApiError> {
        let LayoutBlock { offset, count } = request.block;
        in_range("count", count, 1, MAX_LAYOUTS)?;
        let candidates = candidates(&request.candidates);
        self.with_search(&request.setup, |search, _| {
            let finalists = search.finalists(&candidates);
            let block = finalists.iter().skip(offset as usize).take(count as usize);
            let compared = block.map(|&layout| {
                Ok(LayoutScore {
                    layout: layout as u32,
                    score: search.evaluate(layout)?.score.total,
                })
            });
            Ok(ComparedBlock {
                compared: compared.collect::<Result<_, ApiError>>()?,
                finalists: finalists.len() as u32,
            })
        })
    }

    /// Compares the best candidates with the current order in long simulations.
    pub fn finish(&self, request: &FinishRequest) -> Result<Placements, ApiError> {
        let candidates = candidates(&request.candidates);
        let tower = &request.setup.tower;
        self.with_search(&request.setup, |search, _| {
            let report = search.finish(&candidates)?;
            // In the game, Moon Knife reads the player's level on both towers.
            let known = Known {
                level: tower.level.is_some(),
                // The search does not know the item pools.
                packs: None,
            };
            let list =
                |tower, side| notes(&self.fight.towers, &self.fight.recorded, tower, side, known);
            let mut notes = list(tower, FightSide::Player);
            if let Some(rival) = &request.setup.rival {
                notes.extend(list(rival, FightSide::Opponent));
            }
            Ok(Placements {
                current: report.current.into(),
                best: report.best.into(),
                notes,
            })
        })
    }

    fn with_search<T>(
        &self,
        setup: &PlacementSetup,
        run: impl FnOnce(&Search, &SearchConfig) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        check_day(setup.day)?;
        in_range("speed", setup.speed, 1, 2)?;
        check_fps(setup.fps)?;
        self.fight.towers.check("tower", &setup.tower)?;
        if let Some(rival) = &setup.rival {
            self.fight.towers.check("rival", rival)?;
        }
        check_packs(&self.fight.packs, &setup.packs)?;
        let rival = setup.rival.as_ref().map(|rival| {
            let id = |id| instance_id(FightSide::Opponent, id);
            self.fight.towers.board(rival, id)
        });
        let config = SearchConfig {
            rotation_perks: self
                .fight
                .towers
                .options_with(&setup.tower, RunRule::TurnItems),
            rival: rival.transpose()?,
            speed: setup.speed,
            fps: setup.fps,
            ..SearchConfig::default()
        };
        let board = self.board(setup.day, &setup.tower, &setup.packs)?;
        let search = Search::new(&board, &self.fight.towers.items, &config)?;
        run(&search, &config)
    }

    fn board(&self, day: u16, tower: &Tower, packs: &[String]) -> Result<Board, ApiError> {
        let mut board = Board {
            day,
            level: tower.level,
            shock_damage: tower.shock_damage,
            packs: packs.to_vec(),
            perks: tower.perks.clone(),
            max_hp: Some(tower.max_hp),
            hp: tower.hp,
            start_shield: tower.start_shield,
            ..Board::default()
        };
        let choices = tower.encounters.iter().map(|choice| choice.id.clone());
        board.perks.extend(choices);
        for (index, slot) in tower.slots.iter().enumerate() {
            board.slots[index] = SlotKind::parse(&slot.kind);
            board.slot_stats[index] = slot.value;
        }
        for (slot, item) in tower.items() {
            let mut snapshot = self.fight.towers.item_snapshot(slot, item)?;
            snapshot.instance_id = instance_id(FightSide::Player, item.id);
            let placed = PlacedItem::from_snapshot(&snapshot, &self.fight.towers.items);
            board.items.push(placed);
        }
        Ok(board)
    }
}

fn candidates(scores: &[LayoutScore]) -> Vec<Candidate> {
    let candidates = scores.iter().map(|candidate| Candidate {
        layout: candidate.layout as usize,
        score: candidate.score,
    });
    candidates.collect()
}
