//! Structural and domain validation for [`FightRecord`].

use std::collections::HashSet;

use crate::board::{validate_board, validate_prng};
use crate::check::{Issue, check_observed_finite};
use crate::fight::record::{EventKind, FightRecord, Side, VitalSnapshot};
use crate::fight::ticks::{validate_frame_times, validate_ticks};
use crate::observed::Observed;
use crate::provenance::validate_header;

/// Validates structural and domain invariants of a [`FightRecord`].
pub fn validate_fight(record: &FightRecord) -> Result<(), Vec<Issue>> {
    let mut issues = Vec::new();

    validate_header(&record.header, &mut issues);

    if record.initial.room_speed == 0 {
        issues.push(Issue::new("initial.room_speed", "room_speed must be > 0"));
    }

    if record.initial.speedup != 1 && record.initial.speedup != 2 {
        issues.push(Issue::new(
            "initial.speedup",
            format!("speedup must be 1 or 2, found {}", record.initial.speedup),
        ));
    }

    if record.initial.day == Observed::Observed(0) {
        issues.push(Issue::new("initial.day", "the first day is 1"));
    }

    if let Observed::Observed(carry) = record.initial.particle_carry
        && !(0.0..1.0).contains(&carry)
    {
        issues.push(Issue::new(
            "initial.particle_carry",
            format!("must be from 0 to below 1, found {carry}"),
        ));
    }

    validate_frame_times(&record.initial.frame_times, &mut issues);
    validate_prng("initial.prng", &record.initial.prng, &mut issues);
    validate_board("initial.player", &record.initial.player, &mut issues);
    crate::board::validate_board_with_hp_rule(
        "initial.opponent",
        &record.initial.opponent,
        record.initial.is_oak(),
        &mut issues,
    );

    let instance_ids = validate_instance_ids(record, &mut issues);
    validate_ticks(&record.ticks, &instance_ids, &mut issues);

    let events = record.events();
    let mut prev_key: Option<(u32, u32)> = None;
    for (idx, event) in events.iter().enumerate() {
        let key = (event.tick, event.order);
        if let Some(prev) = prev_key
            && key <= prev
        {
            issues.push(Issue::new(
                format!("events[{idx}]"),
                format!(
                    "(tick, order) must be strictly increasing: previous {:?}, current {:?}",
                    prev, key
                ),
            ));
        }
        prev_key = Some(key);

        if let Observed::Observed(cursor) = event.prng_cursor
            && cursor >= 16
        {
            issues.push(Issue::new(
                format!("events[{idx}].prng_cursor"),
                format!("PRNG cursor must be < 16, found {cursor}"),
            ));
        }

        if let EventKind::PrngCheckpoint {
            cursor: Observed::Observed(cursor),
            ..
        } = event.kind
            && cursor >= 16
        {
            issues.push(Issue::new(
                format!("events[{idx}].kind.cursor"),
                format!("PRNG checkpoint cursor must be < 16, found {cursor}"),
            ));
        }

        validate_vitals(&format!("events[{idx}].before"), &event.before, &mut issues);
        validate_vitals(&format!("events[{idx}].after"), &event.after, &mut issues);
        validate_event_kind_floats(&format!("events[{idx}].kind"), &event.kind, &mut issues);
    }

    if let Observed::Observed(final_tick) = record.outcome.final_tick {
        let last_ticks = [
            ("event", events.last().map(|event| event.tick)),
            ("sampled", record.ticks.last().map(|sample| sample.tick)),
        ];
        for (kind, last) in last_ticks {
            if let Some(last) = last
                && final_tick < last
            {
                issues.push(Issue::new(
                    "outcome.final_tick",
                    format!("final_tick ({final_tick}) is earlier than last {kind} tick ({last})"),
                ));
            }
        }
    }

    check_observed_finite("outcome.player_hp", record.outcome.player_hp, &mut issues);
    check_observed_finite(
        "outcome.player_shield",
        record.outcome.player_shield,
        &mut issues,
    );
    check_observed_finite(
        "outcome.opponent_hp",
        record.outcome.opponent_hp,
        &mut issues,
    );
    check_observed_finite(
        "outcome.opponent_shield",
        record.outcome.opponent_shield,
        &mut issues,
    );

    validate_item_results(record, &mut issues);

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

/// Events and item results refer to items by ID, so it must be set and unique across both
/// towers. Returns all IDs.
fn validate_instance_ids(record: &FightRecord, issues: &mut Vec<Issue>) -> HashSet<u64> {
    let mut seen = HashSet::new();
    let boards = [
        ("player", &record.initial.player),
        ("opponent", &record.initial.opponent),
    ];
    for (side, board) in boards {
        for (idx, item) in board.items.iter().enumerate() {
            if item.instance_id == 0 || !seen.insert(item.instance_id) {
                issues.push(Issue::new(
                    format!("initial.{side}.items[{idx}].instance_id"),
                    format!("instance ID {} is 0 or a duplicate", item.instance_id),
                ));
            }
        }
    }
    seen
}

fn validate_item_results(record: &FightRecord, issues: &mut Vec<Issue>) {
    let mut seen = HashSet::new();
    for (idx, result) in record.outcome.items.iter().enumerate() {
        let prefix = format!("outcome.items[{idx}]");
        let items = match result.side {
            Side::Player => record.initial.player.items.as_slice(),
            Side::Opponent => record.initial.opponent.items.as_slice(),
            Side::Both | Side::Environment => &[],
        };
        let id = result.instance_id;
        if !items.iter().any(|item| item.instance_id == id) {
            issues.push(Issue::new(
                format!("{prefix}.instance_id"),
                format!("no item {id} on side {}", result.side),
            ));
        } else if !seen.insert(id) {
            issues.push(Issue::new(
                format!("{prefix}.instance_id"),
                format!("duplicate result for item {id}"),
            ));
        }
        for (name, value) in [
            ("damage", result.damage),
            ("shield", result.shield),
            ("heal", result.heal),
        ] {
            check_observed_finite(format!("{prefix}.{name}"), value, issues);
        }
    }
}

fn validate_vitals(prefix: &str, vitals: &VitalSnapshot, issues: &mut Vec<Issue>) {
    check_observed_finite(format!("{prefix}.player_hp"), vitals.player_hp, issues);
    check_observed_finite(
        format!("{prefix}.player_shield"),
        vitals.player_shield,
        issues,
    );
    check_observed_finite(format!("{prefix}.opponent_hp"), vitals.opponent_hp, issues);
    check_observed_finite(
        format!("{prefix}.opponent_shield"),
        vitals.opponent_shield,
        issues,
    );
}

fn validate_event_kind_floats(prefix: &str, kind: &EventKind, issues: &mut Vec<Issue>) {
    match kind {
        EventKind::ProjectileSpawn { damage, .. } => {
            check_observed_finite(format!("{prefix}.damage"), *damage, issues);
        }
        EventKind::ProjectileImpact {
            damage,
            shield_absorbed,
            ..
        } => {
            check_observed_finite(format!("{prefix}.damage"), *damage, issues);
            check_observed_finite(
                format!("{prefix}.shield_absorbed"),
                *shield_absorbed,
                issues,
            );
        }
        EventKind::DirectDamage {
            amount,
            shield_absorbed,
            ..
        } => {
            check_observed_finite(format!("{prefix}.amount"), *amount, issues);
            check_observed_finite(
                format!("{prefix}.shield_absorbed"),
                *shield_absorbed,
                issues,
            );
        }
        EventKind::StatusApply { stacks, .. } => {
            check_observed_finite(format!("{prefix}.stacks"), *stacks, issues);
        }
        EventKind::StatusTick { stacks, amount, .. } => {
            check_observed_finite(format!("{prefix}.stacks"), *stacks, issues);
            check_observed_finite(format!("{prefix}.amount"), *amount, issues);
        }
        EventKind::Heal { amount, .. } | EventKind::ShieldGain { amount, .. } => {
            check_observed_finite(format!("{prefix}.amount"), *amount, issues);
        }
        EventKind::Cleanse { stacks_removed, .. } => {
            check_observed_finite(format!("{prefix}.stacks_removed"), *stacks_removed, issues);
        }
        EventKind::SuddenDeathTick { damage, .. } => {
            check_observed_finite(format!("{prefix}.damage"), *damage, issues);
        }
        EventKind::Custom { value, .. } => {
            check_observed_finite(format!("{prefix}.value"), *value, issues);
        }
        EventKind::Trigger { .. }
        | EventKind::Multicast { .. }
        | EventKind::PrngCheckpoint { .. }
        | EventKind::Death { .. } => {}
    }
}
