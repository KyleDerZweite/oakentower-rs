use std::collections::HashSet;
use std::fmt;

use oakentower_model::SLOT_COUNT;

use crate::board::{BoardSnapshot, RecordedStats};
use crate::format::OTFR_FORMAT_VERSION;
use crate::metadata::Observed;
use crate::record::{CombatFixture, EventKind, VitalSnapshot};

/// Structural or semantic validation issue found in a [`CombatFixture`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    pub field: String,
    pub message: String,
}

impl ValidationIssue {
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ValidationIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// Validates structural and domain invariants of a [`CombatFixture`].
pub fn validate_fixture(fixture: &CombatFixture) -> Result<(), Vec<ValidationIssue>> {
    let mut issues = Vec::new();

    if fixture.header.format_version != OTFR_FORMAT_VERSION {
        issues.push(ValidationIssue::new(
            "header.format_version",
            format!(
                "expected {OTFR_FORMAT_VERSION}, found {}",
                fixture.header.format_version
            ),
        ));
    }

    if fixture.header.game_version.trim().is_empty() {
        issues.push(ValidationIssue::new(
            "header.game_version",
            "game_version must not be empty",
        ));
    }

    if fixture.initial.room_speed == 0 {
        issues.push(ValidationIssue::new(
            "initial.room_speed",
            "room_speed must be > 0",
        ));
    }

    if fixture.initial.speedup != 1 && fixture.initial.speedup != 2 {
        issues.push(ValidationIssue::new(
            "initial.speedup",
            format!("speedup must be 1 or 2, found {}", fixture.initial.speedup),
        ));
    }

    if let Observed::Observed(cursor) = fixture.initial.prng.cursor
        && cursor >= 16
    {
        issues.push(ValidationIssue::new(
            "initial.prng.cursor",
            format!("PRNG cursor must be < 16, found {cursor}"),
        ));
    }

    validate_board("initial.player", &fixture.initial.player, &mut issues);
    validate_board("initial.opponent", &fixture.initial.opponent, &mut issues);

    let mut prev_key: Option<(u32, u32)> = None;
    for (idx, event) in fixture.events.iter().enumerate() {
        let key = (event.tick, event.order);
        if let Some(prev) = prev_key
            && key <= prev
        {
            issues.push(ValidationIssue::new(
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
            issues.push(ValidationIssue::new(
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
            issues.push(ValidationIssue::new(
                format!("events[{idx}].kind.cursor"),
                format!("PRNG checkpoint cursor must be < 16, found {cursor}"),
            ));
        }

        validate_vitals(&format!("events[{idx}].before"), &event.before, &mut issues);
        validate_vitals(&format!("events[{idx}].after"), &event.after, &mut issues);
        validate_event_kind_floats(&format!("events[{idx}].kind"), &event.kind, &mut issues);
    }

    if let (Observed::Observed(final_tick), Some(last_event)) =
        (fixture.outcome.final_tick, fixture.events.last())
        && final_tick < last_event.tick
    {
        issues.push(ValidationIssue::new(
            "outcome.final_tick",
            format!(
                "final_tick ({final_tick}) is earlier than last event tick ({})",
                last_event.tick
            ),
        ));
    }

    check_observed_finite("outcome.player_hp", fixture.outcome.player_hp, &mut issues);
    check_observed_finite(
        "outcome.player_shield",
        fixture.outcome.player_shield,
        &mut issues,
    );
    check_observed_finite(
        "outcome.opponent_hp",
        fixture.outcome.opponent_hp,
        &mut issues,
    );
    check_observed_finite(
        "outcome.opponent_shield",
        fixture.outcome.opponent_shield,
        &mut issues,
    );

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

fn validate_board(prefix: &str, board: &BoardSnapshot, issues: &mut Vec<ValidationIssue>) {
    check_finite(&format!("{prefix}.hp"), board.hp, issues);
    check_finite(&format!("{prefix}.max_hp"), board.max_hp, issues);
    check_finite(&format!("{prefix}.shield"), board.shield, issues);

    if board.max_hp.is_finite() && board.max_hp < 0.0 {
        issues.push(ValidationIssue::new(
            format!("{prefix}.max_hp"),
            format!("max_hp must be >= 0, found {}", board.max_hp),
        ));
    }
    if board.shield.is_finite() && board.shield < 0.0 {
        issues.push(ValidationIssue::new(
            format!("{prefix}.shield"),
            format!("shield must be >= 0, found {}", board.shield),
        ));
    }

    let shock_field = format!("{prefix}.shock_damage");
    check_observed_finite(&shock_field, board.shock_damage, issues);
    if let Observed::Observed(damage) = board.shock_damage
        && damage < 0.0
    {
        issues.push(ValidationIssue::new(
            shock_field,
            format!("shock_damage must be >= 0, found {damage}"),
        ));
    }

    let mut seen_slots = HashSet::new();
    for (idx, slot) in board.slots.iter().enumerate() {
        check_slot(&format!("{prefix}.slots[{idx}].index"), slot.index, issues);
        if !seen_slots.insert(slot.index) {
            issues.push(ValidationIssue::new(
                format!("{prefix}.slots[{idx}].index"),
                format!("duplicate slot index {}", slot.index),
            ));
        }
        check_observed_finite(&format!("{prefix}.slots[{idx}].stat"), slot.stat, issues);
        if let Observed::Observed((x, y)) = slot.position {
            check_finite(&format!("{prefix}.slots[{idx}].position.x"), x, issues);
            check_finite(&format!("{prefix}.slots[{idx}].position.y"), y, issues);
        }
    }

    for (idx, item) in board.items.iter().enumerate() {
        let item_prefix = format!("{prefix}.items[{idx}]");
        check_slot(
            &format!("{item_prefix}.slot_index"),
            item.slot_index,
            issues,
        );
        check_finite(&format!("{item_prefix}.cooldown"), item.cooldown, issues);
        check_finite(
            &format!("{item_prefix}.base_cooldown"),
            item.base_cooldown,
            issues,
        );
        if item.base_cooldown.is_finite() && item.base_cooldown < 0.0 {
            issues.push(ValidationIssue::new(
                format!("{item_prefix}.base_cooldown"),
                format!("base_cooldown must be >= 0, found {}", item.base_cooldown),
            ));
        }
        check_finite(&format!("{item_prefix}.damage"), item.damage, issues);
        check_finite(
            &format!("{item_prefix}.crit_percent"),
            item.crit_percent,
            issues,
        );
        if let Observed::Observed((x, y)) = item.position {
            check_finite(&format!("{item_prefix}.position.x"), x, issues);
            check_finite(&format!("{item_prefix}.position.y"), y, issues);
        }
        for key in RecordedStats::KEYS {
            check_observed_finite(
                &format!("{item_prefix}.stats.{key}"),
                item.stat(key),
                issues,
            );
        }
        for (tag_idx, tag) in item.extra_tags.iter().enumerate() {
            check_finite(
                &format!("{item_prefix}.extra_tags[{tag_idx}].value"),
                tag.value,
                issues,
            );
        }
    }
}

fn validate_vitals(prefix: &str, vitals: &VitalSnapshot, issues: &mut Vec<ValidationIssue>) {
    check_observed_finite(&format!("{prefix}.player_hp"), vitals.player_hp, issues);
    check_observed_finite(
        &format!("{prefix}.player_shield"),
        vitals.player_shield,
        issues,
    );
    check_observed_finite(&format!("{prefix}.opponent_hp"), vitals.opponent_hp, issues);
    check_observed_finite(
        &format!("{prefix}.opponent_shield"),
        vitals.opponent_shield,
        issues,
    );
}

fn validate_event_kind_floats(prefix: &str, kind: &EventKind, issues: &mut Vec<ValidationIssue>) {
    match kind {
        EventKind::ProjectileSpawn { damage, .. } => {
            check_observed_finite(&format!("{prefix}.damage"), *damage, issues);
        }
        EventKind::ProjectileImpact {
            damage,
            shield_absorbed,
            ..
        } => {
            check_observed_finite(&format!("{prefix}.damage"), *damage, issues);
            check_observed_finite(
                &format!("{prefix}.shield_absorbed"),
                *shield_absorbed,
                issues,
            );
        }
        EventKind::DirectDamage {
            amount,
            shield_absorbed,
            ..
        } => {
            check_observed_finite(&format!("{prefix}.amount"), *amount, issues);
            check_observed_finite(
                &format!("{prefix}.shield_absorbed"),
                *shield_absorbed,
                issues,
            );
        }
        EventKind::StatusApply { stacks, .. } => {
            check_observed_finite(&format!("{prefix}.stacks"), *stacks, issues);
        }
        EventKind::StatusTick { stacks, amount, .. } => {
            check_observed_finite(&format!("{prefix}.stacks"), *stacks, issues);
            check_observed_finite(&format!("{prefix}.amount"), *amount, issues);
        }
        EventKind::Heal { amount, .. } | EventKind::ShieldGain { amount, .. } => {
            check_observed_finite(&format!("{prefix}.amount"), *amount, issues);
        }
        EventKind::Cleanse { stacks_removed, .. } => {
            check_observed_finite(&format!("{prefix}.stacks_removed"), *stacks_removed, issues);
        }
        EventKind::SuddenDeathTick { damage, .. } => {
            check_observed_finite(&format!("{prefix}.damage"), *damage, issues);
        }
        EventKind::Custom { value, .. } => {
            check_observed_finite(&format!("{prefix}.value"), *value, issues);
        }
        EventKind::Trigger { .. }
        | EventKind::Multicast { .. }
        | EventKind::PrngCheckpoint { .. }
        | EventKind::Death { .. } => {}
    }
}

/// Slots count row by row from 0 (top left) to 5 (bottom right) on each side.
fn check_slot(field: &str, index: u16, issues: &mut Vec<ValidationIssue>) {
    if index >= SLOT_COUNT {
        issues.push(ValidationIssue::new(
            field,
            format!("slot index must be 0 to 5, found {index}"),
        ));
    }
}

fn check_finite(field: &str, value: f64, issues: &mut Vec<ValidationIssue>) {
    if !value.is_finite() {
        issues.push(ValidationIssue::new(
            field,
            format!("value must be finite, found {value}"),
        ));
    }
}

fn check_observed_finite(field: &str, value: Observed<f64>, issues: &mut Vec<ValidationIssue>) {
    if let Observed::Observed(v) = value {
        check_finite(field, v, issues);
    }
}
