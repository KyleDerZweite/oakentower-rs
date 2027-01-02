//! Wild Magic on synthetic boards. Expected values follow the rules in issue #24, which no
//! recorded fight has confirmed yet, except for the cooldown at 2x speed.

use std::sync::Arc;

use oakentower_catalog::{RunPools, TypedItemCatalog};
use oakentower_combat::accuracy::{Reproduction, reproduce, seeded_outcome};
use oakentower_combat::effects::TransformPools;
use oakentower_combat::{
    CombatEngine, CombatItem, CombatReplaySimulator, GameQuirk, QuirkSet, SimConfig,
    observation_to_fight_record,
};
use oakentower_model::{ProductRef, Rotation};
use oakentower_records::{
    BoardSnapshot, EventKind, FightObservation, InitialState, ItemSnapshot, Observed, PrngSnapshot,
    ReplaySimulator, SlotSnapshot,
};

/// Bone Club before the fight, with stats that must not survive.
fn target(slot: u16) -> ItemSnapshot {
    ItemSnapshot {
        instance_id: u64::from(slot) + 1,
        slug: "bone_club".to_owned(),
        slot_index: slot,
        tier: 1,
        cooldown: 9.0,
        base_cooldown: 9.0,
        damage: 500.0,
        rotation: Observed::Observed(Rotation::Down),
        ..ItemSnapshot::default()
    }
}

fn wild_magic(slot: u16, star: u8) -> ItemSnapshot {
    ItemSnapshot {
        slug: "wild_magic".to_owned(),
        tier: star + 1,
        cooldown: 2.9,
        base_cooldown: 2.9,
        damage: 35.0,
        rotation: Observed::Unavailable,
        ..target(slot)
    }
}

struct Setup {
    items: Vec<ItemSnapshot>,
    /// Every rarity has only this item, so the result does not depend on the roll.
    result: Option<&'static str>,
    /// Kind of the slot at index 1.
    slot: &'static str,
    speedup: u8,
    quirks: QuirkSet,
}

impl Setup {
    fn new(star: u8, result: &'static str) -> Self {
        Self {
            items: vec![wild_magic(0, star), target(1)],
            result: Some(result),
            slot: "normal",
            speedup: 1,
            quirks: QuirkSet::default(),
        }
    }

    fn engine(&self) -> CombatEngine {
        let slot = |index| SlotSnapshot {
            index,
            slot_kind: Observed::Observed(if index == 1 { self.slot } else { "normal" }.to_owned()),
            ..SlotSnapshot::default()
        };
        let tower = |items| BoardSnapshot {
            hp: 1_000_000.0,
            max_hp: 1_000_000.0,
            slots: (0..6).map(slot).collect(),
            items,
            ..BoardSnapshot::default()
        };
        let initial = InitialState {
            room_speed: 60,
            speedup: self.speedup,
            day: Observed::Observed(8),
            encounter_kind: Observed::Unavailable,
            packs: Observed::Unavailable,
            frame_times: Vec::new(),
            prng: PrngSnapshot {
                saved_seed: Observed::Observed(3),
                ..PrngSnapshot::default()
            },
            player: tower(self.items.clone()),
            opponent: tower(Vec::new()),
            particle_carry: Observed::Unavailable,
        };
        let catalog = TypedItemCatalog::load_default().unwrap();
        let config = SimConfig {
            quirks: self.quirks,
            ..SimConfig::default()
        };
        let engine = CombatEngine::from_initial(&initial, Some(&catalog), config).unwrap();
        let Some(result) = self.result else {
            return engine;
        };
        let pools = RunPools {
            items: std::array::from_fn(|_| vec![ProductRef::item(result)]),
            essences: Vec::new(),
        };
        engine.with_transform_pools(Arc::new(TransformPools::new(&pools, &catalog).unwrap()))
    }

    fn after(&self, ticks: u32) -> CombatEngine {
        let mut engine = self.engine();
        for tick in 1..=ticks {
            engine.step_tick(tick);
        }
        engine
    }

    /// Ticks on which the item with this slug has a trigger, including Start of Combat.
    fn triggers(&self, slug: &str, ticks: u32) -> Vec<u32> {
        let mut engine = self.engine();
        engine.config.max_ticks = ticks;
        let events = engine.run().events.into_iter();
        let of_item = |kind: &EventKind| matches!(kind, EventKind::Trigger { source_slug: Observed::Observed(source), .. } if source == slug);
        events
            .filter(|event| of_item(&event.kind))
            .map(|event| event.tick)
            .collect()
    }
}

fn at(engine: &CombatEngine, slot: u16) -> &CombatItem {
    let mut items = engine.state.player.items.iter();
    items.find(|item| item.slot_index == slot).unwrap()
}

