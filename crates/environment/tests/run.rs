//! Rules of a run through the public API.

use oakentower_catalog::{Catalog, RunRule};
use oakentower_environment::{
    Action, Discovery, ItemPools, Pending, Phase, Rules, RunError, RunOutcome, RunSetup, RunState,
    Target, draw_perk, economy, potions,
};
use oakentower_model::{ProductKind, ProductRef, Rotation, SlotKind};
use oakentower_rng::{Random, Well512};

/// Counts the words that were drawn.
#[derive(Clone)]
struct Counting {
    rng: Well512,
    words: usize,
}

impl Random for Counting {
    fn next_u32(&mut self) -> u32 {
        self.words += 1;
        self.rng.next_u32()
    }
}

fn rng(seed: u32) -> Counting {
    Counting {
        rng: Well512::seeded(seed),
        words: 0,
    }
}

fn rules() -> Rules {
    Rules::from_catalog(&Catalog::load_default().expect("catalog")).expect("rules")
}

fn pools() -> ItemPools {
    let list = |items: &[&str]| items.iter().map(|&item| item.to_owned()).collect();
    ItemPools {
        common: list(&["stake", "nightbloom"]),
        rare: list(&["goblet", "wicked_staff", "lunar_codex"]),
        epic: list(&["amber", "candle"]),
        legendary: list(&["wand", "doom_guide"]),
    }
}

fn setup(perk: Option<&str>) -> RunSetup {
    RunSetup {
        packs: vec!["Dark".to_owned(), "Moon".to_owned()],
        pools: pools(),
        perk: perk.map(ToOwned::to_owned),
        ..RunSetup::default()
    }
}

struct Game {
    rules: Rules,
    rng: Counting,
    state: RunState,
}

impl Game {
    fn new(perk: Option<&str>) -> Self {
        let rules = rules();
        let mut rng = rng(5);
        let state = RunState::new(setup(perk), &rules, &mut rng).expect("start");
        Self { rules, rng, state }
    }

    fn act(&mut self, action: Action) -> Result<(), RunError> {
        self.state.apply(action, &self.rules, &mut self.rng)
    }

    /// Requires an error that changes neither the state nor the random stream.
    fn refuse(&mut self, action: Action, error: RunError) {
        let (state, words) = (self.state.clone(), self.rng.words);
        assert_eq!(self.act(action), Err(error), "{action:?}");
        assert_eq!(self.state, state, "{action:?}");
        assert_eq!(self.rng.words, words, "{action:?}");
    }

    /// Goes from the shop through a fight to the next day.
    fn next_day(&mut self, won: bool) {
        self.state.phase = Phase::Shop;
        self.state.pending.clear();
        self.act(Action::LeaveShop).expect("leave");
        self.act(Action::FinishFight { won }).expect("fight");
    }

    fn add(&mut self, slug: &str, star: u8) -> u64 {
        self.state.add_item(slug, star, &self.rules).expect("item")
    }

    fn drink(&mut self, id: &str, target: Target) -> Result<(), RunError> {
        let kind = if id.starts_with("candy") {
            ProductKind::Candy
        } else {
            ProductKind::Potion
        };
        let product = self.state.add_product(ProductRef::new(kind, id));
        self.act(Action::Use { product, target })
    }

    /// Offers one encounter and chooses an option of it.
    fn choose(&mut self, id: &str, option: usize, target: Option<u64>) -> Result<(), RunError> {
        self.state.phase = Phase::Encounter {
            offered: vec![id.to_owned()],
        };
        self.act(Action::ChooseOption {
            encounter: 0,
            option,
            target,
        })
    }

    fn offered(&self) -> &[String] {
        match &self.state.phase {
            Phase::Encounter { offered } => offered,
            _ => &[],
        }
    }

    fn slugs(&self) -> Vec<&str> {
        self.state.items().map(|item| item.slug.as_str()).collect()
    }
}

#[test]
fn a_run_starts_like_every_recorded_one() {
    let game = Game::new(None);
    let state = &game.state;
    assert_eq!(
        (state.day, state.gold, state.level, state.xp),
        (1, 55, 1, 0)
    );
    assert_eq!((state.max_hp, state.lives, state.income), (500, 10, 45));
    // The order in which slots get a bonus.
    assert_eq!(game.rng.words, 96);
    let mut free = state.free_slots.clone();
    free.sort_unstable();
    assert_eq!(free, [0, 1, 2, 3, 4, 5]);
}

