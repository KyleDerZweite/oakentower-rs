//! One test per game quirk, each with the quirk on and off.

use std::sync::Arc;

use oakentower_catalog::{RunPools, TypedItemCatalog};
use oakentower_combat::effects::TransformPools;
use oakentower_combat::{CombatEngine, CombatItem, GameQuirk, QuirkSet, SimConfig};
use oakentower_model::ProductRef;
use oakentower_records::{
    BoardSnapshot, CombatEvent, EventKind, InitialState, ItemSnapshot, Observed, PrngSnapshot,
    Side, SlotSnapshot,
};

/// Items whose pack matters here.
fn catalog() -> TypedItemCatalog {
    let packs = [
        ("fairytale", "Fairy"),
        ("high_blade", "Moon"),
        ("kingslayer", "Dragon"),
        ("lily_pad_charm", "Fairy"),
    ];
    let records = packs.map(|(slug, pack)| {
        format!(
            r#"{{"id":"{slug}","damage_type":"Melee","tags":[],"packs":["{pack}"],
            "star_stats":{{"0":{{}},"1":{{}},"2":{{}},"3":{{}}}}}}"#
        )
    });
    TypedItemCatalog::from_records(records.iter().map(String::as_str)).unwrap()
}

/// `(slug, slot, star, cooldown)` with extra stats. The slot is the instance ID.
fn item((slug, slot, star, cooldown): (&str, u16, u8, f64), stats: &[(&str, f64)]) -> ItemSnapshot {
    let stat = |key: &str| stats.iter().find(|(k, _)| *k == key).map_or(0.0, |s| s.1);
    ItemSnapshot {
        instance_id: u64::from(slot),
        slug: slug.to_owned(),
        slot_index: slot,
        tier: star + 1,
        cooldown,
        base_cooldown: cooldown,
        damage: stat("damage"),
        crit_percent: stat("crit"),
        ..ItemSnapshot::default()
    }
    .with_stats(
        stats
            .iter()
            .copied()
            .filter(|(key, _)| !matches!(*key, "damage" | "crit")),
    )
}

/// Two boards at one speed, with a single quirk on or off.
#[derive(Clone)]
struct Fight {
    player: Vec<ItemSnapshot>,
    opponent: Vec<ItemSnapshot>,
    speedup: u8,
    seed: u32,
    /// Tower levels of the player and the opponent.
    levels: [Observed<u16>; 2],
}

impl Fight {
    fn new(player: Vec<ItemSnapshot>, speedup: u8) -> Self {
        Self {
            player,
            opponent: vec![],
            speedup,
            seed: 3,
            levels: [Observed::Unavailable; 2],
        }
    }

    fn against(mut self, opponent: Vec<ItemSnapshot>) -> Self {
        self.opponent = opponent;
        self
    }

    fn engine(&self, quirk: GameQuirk, on: bool) -> CombatEngine {
        let slot = |index| SlotSnapshot {
            index,
            ..SlotSnapshot::default()
        };
        let tower = |items: &[ItemSnapshot], level| BoardSnapshot {
            level,
            hp: 100_000.0,
            max_hp: 100_000.0,
            slots: (0..6).map(slot).collect(),
            items: items.to_vec(),
            ..BoardSnapshot::default()
        };
        let initial = InitialState {
            room_speed: 60,
            speedup: self.speedup,
            day: Observed::Observed(1),
            encounter_kind: Observed::Unavailable,
            packs: Observed::Unavailable,
            frame_times: Vec::new(),
            prng: PrngSnapshot {
                saved_seed: Observed::Observed(self.seed),
                ..PrngSnapshot::default()
            },
            player: tower(&self.player, self.levels[0]),
            opponent: tower(&self.opponent, self.levels[1]),
            particle_carry: Observed::Unavailable,
        };
        let all = QuirkSet::default();
        let config = SimConfig {
            quirks: if on { all } else { all.without(quirk) },
            ..SimConfig::default()
        };
        CombatEngine::from_initial(&initial, Some(&catalog()), config).unwrap()
    }

    /// State after `ticks` ticks.
    fn after(&self, ticks: u32, quirk: GameQuirk, on: bool) -> CombatEngine {
        let mut engine = self.engine(quirk, on);
        for tick in 1..=ticks {
            engine.step_tick(tick);
        }
        engine
    }

    fn events(&self, ticks: u32, quirk: GameQuirk, on: bool) -> Vec<CombatEvent> {
        let mut engine = self.engine(quirk, on);
        engine.config.max_ticks = ticks;
        engine.run().events
    }

