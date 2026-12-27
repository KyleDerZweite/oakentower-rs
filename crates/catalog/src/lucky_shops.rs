use crate::error::CatalogError;
use crate::loader::Catalog;
use crate::products::parse_product_ref;
use crate::shop_pools::product_list;
use oakentower_model::ProductRef;
use serde_json::Value;
use std::collections::BTreeMap;

/// Number of the Lucky Shop that only sells a Log.
pub const LOG_SHOP: u8 = 100;

/// How a product is taken from the list of a Lucky Shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListDraw {
    /// Shuffle the list for every offer and take the last product.
    Shuffled,
    /// One uniform pick.
    Choose,
    /// The list has one product and nothing is drawn.
    Single,
}

/// One entry of a build: every entry with several alternatives picks one of them uniformly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildEntry(pub Vec<ProductRef>);

/// Fixed list of offers, handed out from the last entry to the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopBuild {
    pub entries: Vec<BuildEntry>,
    /// Added at the end when the shop has eight offers.
    pub eighth_entry: BuildEntry,
}

/// Where the special offers of a Lucky Shop come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuckySource {
    /// The same roll as in an ordinary shop.
    Regular,
    OwnedItems,
    /// Legendary items of the run.
    LegendaryItems,
    /// One item, drawn once and repeated in every offer.
    OneItem,
    RandomPotions,
    /// Essences of the active packs.
    PackEssences,
    Listed {
        draw: ListDraw,
        products: Vec<ProductRef>,
    },
    /// One of the builds, uniformly.
    Builds(Vec<ShopBuild>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuckySale {
    AllHalfPrice,
    ThreeFree,
}

/// Stat every item of a Lucky Shop has on top of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct LuckyBonus {
    pub stat: String,
    pub amount: f64,
}

/// One Lucky Shop variant from `data/lucky-shops/*/data.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct LuckyShopDef {
    pub id: String,
    pub display_name: String,
    pub number: u8,
    /// Chance in percent of the group this variant is picked from on day 8 and later.
    /// `None` if Luck never picks it.
    pub group_chance: Option<u8>,
    /// Whether Luck can pick it before day 8.
    pub before_day_8: bool,
    /// Only the first offer is special, the others are ordinary.
    pub first_offer_only: bool,
    pub source: LuckySource,
    /// Copies of the item the player gets for the price of one.
    pub copies: u8,
    pub sale: Option<LuckySale>,
    pub bonus: Option<LuckyBonus>,
    /// Whether the variant was seen in a recorded shop.
    pub seen_in_recorded_shop: bool,
    /// Game version for which a static check confirmed the offers, prices and selection.
    pub statically_verified_version: Option<String>,
}

impl LuckyShopDef {
    /// Whether a recorded shop or a static check confirms the variant.
    pub fn is_confirmed(&self) -> bool {
        self.seen_in_recorded_shop || self.statically_verified_version.is_some()
    }
}

/// All Lucky Shop variants, sorted by number.
#[derive(Debug, Clone, Default)]
pub struct TypedLuckyShops {
    shops: BTreeMap<u8, LuckyShopDef>,
}

impl TypedLuckyShops {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let records = catalog
            .collection("lucky-shops")
            .ok_or_else(|| CatalogError::missing_collection("lucky-shops"))?;
        let mut shops = BTreeMap::new();
        for (id, value) in records {
            let def = parse_lucky_shop(id, value)
                .map_err(|msg| CatalogError::invalid_record(format!("lucky shop '{id}'"), msg))?;
            shops.insert(def.number, def);
        }
        Ok(Self { shops })
    }

    pub fn get(&self, number: u8) -> Option<&LuckyShopDef> {
        self.shops.get(&number)
    }

    pub fn iter(&self) -> impl Iterator<Item = &LuckyShopDef> {
        self.shops.values()
    }
}