/// Day, then gold, level and XP in its last recorded shop and in the first one of the next day.
/// Days on which something else gave gold are left out.
///
/// The recordings do not name the result of a fight. 8 more XP mean a loss, 12 a win.
#[test]
fn a_new_day_gives_the_recorded_gold_and_xp() {
    type Shop = (i64, u16, i64);
    const DAYS: [(u16, Shop, Shop); 45] = [
        (1, (3, 2, 0), (53, 2, 8)),
        (1, (3, 2, 0), (53, 2, 12)),
        (3, (7, 4, 0), (67, 4, 8)),
        (3, (7, 4, 0), (67, 4, 12)),
        (3, (18, 4, 0), (78, 4, 12)),
        (3, (22, 4, 0), (82, 4, 12)),
        (3, (26, 4, 0), (86, 4, 12)),
        (4, (1, 4, 12), (61, 4, 24)),
        (4, (8, 4, 12), (68, 4, 24)),
        (4, (11, 5, 0), (76, 5, 8)),
        (4, (12, 4, 12), (72, 4, 24)),
        (4, (19, 5, 0), (84, 5, 8)),
        (4, (34, 5, 0), (99, 5, 8)),
        (5, (7, 5, 0), (72, 5, 12)),
        (5, (14, 6, 0), (84, 6, 12)),
        (5, (16, 6, 0), (86, 6, 12)),
        (5, (17, 4, 24), (77, 4, 36)),
        (5, (21, 5, 0), (86, 5, 28)),
        (6, (9, 6, 0), (79, 6, 28)),
        (6, (9, 7, 0), (84, 7, 12)),
        (6, (11, 7, 0), (86, 7, 12)),
        (6, (17, 5, 0), (82, 5, 12)),
        (6, (22, 5, 12), (87, 5, 24)),
        (6, (45, 7, 0), (120, 7, 12)),
        (7, (5, 6, 0), (75, 6, 12)),
        (7, (17, 6, 0), (87, 6, 12)),
        (7, (20, 8, 0), (100, 8, 12)),
        (7, (22, 8, 0), (102, 8, 8)),
        (7, (35, 7, 0), (110, 7, 28)),
        (7, (56, 8, 0), (136, 8, 12)),
        (8, (15, 8, 0), (95, 8, 28)),
        (8, (15, 9, 0), (100, 9, 8)),
        (8, (32, 9, 0), (117, 9, 12)),
        (9, (5, 11, 0), (100, 11, 8)),
        (9, (17, 8, 0), (97, 8, 12)),
        (9, (22, 9, 0), (107, 9, 28)),
        (10, (16, 12, 0), (116, 12, 12)),
        (10, (17, 9, 0), (102, 9, 8)),
        (10, (51, 9, 0), (136, 9, 12)),
        (11, (17, 10, 0), (107, 10, 8)),
        (11, (32, 13, 0), (137, 13, 8)),
        (11, (49, 10, 0), (139, 10, 8)),
        (12, (27, 11, 0), (122, 11, 8)),
        (12, (45, 14, 0), (155, 14, 8)),
        (12, (59, 11, 0), (154, 11, 8)),
    ];
    for (day, (gold, level, xp), next) in DAYS {
        let mut game = Game::new(None);
        let state = &mut game.state;
        (state.day, state.gold, state.level, state.xp) = (day, gold, level, xp);
        state.income = 40 + 5 * i64::from(level);
        // One run gained 28 XP each day from day 6, which fits a win and 16 daily XP.
        let gained = next.2 - xp;
        state.daily_xp = if gained == 28 { 16 } else { 0 };
        game.next_day(gained != 8);
        let state = &game.state;
        assert_eq!((state.gold, state.level, state.xp), next, "after day {day}");
    }
}

/// All seven recorded days 3 start with 10 gold more than the income. That fits Healing Touch.
#[test]
fn healing_touch_explains_the_gold_of_day_3() {
    for (before, after) in [(5, 70), (9, 74)] {
        let mut game = Game::new(None);
        let state = &mut game.state;
        (state.day, state.gold, state.level, state.income) = (2, before, 3, 55);
        game.next_day(true);
        assert_eq!(game.offered(), ["priest"]);
        game.choose("priest", 0, None).unwrap();
        assert_eq!(game.state.gold, after);
    }
}

#[test]
fn buying_xp_raises_level_income_and_max_hp() {
    let mut game = Game::new(None);
    game.act(Action::BuyLevel).unwrap();
    let state = &game.state;
    assert_eq!((state.gold, state.level, state.xp), (3, 2, 0));
    assert_eq!((state.income, state.max_hp), (50, 658));
    game.refuse(Action::BuyXp, RunError::NotEnoughGold);

    game.state.gold = 4;
    game.act(Action::BuyXp).unwrap();
    assert_eq!((game.state.gold, game.state.xp), (0, 4));
}

