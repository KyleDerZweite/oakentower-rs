use crate::ShopError;
use crate::lucky::GROUPS;
use oakentower_catalog::{
    Catalog, CatalogError, MIN_RUN_PACKS, ProductDef, TypedLuckyShops, TypedProductCatalog,
    TypedShopPools, UnknownPack,
};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::{Random, draws};
use std::collections::HashMap;

/// Fills `chosen` with distinct random packs from `pools` up to [`MIN_RUN_PACKS`] (8).
///
/// If `chosen` is empty, draws 8 random packs. Duplicate slugs in `chosen` are kept once
/// before counting toward the minimum. If `chosen` already contains at least
/// [`MIN_RUN_PACKS`] distinct packs, no random draws are made and those packs are returned
/// in order.
///
/// Remaining packs are shuffled with [`draws::shuffle`] and appended from the end of the
/// shuffled list. The exact in-game draw order for filling missing packs at run start is
/// not yet confirmed by a recording.
pub fn fill_packs(
    pools: &TypedShopPools,
    chosen: &[impl AsRef<str>],
    rng: &mut impl Random,
) -> Result<Vec<String>, UnknownPack> {
    let mut result = Vec::with_capacity(chosen.len().max(MIN_RUN_PACKS));
    for pack in chosen {
        let slug = pack.as_ref();
        if pools.packs.iter().all(|known| known.pack != slug) {
            return Err(UnknownPack(slug.to_owned()));
        }
        if !result.iter().any(|existing| existing == slug) {
            result.push(slug.to_owned());
        }
    }
    let target = MIN_RUN_PACKS.min(pools.packs.len());
    if result.len() < target {
        let mut remaining: Vec<&str> = pools
            .packs
            .iter()
            .map(|pack| pack.pack.as_str())
            .filter(|slug| !result.iter().any(|existing| existing == slug))
            .collect();
        draws::shuffle(rng, &mut remaining);
        let needed = target - result.len();
        result.extend(remaining.into_iter().rev().take(needed).map(str::to_owned));
    }
    Ok(result)
}

/// Catalog views the shop needs.
#[derive(Debug, Clone)]
pub struct ShopCatalog {
    pub products: TypedProductCatalog,
    pub pools: TypedShopPools,
    pub lucky_shops: TypedLuckyShops,
    pub(crate) early_variants: Vec<u8>,
    pub(crate) group_variants: [Vec<u8>; 3],
    pack_names: Vec<String>,
    item_pack_indices: HashMap<String, Vec<u16>>,
}

impl ShopCatalog {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let products = TypedProductCatalog::from_catalog(catalog)?;
        let pools = TypedShopPools::from_catalog(catalog)?;
        let lucky_shops = TypedLuckyShops::from_catalog(catalog)?;

        let early_variants = lucky_shops
            .iter()
            .filter(|shop| shop.before_day_8)
            .map(|shop| shop.number)
            .collect();
        let group_variants = GROUPS.map(|chance| {
            lucky_shops
                .iter()
                .filter(|shop| shop.group_chance == Some(chance))
                .map(|shop| shop.number)
                .collect()
        });

        let mut pack_names: Vec<String> = Vec::new();
        let mut pack_ids: HashMap<String, u16> = HashMap::new();
        let mut item_pack_indices = HashMap::new();
        for def in products.iter() {
            if def.product.kind != ProductKind::Item {
                continue;
            }
            let mut indices = Vec::new();
            for pack in &def.packs {
                if pack == "Neutral" {
                    continue;
                }
                let id = if let Some(&id) = pack_ids.get(pack.as_str()) {
                    id
                } else {
                    let id = pack_names.len() as u16;
                    pack_names.push(pack.clone());
                    pack_ids.insert(pack.clone(), id);
                    id
                };
                indices.push(id);
            }
            item_pack_indices.insert(def.product.id.clone(), indices);
        }