#[test]
fn the_new_item_has_base_stats_times_the_star_factor() {
    let base = TypedItemCatalog::load_default().unwrap();
    let base = base.get("goblet").unwrap().star_stats[0];
    for (star, factor) in [(0, 1.0), (1, 2.0), (2, 4.0), (3, 8.0)] {
        let engine = Setup::new(star, "goblet").after(1);
        let item = at(&engine, 1);
        assert_eq!((&*item.slug, item.tier), ("goblet", star));
        assert_eq!(item.base_damage, base.damage * factor);
        assert_eq!(item.profile.buy_price, Some(base.cost * factor));
        assert_eq!(item.base_cooldown, base.cooldown);
        assert_eq!(item.rotation, Rotation::Up);
        // The cooldowns of this tick have already counted down.
        assert_eq!(item.cooldown_timer, Some((base.cooldown * 60.0).trunc()));
    }
}

#[test]
fn colored_shards_become_goblets() {
    for shard in ["blue", "dark", "green", "orange", "purple"] {
        let shard: &'static str = format!("{shard}_shard").leak();
        assert_eq!(&*at(&Setup::new(0, shard).after(1), 1).slug, "goblet");
    }
    let engine = Setup::new(0, "prismatic_shard").after(1);
    assert_eq!(&*at(&engine, 1).slug, "prismatic_shard");
}

#[test]
fn only_the_faced_item_changes_and_each_target_gets_its_own_roll() {
    let mut setup = Setup::new(0, "goblet");
    setup.items.push(target(2));
    setup.items.push(target(3));
    let before = setup.engine().state.next_creation_order;
    let engine = setup.after(1);
    let slugs = [0, 1, 2, 3].map(|slot| at(&engine, slot).slug.to_string());
    assert_eq!(slugs, ["wild_magic", "goblet", "bone_club", "bone_club"]);
    assert_eq!(engine.state.next_creation_order, before + 1);

    setup.items.push(wild_magic(4, 0));
    setup.items.push(target(5));
    let engine = setup.after(1);
    assert_eq!(&*at(&engine, 5).slug, "goblet");
    assert_eq!(engine.state.next_creation_order, before + 4);
}

#[test]
fn the_new_item_gets_the_bonus_of_its_slot() {
    let mut setup = Setup::new(1, "goblet");
    setup.slot = "poison";
    let before = setup.engine();
    let bonus = at(&before, 1).poison_bonus;
    assert!(bonus > 0.0);
    assert_eq!(at(&setup.after(1), 1).poison_bonus, bonus);

    // An observed bonus stays with the slot.
    let mut engine = setup.engine();
    let mut items = engine.state.player.items.iter_mut();
    Arc::make_mut(&mut items.find(|item| item.slot_index == 1).unwrap().profile).slot_stat =
        Some(42.0);
    engine.step_tick(1);
    assert_eq!(at(&engine, 1).poison_bonus, 42.0);
}

#[test]
fn its_own_start_of_combat_runs_one_tick_later() {
    let mut setup = Setup::new(0, "twilights_edge");
    let base = TypedItemCatalog::load_default().unwrap();
    let damage = base.get("twilights_edge").unwrap().star_stats[0].damage;
    assert_eq!(at(&setup.after(1), 1).base_damage, damage);
    assert_eq!(at(&setup.after(2), 1).base_damage, damage + 7.0);
    assert_eq!(at(&setup.after(20), 1).base_damage, damage + 7.0);
    assert_eq!(setup.triggers("wild_magic", 20), [1]);
    assert_eq!(setup.triggers("twilights_edge", 20), [2]);

    setup.slot = "night";
    assert_eq!(setup.triggers("twilights_edge", 20), [2, 2]);
}

#[test]
fn at_2x_speed_only_the_first_cooldown_is_halved_twice() {
    let cooldown = |speedup, quirks| {
        let mut setup = Setup::new(0, "goblet");
        (setup.speedup, setup.quirks) = (speedup, quirks);
        let engine = setup.after(1);
        let item = at(&engine, 1);
        let casts = setup.triggers("goblet", 320);
        let gap = casts[1] - casts[0];
        (item.active_cooldown, item.cooldown_timer, casts[0], gap)
    };
    let all = QuirkSet::default();
    let fixed = all.without(GameQuirk::WildMagicHalvesCooldownTwice);
    // Goblet has 2.3 s, which is 138 frames. In a recording, an item created on tick 1 also starts
    // to count down on tick 2.
    assert_eq!(cooldown(1, all), (2.3, Some(138.0), 139, 138));
    assert_eq!(cooldown(1, fixed), cooldown(1, all));
    assert_eq!(cooldown(2, all), (2.3, Some(34.0), 35, 138));
    assert_eq!(cooldown(2, fixed), (2.3 / 2.0, Some(69.0), 70, 69));

    // Other items keep their speed.
    let mut setup = Setup::new(0, "goblet");
    setup.speedup = 2;
    assert_eq!(at(&setup.after(1), 0).active_cooldown, 2.9 / 2.0);
}

