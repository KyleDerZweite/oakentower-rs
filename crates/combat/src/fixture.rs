//! Lightweight JSON PvP fixture loader and [`oakentower_otfr::CombatFixture`] adapter.
//!
//! Fixtures capture pre-fight starting boards (`start_hp`, `slots`) and post-fight outcomes
//! (`end_hp`, optional `winner` / `end_shield` / per-item `stats`) from manual or OCR recordings.
//! See `docs/internals/03_fixtures.md` and `data/schema/fixture.schema.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::SLOT_COUNT;
use oakentower_otfr::{
    BoardSnapshot, BuildHeader, CaptureSource, CombatFixture, EncounterChoice, FinalState,
    InitialState, ItemSnapshot, OTFR_FORMAT_VERSION, Observed, OutcomeWinner, PrngSnapshot,
    ReplaySummary, SlotSnapshot, diff_outcome, validate_fixture,
};
use serde::{Deserialize, Serialize};

use crate::config::SimConfig;
use crate::replay::CombatReplaySimulator;

/// Current supported fixture JSON schema version.
pub const FIXTURE_SCHEMA_VERSION: u32 = 1;

/// Default simulation room speed when not recorded in a fixture.
const DEFAULT_ROOM_SPEED: u32 = 60;

/// How a fixture was collected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureSource {
    Manual,
    Ocr,
}

/// Optional observed winner in a PvP fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureWinner {
    Player,
    Opponent,
    Draw,
}

impl From<FixtureWinner> for OutcomeWinner {
    fn from(value: FixtureWinner) -> Self {
        match value {
            FixtureWinner::Player => Self::Player,
            FixtureWinner::Opponent => Self::Opponent,
            FixtureWinner::Draw => Self::Draw,
        }
    }
}

/// Provenance and game-setting metadata for a PvP fixture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureMeta {
    pub game_version: String,
    #[serde(default)]
    pub speedup: Option<u8>,
    #[serde(default)]
    pub day: Option<u16>,
    pub source: FixtureSource,
    #[serde(default)]
    pub notes: Option<String>,
}

/// Pre-fight item state in a single board slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureItem {
    pub slug: String,
    pub tier: u8,
    #[serde(default)]
    pub cooldown: Option<f64>,
    #[serde(default)]
    pub damage: Option<f64>,
    #[serde(default)]
    pub crit_percent: Option<f64>,
    /// Price the item is bought for. Midas' Goblet needs it.
    #[serde(default)]
    pub buy_price: Option<f64>,
    #[serde(default)]
    pub debuffs: Option<BTreeMap<String, f64>>,
}

/// Optional post-fight summary stats for a single board slot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureItemStats {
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
pub struct FixtureSlot {
    pub slot_index: u16,
    #[serde(default)]
    pub slot_kind: Option<String>,
    #[serde(default)]
    pub item: Option<FixtureItem>,
    #[serde(default)]
    pub stats: Option<FixtureItemStats>,
}

/// Pre-fight board and post-fight vitals for one side of a PvP fight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureSide {
    pub start_hp: f64,
    pub end_hp: f64,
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
    pub slots: Vec<FixtureSlot>,
}

/// Top-level PvP fixture JSON record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub schema_version: u32,
    pub meta: FixtureMeta,
    #[serde(default)]
    pub winner: Option<FixtureWinner>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    pub player: FixtureSide,
    pub opponent: FixtureSide,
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

