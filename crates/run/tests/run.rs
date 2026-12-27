//! Whole runs through the public API.

use oakentower_catalog::{Catalog, RunRule, TypedItemCatalog};
use oakentower_combat::{CombatEngine, PermanentGain, PermanentStats, SideSummary, SimConfig};
use oakentower_environment::{
    Action, Pending, Phase, Purchase, RunError, RunOutcome, RunSetup, Target, WheelPrize,
};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_records::{BoardSnapshot, ItemSnapshot, Observed, Side};
use oakentower_rng::{Random, Well512};
use oakentower_run::{FightError, FightResult, GameRules, Run, RunAction, StepError, Unsupported};
use oakentower_shop::{Shop, TypeReads};

const PACKS: [&str; 8] = [
    "arcane", "dark", "dragon", "elven", "flame", "goblin", "moon", "vampire",
];

struct Game {
    rules: GameRules,
    run: Run,
    rng: Well512,
}

impl Game {
    fn new(perk: Option<&str>, seed: u32) -> Self {
        let rules =
            GameRules::from_catalog(&Catalog::load_default().expect("catalog")).expect("rules");
        let setup = RunSetup {
            packs: PACKS.map(str::to_owned).to_vec(),
            perk: perk.map(str::to_owned),
            ..RunSetup::default()
        };
        let mut rng = Well512::seeded(seed);
        let run = Run::new(setup, TypeReads::complete(), &rules, &mut rng).expect("start");
        Self { rules, run, rng }
    }

    fn act(&mut self, action: impl Into<RunAction>) -> Result<(), StepError> {
        self.run.apply(&action.into(), &self.rules, &mut self.rng)
    }

    /// Requires an error that changes neither the run nor the random stream.
    fn refuse(&mut self, action: impl Into<RunAction>, error: impl Into<StepError>) {
        let action = action.into();
        let (run, rng) = (self.run.clone(), self.rng.clone());
        assert!(!run.is_legal(&action, &self.rules), "{action:?}");
        assert_eq!(self.act(action.clone()), Err(error.into()), "{action:?}");
        assert_eq!(self.run, run, "{action:?}");
        assert_eq!(self.rng, rng, "{action:?}");
    }

    fn shop(&self) -> &Shop {
        self.run.shop.as_ref().expect("open shop")
    }

    /// Goes to the open shop of the next day. Skips its encounter.
    fn next_day(&mut self, won: bool) {
        self.act(Action::LeaveShop).expect("leave");
        self.act(Action::FinishFight { won }).expect("fight");
        self.run.state.phase = Phase::Shop;
        self.run.state.pending.clear();
        self.act(RunAction::OpenShop).expect("open");
    }

    /// Index of an item offer.
    fn item_offer(&self) -> usize {
        let mut offers = self.shop().offers().iter();
        let offer = offers.find(|offer| offer.product.kind == ProductKind::Item);
        offer.expect("item offer").index
    }

    fn simulate(&mut self, opponent: &BoardSnapshot) -> oakentower_run::FightReport {
        self.run
            .simulate_fight(opponent, &self.rules, SimConfig::default(), &mut self.rng)
            .expect("fight")
    }
}

/// A tower that gets stronger every day.
fn opponent(day: u16) -> BoardSnapshot {
    let hp = 200.0 * f64::from(day);
    let items = (0..6).map(|slot| ItemSnapshot {
        instance_id: 1000 + u64::from(slot),
        slug: "stake".to_owned(),
        slot_index: slot,
        tier: 1,
        cooldown: 4.0,
        base_cooldown: 4.0,
        damage: 3.0 * f64::from(day),
        ..ItemSnapshot::default()
    });
    BoardSnapshot {
        hp,
        max_hp: hp,
        items: items.collect(),
        ..BoardSnapshot::default()
    }
}

