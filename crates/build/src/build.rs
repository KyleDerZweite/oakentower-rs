use std::collections::BTreeMap;

use oakentower_model::{SLOT_COUNT, SlotKind};

/// A tower as a build code stores it. The day of the run is not part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Build {
    pub max_hp: f64,
    pub level: Option<u16>,
    /// Total damage of each Shock trigger, bonuses included.
    pub shock_damage: Option<f64>,
    pub run: RunStats,
    /// Items by slot, counted from 0 like everywhere in the simulator.
    pub items: BTreeMap<u16, BuildItem>,
    pub slots: [SlotKind; SLOT_COUNT as usize],
    /// The perk (day 1) and the chosen encounter options by day, e.g. `perk4` and `priest1`.
    pub choices: BTreeMap<u16, String>,
}

/// Values of the run that do not act in a fight.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunStats {
    pub luck: Option<f64>,
    pub lives: Option<u16>,
    pub trophies: Option<u16>,
    /// Whether the player already used the revival by Miriel.
    pub revived: Option<bool>,
}

/// An item on the tower.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuildItem {
    /// Catalog ID.
    pub slug: String,
    /// 0 to 3.
    pub star: u8,
    /// Clockwise quarter turns from the default direction of the item, 0 to 3.
    pub quarter_turns: Option<u8>,
    pub stats: BuildStats,
    /// Types gained in addition to those in the catalog.
    pub granted_types: Vec<String>,
}

macro_rules! build_stats {
    ($($(#[$doc:meta])* $field:ident,)+) => {
        /// Stats of an item outside of fights. They contain everything the item gained during the
        /// run, also from slots with a daily effect (Time, Hex), but not the fixed bonus of its
        /// slot, e.g. of a Poison slot. `None` if the code lacks the field.
        #[derive(Debug, Clone, Copy, PartialEq, Default)]
        pub struct BuildStats {
            $($(#[$doc])* pub $field: Option<f64>,)+
        }

        impl BuildStats {
            /// Field names, which are also the names in codes.
            pub(crate) const KEYS: &'static [&'static str] = &[$(stringify!($field)),+];

            pub(crate) fn entries(&self) -> impl Iterator<Item = (&'static str, Option<f64>)> {
                [$((stringify!($field), self.$field)),+].into_iter()
            }

            pub(crate) fn try_from_fn<E>(
                mut value: impl FnMut(&'static str) -> Result<Option<f64>, E>,
            ) -> Result<Self, E> {
                Ok(Self { $($field: value(stringify!($field))?,)+ })
            }
        }
    };
}

build_stats! {
    cooldown,
    damage,
    crit,
    shield,
    heal,
    bleed,
    burn,
    poison,
    shock,
    multicast,
    lifesteal,
    /// `0` for items without charges too.
    charges,
    /// Current price, including increases. It grows by other factors with the stars than the
    /// `cost` of the catalog.
    price,
}
