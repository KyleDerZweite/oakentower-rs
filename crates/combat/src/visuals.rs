//! Random draws of visual effects.
//!
//! Effects on the screen use the random stream of the fight, so each one shifts every later Crit,
//! target and random choice. [`SimConfig::exact_visuals`](crate::SimConfig::exact_visuals) draws
//! them in the order of the game, so a fight can be repeated from its recorded random state.

use oakentower_records::{FightRecord, Observed, Side};
use oakentower_rng::{Random, Well512, draws};

use crate::effects::{
    CombatSignal, count_unique, find_adjacent_items, find_facing_item, has_only_unique_types,
    is_bomb_item,
};
use crate::mechanics::projectile::ProjectileKind;
use crate::state::{CombatItem, CombatState, TowerCombatState};
use crate::status::StatusKind;

/// Dust particles the background creates per second of real time, at any game speed.
const PARTICLES_PER_SECOND: f64 = 80.0;

/// Upper limit of the dust of one frame, far above the 80 of a frame that hangs for a second.
/// It bounds the work for a damaged recording.
const MAX_PARTICLES: f64 = 10_000.0;

/// Draws of one dust particle: its position, then its size, lifetime and movement.
pub(crate) const PARTICLE_WORDS: u32 = 7;

/// Draws of a number that shows damage or healing: its position.
pub(crate) const NUMBER_WORDS: u32 = 4;

/// Draws of a text above an item: its target position.
pub(crate) const TEXT_WORDS: u32 = 4;

/// Draws of a text that moves once more.
const SETTLING_WORDS: u32 = 2;

/// Draws of a flash on an item: its angle.
const FLASH_WORDS: u32 = 2;

/// Draws of the target height every cast picks, even without a projectile.
pub(crate) const TARGET_HEIGHT_WORDS: u32 = 2;

/// Draws of one Shock flash next to its number: position and angle.
pub(crate) const SHOCK_FLASH_WORDS: u32 = 6;

/// Draws of the particles for one heal on a Vitality Slot.
pub(crate) const VITALITY_WORDS: u32 = 26 * 5;

/// Draws of one Sudden Death flame.
const FLAME_WORDS: u32 = 4;

/// Draws of one piece that breaks off a tower.
const TOWER_PIECE_WORDS: u32 = 14;

/// Draws of the pieces that break off a tower. Their number depends on the share of HP and Shield
/// a hit takes, before Shield reduces it.
pub(crate) fn tower_piece_words(damage: f64, max_hp: f64, shield: f64) -> u32 {
    let total = max_hp + shield;
    let pieces = if damage >= total / 2.5 {
        8
    } else if damage >= total / 4.0 {
        5
    } else if damage >= total / 7.0 {
        3
    } else {
        0
    };
    pieces * TOWER_PIECE_WORDS
}

/// Draws that choose the sound of a cast. Only blades, maces and cards have more than one.
pub(crate) fn cast_sound_words(slug: &str) -> u32 {
    u32::from(matches!(
        slug,
        "a_thousand_cuts"
            | "arcane_cleaver"
            | "arcane_mace"
            | "astral_hammer"
            | "astralis"
            | "black_rose"
            | "chopper"
            | "cobalt_spear"
            | "cutlass"
            | "diamond_axe"
            | "divine_axe"
            | "draconic_spear"
            | "eclipse"
            | "emerald_sword"
            | "executioner"
            | "fiery_war_axe"
            | "fire_mace"
            | "glacier"
            | "glass_knife"
            | "harbinger"
            | "healers_oath"
            | "high_blade"
            | "icy_axe"
            | "jack_of_clubs"
            | "kings_blade"
            | "kingslayer"
            | "lightblade"
            | "molten_core"
            | "moon_knife"
            | "moonstone"
            | "morning_star"
            | "nightfall"
            | "noble_spear"
            | "novice_blade"
            | "opal_knife"
            | "outdoor_knife"
            | "paladins_hammer"
            | "queen_of_hearts"
            | "redemption"
            | "refined_spear"
            | "rusty_cleaver"
            | "sanguine_blade"
            | "sharpsteel"
            | "silver_lance"
            | "six_of_clubs"
            | "solaris"
            | "soulsplitter"
            | "spikey_mace"
            | "stormpike"
            | "topaz_spear"
            | "trident"
            | "twilights_edge"
            | "two_of_diamonds"
            | "void_stinger"
            | "voidspike"
    ))
}

