//! Finds the order of the items on a tower that deals the most damage.

use crate::error::in_range;
use crate::fight::{FightSide, Recorded, SupportNote, notes};
use crate::rules::{RuleInfo, assumed};
use crate::tower::{TowerCatalog, check_day, check_packs, pack_ids};
use crate::{ApiError, ErrorCode, Request, Rotation, Tower};
use oakentower_catalog::{Catalog, RunRule};
use oakentower_model::{ItemStats, SlotKind};
use oakentower_records::NumericTag;
use oakentower_search::{
    Board, Candidate, Evaluation, PlacedItem, Score, Search, SearchConfig, SearchError,
};
use serde::{Deserialize, Serialize};

/// Most layouts in one block.
const MAX_LAYOUTS: u32 = 10_000;

/// The rules of the simulated fights are those of [`Fight`](crate::fight::Fight).
const RULES: &[RuleInfo] = &[
    assumed("the order with the most damage to a target that never acts is the best one"),
    assumed("weights: half the first 10 s, half the next 20 s and a quarter of lasting gains"),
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
    /// Result of a short simulation. Only good for a comparison with other candidates.
    pub score: f64,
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

/// Damage per second at 1x speed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PlacementScore {
    /// Weighted sum of the others.
    pub total: f64,
    /// During the first 10 seconds.
    pub burst_dps: f64,
    /// During the next 20 seconds.
    pub sustained_dps: f64,
    /// Added to the next fight by lasting gains.
    pub carry_gain: f64,
}

impl From<Score> for PlacementScore {
    fn from(score: Score) -> Self {
        Self {
            total: score.total,
            burst_dps: score.burst_dps,
            sustained_dps: score.sustained_dps,
            carry_gain: score.carry_gain,
        }
    }
}

impl From<Evaluation> for Placement {
    fn from(evaluation: Evaluation) -> Self {
        let items = evaluation.items.into_iter().map(|item| PlacedAt {
            id: item.id,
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
    towers: TowerCatalog,
    packs: Vec<String>,
    recorded: Recorded,
}

impl Placer {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            towers: TowerCatalog::new(catalog)?,
            packs: pack_ids(catalog)?,
            recorded: Recorded::load(),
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

    /// Compares the best candidates with the current order in long simulations.
    pub fn finish(&self, request: &FinishRequest) -> Result<Placements, ApiError> {
        let candidates: Vec<_> = request
            .candidates
            .iter()
            .map(|candidate| Candidate {
                layout: candidate.layout as usize,
                score: candidate.score,
            })
            .collect();
        let tower = &request.setup.tower;
        self.with_search(&request.setup, |search, _| {
            let report = search.finish(&candidates)?;
            let level_known = tower.level.is_some();
            Ok(Placements {
                current: report.current.into(),
                best: report.best.into(),
                notes: notes(
                    &self.towers,
                    &self.recorded,
                    tower,
                    FightSide::Player,
                    level_known,
                ),
            })
        })
    }

    fn with_search<T>(
        &self,
        setup: &PlacementSetup,
        run: impl FnOnce(&Search, &SearchConfig) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        check_day(setup.day)?;
        self.towers.check("tower", &setup.tower)?;
        check_packs(&self.packs, &setup.packs)?;
        let config = SearchConfig {
            rotation_perks: self.towers.options_with(&setup.tower, RunRule::TurnItems),
            ..SearchConfig::default()
        };
        let board = self.board(setup)?;
        let search = Search::new(&board, &self.towers.items, &config)?;
        run(&search, &config)
    }

    fn board(&self, setup: &PlacementSetup) -> Result<Board, ApiError> {
        let tower = &setup.tower;
        let mut board = Board {
            day: setup.day,
            level: tower.level,
            shock_damage: tower.shock_damage,
            packs: setup.packs.clone(),
            perks: tower.perks.clone(),
            ..Board::default()
        };
        let choices = tower.encounters.iter().map(|choice| choice.id.clone());
        board.perks.extend(choices);
        for (index, slot) in tower.slots.iter().enumerate() {
            board.slots[index] = SlotKind::parse(&slot.kind);
            board.slot_stats[index] = slot.value;
        }
        for (slot, item) in tower.items() {
            let snapshot = self.towers.item_snapshot(slot, item)?;
            let known = snapshot.stats;
            let base = &self
                .towers
                .items
                .get(&item.item)
                .expect("checked")
                .star_stats[usize::from(item.star)];
            // Only the values that `ItemStats` cannot hold.
            let further = ["max_charges", "price", "stacks", "ranged"].into_iter();
            let further = further.filter_map(|key| {
                Some(NumericTag {
                    key: key.to_owned(),
                    value: snapshot.stat(key).into_option()?,
                })
            });
            board.items.push(PlacedItem {
                id: item.id,
                slug: item.item.clone(),
                star: item.star,
                slot,
                rotation: item.rotation.map(Into::into),
                stats: ItemStats {
                    cooldown: snapshot.cooldown,
                    damage: snapshot.damage,
                    crit: snapshot.crit_percent,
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
                granted_types: item.types.clone(),
                further_stats: further.chain(snapshot.extra_tags.iter().cloned()).collect(),
            });
        }
        Ok(board)
    }
}
