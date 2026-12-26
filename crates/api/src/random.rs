use crate::{ApiError, ErrorCode};
use oakentower_rng::{Random, Seeded, Well512};
use serde::{Deserialize, Serialize};

/// WELL512 state of the game: 16 words and the current position from 0 to 15.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomState {
    pub words: [u32; 16],
    pub cursor: u8,
}

impl RandomState {
    pub(crate) fn of(random: &Well512) -> Self {
        let (words, cursor) = random.snapshot();
        Self {
            words,
            cursor: cursor as u8,
        }
    }

    pub(crate) fn restore(&self) -> Result<Well512, ApiError> {
        let invalid = |message| ApiError::new(ErrorCode::InvalidRandomState, message);
        if self.words == [0; 16] {
            return Err(invalid("a random state of zeros only produces zeros"));
        }
        Well512::restore(self.words, self.cursor.into())
            .ok_or_else(|| invalid("the random cursor must be from 0 to 15"))
    }
}

/// Where a simulation takes its randomness from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum RandomInput {
    /// Sample `index` of a seed. A batch with the same seed uses the same samples.
    Seed {
        seed: u32,
        #[serde(default)]
        index: u32,
    },
    /// A known state, e.g. from a recorded game.
    State { words: [u32; 16], cursor: u8 },
}

impl RandomInput {
    pub(crate) fn stream(&self) -> Result<Well512, ApiError> {
        match self {
            Self::Seed { seed, index } => Ok(sample_stream(*seed, *index)),
            Self::State { words, cursor } => RandomState {
                words: *words,
                cursor: *cursor,
            }
            .restore(),
        }
    }
}

/// Independent stream of one sample.
///
/// The seeding of the game has only 65,536 different streams, too few for a large batch.
/// SplitMix64 fills all 512 bits instead.
pub(crate) fn sample_stream(seed: u32, index: u32) -> Well512 {
    let mut source = Seeded(u64::from(seed) << 32 | u64::from(index));
    let words = std::array::from_fn(|_| source.next_u32());
    Well512::restore(words, 0).expect("cursor 0 exists")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn samples_of_neighboring_seeds_and_indices_differ() {
        let mut seen = BTreeSet::new();
        for seed in 0..50 {
            for index in 0..50 {
                seen.insert(*sample_stream(seed, index).words());
            }
        }
        assert_eq!(seen.len(), 2500);
    }

    #[test]
    fn the_stream_of_a_seed_never_changes() {
        // Shared links and saved batches depend on it.
        assert_eq!(sample_stream(0, 0).words()[..2], [0xe220_a839, 0x6e78_9e6a]);
    }
}
