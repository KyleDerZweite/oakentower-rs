//! Effects that encounters, perks and consumables have on a run.

use oakentower_model::{ItemStats, ProductKind, ProductRef, SlotKind};
use serde::{Deserialize, Deserializer, de::Error};

/// A number of the run that effects add to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStat {
    Gold,
    Income,
    Xp,
    /// XP gained at the start of each day.
    DailyXp,
    MaxHp,
    /// Max HP gained at the start of each day.
    DailyMaxHp,
    /// Up to 10.
    Lives,
    /// Up to 25.
    Luck,
    FreeRerolls,
    /// Free rerolls gained at the start of each day.
    DailyFreeRerolls,
    /// Rerolls at half price.
    CheapRerolls,
    /// Rerolls that are guaranteed to be lucky.
    LuckyRerolls,
    /// Gold taken off the price of every reroll.
    RerollDiscount,
    ShockDamage,
}

/// Permanent change to the stats of an item.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatChange {
    pub cooldown: f64,
    pub damage: f64,
    pub crit: f64,
    pub shield: f64,
    pub heal: f64,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
    pub multicast: f64,
    /// Max charges. Does nothing on an item without charges.
    pub charges: f64,
}

impl StatChange {
    pub fn apply(&self, stats: &mut ItemStats) {
        stats.cooldown += self.cooldown;
        stats.damage += self.damage;
        stats.crit += self.crit;
        stats.shield += self.shield;
        stats.heal += self.heal;
        stats.bleed += self.bleed;
        stats.burn += self.burn;
        stats.poison += self.poison;
        stats.shock += self.shock;
        stats.multicast += self.multicast;
        if let Some(charges) = &mut stats.charges {
            *charges += self.charges;
        }
    }
}

/// Lasting change to how the run works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunRule {
    /// Encounters offer three characters instead of two.
    ThirdEncounterOption,
    /// Chests offer one more item.
    ExtraChestOffer,
    /// The shop shows eight offers instead of seven.
    ExtraShopOffer,
    /// Offers can be on sale.
    ShopSales,
    /// Candy can appear in the shop.
    CandyInShop,
    /// Presents can appear in the shop.
    PresentsInShop,
    /// Single offers can be frozen.
    DeepFreeze,
    /// Items with a direction can be turned.
    TurnItems,
    /// The next shop only has offers on sale. The shop removes it with the first paid reroll.
    FlashSale,
    /// The shops of day 3 contain only one item. Two rerolls keep the rule.
    MassProduction,
    /// The first item bought comes with a plain copy.
    CopyFirstPurchase,
    /// From day 7, two items with 2 stars merge once.
    MergeTwoStarsOnce,
    HealCanCrit,
    ShieldCanCrit,
    /// Each fight starts with 10% of max HP as Shield.
    FightShield,
    /// A Value Potion at the start of each day.
    DailyValuePotion,
    /// Goblets also gain damage equal to their sell value.
    MidasGoblets,
    /// The Dragon's Hoard shop opens on day 10.
    DragonsHoard,
}

/// What a discovery offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryPool {
    RareItems,
    LegendaryItems,
    /// Items of the Type that most owned items have.
    MostOwnedType,
    RegularPotions,
    /// Goobert, Pan, Lucky Clover, Banana and Piggy Bank.
    BackpackItems,
}

/// Part of an encounter that happens outside of the rules of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideEvent {
    /// Minigame that earns gold.
    FruitGame,
    /// Wheel that costs 8 gold, and 3 more after each spin.
    PrizeWheel,
    /// Trades rating points now for rating points on day 23.
    RatingTrade,
    /// Two random Witch items. How they are drawn is not known.
    WitchItems,
}

