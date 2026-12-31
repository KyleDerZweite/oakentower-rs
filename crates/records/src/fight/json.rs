//! Lightweight JSON fight observation loader and [`FightRecord`] adapter.
//!
//! Fight observations capture pre-fight starting boards (`start_hp`, `slots`) and post-fight
//! outcomes (`end_hp`, optional `winner` / `end_shield` / per-item `stats`) from manual or OCR
//! recordings. See `docs/internals/03_fixtures.md` and `data/schema/fixture.schema.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use oakentower_model::{Rotation, SLOT_COUNT};
use serde::{Deserialize, Serialize};

use crate::board::{BoardSnapshot, EncounterChoice, ItemSnapshot, PrngSnapshot, SlotSnapshot};
use crate::fight::record::{
    FightRecord, FinalState, InitialState, ItemResult, OutcomeWinner, Side,
};
use crate::fight::validate::validate_fight;
use crate::observed::Observed;
use crate::provenance::{BuildHeader, CaptureSource};

/// Current supported fight observation JSON schema version.
pub const OBSERVATION_SCHEMA_VERSION: u32 = 1;

/// Default simulation room speed when not recorded in an observation.
const DEFAULT_ROOM_SPEED: u32 = 60;

/// How a fight observation was collected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationSource {
    Manual,
    Ocr,
}

/// Optional observed winner in a fight observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationWinner {
    Player,
    Opponent,
    Draw,
}

impl From<ObservationWinner> for OutcomeWinner {
    fn from(value: ObservationWinner) -> Self {
        match value {
            ObservationWinner::Player => Self::Player,
            ObservationWinner::Opponent => Self::Opponent,
            ObservationWinner::Draw => Self::Draw,
        }
    }
}

/// Provenance and game-setting metadata for a fight observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationMeta {
    pub game_version: String,
    #[serde(default)]
    pub speedup: Option<u8>,
    /// Game frame rate (ticks per second) during the fight. Defaults to 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
    #[serde(default)]
    pub day: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encounter: Option<String>,
    /// Slugs of the item packs in this run. Wild Magic needs them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packs: Option<Vec<String>>,
    pub source: ObservationSource,
    #[serde(default)]
    pub notes: Option<String>,
}

/// Pre-fight item state in a single board slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedItem {
    pub slug: String,
    pub tier: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_tags: Option<Vec<String>>,
    #[serde(default)]
    pub cooldown: Option<f64>,
    #[serde(default)]
    pub damage: Option<f64>,
    #[serde(default)]
    pub crit_percent: Option<f64>,
    /// Price the item is bought for. Midas' Goblet needs it.
    #[serde(default)]
    pub buy_price: Option<f64>,
    /// Facing direction when the item has been rotated.
    #[serde(default)]
    pub rotation: Option<ObservedRotation>,
    #[serde(default)]
    pub debuffs: Option<BTreeMap<String, f64>>,
}

/// Facing direction of a rotated item in a JSON fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObservedRotation {
    Up,
    Right,
    Down,
    Left,
}

impl From<ObservedRotation> for Rotation {
    fn from(r: ObservedRotation) -> Self {
        match r {
            ObservedRotation::Up => Rotation::Up,
            ObservedRotation::Right => Rotation::Right,
            ObservedRotation::Down => Rotation::Down,
            ObservedRotation::Left => Rotation::Left,
        }
    }
}

/// Optional post-fight summary stats for a single board slot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedItemStats {
    #[serde(default)]
    pub triggers: Option<u32>,
    #[serde(default)]
    pub total_damage: Option<f64>,
    #[serde(default)]
    pub total_shield: Option<f64>,
    #[serde(default)]
    pub total_heal: Option<f64>,
}

/// A single slot on a combatant's board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedSlot {
    pub slot_index: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stat: Option<f64>,
    #[serde(default)]
    pub slot_kind: Option<String>,
    #[serde(default)]
    pub item: Option<ObservedItem>,
    #[serde(default)]
    pub stats: Option<ObservedItemStats>,
}

