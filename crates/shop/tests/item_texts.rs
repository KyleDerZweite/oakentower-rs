//! The shop has no hook for items that react to rerolls or purchases, because no
//! item does. A new game version with such a text fails here.

use oakentower_catalog::Catalog;

#[test]
fn no_item_reacts_to_a_reroll_or_a_purchase() {
    let catalog = Catalog::load_default().expect("load catalog");
    let items = catalog.collection("items").expect("items");
    let mut mentions = Vec::new();
    for (id, item) in items {
        for text in item["abilities"].as_object().into_iter().flatten() {
            let text = text.1.as_str().unwrap_or_default().to_lowercase();
            if ["reroll", "purchase", "buy", "bought", "shop"]
                .iter()
                .any(|word| text.contains(word))
            {
                mentions.push(id.as_str());
            }
        }
    }
    mentions.sort_unstable();
    mentions.dedup();
    // Lucky Clover and Silver Ring give rerolls in a fight, Blue Shard when it is passed.
    assert_eq!(mentions, ["blue_shard", "lucky_clover", "silver_ring"]);
}
