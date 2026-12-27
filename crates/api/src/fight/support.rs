//! What a simulated fight leaves out or cannot prove.

use super::{Fight, FightSetup, FightSide, Opponent};
use crate::tower::TowerCatalog;
use crate::{ApiError, Request, Tower};
use oakentower_catalog::RunRule;
use oakentower_combat::GameQuirk;
use oakentower_combat::effects::{
    self, AbilitySupport, NeededInput, ability_support, slot_support,
};
use oakentower_model::SlotKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportRequest {
    pub setup: FightSetup,
}

impl Request for SupportRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FightSupport {
    /// Whether everything that acts in the fight is simulated.
    pub complete: bool,
    /// Player first, items in slot order, then slots and encounters. A part can have several.
    pub notes: Vec<SupportNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SupportNote {
    pub side: FightSide,
    pub part: TowerPart,
    pub coverage: Coverage,
    /// The input that [`Coverage::MissingInput`] is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<MissingInput>,
    /// What exactly is open, as English text for developers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TowerPart {
    Item {
        id: u64,
        item: String,
        star: u8,
        slot: u8,
    },
    Slot {
        slot: u8,
        kind: String,
    },
    Encounter {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    /// It acts in the fight, and the simulator leaves it out.
    Unsupported,
    /// The simulator leaves it out because the request lacks a value.
    MissingInput,
    /// It pays off outside of the fight, which results do not show. The fight is complete.
    OutOfCombat,
    /// It is simulated, but not confirmed by a recorded fight.
    Unconfirmed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingInput {
    /// `stats.price` of the item.
    Price,
    /// `level` of the player's tower, also for an item of the opponent. Without the quirk
    /// `moon_knife_uses_player_level`, it is the one of the item's own tower.
    Level,
    /// `start_shield` of the tower.
    StartShield,
    /// `packs` of the setup.
    Packs,
}

/// Number of fights in `data/fixtures` that contain an item or a slot. The simulator reproduces
/// all of them. The test `recorded_fights_are_counted` checks the numbers.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recorded {
    /// By star.
    items: BTreeMap<String, [u32; 4]>,
    /// Slots with an item in them.
    slots: BTreeMap<String, u32>,
}

impl Recorded {
    pub fn load() -> Self {
        serde_json::from_str(include_str!("recorded.json")).expect("the file is part of the crate")
    }

    pub fn item(&self, id: &str, star: u8) -> u32 {
        self.items
            .get(id)
            .map_or(0, |fights| fights[usize::from(star)])
    }

    pub fn slot(&self, id: &str) -> u32 {
        self.slots.get(id).copied().unwrap_or(0)
    }
}

/// Input the ability needs. The simulator covers it as soon as the value is known.
pub(crate) fn needed_input(item: &str, star: u8) -> Option<MissingInput> {
    effects::needed_input(item, star).map(|input| match input {
        NeededInput::Price => MissingInput::Price,
        NeededInput::Level => MissingInput::Level,
        NeededInput::Pools => MissingInput::Packs,
    })
}

/// Items with a detail that no recording has settled.
fn open_detail(item: &str) -> Option<&'static str> {
    Some(match item {
        "fairy_orb" => "rounding of the cooldown it takes off, and which Type it picks",
        "frog_idol" => "number of Type buffs",
        "lunar_codex" => "hit distance of its projectile from some slots",
        "wild_magic" => WILD_MAGIC_DETAIL,
        "rainbow_rod" => "number and choice of its Types and Type buffs",
        _ => return None,
    })
}

const ARTILLERY_DETAIL: &str = "the extra bolts may land one tick earlier";

/// Input outside of a tower that its items need.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Known {
    /// Whether the level that Moon Knife reads is given.
    pub level: bool,
    /// Whether the packs for Wild Magic are given. `None` if the module cannot use them.
    pub packs: Option<bool>,
}

const WILD_MAGIC_DETAIL: &str = "random draws, the first tick and the 2x speed of the new item";

