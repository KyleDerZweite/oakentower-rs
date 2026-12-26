use crate::error::CatalogError;
use crate::loader::Catalog;
use crate::value;
use oakentower_model::{ProductKind, ProductRef};
use serde_json::Value;
use std::collections::BTreeMap;

/// One entry of a present's pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentReward {
    pub product: ProductRef,
    /// Replaces `product` once the run has upgraded it, e.g. Goblet to Midas' Goblet.
    pub upgraded: Option<ProductRef>,
}

/// Reward that joins the pool only if a roll of `0..=roll_max` is lower than `below`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalReward {
    pub product: ProductRef,
    pub below: u32,
    pub roll_max: u32,
}

/// Where a present takes its offers from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresentContents {
    /// Fixed pool in game order, then the conditional rewards in roll order.
    Pool {
        base: Vec<PresentReward>,
        additions: Vec<ConditionalReward>,
    },
    /// One roll picks the item rarity whose shop pool is used. Each entry is equally likely.
    RarityRoll(Vec<String>),
}

/// Typed definition of a present loaded from `data/presents/*/data.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct PresentDef {
    pub id: String,
    pub display_name: String,
    /// Price in the shop.
    pub price: f64,
    /// Gold for selling the present unopened.
    pub sell_price: f64,
    /// Number of offers without perks.
    pub offers: usize,
    pub contents: PresentContents,
}

/// Typed catalog of presents.
#[derive(Debug, Clone, Default)]
pub struct TypedPresentCatalog {
    presents: BTreeMap<String, PresentDef>,
}

impl TypedPresentCatalog {
    /// Parse all presents. Every reward must point to an existing record.
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let records = catalog
            .collection("presents")
            .ok_or_else(|| CatalogError::missing_collection("presents"))?;
        let presents = records
            .iter()
            .map(|(id, record)| {
                let def = parse_present(catalog, id, record)
                    .map_err(|msg| CatalogError::invalid_record(format!("present '{id}'"), msg))?;
                Ok((id.clone(), def))
            })
            .collect::<Result<_, CatalogError>>()?;
        Ok(Self { presents })
    }

    pub fn load_default() -> Result<Self, CatalogError> {
        Self::from_catalog(&Catalog::load_default()?)
    }

    pub fn get(&self, id: &str) -> Option<&PresentDef> {
        self.presents.get(id)
    }

    /// All presents, sorted by slug.
    pub fn iter(&self) -> impl Iterator<Item = &PresentDef> {
        self.presents.values()
    }
}

fn parse_present(catalog: &Catalog, id: &str, record: &Value) -> Result<PresentDef, String> {
    let contents = if record.get("rarity_by_roll").is_some() {
        let rarities = value::strings(record, "rarity_by_roll")?;
        if rarities.is_empty() {
            return Err("rarity_by_roll is empty".to_owned());
        }
        PresentContents::RarityRoll(rarities)
    } else {
        let base = value::array(record, "base_pool")?
            .iter()
            .map(|entry| parse_reward(catalog, entry))
            .collect::<Result<_, _>>()?;
        let additions = match record.get("conditional_additions") {
            None => Vec::new(),
            Some(_) => value::array(record, "conditional_additions")?
                .iter()
                .map(|entry| {
                    Ok(ConditionalReward {
                        product: parse_reward(catalog, &entry["reward"])?.product,
                        below: value::count(entry, "below")?,
                        roll_max: value::count(entry, "roll_max")?,
                    })
                })
                .collect::<Result<_, String>>()?,
        };
        PresentContents::Pool { base, additions }
    };
    Ok(PresentDef {
        id: id.to_owned(),
        display_name: value::text(record, "display_name")?,
        price: value::amount(record, "price")?,
        sell_price: value::amount(record, "sell_price")?,
        offers: value::count(record, "offers")? as usize,
        contents,
    })
}

fn parse_reward(catalog: &Catalog, entry: &Value) -> Result<PresentReward, String> {
    let kind = match entry["kind"].as_str() {
        Some("item") => ProductKind::Item,
        Some("potion") => ProductKind::Potion,
        Some("candy") => ProductKind::Candy,
        other => return Err(format!("unknown reward kind {other:?}")),
    };
    Ok(PresentReward {
        product: value::product(catalog, kind, &value::text(entry, "id")?)?,
        upgraded: match entry.get("upgraded_id") {
            None => None,
            Some(_) => Some(value::product(
                catalog,
                kind,
                &value::text(entry, "upgraded_id")?,
            )?),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(id: &str) -> (Vec<PresentReward>, Vec<ConditionalReward>) {
        let presents = TypedPresentCatalog::load_default().expect("load presents");
        match &presents.get(id).expect(id).contents {
            PresentContents::Pool { base, additions } => (base.clone(), additions.clone()),
            PresentContents::RarityRoll(_) => panic!("{id} has no fixed pool"),
        }
    }

    #[test]
    fn pool_sizes_and_conditional_rewards() {
        let sizes = [
            ("green_present", 15),
            ("shiny_present", 10),
            ("special_present", 14),
            ("fragile_present", 12),
            ("purple_present", 20),
            ("blue_present", 21),
            ("red_present", 23),
        ];
        for (id, size) in sizes {
            assert_eq!(pool(id).0.len(), size, "{id}");
        }
        let rolls = |id| -> Vec<(String, u32, u32)> {
            pool(id)
                .1
                .into_iter()
                .map(|a| (a.product.id, a.below, a.roll_max))
                .collect()
        };
        assert_eq!(
            rolls("blue_present"),
            [
                ("phantom_brew".to_owned(), 70, 100),
                ("royal_drops".to_owned(), 40, 100)
            ]
        );
        assert_eq!(
            rolls("red_present"),
            [("crownforge_brew".to_owned(), 20, 100)]
        );
        assert!(rolls("purple_present").is_empty());
    }

    #[test]
    fn disputed_rewards_match_the_maintained_version() {
        let has = |id: &str, slug: &str| pool(id).0.iter().any(|r| r.product.id == slug);
        for absent in ["dread", "healers_oath", "novice_blade", "phantom_brew"] {
            assert!(!has("blue_present", absent), "{absent}");
        }
        assert!(has("red_present", "blazing_bull"));
        assert!(has("red_present", "wildfire"));
        assert!(!has("red_present", "crownforge_brew"));
        assert!(has("purple_present", "arcane_essence"));
    }

    #[test]
    fn leftover_package_rolls_four_rarities() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        let leftover = presents.get("leftover_package").unwrap();
        assert_eq!(
            leftover.contents,
            PresentContents::RarityRoll(
                ["Common", "Rare", "Epic", "Legendary"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        assert_eq!((leftover.offers, leftover.sell_price), (3, 15.0));
    }
}
