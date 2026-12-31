//! Atomicity of [`Run::apply`] at the run boundary.
//!
//! The environment transaction protects [`oakentower_environment::RunState`] and
//! its stream. These tests additionally cover the run-only fields (open shop,
//! potion shop, frozen offers, type reads, Hoard flag) and the settlement path.
//! Every rejected action must leave the whole [`Run`] and the stream unchanged.

use oakentower_catalog::Catalog;
use oakentower_environment::{Action, Pending, Phase, RunSetup, WheelPrize};
use oakentower_model::{ProductRef, SlotKind};
use oakentower_rng::Well512;
use oakentower_run::{GameRules, Run, RunAction};
use oakentower_shop::TypeReads;

const PACKS: [&str; 8] = [
    "arcane", "dark", "dragon", "elven", "flame", "goblin", "moon", "vampire",
];

fn rules() -> GameRules {
    GameRules::from_catalog(&Catalog::load_default().expect("catalog")).expect("rules")
}

fn run(seed: u32) -> (GameRules, Run, Well512) {
    let rules = rules();
    let setup = RunSetup {
        packs: PACKS.map(str::to_owned).to_vec(),
        ..RunSetup::default()
    };
    let mut rng = Well512::seeded(seed);
    let run = Run::new(setup, TypeReads::complete(), &rules, &mut rng).expect("start");
    (rules, run, rng)
}

/// Every action shape with arguments that are well formed but usually invalid.
/// Applied to a clone, so a success only proves the probe was legal in this state.
fn probes() -> Vec<RunAction> {
    use RunAction::*;
    let unknown = 999_999;
    vec![
        OpenShop,
        Reroll,
        Buy { offer: 999 },
        TakeOffer { offer: 999 },
        SetFrozen {
            offer: 999,
            frozen: true,
        },
        TakePotion { offer: 999 },
        OpenPotionShop,
        LeavePotionShop,
        TakeFountain,
        Player(Action::BuyXp),
        Player(Action::BuyLevel),
        Player(Action::SellItem { item: unknown }),
        Player(Action::SellProduct { product: unknown }),
        Player(Action::Open { product: unknown }),
        Player(Action::TakeReward { choice: 99 }),
        Player(Action::Use {
            product: unknown,
            target: oakentower_environment::Target::None,
        }),
        Player(Action::Place {
            item: unknown,
            slot: 0,
        }),
        Player(Action::Store { item: unknown }),
        Player(Action::Turn {
            item: unknown,
            quarter_turns: 1,
        }),
        Player(Action::ChooseOption {
            encounter: 99,
            option: 99,
            target: None,
        }),
        Player(Action::ChooseBlessing { choice: 99 }),
        Player(Action::FinishFruitGame {
            lemons: 0,
            limes: 0,
            bombs: 0,
        }),
        Player(Action::SpinWheel {
            prize: WheelPrize::Gold,
        }),
        Player(Action::LeaveWheel),
        Player(Action::LeaveShop),
        Player(Action::FinishFight { won: true }),
        SettleFight(oakentower_run::FightResult::without_gains(true)),
    ]
}

/// The progress-proven choice from `tests/run.rs`, copied because integration
/// targets cannot share test helpers.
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
    legal
        .into_iter()
        .min_by_key(rank)
        .expect("a legal action while not in a fight or over")
}

