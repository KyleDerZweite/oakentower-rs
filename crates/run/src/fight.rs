//! Hands the tower of a run to the combat simulator and reads the result.

use oakentower_catalog::RunRule;
use oakentower_combat::effects::{
    AbilitySupport, NeededInput, TransformPools, ability_support, default_rotation, slot_support,
};
use oakentower_combat::status::BASE_SHOCK_DAMAGE;
use oakentower_combat::{CombatEngine, CombatResult, SideSummary, SimConfig, TowerCombatState};
use oakentower_environment::{OwnedItem, Phase};
use oakentower_model::{Rotation, SlotKind};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, FinalState, InitialState, ItemSnapshot, Observed,
    OutcomeWinner, PrngSnapshot, RecordedStats, Side, SlotSnapshot,
};
use oakentower_rng::Well512;
use std::sync::Arc;

use crate::FightError;
use crate::run::{GameRules, Run};

/// Share of max HP that Heavy Armor gives as Shield at the start of a fight.
///
/// How the game rounds it is not known. Here it is not rounded.
const START_SHIELD_SHARE: f64 = 0.1;

/// What a fight changes in the run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FightResult {
    pub won: bool,
    /// Lasting gains of the player's tower. Items are given by their ID in the run.
    pub gains: SideSummary,
}

impl FightResult {
    /// A result without a simulated fight.
    pub fn without_gains(won: bool) -> Self {
        Self {
            won,
            gains: SideSummary::default(),
        }
    }
}

/// A part of the fight that the simulator leaves out.
#[derive(Debug, Clone, PartialEq)]
pub enum Unsupported {
    /// The ability of this item acts in fights and is missing or incomplete.
    Ability {
        side: Side,
        item: u64,
        slug: String,
        star: u8,
    },
    /// The bonus of this slot acts in fights and is missing.
    Slot {
        side: Side,
        slot: u16,
        kind: SlotKind,
    },
    /// This item of the player gives products, income or progress for its casts, or the new item of
    /// Wild Magic, which [`FightResult::gains`] lacks. Gold is never missing.
    Reward {
        item: u64,
        slug: String,
        star: u8,
        /// How often it was cast in this fight.
        casts: u32,
    },
}

/// A simulated fight.
#[derive(Debug, Clone, PartialEq)]
pub struct FightReport {
    /// Pass it to [`RunAction::SettleFight`](crate::RunAction::SettleFight).
    pub result: FightResult,
    pub outcome: FinalState,
    /// Empty if the simulator covers everything on both boards.
    pub unsupported: Vec<Unsupported>,
}

impl Run {
    /// The player's tower at the start of a fight.
    pub fn board(&self) -> BoardSnapshot {
        let state = &self.state;
        let max_hp = state.max_hp as f64;
        let shield = if state.has_rule(RunRule::FightShield) {
            max_hp * START_SHIELD_SHARE
        } else {
            0.0
        };
        let slots = (0u16..)
            .zip(&state.slots)
            .map(|(index, kind)| SlotSnapshot {
                index,
                slot_kind: Observed::Observed(kind.as_slug().to_owned()),
                ..SlotSnapshot::default()
            });
        // The simulator knows these rules by the perks that give them.
        let perks = [
            (RunRule::HealCanCrit, "perk4"),
            (RunRule::ShieldCanCrit, "perk6"),
        ];
        let perks = perks.into_iter().filter(|(rule, _)| state.has_rule(*rule));
        BoardSnapshot {
            hp: max_hp,
            max_hp,
            shield,
            level: Observed::Observed(state.level),
            shock_damage: Observed::Observed(BASE_SHOCK_DAMAGE + state.shock_damage as f64),
            slots: slots.collect(),
            items: state.items.iter().filter_map(item_snapshot).collect(),
            encounters: Observed::Observed(
                perks.map(|(_, perk)| EncounterChoice::new(perk)).collect(),
            ),
        }
    }

    /// The fight of today against `opponent`, starting with this random state.
    pub fn fight_setup(&self, opponent: &BoardSnapshot, rng: &Well512) -> InitialState {
        let (words, cursor) = rng.snapshot();
        InitialState {
            room_speed: 60,
            speedup: 1,
            day: Observed::Observed(self.state.day),
            encounter_kind: Observed::Unavailable,
            packs: Observed::Observed(self.state.packs.clone()),
            prng: PrngSnapshot {
                words: Observed::Observed(words),
                cursor: Observed::Observed(cursor as u8),
                saved_seed: Observed::Unavailable,
            },
            frame_times: Vec::new(),
            player: self.board(),
            opponent: opponent.clone(),
            particle_carry: Observed::Unavailable,
        }
    }