    /// Ticks of all events accepted by `filter`.
    fn ticks(
        &self,
        ticks: u32,
        quirk: GameQuirk,
        on: bool,
        filter: fn(&EventKind) -> bool,
    ) -> Vec<u32> {
        let events = self.events(ticks, quirk, on).into_iter();
        events
            .filter(|event| filter(&event.kind))
            .map(|event| event.tick)
            .collect()
    }
}

fn at(engine: &CombatEngine, side: Side, slot: u16) -> &CombatItem {
    let items = &engine.state.tower(side).items;
    items.iter().find(|it| it.slot_index == slot).unwrap()
}

fn is_hit(kind: &EventKind) -> bool {
    matches!(kind, EventKind::DirectDamage { .. })
}

#[test]
fn projectile_speed_ignores_2x() {
    let quirk = GameQuirk::ProjectileSpeedIgnores2x;
    for slug in ["regular_bow", "dread", "launcher"] {
        let flight = |speedup, on| {
            let bow = item((slug, 0, 0, 4.0), &[("damage", 1.0), ("ranged", 1.0)]);
            let fight = Fight::new(vec![bow], speedup);
            let launch = |kind: &EventKind| matches!(kind, EventKind::ProjectileSpawn { .. });
            let hit = |kind: &EventKind| matches!(kind, EventKind::ProjectileImpact { .. });
            fight.ticks(400, quirk, on, hit)[0] - fight.ticks(400, quirk, on, launch)[0]
        };
        let normal = flight(1, true);
        assert!(normal > 10, "{slug}: {normal}");
        assert_eq!(flight(1, false), normal, "{slug} at 1x");
        assert_eq!(flight(2, true), normal, "{slug} at 2x as in the game");
        assert_eq!(flight(2, false), normal.div_ceil(2), "{slug} at 2x");
    }
}

#[test]
fn timers_truncate_to_frames() {
    let quirk = GameQuirk::TimersTruncateToFrames;
    let casts = |cooldown, speedup, on| {
        let club = item(("test_club", 0, 0, cooldown), &[("damage", 1.0)]);
        Fight::new(vec![club], speedup).ticks(600, quirk, on, is_hit)[..4].to_vec()
    };
    // 4.15 s at 2x are 124.5 frames. Cut off, every cast is half a frame early.
    assert_eq!(casts(4.15, 2, true), [124, 248, 372, 496]);
    // Kept, casts fall on the first frame after 124.5, 249, 373.5 and 498.
    assert_eq!(casts(4.15, 2, false), [125, 249, 374, 498]);
    // 1.1 s are 66 frames at 1x and 33 at 2x, so nothing is lost.
    assert_eq!(casts(1.1, 1, false), [66, 132, 198, 264]);
    assert_eq!(casts(1.1, 2, false), [33, 66, 99, 132]);
}

#[test]
fn first_burn_interval_uses_opponent_staff() {
    let quirk = GameQuirk::FirstBurnIntervalUsesOpponentStaff;
    let staff = || item(("staff_of_zeus", 2, 0, 0.0), &[]);
    let club = || item(("bone_club", 1, 0, 2.0), &[("burn", 9.0), ("charges", 1.0)]);
    let first = |player, opponent, on| {
        let fight = Fight::new(player, 2).against(opponent);
        let burn = |kind: &EventKind| matches!(kind, EventKind::StatusTick { .. });
        fight.ticks(200, quirk, on, burn)[..3].to_vec()
    };
    // The cast lands on tick 60. At 2x, Burn ticks every 15 frames, or 12 with a plain Staff.
    assert_eq!(first(vec![club(), staff()], vec![], true), [75, 87, 99]);
    assert_eq!(first(vec![club(), staff()], vec![], false), [72, 84, 96]);
    assert_eq!(first(vec![club()], vec![staff()], true), [72, 87, 102]);
    assert_eq!(first(vec![club()], vec![staff()], false), [75, 90, 105]);
    // For Burn on the player, the opponent's Staffs are right anyway.
    for on in [true, false] {
        assert_eq!(first(vec![], vec![club(), staff()], on), [72, 84, 96]);
        assert_eq!(first(vec![staff()], vec![club()], on), [75, 90, 105]);
    }
}

