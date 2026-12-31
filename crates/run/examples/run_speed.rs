//! Measures whole runs on one core: `cargo run --release -p oakentower-run --example run_speed`.
//!
//! A fixed policy picks from [`Run::legal_actions`] on every step and fights against recorded
//! towers of the same day. `run_speed <runs>` sets the number of runs. `run_speed <runs> won` wins
//! every fight without a simulation, which gives longer runs with more items. The digest covers the run,
//! the random stream, the legal actions and the fight reports after every step. It stays the same
//! as long as a change only makes runs faster.

use std::fmt::{self, Debug, Write};
use std::fs;
use std::hint::black_box;
use std::time::{Duration, Instant};

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{SimConfig, observation_to_fight_record};
use oakentower_environment::{Action, Phase, RunSetup};
use oakentower_records::{BoardSnapshot, FightObservation, Observed};
use oakentower_rng::Well512;
use oakentower_run::{FightResult, GameRules, Run, RunAction};
use oakentower_shop::TypeReads;

const REPEATS: usize = 5;
const MAX_STEPS: u32 = 2000;
const PACKS: [&str; 8] = [
    "arcane", "dark", "dragon", "elven", "flame", "goblin", "moon", "vampire",
];

/// FNV-1a, the same on every machine and toolchain.
struct Digest(u64);

impl Digest {
    fn add(&mut self, value: &impl Debug) {
        write!(self, "{value:?};").expect("hash");
    }
}

impl Write for Digest {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Ok(())
    }
}

/// Where the time of the runs goes.
#[derive(Default)]
struct Split {
    legal: Duration,
    fight: Duration,
    shop: Duration,
    apply: Duration,
    choose: Duration,
    steps: u32,
    fights: u32,
    actions: usize,
}

fn timed<T>(total: &mut Duration, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    *total += start.elapsed();
    result
}

/// Recorded opponents by day. Later days use the last one with towers.
fn opponents(items: &TypedItemCatalog) -> Vec<Vec<BoardSnapshot>> {
    let root = resolve_data_dir().expect("data").expect("data directory");
    let mut paths: Vec<_> = fs::read_dir(root.join("data/fixtures/combat"))
        .expect("fixtures")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    paths.sort();
    let mut days = vec![Vec::new(); 16];
    for path in paths {
        let fight = FightObservation::from_path(&path).expect("fixture");
        let record = observation_to_fight_record(&fight, Some(items)).expect("record");
        if let Observed::Observed(day) = record.initial.day
            && let Some(towers) = days.get_mut(usize::from(day))
        {
            towers.push(record.initial.opponent);
        }
    }
    days
}

/// Fills the tower, buys what it can and rerolls while it is rich.
fn choose(run: &Run, legal: &[RunAction]) -> RunAction {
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
            let item = run.state.item(*item);
            let stored = item.is_some_and(|item| item.state.slot.is_none());
            let free = run.state.on_slot(usize::from(*slot)).is_none();
            if stored && free { 7 } else { 99 }
        }
        RunAction::Buy { .. } => 8,
        RunAction::Reroll if run.state.gold >= 20 => 9,
        RunAction::Player(Action::LeaveShop) => 10,
        _ => 99,
    };
    let best = legal.iter().min_by_key(|action| rank(action));
    best.expect("a legal action").clone()
}

fn play(
    seed: u32,
    rules: &GameRules,
    opponents: &[Vec<BoardSnapshot>],
    simulate: bool,
    split: &mut Split,
    mut digest: Option<&mut Digest>,
) {
    let setup = RunSetup {
        packs: PACKS.map(str::to_owned).to_vec(),
        ..RunSetup::default()
    };
    let mut rng = Well512::seeded(seed);
    let mut run = Run::new(setup, TypeReads::complete(), rules, &mut rng).expect("run");
    for _ in 0..MAX_STEPS {
        if matches!(run.state.phase, Phase::Over(_)) {
            break;
        }
        split.steps += 1;
        let action = if run.state.phase == Phase::Fight && !simulate {
            RunAction::SettleFight(FightResult::without_gains(true))
        } else if run.state.phase == Phase::Fight {
            let day = usize::from(run.state.day).min(opponents.len() - 1);
            let towers = &opponents[day];
            let opponent = &towers[seed as usize % towers.len()];
            let config = SimConfig::default();
            let report = timed(&mut split.fight, || {
                run.simulate_fight(opponent, rules, config, &mut rng)
            });
            split.fights += 1;
            if let Some(digest) = digest.as_deref_mut() {
                digest.add(&report);
            }
            let result = report.map_or(FightResult::without_gains(false), |report| report.result);
            RunAction::SettleFight(result)
        } else {
            let legal = timed(&mut split.legal, || run.legal_actions(rules));
            split.actions += legal.len();
            if let Some(digest) = digest.as_deref_mut() {
                digest.add(&legal);
            }
            timed(&mut split.choose, || choose(&run, &legal))
        };
        let total = match action {
            RunAction::OpenShop
            | RunAction::Reroll
            | RunAction::OpenPotionShop
            | RunAction::Buy { .. } => &mut split.shop,
            _ => &mut split.apply,
        };
        timed(total, || run.apply(&action, rules, &mut rng)).expect("legal action");
        if let Some(digest) = digest.as_deref_mut() {
            digest.add(&run);
            digest.add(&rng);
        }
    }
    black_box(&run);
}

fn main() {
    let catalog = Catalog::load_default().expect("load catalog");
    let rules = GameRules::from_catalog(&catalog).expect("rules");
    let opponents = opponents(&rules.environment.items);
    let runs = std::env::args().nth(1).and_then(|text| text.parse().ok());
    let runs: u32 = runs.unwrap_or(50);
    let simulate = std::env::args().nth(2).is_none_or(|text| text != "won");

    let mut digest = Digest(0xcbf2_9ce4_8422_2325);
    for seed in 0..runs {
        let split = &mut Split::default();
        play(seed, &rules, &opponents, simulate, split, Some(&mut digest));
    }

    let mut repeats = Vec::new();
    for _ in 0..REPEATS {
        let mut split = Split::default();
        let start = Instant::now();
        for seed in 0..runs {
            play(seed, &rules, &opponents, simulate, &mut split, None);
        }
        repeats.push((start.elapsed(), split));
    }
    repeats.sort_by_key(|(time, _)| *time);
    let rate = |time: Duration| f64::from(runs) / time.as_secs_f64();
    let (time, split) = &repeats[REPEATS / 2];
    println!(
        "{:.1} runs/s ({:.1} to {:.1}), digest {:016x}",
        rate(*time),
        rate(repeats[REPEATS - 1].0),
        rate(repeats[0].0),
        digest.0,
    );
    println!(
        "per run: {:.0} steps, {:.1} fights, {:.0} listed actions",
        f64::from(split.steps) / f64::from(runs),
        f64::from(split.fights) / f64::from(runs),
        split.actions as f64 / f64::from(runs),
    );
    let known = split.legal + split.fight + split.shop + split.apply + split.choose;
    for (name, part) in [
        ("legal actions", split.legal),
        ("fights", split.fight),
        ("shop actions", split.shop),
        ("other actions", split.apply),
        ("policy", split.choose),
        ("rest", time.saturating_sub(known)),
    ] {
        println!(
            "{name:<14} {:>9.1} us per run, {:>5.1} %",
            part.as_secs_f64() * 1e6 / f64::from(runs),
            100.0 * part.as_secs_f64() / time.as_secs_f64(),
        );
    }
}