/// Texts with which an item answers a signal.
fn reaction_texts(tower: &TowerCombatState, it: &CombatItem, signal: CombatSignal) -> u32 {
    match (it.slug.as_str(), signal) {
        // At 4 stars every item of the tower shows the text.
        ("frostbound", CombatSignal::Crit) if it.tier >= 3 => count(tower, |_| true),
        ("frostbound", CombatSignal::Crit)
        | ("hand_of_blood", CombatSignal::Lifestole { .. })
        | ("void_stinger" | "voidspike", CombatSignal::DebuffApplied { .. }) => 1,
        ("winters_embrace", CombatSignal::Crit) => 1 + u32::from(it.tier >= 3),
        ("redemption", CombatSignal::Healed { .. }) => 2,
        ("glacier", CombatSignal::Triggered { source_idx })
            if tower.items[source_idx].in_pack("Frosty") =>
        {
            1 + u32::from(it.tier >= 2)
        }
        ("razorleaf", CombatSignal::Triggered { source_idx })
            if tower.items[source_idx].in_pack("Elven")
                && tower.items[source_idx].slug != "razorleaf" =>
        {
            1
        }
        ("venomstrike", CombatSignal::PoisonTriggered) => u32::from(it.tier >= 2),
        (
            "blazing_bull",
            CombatSignal::DebuffApplied {
                kind: StatusKind::Burn,
                ..
            },
        ) => 1 + u32::from(it.tier == 2),
        (
            "fiery_war_axe",
            CombatSignal::DebuffApplied {
                kind: StatusKind::Burn,
                ..
            },
        ) => 1 + u32::from(it.tier >= 3),
        _ => 0,
    }
}

/// Effects with which the items of a tower answer a signal.
pub(crate) fn reaction_draws(tower: &TowerCombatState, signal: CombatSignal) -> EffectDraws {
    let active = || tower.items.iter().filter(|it| it.active);
    let texts = active().map(|it| reaction_texts(tower, it, signal)).sum();
    let flashes = count(tower, |it| {
        matches!(
            (it.slug.as_str(), signal),
            ("frostbound", CombatSignal::Crit) | ("hand_of_blood", CombatSignal::Lifestole { .. })
        )
    });
    let numbers = match signal {
        // Any number of Red Roses heals once more.
        CombatSignal::Lifestole { .. } => {
            count(tower, |it| it.slug == "crimson_amulet" && it.tier >= 3)
                + count(tower, |it| it.slug == "red_rose").min(1)
        }
        _ => 0,
    };
    EffectDraws::new(texts, flashes, numbers * NUMBER_WORDS)
}

/// Draws with which the items of a tower answer a Crit of its enemy. Frostbound flashes, but
/// gains nothing.
pub(crate) fn enemy_crit_words(tower: &TowerCombatState) -> u32 {
    count(tower, |it| it.slug == "frostbound") * FLASH_WORDS
}

/// What an effect shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EffectDraws {
    texts: u32,
    flashes: u32,
    /// Draws of everything else, mostly particles.
    other: u32,
}

impl EffectDraws {
    const fn new(texts: u32, flashes: u32, other: u32) -> Self {
        Self {
            texts,
            flashes,
            other,
        }
    }

    /// Draws on the tick of the effect.
    pub(crate) const fn words(self) -> u32 {
        self.texts * TEXT_WORDS + self.flashes * FLASH_WORDS + self.other
    }

    /// Draws on the next tick, when the texts on the opponent's items move once more. Those on
    /// the player's items do not.
    pub(crate) const fn settling_words(self, owner: Side) -> u32 {
        match owner {
            Side::Opponent => self.texts * SETTLING_WORDS,
            _ => 0,
        }
    }

    const fn and(self, other: u32) -> Self {
        Self::new(self.texts, self.flashes, self.other + other)
    }
}