/// Pre-fight board and post-fight vitals for one side of a fight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedSide {
    pub start_hp: f64,
    pub end_hp: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_shield: Option<f64>,
    #[serde(default)]
    pub end_shield: Option<f64>,
    /// Damage of each Shock trigger this side causes.
    #[serde(default)]
    pub shock_damage: Option<f64>,
    /// Level of the tower. Moon Knife needs it.
    #[serde(default)]
    pub level: Option<u16>,
    #[serde(default)]
    pub perks: Vec<String>,
    pub slots: Vec<ObservedSlot>,
}

/// Marks a fixture that the simulator is known not to reproduce yet.
///
/// A marked fixture is allowed to differ in the fixture gate, but the gate still
/// requires the difference to exist. Once the simulator reproduces the fight, the
/// marker becomes stale and the fixture must be reclassified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownDifference {
    /// Short explanation of the remaining difference.
    pub reason: String,
    /// Public issue tracking the gap, for example `7`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<u64>,
}

/// Top-level fight observation JSON record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FightObservation {
    pub schema_version: u32,
    pub meta: ObservationMeta,
    #[serde(default)]
    pub winner: Option<ObservationWinner>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    pub player: ObservedSide,
    pub opponent: ObservedSide,
    /// Present when this recording is a tracked, still-unresolved difference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_difference: Option<KnownDifference>,
}

/// Fallback item stats supplied by an external resolver (such as a catalog) when
/// an observation omits `cooldown`, `damage`, or `crit_percent`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ResolvedItemDefaults {
    pub cooldown: f64,
    pub damage: f64,
    pub crit_percent: f64,
}

/// Normalizes a game version string into the canonical `vX.Y.Z.W` (or `vX.Y.Z`)
/// format matching `GAME_VERSION`.
///
/// Accepts both canonical leading-`v` strings (such as `v0.6.5.6`) and legacy
/// unprefixed strings (such as `0.6.5.6`), returning the canonical `v`-prefixed
/// spelling. Rejects empty or malformed version strings.
pub fn normalize_game_version(version: &str) -> Result<String, String> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return Err("meta.game_version must not be empty".to_owned());
    }
    let body = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let parts: Vec<&str> = body.split('.').collect();
    if !(3..=4).contains(&parts.len())
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(format!(
            "invalid meta.game_version {version:?} (expected canonical vX.Y.Z.W format)"
        ));
    }
    Ok(format!("v{body}"))
}

