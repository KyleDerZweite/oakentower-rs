//! Course of one fight.

use super::{FightSide, item_id};
use oakentower_records::{
    CombatEvent, EventKind, EventPhase, Observed, Side, TickSample, TowerSample,
};
use serde::Serialize;

/// Both towers at the end of a tick.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Vitals {
    pub tick: u32,
    pub player: TowerVitals,
    pub opponent: TowerVitals,
}

/// The debuffs are the stacks on this tower.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TowerVitals {
    pub hp: f64,
    pub max_hp: f64,
    pub shield: f64,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
}

impl From<&TowerSample> for TowerVitals {
    fn from(sample: &TowerSample) -> Self {
        // The simulator fills every field.
        let value = |field: Observed<f64>| field.unwrap_or(0.0);
        Self {
            hp: value(sample.hp),
            max_hp: value(sample.max_hp),
            shield: value(sample.shield),
            bleed: value(sample.bleed),
            burn: value(sample.burn),
            poison: value(sample.poison),
            shock: value(sample.shock),
        }
    }
}

pub(super) fn vitals(ticks: &[TickSample]) -> Vec<Vitals> {
    let mut changes: Vec<Vitals> = Vec::new();
    for sample in ticks {
        let now = Vitals {
            tick: sample.tick,
            player: (&sample.player).into(),
            opponent: (&sample.opponent).into(),
        };
        let same = |last: &Vitals| last.player == now.player && last.opponent == now.opponent;
        if !changes.last().is_some_and(same) {
            changes.push(now);
        }
    }
    changes
}

/// Events of a tick stay in the order in which they happened.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FightEvent {
    pub tick: u32,
    #[serde(flatten)]
    pub kind: FightEventKind,
}

/// `side` owns the item with the ID `item`. `target` is the tower that is hit or healed.
/// Damage is counted before Shield, and `absorbed` is the part that Shield took.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FightEventKind {
    /// One cast.
    Triggered {
        side: FightSide,
        item: u64,
        /// 0 for the first cast of a Multicast chain.
        cast: u16,
        start_of_combat: bool,
    },
    /// More casts follow.
    Multicast {
        side: FightSide,
        item: u64,
        casts: u16,
    },
    Hit {
        side: FightSide,
        item: u64,
        target: FightSide,
        damage: f64,
        absorbed: f64,
        crit: bool,
    },
    ProjectileLaunched {
        side: FightSide,
        item: u64,
        projectile: u64,
        target: FightSide,
    },
    ProjectileHit {
        side: FightSide,
        item: u64,
        projectile: u64,
        target: FightSide,
        damage: f64,
        absorbed: f64,
        crit: bool,
    },
    DebuffApplied {
        side: FightSide,
        item: u64,
        target: FightSide,
        debuff: String,
        stacks: f64,
    },
    DebuffDamage {
        target: FightSide,
        debuff: String,
        damage: f64,
        /// Stacks left afterwards.
        stacks: f64,
    },
    Healed {
        side: FightSide,
        item: u64,
        target: FightSide,
        amount: f64,
    },
    Shielded {
        side: FightSide,
        item: u64,
        target: FightSide,
        amount: f64,
    },
    /// An ability changed HP or Shield in another way. The numbers are the changes.
    Ability {
        side: FightSide,
        /// Catalog ID of the item.
        source: String,
        player_hp: f64,
        player_shield: f64,
        opponent_hp: f64,
        opponent_shield: f64,
    },
    SuddenDeath {
        target: FightSide,
        damage: f64,
    },
    Ended {
        defeated: FightSide,
    },
}

/// `None` for an event of the whole fight.
fn one_side(side: Side) -> Option<FightSide> {
    match side {
        Side::Player => Some(FightSide::Player),
        Side::Opponent => Some(FightSide::Opponent),
        Side::Both | Side::Environment => None,
    }
}

pub(super) fn events(events: &[CombatEvent]) -> Vec<FightEvent> {
    let convert = |event: &CombatEvent| {
        Some(FightEvent {
            tick: event.tick,
            kind: kind(event)?,
        })
    };
    events.iter().filter_map(convert).collect()
}

