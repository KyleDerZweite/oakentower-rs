//! Simulates fights between two towers or against the Oak.

mod batch;
mod support;
mod trace;

pub use batch::{FightBatchRequest, FightSample, FightTally, MAX_FIGHTS, SampleSide, SideTally};
pub use support::{Coverage, FightSupport, MissingInput, SupportNote, SupportRequest, TowerPart};
pub(crate) use support::{Known, Recorded, needed_input, notes};
pub use trace::{FightEvent, FightEventKind, TowerVitals, Vitals};

use crate::error::in_range;
use crate::pools::{ItemCopies, run_pools};
use crate::rules::{RuleInfo, assumed, confirmed};
use crate::tower::{TowerCatalog, check_day, check_packs, pack_ids, unknown};
use crate::{ApiError, ErrorCode, RandomInput, RandomState, Request, Tower};
use oakentower_catalog::{Catalog, RunPools, TypedProductCatalog, TypedShopPools};
use oakentower_combat::effects::TransformPools;
use oakentower_combat::{
    CombatEngine, CombatResult, CombatSummary, DEFAULT_MAX_TICKS, GameQuirk, PermanentStats,
    QuirkSet, SideSummary, SimConfig,
};
use oakentower_records::{BoardSnapshot, InitialState, Observed, OutcomeWinner, PrngSnapshot};
use oakentower_rng::Well512;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Frame rate settings of the game.
const FRAME_RATES: [u32; 3] = [60, 90, 120];

/// Recorded fights and open points: `docs/internals/03_fixtures.md` and the issue tracker.
/// Unintended behavior has its own list, `GameQuirk`.
const RULES: &[RuleInfo] = &[
    confirmed("cooldowns, hits, Shield, Heal and debuffs at 2x speed"),
    confirmed("Sudden Death at 2x speed"),
    confirmed("the Oak takes damage until the tower falls"),
    assumed("fights at 1x speed"),
    assumed("one hit distance per kind of projectile, whatever slot it comes from"),
    assumed("the extra bolts of an Artillery Slot"),
    assumed("random Types come from the packs of the run first"),
    assumed("rounding of the cooldown that Fairy Orb takes off"),
    assumed("the items Wild Magic creates and their first tick"),
    assumed("copies of an item on both towers act from the lowest ID to the highest"),
];

/// Everything that decides a fight except its randomness.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FightSetup {
    /// Day of the run. Slot bonuses grow with it, and no tower contains it.
    pub day: u16,
    pub player: Tower,
    pub opponent: Opponent,
    /// Speed setting of the game, 1 or 2. It changes results, because timers count whole frames.
    #[serde(default = "normal_speed")]
    pub speed: u8,
    /// Frame rate setting of the game: 60, 90 or 120. It changes results for the same reason.
    #[serde(default = "normal_fps")]
    pub fps: u32,
    /// Slugs of the active packs. Only Wild Magic and items that give random Types read them.
    #[serde(default)]
    pub packs: Vec<String>,
    /// Whether the run is in Duos, which has other neutral items. Only Wild Magic reads it.
    #[serde(default)]
    pub duos: bool,
    /// Extra copies in the item pools of the run. Only Wild Magic reads them.
    #[serde(default)]
    pub extra_copies: Vec<ItemCopies>,
    /// IDs of game quirks to leave out. The game has all of them.
    #[serde(default)]
    pub disabled_quirks: Vec<String>,
}

pub(crate) const fn normal_speed() -> u8 {
    1
}

pub(crate) const fn normal_fps() -> u32 {
    60
}

pub(crate) fn check_fps(fps: u32) -> Result<(), ApiError> {
    if FRAME_RATES.contains(&fps) {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::OutOfRange,
        format!("fps must be 60, 90 or 120, got {fps}"),
    ))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Opponent {
    Tower {
        tower: Box<Tower>,
    },
    /// Takes damage until the player falls. The player always wins.
    // Braces, because serde accepts unknown fields next to a plain variant.
    Oak {},
}

