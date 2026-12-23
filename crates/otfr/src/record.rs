use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::format::{
    BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, OTFR_FORMAT_VERSION, OTFR_MAGIC,
    OtfrError, SectionTag, crc32,
};
use crate::metadata::{BuildHeader, Observed};

/// Combatant or environmental side associated with an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

    pub fn from_u8(tag: u8) -> Result<Self, OtfrError> {
        match tag {
            0 => Ok(Self::Player),
            1 => Ok(Self::Opponent),
            2 => Ok(Self::Both),
            3 => Ok(Self::Environment),
            other => Err(OtfrError::InvalidEnumTag {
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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for Side {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Phase within the combat tick lifecycle where an event occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

    pub fn from_u8(tag: u8) -> Result<Self, OtfrError> {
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
            other => Err(OtfrError::InvalidEnumTag {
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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for EventPhase {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Captured WELL512 PRNG state at combat start.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrngSnapshot {
    pub words: Observed<[u32; 16]>,
    pub cursor: Observed<u8>,
    pub saved_seed: Observed<u32>,
}

impl BinaryEncode for PrngSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        self.words.encode(writer)?;
        self.cursor.encode(writer)?;
        self.saved_seed.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for PrngSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            words: Observed::decode(reader)?,
            cursor: Observed::decode(reader)?,
            saved_seed: Observed::decode(reader)?,
        })
    }
}

/// Snapshot of a single board slot at combat start.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotSnapshot {
    pub index: u16,
    pub slot_kind: String,
    pub position: Observed<(f64, f64)>,
}

impl BinaryEncode for SlotSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u16(self.index);
        writer.write_str(&self.slot_kind)?;
        self.position.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for SlotSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            index: reader.read_u16()?,
            slot_kind: reader.read_str()?,
            position: Observed::decode(reader)?,
        })
    }
}

/// Key/value numeric metadata tag attached to an item snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct NumericTag {
    pub key: String,
    pub value: f64,
}

impl BinaryEncode for NumericTag {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_str(&self.key)?;
        writer.write_f64(self.value);
        Ok(())
    }
}

impl BinaryDecode for NumericTag {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            key: reader.read_str()?,
            value: reader.read_f64()?,
        })
    }
}

/// Snapshot of an equipped item instance at combat start.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemSnapshot {
    pub instance_id: u64,
    pub slug: String,
    pub slot_index: u16,
    pub tier: u8,
    pub cooldown: f64,
    pub base_cooldown: f64,
    pub damage: f64,
    pub crit_percent: f64,
    pub position: Observed<(f64, f64)>,
    pub extra_tags: Vec<NumericTag>,
}

impl BinaryEncode for ItemSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u64(self.instance_id);
        writer.write_str(&self.slug)?;
        writer.write_u16(self.slot_index);
        writer.write_u8(self.tier);
        writer.write_f64(self.cooldown);
        writer.write_f64(self.base_cooldown);
        writer.write_f64(self.damage);
        writer.write_f64(self.crit_percent);
        self.position.encode(writer)?;
        writer.write_vec(&self.extra_tags)?;
        Ok(())
    }
}

impl BinaryDecode for ItemSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            instance_id: reader.read_u64()?,
            slug: reader.read_str()?,
            slot_index: reader.read_u16()?,
            tier: reader.read_u8()?,
            cooldown: reader.read_f64()?,
            base_cooldown: reader.read_f64()?,
            damage: reader.read_f64()?,
            crit_percent: reader.read_f64()?,
            position: Observed::decode(reader)?,
            extra_tags: reader.read_vec()?,
        })
    }
}

/// Snapshot of one side's board and vitals at combat start.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardSnapshot {
    pub hp: f64,
    pub max_hp: f64,
    pub shield: f64,
    pub slots: Vec<SlotSnapshot>,
    pub items: Vec<ItemSnapshot>,
    pub perks: Vec<String>,
    pub potions: Vec<String>,
}

impl BinaryEncode for BoardSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_f64(self.hp);
        writer.write_f64(self.max_hp);
        writer.write_f64(self.shield);
        writer.write_vec(&self.slots)?;
        writer.write_vec(&self.items)?;
        writer.write_vec(&self.perks)?;
        writer.write_vec(&self.potions)?;
        Ok(())
    }
}

impl BinaryDecode for BoardSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            hp: reader.read_f64()?,
            max_hp: reader.read_f64()?,
            shield: reader.read_f64()?,
            slots: reader.read_vec()?,
            items: reader.read_vec()?,
            perks: reader.read_vec()?,
            potions: reader.read_vec()?,
        })
    }
}

/// Complete initial state passed to a replay simulator.
#[derive(Debug, Clone, PartialEq)]
pub struct InitialState {
    pub room_speed: u32,
    pub speedup: u8,
    pub day: Observed<u16>,
    pub encounter_kind: Observed<String>,
    pub prng: PrngSnapshot,
    pub player: BoardSnapshot,
    pub opponent: BoardSnapshot,
}

impl BinaryEncode for InitialState {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u32(self.room_speed);
        writer.write_u8(self.speedup);
        self.day.encode(writer)?;
        self.encounter_kind.encode(writer)?;
        self.prng.encode(writer)?;
        self.player.encode(writer)?;
        self.opponent.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for InitialState {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            room_speed: reader.read_u32()?,
            speedup: reader.read_u8()?,
            day: Observed::decode(reader)?,
            encounter_kind: Observed::decode(reader)?,
            prng: PrngSnapshot::decode(reader)?,
            player: BoardSnapshot::decode(reader)?,
            opponent: BoardSnapshot::decode(reader)?,
        })
    }
}