#[test]
fn the_new_item_takes_its_own_place_in_the_turn_order() {
    let mut setup = Setup::new(0, "wrench");
    setup.items.push(target(2));
    let engine = setup.after(2);
    let keys: Vec<_> = engine
        .state
        .player
        .items
        .iter()
        .map(|it| it.order_key)
        .collect();
    assert!(keys.is_sorted());
    assert_eq!(&*engine.state.player.items.last().unwrap().slug, "wrench");
}

#[test]
fn damage_keeps_the_instance_id_and_gains_leave_the_new_item_out() {
    let summary = Setup::new(3, "twilights_edge").after(600).summary().player;
    let mut sources = summary.damage_by_source.iter();
    let source = sources.find(|source| source.instance_id == 2).unwrap();
    assert_eq!(&*source.slug, "twilights_edge");
    assert!(source.direct > 0.0);
    let gains: Vec<_> = summary
        .permanent_gains
        .iter()
        .map(|gain| gain.instance_id)
        .collect();
    assert_eq!(gains, [1]);
}

#[test]
fn nothing_changes_without_pools_or_a_target() {
    let mut setup = Setup::new(0, "goblet");
    setup.result = None;
    let engine = setup.after(1);
    assert_eq!(&*at(&engine, 1).slug, "bone_club");
    let random = engine.state.rng.snapshot();
    assert_eq!(random, setup.engine().state.rng.snapshot());

    let mut alone = Setup::new(0, "goblet");
    alone.items = vec![wild_magic(1, 0), target(0)];
    let engine = alone.after(1);
    assert_eq!(&*at(&engine, 0).slug, "bone_club");
    assert_eq!(engine.state.rng.snapshot(), random);
}

/// Wild Magic faces Bone Club in a recorded fight with these packs.
fn observation(packs: serde_json::Value) -> FightObservation {
    let json = serde_json::json!({
        "schema_version": 1,
        "meta": {"game_version": "v0.6.5.6", "source": "manual", "packs": packs},
        "winner": "player",
        "player": {"start_hp": 100_000, "end_hp": 100_000, "slots": [
            {"slot_index": 0, "item": {"slug": "wild_magic", "tier": 1}},
            {"slot_index": 1, "item": {"slug": "bone_club", "tier": 1}},
        ]},
        "opponent": {"start_hp": 500, "end_hp": 0, "slots": []},
    });
    FightObservation::from_json_str(&json.to_string()).unwrap()
}

#[test]
fn recorded_packs_let_a_replay_transform_the_faced_item() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let config = SimConfig::default();
    let slug = |packs| {
        let mut initial = observation(packs).to_fight_record().unwrap().initial;
        initial.prng.saved_seed = Observed::Observed(3);
        let mut engine = CombatEngine::from_recorded(&initial, Some(&catalog), config).unwrap();
        let has_pools = engine.state.transform_pools.is_some();
        engine.step_tick(1);
        (has_pools, at(&engine, 1).slug.to_string())
    };
    let (has_pools, new) = slug(serde_json::json!(["dark", "moon"]));
    assert!(has_pools);
    assert_ne!(new, "bone_club");
    for packs in [serde_json::json!(null), serde_json::json!([])] {
        assert_eq!(slug(packs), (false, "bone_club".to_owned()));
    }

    let unknown = observation(serde_json::json!(["no_such_pack"]));
    let error = reproduce(&unknown, &catalog, config).err().unwrap();
    assert!(error.contains("no_such_pack"), "{error}");
}

#[test]
fn replay_seeds_and_accuracy_use_the_recorded_packs() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let config = SimConfig::default();
    let packs = || serde_json::json!(["dark", "moon"]);
    let initial = |packs| {
        let record = observation_to_fight_record(&observation(packs), Some(&catalog)).unwrap();
        let mut initial = record.initial;
        initial.prng.saved_seed = Observed::Observed(3);
        initial
    };
    let (with, without) = (initial(packs()), initial(serde_json::Value::Null));
    let expected = CombatEngine::from_recorded(&with, Some(&catalog), config).unwrap();
    let expected = expected.run().outcome;

    let mut simulator = CombatReplaySimulator::with_catalog(&catalog, config);
    assert_eq!(simulator.simulate(&with).unwrap().outcome, expected);
    assert_ne!(simulator.simulate(&without).unwrap().outcome, expected);

    let seeded = seeded_outcome(&mut with.clone(), &catalog, config, 3).unwrap();
    assert_eq!(seeded.final_tick, expected.final_tick);
    let ticks = f64::from(expected.final_tick.unwrap_or(0));

    // Without the packs, no seed ends like the fight with the new item.
    let mut recorded = observation(packs());
    recorded.duration_sec = Some(ticks / 60.0);
    recorded.opponent.end_hp = expected.opponent_hp.unwrap_or(0.0);
    let result = |observation: &FightObservation| {
        let result = reproduce(observation, &catalog, config).unwrap();
        matches!(result.outcome, Reproduction::Exact { .. })
    };
    assert!(result(&recorded));
    recorded.meta.packs = None;
    assert!(!result(&recorded));
}
