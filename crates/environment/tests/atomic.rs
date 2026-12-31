//! Atomic action boundaries and stable item identities.
//!
//! Every test here starts from a valid run and then injects a fault at a point
//! after draws, ID allocation or state mutation. A failed action must leave the
//! whole [`RunState`], the random stream and `next_id` exactly as they were
//! before the action, and the next action must behave like on a control that
//! never tried the failed one.
//!
//! The faults use only public fields of the state, the same way other tests set
//! gold, day, pools or phase directly. They are impossible game states, used on
//! purpose to reach a deep error.

use std::cell::Cell;
use std::rc::Rc;

use oakentower_catalog::Catalog;
use oakentower_environment::{
    Action, Pending, Phase, Purchase, Rules, RunError, RunSetup, RunState, Target, WheelPrize,
};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_rng::{Random, Well512};

const PACKS: [&str; 2] = ["dark", "moon"];

fn rules() -> Rules {
    Rules::from_catalog(&Catalog::load_default().expect("catalog")).expect("rules")
}

fn setup() -> RunSetup {
    RunSetup {
        packs: PACKS.map(str::to_owned).to_vec(),
        ..RunSetup::default()
    }
}

/// Counts every word drawn through clones that share the same counter.
///
/// `RunState::apply` draws on an internal clone of the stream. The shared cell
/// still records those draws after the action rolled the stream back, so a test
/// can prove that the failure happened after a draw.
#[derive(Clone)]
struct CountingRng {
    inner: Well512,
    draws: Rc<Cell<u64>>,
}

impl CountingRng {
    fn new(seed: u32) -> Self {
        Self {
            inner: Well512::seeded(seed),
            draws: Rc::new(Cell::new(0)),
        }
    }

    fn words(&self) -> u64 {
        self.draws.get()
    }

    fn reset_words(&self) {
        self.draws.set(0);
    }
}

impl Random for CountingRng {
    fn next_u32(&mut self) -> u32 {
        self.draws.set(self.draws.get() + 1);
        self.inner.next_u32()
    }
}

struct Harness {
    rules: Rules,
    state: RunState,
    rng: CountingRng,
}

impl Harness {
    fn new(seed: u32) -> Self {
        let rules = rules();
        let mut rng = CountingRng::new(seed);
        let state = RunState::new(setup(), &rules, &mut rng).expect("start");
        // The draws of `RunState::new` are setup, not part of an action.
        rng.reset_words();
        Self { rules, state, rng }
    }

    fn item(&mut self, slug: &str, star: u8) -> u64 {
        self.state
            .add_item(slug, star, &self.rules)
            .expect("known item")
    }

    fn product(&mut self, product: ProductRef) -> u64 {
        self.state.add_product(product)
    }

    fn potion(&mut self, id: &str) -> u64 {
        self.product(ProductRef::potion(id))
    }

    /// Replaces every rarity pool with one unknown item, so the next
    /// transformation draws and then fails its catalog lookup.
    fn corrupt_item_pools(&mut self) {
        let ghost = vec![ProductRef::item("ghost_item")];
        self.state.pools.items = [ghost.clone(), ghost.clone(), ghost.clone(), ghost];
    }

    fn apply(&mut self, action: Action) -> Result<(), RunError> {
        self.state.apply(action, &self.rules, &mut self.rng)
    }

    /// Applies the action and asserts the full rollback contract.
    fn assert_atomic_failure(&mut self, action: Action, expected: RunError) {
        let state_before = self.state.clone();
        let stream_before = self.rng.inner.clone();
        self.rng.reset_words();
        let error = self
            .apply(action)
            .expect_err("the injected fault must fail the action");
        assert_eq!(error, expected, "{action:?}");
        assert_eq!(self.state, state_before, "state changed after {action:?}");
        assert_eq!(
            self.rng.inner, stream_before,
            "random stream changed after {action:?}"
        );
    }
}

fn purchase(slug: &str, copies: u8) -> Purchase {
    Purchase {
        product: ProductRef::item(slug),
        star: 0,
        copies,
        price: 1,
        bonus: Default::default(),
    }
}

