//! Rules of a run through the public API.

use oakentower_catalog::{Catalog, RunPools, RunRule, StatChange};
use oakentower_environment::{
    Action, Pending, Phase, Purchase, Reward, Rules, RunError, RunOutcome, RunSetup, RunState,
    Target, WheelPrize, draw_perk, economy, potions, shards,
};
use oakentower_model::{PassStat, ProductKind, ProductRef, SlotKind};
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

/// Short pools that keep the expected results readable.
fn pools() -> RunPools {
    let list = |items: &[&str]| items.iter().map(|&item| ProductRef::item(item)).collect();
    RunPools {
        items: [
            list(&["stake", "nightbloom"]),
            list(&["goblet", "wicked_staff", "lunar_codex"]),
            list(&["amber", "candle"]),
            list(&["wand", "doom_guide"]),
        ],
        essences: Vec::new(),
    }
}

fn setup(perk: Option<&str>) -> RunSetup {
    RunSetup {
        packs: vec!["dark".to_owned(), "moon".to_owned()],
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
        let mut state = RunState::new(setup(perk), &rules, &mut rng).expect("start");
        state.pools = pools().into();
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
        self.state
            .items
            .iter()
            .map(|item| item.state.slug.as_str())
            .collect()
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
    let before = game.state.item(codex).unwrap().state.stats;
    game.act(Action::BuyLevel).unwrap();
    let after = game.state.item(codex).unwrap().state.stats;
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
fn discount_license_applies_before_the_day_six_shop() {
    let mut game = Game::new(None);
    game.state.day = 6;
    game.state.gold = 71;
    game.choose("salesman", 1, None).unwrap();
    assert_eq!(game.state.phase, Phase::Shop);
    assert_eq!((game.state.gold, game.state.reroll_discount), (86, 1));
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
fn a_revival_keeps_the_encounter_of_the_day_without_repeating_it() {
    let mut game = Game::new(None);
    (game.state.day, game.state.lives) = (7, 1);
    game.next_day(false);
    game.act(Action::ChooseOption {
        encounter: 0,
        option: 1,
        target: None,
    })
    .unwrap();
    assert_eq!(game.offered(), ["cleric"]);
    let chest = ProductRef::new(ProductKind::Chest, "epic");
    assert_eq!(game.state.products[0].product, chest);
    game.next_day(true);
    assert_eq!((game.state.day, game.offered().len()), (9, 2));
    assert!(!game.offered().iter().any(|id| id == "cleric"));
}

#[test]
fn recorded_revivals_keep_bishop_and_fountain_on_schedule() {
    for day in [10, 13] {
        let mut game = Game::new(None);
        (game.state.day, game.state.lives) = (day - 1, 1);
        game.next_day(false);
        assert_eq!(game.offered(), ["miriel"]);
        game.act(Action::ChooseOption {
            encounter: 0,
            option: 0,
            target: None,
        })
        .unwrap();
        assert_eq!(game.state.lives, 2);
        game.next_day(true);
        if day == 10 {
            assert_eq!(game.offered(), ["bishop"]);
        } else {
            assert_eq!(
                game.state.pending,
                [Pending::Fountain(ProductRef::potion("holy_water"))]
            );
        }
        game.next_day(true);
        assert!(game.offered().is_empty() && game.state.pending.is_empty());
    }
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
            // The Witch Bargain gives nothing in this version.
            let changes = (id.as_str(), option) != ("mr_spook", 1);
            assert_eq!(game.state != before, changes, "{id} {option}");
        }
    }
}

#[test]
fn options_give_what_they_promise() {
    let mut game = Game::new(None);
    game.choose("priest", 0, None).unwrap();
    assert_eq!((game.state.max_hp, game.state.gold), (925, 65));

    game.choose("elvenarcher", 1, None).unwrap();
    let bow = game.state.items.last().unwrap();
    assert_eq!(bow.state.slug, "regular_bow");
    assert!(bow.has_type("Elven", &game.rules));
    let plain = game.rules.items.get("regular_bow").unwrap().star_stats[0];
    assert_eq!(bow.state.stats.multicast, plain.multicast + 4.0);

    game.choose("katya", 0, None).unwrap();
    let spear = game.state.items.last().unwrap();
    assert_eq!(spear.state.granted_tags.len(), 5);
    // The packs of the run come first.
    assert!(
        spear.state.granted_tags[..2]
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
    game.state.item_mut(stake).unwrap().state.stats.damage += 7.0;
    let plain = game.rules.items.get("stake").unwrap().star_stats;
    game.choose("enchanter", 1, Some(stake)).unwrap();
    let item = game.state.item(stake).unwrap();
    assert_eq!((game.state.gold, item.state.star), (40, 1));
    assert_eq!(item.state.stats.damage, plain[1].damage + 7.0);
    assert_eq!(item.state.stats.cost, 2.0 * plain[0].cost);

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
    let goblets = game.state.pools.items[1]
        .iter()
        .filter(|id| id.id == "goblet");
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
    assert_eq!(game.state.item(stake).unwrap().state.star, 2);
    game.next_day(true);
    let item = game.state.item(stake).unwrap();
    assert_eq!((item.state.star, item.wished), (3, false));
    assert_eq!(
        item.state.stats.damage,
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
        seen |= !game.state.items.is_empty();
        for day in 2..=10 {
            game.next_day(true);
            assert_eq!(game.state.day, day);
            seen |= !game.state.pending.is_empty() || !game.state.products.is_empty();
            seen |= !game.state.items.is_empty();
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
    assert_eq!(risky.state.items.first().unwrap().state.star, 1);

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
        [Pending::Reward(Reward { locked: true, .. })]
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
    assert_eq!(draw_perk(&list(&["perk0"; 4]), &[], &mut rng), None);
    assert_eq!(rng.words, 4);
    // Next to another choice, an empty place can win and is not drawn again.
    let choice = list(&["perk4", "perk0", "perk0", "perk0"]);
    let mut empty = 0;
    for _ in 0..400 {
        let words = rng.words;
        let perk = draw_perk(&choice, &list(&["perk1"]), &mut rng).unwrap();
        assert_eq!(rng.words - words, 2);
        assert_ne!(perk, "perk1");
        empty += usize::from(perk == "perk0");
    }
    assert!((250..350).contains(&empty), "{empty}");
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
    assert_eq!(state.item(goblet).unwrap().state.stats.cost, 160.0 + 240.0);
    assert_eq!(state.item(shield).unwrap().state.stats.poison, 8.0 + 8.0);
    let plain = game.rules.items.get("turnbound_ring").unwrap().star_stats[3];
    let ring = state.item(ring).unwrap().state.stats;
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
    let slugs = ["stake", "novice_blade", "bone_club", "regular_bow"];
    for ((slot, kind), slug) in (0..).zip(kinds).zip(slugs) {
        game.state.slots[usize::from(slot)] = kind.clone();
        // A 1-star copy would merge with its original.
        let item = game.add(slug, u8::from(kind != SlotKind::Pandora));
        game.act(Action::Place { item, slot }).unwrap();
        ids.push(item);
    }
    game.state.pandora_copies[3] = 1;
    let hex = game.add("stake", 0);
    game.state.slots[4] = SlotKind::Hex;
    game.act(Action::Place { item: hex, slot: 4 }).unwrap();
    let plain = game.state.item(ids[0]).unwrap().clone();
    let slow = game.state.item(ids[1]).unwrap().state.stats.cooldown;

    let words = game.rng.words;
    game.next_day(true);
    assert_eq!(
        game.state.item(ids[0]).unwrap().state.stats.cost,
        plain.state.stats.cost + 50.0
    );
    let faster = game.state.item(ids[1]).unwrap().state.stats.cooldown;
    assert!(faster < slow && faster >= 1.0);
    // The Wild Slot has a new item with the same star level.
    let wild = game.state.on_slot(2).unwrap();
    assert!(wild.id != ids[2] && wild.state.star == 1);
    assert!([40.0, 60.0, 80.0, 100.0].contains(&wild.state.stats.cost));
    assert_eq!(game.slugs().len(), 6);
    let cursed = game.state.item(hex).unwrap().state.stats;
    let base = game.rules.items.get("stake").unwrap().star_stats[0];
    let gained =
        |stats: &oakentower_model::ItemStats| stats.poison + stats.burn + stats.bleed + stats.shock;
    assert_eq!(gained(&cursed) - gained(&base), 1.0);
    // 2 words for the Hex Slot, 2 for the rarity and 16 for each item of that rarity.
    assert!([36, 52].contains(&(game.rng.words - words)));
}

/// The counterpart to build import, which must not repeat these gains.
#[test]
fn time_and_hex_slots_act_once_per_new_day() {
    let mut game = Game::new(None);
    let (time, hex) = (game.add("bone_club", 0), game.add("stake", 0));
    game.state.slots[0] = SlotKind::Time;
    game.state.slots[3] = SlotKind::Hex;
    game.act(Action::Place {
        item: time,
        slot: 0,
    })
    .unwrap();
    game.act(Action::Place { item: hex, slot: 3 }).unwrap();
    game.state.item_mut(time).unwrap().state.stats.cooldown = 9.5;
    game.state.item_mut(hex).unwrap().state.stats.poison = 6.0;
    let debuffs = |game: &Game| {
        let stats = game.state.item(hex).unwrap().state.stats;
        stats.poison + stats.burn + stats.bleed + stats.shock
    };
    let before = debuffs(&game);
    // 5% is 0.475, then 0.45. A tie rounds to the even tenth.
    for (days, cooldown) in [(1.0, 9.0), (2.0, 8.6)] {
        game.next_day(true);
        let stats = game.state.item(time).unwrap().state.stats;
        assert!(
            (stats.cooldown - cooldown).abs() < 1e-9,
            "{}",
            stats.cooldown
        );
        assert_eq!(debuffs(&game), before + days);
    }
}

#[test]
fn shard_amounts_grow_with_the_potency_of_the_receiver() {
    let rules = rules();
    for (slug, stat, amounts) in [
        ("blue_shard", PassStat::CheapRerolls, [1, 2, 5]),
        ("dark_shard", PassStat::ItemDamage, [2, 3, 6]),
        ("green_shard", PassStat::MaxHp, [200, 225, 300]),
        ("orange_shard", PassStat::Gold, [15, 16, 19]),
        ("purple_shard", PassStat::Xp, [8, 12, 24]),
    ] {
        let effect = rules.items.get(slug).unwrap().pass_effect.expect(slug);
        assert_eq!(effect.stat, stat, "{slug}");
        assert_eq!(
            [0, 1, 4].map(|potency| effect.amount(potency)),
            amounts,
            "{slug}"
        );
    }
    let with_effect = rules
        .items
        .iter()
        .filter(|(_, def)| def.pass_effect.is_some());
    assert_eq!(with_effect.count(), 5);
    let prismatic = [0, 1, 2, 3, 4].map(shards::prismatic_shard_potency);
    assert_eq!(prismatic, [Some(1), Some(2), Some(3), Some(4), None]);
    assert_eq!(shards::FLASK_OF_SHARDS_POTENCY, 1);
}

#[test]
fn owned_copies_of_a_colored_shard_stay_separate() {
    let mut game = Game::new(None);
    game.state.phase = Phase::Shop;
    game.state.gold = 100;
    for slug in ["blue_shard", "prismatic_shard"] {
        for _ in 0..3 {
            let purchase = Purchase {
                product: ProductRef::item(slug),
                star: 0,
                copies: 1,
                price: 6,
                bonus: StatChange::default(),
            };
            game.state
                .buy(&purchase, &game.rules, &mut game.rng)
                .unwrap();
        }
    }
    let shards = ["blue_shard", "blue_shard", "blue_shard", "prismatic_shard"];
    assert_eq!(game.slugs(), shards);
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
fn lesser_potions_match_the_shop_pool_in_draw_order() {
    let ids = potions::PotionPool::Lesser.potions(&[]);
    assert_eq!(&ids[5..7], ["lesser_heal_potion", "lesser_health_potion"]);
    let products: Vec<_> = ids.into_iter().map(ProductRef::potion).collect();
    assert_eq!(products, rules().shop_pools.lesser_potions);
}

#[test]
fn potion_pools_only_hold_known_potions() {
    let rules = rules();
    let packs: Vec<String> = ["dark", "neutral", "witch"].map(ToOwned::to_owned).into();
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
    assert_eq!(item.state.stats.damage, plain.state.stats.damage + 4.0);
    assert_eq!(item.state.stats.crit, plain.state.stats.crit + 15.0);
    assert_eq!(item.state.stats.cost, 2.0 * plain.state.stats.cost);
    assert!(item.has_type("dark", &game.rules));
    // A second one is used up without an effect.
    let before = item.clone();
    game.drink("dark_essence", Target::Item(stake)).unwrap();
    assert_eq!(game.state.item(stake), Some(&before));
    assert!(game.state.products.is_empty());

    game.drink("mirror_elixir", Target::Item(stake)).unwrap();
    let copy = game.state.items.last().unwrap();
    assert_eq!(
        (copy.state.stats, copy.state.stats.cost),
        (plain.state.stats, plain.state.stats.cost)
    );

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
fn essences_add_types_up_to_fourteen() {
    let mut game = Game::new(None);
    let stake = game.add("stake", 0);
    // Stake is a Dagger and a Vampire.
    let filler = |count: usize| (0..count).map(|i| format!("Filler {i}")).collect();
    for (granted, added) in [(11, true), (12, false)] {
        game.state.items[0].state.granted_tags = filler(granted);
        game.drink("dark_essence", Target::Item(stake)).unwrap();
        let item = game.state.item(stake).unwrap();
        assert_eq!(item.has_type("dark", &game.rules), added);
        assert!(game.state.products.is_empty());
    }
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
    let damage = |game: &Game, id| game.state.item(id).unwrap().state.stats.damage;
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
    game.state.item_mut(candle).unwrap().state.stacks = 1.0;
    let (staff_before, bloom_before) = (damage(&game, staff), damage(&game, bloom));
    let shield = game.state.item(bloom).unwrap().state.stats.shield;
    for _ in 0..2 {
        game.drink("damage_vial", Target::Item(staff)).unwrap();
    }
    // Twice 3 from the vial and 5 from the staff, once 3 from the wax.
    assert_eq!(damage(&game, staff) - staff_before, 19.0);
    assert_eq!(damage(&game, bloom) - bloom_before, 3.0);
    assert_eq!(
        game.state.item(bloom).unwrap().state.stats.shield - shield,
        2.0
    );
    assert_eq!(game.state.item(candle).unwrap().state.stacks, 0.0);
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
        let item = game.state.items.first().unwrap().id;
        game.act(Action::SellItem { item }).unwrap();
        assert_eq!(game.state.gold, gold);
    }
    assert!(game.state.pending.is_empty());

    let product = ProductRef::new(ProductKind::Chest, "epic");
    let product = game.state.add_product(product);
    game.act(Action::SellProduct { product }).unwrap();
    assert_eq!(game.state.gold, 113);
    let product = game.state.add_product(ProductRef::potion("ink"));
    game.refuse(Action::SellProduct { product }, RunError::NotSellable);
}

#[test]
fn items_move_between_tower_and_inventory() {
    let mut game = Game::new(None);
    let (a, b) = (game.add("stake", 0), game.add("amber", 0));
    game.act(Action::Place { item: a, slot: 2 }).unwrap();
    game.act(Action::Place { item: b, slot: 2 }).unwrap();
    assert_eq!(game.state.on_slot(2).unwrap().id, b);
    assert_eq!(game.state.item(a).unwrap().state.slot, None);
    game.act(Action::Place { item: a, slot: 3 }).unwrap();
    game.act(Action::Place { item: a, slot: 2 }).unwrap();
    assert_eq!(game.state.on_slot(3).unwrap().id, b);
    game.act(Action::Store { item: b }).unwrap();
    assert!(game.state.on_slot(3).is_none());

    game.refuse(Action::Place { item: a, slot: 6 }, RunError::NoSuchSlot);
    let turn = Action::Turn {
        item: a,
        quarter_turns: 3,
    };
    game.refuse(turn, RunError::Locked);
    game.choose("backpack_girl", 1, None).unwrap();
    game.act(turn).unwrap();
    assert_eq!(game.state.item(a).unwrap().state.quarter_turns, 3);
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

/// Max HP and level of recorded towers, with the choices that lead to exactly this value.
///
/// `data/mechanics/max-hp.md` describes the rules and the recorded runs that confirm them.
#[test]
fn recorded_max_hp_follows_from_levels_and_choices() {
    #[derive(Clone, Copy)]
    enum Step {
        /// Levels up to this one.
        To(u16),
        /// Chooses this option.
        Choose(&'static str, usize),
        HolyWater,
    }
    use Step::{Choose, HolyWater, To};
    const HEALING_TOUCH: Step = Choose("priest", 0);
    const BLESSING: Step = Choose("priest", 1);
    const LIFESURGE: Step = Choose("cleric", 0);
    const VITALITY: Step = Choose("cleric", 1);
    const EXALTATION: Step = Choose("bishop", 0);
    const BENEDICTION: Step = Choose("bishop", 1);
    let towers: [(Option<&str>, i64, &[Step]); 24] = [
        (None, 658, &[To(2)]),
        (None, 916, &[To(3)]),
        (Some("perk23"), 400, &[]),
        (Some("perk23"), 532, &[To(2)]),
        (None, 925, &[HEALING_TOUCH]),
        (None, 958, &[To(2), BLESSING]),
        (None, 1029, &[BLESSING, To(2)]),
        (None, 1181, &[HEALING_TOUCH, To(2)]),
        (None, 1217, &[To(2), HEALING_TOUCH]),
        (None, 1695, &[To(3), HEALING_TOUCH]),
        (None, 2376, &[To(3), HEALING_TOUCH, To(4)]),
        (None, 3430, &[To(3), HEALING_TOUCH, To(5)]),
        (None, 5026, &[To(3), HEALING_TOUCH, To(6)]),
        (None, 7368, &[To(3), HEALING_TOUCH, To(7)]),
        (None, 9716, &[To(3), HEALING_TOUCH, To(6), LIFESURGE, To(7)]),
        (
            None,
            10_276,
            &[To(3), HEALING_TOUCH, To(6), VITALITY, To(7)],
        ),
        (
            None,
            12_950,
            &[To(3), HEALING_TOUCH, To(7), LIFESURGE, To(8)],
        ),
        (
            None,
            16_749,
            &[To(3), HEALING_TOUCH, To(7), LIFESURGE, To(9)],
        ),
        (
            None,
            16_216,
            &[To(3), HEALING_TOUCH, To(6), LIFESURGE, To(7), BENEDICTION],
        ),
        (
            None,
            19_950,
            &[To(3), HEALING_TOUCH, To(7), LIFESURGE, To(8), EXALTATION],
        ),
        (
            None,
            22_332,
            &[
                To(3),
                HEALING_TOUCH,
                To(6),
                LIFESURGE,
                To(8),
                EXALTATION,
                To(9),
            ],
        ),
        (
            None,
            25_749,
            &[
                To(3),
                HEALING_TOUCH,
                To(7),
                LIFESURGE,
                To(9),
                EXALTATION,
                To(10),
            ],
        ),
        (
            None,
            30_534,
            &[
                To(3),
                HEALING_TOUCH,
                To(6),
                VITALITY,
                To(9),
                EXALTATION,
                To(12),
            ],
        ),
        (
            None,
            46_691,
            &[
                To(3),
                HEALING_TOUCH,
                To(6),
                LIFESURGE,
                To(9),
                EXALTATION,
                To(10),
                HolyWater,
                To(13),
            ],
        ),
    ];
    for (perk, max_hp, steps) in towers {
        let mut game = Game::new(perk);
        game.state.gold = 5000;
        for step in steps {
            match *step {
                To(level) => {
                    while game.state.level < level {
                        game.act(Action::BuyLevel).unwrap();
                    }
                }
                Choose(id, option) => game.choose(id, option, None).unwrap(),
                HolyWater => game.drink("holy_water", Target::None).unwrap(),
            }
        }
        assert_eq!(game.state.max_hp, max_hp);
    }
}

/// Lost fights of recorded runs up to the day that starts with 45 more gold than the income.
///
/// With 2 lives from the Cleric on day 8, the lives run out on exactly this day in all of the
/// 13 recorded runs that have such a day. That fits Miriel.
#[test]
fn recorded_runs_come_back_when_the_lives_run_out() {
    let runs: [(&[u16], u16); 13] = [
        (&[2, 3, 4, 7, 8], 9),
        (&[4, 5, 8, 9], 10),
        (&[4, 9, 11, 12], 13),
        (&[2, 8, 11, 12], 13),
        (&[1, 2, 10, 11, 12], 13),
        (&[1, 9, 10, 12], 13),
        (&[1, 3, 6, 9], 10),
        (&[1, 2, 3, 6, 8], 10),
        (&[3, 6, 8, 9], 10),
        (&[1, 2, 3, 9, 12], 14),
        (&[7, 8, 9], 10),
        (&[1, 2, 10, 11, 13], 14),
        (&[6, 11, 12], 13),
    ];
    for (losses, last) in runs {
        let mut game = Game::new(None);
        for day in 1..last {
            if day == 8 {
                game.choose("cleric", 0, None).unwrap();
            }
            game.next_day(!losses.contains(&day));
            game.state.trophies = 0;
            assert!(game.state.lives > 0, "{losses:?} after day {day}");
        }
        game.next_day(false);
        assert_eq!(
            (game.state.lives, game.offered()),
            (0, &["miriel".to_owned()][..])
        );
        let gold = game.state.gold;
        game.act(Action::ChooseOption {
            encounter: 0,
            option: 0,
            target: None,
        })
        .unwrap();
        assert_eq!(game.state.gold, gold + 45);
    }
}

fn products(game: &Game) -> Vec<&str> {
    let products = game.state.products.iter();
    products.map(|owned| owned.product.id.as_str()).collect()
}

#[test]
fn copies_merge_as_soon_as_there_are_enough() {
    let mut game = Game::new(None);
    let (a, b) = (game.add("stake", 0), game.add("stake", 0));
    game.act(Action::Place { item: b, slot: 4 }).unwrap();
    game.state.item_mut(a).unwrap().state.stats.damage += 7.0;
    let words = game.rng.words;
    game.drink("mirror_elixir", Target::Item(a)).unwrap();
    assert_eq!((game.slugs().len(), game.rng.words - words), (1, 2));
    let item = &game.state.items[0];
    let plain = game.rules.items.get("stake").unwrap().star_stats;
    assert_eq!((item.state.star, item.state.slot), (1, Some(4)));
    assert_eq!(item.state.stats.damage, plain[1].damage + 7.0);
    assert_eq!(item.state.stats.cost, 2.0 * plain[0].cost);
    assert_eq!(products(&game), ["rare"]);
}

#[test]
fn some_merges_give_no_chest() {
    let mut game = Game::new(None);
    let (one, other) = (game.add("stake", 0), game.add("stake", 1));
    let words = game.rng.words;
    game.drink("starlight_potion", Target::Item(one)).unwrap();
    assert_eq!(game.state.item(one).unwrap().state.star, 2);
    assert!(game.state.item(other).is_none());
    assert!(products(&game).is_empty());

    // A Pandora's Slot copies in the morning.
    game.state.slots[0] = SlotKind::Pandora;
    game.state.pandora_copies[0] = 2;
    let amber = game.add("amber", 0);
    game.act(Action::Place {
        item: amber,
        slot: 0,
    })
    .unwrap();
    game.next_day(true);
    let merged = game.state.on_slot(0).unwrap();
    assert_eq!(
        (merged.state.slug.as_str(), merged.state.star),
        ("amber", 1)
    );
    assert!(products(&game).is_empty());
    assert_eq!(game.rng.words, words);
}

#[test]
fn a_perk_merges_two_stars_once() {
    let mut game = Game::new(Some("perk21"));
    for slug in ["stake", "stake", "amber", "amber"] {
        game.add(slug, 2);
    }
    game.state.day = 5;
    game.next_day(true);
    assert_eq!(game.state.items.len(), 4);
    game.next_day(true);
    let stars: Vec<_> = game
        .state
        .items
        .iter()
        .map(|item| item.state.star)
        .collect();
    assert_eq!(stars, [3, 2, 2]);
    assert!(!game.state.has_rule(RunRule::MergeTwoStarsOnce));
}

#[test]
fn a_chest_offers_items_to_take() {
    let mut game = Game::new(None);
    game.choose("backpack_girl", 0, None).unwrap();
    let product = game.state.products[0].id;
    let words = game.rng.words;
    game.act(Action::Open { product }).unwrap();
    assert_eq!(game.rng.words - words, 16 * 5);
    assert!(game.state.products.is_empty());
    let [Pending::Reward(reward)] = &game.state.pending[..] else {
        panic!("no reward");
    };
    assert_eq!(reward.offers.len(), 3);
    let second = reward.offers[1].clone();
    game.refuse(Action::TakeReward { choice: 3 }, RunError::NoSuchOption);
    game.refuse(Action::LeaveShop, RunError::PendingEffects);
    game.act(Action::TakeReward { choice: 1 }).unwrap();
    assert_eq!(game.slugs(), [second.id.as_str()]);
    // The item can now come again.
    assert_eq!(game.state.pools.items[2].last(), Some(&second));
    game.refuse(Action::TakeReward { choice: 0 }, RunError::NoSuchOption);

    let present = ProductRef::new(ProductKind::Present, "red_present");
    let product = game.state.add_product(present);
    let gold = game.state.gold;
    game.act(Action::SellProduct { product }).unwrap();
    assert_eq!(game.state.gold, gold + 15);
}

#[test]
fn perks_let_the_player_discover_products() {
    let mut rare = Game::new(Some("perk24"));
    rare.state.pools.items[1].push(ProductRef::item("green_shard"));
    rare.state.day = 2;
    let words = rare.rng.words;
    rare.next_day(true);
    assert_eq!(rare.rng.words - words, 16 * 4);
    let [Pending::Reward(reward)] = &rare.state.pending[..] else {
        panic!("no reward");
    };
    assert_eq!(reward.offers.len(), 3);
    assert!(!reward.offers.contains(&ProductRef::item("green_shard")));
    let slug = reward.offers[0].id.clone();
    rare.state.phase = Phase::Shop;
    rare.act(Action::TakeReward { choice: 0 }).unwrap();
    let plain = rare.rules.items.get(&slug).unwrap().star_stats[0];
    assert_eq!(
        rare.state.items[0].state.stats.multicast,
        plain.multicast + 1.0
    );

    let mut potions = Game::new(Some("perk30"));
    potions.state.day = 4;
    let words = potions.rng.words;
    potions.next_day(true);
    assert_eq!(potions.rng.words - words, 16 * 19);
    potions.act(Action::TakeReward { choice: 2 }).unwrap();
    assert_eq!(potions.state.products[0].product.kind, ProductKind::Potion);

    let mut foresight = Game::new(Some("perk26"));
    foresight.act(Action::TakeReward { choice: 0 }).unwrap();
    let item = foresight.state.items[0].id;
    foresight.refuse(Action::Place { item, slot: 0 }, RunError::Locked);
    foresight.state.day = 5;
    foresight.next_day(true);
    foresight.act(Action::Place { item, slot: 0 }).unwrap();
}

#[test]
fn an_error_after_a_draw_restores_the_stream() {
    let mut game = Game::new(None);
    let item = game.add("goblet", 0);
    game.state.slots[0] = SlotKind::Wild;
    game.act(Action::Place { item, slot: 0 }).expect("place");
    let unknown = vec![ProductRef::item("not_an_item")];
    game.state.pools.items[0] = unknown.clone();
    game.state.pools.items[1] = unknown.clone();
    game.state.pools.items[2] = unknown.clone();
    game.state.pools.items[3] = unknown;
    game.state.phase = Phase::Fight;
    // The Wild Slot rolls a rarity and an item before it looks up the record.
    game.refuse(
        Action::FinishFight { won: true },
        RunError::UnknownRecord("not_an_item".to_owned()),
    );
}

/// Starts day 6 with One Trick. Returns the reward and the words drawn that day beyond a run
/// without the perk.
fn one_trick(items: &[&str], seed: u32) -> (Reward, usize) {
    let mut words = [0; 2];
    let mut reward = None;
    for (perk, words) in [None, Some("perk29")].into_iter().zip(&mut words) {
        let mut game = Game::new(perk);
        game.rng = rng(seed);
        for item in items {
            game.add(item, 0);
        }
        game.state.day = 5;
        game.next_day(true);
        *words = game.rng.words;
        reward = game.state.pending.pop();
    }
    let Some(Pending::Reward(reward)) = reward else {
        panic!("no reward");
    };
    (reward, words[1] - words[0])
}

/// The Type pool that holds every offer, or `neutral`.
fn pool_of(reward: &Reward, rules: &Rules) -> String {
    let holds = |lists: &[Vec<ProductRef>; 4]| {
        let mut offers = reward.offers.iter();
        offers.all(|offer| lists.iter().any(|list| list.contains(offer)))
    };
    let mut packs = rules.shop_pools.packs.iter();
    match packs.find(|pool| holds(&pool.items)) {
        Some(pool) => pool.pack.clone(),
        None => {
            assert!(holds(&rules.shop_pools.neutral), "{reward:?}");
            "neutral".to_owned()
        }
    }
}

#[test]
fn one_trick_discovers_an_item_of_the_most_owned_type() {
    let rules = rules();
    let of = |pack: &str, index: usize| {
        let mut packs = rules.shop_pools.packs.iter();
        let pool = packs.find(|pool| pool.pack == pack).unwrap();
        pool.items.concat()[index].id.clone()
    };
    let single = |pack: &str| -> Vec<String> {
        let items = (0..9).map(|index| of(pack, index));
        let one_type = |slug: &String| {
            let def = rules.items.get(slug).unwrap();
            def.packs.iter().filter(|name| *name != "Neutral").count() == 1
        };
        items.filter(one_type).take(2).collect()
    };
    let (dark, moon) = (single("dark"), single("moon"));

    let (reward, words) = one_trick(&[&dark[0], &dark[1], &moon[0]], 1);
    assert_eq!(pool_of(&reward, &rules), "dark");
    // 2 words for the Type, also with a single winner, and 16 for each of the 9 items.
    assert_eq!((reward.offers.len(), words), (3, 2 + 16 * 9));
    assert!(!reward.locked && !reward.joins_pool);
    assert_eq!(reward.stats, oakentower_catalog::StatChange::default());

    let mut tied = [0; 2];
    for seed in 0..40 {
        let (reward, words) = one_trick(&[&dark[0], &moon[0]], seed);
        assert_eq!(words, 2 + 16 * 9);
        tied[usize::from(pool_of(&reward, &rules) == "moon")] += 1;
    }
    assert!(tied[0] > 5 && tied[1] > 5, "{tied:?}");

    // Without a thematic Type there is nothing to draw between.
    let (reward, words) = one_trick(&[], 1);
    assert_eq!(pool_of(&reward, &rules), "neutral");
    assert_eq!(words, 16 * rules.shop_pools.neutral.concat().len());
}

#[test]
fn an_added_type_counts_for_one_trick() {
    let mut game = Game::new(Some("perk29"));
    let goblet = game.add("goblet", 0);
    let tags = &mut game.state.item_mut(goblet).unwrap().state.granted_tags;
    tags.extend(["Storm", "Storm"].map(ToOwned::to_owned));
    game.state.day = 8;
    game.next_day(true);
    let Some(Pending::Reward(reward)) = game.state.pending.pop() else {
        panic!("no reward");
    };
    assert_eq!(pool_of(&reward, &game.rules), "storm");
}

#[test]
fn the_fruit_game_pays_for_what_the_player_hits() {
    let mut game = Game::new(None);
    let blade = game.add("novice_blade", 0);
    let finish = |lemons, limes, bombs| Action::FinishFruitGame {
        lemons,
        limes,
        bombs,
    };
    game.refuse(finish(1, 0, 0), RunError::NoSuchOption);
    let words = game.rng.words;
    game.choose("katya", 1, Some(blade)).unwrap();
    assert_eq!(game.state.pending, [Pending::FruitGame]);
    game.refuse(Action::LeaveShop, RunError::PendingEffects);
    game.act(finish(5, 4, 2)).unwrap();
    assert_eq!(game.state.gold, 55 + 5 + 8 - 6);
    assert!(game.state.pending.is_empty() && game.state.item(blade).is_some());

    // A bomb the player cannot pay for is free.
    game.choose("katya", 1, Some(blade)).unwrap();
    game.state.gold = 4;
    game.act(finish(1, 0, 3)).unwrap();
    assert_eq!((game.state.gold, game.rng.words), (2, words));
}

#[test]
fn a_bomb_cannot_spend_gold_from_a_later_fruit() {
    use oakentower_environment::FruitHit::{Bomb, Lemon, Lime};

    let mut game = Game::new(None);
    let blade = game.add("novice_blade", 0);
    for (hits, expected) in [([Bomb, Lemon, Lime], 5), ([Lemon, Bomb, Lime], 2)] {
        game.choose("katya", 1, Some(blade)).unwrap();
        game.state.gold = 2;
        let action = game.state.fruit_game_action(&hits).unwrap();
        game.act(action).unwrap();
        assert_eq!(game.state.gold, expected);
        assert!(game.state.pending.is_empty());
    }
}

#[test]
fn each_spin_of_the_wheel_costs_more() {
    let mut game = Game::new(None);
    game.refuse(Action::LeaveWheel, RunError::NoSuchOption);
    let prize = WheelPrize::Avatar;
    game.refuse(Action::SpinWheel { prize }, RunError::NoSuchOption);
    game.choose("nicholas", 1, None).unwrap();
    game.state.gold = 8 + 11 + 13;
    for (gold, price) in [(24, 11), (13, 14)] {
        game.act(Action::SpinWheel { prize }).unwrap();
        assert_eq!(game.state.gold, gold);
        assert_eq!(game.state.pending, [Pending::PrizeWheel { price }]);
    }
    game.refuse(Action::SpinWheel { prize }, RunError::NotEnoughGold);
    game.refuse(Action::LeaveShop, RunError::PendingEffects);
    game.act(Action::LeaveWheel).unwrap();
    game.act(Action::LeaveShop).unwrap();
}

#[test]
fn the_wheel_gives_its_prizes() {
    let spin = |prize, items: usize| {
        let mut game = Game::new(None);
        for _ in 0..items {
            game.add("stake", 0);
        }
        game.choose("nicholas", 1, None).unwrap();
        let words = game.rng.words;
        game.act(Action::SpinWheel { prize }).unwrap();
        let words = game.rng.words - words;
        (game, words)
    };
    for (prize, id, count) in [
        (WheelPrize::LeftoverPackages, "leftover_package", 2),
        (WheelPrize::PotionOfAppearance, "potion_of_appearance", 1),
        (WheelPrize::Ink, "ink", 1),
        (WheelPrize::TimeTonics, "time_tonic", 2),
        (WheelPrize::SpecialPresent, "special_present", 1),
        (WheelPrize::Jungleblood, "jungleblood", 1),
        (WheelPrize::RainbowPotion, "rainbow_potion", 1),
        (WheelPrize::Avatar, "", 0),
    ] {
        let (game, words) = spin(prize, 0);
        assert_eq!((game.state.products.len(), words), (count, 0));
        for owned in &game.state.products {
            assert_eq!(owned.product.id, id);
            let known = match owned.product.kind {
                ProductKind::Present => game.rules.presents.get(id).is_some(),
                _ => game.rules.products.get(&owned.product).is_some(),
            };
            assert!(known, "{id}");
        }
    }
    let (game, words) = spin(WheelPrize::Gold, 0);
    assert_eq!((game.state.gold, words), (55 - 8 + 20, 0));

    let plain = rules().items.get("stake").unwrap().star_stats[0];
    let (game, words) = spin(WheelPrize::Damage, 2);
    assert_eq!(words, 0);
    for item in &game.state.items {
        assert_eq!(item.state.stats.damage, plain.damage + 10.0);
    }
    let (game, words) = spin(WheelPrize::Multicast, 2);
    let mut gains: Vec<f64> = game
        .state
        .items
        .iter()
        .map(|item| item.state.stats.multicast)
        .collect();
    gains.sort_by(f64::total_cmp);
    assert_eq!(gains, [plain.multicast, plain.multicast + 3.0]);
    assert_eq!(words, 2);
    assert_eq!(spin(WheelPrize::Multicast, 0).1, 0);
}

#[test]
fn locked_items_merge() {
    let mut game = Game::new(None);
    let copies = [game.add("stake", 0), game.add("stake", 0)];
    for id in copies {
        game.state.item_mut(id).unwrap().locked = true;
    }
    let reward = |locked| {
        Pending::Reward(Reward {
            offers: vec![ProductRef::item("stake")],
            stats: Default::default(),
            locked,
            joins_pool: false,
        })
    };
    // The item that is gained keeps its own lock.
    let before = game.state.clone();
    for locked in [true, false] {
        game.state = before.clone();
        game.state.pending.push(reward(locked));
        game.act(Action::TakeReward { choice: 0 }).unwrap();
        let [item] = &game.state.items[..] else {
            panic!("no merge");
        };
        assert_eq!((item.state.star, item.locked), (1, locked));
    }
}
