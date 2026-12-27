//! The placement search against the Oak, compared with fight batches.

mod common;

use common::{FIGHT, PLACER, run};
use oakentower_api::fight::{FightBatchRequest, FightRequest, FightSetup, FightTrace};
use oakentower_api::placement::{
    LayoutBlock, OakCompareRequest, OakFinishRequest, OakPlacement, OakPlacements, OakScore,
    OakScoreRequest, OakScoredBlock,
};
use oakentower_api::{BatchBlock, ErrorCode::*, RandomInput, TowerItem, TowerSlot};
use serde_json::{Value, json};

fn item(id: u64, item: &str, star: u8) -> Value {
    json!({"item": {"id": id, "item": item, "star": star}})
}

fn setup(slots: &Value) -> Value {
    json!({
        "day": 8,
        "player": {"max_hp": 3000, "slots": slots},
        "opponent": {"type": "oak"},
    })
}

/// Whetstone grows during the fight, so the Multicast Slot is better for it only in the long run.
fn growing() -> FightSetup {
    let slots = [
        item(1, "whetstone", 1),
        item(2, "bone_club", 1),
        json!({"kind": "multicast"}),
    ];
    typed_setup(&setup(&json!(slots)))
}

fn typed_setup(setup: &Value) -> FightSetup {
    serde_json::from_value(setup.clone()).unwrap()
}

fn score(setup: &FightSetup, offset: u32, count: u32) -> OakScoredBlock {
    let block = LayoutBlock { offset, count };
    let setup = setup.clone();
    PLACER.oak_score(&OakScoreRequest { setup, block }).unwrap()
}

fn compare(setup: &FightSetup, candidates: &[OakScore], offset: u32) -> (u32, Vec<OakScore>) {
    let request = OakCompareRequest {
        setup: setup.clone(),
        candidates: candidates.to_vec(),
        block: LayoutBlock { offset, count: 10 },
    };
    let block = PLACER.oak_compare(&request).unwrap();
    (block.finalists, block.compared)
}

fn finish(setup: &FightSetup, candidates: &[OakScore]) -> OakPlacements {
    let request = OakFinishRequest {
        setup: setup.clone(),
        candidates: candidates.to_vec(),
    };
    PLACER.oak_finish(&request).unwrap()
}

/// The setup with the items where the result says.
fn reorder(setup: &FightSetup, placement: &OakPlacement) -> FightSetup {
    let mut moved = setup.clone();
    let slots = &mut moved.player.slots;
    slots.resize(6, TowerSlot::default());
    let mut items: Vec<TowerItem> = slots.iter_mut().filter_map(|s| s.item.take()).collect();
    assert_eq!(items.len(), placement.items.len());
    for place in &placement.items {
        let index = items.iter().position(|item| item.id == place.id).unwrap();
        let mut item = items.swap_remove(index);
        item.rotation = place.rotation;
        slots[usize::from(place.slot)].item = Some(item);
    }
    moved
}

fn trace(setup: &FightSetup, index: u32) -> FightTrace {
    let request = FightRequest {
        setup: setup.clone(),
        random: RandomInput::Seed { seed: 0, index },
    };
    FIGHT.run(&request).unwrap()
}

/// HP the Oak lost up to and including a tick.
fn lost(trace: &FightTrace, tick: u32) -> f64 {
    let mut vitals = trace.vitals.iter();
    -vitals.rfind(|v| v.tick <= tick).unwrap().opponent.hp
}

/// Checks both values of a result against the public fight entries.
fn assert_like_a_batch(setup: &FightSetup, placement: &OakPlacement) {
    let moved = reorder(setup, placement);
    let request = FightBatchRequest {
        setup: moved.clone(),
        block: BatchBlock {
            seed: 0,
            offset: 0,
            count: 32,
        },
    };
    let tally = FIGHT.batch(&request).unwrap();
    let total: f64 = tally.samples.iter().map(|s| -s.opponent.hp).sum();
    assert_eq!(placement.total_damage, total / 32.0);
    assert_eq!(placement.unfinished, tally.draws);
    let cutoff = 1800 / u32::from(setup.speed);
    let opening: f64 = (0..32).map(|i| lost(&trace(&moved, i), cutoff)).sum();
    assert_eq!(placement.opening_damage, opening / 32.0);
}

fn assert_all_like_a_batch(setup: &FightSetup, result: &OakPlacements) {
    for placement in [&result.current, &result.best_opening, &result.best_total] {
        assert_like_a_batch(setup, placement);
    }
}

/// The winner of `compared` by the documented rules. `finish` adds the current layout.
fn winner(compared: &[OakScore], goal: impl Fn(&OakScore) -> (f64, f64)) -> OakScore {
    let mut best = compared[0];
    for score in &compared[1..] {
        let (a, b) = (goal(score), goal(&best));
        if a > b || (a == b && score.layout < best.layout) {
            best = *score;
        }
    }
    best
}

