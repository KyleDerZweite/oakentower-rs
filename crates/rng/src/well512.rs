use crate::Random;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Well512 {
    words: [u32; 16],
    cursor: usize,
}

impl Well512 {
    /// Seeds WELL512 using `seed_shifted`, right-shifting each 32-bit LCG step by 16.
    pub fn seeded(seed: u32) -> Self {
        Self::seed_shifted(seed)
    }

    /// Seeds WELL512 by right-shifting by 16 on each LCG step.
    pub fn seed_shifted(mut seed: u32) -> Self {
        // The shifted value also feeds the next iteration.
        let words = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3) >> 16;
            seed
        });
        Self { words, cursor: 0 }
    }

    /// Seeds WELL512 by clearing bit 31 (`& 0x7fff_ffff`) on each LCG step.
    pub fn seed_masked(mut seed: u32) -> Self {
        let words = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3) & 0x7fff_ffff;
            seed
        });
        Self { words, cursor: 0 }
    }

    pub fn restore(words: [u32; 16], cursor: usize) -> Option<Self> {
        (cursor < words.len()).then_some(Self { words, cursor })
    }

    pub fn snapshot(&self) -> ([u32; 16], usize) {
        (self.words, self.cursor)
    }

    /// Undoes the last `next_u32()` call and returns the word it had produced.
    pub fn previous_u32(&mut self) -> u32 {
        let j = self.cursor;
        let i = (j + 1) & 15;
        let out = self.words[j];
        let c = self.words[i];
        let y = self.words[(i + 13) & 15];
        let z = self.words[(i + 9) & 15];
        let b = z ^ (z >> 11);
        let a = c ^ b;
        let shifted = a ^ y ^ (y << 15);
        self.words[i] = shifted ^ (shifted << 16);
        let mixed = out ^ (((b << 10) ^ a) << 18) ^ ((c << 5) & 0xda442d24) ^ c ^ a;
        // Solves previous = mixed ^ (previous << 2), two bits per round.
        self.words[j] = (0..16).fold(mixed, |previous, _| mixed ^ (previous << 2));
        self.cursor = i;
        out
    }

    /// The words starting at the cursor.
    pub(crate) fn state(&self) -> [u32; 16] {
        std::array::from_fn(|i| self.words[(self.cursor + i) & 15])
    }

    pub(crate) fn from_state(state: &[u32; 16], cursor: usize) -> Self {
        let words = std::array::from_fn(|i| state[i.wrapping_sub(cursor) & 15]);
        Self { words, cursor }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn words(&self) -> &[u32; 16] {
        &self.words
    }
}

impl Random for Well512 {
    #[inline]
    fn next_u32(&mut self) -> u32 {
        let i = self.cursor & 15;
        let x = self.words[i];
        let y = self.words[(i + 13) & 15];
        let z = self.words[(i + 9) & 15];
        let a = ((x << 1) ^ y) << 15 ^ y ^ x;
        let b = z ^ (z >> 11);
        let c = a ^ b;
        self.words[i] = c;
        self.cursor = (i + 15) & 15;
        let previous = self.words[self.cursor];
        let out =
            previous ^ ((((b << 10) ^ a) << 16 ^ previous) << 2) ^ ((c << 5) & 0xda442d24) ^ c ^ a;
        self.words[self.cursor] = out;
        out
    }
}

#[test]
fn reference_stream_across_wrap_and_restore() {
    let mut r = Well512::seeded(42);
    let expected = [
        513189732, 1578891830, 2273723768, 3277979449, 3202350501, 3350917736, 3215504494,
        3746839900, 2353495352, 2366096457, 2526486843, 260563182, 3024230204, 958321111,
        1698105465, 1374022433, 1608421260, 1834492577, 2579490355, 947973327,
    ];
    for n in expected {
        assert_eq!(r.next_u32(), n);
    }
    let (words, index) = r.snapshot();
    assert!(Well512::restore(words, 16).is_none());
    let mut restored = Well512::restore(words, index).unwrap();
    for _ in 0..64 {
        assert_eq!(restored.next_u32(), r.next_u32());
    }
}

#[test]
fn stepping_back_restores_every_state_and_word() {
    let mut rng = Well512::seeded(42);
    // The first words of a fresh seed have few bits, so start from a mixed state.
    for _ in 0..40 {
        rng.next_u32();
    }
    let start = rng.clone();
    let mut history = Vec::new();
    for _ in 0..100 {
        let before = rng.clone();
        history.push((before, rng.next_u32()));
    }
    for (before, word) in history.into_iter().rev() {
        assert_eq!(rng.previous_u32(), word);
        assert_eq!(rng, before);
    }
    assert_eq!(rng, start);
}

#[test]
fn seed_variants_and_accessors() {
    let shifted = Well512::seed_shifted(42);
    assert_eq!(shifted, Well512::seeded(42));
    assert_eq!(shifted.cursor(), 0);
    assert_eq!((*shifted.words(), shifted.cursor()), shifted.snapshot());

    let mut masked = Well512::seed_masked(42);
    assert_eq!(masked.cursor(), 0);
    assert_ne!(masked.words(), shifted.words());

    // Verify exact LCG recurrence: (x * 0x343fd + 0x269ec3) & 0x7fff_ffff
    let mut x = 42u32;
    let mut expected_words = [0u32; 16];
    for slot in &mut expected_words {
        x = x.wrapping_mul(0x343fd).wrapping_add(0x269ec3) & 0x7fff_ffff;
        *slot = x;
    }
    assert_eq!(masked.words(), &expected_words);
    assert!(masked.words().iter().all(|w| w & 0x8000_0000 == 0));

    let _ = masked.next_u32();
    assert_eq!(masked.cursor(), 15);
    assert_eq!((*masked.words(), masked.cursor()), masked.snapshot());

    let restored = Well512::restore(*masked.words(), masked.cursor()).unwrap();
    assert_eq!(restored, masked);
}