/// Active items of a tower that `accepts` lets through.
fn count(tower: &TowerCombatState, accepts: impl Fn(&CombatItem) -> bool) -> u32 {
    tower
        .items
        .iter()
        .filter(|it| it.active && accepts(it))
        .count() as u32
}

/// Items whose casts pick one of several pictures.
fn picks_picture(slug: &str) -> bool {
    matches!(
        slug,
        "arcane_cleaver"
            | "arcane_mace"
            | "astral_hammer"
            | "black_rose"
            | "blazing_bull"
            | "blood_pact"
            | "bone_club"
            | "brass_knife"
            | "brass_shield"
            | "bulwark"
            | "chopper"
            | "cobalt_spear"
            | "crook"
            | "cursed_tiara"
            | "cutlass"
            | "diamond_axe"
            | "divine_axe"
            | "dragonbone"
            | "dusk_shield"
            | "eclipse"
            | "elven_shield"
            | "emerald_sword"
            | "executioner"
            | "glacier"
            | "harbinger"
            | "healers_oath"
            | "high_blade"
            | "holy_sigil"
            | "honing_steel"
            | "hook"
            | "hunters_tome"
            | "ice_spear"
            | "icy_axe"
            | "kingslayer"
            | "lifeguard"
            | "lightblade"
            | "lost_fragment"
            | "mace_study"
            | "molten_core"
            | "moon_knife"
            | "moonstone"
            | "morning_star"
            | "multitool"
            | "nightbloom"
            | "nightfall"
            | "noble_spear"
            | "novice_blade"
            | "opal_knife"
            | "outdoor_knife"
            | "paladins_hammer"
            | "pan"
            | "poison_dagger"
            | "protector"
            | "red_rose"
            | "redemption"
            | "refined_spear"
            | "ruby_knife"
            | "runic_shield"
            | "rusty_cleaver"
            | "sanguine_blade"
            | "shardfang"
            | "sharpsteel"
            | "silver_lance"
            | "solaris"
            | "soulsplitter"
            | "spikey_mace"
            | "stake"
            | "stormguard"
            | "stormpike"
            | "sturdy_shield"
            | "talon"
            | "topaz_spear"
            | "trident"
            | "turnbound_ring"
            | "twilights_edge"
            | "vlado_s_mirror"
            | "void_stinger"
            | "voidspike"
            | "warrior_shield"
    )
}

/// Texts for one gain of gold. Every Cutlass answers it.
fn gold_texts(tower: &TowerCombatState) -> u32 {
    1 + count(tower, |it| it.slug == "cutlass" && it.tier >= 2)
}