#[test]
fn fresh_freeze_ignores_2x() {
    let quirk = GameQuirk::FreshFreezeIgnores2x;
    // Both cooldowns end on tick 60.
    for (speedup, cooldown, on, frames) in [
        (1, 1.0, true, 120.0),
        (1, 1.0, false, 120.0),
        (2, 2.0, true, 120.0),
        (2, 2.0, false, 60.0),
    ] {
        let fight = Fight::new(vec![item(("icicle", 0, 0, cooldown), &[])], speedup)
            .against(vec![item(("bone_club", 0, 0, 10.0), &[])]);
        let end = fight.after(60, quirk, on);
        let frozen = at(&end, Side::Opponent, 0).freeze.remaining_frames;
        assert_eq!(frozen, Some(frames), "{speedup}x, {on}");
    }
}

#[test]
fn ranged_cast_rolls_two_crits() {
    let quirk = GameQuirk::RangedCastRollsTwoCrits;
    let different_rolls = |on| {
        let stats = [("damage", 1.0), ("crit", 50.0), ("ranged", 1.0)];
        let mut fight = Fight::new(vec![item(("regular_bow", 0, 0, 1.0), &stats)], 1);
        let mut different = 0;
        for seed in 0..100 {
            fight.seed = seed;
            let mut crits = Vec::new();
            // One arrow lands before the next cast on tick 120.
            for event in fight.events(110, quirk, on) {
                match event.kind {
                    EventKind::ProjectileSpawn { is_crit, .. }
                    | EventKind::ProjectileImpact { is_crit, .. } => crits.push(is_crit),
                    _ => {}
                }
            }
            assert_eq!(crits.len(), 2);
            different += u32::from(crits[0] != crits[1]);
        }
        different
    };
    // Two independent rolls of 50% differ half of the time.
    assert!((30..=70).contains(&different_rolls(true)));
    assert_eq!(different_rolls(false), 0);
}

#[test]
fn multicast_rearms_after_cast() {
    let quirk = GameQuirk::MulticastRearmsAfterCast;
    // Mug of Bock asks for two casts. The first one makes Icy Axe trigger itself once more.
    let mug = item(("mug_of_bock", 0, 1, 1.0), &[("charges", 1.0)]);
    let axe = item(("icy_axe", 1, 2, 0.0), &[("damage", 1.0)]);
    let fight = Fight::new(vec![mug, axe], 1);
    assert_eq!(fight.ticks(200, quirk, true, is_hit), [66, 72]);
    assert_eq!(fight.ticks(200, quirk, false, is_hit), [66, 72, 78]);
}

#[test]
fn early_status_timers_halve_twice() {
    let quirk = GameQuirk::EarlyStatusTimersHalveTwice;
    let poison = |speedup, on| {
        let decay = item(("decay", 0, 2, 0.0), &[]);
        let tick = |kind: &EventKind| matches!(kind, EventKind::StatusTick { .. });
        Fight::new(vec![decay], speedup).ticks(130, quirk, on, tick)[..2].to_vec()
    };
    // Decay applies Poison on tick 1. Only the first interval changes.
    assert_eq!(poison(2, true), [16, 46]);
    assert_eq!(poison(2, false), [31, 61]);
    assert_eq!(poison(1, true), [61, 121]);
}

#[test]
fn nightquill_delay_ignores_2x() {
    let quirk = GameQuirk::NightquillDelayIgnores2x;
    for (speedup, on, tick) in [(1, true, 7), (1, false, 7), (2, true, 7), (2, false, 4)] {
        let edge = item(("twilights_edge", 0, 0, 0.0), &[]);
        let quill = item(("nightquill", 1, 0, 0.0), &[]);
        let fight = Fight::new(vec![edge, quill], speedup);
        let damage = |tick| at(&fight.after(tick, quirk, on), Side::Player, 0).base_damage;
        assert_eq!((damage(tick - 1), damage(tick)), (7.0, 14.0), "{speedup}x");
    }
}

#[test]
fn high_blade_ignores_2x() {
    let quirk = GameQuirk::HighBladeIgnores2x;
    // One Moon item removes 0.2 s.
    for (speedup, on, cooldown) in [
        (1, true, 4.8),
        (1, false, 4.8),
        (2, true, 2.3),
        (2, false, 2.4),
    ] {
        let fight = Fight::new(vec![item(("high_blade", 0, 0, 5.0), &[])], speedup);
        let end = fight.after(1, quirk, on);
        let blade = at(&end, Side::Player, 0);
        assert!(
            (blade.active_cooldown - cooldown).abs() < 1e-9,
            "{speedup}x"
        );
        assert!((blade.base_cooldown - 4.8).abs() < 1e-9);
        // The first tick is already gone, and a part of a frame can be cut off.
        let timer = blade.cooldown_timer.unwrap();
        assert!((timer - (cooldown * 60.0 - 1.0)).abs() <= 1.0, "{timer}");
    }
}

