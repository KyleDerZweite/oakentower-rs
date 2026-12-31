//! Oaken Tower Fight Record (`.otfr`) data types and binary section layout.

use serde::Serialize;
use std::fmt;

use crate::board::{BoardSnapshot, PrngSnapshot};
use crate::check::Issue;
use crate::fight::ticks::{FrameTime, TickSample};
use crate::fight::validate::validate_fight;
use crate::observed::Observed;
use crate::provenance::BuildHeader;
use crate::wire::{
    BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, FormatVersion, Record, SectionReader,
    SectionWriter, WireError,
};

/// Four-byte file magic identifying an Oaken Tower Fight Record (`.otfr`).
pub const OTFR_MAGIC: [u8; 4] = *b"OTFR";

/// Current binary `.otfr` format version (major.minor.patch).
pub const OTFR_FORMAT_VERSION: FormatVersion = FormatVersion::new(0, 2, 0);

/// Section tags inside an `.otfr` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(u8)]
pub enum FightSection {
    Header = 0x01,
    InitialState = 0x02,
    Events = 0x03,
    FinalState = 0x04,
    Ticks = 0x05,
}

impl FightSection {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, WireError> {
        match tag {
            0x01 => Ok(Self::Header),
            0x02 => Ok(Self::InitialState),
            0x03 => Ok(Self::Events),
            0x04 => Ok(Self::FinalState),
            0x05 => Ok(Self::Ticks),
            other => Err(WireError::InvalidSectionTag(other)),
        }
    }
}

impl fmt::Display for FightSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header => f.write_str("Header"),
            Self::InitialState => f.write_str("InitialState"),
            Self::Events => f.write_str("Events"),
            Self::FinalState => f.write_str("FinalState"),
            Self::Ticks => f.write_str("Ticks"),
        }
    }
}

/// Combatant or environmental side associated with an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(u8)]
pub enum Side {
    Player = 0,
    Opponent = 1,
    Both = 2,
    Environment = 3,
}

impl Side {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, WireError> {
        match tag {
            0 => Ok(Self::Player),
            1 => Ok(Self::Opponent),
            2 => Ok(Self::Both),
            3 => Ok(Self::Environment),
            other => Err(WireError::InvalidEnumTag {
                kind: "Side",
                tag: other,
            }),
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player => f.write_str("Player"),
            Self::Opponent => f.write_str("Opponent"),
            Self::Both => f.write_str("Both"),
            Self::Environment => f.write_str("Environment"),
        }
    }
}

impl BinaryEncode for Side {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for Side {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Phase within the combat tick lifecycle where an event occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(u8)]
pub enum EventPhase {
    StartOfCombat = 0,
    StepBegin = 1,
    Cooldown = 2,
    Trigger = 3,
    ProjectileStep = 4,
    ProjectileImpact = 5,
    StatusTick = 6,
    SuddenDeath = 7,
    StepEnd = 8,
    CombatEnd = 9,
}

impl EventPhase {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, WireError> {
        match tag {
            0 => Ok(Self::StartOfCombat),
            1 => Ok(Self::StepBegin),
            2 => Ok(Self::Cooldown),
            3 => Ok(Self::Trigger),
            4 => Ok(Self::ProjectileStep),
            5 => Ok(Self::ProjectileImpact),
            6 => Ok(Self::StatusTick),
            7 => Ok(Self::SuddenDeath),
            8 => Ok(Self::StepEnd),
            9 => Ok(Self::CombatEnd),
            other => Err(WireError::InvalidEnumTag {
                kind: "EventPhase",
                tag: other,
            }),
        }
    }
}

impl fmt::Display for EventPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StartOfCombat => f.write_str("StartOfCombat"),
            Self::StepBegin => f.write_str("StepBegin"),
            Self::Cooldown => f.write_str("Cooldown"),
            Self::Trigger => f.write_str("Trigger"),
            Self::ProjectileStep => f.write_str("ProjectileStep"),
            Self::ProjectileImpact => f.write_str("ProjectileImpact"),
            Self::StatusTick => f.write_str("StatusTick"),
            Self::SuddenDeath => f.write_str("SuddenDeath"),
            Self::StepEnd => f.write_str("StepEnd"),
            Self::CombatEnd => f.write_str("CombatEnd"),
        }
    }
}

