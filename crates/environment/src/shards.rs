//! Shard potency in Duos.
//!
//! Each player has a potency that starts at 0 and raises what the colored Shards they receive
//! give, see [`PassEffect::amount`](oakentower_model::PassEffect::amount). Passing a colored Shard
//! does not change it.

/// Potency that one Flask of Shards gives the teammate.
pub const FLASK_OF_SHARDS_POTENCY: u32 = 1;

/// Potency that each activation of a Prismatic Shard gives the teammate. `None` for a star level
/// above 3.
pub fn prismatic_shard_potency(star: u8) -> Option<u32> {
    (star <= 3).then(|| u32::from(star) + 1)
}