#[test]
fn first_multicast_beat_ignores_2x() {
    let quirk = GameQuirk::FirstMulticastBeatIgnores2x;
    let stats = [("damage", 1.0), ("multicast", 2.0)];
    let casts = |speedup, cooldown, on| {
        let club = item(("bone_club", 0, 0, cooldown), &stats);
        Fight::new(vec![club], speedup).ticks(100, quirk, on, is_hit)
    };
    assert_eq!(casts(2, 2.0, true), [60, 66, 69]);
    assert_eq!(casts(2, 2.0, false), [60, 63, 66]);
    assert_eq!(casts(1, 1.0, false), [60, 66, 72]);
}

/// Ticks on which Sudden Death damages the opponent.
fn sudden_death(speedup: u8, quirk: GameQuirk, on: bool) -> Vec<u32> {
    let opponent = |kind: &EventKind| {
        let EventKind::SuddenDeathTick { target_side, .. } = kind else {
            return false;
        };
        *target_side == Side::Opponent
    };
    Fight::new(vec![], speedup).ticks(1900, quirk, on, opponent)
}

#[test]
fn sudden_death_start_ignores_2x() {
    let quirk = GameQuirk::SuddenDeathStartIgnores2x;
    let first = |speedup, on| sudden_death(speedup, quirk, on)[0];
    assert_eq!(first(1, true), first(1, false));
    // Half of the 60 frames.
    assert_eq!(first(2, true) - first(2, false), 30);
}

#[test]
fn sudden_death_tick_overhead() {
    let quirk = GameQuirk::SuddenDeathTickOverhead;
    for (speedup, on, interval) in [(1, true, 31), (1, false, 30), (2, true, 16), (2, false, 15)] {
        let ticks = sudden_death(speedup, quirk, on);
        for pair in ticks[..4].windows(2) {
            assert_eq!(pair[1] - pair[0], interval, "{speedup}x");
        }
    }
}

#[test]
fn result_guard_ignores_2x() {
    let quirk = GameQuirk::ResultGuardIgnores2x;
    for (speedup, on, tick) in [(1, true, 15), (1, false, 15), (2, true, 15), (2, false, 7)] {
        let mut engine = Fight::new(vec![], speedup).engine(quirk, on);
        engine.state.opponent.health.hp = 0.0;
        let outcome = engine.run().outcome;
        assert_eq!(outcome.final_tick, Observed::Observed(tick), "{speedup}x");
    }
}

#[test]
fn arcane_mace_can_give_nothing() {
    let quirk = GameQuirk::ArcaneMaceCanGiveNothing;
    let mut fight = Fight::new(vec![item(("arcane_mace", 0, 2, 1.0), &[])], 1);
    // (nothing gained, Shock gained)
    let mut count = |on| {
        let (mut nothing, mut shock) = (0, 0);
        for seed in 0..100 {
            fight.seed = seed;
            let end = fight.after(60, quirk, on);
            let it = at(&end, Side::Player, 0);
            let others = it.base_bleed + it.base_burn + it.base_poison;
            shock += u32::from(it.base_shock > 0.0);
            nothing += u32::from(others + it.base_shock == 0.0);
        }
        (nothing, shock)
    };
    // One of four outcomes.
    let (nothing, shock) = count(true);
    assert!((10..=40).contains(&nothing) && shock == 0);
    let (nothing, shock) = count(false);
    assert!((10..=40).contains(&shock) && nothing == 0);
}

#[test]
fn stake_multiplies_without_crit() {
    let quirk = GameQuirk::StakeMultipliesWithoutCrit;
    // Each Lifesteal heals half of its damage: 10 for the hit, then 20 or 10.
    for (crit, on, heal) in [
        (0.0, true, 5.0 + 10.0),
        (0.0, false, 5.0 + 5.0),
        (100.0, true, 10.0 + 10.0),
        (100.0, false, 10.0 + 10.0),
    ] {
        let stats = [("damage", 10.0), ("lifesteal", 1.0), ("crit", crit)];
        let mut engine = Fight::new(vec![item(("stake", 0, 2, 1.0), &stats)], 1).engine(quirk, on);
        engine.state.player.health.hp = 5000.0;
        for tick in 1..=60 {
            engine.step_tick(tick);
        }
        assert_eq!(engine.state.player.health.hp, 5000.0 + heal);
    }
}

