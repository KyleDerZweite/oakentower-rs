//! Runtime combat state structures for the frame loop.

pub mod fight;
pub mod item;
pub mod projectile;
pub mod random;
pub mod tower;

pub use fight::CombatState;
pub use item::{CombatItem, CombatItemProfile, ProjectileProfile};
pub use projectile::CombatProjectile;
pub use tower::TowerCombatState;