impl BinaryEncode for EventPhase {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for EventPhase {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Every input of a replay simulator: the starting state and the frame times of the fight.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct InitialState {
    pub room_speed: u32,
    pub speedup: u8,
    pub day: Observed<u16>,
    pub encounter_kind: Observed<String>,
    /// Slugs of the item packs in this run, e.g. `fairy`. Both towers share them.
    pub packs: Observed<Vec<String>>,
    pub prng: PrngSnapshot,
    /// Frame timing per tick. The simulator uses its configured timing for missing ticks.
    pub frame_times: Vec<FrameTime>,
    pub player: BoardSnapshot,
    pub opponent: BoardSnapshot,
    /// Fraction of the next ambient particle that the background effect of the fight had
    /// collected before the first tick, from 0 to below 1. Only the visual random draws need it.
    pub particle_carry: Observed<f64>,
}

impl InitialState {
    pub fn is_oak(&self) -> bool {
        matches!(&self.encounter_kind, Observed::Observed(kind) if kind == "the_oak")
    }
}

impl BinaryEncode for InitialState {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u32(self.room_speed);
        writer.write_u8(self.speedup);
        self.day.encode(writer)?;
        self.encounter_kind.encode(writer)?;
        self.packs.encode(writer)?;
        self.prng.encode(writer)?;
        writer.write_vec(&self.frame_times)?;
        self.player.encode(writer)?;
        self.opponent.encode(writer)?;
        // Last and only if known, so files from before this field stay valid and unchanged.
        if self.particle_carry.is_observed() {
            self.particle_carry.encode(writer)?;
        }
        Ok(())
    }
}

impl BinaryDecode for InitialState {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            room_speed: reader.read_u32()?,
            speedup: reader.read_u8()?,
            day: Observed::decode(reader)?,
            encounter_kind: Observed::decode(reader)?,
            packs: Observed::decode(reader)?,
            prng: PrngSnapshot::decode(reader)?,
            frame_times: reader.read_vec()?,
            player: BoardSnapshot::decode(reader)?,
            opponent: BoardSnapshot::decode(reader)?,
            particle_carry: if reader.is_eof() {
                Observed::Unavailable
            } else {
                Observed::decode(reader)?
            },
        })
    }
}

/// Observed HP and shield vitals for both combatants before or after an event.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct VitalSnapshot {
    pub player_hp: Observed<f64>,
    pub player_shield: Observed<f64>,
    pub opponent_hp: Observed<f64>,
    pub opponent_shield: Observed<f64>,
}

impl BinaryEncode for VitalSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        self.player_hp.encode(writer)?;
        self.player_shield.encode(writer)?;
        self.opponent_hp.encode(writer)?;
        self.opponent_shield.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for VitalSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            player_hp: Observed::decode(reader)?,
            player_shield: Observed::decode(reader)?,
            opponent_hp: Observed::decode(reader)?,
            opponent_shield: Observed::decode(reader)?,
        })
    }
}

/// Typed combat event payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum EventKind {
    Trigger {
        source_instance_id: Observed<u64>,
        source_slug: Observed<String>,
        multicast_index: Observed<u16>,
    },
    ProjectileSpawn {
        projectile_id: Observed<u64>,
        source_instance_id: Observed<u64>,
        target_side: Side,
        damage: Observed<f64>,
        is_crit: Observed<bool>,
    },
    ProjectileImpact {
        projectile_id: Observed<u64>,
        source_instance_id: Observed<u64>,
        target_side: Side,
        damage: Observed<f64>,
        is_crit: Observed<bool>,
        shield_absorbed: Observed<f64>,
    },
    DirectDamage {
        source_instance_id: Observed<u64>,
        target_side: Side,
        amount: Observed<f64>,
        is_crit: Observed<bool>,
        shield_absorbed: Observed<f64>,
    },
    StatusApply {
        source_instance_id: Observed<u64>,
        target_side: Side,
        status: String,
        stacks: Observed<f64>,
    },
    StatusTick {
        target_side: Side,
        status: String,
        stacks: Observed<f64>,
        amount: Observed<f64>,
    },
    Heal {
        source_instance_id: Observed<u64>,
        target_side: Side,
        amount: Observed<f64>,
    },
    ShieldGain {
        source_instance_id: Observed<u64>,
        target_side: Side,
        amount: Observed<f64>,
    },
    Cleanse {
        source_instance_id: Observed<u64>,
        target_side: Side,
        status: Observed<String>,
        stacks_removed: Observed<f64>,
    },
    Multicast {
        source_instance_id: Observed<u64>,
        count: Observed<u16>,
    },
    SuddenDeathTick {
        target_side: Side,
        damage: Observed<f64>,
        tick_index: Observed<u32>,
    },
    PrngCheckpoint {
        words: Observed<[u32; 16]>,
        cursor: Observed<u8>,
    },
    Death {
        target_side: Side,
    },
    Custom {
        name: String,
        value: Observed<f64>,
        note: String,
    },
}

