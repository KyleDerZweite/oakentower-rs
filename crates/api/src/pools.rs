//! Item pools of a setup, shared by shops and loot.

use crate::error::in_range;
use crate::{ApiError, ErrorCode};
use oakentower_catalog::{RunPools, TypedProductCatalog, TypedShopPools};
use oakentower_model::ProductRef;
use serde::{Deserialize, Serialize};

/// Extra copies of an item in its pool, which make it more likely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemCopies {
    pub item: String,
    pub count: u8,
}

pub(crate) fn run_pools(
    products: &TypedProductCatalog,
    pools: &TypedShopPools,
    packs: &[String],
    duos: bool,
    extra_copies: &[ItemCopies],
) -> Result<RunPools, ApiError> {
    if let Some(repeated) = (1..packs.len()).find(|i| packs[..*i].contains(&packs[*i])) {
        return Err(ApiError::new(
            ErrorCode::DuplicatePack,
            format!("pack '{}' is listed twice", packs[repeated]),
        ));
    }
    let mut run = RunPools::new(pools, packs, duos)
        .map_err(|err| ApiError::new(ErrorCode::UnknownPack, err.to_string()))?;
    in_range("number of extra_copies", extra_copies.len(), 0, 1000)?;
    for copies in extra_copies {
        let product = ProductRef::item(&copies.item);
        let def = products
            .get(&product)
            .ok_or_else(|| unknown_product(&product))?;
        let rarity = def.rarity.as_deref().unwrap_or_default();
        if !run.add_copies(&copies.item, rarity, copies.count) {
            return Err(ApiError::new(
                ErrorCode::NoShopPool,
                format!("'{}' has a rarity without a shop pool", copies.item),
            ));
        }
    }
    Ok(run)
}

pub(crate) fn unknown_product(product: &ProductRef) -> ApiError {
    ApiError::new(
        ErrorCode::UnknownProduct,
        format!("unknown product '{product}'"),
    )
}