/// A simple player: resolves what waits, buys and places items, then fights.
fn choose(run: &Run, rules: &GameRules) -> RunAction {
    let legal = run.legal_actions(rules);
    let rank = |action: &RunAction| match action {
        RunAction::TakeOffer { .. } | RunAction::TakeFountain => 0,
        RunAction::Player(Action::TakeReward { choice: 0 }) => 1,
        RunAction::TakePotion { .. } => 2,
        RunAction::OpenPotionShop | RunAction::LeavePotionShop => 3,
        RunAction::Player(Action::FinishFruitGame { .. } | Action::LeaveWheel) => 3,
        RunAction::Player(Action::ChooseOption { .. } | Action::ChooseBlessing { .. }) => 4,
        RunAction::OpenShop => 5,
        RunAction::Player(Action::Open { .. } | Action::Use { .. }) => 6,
        RunAction::Player(Action::Place { item, slot }) => {
            let stored = run
                .state
                .item(*item)
                .is_some_and(|i| i.state.slot.is_none());
            let free = run.state.on_slot(usize::from(*slot)).is_none();
            if stored && free { 7 } else { 99 }
        }
        RunAction::Buy { .. } => 8,
        RunAction::Reroll if run.state.gold >= 20 => 9,
        RunAction::Player(Action::LeaveShop) => 10,
        _ => 99,
    };
    let best = legal.into_iter().min_by_key(rank).expect("a legal action");
    assert!(rank(&best) < 99, "stuck with {best:?}");
    best
}

/// Carries out the next action of the simple player, or the fight.
fn step(game: &mut Game) -> RunAction {
    let action = if game.run.state.phase == Phase::Fight {
        let report = game.simulate(&opponent(game.run.state.day));
        RunAction::SettleFight(report.result)
    } else {
        choose(&game.run, &game.rules)
    };
    game.act(action.clone())
        .unwrap_or_else(|err| panic!("{action:?}: {err}"));
    action
}

fn is_over(run: &Run) -> bool {
    matches!(run.state.phase, Phase::Over(_))
}

/// Plays until the run ends and returns every action.
fn play(game: &mut Game) -> Vec<RunAction> {
    let mut actions = Vec::new();
    while !is_over(&game.run) {
        actions.push(step(game));
        assert!(actions.len() < 20_000, "the run does not end");
    }
    actions
}

#[test]
fn a_full_run_is_deterministic_and_ends() {
    let mut first = Game::new(None, 11);
    let actions = play(&mut first);
    assert!(first.run.state.day >= 5, "day {}", first.run.state.day);
    assert!(first.run.legal_actions(&first.rules).is_empty());
    first.refuse(RunAction::OpenShop, RunError::WrongPhase);

    let mut second = Game::new(None, 11);
    assert_eq!(play(&mut second), actions);
    assert_eq!((&second.run, &second.rng), (&first.run, &first.rng));
    assert_ne!(play(&mut Game::new(None, 12)), actions);
}

#[test]
fn a_snapshot_continues_like_the_original() {
    let stops: [fn(&Run) -> bool; 4] = [
        |run| run.shop.is_some() && run.state.day == 2,
        |run| matches!(run.state.phase, Phase::Encounter { .. }),
        |run| run.state.phase == Phase::Fight && run.state.day == 4,
        |run| run.state.day == 6,
    ];
    let mut game = Game::new(None, 11);
    let mut snapshots = [const { None }; 4];
    while !is_over(&game.run) {
        for (snapshot, stop) in snapshots.iter_mut().zip(stops) {
            if snapshot.is_none() && stop(&game.run) {
                *snapshot = Some((game.run.clone(), game.rng.clone()));
            }
        }
        step(&mut game);
    }
    for snapshot in snapshots {
        let (run, rng) = snapshot.expect("the run reaches every stop");
        let rules = game.rules.clone();
        let mut resumed = Game { rules, run, rng };
        play(&mut resumed);
        assert_eq!((&resumed.run, &resumed.rng), (&game.run, &game.rng));
    }
}