impl EventKind {
    pub const fn variant_name(&self) -> &'static str {
        match self {
            Self::Trigger { .. } => "Trigger",
            Self::ProjectileSpawn { .. } => "ProjectileSpawn",
            Self::ProjectileImpact { .. } => "ProjectileImpact",
            Self::DirectDamage { .. } => "DirectDamage",
            Self::StatusApply { .. } => "StatusApply",
            Self::StatusTick { .. } => "StatusTick",
            Self::Heal { .. } => "Heal",
            Self::ShieldGain { .. } => "ShieldGain",
            Self::Cleanse { .. } => "Cleanse",
            Self::Multicast { .. } => "Multicast",
            Self::SuddenDeathTick { .. } => "SuddenDeathTick",
            Self::PrngCheckpoint { .. } => "PrngCheckpoint",
            Self::Death { .. } => "Death",
            Self::Custom { .. } => "Custom",
        }
    }
}

impl BinaryEncode for EventKind {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        match self {
            Self::Trigger {
                source_instance_id,
                source_slug,
                multicast_index,
            } => {
                writer.write_u8(0);
                source_instance_id.encode(writer)?;
                source_slug.encode(writer)?;
                multicast_index.encode(writer)?;
            }
            Self::ProjectileSpawn {
                projectile_id,
                source_instance_id,
                target_side,
                damage,
                is_crit,
            } => {
                writer.write_u8(1);
                projectile_id.encode(writer)?;
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                damage.encode(writer)?;
                is_crit.encode(writer)?;
            }
            Self::ProjectileImpact {
                projectile_id,
                source_instance_id,
                target_side,
                damage,
                is_crit,
                shield_absorbed,
            } => {
                writer.write_u8(2);
                projectile_id.encode(writer)?;
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                damage.encode(writer)?;
                is_crit.encode(writer)?;
                shield_absorbed.encode(writer)?;
            }
            Self::DirectDamage {
                source_instance_id,
                target_side,
                amount,
                is_crit,
                shield_absorbed,
            } => {
                writer.write_u8(3);
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                amount.encode(writer)?;
                is_crit.encode(writer)?;
                shield_absorbed.encode(writer)?;
            }
            Self::StatusApply {
                source_instance_id,
                target_side,
                status,
                stacks,
            } => {
                writer.write_u8(4);
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                writer.write_str(status)?;
                stacks.encode(writer)?;
            }
            Self::StatusTick {
                target_side,
                status,
                stacks,
                amount,
            } => {
                writer.write_u8(5);
                target_side.encode(writer)?;
                writer.write_str(status)?;
                stacks.encode(writer)?;
                amount.encode(writer)?;
            }
            Self::Heal {
                source_instance_id,
                target_side,
                amount,
            } => {
                writer.write_u8(6);
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                amount.encode(writer)?;
            }
            Self::ShieldGain {
                source_instance_id,
                target_side,
                amount,
            } => {
                writer.write_u8(7);
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                amount.encode(writer)?;
            }
            Self::Cleanse {
                source_instance_id,
                target_side,
                status,
                stacks_removed,
            } => {
                writer.write_u8(8);
                source_instance_id.encode(writer)?;
                target_side.encode(writer)?;
                status.encode(writer)?;
                stacks_removed.encode(writer)?;
            }
            Self::Multicast {
                source_instance_id,
                count,
            } => {
                writer.write_u8(9);
                source_instance_id.encode(writer)?;
                count.encode(writer)?;
            }
            Self::SuddenDeathTick {
                target_side,
                damage,
                tick_index,
            } => {
                writer.write_u8(10);
                target_side.encode(writer)?;
                damage.encode(writer)?;
                tick_index.encode(writer)?;
            }
            Self::PrngCheckpoint { words, cursor } => {
                writer.write_u8(11);
                words.encode(writer)?;
                cursor.encode(writer)?;
            }
            Self::Death { target_side } => {
                writer.write_u8(12);
                target_side.encode(writer)?;
            }
            Self::Custom { name, value, note } => {
                writer.write_u8(13);
                writer.write_str(name)?;
                value.encode(writer)?;
                writer.write_str(note)?;
            }
        }
        Ok(())
    }
}

