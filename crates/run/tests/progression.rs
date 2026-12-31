//! The reusable economy calculations stay equal to the ones a whole run applies.
//!
//! These tests drive the real [`Run`] and [`RunState`] and compare their economy
//! fields with [`Progress`], so the extracted entry points cannot drift from the
//! run loop.

use oakentower_catalog::Catalog;
use oakentower_environment::{
    Action, Phase, Progress, RunSetup, RunState,
    economy::{FightRewards, Training},
};
use oakentower_rng::Well512;
use oakentower_run::{GameRules, Run, RunAction};
use oakentower_shop::TypeReads;

/// The economy fields a custom loop cares about.
#[derive(Debug, PartialEq, Eq)]
struct Economy {
    day: u16,
    level: u16,
    xp: i64,
    gold: i64,
    income: i64,
    max_hp: i64,
    levels_past_cap: u16,
    shock_damage: i64,
}

impl Economy {
    fn from_run(run: &Run) -> Self {
        let s = &run.state;
        Self {
            day: s.day,
            level: s.level,
            xp: s.xp,
            gold: s.gold,
            income: s.income,
            max_hp: s.max_hp,
            levels_past_cap: s.levels_past_cap,
            shock_damage: s.shock_damage,
        }
    }

    fn from_progress(p: &Progress) -> Self {
        Self {
            day: p.day,
            level: p.level,
            xp: p.xp,
            gold: p.gold,
            income: p.income,
            max_hp: p.max_hp,
            levels_past_cap: p.levels_past_cap,
            shock_damage: p.shock_damage,
        }
    }
}

fn run_without_items() -> (Run, GameRules, Well512) {
    let catalog = Catalog::load_default().expect("catalog");
    let rules = GameRules::from_catalog(&catalog).expect("rules");
    let mut rng = Well512::seeded(3);
    let run = Run::new(RunSetup::default(), TypeReads::complete(), &rules, &mut rng).expect("run");
    (run, rules, rng)
}

/// Five fights. No items, perks or encounters are resolved, so the run's morning
/// changes are exactly income plus daily and fight XP, the subset [`Progress`] models.
#[test]
fn progress_matches_a_run_after_every_fight() {
    let (mut run, rules, mut rng) = run_without_items();
    let mut progress = Progress::new();
    assert_eq!(
        Economy::from_run(&run),
        Economy::from_progress(&progress),
        "start"
    );

    // Wins and losses for the fights of days 1 to 5.
    for (day, won) in [true, false, true, false, true].into_iter().enumerate() {
        run.state.phase = Phase::Fight;
        run.apply(
            &RunAction::Player(Action::FinishFight { won }),
            &rules,
            &mut rng,
        )
        .unwrap_or_else(|err| panic!("finish day {}: {err}", day + 1));

        progress.next_day(won);
        assert_eq!(
            Economy::from_run(&run),
            Economy::from_progress(&progress),
            "after fight of day {}",
            day + 1
        );
    }

    // The schedule reaches level 2 on the day 6 morning.
    assert_eq!((run.state.day, run.state.level), (6, 2));
}

/// Training through the real [`RunState`] action costs and grants the same XP as
/// [`Progress::buy_training`].
#[test]
fn training_actions_match_progress() {
    let catalog = Catalog::load_default().expect("catalog");
    let rules = oakentower_environment::Rules::from_catalog(&catalog).expect("rules");
    let mut rng = Well512::seeded(9);
    let mut state = RunState::new(RunSetup::default(), &rules, &mut rng).expect("state");
    state.phase = Phase::Shop;
    state.gold = 500;

    let mut progress = Progress::new();
    progress.gold = 500;

    state
        .apply(Action::BuyLevel, &rules, &mut rng)
        .expect("buy level");
    progress.buy_training(Training::Level).expect("buy level");
    assert_eq!(
        Economy {
            day: state.day,
            level: state.level,
            xp: state.xp,
            gold: state.gold,
            income: state.income,
            max_hp: state.max_hp,
            levels_past_cap: state.levels_past_cap,
            shock_damage: state.shock_damage,
        },
        Economy::from_progress(&progress)
    );

    state
        .apply(Action::BuyXp, &rules, &mut rng)
        .expect("buy xp pack");
    progress
        .buy_training(Training::XpPack)
        .expect("buy xp pack");
    assert_eq!(state.xp, progress.xp);
    assert_eq!(state.gold, progress.gold);
    assert_eq!(state.level, progress.level);
    assert_eq!(state.max_hp, progress.max_hp);

    // A purchase the run refuses leaves the progress value unchanged too.
    state.gold = 0;
    progress.gold = 0;
    let before = progress.clone();
    assert!(state.apply(Action::BuyXp, &rules, &mut rng).is_err());
    assert!(progress.buy_training(Training::XpPack).is_err());
    assert_eq!(progress, before);
}

/// The shared reward rounding is what settlement adds, so a reward value maps to the
/// same totals on both sides.
#[test]
fn fight_reward_rounding_is_the_settlement_rule() {
    let rewards = FightRewards::round(12.6, 3.2, 9.5);
    assert_eq!(
        rewards,
        FightRewards {
            max_hp: 13,
            shock_damage: 3,
            gold: 10
        }
    );
    let mut progress = Progress::new();
    progress.apply_fight_rewards(rewards);
    assert_eq!(
        (progress.max_hp, progress.shock_damage, progress.gold),
        (513, 3, 65)
    );
}