#[test]
fn silver_lance_deals_15() {
    let quirk = GameQuirk::SilverLanceDeals15;
    for (star, on, damage) in [
        (2, true, 15.0),
        (2, false, 10.0),
        (3, true, 30.0),
        (3, false, 30.0),
    ] {
        let fight = Fight::new(vec![item(("silver_lance", 0, star, 1.0), &[])], 1);
        let end = fight.after(60, quirk, on);
        assert_eq!(end.state.opponent.health.hp, 100_000.0 - damage);
    }
}

#[test]
fn spyglass_favors_opponent() {
    let quirk = GameQuirk::SpyglassFavorsOpponent;
    let board = || {
        vec![
            item(("spyglass", 0, 3, 1.0), &[]),
            item(("bone_club", 1, 0, 0.0), &[]),
        ]
    };
    let fight = Fight::new(board(), 1).against(board());
    for (on, damage) in [(true, 20.0), (false, 10.0)] {
        let end = fight.after(60, quirk, on);
        assert_eq!(at(&end, Side::Player, 1).base_damage, 10.0);
        assert_eq!(at(&end, Side::Opponent, 1).base_damage, damage);
    }
}

#[test]
fn goobert_batches_triggers() {
    let quirk = GameQuirk::GoobertBatchesTriggers;
    // The club casts on tick 60, on every sixth tick up to 120, and once more on tick 120 because
    // its cooldown ends there. Every reaction gives 2 Shield.
    let club = item(("bone_club", 0, 0, 1.0), &[("multicast", 10.0)]);
    let fight = Fight::new(vec![club, item(("goobert", 1, 3, 0.0), &[])], 1);
    for (on, reactions) in [(true, 11.0), (false, 12.0)] {
        let end = fight.after(120, quirk, on);
        assert_eq!(at(&end, Side::Player, 0).casts, 12);
        assert_eq!(at(&end, Side::Player, 1).base_shield, 2.0 * reactions);
    }
}

#[test]
fn glass_knife_ignores_opponent() {
    let quirk = GameQuirk::GlassKnifeIgnoresOpponent;
    let board = || {
        vec![
            item(("glass_knife", 0, 3, 1.0), &[]),
            item(("kings_blade", 1, 0, 0.0), &[]),
        ]
    };
    let fight = Fight::new(board(), 1).against(board());
    for (on, damage) in [(true, 0.0), (false, 2.0)] {
        let end = fight.after(60, quirk, on);
        assert_eq!(at(&end, Side::Player, 1).base_damage, 2.0);
        assert_eq!(at(&end, Side::Opponent, 1).base_damage, damage);
    }
}

#[test]
fn kings_bow_uses_unscaled_cooldown() {
    let quirk = GameQuirk::KingsBowUsesUnscaledCooldown;
    // The pass on tick 60 takes 0.1 s off 4 s. The running timer keeps its time.
    for (speedup, knife, on, cooldown, timer) in [
        (1, 1.0, true, 3.9, 180.0),
        (1, 1.0, false, 3.9, 180.0),
        (2, 2.0, true, 3.9, 60.0),
        (2, 2.0, false, 1.95, 60.0),
    ] {
        let board = vec![
            item(("glass_knife", 0, 3, knife), &[]),
            item(("kings_bow", 1, 0, 4.0), &[("ranged", 1.0)]),
        ];
        let end = Fight::new(board, speedup).after(60, quirk, on);
        let bow = at(&end, Side::Player, 1);
        assert!((bow.base_cooldown - 3.9).abs() < 1e-9);
        assert!((bow.active_cooldown - cooldown).abs() < 1e-9, "{speedup}x");
        assert_eq!(bow.cooldown_timer, Some(timer));
    }
}

#[test]
fn kingslayer_opening_multiplier() {
    let quirk = GameQuirk::KingslayerOpeningMultiplier;
    // 4 damage for the one Dragon item, times the multiplier of the star level.
    for (star, on, multiplier) in [
        (0, true, 3.0),
        (0, false, 2.5),
        (2, true, 5.0),
        (2, false, 3.5),
        (3, true, 6.0),
        (3, false, 6.0),
    ] {
        let board = vec![
            item(("kingslayer", 0, 3, 0.0), &[("crit", 100.0)]),
            item(("frozen_jaw", 1, star, 0.0), &[]),
        ];
        let end = Fight::new(board, 1).after(1, quirk, on);
        assert_eq!(at(&end, Side::Player, 0).base_damage, 4.0 * multiplier);
    }
}