#[test]
fn every_listed_action_works() {
    let mut game = Game::new(Some("perk25"), 3);
    for id in ["value_potion", "ink", "starlight_potion"] {
        game.run.state.add_product(ProductRef::potion(id));
    }
    let chest = ProductRef::new(ProductKind::Chest, "backpack");
    game.run.state.add_product(chest);
    let mut tried = 0;
    while !is_over(&game.run) && game.run.state.day < 8 {
        for action in game.run.legal_actions(&game.rules) {
            let mut run = game.run.clone();
            let result = run.apply(&action, &game.rules, &mut game.rng.clone());
            assert_eq!(result, Ok(()), "{action:?}");
            assert_ne!(run, game.run, "{action:?}");
            tried += 1;
        }
        step(&mut game);
    }
    assert!(tried > 500, "{tried}");
}

#[test]
fn the_shop_opens_after_the_encounter_and_once_a_day() {
    let mut game = Game::new(None, 5);
    game.refuse(RunAction::Reroll, StepError::ShopClosed);
    game.refuse(Action::BuyXp, StepError::ShopClosed);
    game.refuse(Action::LeaveShop, StepError::ShopClosed);
    game.act(RunAction::OpenShop).expect("open");
    game.refuse(RunAction::OpenShop, StepError::ShopOpen);
    game.refuse(RunAction::Buy { offer: 9 }, StepError::NoSuchOffer);
    game.refuse(RunAction::TakeOffer { offer: 0 }, StepError::NothingPending);
    game.refuse(RunAction::TakeFountain, StepError::NothingPending);
    let settle = RunAction::SettleFight(FightResult::without_gains(true));
    game.refuse(settle, RunError::WrongPhase);

    game.next_day(true);
    game.act(Action::LeaveShop).expect("leave");
    assert_eq!(game.run.shop, None);
    game.act(Action::FinishFight { won: true }).expect("fight");
    // Day 3 starts with an encounter.
    game.refuse(RunAction::OpenShop, RunError::WrongPhase);
    let priest = Action::ChooseOption {
        encounter: 0,
        option: 0,
        target: None,
    };
    game.act(priest).expect("choose");
    game.act(RunAction::OpenShop).expect("open");
}

#[test]
fn purchases_pay_the_price_and_keep_it() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    let index = game.item_offer();
    let offer = game.shop().offers()[index].clone();
    game.run.state.gold = offer.price as i64 - 1;
    game.refuse(RunAction::Buy { offer: index }, RunError::NotEnoughGold);
    game.run.state.gold += 1;
    game.act(RunAction::Buy { offer: index }).expect("buy");
    assert_eq!(game.run.state.gold, 0);
    let item = &game.run.state.items[0].state;
    assert_eq!(
        (&item.slug, item.stats.cost),
        (&offer.product.id, offer.price)
    );
    game.refuse(RunAction::Buy { offer: index }, StepError::NoSuchOffer);
}

#[test]
fn the_first_item_can_come_with_a_copy() {
    let mut game = Game::new(Some("perk31"), 5);
    game.run.state.gold = 500;
    let potion = Purchase {
        product: ProductRef::potion("gold_vial"),
        star: 0,
        copies: 1,
        price: 8,
        bonus: Default::default(),
    };
    let mut buy = |offer: &Purchase| {
        let state = &mut game.run.state;
        state
            .buy(offer, &game.rules.environment, &mut game.rng)
            .expect("buy");
        (state.items.len(), state.gold)
    };
    assert_eq!(buy(&potion), (0, 492));
    let mut blade = Purchase {
        product: ProductRef::item("novice_blade"),
        price: 7,
        ..potion
    };
    blade.bonus.burn = 2.0;
    assert_eq!(buy(&blade), (2, 485));
    // The third copy merges. Both extra copies kept the price and the bonus of the offer.
    assert_eq!(buy(&blade), (1, 478));
    let merged = &game.run.state.items[0].state;
    let full = game.rules.environment.items.get("novice_blade");
    let full = full.expect("item").star_stats[0];
    assert_eq!(merged.star, 1);
    assert_eq!(merged.stats.burn, 2.0 * full.burn + 6.0);
    // Three copies that cost 8 less than usual.
    assert_eq!(merged.stats.cost, 2.0 * full.cost - 3.0 * (full.cost - 7.0));
}

