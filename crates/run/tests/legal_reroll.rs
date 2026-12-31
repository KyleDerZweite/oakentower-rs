use oakentower_catalog::Catalog;
use oakentower_environment::{Action, Phase, RunSetup};
use oakentower_rng::Well512;
use oakentower_run::{GameRules, Run, RunAction};
use oakentower_shop::TypeReads;

/// Only takes listed actions: never buys, rerolls while it can, loses every fight.
#[test]
fn every_listed_reroll_can_be_applied() {
    let rules = GameRules::from_catalog(&Catalog::load_default().unwrap()).unwrap();
    let packs = [
        "arcane", "dark", "dragon", "elven", "flame", "goblin", "moon", "vampire",
    ];

    for seed in [2, 120, 131] {
        let setup = RunSetup {
            packs: packs.map(str::to_owned).to_vec(),
            ..RunSetup::default()
        };
        let mut rng = Well512::seeded(seed);
        let mut run = Run::new(setup, TypeReads::complete(), &rules, &mut rng).unwrap();
        let mut rerolls = 0;
        for _ in 0..500 {
            if matches!(run.state.phase, Phase::Over(_)) {
                break;
            }
            let action = if run.state.phase == Phase::Fight {
                Action::FinishFight { won: false }.into()
            } else {
                let legal = run.legal_actions(&rules);
                let sell = legal
                    .iter()
                    .find(|a| matches!(a, RunAction::Player(Action::SellItem { .. })));
                let reroll = legal.iter().find(|a| matches!(a, RunAction::Reroll));
                let other = legal.iter().find(|a| {
                    !matches!(
                        a,
                        RunAction::Buy { .. }
                            | RunAction::SetFrozen { .. }
                            | RunAction::Player(Action::BuyXp | Action::BuyLevel)
                    )
                });
                sell.or(reroll).or(other).unwrap().clone()
            };
            let price = (action == RunAction::Reroll).then(|| run.reroll_price().unwrap());
            let gold = run.state.gold;
            let before = rng.clone();
            run.apply(&action, &rules, &mut rng).unwrap_or_else(|e| {
                panic!(
                    "seed {seed}, day {}, {action:?} failed with {e}",
                    run.state.day
                )
            });
            if let Some(price) = price {
                assert_ne!(rng, before);
                assert_eq!(run.state.gold, gold - price);
                assert!(!run.shop.as_ref().unwrap().offers().is_empty());
                rerolls += 1;
            }
        }
        assert!(rerolls > 0);
        assert!(
            matches!(run.state.phase, Phase::Over(_)),
            "seed {seed} did not finish"
        );
    }
}