/// Observed HP and shield vitals for both combatants before or after an event.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VitalSnapshot {
    pub player_hp: Observed<f64>,
    pub player_shield: Observed<f64>,
    pub opponent_hp: Observed<f64>,
    pub opponent_shield: Observed<f64>,
}

impl BinaryEncode for VitalSnapshot {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        self.player_hp.encode(writer)?;
        self.player_shield.encode(writer)?;
        self.opponent_hp.encode(writer)?;
        self.opponent_shield.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for VitalSnapshot {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            player_hp: Observed::decode(reader)?,
            player_shield: Observed::decode(reader)?,
            opponent_hp: Observed::decode(reader)?,
            opponent_shield: Observed::decode(reader)?,
        })
    }
}

/// Typed combat event payload.
#[derive(Debug, Clone, PartialEq)]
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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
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
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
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
            tag => Err(OtfrError::InvalidEnumTag {
                kind: "EventKind",
                tag,
            }),
        }
    }
}

/// Single ordered recorded combat event.
#[derive(Debug, Clone, PartialEq)]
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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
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
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

    pub fn from_u8(tag: u8) -> Result<Self, OtfrError> {
        match tag {
            0 => Ok(Self::Player),
            1 => Ok(Self::Opponent),
            2 => Ok(Self::Draw),
            other => Err(OtfrError::InvalidEnumTag {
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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for OutcomeWinner {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Recorded final combat outcome.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FinalState {
    pub winner: Observed<OutcomeWinner>,
    pub final_tick: Observed<u32>,
    pub tie_breaker_used: Observed<bool>,
    pub player_hp: Observed<f64>,
    pub player_shield: Observed<f64>,
    pub opponent_hp: Observed<f64>,
    pub opponent_shield: Observed<f64>,
}

impl BinaryEncode for FinalState {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        self.winner.encode(writer)?;
        self.final_tick.encode(writer)?;
        self.tie_breaker_used.encode(writer)?;
        self.player_hp.encode(writer)?;
        self.player_shield.encode(writer)?;
        self.opponent_hp.encode(writer)?;
        self.opponent_shield.encode(writer)?;
        Ok(())
    }
}

impl BinaryDecode for FinalState {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Ok(Self {
            winner: Observed::decode(reader)?,
            final_tick: Observed::decode(reader)?,
            tie_breaker_used: Observed::decode(reader)?,
            player_hp: Observed::decode(reader)?,
            player_shield: Observed::decode(reader)?,
            opponent_hp: Observed::decode(reader)?,
            opponent_shield: Observed::decode(reader)?,
        })
    }
}

/// Complete `.otfr` combat fixture document.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatFixture {
    pub header: BuildHeader,
    pub initial: InitialState,
    pub events: Vec<CombatEvent>,
    pub outcome: FinalState,
}

/// Encodes a [`CombatFixture`] into its canonical binary `.otfr` representation.
pub fn encode_fixture(fixture: &CombatFixture) -> Result<Vec<u8>, OtfrError> {
    if fixture.header.format_version != OTFR_FORMAT_VERSION {
        return Err(OtfrError::UnsupportedVersion {
            found: fixture.header.format_version,
            supported: OTFR_FORMAT_VERSION,
        });
    }

    let mut header_buf = BinaryWriter::new();
    fixture.header.encode(&mut header_buf)?;

    let mut initial_buf = BinaryWriter::new();
    fixture.initial.encode(&mut initial_buf)?;

    let mut events_buf = BinaryWriter::new();
    events_buf.write_vec(&fixture.events)?;

    let mut outcome_buf = BinaryWriter::new();
    fixture.outcome.encode(&mut outcome_buf)?;

    let mut payload = BinaryWriter::new();
    payload.write_section(SectionTag::Header, header_buf.as_slice())?;
    payload.write_section(SectionTag::InitialState, initial_buf.as_slice())?;
    payload.write_section(SectionTag::Events, events_buf.as_slice())?;
    payload.write_section(SectionTag::FinalState, outcome_buf.as_slice())?;
    payload.write_section(SectionTag::EndOfFile, &[])?;

    let payload_bytes = payload.into_inner();
    let payload_len =
        u32::try_from(payload_bytes.len()).map_err(|_| OtfrError::LengthOverflow("payload"))?;

    let mut out = BinaryWriter::with_capacity(12 + payload_bytes.len() + 4);
    out.write_bytes(&OTFR_MAGIC);
    out.write_u16(OTFR_FORMAT_VERSION);
    out.write_u16(0); // reserved flags
    out.write_u32(payload_len);
    out.write_bytes(&payload_bytes);

    let checksum = crc32(out.as_slice());
    out.write_u32(checksum);
    Ok(out.into_inner())
}

/// Encodes and writes a [`CombatFixture`] to any [`Write`] destination.
pub fn write_fixture<W: Write>(fixture: &CombatFixture, mut writer: W) -> Result<(), OtfrError> {
    let bytes = encode_fixture(fixture)?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

/// Encodes and writes a [`CombatFixture`] to a file at `path`.
pub fn write_fixture_to_path(
    fixture: &CombatFixture,
    path: impl AsRef<Path>,
) -> Result<(), OtfrError> {
    let file = File::create(path)?;
    write_fixture(fixture, BufWriter::new(file))
}
