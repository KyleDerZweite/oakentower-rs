/// A rule of the shop and whether shops recorded in the game confirm it.
///
/// For single Lucky Shops, see `LuckyShopDef::seen_in_recorded_shop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub name: &'static str,
    pub confirmed: bool,
}

const fn confirmed(name: &'static str) -> Rule {
    Rule {
        name,
        confirmed: true,
    }
}

const fn assumed(name: &'static str) -> Rule {
    Rule {
        name,
        confirmed: false,
    }
}

/// All rules of this crate. `docs/internals/08_shop.md` has the evidence.
pub const RULES: &[Rule] = &[
    confirmed("order of draws for an ordinary offer"),
    confirmed("pool order of the neutral items and nine packs"),
    confirmed("preference for packs of owned items"),
    confirmed("two extra words per item in a new game session"),
    confirmed("Luck roll and choice of a Lucky Shop from day 8 on"),
    confirmed("the first shop of a day is not lucky"),
    confirmed("order in which frozen offers return on the next day"),
    confirmed("a reroll costs 3 gold"),
    assumed("pool order of Crystal, Frosty, Witch, Storm, Fairy and Duos"),
    assumed("an owned item with stars counts three times"),
    assumed("Lucky Shops before day 8"),
    assumed("the first shop of a day keeps a guaranteed Lucky Reroll"),
    assumed("a guaranteed Lucky Reroll is used up even if Luck hits"),
    assumed("price increase from the 15th paid reroll on"),
    assumed("free and half-price rerolls"),
    assumed("Discount License lowers the reroll price by 1 gold"),
    assumed("sale prices and their rounding"),
    assumed("Stock, Mass Production, Flash Sale and Salesman"),
    assumed("Trick or Treat and present offers"),
    assumed("Deep Freeze and extra copies in a pool"),
];