/// What an item shows on each of its casts, after the hit. `crits` is `true` for a critical cast.
///
/// Items whose draws are not known for certain are missing here. A fight with one of them leaves
/// the recorded random stream at its first cast.
pub(crate) fn cast_draws(
    state: &CombatState,
    owner: Side,
    index: usize,
    crits: bool,
) -> EffectDraws {
    let tower = state.tower(owner);
    let it = &tower.items[index];
    let star = it.tier;
    // `texts` on each affected item, without and with a flash.
    let shown = |items: u32, texts: u32| EffectDraws::new(items * texts, 0, 0);
    let flashing = |items: u32, texts: u32| EffectDraws::new(items * texts, items, 0);
    let particles = |words: u32| EffectDraws::new(0, 0, words);
    let in_pack = |pack: &'static str| count(tower, |it| it.in_pack(pack));
    let others =
        |pack: &'static str| count(tower, |other| other.in_pack(pack) && other.slug != it.slug);
    let tagged = |tag: &'static str| count(tower, |it| it.has_tag(tag));
    let dreads = || count(tower, |it| it.slug == "dread");
    let everyone = count(tower, |_| true);
    let faces = |accepts: fn(&CombatItem) -> bool| {
        let faced = find_facing_item(state, owner, index).map(|idx| &tower.items[idx]);
        u32::from(faced.is_some_and(accepts))
    };
    let adjacent = || find_adjacent_items(state, owner, it.slot_index).len() as u32;
    let effect = match (it.slug.as_str(), star) {
        // On other items.
        ("blood_pact", _) => flashing(in_pack("Vampire"), 1),
        ("chopper", 3..) => flashing(tagged("Axe"), 2),
        ("coffin", 2..) => flashing(dreads(), 1).and(41),
        ("dread", 0..=1) if (it.trigger_count + 1).is_multiple_of(2) => flashing(1, 1),
        ("dread", 2) if (it.trigger_count + 1).is_multiple_of(2) => flashing(dreads(), 1),
        ("dread", 3..) | ("vlado_s_mirror", 2..) => flashing(dreads(), 1),
        ("flare", _) => shown(count(tower, |it| it.effective_burn() > 0.0), 1),
        ("elvish_orb", _) => shown(faces(|it| it.in_pack("Elven")), 1),
        ("frozen_orb", _) => shown(others("Frosty"), if star >= 3 { 2 } else { 1 }),
        ("harp", _) => flashing(count(tower, |it| it.type_count() >= 3), 1).and(2),
        ("honing_steel", _) => flashing(everyone, 1),
        ("how_to_grow", 0..=2) => flashing(faces(|it| it.in_pack("Elven")), 1),
        ("how_to_grow", 3..) => flashing(in_pack("Elven"), 1),
        ("lapis_lazuli", _) => flashing(others("Moon"), if star >= 3 { 2 } else { 1 }),
        ("lost_fragment", _) => shown(faces(|_| true) + u32::from(star < 2), 1),
        ("mace_study", 0..=1) => flashing(faces(|it| it.has_tag("Mace")), 1),
        ("mace_study", 2) => flashing(faces(|it| it.has_tag("Mace")), 2),
        ("mace_study", 3..) => flashing(tagged("Mace"), 2),
        ("modern_archery", 0..=1) => shown(faces(|it| it.has_bow_tag), 1),
        ("modern_archery", _) => {
            let bows = count(tower, |it| it.has_bow_tag);
            shown(bows, if star >= 3 { 2 } else { 1 })
        }
        ("multitool", 0..=2) => shown(others("Goblin"), 1),
        ("natures_call", 0..=2) => flashing(faces(|_| true), 1).and(2),
        ("natures_call", 3..) => particles(2),
        ("spyglass", _) => shown(adjacent(), if star >= 3 { 2 } else { 1 }),
        ("sword_techniques", 0..=2) => flashing(faces(|it| it.has_tag("Sword")), 2),
        ("sword_techniques", 3..) => flashing(tagged("Sword"), 2),
        ("trigem", 0..=2) if has_only_unique_types(state, owner) => shown(everyone, 1),
        ("trigem", 3..) => shown(everyone, 2),
        ("warhorn", 0..=2) => shown(adjacent(), 1),
        ("warhorn", 3..) => shown(everyone, 1),
        ("woodchopping", _) => flashing(tagged("Axe"), if star >= 3 { 2 } else { 1 }),
        ("wrench", _) => shown(faces(|it| it.in_pack("Goblin")), 1).and(2),
        // On the item itself.
        ("brass_knife" | "hoard", _) => shown(gold_texts(tower), 1),
        ("brass_shield", 0..=1) if it.casts.is_multiple_of(3) => shown(gold_texts(tower), 1),
        ("brass_shield", 2) if it.casts.is_multiple_of(3) => shown(gold_texts(tower) + 1, 1),
        ("brass_shield", 3..) => shown(gold_texts(tower) + 1, 1),
        ("fairytale", 1..) if it.casts.is_multiple_of(2) => shown(1, 1),
        ("ruby_knife", 2..) if it.casts == 1 => shown(1, 1),
        ("bulwark" | "healing_word" | "hook" | "ice_spear" | "hunters_tome", 0..=1)
        | ("bulwark" | "healing_word" | "hook", 2..)
        | ("dragon_orb" | "dream_catcher" | "rusty_cleaver", 0..=2)
        | ("candle" | "fire_orb" | "time_pendant", 0..=1)
        | ("midas_diary", 1 | 3)
        | ("piggy_bank", 0)
        | ("poison_dagger", 1..)
        | ("bone_club" | "crescentshot" | "fire_mace" | "runic_shield" | "wildfire", 2..)
        | ("amethyst_bow" | "molten_bow" | "moon_knife", 3..) => shown(1, 1),
        ("arcane_mace" | "dragon_orb", 3..)
        | ("hunters_tome" | "ice_spear", 2..)
        | ("opal_knife", 2) => shown(2, 1),
        ("arcane_cleaver", 3..) => shown(4, 1),
        ("mythic_rod", 0..=2) if !has_only_unique_types(state, owner) => EffectDraws::default(),
        ("anvil" | "mythic_rod", 0..=2)
        | ("air_blast" | "venom_ring", _)
        | ("pan", 0)
        | ("kingslayer", 2..)
        | ("arson_bomb" | "bio_bomb" | "heavy_bomb" | "rusty_cleaver", 3..) => flashing(1, 1),
        ("sharpsteel", 0..=2) if crits => flashing(1, 1),
        ("sharpsteel", 3..) if crits => flashing(everyone, 1),
        ("mythic_rod", 3..) => flashing(1, 2),
        // Particles.
        ("anvil", 3..) => particles(78),
        ("bomb_wagon", star) => {
            let new_bombs = [1, 2, 3, 5][usize::from(star.min(3))];
            flashing(count(tower, |it| is_bomb_item(&it.slug)), 1).and(77 + new_bombs)
        }
        ("cannon", _) => particles(80),
        ("cauldron", 0..=1) => particles(50),
        ("coffin" | "conjure_spear", _) => particles(41),
        ("divine_axe", 0..=2) if it.casts.is_multiple_of(3) => particles(50),
        ("divine_axe", 3..) => particles(25),
        ("dragons_call", star) => {
            let bow = |it: &CombatItem| it.has_bow_tag;
            let bows = count(tower, bow);
            let triggers = if star < 2 {
                count_unique(state, owner, bow) as u32 == bows
            } else {
                bows > 1
            };
            particles(120 * u32::from(triggers))
        }
        ("morning_star", 0..=1) if it.casts.is_multiple_of(2) => particles(29),
        ("mug_of_bock", _) => particles(88),
        ("paladins_hammer", 2) => particles(25),
        ("paladins_hammer", 3..) | ("stormguard", 0..=1) => shown(1, 1).and(25),
        // Only the first two casts strengthen the staff.
        ("petal_staff", 0..=2) if it.casts > 2 => particles(143),
        ("petal_staff", _) => flashing(1, 1).and(143),
        ("recharge_rod", _) => flashing(faces(|it| it.max_charges.is_some()), 1).and(36),
        ("silver_lance", 2..) => particles(1),
        ("stormpike", 2) => flashing(1, 2).and(15),
        ("stormpike", 3..) => flashing(1, 2).and(25),
        _ => EffectDraws::default(),
    };
    effect.and(u32::from(picks_picture(&it.slug)))
}