#[test]
fn lily_pad_charm_heal_is_temporary() {
    let quirk = GameQuirk::LilyPadCharmHealIsTemporary;
    // (star, on, Heal for the fight, permanent Heal)
    for (star, on, bonus, base) in [
        (2, true, 10.0, 0.0),
        (2, false, 0.0, 10.0),
        (3, true, 0.0, 30.0),
        (3, false, 0.0, 30.0),
    ] {
        let board = vec![
            item(("fairytale", 0, 0, 0.0), &[]),
            item(("lily_pad_charm", 2, star, 1.0), &[]),
        ];
        let end = Fight::new(board, 1).after(60, quirk, on);
        let tale = at(&end, Side::Player, 0);
        assert_eq!((tale.heal_bonus, tale.base_heal), (bonus, base), "{star}");
    }
}

#[test]
fn every_quirk_has_a_test() {
    let tests = include_str!("quirks.rs");
    for quirk in GameQuirk::ALL {
        let slug = quirk.info().slug;
        assert!(tests.contains(&format!("fn {slug}()")), "{slug}");
    }
}

#[test]
fn dusk_shield_opening_adds_100() {
    // 20% of 100,000 max HP.
    for (on, star, shield) in [
        (true, 2, 20_100.0),
        (true, 3, 20_100.0),
        (false, 2, 20_000.0),
        (false, 3, 20_000.0),
    ] {
        let fight = Fight::new(vec![item(("dusk_shield", 0, star, 0.0), &[])], 1);
        let end = fight.after(1, GameQuirk::DuskShieldOpeningAdds100, on);
        assert_eq!(end.state.player.health.shield, shield);
    }
}

#[test]
fn moon_knife_uses_player_level() {
    let knife = || {
        let mut knife = item(("moon_knife", 0, 3, 1.0), &[]);
        knife.damage = 10.0;
        vec![knife]
    };
    let mut fight = Fight::new(knife(), 1).against(knife());
    fight.levels = [7, 4].map(Observed::Observed);
    for (on, opponent) in [(true, 24.0), (false, 18.0)] {
        let end = fight.after(60, GameQuirk::MoonKnifeUsesPlayerLevel, on);
        assert_eq!(at(&end, Side::Player, 0).base_damage, 24.0);
        assert_eq!(at(&end, Side::Opponent, 0).base_damage, opponent);
    }
}

#[test]
fn red_rose_shares_are_higher() {
    // A hit of 200 heals 100.
    for (star, on, gain) in [
        (0, true, 20.0),
        (1, true, 40.0),
        (2, true, 60.0),
        (3, true, 80.0),
        (0, false, 20.0),
        (1, false, 30.0),
        (2, false, 40.0),
        (3, false, 80.0),
    ] {
        let stats = [("damage", 200.0), ("lifesteal", 1.0)];
        let club = item(("bone_club", 0, 0, 1.0), &stats);
        let rose = item(("red_rose", 1, star, 0.0), &[]);
        let end = Fight::new(vec![club, rose], 1).after(60, GameQuirk::RedRoseSharesAreHigher, on);
        assert_eq!(end.state.player.max_hp, 100_000.0 + gain, "star {star}");
    }
}

#[test]
fn fiery_war_axe_gains_bonus_damage() {
    let axe = item(("fiery_war_axe", 0, 3, 0.0), &[]);
    let club = item(("bone_club", 1, 0, 1.0), &[("burn", 7.0)]);
    let fight = Fight::new(vec![axe, club], 1);
    for (on, bonus) in [(true, 7.0), (false, 0.0)] {
        let end = fight.after(60, GameQuirk::FieryWarAxeGainsBonusDamage, on);
        let axe = at(&end, Side::Player, 0);
        assert_eq!((axe.base_damage, axe.damage_bonus), (14.0, bonus));
    }
}

#[test]
fn mug_of_bock_counts_as_enemy_poison() {
    let spike = |slot| item(("voidspike", slot, 0, 0.0), &[]);
    let mug = item(("mug_of_bock", 0, 0, 1.0), &[("charges", 1.0)]);
    let fight = Fight::new(vec![mug, spike(1)], 1).against(vec![spike(1)]);
    for (on, damage) in [(true, 2.0), (false, 0.0)] {
        let end = fight.after(60, GameQuirk::MugOfBockCountsAsEnemyPoison, on);
        assert_eq!(at(&end, Side::Opponent, 1).damage_bonus, damage);
        assert_eq!(at(&end, Side::Player, 1).damage_bonus, 0.0);
        assert_eq!(end.state.player.statuses.poison, 150.0);
    }
}