impl BinaryDecode for EventKind {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        match reader.read_u8()? {
            0 => Ok(Self::Trigger {
                source_instance_id: Observed::decode(reader)?,
                source_slug: Observed::decode(reader)?,
                multicast_index: Observed::decode(reader)?,
            }),
            1 => Ok(Self::ProjectileSpawn {
                projectile_id: Observed::decode(reader)?,
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                damage: Observed::decode(reader)?,
                is_crit: Observed::decode(reader)?,
            }),
            2 => Ok(Self::ProjectileImpact {
                projectile_id: Observed::decode(reader)?,
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                damage: Observed::decode(reader)?,
                is_crit: Observed::decode(reader)?,
                shield_absorbed: Observed::decode(reader)?,
            }),
            3 => Ok(Self::DirectDamage {
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                amount: Observed::decode(reader)?,
                is_crit: Observed::decode(reader)?,
                shield_absorbed: Observed::decode(reader)?,
            }),
            4 => Ok(Self::StatusApply {
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                status: reader.read_str()?,
                stacks: Observed::decode(reader)?,
            }),
            5 => Ok(Self::StatusTick {
                target_side: Side::decode(reader)?,
                status: reader.read_str()?,
                stacks: Observed::decode(reader)?,
                amount: Observed::decode(reader)?,
            }),
            6 => Ok(Self::Heal {
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                amount: Observed::decode(reader)?,
            }),
            7 => Ok(Self::ShieldGain {
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                amount: Observed::decode(reader)?,
            }),
            8 => Ok(Self::Cleanse {
                source_instance_id: Observed::decode(reader)?,
                target_side: Side::decode(reader)?,
                status: Observed::decode(reader)?,
                stacks_removed: Observed::decode(reader)?,
            }),
            9 => Ok(Self::Multicast {
                source_instance_id: Observed::decode(reader)?,
                count: Observed::decode(reader)?,
            }),
            10 => Ok(Self::SuddenDeathTick {
                target_side: Side::decode(reader)?,
                damage: Observed::decode(reader)?,
                tick_index: Observed::decode(reader)?,
            }),
            11 => Ok(Self::PrngCheckpoint {
                words: Observed::decode(reader)?,
                cursor: Observed::decode(reader)?,
            }),
            12 => Ok(Self::Death {
                target_side: Side::decode(reader)?,
            }),
            13 => Ok(Self::Custom {
                name: reader.read_str()?,
                value: Observed::decode(reader)?,
                note: reader.read_str()?,
            }),
            tag => Err(WireError::InvalidEnumTag {
                kind: "EventKind",
                tag,
            }),
        }
    }
}

/// Single ordered recorded combat event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CombatEvent {
    pub tick: u32,
    pub order: u32,
    pub phase: EventPhase,
    pub side: Side,
    pub kind: EventKind,
    pub before: VitalSnapshot,
    pub after: VitalSnapshot,
    pub prng_cursor: Observed<u8>,
}

impl BinaryEncode for CombatEvent {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u32(self.tick);
        writer.write_u32(self.order);
        self.phase.encode(writer)?;
        self.side.encode(writer)?;
        self.kind.encode(writer)?;
        self.before.encode(writer)?;
        self.after.encode(writer)?;
        self.prng_cursor.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for CombatEvent {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            tick: reader.read_u32()?,
            order: reader.read_u32()?,
            phase: EventPhase::decode(reader)?,
            side: Side::decode(reader)?,
            kind: EventKind::decode(reader)?,
            before: VitalSnapshot::decode(reader)?,
            after: VitalSnapshot::decode(reader)?,
            prng_cursor: Observed::decode(reader)?,
        })
    }
}

/// Winner of an observed combat encounter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(u8)]
pub enum OutcomeWinner {
    Player = 0,
    Opponent = 1,
    Draw = 2,
}

impl OutcomeWinner {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, WireError> {
        match tag {
            0 => Ok(Self::Player),
            1 => Ok(Self::Opponent),
            2 => Ok(Self::Draw),
            other => Err(WireError::InvalidEnumTag {
                kind: "OutcomeWinner",
                tag: other,
            }),
        }
    }
}

impl fmt::Display for OutcomeWinner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player => f.write_str("Player"),
            Self::Opponent => f.write_str("Opponent"),
            Self::Draw => f.write_str("Draw"),
        }
    }
}