#[test]
fn a_lunar_codex_grows_with_each_level() {
    let mut game = Game::new(None);
    let codex = game.add("lunar_codex", 3);
    let before = game.state.item(codex).unwrap().stats;
    game.act(Action::BuyLevel).unwrap();
    let after = game.state.item(codex).unwrap().stats;
    assert_eq!(after.multicast - before.multicast, 4.0);
    assert_eq!(after.damage - before.damage, 25.0);
}

#[test]
fn losses_cost_more_lives_later_and_the_second_death_ends_the_run() {
    let mut game = Game::new(None);
    let mut lives = Vec::new();
    for _ in 0..5 {
        game.next_day(false);
        lives.push(game.state.lives);
    }
    assert_eq!(lives, [9, 8, 6, 4, 1]);

    game.next_day(false);
    assert_eq!((game.state.day, game.state.lives), (7, 0));
    assert_eq!(game.offered(), ["miriel"]);
    let gold = game.state.gold;
    game.act(Action::ChooseOption {
        encounter: 0,
        option: 0,
        target: None,
    })
    .unwrap();
    assert_eq!((game.state.lives, game.state.gold), (2, gold + 45));
    assert_eq!(game.state.phase, Phase::Shop);

    game.next_day(false);
    assert_eq!(game.state.phase, Phase::Over(RunOutcome::Lost));
    game.refuse(Action::BuyXp, RunError::WrongPhase);
}

#[test]
fn ten_trophies_win_unless_the_run_is_endless() {
    let mut game = Game::new(None);
    game.state.trophies = 9;
    game.next_day(true);
    assert_eq!(game.state.phase, Phase::Over(RunOutcome::Won));

    let mut game = Game::new(None);
    (game.state.trophies, game.state.endless) = (9, true);
    game.next_day(true);
    assert_eq!((game.state.day, game.state.trophies), (2, 10));
    game.state.day = 100;
    game.next_day(true);
    assert_eq!(game.state.phase, Phase::Over(RunOutcome::DayLimit));
}

#[test]
fn encounters_follow_the_schedule() {
    let mut game = Game::new(None);
    let mut days = Vec::new();
    for _ in 2..=20 {
        let words = game.rng.words;
        game.next_day(true);
        game.state.trophies = 0;
        let offered = game.offered().to_vec();
        for id in &offered {
            let schedule = game.rules.encounters.get(id).unwrap().schedule.unwrap();
            assert_eq!(schedule.day, game.state.day);
        }
        if !offered.is_empty() {
            days.push((game.state.day, offered.len(), game.rng.words - words));
        }
        if game.state.day == 14 {
            let water = ProductRef::potion("holy_water");
            assert_eq!(game.state.pending, [Pending::Fountain(water)]);
        }
    }
    // Day, encounters offered and words drawn.
    let expected = [
        (3, 1, 0),
        (4, 2, 128),
        (6, 2, 128),
        (8, 1, 0),
        (9, 2, 112),
        (11, 1, 0),
    ];
    assert_eq!(days, expected);
}

#[test]
fn a_perk_offers_a_third_encounter_from_the_same_draw() {
    let mut two = Game::new(None);
    let mut three = Game::new(Some("perk14"));
    assert_eq!(three.state.free_rerolls, 3);
    for game in [&mut two, &mut three] {
        game.state.day = 3;
        game.next_day(true);
    }
    assert_eq!(three.offered().len(), 3);
    assert_eq!(three.offered()[..2], *two.offered());
    assert_eq!(three.rng.words, two.rng.words);
}

#[test]
fn a_revival_moves_later_encounters_back_by_a_day() {
    let mut game = Game::new(None);
    (game.state.day, game.state.lives) = (7, 1);
    game.next_day(false);
    game.act(Action::ChooseOption {
        encounter: 0,
        option: 1,
        target: None,
    })
    .unwrap();
    // The encounter of day 8 still follows, and comes again a day later.
    assert_eq!(game.offered(), ["cleric"]);
    let chest = ProductRef::new(ProductKind::Chest, "epic");
    assert_eq!(game.state.products[0].product, chest);
    game.next_day(true);
    assert_eq!(
        (game.state.day, game.offered()),
        (9, &["cleric".to_owned()][..])
    );
    game.next_day(true);
    assert_eq!((game.state.day, game.offered().len()), (10, 2));
}