/// A transformation draws a replacement from its pool and only then looks the
/// result up. With a pool of unknown ids the action fails after the draw. The
/// clone-and-commit boundary must restore the stream and every id.
#[test]
fn a_failure_after_a_transformation_draw_restores_everything() {
    let mut fault = Harness::new(11);
    let target = fault.item("stake", 0);
    let potion = fault.potion("morph_vial");
    fault.corrupt_item_pools();

    let state_before = fault.state.clone();
    let stream_before = fault.rng.inner.clone();
    fault.rng.reset_words();
    let error = fault
        .apply(Action::Use {
            product: potion,
            target: Target::Item(target),
        })
        .expect_err("unknown replacement");
    assert!(
        matches!(&error, RunError::UnknownRecord(id) if id == "ghost_item"),
        "{error:?}"
    );
    assert!(
        fault.rng.words() > 0,
        "the failure must happen after a draw"
    );
    assert_eq!(fault.state, state_before);
    assert_eq!(fault.rng.inner, stream_before);
    // The potion was not consumed and the target kept its id.
    assert!(fault.state.item(target).is_some());
    assert!(fault.state.products.iter().any(|p| p.id == potion));

    // The failed action leaves no residue: the next valid action gives the same
    // result as on a control that never attempted the transformation.
    let mut control = Harness::new(11);
    let control_target = control.item("stake", 0);
    let control_potion = control.potion("morph_vial");
    control.corrupt_item_pools();
    assert_eq!(control_target, target);
    assert_eq!(control_potion, potion);

    let store = Action::Store { item: target };
    fault.apply(store).expect("store after failure");
    let control_store = Action::Store {
        item: control_target,
    };
    control.apply(control_store).expect("store on control");
    assert_eq!(fault.state, control.state);
    assert_eq!(fault.rng.inner, control.rng.inner);
}

/// A whole new day allocates Pandora copies, merges them, pays income and draws
/// encounters before a Wild Slot transformation fails. All of it is one
/// transaction: the failed fight settlement leaves the morning unstarted.
#[test]
fn a_failure_late_in_the_new_day_rolls_back_allocations_and_draws() {
    let mut fault = Harness::new(23);
    let pandora_item = fault.item("stake", 0);
    fault.state.slots[0] = SlotKind::Pandora;
    fault.state.pandora_copies[0] = 2;
    fault.state.item_mut(pandora_item).expect("item").state.slot = Some(0);
    let wild_item = fault.item("bone_club", 0);
    fault.state.slots[1] = SlotKind::Wild;
    fault.state.item_mut(wild_item).expect("item").state.slot = Some(1);
    fault.corrupt_item_pools();
    fault.state.phase = Phase::Fight;

    let state_before = fault.state.clone();
    let stream_before = fault.rng.inner.clone();
    fault.rng.reset_words();
    let error = fault
        .apply(Action::FinishFight { won: true })
        .expect_err("the Wild Slot transformation fails");
    assert!(
        matches!(&error, RunError::UnknownRecord(id) if id == "ghost_item"),
        "{error:?}"
    );
    assert!(
        fault.rng.words() > 0,
        "the morning draws before the failure"
    );
    assert_eq!(fault.state, state_before);
    assert_eq!(fault.rng.inner, stream_before);
    // The allocated Pandora copies and their merge are gone with the transaction.
    assert_eq!(fault.state.next_id, state_before.next_id);
    assert_eq!(fault.state.day, 1);
    assert_eq!(fault.state.items.len(), 2);

    // The same setup with valid pools runs the whole morning and merges the
    // Pandora copies, proving the fault run reached the late Wild Slot step.
    let mut control = Harness::new(23);
    let control_pandora = control.item("stake", 0);
    control.state.slots[0] = SlotKind::Pandora;
    control.state.pandora_copies[0] = 2;
    control.state.item_mut(control_pandora).unwrap().state.slot = Some(0);
    let control_wild = control.item("bone_club", 0);
    control.state.slots[1] = SlotKind::Wild;
    control.state.item_mut(control_wild).unwrap().state.slot = Some(1);
    control.state.phase = Phase::Fight;
    control
        .apply(Action::FinishFight { won: true })
        .expect("valid pools finish the morning");
    assert_eq!(control.state.day, 2);
    let pandora = control.state.on_slot(0).expect("Pandora item stays");
    assert_eq!(pandora.state.star, 1);
    assert_ne!(pandora.id, control_pandora);
}

/// Opening a container removes the product before the reward rolls. A pool that
/// is too small fails the opening, and the removed product comes back.
#[test]
fn a_failed_chest_opening_restores_the_removed_product() {
    let mut game = Harness::new(3);
    let chest = game.product(ProductRef::new(ProductKind::Chest, "rare"));
    // The Rare pool (index 1) has no offer for a chest with three offers.
    game.state.pools.items[1] = Vec::new();

    let before = game.state.clone();
    let stream = game.rng.inner.clone();
    let error = game
        .apply(Action::Open { product: chest })
        .expect_err("empty Rare pool");
    assert!(matches!(error, RunError::Open(_)), "{error:?}");
    assert_eq!(game.state, before);
    assert_eq!(game.rng.inner, stream);
    assert!(game.state.products.iter().any(|p| p.id == chest));
}