/// Plays several runs and applies the whole invalid-action battery at every
/// step. Every error must be atomic for the complete run and stream.
#[test]
fn every_rejected_action_leaves_the_whole_run_untouched() {
    for seed in 0..6 {
        let (rules, mut run, mut rng) = run(100 + seed);
        for step in 0..140 {
            if matches!(run.state.phase, Phase::Over(_)) {
                break;
            }

            for action in probes() {
                let mut probe = run.clone();
                let mut probe_rng = rng.clone();
                let result = probe.apply(&action, &rules, &mut probe_rng);
                if result.is_err() {
                    assert_eq!(
                        probe, run,
                        "state leaked after {action:?} (seed {seed}, step {step})"
                    );
                    assert_eq!(
                        probe_rng, rng,
                        "stream leaked after {action:?} (seed {seed}, step {step})"
                    );
                }
            }

            let action = if run.state.phase == Phase::Fight {
                // Mix wins and losses so both settlement branches run.
                RunAction::Player(Action::FinishFight {
                    won: run.state.day % 2 == 0,
                })
            } else {
                choose(&run, &rules)
            };
            run.apply(&action, &rules, &mut rng)
                .unwrap_or_else(|error| panic!("seed {seed} step {step} {action:?}: {error}"));
        }
    }
}

/// A failure deep inside the new-day transition during settlement rolls the
/// whole settlement back, including fight gains and the Hoard flag.
#[test]
fn a_failed_settle_leaves_the_run_and_stream_untouched() {
    let (rules, mut run, mut rng) = run(41);

    let pandora = run
        .state
        .add_item("stake", 0, &rules.environment)
        .expect("stake");
    run.state.slots[0] = SlotKind::Pandora;
    run.state.pandora_copies[0] = 2;
    run.state.item_mut(pandora).expect("item").state.slot = Some(0);
    let wild = run
        .state
        .add_item("bone_club", 0, &rules.environment)
        .expect("club");
    run.state.slots[1] = SlotKind::Wild;
    run.state.item_mut(wild).expect("item").state.slot = Some(1);
    let ghost = vec![ProductRef::item("ghost_item")];
    run.state.pools.items = [ghost.clone(), ghost.clone(), ghost.clone(), ghost];
    run.state.phase = Phase::Fight;

    let run_before = run.clone();
    let rng_before = rng.clone();
    let error = run
        .apply(
            &RunAction::SettleFight(oakentower_run::FightResult::without_gains(true)),
            &rules,
            &mut rng,
        )
        .expect_err("the Wild Slot transformation fails");
    let ghost_failure = matches!(
        &error,
        oakentower_run::StepError::Run(
            oakentower_environment::RunError::UnknownRecord(id)
        ) if id.as_str() == "ghost_item"
    );
    assert!(ghost_failure, "{error:?}");
    assert_eq!(run, run_before);
    assert_eq!(rng, rng_before);
}

/// After a rejected wheel spin, the legal list is unchanged and leaving the
/// wheel matches a control that never spun.
#[test]
fn a_rejected_spin_keeps_legal_actions_and_the_next_action_matches_control() {
    let (rules, mut fault, mut fault_rng) = run(7);
    fault.state.pending = vec![Pending::PrizeWheel { price: 8 }];
    fault.state.gold = 0;

    let legal_before = fault.legal_actions(&rules);
    let run_before = fault.clone();
    let rng_before = fault_rng.clone();
    let error = fault
        .apply(
            &RunAction::Player(Action::SpinWheel {
                prize: WheelPrize::Gold,
            }),
            &rules,
            &mut fault_rng,
        )
        .expect_err("no gold for the spin");
    assert!(
        matches!(
            &error,
            oakentower_run::StepError::Run(oakentower_environment::RunError::NotEnoughGold)
        ),
        "{error:?}"
    );
    assert_eq!(fault, run_before);
    assert_eq!(fault_rng, rng_before);
    assert_eq!(fault.legal_actions(&rules), legal_before);

    let (control_rules, mut control, mut control_rng) = run(7);
    control.state.pending = vec![Pending::PrizeWheel { price: 8 }];
    control.state.gold = 0;

    fault
        .apply(
            &RunAction::Player(Action::LeaveWheel),
            &rules,
            &mut fault_rng,
        )
        .expect("leave");
    control
        .apply(
            &RunAction::Player(Action::LeaveWheel),
            &control_rules,
            &mut control_rng,
        )
        .expect("leave");
    assert_eq!(fault, control);
    assert_eq!(fault_rng, control_rng);
}