#[test]
fn every_option_can_be_chosen() {
    let ids: Vec<String> = rules()
        .encounters
        .iter()
        .map(|(id, _)| id.to_owned())
        .collect();
    assert_eq!(ids.len(), 30);
    for id in ids {
        for option in 0..2 {
            let mut game = Game::new(None);
            game.state.gold = 100;
            let target = match (id.as_str(), option) {
                ("celestia", 1) => game.add("stake", 2),
                ("shieldbearer", 1) => game.add("sturdy_shield", 0),
                ("katya", 1) => game.add("novice_blade", 0),
                _ => game.add("stake", 0),
            };
            let before = game.state.clone();
            let def = game.rules.encounters.get(&id).unwrap();
            let target = def.options[option].needs_target().then_some(target);
            if target.is_some() {
                assert_eq!(game.choose(&id, option, None), Err(RunError::TargetNeeded));
            }
            game.choose(&id, option, target)
                .unwrap_or_else(|err| panic!("{id} {option}: {err}"));
            assert!(!matches!(game.state.phase, Phase::Encounter { .. }), "{id}");
            assert_ne!(game.state, before, "{id} {option}");
        }
    }
}

#[test]
fn options_give_what_they_promise() {
    let mut game = Game::new(None);
    game.choose("priest", 0, None).unwrap();
    assert_eq!((game.state.max_hp, game.state.gold), (925, 65));

    game.choose("elvenarcher", 1, None).unwrap();
    let bow = game.state.inventory.last().unwrap();
    assert_eq!(bow.slug, "regular_bow");
    assert!(bow.has_type("Elven", &game.rules));
    let plain = game.rules.items.get("regular_bow").unwrap().star_stats[0];
    assert_eq!(bow.stats.multicast, plain.multicast + 4.0);

    game.choose("katya", 0, None).unwrap();
    let spear = game.state.inventory.last().unwrap();
    assert_eq!(spear.added_types.len(), 5);
    // The packs of the run come first.
    assert!(
        spear.added_types[..2]
            .iter()
            .all(|name| name == "Dark" || name == "Moon")
    );

    game.state.lives = 9;
    game.choose("cleric", 0, None).unwrap();
    assert_eq!(game.state.lives, 10);
    game.choose("carmen", 0, None).unwrap();
    game.choose("carmen", 0, None).unwrap();
    assert_eq!(game.state.luck, 25);

    game.choose("alderos", 1, None).unwrap();
    assert!(game.state.free_slots.is_empty());
    assert!(!game.state.slots.contains(&SlotKind::Normal));
}

#[test]
fn an_upgrade_costs_gold_and_keeps_gains() {
    let mut game = Game::new(None);
    let stake = game.add("stake", 0);
    game.state.item_mut(stake).unwrap().stats.damage += 7.0;
    let plain = game.rules.items.get("stake").unwrap().star_stats;
    game.choose("enchanter", 1, Some(stake)).unwrap();
    let item = game.state.item(stake).unwrap();
    assert_eq!((game.state.gold, item.star), (40, 1));
    assert_eq!(item.stats.damage, plain[1].damage + 7.0);
    assert_eq!(f64::from(item.price), 2.0 * plain[0].cost);

    let epic = game.add("amber", 0);
    assert_eq!(
        game.choose("enchanter", 1, Some(epic)),
        Err(RunError::InvalidTarget)
    );
    game.state.gold = 14;
    assert_eq!(
        game.choose("enchanter", 1, Some(stake)),
        Err(RunError::NotEnoughGold)
    );
}

#[test]
fn king_midas_offers_two_blessings() {
    let mut game = Game::new(None);
    let words = game.rng.words;
    game.choose("kingmidas", 1, None).unwrap();
    assert_eq!((game.state.gold, game.rng.words - words), (35, 160));
    let Phase::Blessing { offered } = &game.state.phase else {
        panic!("no blessings");
    };
    assert_eq!(offered.len(), 2);
    assert_ne!(offered[0], offered[1]);
    game.refuse(Action::LeaveShop, RunError::WrongPhase);
    game.refuse(Action::ChooseBlessing { choice: 2 }, RunError::NoSuchOption);
    for blessing in 0..10 {
        game.state.phase = Phase::Blessing {
            offered: vec![blessing],
        };
        let before = game.state.clone();
        game.act(Action::ChooseBlessing { choice: 0 }).unwrap();
        assert_eq!(game.state.phase, Phase::Shop);
        assert_ne!(game.state, before, "blessing {blessing}");
    }
    assert!(game.state.has_rule(RunRule::MidasGoblets));
    let goblets = game.state.pools.rare.iter().filter(|id| *id == "goblet");
    assert_eq!(goblets.count(), 6);
    assert_eq!(game.state.daily_max_hp, 750);
}

