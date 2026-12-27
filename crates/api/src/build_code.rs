//! Reads the build codes that players copy from the game as a [`Tower`], and writes them.

use crate::error::in_range;
use crate::rules::{RuleInfo, assumed, confirmed};
use crate::run_day::RunDays;
use crate::tower::TowerCatalog;
use crate::{ApiError, Request, Tower};
use oakentower_build::{Build, CodeDate, Decoded, Warning, decode, encode};
use oakentower_catalog::Catalog;
use serde::{Deserialize, Serialize};

/// Only sets slot values, which a tower leaves to the day of the fight.
const ANY_DAY: u16 = 1;
const FIRST_ITEM_ID: u64 = 1;

/// Evidence: `docs/internals/13_build_codes.md`.
const RULES: &[RuleInfo] = &[
    confirmed("slots, stars, stats, level and Shock damage of a copied code"),
    confirmed("the bonus of a slot is not part of the stats"),
    assumed("estimated day of the run"),
    assumed("directions of turned items"),
    assumed("blessings of King Midas"),
    assumed("the game accepts written codes"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecodeRequest {
    /// Whitespace inside the code is ignored.
    pub code: String,
}

impl Request for DecodeRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DecodedTower {
    /// Ready for a fight or the placement search. Items have the IDs 1, 2 and so on in slot order.
    pub tower: Tower,
    pub run: RunValues,
    /// Most likely day of the run. It is an estimate from trophies, lives and choices, because
    /// codes do not contain the day. `null` if no day fits, e.g. for codes from other modes.
    pub estimated_day: Option<u16>,
    pub warnings: Vec<CodeWarning>,
}

/// Values of the run that do not act in a fight. `null` if the code lacks them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RunValues {
    pub luck: Option<f64>,
    pub lives: Option<u16>,
    pub trophies: Option<u16>,
    /// Whether the player already used the revival by Miriel.
    pub revived: Option<bool>,
}

/// Something in a code that is missing, unknown or unclear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CodeWarning {
    /// Stable name, listed in `docs/internals/13_build_codes.md`.
    pub code: &'static str,
    /// English text for developers. It can change at any time.
    pub message: String,
    /// Slot of the item from 0 to 5, like everywhere in this crate.
    pub slot: Option<u16>,
    /// Path inside the code, such as `3.cooldown`. Codes count slots from 1.
    pub field: Option<String>,
}

impl From<&Warning> for CodeWarning {
    fn from(warning: &Warning) -> Self {
        let (slot, field) = match warning {
            Warning::WrongChecksum => (None, None),
            Warning::MissingField { field }
            | Warning::UnknownField { field }
            | Warning::UnknownName { field, .. }
            | Warning::UnconfirmedName { field, .. } => (None, Some(field.clone())),
            Warning::UnclearGoblet { slot } | Warning::MissingCounter { slot } => {
                (Some(slot - 1), None)
            }
        };
        Self {
            code: warning.code(),
            message: warning.to_string(),
            slot,
            field,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodeRequest {
    pub tower: Tower,
    /// Values that are left out are those of a new run.
    #[serde(default)]
    pub run: RunValues,
    /// Day on the calendar that the code names. This crate has no clock.
    pub date: Date,
}

impl Request for EncodeRequest {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EncodedTower {
    pub code: String,
}

/// Converts between build codes and towers.
#[derive(Debug, Clone)]
pub struct BuildCode {
    towers: TowerCatalog,
    days: RunDays,
}

impl BuildCode {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            towers: TowerCatalog::new(catalog)?,
            days: RunDays::new(catalog)?,
        })
    }

    pub fn rules() -> &'static [RuleInfo] {
        RULES
    }

    /// Reads a code. Every tower it returns is valid input for the other modules.
    pub fn decode(&self, request: &DecodeRequest) -> Result<DecodedTower, ApiError> {
        let Decoded { build, warnings } = decode(&request.code)?;
        let board = build.to_board(&self.towers.items, ANY_DAY, FIRST_ITEM_ID);
        let mut tower = Tower::from_board(&board)?;
        for slot in &mut tower.slots {
            slot.value = None;
        }
        self.towers.check("tower", &tower)?;
        Ok(DecodedTower {
            tower,
            run: RunValues {
                luck: build.run.luck,
                lives: build.run.lives,
                trophies: build.run.trophies,
                revived: build.run.revived,
            },
            estimated_day: self.days.estimate(&build, &warnings),
            warnings: warnings.iter().map(CodeWarning::from).collect(),
        })
    }

    /// Writes a code with a neutral profile.
    ///
    /// Codes have no place for current HP, Shield, slot values, item IDs, counters and positions.
    pub fn encode(&self, request: &EncodeRequest) -> Result<EncodedTower, ApiError> {
        let EncodeRequest { tower, run, date } = request;
        self.towers.check("tower", tower)?;
        in_range("date.year", date.year, 2000, 9999)?;
        in_range("date.month", date.month, 1, 12)?;
        in_range("date.day", date.day, 1, 31)?;
        if let Some(luck) = run.luck {
            in_range("run.luck", luck, 0.0, 100.0)?;
        }
        let board = self.towers.board(tower, |id| id)?;
        let mut build = Build::from_board(&board, &self.towers.items)?;
        let values = &mut build.run;
        values.luck = run.luck.or(values.luck);
        values.lives = run.lives.or(values.lives);
        values.trophies = run.trophies.or(values.trophies);
        values.revived = run.revived.or(values.revived);
        let code = encode(
            &build,
            CodeDate {
                year: date.year,
                month: date.month,
                day: date.day,
            },
        )?;
        Ok(EncodedTower { code })
    }
}