/// Notes for one tower.
pub(crate) fn notes(
    towers: &TowerCatalog,
    recorded: &Recorded,
    tower: &Tower,
    side: FightSide,
    known: Known,
) -> Vec<SupportNote> {
    let mut notes = Vec::new();
    let mut push = |part: &TowerPart, coverage, missing, detail| {
        notes.push(SupportNote {
            side,
            part: part.clone(),
            coverage,
            missing,
            detail,
        });
    };
    for (slot, item) in tower.items() {
        let (id, star) = (&item.item, item.star);
        let part = TowerPart::Item {
            id: item.id,
            item: id.clone(),
            star,
            slot,
        };
        let def = towers.items.get(id);
        let has_ability = def.is_some_and(|def| def.abilities[usize::from(star)].is_some());
        let needed = needed_input(id, star);
        if let Some(needed) = needed {
            let given = match needed {
                MissingInput::Price => item.stats.price.is_some(),
                MissingInput::Packs => known.packs.unwrap_or(false),
                _ => known.level,
            };
            if needed == MissingInput::Packs && known.packs.is_none() {
                push(&part, Coverage::Unsupported, None, None);
            } else if !given {
                push(&part, Coverage::MissingInput, Some(needed), None);
            }
        } else if has_ability {
            match ability_support(id, star, |_| true) {
                AbilitySupport::Modelled => {}
                AbilitySupport::OutOfCombat => push(&part, Coverage::OutOfCombat, None, None),
                AbilitySupport::Unmodelled => push(&part, Coverage::Unsupported, None, None),
            }
        }
        let detail = open_detail(id);
        if recorded.item(id, star) == 0 || detail.is_some() {
            push(&part, Coverage::Unconfirmed, None, detail);
        }
    }
    for (slot, content) in (0..).zip(&tower.slots) {
        let kind = SlotKind::parse(&content.kind);
        if content.item.is_none() || kind == SlotKind::Normal {
            continue;
        }
        let part = TowerPart::Slot {
            slot,
            kind: content.kind.clone(),
        };
        let detail = (kind == SlotKind::Artillery).then_some(ARTILLERY_DETAIL);
        match slot_support(&kind) {
            AbilitySupport::Unmodelled => push(&part, Coverage::Unsupported, None, None),
            AbilitySupport::OutOfCombat => push(&part, Coverage::OutOfCombat, None, None),
            AbilitySupport::Modelled if recorded.slot(&content.kind) == 0 || detail.is_some() => {
                push(&part, Coverage::Unconfirmed, None, detail);
            }
            AbilitySupport::Modelled => {}
        }
    }
    if tower.start_shield == 0.0 {
        for id in towers.options_with(tower, RunRule::FightShield) {
            let part = TowerPart::Encounter { id };
            let missing = Some(MissingInput::StartShield);
            push(&part, Coverage::MissingInput, missing, None);
        }
    }
    notes
}

pub(crate) fn is_complete(notes: &[SupportNote]) -> bool {
    let gap = |note: &SupportNote| {
        matches!(
            note.coverage,
            Coverage::Unsupported | Coverage::MissingInput
        )
    };
    !notes.iter().any(gap)
}

impl Fight {
    /// Lists everything on both towers that the simulator leaves out or that no recorded fight
    /// confirms.
    pub fn support(&self, request: &SupportRequest) -> Result<FightSupport, ApiError> {
        let setup = &request.setup;
        let quirks = self.check(setup)?;
        let own = |tower: &Tower| tower.level.is_some();
        let packs = Some(!setup.packs.is_empty());
        let list = |tower, side, level| {
            let known = Known { level, packs };
            notes(&self.towers, &self.recorded, tower, side, known)
        };
        let mut notes = list(&setup.player, FightSide::Player, own(&setup.player));
        if let Opponent::Tower { tower } = &setup.opponent {
            let level_known = if quirks.has(GameQuirk::MoonKnifeUsesPlayerLevel) {
                own(&setup.player)
            } else {
                own(tower)
            };
            notes.extend(list(tower, FightSide::Opponent, level_known));
        }
        Ok(FightSupport {
            complete: is_complete(&notes),
            notes,
        })
    }
}