/// What an Amethyst Bow shows when it rolls its Bleed.
pub(crate) const AMETHYST_BOW_DRAWS: EffectDraws = EffectDraws::new(1, 0, 40);

/// What a Diamond Axe shows when the casts of the item it faces give it debuffs.
pub(crate) const DIAMOND_AXE_DRAWS: EffectDraws = EffectDraws::new(2, 1, 0);

/// What a Start of Combat effect shows, with the same gaps as [`cast_draws`].
pub(crate) fn start_of_combat_draws(tower: &TowerCombatState, index: usize) -> EffectDraws {
    let it = &tower.items[index];
    // `texts` and a flash on each affected item.
    let each = |items: u32, texts: u32| EffectDraws::new(items * texts, items, 0);
    // One text on the item itself and a flash on each item it counts.
    let counted = |items: u32| EffectDraws::new(1, items, 0);
    let in_pack = |pack: &'static str| count(tower, |it| it.in_pack(pack));
    let tagged = |tag: &'static str| count(tower, |it| it.has_tag(tag));
    match (it.slug.as_str(), it.tier) {
        ("black_rose", _) => each(tagged("Sword"), 2).and(1),
        ("chopper", 0..=1) => each(tagged("Axe"), 1),
        ("chopper", 2) => each(tagged("Axe"), 2),
        ("eclipse", 0..=2) => counted(in_pack("Dark")),
        ("eclipse", 3..) => each(in_pack("Dark"), 1),
        ("emerald_sword", _) => each(in_pack("Crystal"), 1),
        ("molten_core", _) => each(tagged("Sword"), 1).and(50),
        ("moonstone", 2..) => counted(in_pack("Moon")),
        ("moonveil", _) => each(in_pack("Moon"), 1).and(1),
        ("talon", star) => each(count(tower, |_| true), if star >= 3 { 2 } else { 1 }),
        ("tome_of_blades", _) if count(tower, |it| it.has_dagger_tag) >= 3 => {
            EffectDraws::new(1, 0, 50)
        }
        // One text and one flash on the item itself.
        ("bat_wing" | "cursed_tiara", _)
        | ("refined_bow", 0..=2)
        | ("marrow" | "outdoor_knife" | "soulsplitter" | "spikey_mace" | "war_bow", 0..=1)
        | ("high_blade" | "twilights_edge", _)
        | ("noble_spear", 2..)
        | ("regular_bow", 2)
        | ("butterflies" | "refined_spear" | "snowflakes", 2..)
        | ("doom_guide" | "kingslayer", 3..) => EffectDraws::new(1, 1, 0),
        ("refined_bow", 3..) => EffectDraws::new(0, 1, 0),
        ("marrow" | "outdoor_knife" | "soulsplitter" | "spikey_mace", 2..)
        | ("nightfall", _)
        | ("war_bow", 2)
        | ("regular_bow", 3..) => EffectDraws::new(2, 1, 0),
        ("war_bow", 3..) => EffectDraws::new(3, 1, 0),
        ("the_pyramid", 0) | ("sturdy_shield", 3..) => EffectDraws::new(1, 0, 0),
        ("solaris", 2..) => EffectDraws::new(2, 0, 0),
        ("astral_hammer", 2) => EffectDraws::new(2, 0, 50),
        ("astral_hammer", 3..) => EffectDraws::new(1, 0, 50),
        ("stormguard", 3..) => EffectDraws::new(1, 0, 25),
        ("trident", _) | ("topaz_spear", 2..) => EffectDraws::new(0, 0, 50),
        ("dusk_shield", _) => EffectDraws::new(0, 0, 63),
        ("decay", _) => EffectDraws::new(0, 0, 77),
        _ => EffectDraws::default(),
    }
}