impl Fixture {
    /// Parses a [`Fixture`] from a JSON string and normalizes `meta.game_version`
    /// to the canonical `vX.Y.Z.W` format.
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        let mut fixture: Self =
            serde_json::from_str(json).map_err(|e| format!("invalid fixture JSON: {e}"))?;
        fixture.validate()?;
        fixture.meta.game_version = normalize_game_version(&fixture.meta.game_version)?;
        Ok(fixture)
    }

    /// Reads and parses a [`Fixture`] from a JSON file path.
    pub fn from_path(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("{}: failed to read fixture: {e}", path.display()))?;
        Self::from_json_str(&raw).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Returns `true` when this fixture's `meta.game_version` matches `game_version`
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
        if self.schema_version != FIXTURE_SCHEMA_VERSION {
            return Err(format!(
                "unsupported fixture schema_version {} (expected {FIXTURE_SCHEMA_VERSION})",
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
        if self.meta.day == Some(0) {
            return Err("meta.day must be at least 1".to_owned());
        }
        if let Some(duration) = self.duration_sec
            && duration < 0.0
        {
            return Err("duration_sec must be non-negative".to_owned());
        }
        validate_side("player", &self.player)?;
        validate_side("opponent", &self.opponent)?;
        Ok(())
    }

    /// Converts this fixture into an [`oakentower_otfr::CombatFixture`] suitable for
    /// simulation and outcome diffing.
    ///
    /// Without a catalog, omitted `cooldown`, `damage` and `crit_percent` item fields become
    /// `0.0`. Use [`Self::to_otfr_fixture_with_catalog`] (as `verify_fixture` does) to
    /// resolve omitted item stats from catalog star stats.
    pub fn to_otfr_fixture(&self) -> Result<CombatFixture, String> {
        self.to_otfr_fixture_inner(None)
    }

    /// Converts this fixture into an [`oakentower_otfr::CombatFixture`], resolving omitted
    /// item `cooldown` / `damage` / `crit_percent` fields from `catalog` star stats.
    pub fn to_otfr_fixture_with_catalog(
        &self,
        catalog: &TypedItemCatalog,
    ) -> Result<CombatFixture, String> {
        self.to_otfr_fixture_inner(Some(catalog))
    }

    fn to_otfr_fixture_inner(
        &self,
        catalog: Option<&TypedItemCatalog>,
    ) -> Result<CombatFixture, String> {
        self.validate()?;

        let mut next_instance_id = 1u64;
        let player_board = side_to_board(&self.player, &mut next_instance_id, catalog);
        let opponent_board = side_to_board(&self.opponent, &mut next_instance_id, catalog);

        let source_tag = match self.meta.source {
            FixtureSource::Manual => "manual",
            FixtureSource::Ocr => "ocr",
        };
        let notes = match self.meta.notes.as_deref() {
            Some(n) if !n.trim().is_empty() => format!("fixture:{source_tag} | {n}"),
            _ => format!("fixture:{source_tag}"),
        };
        // OTFR only distinguishes Recorded / ManualObservation / Synthetic; both manual and
        // OCR fixtures are observations and keep their source tag in `notes`.
        let capture_source = CaptureSource::ManualObservation;
        let prng = PrngSnapshot::default();

        let canonical_version = normalize_game_version(&self.meta.game_version)?;

        let otfr = CombatFixture {
            header: BuildHeader {
                format_version: OTFR_FORMAT_VERSION,
                game_version: canonical_version,
                build_digest: [0u8; 32],
                capture_source,
                captured_at_unix_ms: 0,
                match_id: String::new(),
                notes,
            },
            initial: InitialState {
                room_speed: DEFAULT_ROOM_SPEED,
                speedup: self.meta.speedup.unwrap_or(1),
                day: Observed::from_option(self.meta.day),
                encounter_kind: Observed::Observed("pvp".to_owned()),
                packs: Observed::Unavailable,
                prng,
                player: player_board,
                opponent: opponent_board,
            },
            events: Vec::new(),
            outcome: FinalState {
                winner: Observed::from_option(self.winner.map(OutcomeWinner::from)),
                final_tick: Observed::Unavailable,
                tie_breaker_used: Observed::Unavailable,
                player_hp: Observed::Observed(self.player.end_hp),
                player_shield: Observed::from_option(self.player.end_shield),
                opponent_hp: Observed::Observed(self.opponent.end_hp),
                opponent_shield: Observed::from_option(self.opponent.end_shield),
            },
        };
        validate_fixture(&otfr).map_err(|issues| {
            let issues: Vec<String> = issues.iter().map(ToString::to_string).collect();
            format!("fixture validation failed: {}", issues.join("; "))
        })?;
        Ok(otfr)
    }
}

fn validate_side(name: &str, side: &FixtureSide) -> Result<(), String> {
    if !side.start_hp.is_finite() || side.start_hp < 0.0 {
        return Err(format!("{name}.start_hp must be finite and non-negative"));
    }
    if !side.end_hp.is_finite() {
        return Err(format!("{name}.end_hp must be finite"));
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

fn side_to_board(
    side: &FixtureSide,
    next_instance_id: &mut u64,
    catalog: Option<&TypedItemCatalog>,
) -> BoardSnapshot {
    let mut slots = Vec::with_capacity(side.slots.len());
    let mut items = Vec::new();

    for slot in &side.slots {
        slots.push(SlotSnapshot {
            index: slot.slot_index,
            slot_kind: Observed::from_option(slot.slot_kind.clone()),
            ..SlotSnapshot::default()
        });

        if let Some(item) = &slot.item {
            let instance_id = *next_instance_id;
            *next_instance_id += 1;

            let star_stats = catalog
                .and_then(|c| c.get(&item.slug))
                .map(|def| &def.star_stats[usize::from(item.tier.saturating_sub(1)).min(3)]);

            let cooldown = item
                .cooldown
                .or_else(|| star_stats.map(|s| s.cooldown))
                .unwrap_or(0.0);
            let damage = item
                .damage
                .or_else(|| star_stats.map(|s| s.damage))
                .unwrap_or(0.0);
            let crit_percent = item
                .crit_percent
                .or_else(|| star_stats.map(|s| s.crit))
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
        shield: 0.0,
        level: side.level.into(),
        shock_damage: side.shock_damage.into(),
        slots,
        items,
        encounters: Observed::Observed(side.perks.iter().map(EncounterChoice::new).collect()),
    }
}

/// Simulates a parsed [`Fixture`] and diffs its observed outcome (`end_hp`, optional
/// `end_shield` and `winner`) against [`CombatReplaySimulator`].
///
/// When `catalog` is supplied, omitted item `cooldown` / `damage` / `crit_percent` values are
/// resolved from catalog star stats. `config` is used as passed (including `strict_unavailable`).
pub fn verify_fixture(
    fixture: &Fixture,
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    let otfr = match catalog {
        Some(catalog) => fixture.to_otfr_fixture_with_catalog(catalog)?,
        None => fixture.to_otfr_fixture()?,
    };
    let mut sim = CombatReplaySimulator { catalog, config };
    let actual = sim
        .try_simulate(&otfr.initial)
        .map_err(|e| format!("simulation setup failed: {e}"))?;
    if let Some(divergence) = diff_outcome(&otfr.outcome, &actual.outcome, float_tol) {
        return Err(format!("outcome diverged: {divergence}"));
    }
    Ok(ReplaySummary {
        events_compared: 0,
        final_tick: actual.outcome.final_tick,
        winner: actual.outcome.winner,
    })
}

/// Loads a JSON fixture from `path`, simulates it, and diffs the observed outcome.
pub fn verify_fixture_file(
    path: &Path,
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    let fixture = Fixture::from_path(path)?;
    verify_fixture(&fixture, catalog, config, float_tol)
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
    fn parses_and_converts_fixture_to_otfr() {
        let parsed = Fixture::from_json_str(SAMPLE_JSON).expect("valid fixture");
        let otfr = parsed.to_otfr_fixture().expect("convert to otfr");

        assert_eq!(otfr.header.capture_source, CaptureSource::ManualObservation);
        assert_eq!(otfr.initial.room_speed, 60);
        assert_eq!(otfr.initial.speedup, 1);
        assert_eq!(otfr.initial.day, Observed::Observed(10));
        assert_eq!(otfr.initial.player.hp, 100.0);
        assert_eq!(otfr.initial.opponent.hp, 100.0);
        assert_eq!(
            otfr.initial.opponent.items[0].stats.poison,
            Observed::Observed(2.0)
        );
        assert_eq!(otfr.outcome.player_hp, Observed::Observed(40.0));
        assert_eq!(otfr.outcome.opponent_hp, Observed::Observed(0.0));
        assert_eq!(
            otfr.outcome.winner,
            Observed::Observed(OutcomeWinner::Player)
        );
    }

    #[test]
    fn optional_inputs_reach_the_fight() {
        let json = SAMPLE_JSON
            .replacen("\"end_shield\": 0", "\"shock_damage\": 25, \"level\": 6", 1)
            .replacen("\"tier\": 2", "\"tier\": 2, \"buy_price\": 90", 1);
        let otfr = Fixture::from_json_str(&json)
            .and_then(|fixture| fixture.to_otfr_fixture())
            .expect("valid fixture");
        let (player, opponent) = (&otfr.initial.player, &otfr.initial.opponent);
        assert_eq!(player.shock_damage, Observed::Observed(25.0));
        assert_eq!(player.level, Observed::Observed(6));
        assert_eq!(player.items[0].stats.price, Observed::Observed(90.0));
        assert_eq!(opponent.shock_damage, Observed::Unavailable);
    }

    #[test]
    fn minimal_fixture_runs_through_simulator() {
        let minimal = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "manual"
          },
          "player": {
            "start_hp": 50,
            "end_hp": 50,
            "slots": [
              {
                "slot_index": 0,
                "item": {
                  "slug": "test_blade",
                  "tier": 1,
                  "cooldown": 1.0,
                  "damage": 50.0
                }
              }
            ]
          },
          "opponent": {
            "start_hp": 50,
            "end_hp": 0,
            "slots": []
          }
        }"#;

        let parsed = Fixture::from_json_str(minimal).expect("parse minimal");
        let summary = verify_fixture(&parsed, None, SimConfig::default(), 1e-6).expect("simulate");
        assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));
    }

    #[test]
    fn fixtures_have_no_prng_seed_and_reject_legacy_seed_field() {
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
        assert!(Fixture::from_json_str(legacy).is_err());

        let minimal = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": { "start_hp": 50, "end_hp": 50, "slots": [] },
          "opponent": { "start_hp": 50, "end_hp": 0, "slots": [] }
        }"#;
        let parsed = Fixture::from_json_str(minimal).expect("parse minimal");
        let otfr = parsed.to_otfr_fixture().expect("convert minimal");
        assert_eq!(otfr.initial.prng, PrngSnapshot::default());
        let strict = SimConfig {
            strict_unavailable: true,
            ..SimConfig::default()
        };
        assert!(verify_fixture(&parsed, None, strict, 1e-6).is_err());
    }

    #[test]
    fn catalog_fills_omitted_item_stats() {
        let data_dir = oakentower_catalog::resolve_data_dir()
            .expect("failed to resolve catalog directory")
            .expect("catalog data directory not found");
        let catalog = oakentower_catalog::Catalog::load(&data_dir).expect("load catalog");
        let typed = TypedItemCatalog::from_catalog(&catalog).expect("typed catalog");
        let json = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "ocr"
          },
          "player": {
            "start_hp": 100,
            "end_hp": 50,
            "slots": [
              { "slot_index": 0, "item": { "slug": "amethyst_bow", "tier": 2 } }
            ]
          },
          "opponent": {
            "start_hp": 100,
            "end_hp": 0,
            "slots": []
          }
        }"#;
        let parsed = Fixture::from_json_str(json).expect("parse fixture");
        let otfr = parsed
            .to_otfr_fixture_with_catalog(&typed)
            .expect("convert with catalog");
        let expected = &typed.get("amethyst_bow").expect("amethyst_bow").star_stats[1];
        let item = &otfr.initial.player.items[0];
        assert_eq!(item.cooldown, expected.cooldown);
        assert_eq!(item.base_cooldown, expected.cooldown);
        assert_eq!(item.damage, expected.damage);
        assert_eq!(item.crit_percent, expected.crit);
        assert!(item.damage > 0.0);
    }

    #[test]
    fn validation_rejects_unknown_fields_and_schema_violations() {
        let unknown_field = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual", "bogus": 1 },
          "player": { "start_hp": 10, "end_hp": 10, "slots": [] },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(Fixture::from_json_str(unknown_field).is_err());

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
        assert!(Fixture::from_json_str(tier_out_of_range).is_err());

        let seventh_slot = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": { "start_hp": 10, "end_hp": 10, "slots": [{ "slot_index": 6 }] },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(Fixture::from_json_str(seventh_slot).is_err());

        let zero_day = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual", "day": 0 },
          "player": { "start_hp": 10, "end_hp": 10, "slots": [] },
          "opponent": { "start_hp": 10, "end_hp": 10, "slots": [] }
        }"#;
        assert!(Fixture::from_json_str(zero_day).is_err());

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
        let parsed = Fixture::from_json_str(duplicate_slot).expect("parse duplicate slot");
        let err = parsed
            .to_otfr_fixture()
            .expect_err("duplicate slot_index must be rejected by validate_fixture");
        assert!(err.contains("duplicate slot index 0"), "unexpected: {err}");
    }

    #[test]
    fn negative_overkill_end_hp_is_accepted_and_verified() {
        let overkill = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "manual"
          },
          "winner": "player",
          "player": {
            "start_hp": 50,
            "end_hp": 50,
            "slots": [
              {
                "slot_index": 0,
                "item": {
                  "slug": "test_blade",
                  "tier": 1,
                  "cooldown": 1.0,
                  "damage": 75.0
                }
              }
            ]
          },
          "opponent": {
            "start_hp": 50,
            "end_hp": -25,
            "slots": []
          }
        }"#;
        let parsed = Fixture::from_json_str(overkill).expect("negative end_hp should parse");
        let summary =
            verify_fixture(&parsed, None, SimConfig::default(), 1e-6).expect("overkill matches");
        assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));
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
        let parsed = Fixture::from_json_str(&legacy_json).expect("legacy version normalizes");
        assert_eq!(parsed.meta.game_version, "v0.6.5.6");
        assert!(parsed.matches_game_version("v0.6.5.6"));
        assert!(parsed.matches_game_version("0.6.5.6"));
        assert!(!parsed.matches_game_version("v0.6.5.5"));

        let otfr = parsed.to_otfr_fixture().expect("convert to otfr");
        assert_eq!(otfr.header.game_version, "v0.6.5.6");
    }
}
