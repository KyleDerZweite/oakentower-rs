//! Draws that the rules of a run share.

use oakentower_rng::{Random, draws::shuffle};

/// Mixes a copy of the list and takes its last entry.
pub(crate) fn shuffled_last<T: Clone>(rng: &mut impl Random, list: &[T]) -> Option<T> {
    let mut list = list.to_vec();
    shuffle(rng, &mut list);
    list.pop()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::Counting;

    #[test]
    fn a_shuffle_uses_sixteen_words_per_entry() {
        let mut rng = Counting::new(7);
        let mut list = [1, 2, 3, 4, 5, 6];
        shuffle(&mut rng, &mut list);
        assert_eq!(rng.words, 96);
        list.sort_unstable();
        assert_eq!(list, [1, 2, 3, 4, 5, 6]);

        assert_eq!(shuffled_last::<u8>(&mut rng, &[]), None);
        assert_eq!(rng.words, 96);
        assert_eq!(shuffled_last(&mut rng, &[9]), Some(9));
        assert_eq!(rng.words, 112);
    }
}
