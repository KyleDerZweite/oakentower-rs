use crate::{Random, Well512};

/// The sixteen words of a state, starting at its cursor, in pairs. Pairs halve the
/// work on targets without vector instructions, such as plain WebAssembly.
type State = [u64; 8];

/// Skips a fixed number of words of [`Well512`] without generating them.
///
/// Every bit of a WELL512 state is the XOR of some bits of an earlier state. So the
/// state after `words` steps is the XOR of one contribution per four bits of the
/// state before, and those contributions are stored here (128 KB).
pub struct Jump {
    words: usize,
    /// Contributions of the 16 values of each group of four bits.
    table: Vec<[State; 16]>,
}

impl Jump {
    /// Costs 512 random words per skipped word, so build it once and reuse it.
    pub fn new(words: usize) -> Self {
        // The later state for a state with a single bit.
        let image = |bit: usize| {
            let mut state = [0; 8];
            state[bit / 64] = 1 << (bit % 64);
            let mut rng = Well512::from_state(&unpaired(&state), 0);
            (0..words).for_each(|_| {
                rng.next_u32();
            });
            paired(&rng.state())
        };
        let group = |group: usize| {
            let mut sums = [[0; 8]; 16];
            for bit in 0..4 {
                let image = image(group * 4 + bit);
                for value in 1 << bit..2 << bit {
                    sums[value] = xor(&sums[value - (1 << bit)], &image);
                }
            }
            sums
        };
        Self {
            words,
            table: (0..128).map(group).collect(),
        }
    }

    fn apply(&self, state: &State) -> State {
        let mut later = [0; 8];
        for (word, groups) in state.iter().zip(self.table.chunks_exact(16)) {
            for (place, sums) in groups.iter().enumerate() {
                later = xor(&later, &sums[(word >> (4 * place)) as usize & 15]);
            }
        }
        later
    }
}

fn xor(a: &State, b: &State) -> State {
    std::array::from_fn(|i| a[i] ^ b[i])
}

fn paired(words: &[u32; 16]) -> State {
    std::array::from_fn(|i| u64::from(words[2 * i]) | u64::from(words[2 * i + 1]) << 32)
}

fn unpaired(state: &State) -> [u32; 16] {
    std::array::from_fn(|i| (state[i / 2] >> (32 * (i % 2))) as u32)
}

impl Well512 {
    /// Same result as calling `next_u32()` as often as the jump skips words.
    pub fn jump(&mut self, jump: &Jump) {
        let cursor = self.cursor().wrapping_sub(jump.words) & 15;
        let state = jump.apply(&paired(&self.state()));
        *self = Self::from_state(&unpaired(&state), cursor);
    }
}

#[test]
fn a_jump_equals_the_same_number_of_words() {
    let mut rng = Well512::seeded(7);
    for words in [0, 1, 15, 16, 37, 640] {
        let jump = Jump::new(words);
        // The extra word after each round moves the cursor through every place.
        for _ in 0..40 {
            let mut skipped = rng.clone();
            skipped.jump(&jump);
            (0..words).for_each(|_| {
                rng.next_u32();
            });
            assert_eq!(skipped, rng);
            rng.next_u32();
        }
    }
}
