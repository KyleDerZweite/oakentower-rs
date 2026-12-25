//! Structural and domain validation for [`FightRecord`].

use crate::board::{validate_board, validate_prng};
use crate::check::{Issue, check_observed_finite};
use crate::fight::record::{EventKind, FightRecord, VitalSnapshot};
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

    validate_prng("initial.prng", &record.initial.prng, &mut issues);
    validate_board("initial.player", &record.initial.player, &mut issues);
    validate_board("initial.opponent", &record.initial.opponent, &mut issues);

    let mut prev_key: Option<(u32, u32)> = None;
    for (idx, event) in record.events.iter().enumerate() {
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

    if let (Observed::Observed(final_tick), Some(last_event)) =
        (record.outcome.final_tick, record.events.last())
        && final_tick < last_event.tick
    {
        issues.push(Issue::new(
            "outcome.final_tick",
            format!(
                "final_tick ({final_tick}) is earlier than last event tick ({})",
                last_event.tick
            ),
        ));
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

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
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
