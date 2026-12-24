mod item;
mod modifier;
mod self_gain;
mod start_of_combat;
mod support;
mod trigger;

pub use item::{apply_on_crit_effect, apply_on_trigger_effect};
pub use modifier::{default_rotation, is_directional, is_goblin_item};
pub use start_of_combat::{
    StartOfCombatOutcome, apply_start_of_combat_effect, dark_necklace_rounds,
    has_start_of_combat_effect, nightquill_extra_executions, repeats_on_trigger,
};
pub use support::{AbilitySupport, ability_support};