#[test]
fn one_purchase_can_give_three_copies() {
    let mut game = Game::new(None, 5);
    let offer = Purchase {
        product: ProductRef::item("novice_blade"),
        star: 0,
        copies: 3,
        price: 15,
        bonus: Default::default(),
    };
    let state = &mut game.run.state;
    state
        .buy(&offer, &game.rules.environment, &mut game.rng)
        .expect("buy");
    assert_eq!((state.gold, state.items.len()), (40, 1));
    assert_eq!(state.items[0].state.star, 1);
    // The merge gave its chest.
    assert_eq!(state.products.len(), 1);
}

#[test]
fn a_value_potion_waits_for_an_item_offer() {
    let mut game = Game::new(None, 5);
    let use_on = |product, target| Action::Use { product, target };
    let drops = game
        .run
        .state
        .add_product(ProductRef::potion("royal_drops"));
    game.refuse(use_on(drops, Target::None), StepError::ShopClosed);
    game.act(RunAction::OpenShop).expect("open");
    game.refuse(use_on(drops, Target::Slot(0)), RunError::InvalidTarget);
    game.act(use_on(drops, Target::None)).expect("use");

    let index = game.item_offer();
    game.refuse(RunAction::Buy { offer: index }, RunError::PendingEffects);
    game.refuse(Action::LeaveShop, RunError::PendingEffects);
    let legal = game.run.legal_actions(&game.rules);
    assert!(
        legal
            .iter()
            .all(|a| matches!(a, RunAction::TakeOffer { .. }))
    );

    let gold = game.run.state.gold;
    game.act(RunAction::TakeOffer { offer: index })
        .expect("take");
    assert_eq!(game.run.state.gold, gold);
    assert_eq!(game.run.state.pending, []);
    // Three copies merge into one with a star.
    assert_eq!(game.run.state.items.len(), 1);
    assert_eq!(game.run.state.items[0].state.star, 1);
    assert_eq!(game.shop().offers().len(), 6);
}

#[test]
fn frozen_offers_return_on_the_next_day() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    let wanted: Vec<_> = [1, 4]
        .map(|index| game.shop().offers()[index].product.clone())
        .to_vec();
    for offer in [1, 4] {
        let frozen = true;
        game.act(RunAction::SetFrozen { offer, frozen })
            .expect("freeze");
    }
    game.act(Action::LeaveShop).expect("leave");
    assert_eq!(game.run.frozen, wanted);
    game.act(Action::FinishFight { won: false }).expect("fight");
    game.act(RunAction::OpenShop).expect("open");
    let offers = game.shop().offers();
    // The offer frozen last comes first. They are no longer frozen.
    assert_eq!(
        (&offers[0].product, &offers[1].product),
        (&wanted[1], &wanted[0])
    );
    assert!(offers.iter().all(|offer| !offer.frozen));
    game.next_day(false);
    assert_eq!(game.run.frozen, []);
}

#[test]
fn rerolls_use_credits_before_gold() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    let state = &mut game.run.state;
    (state.free_rerolls, state.cheap_rerolls) = (1, 2);
    let left = |game: &Game| {
        let state = &game.run.state;
        (state.gold, state.free_rerolls, state.cheap_rerolls)
    };
    game.act(RunAction::Reroll).expect("free");
    assert_eq!(left(&game), (55, 0, 1));
    game.act(RunAction::Reroll).expect("half price");
    assert_eq!(left(&game), (54, 0, 0));
    assert_eq!(game.run.reroll_price(), Ok(3));
    game.act(RunAction::Reroll).expect("full price");
    assert_eq!(left(&game), (51, 0, 0));
    game.run.state.gold = 2;
    game.refuse(RunAction::Reroll, RunError::NotEnoughGold);
}