impl Opponent {
    fn tower(&self) -> Option<&Tower> {
        match self {
            Self::Tower { tower } => Some(tower),
            Self::Oak {} => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FightRequest {
    pub setup: FightSetup,
    pub random: RandomInput,
}

impl Request for FightRequest {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FightSide {
    Player,
    Opponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Winner {
    Player,
    Opponent,
    /// Nobody won within 120 seconds. The simulator stops there.
    Draw,
}

/// One simulated fight.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FightTrace {
    pub winner: Winner,
    /// Both towers fell at once, which counts as a win for the player.
    pub tie_breaker: bool,
    /// Length of the fight. A second on screen has `fps` ticks at both speeds.
    pub ticks: u32,
    pub player: SideResult,
    pub opponent: SideResult,
    /// State before the first tick (0) and after every tick that changed it.
    pub vitals: Vec<Vitals>,
    pub events: Vec<FightEvent>,
    /// Random state after the fight.
    pub random: RandomState,
}

/// A tower after the fight.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SideResult {
    /// Below 1 for a fallen tower. Negative numbers are overkill, or the damage to the Oak.
    pub hp: f64,
    pub shield: f64,
    #[serde(flatten)]
    pub totals: SideTotals,
}

/// What a tower did and gained. In a batch, every number is a sum over the fights.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SideTotals {
    /// Damage of all items, before Shield. Sudden Death is not included.
    pub damage: f64,
    /// Lasting gains of the tower.
    pub max_hp_gain: f64,
    pub shock_damage_gain: f64,
    pub gold_gain: f64,
    /// In slot order.
    pub items: Vec<ItemTotals>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemTotals {
    /// [`TowerItem::id`](crate::TowerItem::id)
    pub id: u64,
    /// The item of the request, also if Wild Magic replaced it.
    pub item: String,
    pub damage: ItemDamage,
    /// Lasting changes of the stats. A negative cooldown is a faster item. Always 0 for an item
    /// that Wild Magic replaced.
    pub gains: ItemGains,
}

/// Damage before Shield, with overkill.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct ItemDamage {
    /// Hits, without the share of Bleed.
    pub direct: f64,
    /// Added to any friendly hit by the Bleed this item applied.
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct ItemGains {
    pub cooldown: f64,
    pub damage: f64,
    pub crit: f64,
    pub shield: f64,
    pub heal: f64,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
    pub multicast: f64,
}

impl From<PermanentStats> for ItemGains {
    fn from(gain: PermanentStats) -> Self {
        Self {
            cooldown: gain.cooldown,
            damage: gain.damage,
            crit: gain.crit,
            shield: gain.shield,
            heal: gain.heal,
            bleed: gain.bleed,
            burn: gain.burn,
            poison: gain.poison,
            shock: gain.shock,
            multicast: gain.multicast,
        }
    }
}

/// The simulator looks IDs up on both towers together. Doubling them keeps their order and makes
/// them unique, so two towers can use the same IDs.
pub(crate) fn instance_id(side: FightSide, id: u64) -> u64 {
    2 * id + u64::from(side == FightSide::Opponent)
}

pub(crate) fn item_id(instance_id: u64) -> u64 {
    instance_id / 2
}

impl SideTotals {
    fn of(tower: Option<&Tower>, side: FightSide, summary: &SideSummary) -> Self {
        let items = tower.into_iter().flat_map(Tower::items).map(|(_, item)| {
            let id = instance_id(side, item.id);
            let mut sources = summary.damage_by_source.iter();
            let damage = sources.find(|source| source.instance_id == id);
            let mut gains = summary.permanent_gains.iter();
            let gain = gains.find(|gain| gain.instance_id == id);
            ItemTotals {
                id: item.id,
                item: item.item.clone(),
                damage: damage.map_or_else(ItemDamage::default, |source| ItemDamage {
                    direct: source.direct,
                    bleed: source.bleed,
                    burn: source.burn,
                    poison: source.poison,
                    shock: source.shock,
                }),
                gains: gain.map_or_else(ItemGains::default, |gain| gain.delta.into()),
            }
        });
        Self {
            damage: summary.total_damage(),
            max_hp_gain: summary.max_hp_gain,
            shock_damage_gain: summary.shock_damage_gain,
            gold_gain: summary.gold_gain,
            items: items.collect(),
        }
    }
}

/// End of a fight in the types of this crate.
struct Ending {
    winner: Winner,
    tie_breaker: bool,
    ticks: u32,
    player: SideResult,
    opponent: SideResult,
}

impl Ending {
    fn new(setup: &FightSetup, result: &CombatResult, summary: &CombatSummary) -> Self {
        let end = &result.outcome;
        let side = |tower, side, hp: Observed<f64>, shield: Observed<f64>, summary| SideResult {
            hp: hp.unwrap_or(0.0),
            shield: shield.unwrap_or(0.0),
            totals: SideTotals::of(tower, side, summary),
        };
        Self {
            winner: match end.winner {
                Observed::Observed(OutcomeWinner::Player) => Winner::Player,
                Observed::Observed(OutcomeWinner::Opponent) => Winner::Opponent,
                Observed::Observed(OutcomeWinner::Draw) | Observed::Unavailable => Winner::Draw,
            },
            tie_breaker: end.tie_breaker_used.unwrap_or(false),
            ticks: end.final_tick.unwrap_or(0),
            player: side(
                Some(&setup.player),
                FightSide::Player,
                end.player_hp,
                end.player_shield,
                &summary.player,
            ),
            opponent: side(
                setup.opponent.tower(),
                FightSide::Opponent,
                end.opponent_hp,
                end.opponent_shield,
                &summary.opponent,
            ),
        }
    }
}

/// A checked setup, ready for any number of fights.
pub(crate) struct Prepared {
    pub initial: InitialState,
    config: SimConfig,
    /// Items Wild Magic can create, if it is on a tower and the packs are known.
    transform_pools: Option<Arc<TransformPools>>,
}

/// The fight simulator.
#[derive(Debug, Clone)]
pub struct Fight {
    pub(crate) towers: TowerCatalog,
    pub(crate) packs: Vec<String>,
    products: TypedProductCatalog,
    pools: TypedShopPools,
    pub(crate) recorded: Recorded,
}

impl Fight {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            towers: TowerCatalog::new(catalog)?,
            packs: pack_ids(catalog)?,
            products: TypedProductCatalog::from_catalog(catalog)?,
            pools: TypedShopPools::from_catalog(catalog)?,
            recorded: Recorded::load(),
        })
    }