    /// Simulates the fight of today. The run stays in the fight until the result is settled.
    ///
    /// The fight draws from `rng` and leaves it where the fight ended. After an error, `rng` has
    /// not changed.
    pub fn simulate_fight(
        &self,
        opponent: &BoardSnapshot,
        rules: &GameRules,
        config: SimConfig,
        rng: &mut Well512,
    ) -> Result<FightReport, FightError> {
        if self.state.phase != Phase::Fight {
            return Err(FightError::WrongPhase);
        }
        let config = SimConfig {
            record_events: false,
            ..config
        };
        let initial = self.fight_setup(opponent, rng);
        let items = &rules.environment.items;
        let mut engine = CombatEngine::from_initial(&initial, Some(items), config)?;
        let mut boards = [&initial.player, &initial.opponent].into_iter();
        if boards.any(|board| board.items.iter().any(|item| item.slug == "wild_magic")) {
            let pools = TransformPools::new(&self.state.pools, items)?;
            engine = engine.with_transform_pools(Arc::new(pools));
        }
        if !engine.step_to(config.max_ticks) {
            return Err(FightError::NoWinner);
        }
        let won = match engine.state.winner {
            Some(OutcomeWinner::Player) => true,
            Some(OutcomeWinner::Opponent) => false,
            Some(OutcomeWinner::Draw) | None => return Err(FightError::NoWinner),
        };
        let mut unsupported = unsupported_parts(Side::Player, &engine.state.player);
        unsupported.extend(unsupported_parts(Side::Opponent, &engine.state.opponent));
        unsupported.extend(missing_rewards(&engine.state.player));
        let outcome = CombatResult::final_state_from(&engine.state);
        let gains = engine.summary().player;
        *rng = engine.state.rng.into_stream();
        Ok(FightReport {
            result: FightResult { won, gains },
            outcome,
            unsupported,
        })
    }
}

/// An item on the tower. `None` in the inventory.
fn item_snapshot(owned: &OwnedItem) -> Option<ItemSnapshot> {
    let state = &owned.state;
    let stats = &state.stats;
    let known = Observed::<f64>::Observed;
    let turned = default_rotation(&state.slug).as_u8() + state.quarter_turns;
    Some(ItemSnapshot {
        instance_id: owned.id,
        slug: state.slug.clone(),
        slot_index: state.slot? as u16,
        tier: state.star + 1,
        cooldown: stats.cooldown,
        base_cooldown: stats.cooldown,
        damage: stats.damage,
        crit_percent: stats.crit,
        position: Observed::Unavailable,
        rotation: Observed::from_option(Rotation::from_u8(turned % 4)),
        granted_tags: Observed::Observed(state.granted_tags.clone()),
        stats: RecordedStats {
            shield: known(stats.shield),
            heal: known(stats.heal),
            bleed: known(stats.bleed),
            burn: known(stats.burn),
            poison: known(stats.poison),
            shock: known(stats.shock),
            multicast: known(stats.multicast),
            lifesteal: known(stats.lifesteal),
            charges: Observed::from_option(stats.charges),
            max_charges: Observed::from_option(stats.charges),
            price: known(stats.cost),
            stacks: known(state.stacks),
            ..RecordedStats::default()
        },
        extra_tags: Vec::new(),
    })
}

fn unsupported_parts(side: Side, tower: &TowerCombatState) -> Vec<Unsupported> {
    let items = tower.items.iter().filter(|item| {
        let known = |input| match input {
            NeededInput::Price => item.buy_price.is_some(),
            NeededInput::Level => tower.level.is_some(),
            // A run always knows its pools.
            NeededInput::Pools => true,
        };
        ability_support(&item.slug, item.tier, known) == AbilitySupport::Unmodelled
    });
    let items = items.map(|item| Unsupported::Ability {
        side,
        item: item.instance_id,
        slug: item.slug.clone(),
        star: item.tier,
    });
    let slots = tower.slots.iter();
    let slots = slots.filter(|slot| slot_support(&slot.kind) == AbilitySupport::Unmodelled);
    let slots = slots.map(|slot| Unsupported::Slot {
        side,
        slot: slot.index,
        kind: slot.kind.clone(),
    });
    items.chain(slots).collect()
}

fn missing_rewards(tower: &TowerCombatState) -> impl Iterator<Item = Unsupported> {
    let items = tower.items.iter().filter(|item| {
        // These two act at the start of the fight, without a cast.
        let at_start = matches!(item.slug.as_str(), "cursed_garnet" | "wild_magic");
        rewards_casts(&item.slug, item.tier) && (item.casts > 0 || at_start)
    });
    items.map(|item| Unsupported::Reward {
        item: item.instance_id,
        slug: item.slug.clone(),
        star: item.tier,
        casts: item.casts,
    })
}

/// Items whose casts give something after the fight that the simulator does not return.
fn rewards_casts(slug: &str, star: u8) -> bool {
    match slug {
        "anvil" | "brew_today" | "cauldron" | "coffin" | "conjure_spear" | "crook"
        | "cursed_garnet" | "lucky_clover" | "mimic_rod" | "pandoras_box" | "piggy_bank"
        | "prismatic_shard" | "shard_pouch" | "silver_ring" | "simple_curses" | "wild_magic" => {
            true
        }
        "candle" | "whetstone" => star < 3,
        "hook" => star >= 3,
        "brass_knife" | "midas_diary" => star >= 2,
        _ => false,
    }
}