#[test]
fn diamond_axe_skips_triggers() {
    let quirk = GameQuirk::DiamondAxeSkipsTriggers;
    // The axe has seen `casts` casts of its item, which then makes two more on one tick.
    for (star, casts, on, gain) in [
        (0, 6, true, 0.0),
        (0, 6, false, 2.0),
        (0, 5, true, 2.0),
        (0, 5, false, 2.0),
        (3, 6, true, 1.0),
        (3, 6, false, 2.0),
    ] {
        let axe = item(("diamond_axe", 0, star, 0.0), &[]);
        let club = item(("bone_club", 2, 0, 0.0), &[]);
        let mut engine = Fight::new(vec![axe, club], 1).engine(quirk, on);
        for item in &mut engine.state.player.items {
            if &*item.slug == "bone_club" {
                item.casts = casts + 2;
            } else {
                item.seen_casts = casts;
            }
        }
        engine.step_tick(1);
        engine.step_tick(2);
        let axe = at(&engine, Side::Player, 0);
        let gained = (axe.effective_bleed(), axe.effective_shock());
        assert_eq!(gained, (gain, gain), "star {star}, {casts} casts, {on}");
        assert_eq!(axe.bleed_bonus > 0.0, star == 0 && gain > 0.0);
    }
}

#[test]
fn diamond_axe_checks_the_faced_item_after_its_own_cast() {
    let axe = item(("diamond_axe", 0, 0, 5.0), &[("damage", 1.0)]);
    let club = item(("bone_club", 2, 0, 0.0), &[]);
    let quirk = GameQuirk::DiamondAxeSkipsTriggers;
    let mut engine = Fight::new(vec![axe, club], 1).engine(quirk, true);
    for item in &mut engine.state.player.items {
        if &*item.slug == "bone_club" {
            item.casts = 7;
        } else {
            item.cooldown_timer = Some(0.0);
        }
    }
    engine.step_tick(1);
    engine.step_tick(2);
    let axe = at(&engine, Side::Player, 0);
    assert_eq!(axe.casts, 1);
    assert_eq!(axe.effective_bleed(), 2.0);
    // The cast on the same turn did not have the Bleed yet.
    assert_eq!(engine.state.opponent.statuses.bleed, 0.0);
}

#[test]
fn marrow_star_2_gives_3() {
    // 100% Crit are two steps.
    for (on, casts) in [(true, 6), (false, 4)] {
        let marrow = item(("marrow", 0, 2, 5.0), &[("crit", 100.0)]);
        let end = Fight::new(vec![marrow], 1).after(1, GameQuirk::MarrowStar2Gives3, on);
        assert_eq!(at(&end, Side::Player, 0).multicast_bonus, casts);
    }
}

#[test]
fn second_shot_aims_further() {
    let quirk = GameQuirk::SecondShotAimsFurther;
    let bow = item(("war_bow", 0, 0, 1.0), &[("ranged", 1.0), ("damage", 1.0)]);
    for (on, offset) in [(true, 70.0), (false, 0.0)] {
        let mut engine = Fight::new(vec![bow.clone()], 1).engine(quirk, on);
        engine.state.player.items[0].shots_since_turn = 1;
        engine.state.player.items[0].cooldown_timer = Some(1.0);
        engine.step_tick(1);
        let target = engine.state.projectiles[0].active.target.x;
        assert_eq!(target, 1005.0 + offset);
        // Its own turn starts the count again.
        assert_eq!(engine.state.player.items[0].shots_since_turn, 0);
    }
}

#[test]
fn snowflakes_count_double_2x() {
    let quirk = GameQuirk::SnowflakesCountDouble2x;
    // `length` is the running cooldown length and `first` the first cooldown in ticks.
    for (speedup, on, length, first) in [
        (2, true, 0.6, 60.0),
        (2, false, 0.9, 54.0),
        (1, true, 1.8, 108.0),
        (1, false, 1.8, 108.0),
    ] {
        let flakes = item(("snowflakes", 0, 2, 2.0), &[]);
        let end = Fight::new(vec![flakes], speedup).after(1, quirk, on);
        let flakes = at(&end, Side::Player, 0);
        assert!((flakes.active_cooldown - length).abs() < 1e-9, "{speedup}x");
        assert!((flakes.base_cooldown - 1.8).abs() < 1e-9);
        let timer = flakes.cooldown_timer.unwrap();
        assert!((timer - (first - 1.0)).abs() <= 1.0, "{timer}");
    }
}