/// Draws of the explosion of a projectile, before and after its own Crit roll.
pub(crate) fn impact_words(kind: ProjectileKind) -> (u32, u32) {
    match kind {
        ProjectileKind::Arrow
        | ProjectileKind::Dagger
        | ProjectileKind::HeavyArrow
        | ProjectileKind::StormShot
        | ProjectileKind::Wind => (0, 1),
        ProjectileKind::FlutteringShot => (0, 2),
        ProjectileKind::Artillery | ProjectileKind::Razorleaf => (0, 25),
        ProjectileKind::DragonShot => (0, 36),
        ProjectileKind::WickedStaff => (0, 40),
        ProjectileKind::ArcingArrow | ProjectileKind::Skybolt => (0, 41),
        ProjectileKind::BatShot => (0, 42),
        ProjectileKind::Wasp => (0, 46),
        ProjectileKind::Hex | ProjectileKind::Snowflake | ProjectileKind::Star => (25, 0),
        ProjectileKind::GlowingOrb => (25, 1),
        ProjectileKind::BurstOrb | ProjectileKind::Moon => (30, 0),
        ProjectileKind::Rainbow => (105, 0),
        _ => (0, 0),
    }
}

/// Which timer of a projectile leaves its trail. The first one runs before Burn, the second one
/// before Poison.
pub(crate) const fn trail_phase(kind: ProjectileKind) -> u8 {
    match kind {
        ProjectileKind::StormShot => 1,
        _ => 2,
    }
}

/// Draws of the trail a projectile leaves on this tick, `age` ticks after its launch.
pub(crate) fn trail_words(kind: ProjectileKind, age: u32) -> u32 {
    let (first, period, words) = match kind {
        ProjectileKind::DragonShot => (3, 3, 5),
        ProjectileKind::ArcingArrow | ProjectileKind::Skybolt | ProjectileKind::StormShot => {
            (6, 6, 5)
        }
        ProjectileKind::Bite => (7, 4, 9),
        _ => return 0,
    };
    let leaves = age >= first && (age - first).is_multiple_of(period);
    if leaves { words } else { 0 }
}