impl FightObservation {
    /// Parses a [`FightObservation`] from a JSON string and normalizes `meta.game_version`
    /// to the canonical `vX.Y.Z.W` format.
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        let mut observation: Self =
            serde_json::from_str(json).map_err(|e| format!("invalid fixture JSON: {e}"))?;
        observation.validate()?;
        observation.meta.game_version = normalize_game_version(&observation.meta.game_version)?;
        Ok(observation)
    }

    /// Reads and parses a [`FightObservation`] from a JSON file path.
    pub fn from_path(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("{}: failed to read fixture: {e}", path.display()))?;
        Self::from_json_str(&raw).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Returns `true` when this observation's `meta.game_version` matches `game_version`
    /// after canonical `vX.Y.Z.W` normalization.
    pub fn matches_game_version(&self, game_version: &str) -> bool {
        match (
            normalize_game_version(&self.meta.game_version),
            normalize_game_version(game_version),
        ) {
            (Ok(left), Ok(right)) => left == right,
            _ => false,
        }
    }

    /// Validates core schema invariants.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != OBSERVATION_SCHEMA_VERSION {
            return Err(format!(
                "unsupported fixture schema_version {} (expected {OBSERVATION_SCHEMA_VERSION})",
                self.schema_version
            ));
        }
        normalize_game_version(&self.meta.game_version)?;
        if let Some(speedup) = self.meta.speedup
            && speedup != 1
            && speedup != 2
        {
            return Err(format!("invalid meta.speedup {speedup} (expected 1 or 2)"));
        }
        if self.meta.packs.iter().flatten().any(String::is_empty) {
            return Err("meta.packs must not contain empty slugs".to_owned());
        }
        if self.meta.day == Some(0) {
            return Err("meta.day must be at least 1".to_owned());
        }
        if let Some(duration) = self.duration_sec
            && duration < 0.0
        {
            return Err("duration_sec must be non-negative".to_owned());
        }
        if let Some(known) = &self.known_difference {
            if known.reason.trim().is_empty() {
                return Err("known_difference.reason must not be empty".to_owned());
            }
            if known.issue == Some(0) {
                return Err("known_difference.issue must be at least 1".to_owned());
            }
        }
        let oak = match self.meta.encounter.as_deref() {
            None | Some("pvp") => false,
            Some("the_oak") => true,
            Some(_) => return Err("meta.encounter must be pvp or the_oak".into()),
        };
        validate_side("player", &self.player, false)?;
        validate_side("opponent", &self.opponent, oak)?;
        Ok(())
    }

    /// Converts this observation into a [`FightRecord`] without an external catalog.
    ///
    /// Omitted `cooldown`, `damage`, and `crit_percent` item fields become `0.0`.
    /// Use [`Self::to_fight_record_with`] to supply catalog-resolved defaults.
    pub fn to_fight_record(&self) -> Result<FightRecord, String> {
        self.to_fight_record_with(|_, _| None)
    }

    /// Converts this observation into a [`FightRecord`], resolving omitted
    /// `cooldown` / `damage` / `crit_percent` item fields via `resolve_defaults(slug, tier)`.
    pub fn to_fight_record_with<F>(&self, mut resolve_defaults: F) -> Result<FightRecord, String>
    where
        F: FnMut(&str, u8) -> Option<ResolvedItemDefaults>,
    {
        self.validate()?;

        let reserved: std::collections::HashSet<_> = self
            .player
            .slots
            .iter()
            .chain(&self.opponent.slots)
            .filter_map(|slot| slot.item.as_ref()?.instance_id)
            .collect();
        let mut next_instance_id = (1u64..).filter(|id| !reserved.contains(id));
        let player_board =
            side_to_board(&self.player, &mut next_instance_id, &mut resolve_defaults);
        let opponent_board =
            side_to_board(&self.opponent, &mut next_instance_id, &mut resolve_defaults);

        let mut items = item_results(Side::Player, &self.player, &player_board);
        items.extend(item_results(
            Side::Opponent,
            &self.opponent,
            &opponent_board,
        ));

        let source_tag = match self.meta.source {
            ObservationSource::Manual => "manual",
            ObservationSource::Ocr => "ocr",
        };
        let notes = match self.meta.notes.as_deref() {
            Some(n) if !n.trim().is_empty() => format!("fixture:{source_tag} | {n}"),
            _ => format!("fixture:{source_tag}"),
        };
        // OTFR only distinguishes Recorded / ManualObservation / Synthetic; both manual and
        // OCR observations keep their source tag in `notes`.
        let capture_source = CaptureSource::ManualObservation;
        let prng = PrngSnapshot::default();
        let canonical_version = normalize_game_version(&self.meta.game_version)?;

        let record = FightRecord {
            header: BuildHeader {
                game_version: canonical_version,
                build_digest: [0u8; 32],
                capture_source,
                captured_at_unix_ms: 0,
                match_id: String::new(),
                notes,
            },
            initial: InitialState {
                room_speed: self.meta.fps.unwrap_or(DEFAULT_ROOM_SPEED),
                speedup: self.meta.speedup.unwrap_or(1),
                day: Observed::from_option(self.meta.day),
                encounter_kind: Observed::Observed(
                    self.meta.encounter.as_deref().unwrap_or("pvp").to_owned(),
                ),
                packs: Observed::from_option(
                    self.meta.packs.clone().filter(|packs| !packs.is_empty()),
                ),
                prng,
                frame_times: Vec::new(),
                player: player_board,
                opponent: opponent_board,
                particle_carry: Observed::Unavailable,
            },
            events: Observed::Unavailable,
            outcome: FinalState {
                winner: Observed::from_option(self.winner.map(OutcomeWinner::from)),
                final_tick: Observed::Unavailable,
                tie_breaker_used: Observed::Unavailable,
                player_hp: Observed::Observed(self.player.end_hp),
                player_shield: Observed::from_option(self.player.end_shield),
                opponent_hp: Observed::Observed(self.opponent.end_hp),
                opponent_shield: Observed::from_option(self.opponent.end_shield),
                items,
            },
            ticks: Vec::new(),
        };
        validate_fight(&record).map_err(|issues| {
            let issues: Vec<String> = issues.iter().map(ToString::to_string).collect();
            format!("fixture validation failed: {}", issues.join("; "))
        })?;
        Ok(record)
    }
}

