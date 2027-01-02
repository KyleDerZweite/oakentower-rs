//! Combat mechanics, frame engine, and `.otfr` replay adapter.

pub mod accounting;
pub mod accuracy;
pub mod config;
pub mod effects;
pub mod fixture;
pub mod mechanics;
pub mod quirks;
pub mod replay;
pub mod resolver;
pub mod result;
pub mod seeds;
pub mod setup;
pub mod state;
pub mod status;
pub mod timeline;
pub mod trace;
pub mod visuals;

pub use accounting::{
    CombatSummary, FightReward, ItemRewardPool, ItemTotals, ItemTransform, PermanentGain,
    PermanentStats, PotionRewardPool, SideSummary, SourceDamage,
};
pub use accuracy::{Accuracy, HpAccuracy};
pub use config::{DEFAULT_MAX_TICKS, SimConfig};
pub use fixture::{observation_to_fight_record, verify_observation, verify_observation_file};
pub use quirks::{GameQuirk, QuirkInfo, QuirkSet};
pub use replay::{CombatReplaySimulator, verify_otfr_file, verify_otfr_file_with_catalog};
pub use resolver::CombatEngine;
pub use result::CombatResult;
pub use seeds::{Estimate, SeedSummary, simulate_seeds};
pub use setup::SetupError;
pub use state::{
    CombatItem, CombatItemProfile, CombatProjectile, CombatState, ProjectileProfile,
    TowerCombatState,
};
pub use visuals::particle_carry;