    pub fn rules() -> &'static [RuleInfo] {
        RULES
    }

    /// Simulates one fight with everything that happened in it.
    pub fn run(&self, request: &FightRequest) -> Result<FightTrace, ApiError> {
        let mut prepared = self.prepare(&request.setup, true)?;
        let random = request.random.stream()?;
        let (result, summary) = self.simulate(&mut prepared, &random)?;
        let end = Ending::new(&request.setup, &result, &summary);
        Ok(FightTrace {
            winner: end.winner,
            tie_breaker: end.tie_breaker,
            ticks: end.ticks,
            player: end.player,
            opponent: end.opponent,
            vitals: trace::vitals(&result.ticks),
            events: trace::events(&result.events),
            random: RandomState::of(&result.random),
        })
    }

    fn simulate(
        &self,
        prepared: &mut Prepared,
        random: &Well512,
    ) -> Result<(CombatResult, CombatSummary), ApiError> {
        Ok(self.engine(prepared, random)?.run_with_summary())
    }

    /// A fight before its first tick.
    pub(crate) fn engine(
        &self,
        prepared: &mut Prepared,
        random: &Well512,
    ) -> Result<CombatEngine, ApiError> {
        let (words, cursor) = random.snapshot();
        prepared.initial.prng = PrngSnapshot {
            words: Observed::Observed(words),
            cursor: Observed::Observed(cursor as u8),
            saved_seed: Observed::Unavailable,
        };
        let items = Some(&self.towers.items);
        let mut engine = CombatEngine::from_initial(&prepared.initial, items, prepared.config)
            .map_err(|err| ApiError::new(ErrorCode::InvalidInput, err.to_string()))?;
        if let Some(pools) = &prepared.transform_pools {
            engine = engine.with_transform_pools(Arc::clone(pools));
        }
        Ok(engine)
    }

    fn check(&self, setup: &FightSetup) -> Result<(QuirkSet, RunPools), ApiError> {
        check_day(setup.day)?;
        in_range("speed", setup.speed, 1, 2)?;
        check_fps(setup.fps)?;
        self.towers.check("player", &setup.player)?;
        if let Some(tower) = setup.opponent.tower() {
            self.towers.check("opponent", tower)?;
        }
        check_packs(&self.packs, &setup.packs)?;
        let pools = self.run_pools(setup)?;
        let mut quirks = QuirkSet::default();
        for id in &setup.disabled_quirks {
            let quirk = GameQuirk::from_slug(id);
            let quirk = quirk.ok_or_else(|| unknown(ErrorCode::UnknownQuirk, "quirk", id))?;
            quirks = quirks.without(quirk);
        }
        Ok((quirks, pools))
    }

    fn run_pools(&self, setup: &FightSetup) -> Result<RunPools, ApiError> {
        let FightSetup {
            packs,
            duos,
            extra_copies,
            ..
        } = setup;
        run_pools(&self.products, &self.pools, packs, *duos, extra_copies)
    }

    /// `None` if no tower has Wild Magic or the packs are missing.
    fn transform_pools(
        &self,
        setup: &FightSetup,
        run_pools: &RunPools,
    ) -> Result<Option<Arc<TransformPools>>, ApiError> {
        let towers = [Some(&setup.player), setup.opponent.tower()];
        let mut items = towers.into_iter().flatten().flat_map(Tower::items);
        if setup.packs.is_empty() || !items.any(|(_, item)| item.item == "wild_magic") {
            return Ok(None);
        }
        let pools = TransformPools::new(run_pools, &self.towers.items)
            .map_err(|err| ApiError::new(ErrorCode::InvalidInput, err.to_string()))?;
        Ok(Some(Arc::new(pools)))
    }

    /// A tower as the simulator takes it, with IDs that are unique across both sides.
    pub(crate) fn board(&self, tower: &Tower, side: FightSide) -> Result<BoardSnapshot, ApiError> {
        self.towers.board(tower, |id| instance_id(side, id))
    }

    pub(crate) fn prepare(
        &self,
        setup: &FightSetup,
        record_events: bool,
    ) -> Result<Prepared, ApiError> {
        let (quirks, run_pools) = self.check(setup)?;
        let (kind, opponent) = match setup.opponent.tower() {
            Some(tower) => ("pvp", self.board(tower, FightSide::Opponent)?),
            // The Oak starts at 0 HP without items.
            None => ("the_oak", BoardSnapshot::default()),
        };
        let packs = (!setup.packs.is_empty()).then(|| setup.packs.clone());
        Ok(Prepared {
            transform_pools: self.transform_pools(setup, &run_pools)?,
            initial: InitialState {
                room_speed: setup.fps,
                speedup: setup.speed,
                day: Observed::Observed(setup.day),
                encounter_kind: Observed::Observed(kind.to_owned()),
                packs: packs.into(),
                prng: PrngSnapshot::default(),
                frame_times: Vec::new(),
                player: self.board(&setup.player, FightSide::Player)?,
                opponent,
                particle_carry: Observed::Unavailable,
            },
            config: SimConfig {
                max_ticks: DEFAULT_MAX_TICKS / normal_fps() * setup.fps,
                record_events,
                quirks,
                ..SimConfig::default()
            },
        })
    }
}