/// `None` for the random state at the start, which is not an event for viewers.
fn kind(event: &CombatEvent) -> Option<FightEventKind> {
    let owner = one_side(event.side);
    let number = |value: Observed<f64>| value.unwrap_or(0.0);
    let id = |value: Observed<u64>| value.into_option().map(item_id);
    Some(match &event.kind {
        EventKind::Trigger {
            source_instance_id,
            multicast_index,
            ..
        } => FightEventKind::Triggered {
            side: owner?,
            item: id(*source_instance_id)?,
            cast: multicast_index.unwrap_or(0),
            start_of_combat: event.phase == EventPhase::StartOfCombat,
        },
        EventKind::Multicast {
            source_instance_id,
            count,
        } => FightEventKind::Multicast {
            side: owner?,
            item: id(*source_instance_id)?,
            casts: count.unwrap_or(0),
        },
        EventKind::DirectDamage {
            source_instance_id,
            target_side,
            amount,
            is_crit,
            shield_absorbed,
        } => FightEventKind::Hit {
            side: owner?,
            item: id(*source_instance_id)?,
            target: one_side(*target_side)?,
            damage: number(*amount),
            absorbed: number(*shield_absorbed),
            crit: is_crit.unwrap_or(false),
        },
        EventKind::ProjectileSpawn {
            projectile_id,
            source_instance_id,
            target_side,
            ..
        } => FightEventKind::ProjectileLaunched {
            side: owner?,
            item: id(*source_instance_id)?,
            projectile: projectile_id.into_option()?,
            target: one_side(*target_side)?,
        },
        EventKind::ProjectileImpact {
            projectile_id,
            source_instance_id,
            target_side,
            damage,
            is_crit,
            shield_absorbed,
        } => FightEventKind::ProjectileHit {
            side: owner?,
            item: id(*source_instance_id)?,
            projectile: projectile_id.into_option()?,
            target: one_side(*target_side)?,
            damage: number(*damage),
            absorbed: number(*shield_absorbed),
            crit: is_crit.unwrap_or(false),
        },
        EventKind::StatusApply {
            source_instance_id,
            target_side,
            status,
            stacks,
        } => FightEventKind::DebuffApplied {
            side: owner?,
            item: id(*source_instance_id)?,
            target: one_side(*target_side)?,
            debuff: status.clone(),
            stacks: number(*stacks),
        },
        EventKind::StatusTick {
            target_side,
            status,
            stacks,
            amount,
        } => FightEventKind::DebuffDamage {
            target: one_side(*target_side)?,
            debuff: status.clone(),
            damage: number(*amount),
            stacks: number(*stacks),
        },
        EventKind::Heal {
            source_instance_id,
            target_side,
            amount,
        } => FightEventKind::Healed {
            side: owner?,
            item: id(*source_instance_id)?,
            target: one_side(*target_side)?,
            amount: number(*amount),
        },
        EventKind::ShieldGain {
            source_instance_id,
            target_side,
            amount,
        } => FightEventKind::Shielded {
            side: owner?,
            item: id(*source_instance_id)?,
            target: one_side(*target_side)?,
            amount: number(*amount),
        },
        EventKind::SuddenDeathTick {
            target_side,
            damage,
            ..
        } => FightEventKind::SuddenDeath {
            target: one_side(*target_side)?,
            damage: number(*damage),
        },
        EventKind::Custom { note, .. } => {
            let (before, after) = (&event.before, &event.after);
            FightEventKind::Ability {
                side: owner?,
                source: note.clone(),
                player_hp: number(after.player_hp) - number(before.player_hp),
                player_shield: number(after.player_shield) - number(before.player_shield),
                opponent_hp: number(after.opponent_hp) - number(before.opponent_hp),
                opponent_shield: number(after.opponent_shield) - number(before.opponent_shield),
            }
        }
        EventKind::Death { target_side } => FightEventKind::Ended {
            defeated: one_side(*target_side)?,
        },
        // The simulator never reports a cleanse. The debuffs in `vitals` show it.
        EventKind::PrngCheckpoint { .. } | EventKind::Cleanse { .. } => return None,
    })
}