#[test]
fn flash_sale_lasts_until_a_reroll() {
    let mut game = Game::new(Some("perk20"), 5);
    game.act(RunAction::OpenShop).expect("open");
    let on_sale = |game: &Game| game.shop().offers().iter().filter(|o| o.on_sale).count();
    game.next_day(true);
    assert_eq!(on_sale(&game), 0);
    // Days 3 and 4 have a sale, because nobody rerolled on day 3.
    for _ in 0..2 {
        game.next_day(true);
        assert_eq!(on_sale(&game), 7, "day {}", game.run.state.day);
    }
    game.run.state.free_rerolls = 1;
    game.act(RunAction::Reroll).expect("reroll");
    assert_eq!(on_sale(&game), 0);
    game.next_day(true);
    assert_eq!(on_sale(&game), 0);
}

#[test]
fn the_dragons_hoard_opens_once_from_day_10() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    game.run.state.day = 8;
    game.run.state.rules.insert(RunRule::DragonsHoard);
    game.next_day(true);
    game.run.state.luck = 0;
    game.act(RunAction::Reroll).expect("day 9");
    assert!(!game.run.hoard_ready);
    game.next_day(true);
    assert!(game.run.hoard_ready && !game.run.state.has_rule(RunRule::DragonsHoard));
    game.run.state.luck = 0;
    game.act(RunAction::Reroll).expect("day 10");
    assert!(!game.run.hoard_ready);
    let hoard = &game.rules.shop.lucky_shops.get(28).expect("shop").source;
    let hoard = format!("{hoard:?}");
    let mut offers = game.shop().offers().iter();
    assert!(offers.all(|offer| hoard.contains(&offer.product.id)));
}

#[test]
fn the_potion_shop_comes_before_the_ordinary_one() {
    for steal in [false, true] {
        let mut game = Game::new(None, 5);
        game.run.state.gold = 200;
        game.run.state.pending.push(Pending::PotionShop { steal });
        game.refuse(RunAction::OpenShop, RunError::PendingEffects);
        game.refuse(RunAction::LeavePotionShop, StepError::ShopClosed);
        game.act(RunAction::OpenPotionShop).expect("open");
        game.refuse(RunAction::OpenShop, StepError::ShopOpen);
        let offers = game.run.potion_shop.as_ref().expect("shop").offers();
        let price = offers[2].price as i64;
        game.act(RunAction::TakePotion { offer: 2 }).expect("take");
        assert_eq!(game.run.state.gold, 200 - price);
        assert_eq!(game.run.state.products.len(), 1);
        assert_eq!(game.run.potion_shop.is_none(), steal);
        if !steal {
            game.refuse(RunAction::TakePotion { offer: 2 }, StepError::NoSuchOffer);
            game.act(RunAction::LeavePotionShop).expect("leave");
        }
        game.act(RunAction::OpenShop).expect("open");
    }
}

#[test]
fn the_fountain_comes_before_the_shop() {
    let mut game = Game::new(None, 5);
    let water = ProductRef::potion("holy_water");
    game.run.state.pending = vec![Pending::Fountain(water.clone())];
    game.refuse(RunAction::OpenShop, RunError::PendingEffects);
    game.act(RunAction::TakeFountain).expect("take");
    assert_eq!(game.run.state.products[0].product, water);
    game.act(RunAction::OpenShop).expect("open");
}

/// Actions that belong to side events.
fn side_event_actions(game: &Game) -> Vec<Action> {
    let legal = game.run.legal_actions(&game.rules);
    let actions = legal.into_iter().filter_map(|action| match action {
        RunAction::Player(
            action @ (Action::FinishFruitGame { .. }
            | Action::SpinWheel { .. }
            | Action::LeaveWheel),
        ) => Some(action),
        _ => None,
    });
    actions.collect()
}

