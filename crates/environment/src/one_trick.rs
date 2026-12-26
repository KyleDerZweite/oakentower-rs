//! Discovery of an item of the Type that most owned items have.

use oakentower_model::ProductRef;
use oakentower_rng::{Random, draws};

use crate::Rules;
use crate::effects::Context;
use crate::state::RunState;

/// Thematic Types in the order the draw between tied Types uses.
const TIE_ORDER: [&str; 14] = [
    "Moon", "Arcane", "Fairy", "Flame", "Holy", "Witch", "Crystal", "Goblin", "Frosty", "Storm",
    "Dark", "Dragon", "Vampire", "Elven",
];

impl RunState {
    /// The thematic Types that most owned items have, in [`TIE_ORDER`]. Empty if no item has one.
    ///
    /// A Type that a merged item got from several copies counts once per copy.
    fn most_owned_types(&self, rules: &Rules) -> Vec<&'static str> {
        let count = |name: &str| -> usize {
            let items = self.items.iter().map(|item| {
                let def = rules.items.get(&item.state.slug);
                let own = def.into_iter().flat_map(|def| &def.packs);
                let types = own.chain(&item.state.granted_tags);
                types.filter(|own| own.eq_ignore_ascii_case(name)).count()
            });
            items.sum()
        };
        let counts = TIE_ORDER.map(|name| (name, count(name)));
        let most = counts.iter().map(|(_, count)| *count).max().unwrap_or(0);
        let winners = counts
            .iter()
            .filter(|(_, count)| *count > 0 && *count == most);
        winners.map(|(name, _)| *name).collect()
    }
}

impl<R: Random> Context<'_, R> {
    /// Items of the Type that most owned items have, from Common to Legendary.
    ///
    /// The draw between tied Types takes 2 words, also with a single winner. Without any
    /// thematic Type, nothing is drawn and the neutral items of solo runs are used.
    pub fn most_owned_type_items(&mut self) -> Vec<ProductRef> {
        let types = self.state.most_owned_types(self.rules);
        let pools = &self.rules.shop_pools;
        let items = if types.is_empty() {
            &pools.neutral
        } else {
            let pick = types[draws::int_up_to(self.rng, types.len() as i64 - 1) as usize];
            let mut packs = pools.packs.iter();
            packs
                .find(|pool| pool.pack.eq_ignore_ascii_case(pick))
                .map_or(&pools.neutral, |pool| &pool.items)
        };
        items.concat()
    }
}