#[test]
fn a_wish_comes_true_on_day_11() {
    let mut game = Game::new(None);
    let stake = game.add("stake", 2);
    game.choose("celestia", 1, Some(stake)).unwrap();
    game.state.day = 9;
    game.next_day(true);
    assert_eq!(game.state.item(stake).unwrap().star, 2);
    game.next_day(true);
    let item = game.state.item(stake).unwrap();
    assert_eq!((item.star, item.wished), (3, false));
    assert_eq!(
        item.stats.damage,
        game.rules.items.get("stake").unwrap().star_stats[3].damage
    );
}

#[test]
fn every_perk_starts_and_gives_its_daily_effects() {
    let ids: Vec<String> = rules().perks.iter().map(|(id, _)| id.to_owned()).collect();
    assert_eq!(ids.len(), 32);
    let base = Game::new(None).state;
    for id in ids {
        let mut game = Game::new(Some(&id));
        let mut seen = game.state.slots != base.slots || game.state.pending != base.pending;
        seen |= game.state.gold != base.gold || !game.state.rules.is_empty();
        seen |= !game.state.inventory.is_empty();
        for day in 2..=10 {
            game.next_day(true);
            assert_eq!(game.state.day, day);
            seen |= !game.state.pending.is_empty() || !game.state.products.is_empty();
            seen |= !game.state.inventory.is_empty();
        }
        assert_eq!(seen, id != "perk0", "{id}");
    }
}

#[test]
fn perks_give_their_effects_on_the_right_day() {
    let gambit = Game::new(Some("perk23"));
    assert_eq!((gambit.state.gold, gambit.state.max_hp), (40, 400));

    let mut risky = Game::new(Some("perk28"));
    risky.next_day(true);
    assert_eq!(risky.state.items().next().unwrap().star, 1);

    let mut electric = Game::new(Some("perk12"));
    electric.next_day(true);
    assert_eq!(electric.state.shock_damage, 0);
    electric.next_day(true);
    assert_eq!(electric.state.shock_damage, 5);
    assert!(electric.state.slots.contains(&SlotKind::Shock));

    let mut sweet = Game::new(Some("perk9"));
    for _ in 0..4 {
        sweet.next_day(true);
    }
    assert_eq!((sweet.state.day, sweet.state.products.len()), (5, 2));

    let mut treasure = Game::new(Some("perk10"));
    treasure.state.gold = 1000;
    for _ in 1..5 {
        assert!(treasure.state.products.is_empty());
        treasure.act(Action::BuyLevel).unwrap();
    }
    assert_eq!(treasure.state.products.len(), 1);

    let foresight = Game::new(Some("perk26"));
    assert!(matches!(
        foresight.state.pending[..],
        [Pending::Discover(Discovery { locked: true, .. })]
    ));
}

#[test]
fn a_perk_is_drawn_from_the_chosen_ones() {
    let list = |ids: &[&str]| ids.iter().map(|&id| id.to_owned()).collect::<Vec<_>>();
    let mut rng = rng(3);
    let perk = draw_perk(&list(&["perk4", "perk7"]), &[], &mut rng).unwrap();
    assert!(perk == "perk4" || perk == "perk7");
    assert_eq!(rng.words, 2);
    let perk = draw_perk(&list(&["perk0"; 4]), &list(&["perk1"]), &mut rng);
    assert_eq!(perk.as_deref(), Some("perk1"));
    assert_eq!(rng.words, 4);
    assert_eq!(draw_perk(&[], &list(&["perk1"]), &mut rng), None);
}

#[test]
fn items_and_slots_change_at_the_start_of_a_day() {
    let mut game = Game::new(None);
    game.state.day = 1;
    let goblet = game.add("goblet", 3);
    let ring = game.add("turnbound_ring", 3);
    let shield = game.add("elven_shield", 2);
    game.add("potion_belt", 1);
    game.state.gold = 0;
    game.next_day(true);
    let state = &game.state;
    assert_eq!(state.gold, 45 + 30);
    assert_eq!(state.item(goblet).unwrap().price, 240 + 240);
    assert_eq!(state.item(shield).unwrap().stats.poison, 8.0 + 8.0);
    let plain = game.rules.items.get("turnbound_ring").unwrap().star_stats[3];
    let ring = state.item(ring).unwrap().stats;
    assert_eq!(ring.damage - plain.damage, 20.0);
    assert_eq!(ring.multicast - plain.multicast, 2.0);
    assert_eq!(state.products.len(), 2);
}

