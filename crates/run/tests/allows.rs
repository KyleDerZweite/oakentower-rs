//! `RunState::allows` answers most actions without a trial. It has to agree with one.

use oakentower_catalog::{Catalog, RunRule};
use oakentower_environment::{Action, Pending, Phase, RunSetup, RunState, Target, WheelPrize};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_rng::{Well512, draws};
use oakentower_run::{GameRules, Run, RunAction};
use oakentower_shop::TypeReads;

const PACKS: [&str; 8] = [
    "arcane", "dark", "dragon", "elven", "flame", "goblin", "moon", "vampire",
];

/// Every kind of action, also with targets that do not exist.
fn actions(state: &RunState) -> Vec<Action> {
    let mut all = vec![
        Action::BuyXp,
        Action::BuyLevel,
        Action::LeaveShop,
        Action::LeaveWheel,
        Action::FinishFruitGame {
            lemons: 1,
            limes: 0,
            bombs: 2,
        },
        Action::SpinWheel {
            prize: WheelPrize::Gold,
        },
        Action::TakeReward { choice: 0 },
        Action::ChooseBlessing { choice: 0 },
        Action::FinishFight { won: false },
    ];
    let items = state.items.iter().map(|item| item.id).chain([0]);
    let items: Vec<u64> = items.collect();
    for &item in &items {
        all.extend([
            Action::SellItem { item },
            Action::Store { item },
            Action::Turn {
                item,
                quarter_turns: 1,
            },
        ]);
        all.extend((0..8).map(|slot| Action::Place { item, slot }));
    }
    for product in state.products.iter().map(|owned| owned.id).chain([0]) {
        all.extend([Action::SellProduct { product }, Action::Open { product }]);
        let targets = items.iter().map(|&item| Target::Item(item));
        let targets = targets
            .chain((0..8).map(Target::Slot))
            .chain([Target::None]);
        all.extend(targets.map(|target| Action::Use { product, target }));
    }
    all
}

fn compare(state: &RunState, rules: &GameRules) -> [usize; 2] {
    let mut seen = [0; 2];
    for action in actions(state) {
        let mut trial = state.clone();
        let tried = trial.apply(action, &rules.environment, &mut Well512::seeded(0));
        let allowed = state.allows(action, &rules.environment);
        assert_eq!(allowed, tried.is_ok(), "{action:?}: {tried:?}");
        seen[usize::from(allowed)] += 1;
    }
    seen
}

#[test]
fn allows_agrees_with_a_trial() {
    let catalog = Catalog::load_default().unwrap();
    let rules = GameRules::from_catalog(&catalog).unwrap();
    let ids = |name: &str| -> Vec<String> {
        let records = catalog.collection(name).unwrap();
        records.keys().cloned().collect()
    };
    let items = ids("items");
    let products: Vec<ProductRef> = [
        (ProductKind::Potion, "potions"),
        (ProductKind::Candy, "candy"),
        (ProductKind::Chest, "chest"),
        (ProductKind::Present, "presents"),
    ]
    .into_iter()
    .flat_map(|(kind, name)| {
        ids(name)
            .into_iter()
            .map(move |id| ProductRef::new(kind, id))
    })
    .collect();

    let mut seen = [0; 2];
    for seed in 0..60 {
        let mut rng = Well512::seeded(seed);
        let setup = RunSetup {
            packs: PACKS.map(str::to_owned).to_vec(),
            ..RunSetup::default()
        };
        let mut run = Run::new(setup, TypeReads::complete(), &rules, &mut rng).unwrap();
        let state = &mut run.state;
        let mut below = |count: usize| draws::int_up_to(&mut rng, count as i64 - 1) as usize;
        for place in 0..5 {
            let slug = &items[below(items.len())];
            let id = state.add_item(slug, below(4) as u8, &rules.environment);
            let item = state.item_mut(id.unwrap()).unwrap();
            item.locked = below(4) == 0;
            item.state.slot = (below(2) == 0).then_some(place);
        }
        let chest = state.add_item("treasure_chest", 1, &rules.environment);
        chest.unwrap();
        // A few products per seed, so that all of them get a turn.
        for product in products.iter().skip(seed as usize % 6).step_by(6) {
            state.add_product(product.clone());
        }
        state.gold = below(60) as i64;
        state.slots[below(6)] = SlotKind::Frog;
        if below(2) == 0 {
            state.rules.insert(RunRule::TurnItems);
        }
        state.pending = match below(4) {
            0 => vec![Pending::FruitGame],
            1 => vec![Pending::PrizeWheel { price: 8 }],
            _ => Vec::new(),
        };
        for phase in [
            Phase::Shop,
            Phase::Fight,
            Phase::Blessing {
                offered: vec![0, 1],
            },
        ] {
            run.state.phase = phase;
            let [no, yes] = compare(&run.state, &rules);
            seen = [seen[0] + no, seen[1] + yes];
        }
        run.state.phase = Phase::Shop;
        let listed = run.legal_actions(&rules);
        assert!(
            listed
                .iter()
                .any(|action| matches!(action, RunAction::Player(_)))
        );
    }
    assert!(seen[0] > 1000 && seen[1] > 1000, "{seen:?}");
}