#[test]
fn side_events_come_before_the_shop() {
    let mut game = Game::new(None, 5);
    assert_eq!(side_event_actions(&game), []);
    game.run.state.pending = vec![Pending::FruitGame];
    let nothing_hit = Action::FinishFruitGame {
        lemons: 0,
        limes: 0,
        bombs: 0,
    };
    assert_eq!(side_event_actions(&game), [nothing_hit]);
    game.refuse(RunAction::OpenShop, RunError::PendingEffects);
    let gold = game.run.state.gold;
    game.act(Action::FinishFruitGame {
        lemons: 3,
        limes: 2,
        bombs: 1,
    })
    .expect("finish");
    assert_eq!(game.run.state.gold, gold + 4);

    game.run.state.pending = vec![Pending::PrizeWheel { price: 8 }];
    game.run.state.gold = 8;
    // Leaving and 11 prizes.
    assert_eq!(side_event_actions(&game).len(), 12);
    game.act(Action::SpinWheel {
        prize: WheelPrize::Avatar,
    })
    .expect("spin");
    // The next spin costs 11 gold.
    assert_eq!(side_event_actions(&game), [Action::LeaveWheel]);
    game.refuse(RunAction::OpenShop, RunError::PendingEffects);
    game.act(Action::LeaveWheel).expect("leave");
    game.act(RunAction::OpenShop).expect("open");
}

#[test]
fn one_trick_offers_a_reward_before_the_shop() {
    let mut game = Game::new(Some("perk29"), 5);
    game.act(RunAction::OpenShop).expect("open");
    game.run.state.day = 5;
    game.act(Action::LeaveShop).expect("leave");
    game.act(Action::FinishFight { won: true }).expect("fight");
    game.run.state.phase = Phase::Shop;
    game.refuse(RunAction::OpenShop, RunError::PendingEffects);
    let legal = game.run.legal_actions(&game.rules);
    let take = |choice| RunAction::Player(Action::TakeReward { choice });
    assert!((0..3).all(|choice| legal.contains(&take(choice))));
    game.act(take(0)).expect("take");
    assert_eq!(game.run.state.items.len(), 1);
    game.act(RunAction::OpenShop).expect("open");
}

#[test]
fn gains_of_a_fight_are_applied_once() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    let item = (game.run.state)
        .add_item("stake", 0, &game.rules.environment)
        .expect("item");
    let result = |instance_id| {
        let gain = PermanentGain {
            instance_id,
            slug: "stake".to_owned(),
            delta: PermanentStats {
                damage: 4.0,
                ..PermanentStats::default()
            },
        };
        RunAction::SettleFight(FightResult {
            won: true,
            gains: SideSummary {
                permanent_gains: vec![gain],
                max_hp_gain: 30.0,
                shock_damage_gain: 5.0,
                gold_gain: 6.0,
                ..SideSummary::default()
            },
        })
    };
    let before = game.run.state.clone();
    game.refuse(result(item), RunError::WrongPhase);
    game.act(Action::LeaveShop).expect("leave");
    game.refuse(result(item + 100), RunError::UnknownItem(item + 100));

    let mut plain = game.run.clone();
    plain
        .apply(
            &RunAction::SettleFight(FightResult::without_gains(true)),
            &game.rules,
            &mut game.rng.clone(),
        )
        .expect("fight");
    game.act(result(item)).expect("fight");
    game.refuse(result(item), RunError::WrongPhase);

    let (state, plain) = (&game.run.state, &plain.state);
    assert_eq!(state.day, 2);
    let damage = |state: &oakentower_environment::RunState| state.items[0].state.stats.damage;
    assert_eq!(damage(plain), damage(&before));
    assert_eq!(damage(state), damage(&before) + 4.0);
    assert_eq!(state.shock_damage, before.shock_damage + 5);
    assert_eq!(state.gold, plain.gold + 6);
    assert!(state.max_hp >= plain.max_hp + 30);
}

