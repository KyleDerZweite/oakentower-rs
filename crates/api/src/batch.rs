use crate::ApiError;
use crate::error::in_range;
use crate::random::sample_stream;
use oakentower_rng::Well512;
use serde::{Deserialize, Serialize};

/// Most samples in one block. More samples need more blocks.
pub const MAX_BATCH: u32 = 1_000_000;

/// Samples `offset` to `offset + count - 1` of a seed.
///
/// Every sample has its own random stream, so the blocks of a batch can run in any order, on any
/// number of workers and in any size. A batch result only holds counts: adding those of all blocks
/// gives the result of one large block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchBlock {
    pub seed: u32,
    #[serde(default)]
    pub offset: u32,
    pub count: u32,
}

impl BatchBlock {
    /// One random stream per sample.
    pub(crate) fn streams(self) -> Result<impl Iterator<Item = Well512>, ApiError> {
        in_range("count", self.count, 1, MAX_BATCH)?;
        in_range("offset", self.offset, 0, u32::MAX - self.count)?;
        let samples = self.offset..self.offset + self.count;
        Ok(samples.map(move |index| sample_stream(self.seed, index)))
    }
}