#[test]
fn the_goals_can_have_different_winners() {
    let setup = growing();
    let result = finish(&setup, &score(&setup, 0, 100).candidates);
    let (opening, total) = (&result.best_opening, &result.best_total);
    assert_ne!(opening.layout, total.layout);
    assert!(opening.opening_damage > total.opening_damage);
    assert!(total.total_damage > opening.total_damage);
    // The Multicast Slot holds the club for the opening and Whetstone for the whole fight.
    assert_eq!(opening.items[1].slot, 2);
    assert_eq!(total.items[0].slot, 2);
    assert_eq!(result.current.layout, 0);
    assert_all_like_a_batch(&setup, &result);
}

#[test]
fn one_order_can_win_both_goals() {
    let slots = json!([item(1, "bone_club", 2), {"kind": "multicast"}]);
    let setup = typed_setup(&setup(&slots));
    let result = finish(&setup, &score(&setup, 0, 100).candidates);
    assert_ne!(result.best_total.layout, 0);
    assert_eq!(result.best_opening, result.best_total);
    assert_eq!(result.best_total.items[0].slot, 1);
    assert_all_like_a_batch(&setup, &result);
}

#[test]
fn a_tower_that_falls_early_has_equal_values() {
    for (speed, cutoff) in [(1, 1800), (2, 900)] {
        let slots =
            json!([item(1, "bone_club", 1), item(2, "amethyst_bow", 1), {"kind": "multicast"}]);
        let mut setup = typed_setup(&setup(&slots));
        setup.speed = speed;
        setup.player.max_hp = 1.0;
        assert!(trace(&setup, 0).ticks < cutoff);
        let result = finish(&setup, &score(&setup, 0, 100).candidates);
        assert_eq!(result.best_opening, result.best_total);
        for placement in [&result.current, &result.best_total] {
            assert!(placement.total_damage > 0.0);
            assert_eq!(placement.opening_damage, placement.total_damage);
        }
        assert_all_like_a_batch(&setup, &result);
    }
}

/// The Oak loses HP on the last tick that counts and on the one after it.
#[test]
fn the_opening_ends_after_thirty_seconds_of_game_time() {
    for (speed, cutoff) in [(1u8, 1800u32), (2, 900)] {
        let late = f64::from(cutoff + 1) * f64::from(speed) / 60.0;
        let club = |id, cooldown: f64| {
            json!({"item": {"id": id, "item": "bone_club",
                "stats": {"cooldown": cooldown, "crit": 0}}})
        };
        let mut setup = typed_setup(&setup(&json!([club(1, 3.0), club(2, late)])));
        setup.speed = speed;
        let trace = trace(&setup, 0);
        assert!(trace.ticks > cutoff + 1);
        let at = |tick| lost(&trace, tick);
        assert!(at(cutoff - 1) < at(cutoff), "speed {speed}");
        assert!(at(cutoff) < at(cutoff + 1), "speed {speed}");

        let current = finish(&setup, &[]).current;
        assert_eq!(current.opening_damage, at(cutoff));
        assert_eq!(current.total_damage, -trace.opponent.hp);
        assert_like_a_batch(&setup, &current);
    }
}

#[test]
fn wild_magic_and_packs_match_a_batch() {
    let mut json = setup(&json!([
        item(1, "wild_magic", 0),
        item(2, "bone_club", 1),
        {"kind": "multicast"},
        {"kind": "poison", "value": 7},
    ]));
    json["packs"] = json!(["arcane", "dark"]);
    json["duos"] = json!(true);
    json["speed"] = json!(2);
    json["extra_copies"] = json!([{"item": "goblet", "count": 3}]);
    json["disabled_quirks"] = json!(["early_status_timers_halve_twice"]);
    let mut setup = typed_setup(&json);
    let result = finish(&setup, &score(&setup, 0, 100).candidates);
    assert_all_like_a_batch(&setup, &result);
    let support = run(&json!({"setup": json}), |r| FIGHT.support(r)).unwrap();
    assert_eq!(json!(result.notes), support["notes"]);

    setup.packs.clear();
    let without = finish(&setup, &[]);
    assert_ne!(without.current.total_damage, result.current.total_damage);
    assert_eq!(json!(without.notes[0])["missing"], "packs");
}

#[test]
fn blocks_and_winners_lead_to_the_same_result() {
    let slots = json!([
        item(1, "whetstone", 1),
        item(2, "bone_club", 1),
        item(3, "time_pendant", 0),
        {"kind": "multicast"},
    ]);
    let mut setup = typed_setup(&setup(&slots));
    setup.speed = 2;
    let whole = score(&setup, 0, 1000);
    assert_eq!((whole.layouts, whole.scored), (120, 120));
    assert!((24..=48).contains(&whole.candidates.len()));
    let blocks = [(70, 50), (0, 30), (30, 40)].map(|(from, n)| score(&setup, from, n));
    assert_eq!(blocks[2].scored, 40);
    let joined: Vec<_> = blocks.into_iter().flat_map(|b| b.candidates).collect();
    let all = finish(&setup, &joined);
    assert_eq!(all, finish(&setup, &whole.candidates));

    let (finalists, mut compared) = compare(&setup, &joined, 0);
    assert_eq!(compare(&setup, &whole.candidates, 0).1, compared);
    while compared.len() < finalists as usize {
        compared.extend(compare(&setup, &joined, compared.len() as u32).1);
    }
    assert_eq!(compared.len(), finalists as usize);
    assert!(compared.iter().all(|score| score.layout != 0));
    assert!(compare(&setup, &joined, finalists).1.is_empty());
    let winners = [
        winner(&compared, |s| (s.opening_damage, s.total_damage)),
        winner(&compared, |s| (s.total_damage, s.opening_damage)),
    ];
    assert_eq!(finish(&setup, &winners), all);
}