fn validate_side(name: &str, side: &ObservedSide, allow_zero: bool) -> Result<(), String> {
    if !side.start_hp.is_finite() || side.start_hp < 0.0 || (!allow_zero && side.start_hp == 0.0) {
        let bound = if allow_zero {
            "non-negative"
        } else {
            "positive"
        };
        return Err(format!("{name}.start_hp must be finite and {bound}"));
    }
    if !side.end_hp.is_finite() {
        return Err(format!("{name}.end_hp must be finite"));
    }
    if side.start_shield.is_some_and(|v| !v.is_finite() || v < 0.0) {
        return Err(format!(
            "{name}.start_shield must be finite and non-negative"
        ));
    }
    if side.end_shield.is_some_and(|v| v < 0.0) {
        return Err(format!("{name}.end_shield must be non-negative"));
    }
    if side.shock_damage.is_some_and(|v| v < 0.0) {
        return Err(format!("{name}.shock_damage must be non-negative"));
    }
    for slot in &side.slots {
        if slot.slot_index >= SLOT_COUNT {
            return Err(format!(
                "{name}: slot_index {} is out of range (expected 0..=5)",
                slot.slot_index
            ));
        }
        if let Some(item) = &slot.item {
            if item.buy_price.is_some_and(|v| v < 0.0) {
                return Err(format!(
                    "{name}.slots[{}].item.buy_price must be non-negative",
                    slot.slot_index
                ));
            }
            if !(1..=4).contains(&item.tier) {
                return Err(format!(
                    "{name}.slots[{}].item.tier {} is out of range (expected 1..=4)",
                    slot.slot_index, item.tier
                ));
            }
            if item.cooldown.is_some_and(|v| v < 0.0) {
                return Err(format!(
                    "{name}.slots[{}].item.cooldown must be non-negative",
                    slot.slot_index
                ));
            }
            if item.damage.is_some_and(|v| v < 0.0) {
                return Err(format!(
                    "{name}.slots[{}].item.damage must be non-negative",
                    slot.slot_index
                ));
            }
            if item.crit_percent.is_some_and(|v| v < 0.0) {
                return Err(format!(
                    "{name}.slots[{}].item.crit_percent must be non-negative",
                    slot.slot_index
                ));
            }
        }
        if let Some(stats) = &slot.stats {
            for (field, value) in [
                ("total_damage", stats.total_damage),
                ("total_shield", stats.total_shield),
                ("total_heal", stats.total_heal),
            ] {
                if value.is_some_and(|v| v < 0.0) {
                    return Err(format!(
                        "{name}.slots[{}].stats.{field} must be non-negative",
                        slot.slot_index
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Post-fight totals of the items on `board`, which was built from `side`.
fn item_results(side: Side, observed: &ObservedSide, board: &BoardSnapshot) -> Vec<ItemResult> {
    let slots = observed.slots.iter().filter(|slot| slot.item.is_some());
    slots
        .zip(&board.items)
        .filter_map(|(slot, item)| {
            let stats = slot.stats.as_ref()?;
            Some(ItemResult {
                side,
                instance_id: item.instance_id,
                triggers: stats.triggers.into(),
                damage: stats.total_damage.into(),
                shield: stats.total_shield.into(),
                heal: stats.total_heal.into(),
            })
        })
        .collect()
}

fn side_to_board<F>(
    side: &ObservedSide,
    next_instance_id: &mut impl Iterator<Item = u64>,
    resolve_defaults: &mut F,
) -> BoardSnapshot
where
    F: FnMut(&str, u8) -> Option<ResolvedItemDefaults>,
{
    let mut slots = Vec::with_capacity(side.slots.len());
    let mut items = Vec::new();

    for slot in &side.slots {
        slots.push(SlotSnapshot {
            index: slot.slot_index,
            slot_kind: Observed::from_option(slot.slot_kind.clone()),
            stat: slot.stat.into(),
            ..SlotSnapshot::default()
        });

        if let Some(item) = &slot.item {
            let instance_id = item
                .instance_id
                .unwrap_or_else(|| next_instance_id.next().expect("unbounded ID sequence"));

            let defaults = resolve_defaults(&item.slug, item.tier);

            let cooldown = item
                .cooldown
                .or_else(|| defaults.map(|d| d.cooldown))
                .unwrap_or(0.0);
            let damage = item
                .damage
                .or_else(|| defaults.map(|d| d.damage))
                .unwrap_or(0.0);
            let crit_percent = item
                .crit_percent
                .or_else(|| defaults.map(|d| d.crit_percent))
                .unwrap_or(0.0);

            let mut snapshot = ItemSnapshot {
                instance_id,
                slug: item.slug.clone(),
                slot_index: slot.slot_index,
                tier: item.tier,
                cooldown,
                base_cooldown: cooldown,
                damage,
                crit_percent,
                rotation: Observed::from_option(item.rotation.map(Into::into)),
                granted_tags: item.granted_tags.clone().into(),
                ..ItemSnapshot::default()
            };
            for (name, &value) in item.debuffs.iter().flatten() {
                snapshot.set_stat(name, value);
            }
            if let Some(price) = item.buy_price {
                snapshot.set_stat("price", price);
            }
            items.push(snapshot);
        }
    }

    BoardSnapshot {
        hp: side.start_hp,
        max_hp: side.start_hp,
        shield: side.start_shield.unwrap_or_default(),
        level: side.level.into(),
        shock_damage: side.shock_damage.into(),
        slots,
        items,
        encounters: Observed::Observed(side.perks.iter().map(EncounterChoice::new).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JSON: &str = r#"{
      "schema_version": 1,
      "meta": {
        "game_version": "v0.6.5.6",
        "speedup": 1,
        "day": 10,
        "source": "ocr",
        "notes": "sample pvp spot check"
      },
      "winner": "player",
      "duration_sec": null,
      "player": {
        "start_hp": 100,
        "end_hp": 40,
        "end_shield": 0,
        "perks": [],
        "slots": [
          {
            "slot_index": 0,
            "slot_kind": null,
            "item": {
              "slug": "iron_sword",
              "tier": 2,
              "cooldown": 1.0,
              "damage": 20.0,
              "debuffs": {}
            },
            "stats": {
              "triggers": 5,
              "total_damage": 100
            }
          }
        ]
      },
      "opponent": {
        "start_hp": 100,
        "end_hp": 0,
        "end_shield": 0,
        "perks": [],
        "slots": [
          {
            "slot_index": 0,
            "slot_kind": null,
            "item": {
              "slug": "fire_staff",
              "tier": 1,
              "cooldown": 1.5,
              "damage": 15.0,
              "debuffs": {
                "poison": 2
              }
            },
            "stats": null
          }
        ]
      }
    }"#;

    #[test]
    fn round_trips_board_bonuses_and_item_order() {
        let mut json: serde_json::Value = serde_json::from_str(SAMPLE_JSON).unwrap();
        json["player"]["start_shield"] = 12.into();
        let slot = &mut json["player"]["slots"][0];
        slot["stat"] = 7.into();
        slot["item"]["granted_tags"] = serde_json::json!(["weapon"]);
        slot["item"]["instance_id"] = 9.into();
        let mut second = slot.clone();
        second["slot_index"] = 1.into();
        second["item"]["instance_id"] = 1.into();
        json["player"]["slots"].as_array_mut().unwrap().push(second);
        let parsed = FightObservation::from_json_str(&json.to_string()).unwrap();
        let restored =
            FightObservation::from_json_str(&serde_json::to_string(&parsed).unwrap()).unwrap();
        assert_eq!(parsed, restored);
        let record = restored.to_fight_record().unwrap();
        let board = &record.initial.player;
        assert_eq!(board.shield, 12.0);
        assert_eq!(board.slots[0].stat, Observed::Observed(7.0));
        assert_eq!(
            board.items[0].granted_tags,
            Observed::Observed(vec!["weapon".to_owned()])
        );
        assert_eq!(board.items[0].instance_id, 9);
        assert_eq!(board.items[1].instance_id, 1);
        assert_eq!(record.initial.opponent.items[0].instance_id, 2);
    }

    #[test]
    fn parses_and_converts_observation_to_fight_record() {
        let parsed = FightObservation::from_json_str(SAMPLE_JSON).expect("valid observation");
        let record = parsed.to_fight_record().expect("convert to fight record");

        assert_eq!(
            record.header.capture_source,
            CaptureSource::ManualObservation
        );
        assert_eq!(record.initial.room_speed, 60);
        assert_eq!(record.initial.speedup, 1);
        assert_eq!(record.initial.day, Observed::Observed(10));
        assert_eq!(record.initial.player.hp, 100.0);
        assert_eq!(record.initial.player.shield, 0.0);
        assert_eq!(record.initial.player.slots[0].stat, Observed::Unavailable);
        assert_eq!(
            record.initial.player.items[0].granted_tags,
            Observed::Unavailable
        );
        assert_eq!(record.initial.player.items[0].instance_id, 1);
        assert_eq!(record.initial.opponent.items[0].instance_id, 2);
        assert_eq!(record.initial.opponent.hp, 100.0);
        assert_eq!(
            record.initial.opponent.items[0].stats.poison,
            Observed::Observed(2.0)
        );
        assert_eq!(record.events, Observed::Unavailable);
        assert_eq!(
            record.outcome.items,
            [ItemResult {
                side: Side::Player,
                instance_id: record.initial.player.items[0].instance_id,
                triggers: Observed::Observed(5),
                damage: Observed::Observed(100.0),
                shield: Observed::Unavailable,
                heal: Observed::Unavailable,
            }]
        );
        assert_eq!(record.outcome.player_hp, Observed::Observed(40.0));
        assert_eq!(record.outcome.opponent_hp, Observed::Observed(0.0));
        assert_eq!(
            record.outcome.winner,
            Observed::Observed(OutcomeWinner::Player)
        );
    }

    #[test]
    fn optional_inputs_reach_the_fight() {
        let json = SAMPLE_JSON
            .replacen("\"end_shield\": 0", "\"shock_damage\": 25, \"level\": 6", 1)
            .replacen("\"tier\": 2", "\"tier\": 2, \"buy_price\": 90", 1);
        let record = FightObservation::from_json_str(&json)
            .and_then(|obs| obs.to_fight_record())
            .expect("valid observation");
        let (player, opponent) = (&record.initial.player, &record.initial.opponent);
        assert_eq!(player.shock_damage, Observed::Observed(25.0));
        assert_eq!(player.level, Observed::Observed(6));
        assert_eq!(player.items[0].stats.price, Observed::Observed(90.0));
        assert_eq!(opponent.shock_damage, Observed::Unavailable);
    }

    #[test]
    fn observations_reject_legacy_seed_field_and_leave_prng_unavailable() {
        let legacy = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "manual",
            "seed": 42
          },
          "player": { "start_hp": 50, "end_hp": 50, "slots": [] },
          "opponent": { "start_hp": 50, "end_hp": 0, "slots": [] }
        }"#;
        assert!(FightObservation::from_json_str(legacy).is_err());

        let minimal = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": { "start_hp": 50, "end_hp": 50, "slots": [] },
          "opponent": { "start_hp": 50, "end_hp": 0, "slots": [] }
        }"#;
        let parsed = FightObservation::from_json_str(minimal).expect("parse minimal");
        let record = parsed.to_fight_record().expect("convert minimal");
        assert_eq!(record.initial.prng, PrngSnapshot::default());
    }

    #[test]
    fn validation_rejects_unknown_fields_and_schema_violations() {
        let unknown_field = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual", "bogus": 1 },
          "player": { "start_hp": 10, "end_hp": 10, "slots": [] },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(FightObservation::from_json_str(unknown_field).is_err());

        let tier_out_of_range = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": {
            "start_hp": 10,
            "end_hp": 10,
            "slots": [
              { "slot_index": 0, "item": { "slug": "x", "tier": 5 } }
            ]
          },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(FightObservation::from_json_str(tier_out_of_range).is_err());

        let seventh_slot = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": { "start_hp": 10, "end_hp": 10, "slots": [{ "slot_index": 6 }] },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(FightObservation::from_json_str(seventh_slot).is_err());

        let zero_day = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual", "day": 0 },
          "player": { "start_hp": 10, "end_hp": 10, "slots": [] },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(FightObservation::from_json_str(zero_day).is_err());

        let duplicate_slot = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": {
            "start_hp": 10,
            "end_hp": 10,
            "slots": [
              { "slot_index": 0 },
              { "slot_index": 0 }
            ]
          },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        let parsed = FightObservation::from_json_str(duplicate_slot).expect("parse duplicate slot");
        let err = parsed
            .to_fight_record()
            .expect_err("duplicate slot_index must be rejected by validate_fight");
        assert!(err.contains("duplicate slot index 0"), "unexpected: {err}");
    }

    #[test]
    fn packs_survive_a_round_trip() {
        let mut json: serde_json::Value = serde_json::from_str(SAMPLE_JSON).unwrap();
        for (packs, expected) in [
            (None, Observed::Unavailable),
            (Some(serde_json::Value::Null), Observed::Unavailable),
            (Some(serde_json::json!([])), Observed::Unavailable),
            (
                Some(serde_json::json!(["fairy", "moon"])),
                Observed::Observed(vec!["fairy".to_owned(), "moon".to_owned()]),
            ),
        ] {
            if let Some(packs) = packs {
                json["meta"]["packs"] = packs;
            }
            let parsed = FightObservation::from_json_str(&json.to_string()).unwrap();
            let written = serde_json::to_string(&parsed).unwrap();
            assert_eq!(written.contains("packs"), parsed.meta.packs.is_some());
            assert_eq!(FightObservation::from_json_str(&written).unwrap(), parsed);
            assert_eq!(parsed.to_fight_record().unwrap().initial.packs, expected);
        }
        json["meta"]["packs"] = serde_json::json!([""]);
        assert!(FightObservation::from_json_str(&json.to_string()).is_err());
    }

    #[test]
    fn negative_overkill_end_hp_is_preserved() {
        let overkill = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "manual"
          },
          "winner": "player",
          "player": { "start_hp": 50, "end_hp": 50, "slots": [] },
          "opponent": { "start_hp": 50, "end_hp": -25, "slots": [] }
        }"#;
        let parsed = FightObservation::from_json_str(overkill).expect("negative end_hp parses");
        let record = parsed.to_fight_record().expect("converts with negative hp");
        assert_eq!(record.outcome.opponent_hp, Observed::Observed(-25.0));
    }

    #[test]
    fn normalizes_and_matches_game_versions() {
        assert_eq!(normalize_game_version("v0.6.5.6").unwrap(), "v0.6.5.6");
        assert_eq!(normalize_game_version("0.6.5.6").unwrap(), "v0.6.5.6");
        assert_eq!(normalize_game_version(" V0.6.5 ").unwrap(), "v0.6.5");
        assert!(normalize_game_version("").is_err());
        assert!(normalize_game_version("   ").is_err());
        assert!(normalize_game_version("v").is_err());
        assert!(normalize_game_version("v0.6").is_err());
        assert!(normalize_game_version("v0.6.5.6.1").is_err());
        assert!(normalize_game_version("v0.6.x.6").is_err());

        let legacy_json = SAMPLE_JSON.replacen("\"v0.6.5.6\"", "\"0.6.5.6\"", 1);
        let parsed =
            FightObservation::from_json_str(&legacy_json).expect("legacy version normalizes");
        assert_eq!(parsed.meta.game_version, "v0.6.5.6");
        assert!(parsed.matches_game_version("v0.6.5.6"));
        assert!(parsed.matches_game_version("0.6.5.6"));
        assert!(!parsed.matches_game_version("v0.6.5.5"));

        let record = parsed.to_fight_record().expect("convert to fight record");
        assert_eq!(record.header.game_version, "v0.6.5.6");
    }
}