/// The flames that burn from the start of the Sudden Death countdown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Flames {
    next: Option<u32>,
}

impl Flames {
    /// Starts the first wait on the tick on which the countdown appears.
    pub(crate) fn start(&mut self, rng: &mut impl Random, room_speed: f64) {
        self.next = Some(wait(rng, room_speed / 3.0, room_speed / 6.0));
    }

    /// Advances by one tick. A flame picks the wait until the next one.
    pub(crate) fn advance(&mut self, rng: &mut impl Random, room_speed: f64) {
        let Some(ticks) = &mut self.next else {
            return;
        };
        *ticks = ticks.saturating_sub(1);
        if *ticks == 0 {
            for _ in 0..FLAME_WORDS {
                rng.next_u32();
            }
            self.next = Some(wait(rng, room_speed / 5.0, room_speed / 7.0));
        }
    }
}

/// Whole ticks of a random wait.
fn wait(rng: &mut impl Random, from: f64, to: f64) -> u32 {
    draws::float_range(rng, from, to) as u32
}

/// The dust in the background of a fight. It creates particles by real time, not by ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AmbientParticles {
    carry: f64,
}

impl AmbientParticles {
    /// `carry` is [`particle_carry`](oakentower_records::InitialState::particle_carry).
    pub fn new(carry: f64) -> Self {
        Self { carry }
    }

    /// Advances by one frame and returns the number of new particles.
    pub fn advance(&mut self, delta_time_us: f64) -> u32 {
        // The game rounds in exactly this order, which decides frames that end on a whole number.
        self.carry += PARTICLES_PER_SECOND * (delta_time_us / 1_000_000.0);
        let particles = self.carry.floor();
        self.carry -= particles;
        particles.min(MAX_PARTICLES) as u32
    }
}

/// Estimates the missing `particle_carry` of a recording from its random states.
///
/// Every tick draws at least the words of its dust particles, and exactly those if nothing else
/// happens. The result is the value that explains the most ticks. Returns `None` unless every tick
/// from tick 0 on has a random state and a frame time, or if no value fits all ticks.
fn estimate_particle_carry(record: &FightRecord) -> Option<f64> {
    /// More than any tick draws. Wild Magic shuffles its pools with a few hundred words each.
    const MAX_WORDS: u32 = 20_000;
    /// Frame times are whole microseconds, so the carry is close to a multiple of 1/12500.
    const STEPS: u32 = 12_500;
    /// Rounding errors the game may have collected before the fight, in units of 2^-53.
    const MAX_ERROR: i32 = 400;
    /// Steps to search for rounding errors if no step fits all ticks.
    const CLOSEST: usize = 16;

    let states = record.ticks.iter().map(|tick| {
        let (words, cursor) = (
            tick.prng_words.into_option()?,
            tick.prng_cursor.into_option()?,
        );
        Some((tick.tick, Well512::restore(words, usize::from(cursor))?))
    });
    let states: Vec<_> = states.collect::<Option<_>>()?;
    // The carry belongs before tick 1.
    if states.first()?.0 != 0 {
        return None;
    }
    let mut ticks = Vec::with_capacity(states.len());
    for pair in states.windows(2) {
        let [(last, before), (tick, after)] = pair else {
            return None;
        };
        if *tick != last + 1 {
            return None;
        }
        let mut rng = before.clone();
        let words = (0..=MAX_WORDS).find(|_| {
            let reached = rng == *after;
            if !reached {
                rng.next_u32();
            }
            reached
        })?;
        let times = &record.initial.frame_times;
        let time = times.binary_search_by_key(tick, |time| time.tick).ok()?;
        ticks.push((words, times[time].delta_time_us));
    }
    // Ticks without any other draw, or `None` if a tick drew less than its dust.
    let explained = |carry: f64| {
        let mut dust = AmbientParticles::new(carry);
        ticks.iter().try_fold(0u32, |exact, &(words, delta)| {
            let other = words.checked_sub(PARTICLE_WORDS * dust.advance(delta))?;
            Some(exact + u32::from(other == 0))
        })
    };
    let best = |candidates: &mut dyn Iterator<Item = f64>| {
        let fits = candidates.filter_map(|carry| Some((explained(carry)?, carry)));
        // The first of equal candidates.
        fits.reduce(|best, next| if next.0 > best.0 { next } else { best })
    };
    if ticks.is_empty() {
        return None;
    }
    // The carry of a real fight lies on a whole step, apart from its rounding errors.
    let near = |carry: f64| {
        let errors = (-MAX_ERROR..=MAX_ERROR).map(|error| f64::from(error) * 2f64.powi(-53));
        errors.map(move |error| carry + error)
    };
    let valid = |carry: &f64| (0.0..1.0).contains(carry);
    let steps = || (0..2 * STEPS).map(|step| f64::from(step) / f64::from(2 * STEPS));
    let half = 1.0 / f64::from(2 * STEPS);
    let found = match best(&mut steps()) {
        Some((exact, carry)) => {
            let refined = [carry, carry - half, carry + half]
                .into_iter()
                .flat_map(near);
            // Keeps the first estimate unless a neighbor explains more ticks.
            best(&mut refined.filter(valid))
                .filter(|found| found.0 > exact)
                .or(Some((exact, carry)))
        }
        None => {
            // Rounding errors move single particles by one tick, so the right step fits almost all.
            let rank = |carry: f64| {
                let mut dust = AmbientParticles::new(carry);
                let (mut misfits, mut exact) = (0u32, 0u32);
                for &(words, delta) in &ticks {
                    let dust_words = PARTICLE_WORDS * dust.advance(delta);
                    misfits += u32::from(words < dust_words);
                    exact += u32::from(words == dust_words);
                }
                (misfits, std::cmp::Reverse(exact))
            };
            let mut closest: Vec<_> = steps().collect();
            closest.sort_by_cached_key(|&carry| rank(carry));
            closest.truncate(CLOSEST);
            best(&mut closest.into_iter().flat_map(near).filter(valid))
        }
    };
    found.map(|(_, carry)| carry)
}