#[test]
fn the_current_order_wins_a_tie() {
    // Without neighbors and bonuses, a slot only changes when a hit lands, not how much it deals.
    let setup = typed_setup(&setup(&json!([{}, {}, item(1, "bone_club", 1)])));
    let scored = score(&setup, 0, 100);
    assert_eq!(scored.layouts, 6);
    let (_, compared) = compare(&setup, &scored.candidates, 0);
    let result = finish(&setup, &scored.candidates);
    let current = OakScore::from(&result.current);
    for other in &compared {
        assert_eq!(other.opening_damage, current.opening_damage);
        assert_eq!(other.total_damage, current.total_damage);
    }
    assert_eq!(result.best_opening, result.current);
    assert_eq!(result.best_total, result.current);
    assert_eq!(result.current.items[0].slot, 2);
}

#[test]
fn nothing_to_compare_leaves_the_current_order() {
    let result = finish(&growing(), &[]);
    assert_eq!(result.best_opening, result.current);
    assert_eq!(result.best_total, result.current);
    assert_eq!(score(&growing(), 30, 5).scored, 0);
}

#[test]
fn items_turn_only_with_the_encounter() {
    let slots = json!([
        item(1, "time_pendant", 0),
        item(2, "bone_club", 1),
        {},
        {},
        {"kind": "multicast"},
        {"kind": "multicast"},
    ]);
    let mut setup = setup(&slots);
    assert_eq!(score(&typed_setup(&setup), 0, 1).layouts, 30);
    setup["player"]["encounters"] = json!([{"id": "backpack_girl1"}]);
    assert_eq!(score(&typed_setup(&setup), 0, 1).layouts, 30);
    setup["player"]["encounters"] = json!([{"id": "backpack_girl2"}]);
    let setup = typed_setup(&setup);
    let scored = score(&setup, 0, 1000);
    assert!(scored.layouts > 30);
    let result = finish(&setup, &scored.candidates);
    // Both Multicast Slots are in one row, so the pendant has to turn there.
    assert!(result.best_total.items[0].rotation.is_some());
    assert_eq!(result.current.items[0].rotation, None);
    assert_all_like_a_batch(&setup, &result);
}

#[test]
fn a_recorded_position_stays_with_its_slot() {
    let mut setup = growing();
    let before = finish(&setup, &score(&setup, 0, 100).candidates);
    let club = setup.player.slots[1].item.as_mut().unwrap();
    club.position = Some((100.0, 100.0));
    assert_eq!(
        finish(&setup, &score(&setup, 0, 100).candidates).best_opening,
        before.best_opening
    );
}

#[test]
fn oak_errors_have_stable_codes() {
    let good = setup(&json!([item(1, "bone_club", 0)]));
    let score = |setup: &Value, count: u32| {
        let block = json!({"offset": 0, "count": count});
        let request = json!({"setup": setup, "block": block});
        run(&request, |r| PLACER.oak_score(r))
    };
    let finish = |setup: &Value, layout: u32| {
        let candidate = json!({"layout": layout, "opening_damage": 1, "total_damage": 1});
        let request = json!({"setup": setup, "candidates": [candidate]});
        run(&request, |r| PLACER.oak_finish(r))
    };
    assert!(score(&good, 1).is_ok());
    assert_eq!(score(&good, 0), Err(OutOfRange));
    assert!(finish(&good, 5).is_ok());
    assert_eq!(finish(&good, 6), Err(OutOfRange));

    let mut tower = good.clone();
    tower["opponent"] = json!({"type": "tower", "tower": {"max_hp": 100}});
    assert_eq!(score(&tower, 1), Err(InvalidInput));
    assert_eq!(finish(&tower, 0), Err(InvalidInput));
    let request = json!({"setup": tower, "candidates": [], "block": {"offset": 0, "count": 1}});
    let compared = run(&request, |r| PLACER.oak_compare(r));
    assert_eq!(compared, Err(InvalidInput));

    let mut wrong = good.clone();
    wrong["speed"] = json!(3);
    assert_eq!(score(&wrong, 1), Err(OutOfRange));
    wrong = good.clone();
    wrong["disabled_quirks"] = json!(["nothing"]);
    assert_eq!(score(&wrong, 1), Err(UnknownQuirk));
}