/// One effect on a run.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunEffect {
    Add {
        stat: RunStat,
        amount: i32,
    },
    SetLives {
        amount: u8,
    },
    /// Changes max HP by a percentage of the current max HP.
    MaxHpPercent {
        percent: i32,
    },
    /// Gains an item with extra stats and Types.
    Item {
        item: String,
        #[serde(default)]
        star: u8,
        #[serde(default)]
        stats: StatChange,
        #[serde(default)]
        types: Vec<String>,
        /// Number of random Types it gains in addition.
        #[serde(default)]
        random_types: u8,
    },
    /// Gains `count` potions, candies or chests.
    Product {
        #[serde(deserialize_with = "product")]
        product: ProductRef,
        #[serde(default = "one")]
        count: u8,
    },
    /// Draws `count` products from a list, each one with the same chance.
    RandomProducts {
        #[serde(deserialize_with = "products")]
        from: Vec<ProductRef>,
        #[serde(default = "one")]
        count: u8,
    },
    /// Gains a random item of a rarity from the item pool of the run.
    PoolItem {
        rarity: String,
        #[serde(default)]
        star: u8,
    },
    /// Turns free slots into slots with a bonus.
    Slot {
        #[serde(deserialize_with = "slot")]
        slot: SlotKind,
        #[serde(default = "one")]
        count: u8,
    },
    /// Turns every free slot into a random one from the list.
    FillSlots {
        #[serde(deserialize_with = "slots")]
        from: Vec<SlotKind>,
    },
    /// Offers a choice between products.
    Discover {
        pool: DiscoveryPool,
        #[serde(default)]
        stats: StatChange,
        /// The chosen item stays locked until an effect unlocks it.
        #[serde(default)]
        locked: bool,
    },
    UnlockItems,
    /// Changes every owned item, or only those with one of the Types in `any_type`.
    ChangeAll {
        stats: StatChange,
        #[serde(default)]
        any_type: Vec<String>,
    },
    /// Changes the chosen item, which needs one of the Types in `any_type` if there are any.
    ChangeTarget {
        #[serde(default)]
        stats: StatChange,
        #[serde(default)]
        types: Vec<String>,
        #[serde(default)]
        any_type: Vec<String>,
    },
    /// Pays gold to raise the chosen item by one star, up to 2 stars.
    UpgradeTarget {
        cost: u32,
        rarities: Vec<String>,
    },
    /// Marks the chosen item with 2 stars. It gets its third star on day 11.
    Wish,
    /// Adds copies of an item to the item pool of the run.
    AddToPool {
        item: String,
        count: u8,
    },
    /// Pays gold to choose one of two random blessings.
    ChooseBlessing {
        cost: u32,
    },
    /// Opens a shop with potions. With `steal`, one of them is free and nothing is for sale.
    PotionShop {
        steal: bool,
    },
    Rule {
        rule: RunRule,
    },
    SideEvent {
        event: SideEvent,
    },
}

impl RunEffect {
    /// Whether the player has to choose an owned item.
    pub fn needs_target(&self) -> bool {
        matches!(
            self,
            Self::ChangeTarget { .. } | Self::UpgradeTarget { .. } | Self::Wish
        )
    }
}

fn one() -> u8 {
    1
}

fn parse_product(text: &str) -> Result<ProductRef, String> {
    let (collection, id) = text
        .split_once('/')
        .ok_or_else(|| format!("'{text}' is not a product"))?;
    [
        ProductKind::Item,
        ProductKind::Potion,
        ProductKind::Candy,
        ProductKind::Chest,
        ProductKind::Present,
    ]
    .into_iter()
    .find(|kind| kind.collection() == collection)
    .map(|kind| ProductRef::new(kind, id))
    .ok_or_else(|| format!("unknown collection '{collection}'"))
}

fn parse_slot(text: &str) -> Result<SlotKind, String> {
    match SlotKind::parse(text) {
        SlotKind::Unknown(_) | SlotKind::Normal => Err(format!("unknown slot '{text}'")),
        kind => Ok(kind),
    }
}

fn product<'de, D: Deserializer<'de>>(de: D) -> Result<ProductRef, D::Error> {
    parse_product(&String::deserialize(de)?).map_err(D::Error::custom)
}

fn products<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<ProductRef>, D::Error> {
    let list = Vec::<String>::deserialize(de)?;
    list.iter()
        .map(|text| parse_product(text).map_err(D::Error::custom))
        .collect()
}

fn slot<'de, D: Deserializer<'de>>(de: D) -> Result<SlotKind, D::Error> {
    parse_slot(&String::deserialize(de)?).map_err(D::Error::custom)
}

fn slots<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<SlotKind>, D::Error> {
    let list = Vec::<String>::deserialize(de)?;
    list.iter()
        .map(|text| parse_slot(text).map_err(D::Error::custom))
        .collect()
}