#[test]
fn wild_magic_halves_cooldown_twice() {
    let quirk = GameQuirk::WildMagicHalvesCooldownTwice;
    let catalog = TypedItemCatalog::load_default().unwrap();
    let pools = RunPools {
        items: std::array::from_fn(|_| vec![ProductRef::item("goblet")]),
        essences: Vec::new(),
    };
    let pools = Arc::new(TransformPools::new(&pools, &catalog).unwrap());
    // Frames of the running timer, then the cooldown of every later cast.
    for (speedup, on, timer, cooldown) in [
        (2, true, 34.0, 2.3),
        (2, false, 69.0, 2.3 / 2.0),
        (1, true, 138.0, 2.3),
        (1, false, 138.0, 2.3),
    ] {
        let board = vec![
            item(("wild_magic", 0, 0, 2.9), &[]),
            item(("bone_club", 1, 0, 2.0), &[]),
        ];
        let engine = Fight::new(board, speedup).engine(quirk, on);
        let mut engine = engine.with_transform_pools(Arc::clone(&pools));
        engine.step_tick(1);
        let goblet = at(&engine, Side::Player, 1);
        assert_eq!(goblet.cooldown_timer, Some(timer), "{speedup}x");
        assert_eq!(goblet.active_cooldown, cooldown, "{speedup}x");
        assert_eq!(goblet.base_cooldown, 2.3);
    }
}

#[test]
fn queen_of_hearts_star_3_gains_16() {
    let quirk = GameQuirk::QueenOfHeartsStar3Gains16;
    // Bone Club is not the matching card, so it gives nothing.
    for (star, neighbor, on, heal, max_hp) in [
        (0, "jack_of_clubs", true, 2.0, 0.0),
        (1, "jack_of_clubs", true, 4.0, 0.0),
        (2, "jack_of_clubs", true, 8.0, 0.0),
        (2, "jack_of_clubs", false, 8.0, 0.0),
        (3, "jack_of_clubs", true, 16.0, 100.0),
        (3, "jack_of_clubs", false, 8.0, 100.0),
        (3, "bone_club", true, 0.0, 0.0),
    ] {
        let board = vec![
            item(("queen_of_hearts", 0, star, 1.0), &[]),
            item((neighbor, 1, 0, 0.0), &[]),
        ];
        // Two casts.
        let end = Fight::new(board, 1).after(120, quirk, on);
        let queen = at(&end, Side::Player, 0);
        assert_eq!(queen.base_heal, 2.0 * heal, "star {star}, {neighbor}, {on}");
        assert_eq!(queen.heal_bonus, 0.0);
        assert_eq!(end.state.player.max_hp, 100_000.0 + 2.0 * max_hp);
    }
}

#[test]
fn spin_changes_hit_distance() {
    let quirk = GameQuirk::SpinChangesHitDistance;
    let first_flight = |side: Side, slug: &str, slot: u16, seed: u32, on: bool| -> u32 {
        let board = vec![item((slug, slot, 0, 1.0), &[("ranged", 1.0)])];
        let mut fight = match side {
            Side::Player => Fight::new(board, 1),
            Side::Opponent => Fight::new(vec![], 1).against(board),
            _ => unreachable!(),
        };
        fight.seed = seed;
        let events = fight.events(140, quirk, on);
        let spawn = events
            .iter()
            .find(|e| matches!(e.kind, EventKind::ProjectileSpawn { .. }))
            .expect("spawn")
            .tick;
        let hit = events
            .iter()
            .find(|e| matches!(e.kind, EventKind::ProjectileImpact { .. }))
            .expect("hit")
            .tick;
        hit - spawn
    };

    // Bio Bomb from Player slot 0: outline lands on 58 or 59, fixed distance always on 58.
    let mut bio_on: Vec<u32> = (0..40)
        .map(|s| first_flight(Side::Player, "bio_bomb", 0, s, true))
        .collect();
    let mut bio_off: Vec<u32> = (0..40)
        .map(|s| first_flight(Side::Player, "bio_bomb", 0, s, false))
        .collect();
    bio_on.sort_unstable();
    bio_on.dedup();
    bio_off.sort_unstable();
    bio_off.dedup();
    assert_eq!(bio_on, [58, 59]);
    assert_eq!(bio_off, [58]);

    // Snowflakes from Opponent slot 3: outline reaches 56, fixed distance stops at 55.
    let snow_on: Vec<u32> = (0..200)
        .map(|s| first_flight(Side::Opponent, "snowflakes", 3, s, true))
        .collect();
    let snow_off: Vec<u32> = (0..200)
        .map(|s| first_flight(Side::Opponent, "snowflakes", 3, s, false))
        .collect();
    assert!(snow_on.contains(&56), "snow_on={snow_on:?}");
    assert!(!snow_off.contains(&56), "snow_off={snow_off:?}");
}