impl BinaryEncode for OutcomeWinner {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for OutcomeWinner {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Totals the game shows for one item after the fight.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ItemResult {
    pub side: Side,
    /// [`crate::ItemSnapshot::instance_id`] of the item in the starting state.
    pub instance_id: u64,
    pub triggers: Observed<u32>,
    pub damage: Observed<f64>,
    pub shield: Observed<f64>,
    pub heal: Observed<f64>,
}

impl BinaryEncode for ItemResult {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        self.side.encode(writer)?;
        writer.write_u64(self.instance_id);
        self.triggers.encode(writer)?;
        self.damage.encode(writer)?;
        self.shield.encode(writer)?;
        self.heal.encode(writer)
    }
}

impl BinaryDecode for ItemResult {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            side: Side::decode(reader)?,
            instance_id: reader.read_u64()?,
            triggers: Observed::decode(reader)?,
            damage: Observed::decode(reader)?,
            shield: Observed::decode(reader)?,
            heal: Observed::decode(reader)?,
        })
    }
}

/// Recorded final combat outcome.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct FinalState {
    pub winner: Observed<OutcomeWinner>,
    /// Tick on which the result check ended the fight.
    pub final_tick: Observed<u32>,
    pub tie_breaker_used: Observed<bool>,
    pub player_hp: Observed<f64>,
    pub player_shield: Observed<f64>,
    pub opponent_hp: Observed<f64>,
    pub opponent_shield: Observed<f64>,
    /// Items whose totals were observed.
    pub items: Vec<ItemResult>,
}

impl BinaryEncode for FinalState {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        self.winner.encode(writer)?;
        self.final_tick.encode(writer)?;
        self.tie_breaker_used.encode(writer)?;
        self.player_hp.encode(writer)?;
        self.player_shield.encode(writer)?;
        self.opponent_hp.encode(writer)?;
        self.opponent_shield.encode(writer)?;
        writer.write_vec(&self.items)?;
        Ok(())
    }
}

impl BinaryDecode for FinalState {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Ok(Self {
            winner: Observed::decode(reader)?,
            final_tick: Observed::decode(reader)?,
            tie_breaker_used: Observed::decode(reader)?,
            player_hp: Observed::decode(reader)?,
            player_shield: Observed::decode(reader)?,
            opponent_hp: Observed::decode(reader)?,
            opponent_shield: Observed::decode(reader)?,
            items: reader.read_vec()?,
        })
    }
}

/// Complete `.otfr` fight record document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FightRecord {
    pub header: BuildHeader,
    pub initial: InitialState,
    /// Every combat event in order. Unavailable when the recorder cannot observe the whole stream.
    pub events: Observed<Vec<CombatEvent>>,
    pub outcome: FinalState,
    /// State at the end of each observed tick. A missing tick was not observed.
    pub ticks: Vec<TickSample>,
}

impl FightRecord {
    /// The observed events, or none when the stream was not observed.
    pub fn events(&self) -> &[CombatEvent] {
        match &self.events {
            Observed::Observed(events) => events,
            Observed::Unavailable => &[],
        }
    }
}

impl Record for FightRecord {
    const MAGIC: [u8; 4] = OTFR_MAGIC;
    const FORMAT_VERSION: FormatVersion = OTFR_FORMAT_VERSION;

    fn write_sections(&self, writer: &mut SectionWriter) -> Result<(), WireError> {
        writer.write_encoded(FightSection::Header.to_u8(), &self.header)?;
        writer.write_encoded(FightSection::InitialState.to_u8(), &self.initial)?;
        writer.write_encoded(FightSection::Events.to_u8(), &self.events)?;
        writer.write_encoded(FightSection::FinalState.to_u8(), &self.outcome)?;
        writer.write_with(FightSection::Ticks.to_u8(), |w| w.write_vec(&self.ticks))?;
        Ok(())
    }

    fn read_sections(reader: &mut SectionReader<'_>) -> Result<Self, WireError> {
        let header = reader.read_decoded(FightSection::Header.to_u8())?;
        let initial = reader.read_decoded(FightSection::InitialState.to_u8())?;
        let events = reader.read_decoded(FightSection::Events.to_u8())?;
        let outcome = reader.read_decoded(FightSection::FinalState.to_u8())?;
        let ticks = reader.read_section(FightSection::Ticks.to_u8(), |r| r.read_vec())?;
        Ok(Self {
            header,
            initial,
            events,
            outcome,
            ticks,
        })
    }

    fn validate(&self) -> Result<(), Vec<Issue>> {
        validate_fight(self)
    }
}
