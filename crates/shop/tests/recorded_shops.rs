//! Shops recorded in the game with their random state.
//!
//! `state` is the random state right before the first draw: the first offer at the
//! start of a day, the payment for a reroll. `owned` is the tower without stars, the
//! pouch was not recorded. `inferred_packs` lists owned items that the recording
//! lacks and that the offers require.

use oakentower_catalog::Catalog;
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::Well512;
use oakentower_shop::{
    Offer, OwnedItem, RerollCredits, RunPools, Shop, ShopCatalog, ShopContext, ShopModifiers,
    TypeReads,
};
use serde_json::Value;

struct Recordings {
    catalog: ShopCatalog,
    fixture: Value,
}

impl Recordings {
    fn load() -> Self {
        let raw = Catalog::load_default().expect("load catalog");
        Self {
            catalog: ShopCatalog::from_catalog(&raw).expect("shop catalog"),
            fixture: serde_json::from_str(include_str!("recorded_shops.json"))
                .expect("valid fixture"),
        }
    }

    fn list(&self, name: &str) -> &[Value] {
        self.fixture[name].as_array().expect("recordings")
    }

    fn pools(&self, recorded: &Value) -> RunPools {
        RunPools::new(&self.catalog.pools, &texts(&recorded["packs"]), false).expect("run pools")
    }

    fn owned(&self, recorded: &Value) -> Vec<OwnedItem> {
        let mut owned: Vec<String> = texts(&recorded["owned"])
            .into_iter()
            .map(str::to_owned)
            .collect();
        if recorded["inferred_packs"].is_array() {
            let packs = texts(&recorded["inferred_packs"]);
            owned.extend(packs.into_iter().map(|p| self.item_of_pack(p)));
        }
        owned
            .into_iter()
            .map(|item| OwnedItem { item, star: 0 })
            .collect()
    }

    /// An unstarred item that belongs to this pack only.
    fn item_of_pack(&self, pack: &str) -> String {
        let def =
            self.catalog.products.iter().find(
                |def| matches!(def.packs.as_slice(), [only] if only.eq_ignore_ascii_case(pack)),
            );
        def.expect("item with one pack").product.id.clone()
    }

    fn context<'a>(
        &'a self,
        recorded: &Value,
        pools: &'a RunPools,
        owned: &'a [OwnedItem],
    ) -> ShopContext<'a> {
        ShopContext {
            catalog: &self.catalog,
            pools,
            level: recorded["level"].as_i64().expect("level") as i32,
            day: recorded["day"].as_u64().expect("day") as u32,
            owned,
            modifiers: ShopModifiers::default(),
        }
    }
}

fn texts(value: &Value) -> Vec<&str> {
    let list = value.as_array().expect("list");
    list.iter().map(|v| v.as_str().expect("text")).collect()
}

fn state(recorded: &Value) -> Well512 {
    let state = &recorded["state"];
    let words: Vec<u32> = state["words"]
        .as_array()
        .expect("words")
        .iter()
        .map(|w| w.as_u64().expect("word") as u32)
        .collect();
    let cursor = state["cursor"].as_u64().expect("cursor") as usize;
    Well512::restore(words.try_into().expect("16 words"), cursor).expect("valid state")
}

fn assert_offers(offers: &[Offer], recorded: &Value, context: &str) {
    let offers: Vec<_> = offers
        .iter()
        .map(|o| (o.product.id.as_str(), o.price))
        .collect();
    let expected: Vec<_> = recorded["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .map(|o| (o[0].as_str().expect("slug"), o[1].as_f64().expect("price")))
        .collect();
    assert_eq!(offers, expected, "{context}");
}

#[test]
fn day_start_shops_match_exactly() {
    let recordings = Recordings::load();
    let mut shops = 0;
    for (index, run) in recordings.list("runs").iter().enumerate() {
        let pools = recordings.pools(run);
        let mut reads = if run["new_session"] == true {
            TypeReads::new_session()
        } else {
            TypeReads::complete()
        };
        for recorded in run["shops"].as_array().expect("shops") {
            let owned = recordings.owned(recorded);
            let ctx = recordings.context(recorded, &pools, &owned);
            let shop = Shop::open_day(&mut state(recorded), &ctx, &mut reads, Vec::new())
                .expect("open shop");
            assert_offers(
                shop.offers(),
                recorded,
                &format!("run {index} day {}", ctx.day),
            );
            shops += 1;
        }
    }
    assert_eq!(shops, 57);
}

#[test]
fn rerolls_match_from_the_payment_to_the_last_offer() {
    let recordings = Recordings::load();
    let (mut ordinary, mut lucky) = (0, Vec::new());
    for (index, recorded) in recordings.list("rerolls").iter().enumerate() {
        let pools = recordings.pools(recorded);
        let owned = recordings.owned(recorded);
        let ctx = recordings.context(recorded, &pools, &owned);
        let mut reads = TypeReads::complete();
        let mut rng = state(recorded);
        let mut shop =
            Shop::open_day(&mut rng.clone(), &ctx, &mut reads, Vec::new()).expect("open shop");

        // Luck hits if the roll is below it, so these are the tightest values.
        let roll = recorded["luck_roll"].as_u64().expect("roll") as u32;
        let expected = recorded["lucky_shop"].as_u64().map(|n| n as u8);
        let luck = roll + u32::from(expected.is_some());
        let result = shop
            .reroll(
                &mut rng,
                &ctx,
                &mut reads,
                &mut RerollCredits::default(),
                luck,
            )
            .expect("reroll");
        assert_eq!(result.lucky_shop, expected, "reroll {index}");
        assert_offers(shop.offers(), recorded, &format!("reroll {index}"));
        match expected {
            Some(number) => lucky.push(number),
            None => ordinary += 1,
        }
    }
    lucky.sort_unstable();
    assert_eq!((ordinary, lucky), (27, vec![8, 9, 13, 19, 24, 24, 24, 35]));
}

#[test]
fn frozen_offers_return_in_reverse_order() {
    let recordings = Recordings::load();
    for (index, recorded) in recordings.list("frozen_starts").iter().enumerate() {
        let pools = recordings.pools(recorded);
        let owned = recordings.owned(recorded);
        let ctx = recordings.context(recorded, &pools, &owned);
        let frozen = texts(&recorded["frozen"])
            .into_iter()
            .map(|text| {
                let (collection, id) = text.split_once('/').expect("product");
                let kind = [ProductKind::Item, ProductKind::Potion]
                    .into_iter()
                    .find(|kind| kind.collection() == collection)
                    .expect("known collection");
                ProductRef::new(kind, id)
            })
            .collect();
        let shop = Shop::open_day(
            &mut state(recorded),
            &ctx,
            &mut TypeReads::complete(),
            frozen,
        )
        .expect("open shop");
        assert_offers(shop.offers(), recorded, &format!("frozen start {index}"));
    }
}