#[test]
fn a_fight_starts_with_the_tower_of_the_run() {
    let mut game = Game::new(Some("perk6"), 5);
    let rules = &game.rules.environment;
    let state = &mut game.run.state;
    let item = state.add_item("wrench", 1, rules).expect("item");
    let stored = state.add_item("stake", 0, rules).expect("item");
    state.slots[2] = SlotKind::Damage;
    state.shock_damage = 5;
    state.rules.insert(RunRule::FightShield);
    let owned = state.item_mut(item).expect("item");
    owned.state.slot = Some(2);
    owned.state.quarter_turns = 1;
    owned.state.stats.poison = 9.0;
    owned.state.granted_tags.push("Dark".to_owned());

    let board = game.run.board();
    assert_eq!((board.hp, board.max_hp, board.shield), (500.0, 500.0, 50.0));
    assert_eq!(board.shock_damage, Observed::Observed(25.0));
    assert!(board.has_encounter("perk6") && !board.has_encounter("perk4"));
    assert_eq!(
        board.slots[2].slot_kind,
        Observed::Observed("damage".to_owned())
    );
    let [snapshot] = board.items.as_slice() else {
        panic!("item {stored} is not on the tower");
    };
    assert_eq!(
        (snapshot.instance_id, snapshot.slot_index, snapshot.tier),
        (item, 2, 2)
    );
    assert_eq!(snapshot.stats.poison, Observed::Observed(9.0));
    assert_eq!(
        snapshot.granted_tags,
        Observed::Observed(vec!["Dark".to_owned()])
    );
    let default = oakentower_combat::effects::default_rotation("wrench").as_u8();
    let rotation = snapshot.rotation.into_option().expect("rotation");
    assert_eq!(rotation.as_u8(), (default + 1) % 4);
}

/// A slot gained today gives as much as one from the first day, and both grow together.
#[test]
fn a_late_slot_has_the_bonus_of_the_run_day() {
    let items = TypedItemCatalog::load_default().expect("items");
    let mut game = Game::new(None, 5);
    let rules = &game.rules.environment;
    let state = &mut game.run.state;
    for (slot, slug) in [
        (0, "stake"),
        (1, "stake"),
        (2, "bone_club"),
        (3, "bone_club"),
    ] {
        let item = state.add_item(slug, 0, rules).expect("item");
        state.item_mut(item).expect("item").state.slot = Some(slot);
    }
    state.slots[0] = SlotKind::Damage;
    state.slots[2] = SlotKind::Shield;
    let bonuses = |game: &Game| {
        let start = game.run.fight_setup(&opponent(1), &game.rng);
        let engine = CombatEngine::from_initial(&start, Some(&items), SimConfig::default());
        let mut items = engine.expect("fight").state.player.items;
        items.sort_by_key(|item| item.slot_index);
        let [a, b, c, d] = items.as_slice() else {
            panic!("four items");
        };
        [
            a.damage_bonus,
            b.damage_bonus,
            c.shield_bonus,
            d.shield_bonus,
        ]
    };
    game.run.state.day = 9;
    assert_eq!(bonuses(&game), [17.0, 0.0, 25.0, 0.0]);
    game.run.state.slots[1] = SlotKind::Damage;
    game.run.state.slots[3] = SlotKind::Shield;
    for (day, damage, shield) in [(9, 17.0, 25.0), (11, 17.0, 25.0), (12, 20.0, 30.0)] {
        game.run.state.day = day;
        assert_eq!(
            bonuses(&game),
            [damage, damage, shield, shield],
            "day {day}"
        );
    }
}