/// The particle carry for a replay with exact visuals: the recorded one, or an estimate from the
/// recorded random states. `Unavailable` if the recording allows neither.
pub fn particle_carry(record: &FightRecord) -> Observed<f64> {
    match record.initial.particle_carry {
        Observed::Unavailable => estimate_particle_carry(record).into(),
        known => known,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dust_follows_real_time() {
        // 80 particles per second are 4 in 3 frames of 60 FPS.
        let mut dust = AmbientParticles::new(0.1);
        let frame = 1_000_000.0 / 60.0;
        let particles: Vec<u32> = (0..6).map(|_| dust.advance(frame)).collect();
        assert_eq!(particles, [1, 1, 2, 1, 1, 2]);
        // A frame that hangs for a second creates all of its particles at once.
        assert_eq!(dust.advance(1_000_000.0), 80);
        assert_eq!(dust.advance(0.0), 0);
        assert_eq!(dust.advance(1e300), 10_000);
    }

    #[test]
    fn flames_draw_their_wait_with_the_flame() {
        let mut rng = Well512::seeded(3);
        let mut flames = Flames::default();
        flames.advance(&mut rng, 60.0);
        assert_eq!(rng, Well512::seeded(3), "no flame before the countdown");

        flames.start(&mut rng, 60.0);
        let mut waits = Vec::new();
        for tick in 1..=200 {
            let before = rng.clone();
            flames.advance(&mut rng, 60.0);
            if rng != before {
                let mut expected = before;
                for _ in 0..=FLAME_WORDS {
                    expected.next_u32();
                }
                assert_eq!(rng, expected);
                waits.push(tick);
            }
        }
        assert!((10..=20).contains(&waits[0]));
        assert!(
            waits
                .windows(2)
                .all(|pair| (8..=12).contains(&(pair[1] - pair[0])))
        );
    }

    #[test]
    fn a_strong_hit_breaks_more_pieces_off() {
        let pieces = |damage| tower_piece_words(damage, 900.0, 100.0) / TOWER_PIECE_WORDS;
        assert_eq!(
            [pieces(100.0), pieces(150.0), pieces(250.0), pieces(400.0)],
            [0, 3, 5, 8]
        );
    }
}
