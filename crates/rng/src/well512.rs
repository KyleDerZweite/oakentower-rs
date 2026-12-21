use crate::Random;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Well512 {
    words: [u32; 16],
    cursor: usize,
}

impl Well512 {
    pub fn seeded(mut seed: u32) -> Self {
        // The shifted value also feeds the next iteration.
        let words = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3) >> 16;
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
}

impl Random for Well512 {
    fn next_u32(&mut self) -> u32 {
        let i = self.cursor;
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