#[test]
fn a_simulated_fight_continues_the_stream_and_names_what_is_missing() {
    let mut game = Game::new(None, 5);
    let enemy = opponent(1);
    let config = SimConfig::default();
    let (run, rng) = (game.run.clone(), &mut game.rng);
    let early = run.simulate_fight(&enemy, &game.rules, config, rng);
    assert_eq!(early, Err(FightError::WrongPhase));

    game.act(RunAction::OpenShop).expect("open");
    let rules = &game.rules.environment;
    let state = &mut game.run.state;
    let bank = state.add_item("piggy_bank", 0, rules).expect("item");
    state.item_mut(bank).expect("item").state.slot = Some(0);
    state.slots[1] = SlotKind::Frog;
    state.max_hp = 100_000;
    game.act(Action::LeaveShop).expect("leave");

    let before = game.rng.clone();
    let short = SimConfig {
        max_ticks: 3,
        ..config
    };
    let unfinished = (game.run).simulate_fight(&enemy, &game.rules, short, &mut game.rng);
    assert_eq!(unfinished, Err(FightError::NoWinner));
    assert_eq!(game.rng, before);

    let report = game.simulate(&enemy);
    assert!(report.result.won);
    assert_ne!(game.rng, before);
    assert_eq!(game.run.state.phase, Phase::Fight);
    let frog = Unsupported::Slot {
        side: Side::Player,
        slot: 1,
        kind: SlotKind::Frog,
    };
    assert!(report.unsupported.contains(&frog));
    let reward = |part: &Unsupported| matches!(part, Unsupported::Reward { item, casts, .. } if *item == bank && *casts > 0);
    assert!(report.unsupported.iter().any(reward), "{report:?}");

    let mut stream = before;
    let again = (game.run).simulate_fight(&enemy, &game.rules, config, &mut stream);
    assert_eq!(
        (again, stream.next_u32()),
        (Ok(report), game.rng.next_u32())
    );
}

#[test]
fn wild_magic_uses_the_pools_of_the_run_and_leaves_its_items_alone() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    let rules = &game.rules.environment;
    let state = &mut game.run.state;
    let [magic, club] = [("wild_magic", 0), ("bone_club", 1)].map(|(slug, slot)| {
        let id = state.add_item(slug, 0, rules).expect("item");
        state.item_mut(id).expect("item").state.slot = Some(slot);
        id
    });
    state.max_hp = 100_000;
    game.act(Action::LeaveShop).expect("leave");
    let report = game.simulate(&opponent(1));
    let gains = &report.result.gains;
    let mut sources = gains.damage_by_source.iter();
    let source = sources.find(|source| source.instance_id == club);
    assert_ne!(source.expect("source").slug, "bone_club");
    assert!(
        gains
            .permanent_gains
            .iter()
            .all(|gain| gain.instance_id != club)
    );
    // The run does not learn about the new item, so the report names Wild Magic.
    let of_magic = |part: &&Unsupported| match part {
        Unsupported::Reward { item, .. } | Unsupported::Ability { item, .. } => *item == magic,
        Unsupported::Slot { .. } => false,
    };
    let parts: Vec<_> = report.unsupported.iter().filter(of_magic).collect();
    assert!(
        matches!(parts[..], [Unsupported::Reward { .. }]),
        "{parts:?}"
    );
}

#[test]
fn gold_from_a_fight_reaches_the_run() {
    let mut game = Game::new(None, 5);
    game.act(RunAction::OpenShop).expect("open");
    let rules = &game.rules.environment;
    let state = &mut game.run.state;
    let diary = state.add_item("midas_diary", 0, rules).expect("item");
    state.item_mut(diary).expect("item").state.slot = Some(0);
    state.max_hp = 100_000;
    game.act(Action::LeaveShop).expect("leave");
    let gold = game.run.state.gold;
    let report = game.simulate(&opponent(1));
    let earned = report.result.gains.gold_gain;
    assert!(earned >= 1.0);
    game.act(RunAction::SettleFight(report.result))
        .expect("settle");
    assert_eq!(game.run.state.gold, gold + earned as i64 + 45);
}

#[test]
fn a_run_can_end_without_simulated_fights() {
    for (won, outcome, days) in [(true, RunOutcome::Won, 10), (false, RunOutcome::Lost, 7)] {
        let mut game = Game::new(None, 7);
        while !is_over(&game.run) {
            if game.run.state.phase == Phase::Fight {
                game.act(Action::FinishFight { won }).expect("fight");
            } else {
                let action = choose(&game.run, &game.rules);
                game.act(action).expect("legal");
            }
        }
        assert_eq!(game.run.state.phase, Phase::Over(outcome));
        assert_eq!(game.run.state.day, days);
    }
}