fn parse_lucky_shop(id: &str, value: &Value) -> Result<LuckyShopDef, String> {
    let number = value["number"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or("invalid number")?;
    let selection = &value["selection"];
    let group_chance = match &selection["chance_percent"] {
        Value::Null => None,
        chance => Some(
            chance
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or("invalid chance_percent")?,
        ),
    };
    let source = match value["source"].as_str().ok_or("missing source")? {
        "regular" => LuckySource::Regular,
        "owned_items" => LuckySource::OwnedItems,
        "legendary_items" => LuckySource::LegendaryItems,
        "one_item" => LuckySource::OneItem,
        "random_potions" => LuckySource::RandomPotions,
        "pack_essences" => LuckySource::PackEssences,
        "listed" => LuckySource::Listed {
            draw: match value["draw"].as_str() {
                Some("shuffled") => ListDraw::Shuffled,
                Some("choose") => ListDraw::Choose,
                Some("single") => ListDraw::Single,
                other => return Err(format!("unknown draw {other:?}")),
            },
            products: product_list(&value["products"])?,
        },
        "builds" => LuckySource::Builds(
            value["builds"]
                .as_array()
                .ok_or("missing builds")?
                .iter()
                .map(parse_build)
                .collect::<Result<_, _>>()?,
        ),
        other => return Err(format!("unknown source '{other}'")),
    };
    Ok(LuckyShopDef {
        id: id.to_owned(),
        display_name: value["display_name"]
            .as_str()
            .ok_or("missing display_name")?
            .to_owned(),
        number,
        group_chance,
        before_day_8: selection["before_day_8"]
            .as_bool()
            .ok_or("missing before_day_8")?,
        first_offer_only: match value["offers"].as_str() {
            Some("first") => true,
            Some("all") => false,
            other => return Err(format!("unknown offers {other:?}")),
        },
        source,
        copies: match &value["copies"] {
            Value::Null => 1,
            copies => copies
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or("invalid copies")?,
        },
        sale: match value["sale"].as_str() {
            None => None,
            Some("all_half_price") => Some(LuckySale::AllHalfPrice),
            Some("three_free") => Some(LuckySale::ThreeFree),
            Some(other) => return Err(format!("unknown sale '{other}'")),
        },
        bonus: match &value["bonus"] {
            Value::Null => None,
            bonus => Some(LuckyBonus {
                stat: bonus["stat"].as_str().ok_or("missing stat")?.to_owned(),
                amount: bonus["amount"].as_f64().ok_or("missing amount")?,
            }),
        },
        seen_in_recorded_shop: value["seen_in_recorded_shop"]
            .as_bool()
            .ok_or("missing seen_in_recorded_shop")?,
        statically_verified_version: match &value["statically_verified_version"] {
            Value::Null => None,
            version => Some(
                version
                    .as_str()
                    .ok_or("invalid statically_verified_version")?
                    .to_owned(),
            ),
        },
    })
}

fn parse_build(value: &Value) -> Result<ShopBuild, String> {
    Ok(ShopBuild {
        entries: value["entries"]
            .as_array()
            .ok_or("missing entries")?
            .iter()
            .map(parse_build_entry)
            .collect::<Result<_, _>>()?,
        eighth_entry: parse_build_entry(&value["eighth_entry"])?,
    })
}

fn parse_build_entry(value: &Value) -> Result<BuildEntry, String> {
    match value.as_str() {
        Some(product) => Ok(BuildEntry(vec![parse_product_ref(product)?])),
        None => product_list(value).map(BuildEntry),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_loads_and_groups_follow_the_day() {
        let catalog = Catalog::load_default().expect("load catalog");
        let shops = TypedLuckyShops::from_catalog(&catalog).expect("parse lucky shops");
        assert_eq!(shops.iter().count(), 36);

        let group = |chance| {
            shops
                .iter()
                .filter(|s| s.group_chance == Some(chance))
                .count()
        };
        assert_eq!((group(25), group(35), group(40)), (8, 11, 14));
        assert_eq!(shops.iter().filter(|s| s.before_day_8).count(), 25);
        let never: Vec<_> = shops
            .iter()
            .filter(|s| s.group_chance.is_none())
            .map(|s| s.number)
            .collect();
        assert_eq!(never, [26, 28, LOG_SHOP]);
    }

    #[test]
    fn recordings_and_static_checks_confirm_variants() {
        let catalog = Catalog::load_default().expect("load catalog");
        let shops = TypedLuckyShops::from_catalog(&catalog).expect("parse lucky shops");
        let numbers = |keep: fn(&LuckyShopDef) -> bool| {
            let kept = shops.iter().filter(|s| keep(s));
            kept.map(|s| s.number).collect::<Vec<_>>()
        };
        assert_eq!(
            numbers(|s| s.seen_in_recorded_shop),
            [1, 4, 6, 8, 9, 11, 13, 19, 22, 24, 28, 35]
        );
        assert_eq!(
            numbers(|s| s.statically_verified_version.as_deref() == Some("v0.6.5.6")),
            [10, 12, 17, 23, 25]
        );
        assert_eq!(numbers(LuckyShopDef::is_confirmed).len(), 17);
    }
}