        Ok(Self {
            products,
            pools,
            lucky_shops,
            early_variants,
            group_variants,
            pack_names,
            item_pack_indices,
        })
    }

    pub(crate) fn product(&self, product: &ProductRef) -> Result<&ProductDef, ShopError> {
        self.products
            .get(product)
            .ok_or_else(|| ShopError::UnknownProduct(product.clone()))
    }

    /// Packs of an item that raise its chance when the player owns items of the same pack.
    pub(crate) fn thematic_packs(
        &self,
        item: &ProductRef,
    ) -> Result<impl Iterator<Item = &str>, ShopError> {
        let def = self.product(item)?;
        Ok(def
            .packs
            .iter()
            .map(String::as_str)
            .filter(|pack| *pack != "Neutral"))
    }

    pub(crate) fn pack_count(&self) -> usize {
        self.pack_names.len()
    }

    pub(crate) fn pack_id(&self, pack: &str) -> Option<u16> {
        self.pack_names
            .iter()
            .position(|name| name == pack)
            .map(|i| i as u16)
    }

    /// Precomputed thematic pack indices for an item slug.
    pub(crate) fn item_pack_indices(&self, item_id: &str) -> Result<&[u16], ShopError> {
        self.item_pack_indices
            .get(item_id)
            .map(Vec::as_slice)
            .ok_or_else(|| ShopError::UnknownProduct(ProductRef::item(item_id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_catalog::RunPools;
    use oakentower_rng::Seeded;
    use std::collections::BTreeSet;

    struct Counting {
        inner: Seeded,
        words: usize,
    }

    impl Random for Counting {
        fn next_u32(&mut self) -> u32 {
            self.words += 1;
            self.inner.next_u32()
        }
    }

    fn shop_pools() -> TypedShopPools {
        let raw = Catalog::load_default().expect("load catalog");
        TypedShopPools::from_catalog(&raw).expect("shop pools")
    }

    #[test]
    fn fill_packs_fills_empty_and_partial_lists_to_eight() {
        let pools = shop_pools();
        let empty: [&str; 0] = [];
        let drawn = fill_packs(&pools, &empty, &mut Seeded(7)).expect("fill empty");
        assert_eq!(drawn.len(), MIN_RUN_PACKS);
        assert_eq!(drawn.iter().collect::<BTreeSet<_>>().len(), MIN_RUN_PACKS);
        assert_eq!(
            drawn,
            fill_packs(&pools, &empty, &mut Seeded(7)).expect("deterministic")
        );
        let run_pools = RunPools::new(&pools, &drawn, false).expect("valid packs");
        assert_eq!(run_pools.essences.len(), MIN_RUN_PACKS);

        let partial = fill_packs(&pools, &["moon", "dark"], &mut Seeded(7)).expect("fill partial");
        assert_eq!(partial.len(), MIN_RUN_PACKS);
        assert_eq!(&partial[..2], ["moon", "dark"]);
        assert_eq!(partial.iter().collect::<BTreeSet<_>>().len(), MIN_RUN_PACKS);

        let deduped = fill_packs(&pools, &["dark", "dark"], &mut Seeded(7)).expect("dedup");
        assert_eq!(deduped.len(), MIN_RUN_PACKS);
        assert_eq!(deduped[0], "dark");
        assert_eq!(deduped.iter().collect::<BTreeSet<_>>().len(), MIN_RUN_PACKS);
    }

    #[test]
    fn fill_packs_keeps_eight_or_more_without_drawing_and_rejects_unknown() {
        let pools = shop_pools();
        let eight: Vec<&str> = pools
            .packs
            .iter()
            .take(MIN_RUN_PACKS)
            .map(|p| p.pack.as_str())
            .collect();
        let mut rng = Counting {
            inner: Seeded(1),
            words: 0,
        };
        let kept = fill_packs(&pools, &eight, &mut rng).expect("keep eight");
        assert_eq!(kept, eight);
        assert_eq!(rng.words, 0);

        let ten: Vec<&str> = pools
            .packs
            .iter()
            .take(10)
            .map(|p| p.pack.as_str())
            .collect();
        let kept = fill_packs(&pools, &ten, &mut rng).expect("keep ten");
        assert_eq!(kept, ten);
        assert_eq!(rng.words, 0);

        let err = fill_packs(&pools, &["dark", "fish"], &mut rng).unwrap_err();
        assert_eq!(err, UnknownPack("fish".to_owned()));
        assert_eq!(rng.words, 0);
    }
}
