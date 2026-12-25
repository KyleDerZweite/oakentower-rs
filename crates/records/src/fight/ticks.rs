//! Per-tick data of a fight: frame times as simulator input and tower states as observations.

use crate::check::{Issue, check_finite, check_observed_finite};
use crate::observed::Observed;
use crate::wire::{BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, WireError};

/// Real frame timing the game used on one tick.
///
/// The flight of some projectiles depends on it, so equal boards and random states can still
/// produce different impact ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameTime {
    /// Combat tick, starting at 1.
    pub tick: u32,
    /// Frame rate the game reported on this tick.
    pub fps: f64,
    /// Time since the previous frame in microseconds.
    pub delta_time_us: f64,
}

impl BinaryEncode for FrameTime {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u32(self.tick);
        writer.write_f64(self.fps);
        writer.write_f64(self.delta_time_us);
        Ok(())
    }
}

impl BinaryDecode for FrameTime {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            tick: reader.read_u32()?,
            fps: reader.read_f64()?,
            delta_time_us: reader.read_f64()?,
        })
    }
}

/// Vitals and debuff stacks of one tower at the end of a tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TowerSample {
    pub hp: Observed<f64>,
    pub max_hp: Observed<f64>,
    pub shield: Observed<f64>,
    pub bleed: Observed<f64>,
    pub burn: Observed<f64>,
    pub poison: Observed<f64>,
    pub shock: Observed<f64>,
}

impl TowerSample {
    /// Every field with its name, in the order they are stored.
    pub fn fields(&self) -> [(&'static str, Observed<f64>); 7] {
        [
            ("hp", self.hp),
            ("max_hp", self.max_hp),
            ("shield", self.shield),
            ("bleed", self.bleed),
            ("burn", self.burn),
            ("poison", self.poison),
            ("shock", self.shock),
        ]
    }
}

impl BinaryEncode for TowerSample {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        for (_, value) in self.fields() {
            value.encode(writer)?;
        }
        Ok(())
    }
}

impl BinaryDecode for TowerSample {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            hp: Observed::decode(reader)?,
            max_hp: Observed::decode(reader)?,
            shield: Observed::decode(reader)?,
            bleed: Observed::decode(reader)?,
            burn: Observed::decode(reader)?,
            poison: Observed::decode(reader)?,
            shock: Observed::decode(reader)?,
        })
    }
}

/// State of the fight at the end of one tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TickSample {
    /// Combat tick. `0` is the state before the first tick.
    pub tick: u32,
    pub prng_words: Observed<[u32; 16]>,
    pub prng_cursor: Observed<u8>,
    pub player: TowerSample,
    pub opponent: TowerSample,
}

impl BinaryEncode for TickSample {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u32(self.tick);
        self.prng_words.encode(writer)?;
        self.prng_cursor.encode(writer)?;
        self.player.encode(writer)?;
        self.opponent.encode(writer)
    }
}

impl BinaryDecode for TickSample {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            tick: reader.read_u32()?,
            prng_words: Observed::decode(reader)?,
            prng_cursor: Observed::decode(reader)?,
            player: TowerSample::decode(reader)?,
            opponent: TowerSample::decode(reader)?,
        })
    }
}

fn check_increasing(field: &str, ticks: impl Iterator<Item = u32>, issues: &mut Vec<Issue>) {
    let mut previous = None;
    for (idx, tick) in ticks.enumerate() {
        if previous.is_some_and(|previous| tick <= previous) {
            issues.push(Issue::new(
                format!("{field}[{idx}].tick"),
                format!("ticks must be strictly increasing, found {tick}"),
            ));
        }
        previous = Some(tick);
    }
}

pub(crate) fn validate_frame_times(times: &[FrameTime], issues: &mut Vec<Issue>) {
    const FIELD: &str = "initial.frame_times";
    check_increasing(FIELD, times.iter().map(|time| time.tick), issues);
    for (idx, time) in times.iter().enumerate() {
        if time.tick == 0 {
            issues.push(Issue::new(
                format!("{FIELD}[{idx}].tick"),
                "the first combat tick is 1",
            ));
        }
        for (name, value) in [("fps", time.fps), ("delta_time_us", time.delta_time_us)] {
            let field = format!("{FIELD}[{idx}].{name}");
            check_finite(&field, value, issues);
            if value <= 0.0 {
                issues.push(Issue::new(field, format!("must be > 0, found {value}")));
            }
        }
    }
}

pub(crate) fn validate_ticks(ticks: &[TickSample], issues: &mut Vec<Issue>) {
    check_increasing("ticks", ticks.iter().map(|sample| sample.tick), issues);
    for (idx, sample) in ticks.iter().enumerate() {
        if let Observed::Observed(cursor) = sample.prng_cursor
            && cursor >= 16
        {
            issues.push(Issue::new(
                format!("ticks[{idx}].prng_cursor"),
                format!("PRNG cursor must be < 16, found {cursor}"),
            ));
        }
        for (side, tower) in [("player", sample.player), ("opponent", sample.opponent)] {
            for (name, value) in tower.fields() {
                check_observed_finite(format!("ticks[{idx}].{side}.{name}"), value, issues);
            }
        }
    }
}