/// The wheel raises the next price before it checks the gold. The failed spin
/// must restore the old price and gold, and leaving afterwards matches a
/// control that never spun.
#[test]
fn a_failed_wheel_spin_restores_the_price_and_allows_leaving() {
    let wheel = || Pending::PrizeWheel { price: 8 };
    let mut fault = Harness::new(4);
    fault.state.pending = vec![wheel()];
    fault.state.gold = 0;

    let before = fault.state.clone();
    fault.assert_atomic_failure(
        Action::SpinWheel {
            prize: WheelPrize::Gold,
        },
        RunError::NotEnoughGold,
    );
    assert_eq!(fault.state, before);

    let mut control = Harness::new(4);
    control.state.pending = vec![wheel()];
    control.state.gold = 0;

    fault.apply(Action::LeaveWheel).expect("leave wheel");
    control.apply(Action::LeaveWheel).expect("leave wheel");
    assert_eq!(fault.state, control.state);
    assert_eq!(fault.rng.inner, control.rng.inner);
}

/// Three separate copies merge into the last-gained copy. Its ID survives, the
/// older IDs disappear and the merge chest takes the next free ID.
#[test]
fn a_merge_keeps_the_id_of_the_last_gained_copy() {
    let mut game = Harness::new(5);
    let first = game.item("stake", 0);
    let second = game.item("stake", 0);
    assert_eq!((first, second), (1, 2));

    game.state
        .buy(&purchase("stake", 1), &game.rules, &mut game.rng)
        .expect("buy the third copy");

    let items = &game.state.items;
    assert_eq!(items.len(), 1, "the three copies merge into one");
    let survivor = &items[0];
    assert_eq!(survivor.id, 3, "the newly bought copy is kept");
    assert_eq!(survivor.state.star, 1);
    assert!(game.state.item(first).is_none());
    assert!(game.state.item(second).is_none());

    // The level 1 merge reward is a Rare chest with the next ID.
    let [chest] = game.state.products.as_slice() else {
        panic!("one merge chest");
    };
    assert_eq!(chest.id, 4);
    assert_eq!(game.state.next_id, 5);
}

/// Six copies chain two merges in one purchase: three to one star, three to a
/// second star, then the two one-star copies merge. The newest ID survives the
/// whole chain.
#[test]
fn a_chained_merge_keeps_the_newest_id() {
    let mut game = Harness::new(6);
    game.state
        .buy(&purchase("stake", 6), &game.rules, &mut game.rng)
        .expect("buy six copies");

    let items = &game.state.items;
    assert_eq!(items.len(), 1, "the chain ends with one item");
    let survivor = &items[0];
    // Item and product IDs share one counter. The first merge chest takes ID 4,
    // so the six item copies are 1, 2, 3, 5, 6 and 7. The last copy (7) survives.
    assert_eq!(survivor.id, 7);
    assert_eq!(survivor.state.star, 2);
    // Two first merges of a chain grant a chest each, the chained merge none.
    assert_eq!(
        game.state.products.iter().map(|p| p.id).collect::<Vec<_>>(),
        [4, 8]
    );
    assert_eq!(game.state.next_id, 9);
    let max_used = game
        .state
        .items
        .iter()
        .map(|i| i.id)
        .chain(game.state.products.iter().map(|p| p.id))
        .max()
        .unwrap();
    assert_eq!(game.state.next_id, max_used + 1);
}

/// A Starlight Potion raises the star in place, so the item ID and `next_id`
/// stay the same.
#[test]
fn an_in_place_upgrade_preserves_the_id() {
    let mut game = Harness::new(7);
    let item = game.item("stake", 0);
    let potion = game.potion("starlight_potion");
    let next_id_before = game.state.next_id;

    game.apply(Action::Use {
        product: potion,
        target: Target::Item(item),
    })
    .expect("starlight");

    let upgraded = game.state.item(item).expect("same item id");
    assert_eq!(upgraded.state.star, 1);
    assert_eq!(game.state.next_id, next_id_before);
    assert_eq!(game.state.items.len(), 1);
}

/// A transformation replaces the item with a newly allocated ID at the same
/// slot and star. The old ID disappears and the new ID is the old `next_id`.
#[test]
fn a_transformation_links_the_old_id_to_the_new_id() {
    let mut game = Harness::new(8);
    let old_id = game.item("stake", 0);
    game.state.item_mut(old_id).expect("item").state.slot = Some(3);
    let potion = game.potion("morph_vial");

    // Force the Common pool to one known replacement.
    let common = oakentower_catalog::RunPools::rarity_index("Common").expect("rarity");
    game.state.pools.items[common] = vec![ProductRef::item("bone_club")];

    let new_id = game.state.next_id;
    game.apply(Action::Use {
        product: potion,
        target: Target::Item(old_id),
    })
    .expect("transform");

    assert!(game.state.item(old_id).is_none(), "old id is gone");
    let transformed = game.state.item(new_id).expect("new id exists");
    assert_eq!(transformed.state.slug, "bone_club");
    assert_eq!(transformed.state.star, 0);
    assert_eq!(transformed.state.slot, Some(3), "the slot is preserved");
    assert_eq!(game.state.next_id, new_id + 1);
}