#[test]
fn slots_work_on_the_item_they_hold() {
    let mut game = Game::new(None);
    let kinds = [
        SlotKind::Midas,
        SlotKind::Time,
        SlotKind::Wild,
        SlotKind::Pandora,
    ];
    let mut ids = Vec::new();
    for (slot, kind) in (0..).zip(kinds) {
        game.state.slots[usize::from(slot)] = kind;
        let item = game.add("stake", 1);
        game.act(Action::Place { item, slot }).unwrap();
        ids.push(item);
    }
    game.state.pandora_copies[3] = 1;
    let hex = game.add("stake", 0);
    game.state.slots[4] = SlotKind::Hex;
    game.act(Action::Place { item: hex, slot: 4 }).unwrap();
    let plain = game.state.item(ids[0]).unwrap().clone();

    let words = game.rng.words;
    game.next_day(true);
    assert_eq!(game.state.item(ids[0]).unwrap().price, plain.price + 50);
    let faster = game.state.item(ids[1]).unwrap().stats.cooldown;
    assert!(faster < plain.stats.cooldown && faster >= 1.0);
    // The Wild Slot has a new item with the same star level.
    let wild = game.state.tower[2].as_ref().unwrap();
    assert!(wild.id != ids[2] && wild.star == 1);
    assert!([40, 60, 80, 100].contains(&wild.price));
    assert_eq!(game.slugs().len(), 6);
    let cursed = game.state.item(hex).unwrap().stats;
    let base = game.rules.items.get("stake").unwrap().star_stats[0];
    let gained =
        |stats: &oakentower_model::ItemStats| stats.poison + stats.burn + stats.bleed + stats.shock;
    assert_eq!(gained(&cursed) - gained(&base), 1.0);
    // 2 words for the Hex Slot, 2 for the rarity and 16 for each item of that rarity.
    assert!([36, 52].contains(&(game.rng.words - words)));
}

#[test]
fn every_potion_and_candy_has_an_effect() {
    let rules = rules();
    for def in rules.products.iter() {
        let usable = matches!(def.product.kind, ProductKind::Potion | ProductKind::Candy);
        let effect = potions::effect_of(&def.product, 0);
        assert_eq!(effect.is_some(), usable, "{}", def.product);
    }
}

#[test]
fn potion_pools_only_hold_known_potions() {
    let rules = rules();
    let packs: Vec<String> = ["Dark", "Neutral", "Witch"].map(ToOwned::to_owned).into();
    let sizes = [
        (potions::PotionPool::Lesser, 8),
        (potions::PotionPool::Vial, 12),
        (potions::PotionPool::Regular, 19),
        (potions::PotionPool::Essence, 2),
        (potions::PotionPool::Major, 9),
    ];
    for (pool, size) in sizes {
        let ids = pool.potions(&packs);
        assert_eq!(ids.len(), size, "{pool:?}");
        for id in ids {
            assert!(
                rules.products.get(&ProductRef::potion(id)).is_some(),
                "{id}"
            );
        }
        let mut rng = rng(1);
        pool.draw(&packs, &mut rng);
        assert_eq!(rng.words, 16 * size, "{pool:?}");
    }
    let mut rng = rng(9);
    for _ in 0..1000 {
        let potion = potions::draw_potion(&packs, &mut rng);
        assert!(rules.products.get(&potion).is_some());
    }
}

#[test]
fn potions_change_items_and_the_run() {
    let mut game = Game::new(None);
    let stake = game.add("stake", 0);
    let plain = game.state.item(stake).unwrap().clone();
    game.drink("sharpness_oil", Target::Item(stake)).unwrap();
    game.drink("gold_plating", Target::Item(stake)).unwrap();
    game.drink("dark_essence", Target::Item(stake)).unwrap();
    let item = game.state.item(stake).unwrap();
    assert_eq!(item.stats.damage, plain.stats.damage + 4.0);
    assert_eq!(item.stats.crit, plain.stats.crit + 15.0);
    assert_eq!(item.price, 2 * plain.price);
    assert!(item.has_type("dark", &game.rules));
    assert_eq!(
        game.drink("dark_essence", Target::Item(stake)),
        Err(RunError::InvalidTarget)
    );
    game.state.products.clear();

    game.drink("mirror_elixir", Target::Item(stake)).unwrap();
    let copy = game.state.inventory.last().unwrap();
    assert_eq!((copy.stats, copy.price), (plain.stats, plain.price));
    assert_eq!(game.state.pending, [Pending::Merge { item: copy.id }]);

    game.drink("vaultkeeper_potion", Target::None).unwrap();
    assert_eq!(
        (game.state.gold, game.state.income, game.state.xp),
        (75, 55, 8)
    );
    game.drink("liquid_knowledge", Target::None).unwrap();
    assert_eq!((game.state.level, game.state.xp), (2, 8));
    game.drink("value_potion", Target::None).unwrap();
    assert!(
        game.state
            .pending
            .contains(&Pending::TakeOffer { copies: 1 })
    );
    assert!(game.state.products.is_empty());
}

