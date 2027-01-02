//! Item pools of a setup, shared by shops and loot.

use crate::error::in_range;
use crate::{ApiError, ErrorCode, Product};
use oakentower_catalog::{RunPools, TypedProductCatalog, TypedShopPools};
use oakentower_model::ProductRef;
use serde::{Deserialize, Serialize};

/// Extra copies of an item in its pool, which make it more likely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemCopies {
    pub item: String,
    pub count: u8,
    /// Rarity of the pool. If left out, that of the item. The items of a Backpack Chest have no
    /// pool of their own and join `Epic`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
}

pub(crate) fn check_packs(pools: &TypedShopPools, packs: &[String]) -> Result<(), ApiError> {
    for (index, pack) in packs.iter().enumerate() {
        if pools.packs.iter().all(|known| known.pack != *pack) {
            return Err(ApiError::new(
                ErrorCode::UnknownPack,
                format!("unknown pack '{pack}'"),
            ));
        }
        if packs[..index].contains(pack) {
            return Err(ApiError::new(
                ErrorCode::DuplicatePack,
                format!("pack '{pack}' is listed twice"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn run_pools(
    products: &TypedProductCatalog,
    pools: &TypedShopPools,
    packs: &[String],
    duos: bool,
    extra_copies: &[ItemCopies],
) -> Result<RunPools, ApiError> {
    check_packs(pools, packs)?;
    let mut run = RunPools::new(pools, packs, duos)
        .map_err(|err| ApiError::new(ErrorCode::UnknownPack, err.to_string()))?;
    in_range("number of extra_copies", extra_copies.len(), 0, 1000)?;
    for copies in extra_copies {
        let product = ProductRef::item(&copies.item);
        let def = products
            .get(&product)
            .ok_or_else(|| unknown_product(&product))?;
        let rarity = def.rarity.as_deref().unwrap_or_default();
        let added = match &copies.pool {
            None => run.add_copies(&copies.item, rarity, copies.count),
            Some(pool) => RunPools::rarity_index(pool).is_some_and(|index| {
                run.items[index].extend((0..copies.count).map(|_| product.clone()));
                true
            }),
        };
        if !added {
            return Err(ApiError::new(
                ErrorCode::NoShopPool,
                format!("'{}' has a rarity without a shop pool", copies.item),
            ));
        }
    }
    Ok(run)
}

/// The product if the catalog has it.
pub(crate) fn known(
    product: &Product,
    products: &TypedProductCatalog,
) -> Result<ProductRef, ApiError> {
    let product = ProductRef::from(product);
    match products.get(&product) {
        Some(_) => Ok(product),
        None => Err(unknown_product(&product)),
    }
}

pub(crate) fn unknown_product(product: &ProductRef) -> ApiError {
    ApiError::new(
        ErrorCode::UnknownProduct,
        format!("unknown product '{product}'"),
    )
}
