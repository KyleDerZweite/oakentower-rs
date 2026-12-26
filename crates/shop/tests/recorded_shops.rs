//! Shops at the start of a day, recorded in the game with their random state.
//!
//! `state` is the random state right before the first offer. `owned` is the tower
//! without stars, the pouch was not recorded. `inferred_packs` lists owned items
//! that the recording lacks and that the offers require.

use oakentower_catalog::Catalog;
use oakentower_model::ProductRef;
use oakentower_rng::Well512;
use oakentower_shop::{
    OwnedItem, RunPools, Shop, ShopCatalog, ShopContext, ShopModifiers, TypeReads,
};
use serde_json::Value;

fn texts(value: &Value) -> Vec<&str> {
    let list = value.as_array().expect("list");
    list.iter().map(|v| v.as_str().expect("text")).collect()
}

fn state(value: &Value) -> Well512 {
    let words: Vec<u32> = value["words"]
        .as_array()
        .expect("words")
        .iter()
        .map(|w| w.as_u64().expect("word") as u32)
        .collect();
    let cursor = value["cursor"].as_u64().expect("cursor") as usize;
    Well512::restore(words.try_into().expect("16 words"), cursor).expect("valid state")
}

/// An unstarred item that belongs to this pack only.
fn item_of_pack(catalog: &ShopCatalog, pack: &str) -> String {
    let def = catalog
        .products
        .iter()
        .find(|def| matches!(def.packs.as_slice(), [only] if only.eq_ignore_ascii_case(pack)));
    def.expect("item with one pack").product.id.clone()
}

#[test]
fn recorded_day_start_shops_match_exactly() {
    let raw = Catalog::load_default().expect("load catalog");
    let catalog = ShopCatalog::from_catalog(&raw).expect("shop catalog");
    let fixture: Value =
        serde_json::from_str(include_str!("recorded_shops.json")).expect("valid fixture");

    let mut shops = 0;
    for (run_index, run) in fixture["runs"].as_array().unwrap().iter().enumerate() {
        let pools = RunPools::new(&catalog, &texts(&run["packs"]), false).expect("run pools");
        let mut reads = if run["new_session"] == true {
            TypeReads::new_session()
        } else {
            TypeReads::complete()
        };
        for recorded in run["shops"].as_array().unwrap() {
            let mut owned: Vec<String> = texts(&recorded["owned"])
                .into_iter()
                .map(str::to_owned)
                .collect();
            if recorded["inferred_packs"].is_array() {
                let packs = texts(&recorded["inferred_packs"]);
                owned.extend(packs.into_iter().map(|p| item_of_pack(&catalog, p)));
            }
            let owned: Vec<_> = owned
                .into_iter()
                .map(|item| OwnedItem { item, star: 0 })
                .collect();
            let day = recorded["day"].as_u64().unwrap() as u32;
            let ctx = ShopContext {
                catalog: &catalog,
                pools: &pools,
                level: recorded["level"].as_i64().unwrap() as i32,
                day,
                owned: &owned,
                modifiers: ShopModifiers::default(),
            };
            let mut rng = state(&recorded["state"]);
            let shop = Shop::open_day(&mut rng, &ctx, &mut reads, Vec::new()).expect("shop");

            let offers: Vec<_> = shop
                .offers()
                .iter()
                .map(|o| (o.product.clone(), o.price, o.on_sale))
                .collect();
            let expected: Vec<_> = recorded["offers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| {
                    let item = ProductRef::item(o[0].as_str().unwrap());
                    (item, o[1].as_f64().unwrap(), false)
                })
                .collect();
            assert_eq!(offers, expected, "run {run_index} day {day}");
            shops += 1;
        }
    }
    assert_eq!(shops, 57);
}