#[test]
fn some_targets_are_refused() {
    let mut game = Game::new(None);
    let skybolt = game.add("skybolt", 1);
    let plain = game.add("stake", 0);
    let product = |game: &mut Game, id: &str| game.state.add_product(ProductRef::potion(id));
    for (potion, target, error) in [
        ("shock_vial", Target::Item(skybolt), RunError::InvalidTarget),
        (
            "starlight_potion",
            Target::Item(skybolt),
            RunError::InvalidTarget,
        ),
        (
            "crownforge_brew",
            Target::Item(plain),
            RunError::InvalidTarget,
        ),
        (
            "jar_of_charges",
            Target::Item(plain),
            RunError::InvalidTarget,
        ),
        ("damage_vial", Target::None, RunError::TargetNeeded),
        ("damage_vial", Target::Item(999), RunError::UnknownItem(999)),
        ("ink", Target::Slot(0), RunError::InvalidTarget),
        ("ink", Target::Slot(6), RunError::NoSuchSlot),
    ] {
        let product = product(&mut game, potion);
        game.refuse(Action::Use { product, target }, error);
    }
    let chest = game
        .state
        .add_product(ProductRef::new(ProductKind::Chest, "epic"));
    game.refuse(
        Action::Use {
            product: chest,
            target: Target::None,
        },
        RunError::NotUsable,
    );
}

#[test]
fn ink_frees_an_empty_slot_for_the_next_bonus() {
    let mut game = Game::new(Some("perk4"));
    let slot = game
        .state
        .slots
        .iter()
        .position(|kind| *kind == SlotKind::Heal);
    let slot = slot.unwrap();
    game.drink("ink", Target::Slot(slot as u8)).unwrap();
    assert_eq!(game.state.slots[slot], SlotKind::Normal);
    game.state.gain_slot(SlotKind::Burn);
    assert_eq!(game.state.slots[slot], SlotKind::Burn);
}

#[test]
fn candy_gets_stronger_and_items_react_to_potions() {
    let mut game = Game::new(None);
    let stake = game.add("stake", 0);
    let damage = |game: &Game, id| game.state.item(id).unwrap().stats.damage;
    let before = damage(&game, stake);
    game.drink("candy_cherry_bite", Target::Item(stake))
        .unwrap();
    game.drink("candy_cherry_bite", Target::Item(stake))
        .unwrap();
    assert_eq!(damage(&game, stake) - before, 3.0 + 6.0);
    game.drink("candy_mint_drop", Target::None).unwrap();
    assert_eq!(game.state.max_hp, 500 + 150);

    let staff = game.add("wicked_staff", 0);
    let bloom = game.add("nightbloom", 0);
    let candle = game.add("candle", 0);
    game.state.item_mut(candle).unwrap().stacks = 1;
    let (staff_before, bloom_before) = (damage(&game, staff), damage(&game, bloom));
    let shield = game.state.item(bloom).unwrap().stats.shield;
    for _ in 0..2 {
        game.drink("damage_vial", Target::Item(staff)).unwrap();
    }
    // Twice 3 from the vial and 5 from the staff, once 3 from the wax.
    assert_eq!(damage(&game, staff) - staff_before, 19.0);
    assert_eq!(damage(&game, bloom) - bloom_before, 3.0);
    assert_eq!(game.state.item(bloom).unwrap().stats.shield - shield, 2.0);
    assert_eq!(game.state.item(candle).unwrap().stacks, 0);
}

#[test]
fn selling_pays_half_the_price() {
    let mut game = Game::new(None);
    // Recorded sales: a Treasure Chest for 28 gold, then its two Goblets for 10 each.
    let chest = game.add("treasure_chest", 0);
    game.state.gold = 45;
    game.act(Action::SellItem { item: chest }).unwrap();
    assert_eq!(game.state.gold, 73);
    assert_eq!(game.slugs(), ["goblet", "goblet"]);
    for gold in [83, 93] {
        let item = game.state.items().next().unwrap().id;
        game.act(Action::SellItem { item }).unwrap();
        assert_eq!(game.state.gold, gold);
    }
    assert!(game.state.pending.is_empty());

    let product = ProductRef::new(ProductKind::Chest, "epic");
    let product = game.state.add_product(product);
    game.act(Action::SellChest { product }).unwrap();
    assert_eq!(game.state.gold, 113);
    let product = game.state.add_product(ProductRef::potion("ink"));
    game.refuse(Action::SellChest { product }, RunError::NotSellable);
}

#[test]
fn items_move_between_tower_and_inventory() {
    let mut game = Game::new(None);
    let (a, b) = (game.add("stake", 0), game.add("amber", 0));
    game.act(Action::Place { item: a, slot: 2 }).unwrap();
    game.act(Action::Place { item: b, slot: 2 }).unwrap();
    assert_eq!(game.state.tower[2].as_ref().unwrap().id, b);
    assert_eq!(game.state.inventory[0].id, a);
    game.act(Action::Place { item: a, slot: 3 }).unwrap();
    game.act(Action::Place { item: a, slot: 2 }).unwrap();
    assert_eq!(game.state.tower[3].as_ref().unwrap().id, b);
    game.act(Action::Store { item: b }).unwrap();
    assert!(game.state.tower[3].is_none());

    game.refuse(Action::Place { item: a, slot: 6 }, RunError::NoSuchSlot);
    let turn = Action::Turn {
        item: a,
        rotation: Rotation::Up,
    };
    game.refuse(turn, RunError::Locked);
    game.choose("backpack_girl", 1, None).unwrap();
    game.act(turn).unwrap();
    assert_eq!(game.state.item(a).unwrap().rotation, Some(Rotation::Up));
}

#[test]
fn pending_effects_keep_the_shop_open() {
    let mut game = Game::new(None);
    game.choose("potionshop", 0, None).unwrap();
    game.refuse(Action::LeaveShop, RunError::PendingEffects);
    assert_eq!(
        game.state.pending.remove(0),
        Pending::PotionShop { steal: true }
    );
    game.act(Action::LeaveShop).unwrap();
    game.refuse(Action::LeaveShop, RunError::WrongPhase);
    game.refuse(
        Action::ChooseOption {
            encounter: 0,
            option: 0,
            target: None,
        },
        RunError::WrongPhase,
    );
}

/// Plays a run with simple choices until it ends.
fn play_on(state: &mut RunState, rules: &Rules, rng: &mut Counting, days: usize) {
    for _ in 0..days {
        while state.phase != Phase::Shop {
            let action = match &state.phase {
                Phase::Encounter { offered } => {
                    let options = &rules.encounters.get(&offered[0]).unwrap().options;
                    Action::ChooseOption {
                        encounter: 0,
                        option: usize::from(options[0].needs_target()),
                        target: None,
                    }
                }
                _ => Action::ChooseBlessing { choice: 0 },
            };
            // An option the player cannot pay for is skipped.
            if state.apply(action, rules, rng).is_err() {
                state.phase = Phase::Shop;
            }
        }
        state.pending.clear();
        while state.gold >= economy::level_price(state.level, state.xp) {
            state.apply(Action::BuyLevel, rules, rng).unwrap();
        }
        state.apply(Action::LeaveShop, rules, rng).unwrap();
        let won = rng.next_u32().is_multiple_of(2);
        state
            .apply(Action::FinishFight { won }, rules, rng)
            .unwrap();
        if matches!(state.phase, Phase::Over(_)) {
            return;
        }
    }
}

#[test]
fn a_snapshot_continues_like_the_original() {
    for seed in 0..20 {
        let rules = rules();
        let mut original_rng = rng(seed);
        let mut original =
            RunState::new(setup(Some("perk22")), &rules, &mut original_rng).expect("start");
        play_on(&mut original, &rules, &mut original_rng, 5);
        let (mut copy, mut copy_rng) = (original.clone(), original_rng.clone());
        if matches!(original.phase, Phase::Over(_)) {
            continue;
        }
        play_on(&mut original, &rules, &mut original_rng, 30);
        play_on(&mut copy, &rules, &mut copy_rng, 30);
        assert_eq!(original, copy);
        assert_eq!(original_rng.words, copy_rng.words);
        assert!(matches!(original.phase, Phase::Over(_)), "seed {seed}");
    }
}
