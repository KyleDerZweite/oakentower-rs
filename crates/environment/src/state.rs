//! The state of a run and the actions of the player.

use std::collections::BTreeSet;
use std::fmt;

use oakentower_catalog::{ChestContents, RunRule};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_rewards::{OpenError, merge::MergeError};
use oakentower_rng::{Random, draws::shuffle};

use crate::effects::{Context, Pending};
use crate::items::OwnedItem;
use crate::side_events::WheelPrize;
use crate::{Rules, economy};

/// Slots on a tower.
const SLOTS: usize = oakentower_model::SLOT_COUNT as usize;

/// Items that shops and random draws can give, by rarity.
///
/// An item can be in a list more than once, which makes it more likely.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemPools {
    pub common: Vec<ProductRef>,
    pub rare: Vec<ProductRef>,
    pub epic: Vec<ProductRef>,
    pub legendary: Vec<ProductRef>,
}

impl ItemPools {
    /// 0 for Common up to 3 for Legendary.
    pub(crate) fn index(rarity: &str) -> Option<usize> {
        ["Common", "Rare", "Epic", "Legendary"]
            .iter()
            .position(|name| *name == rarity)
    }

    pub(crate) fn get(&self, index: usize) -> &[ProductRef] {
        match index {
            0 => &self.common,
            1 => &self.rare,
            2 => &self.epic,
            _ => &self.legendary,
        }
    }

    pub fn of_rarity(&self, rarity: &str) -> Option<&[ProductRef]> {
        Some(self.get(Self::index(rarity)?))
    }

    /// Adds copies of an item. A Treasure Chest goes to the Epic items.
    pub(crate) fn add(&mut self, slug: &str, count: u8, rules: &Rules) -> Result<(), RunError> {
        let def = rules
            .items
            .get(slug)
            .ok_or_else(|| RunError::UnknownRecord(slug.to_owned()))?;
        let list = match (slug, Self::index(&def.rarity)) {
            ("treasure_chest", _) => &mut self.epic,
            (_, Some(0)) => &mut self.common,
            (_, Some(1)) => &mut self.rare,
            (_, Some(2)) => &mut self.epic,
            (_, Some(_)) => &mut self.legendary,
            (_, None) => return Err(RunError::InvalidTarget),
        };
        list.extend((0..count).map(|_| ProductRef::item(slug)));
        Ok(())
    }
}

/// Everything that is decided before a run starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunSetup {
    /// Slugs of the chosen packs without `neutral`, e.g. `dark`, in the order of the run.
    pub packs: Vec<String>,
    pub pools: ItemPools,
    /// Catalog ID of the perk, e.g. `perk4`. See [`draw_perk`](crate::draw_perk).
    pub perk: Option<String>,
    /// The run goes on after 10 trophies.
    pub endless: bool,
    /// The Shady Dealer comes on day 18. The game allows it in a ranked
    /// run that goes on as an endless run.
    pub shady_dealer: bool,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Won,
    Lost,
    /// Last day of an endless run.
    DayLimit,
}

/// What the player can do right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// The player chooses one option of one of these encounters.
    Encounter {
        offered: Vec<String>,
    },
    /// The player chooses one of two blessings, given by their index in the catalog.
    Blessing {
        offered: Vec<usize>,
    },
    Shop,
    Fight,
    Over(RunOutcome),
}

/// A potion, candy, chest or present the player owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedProduct {
    /// Unique in the run, also among items.
    pub id: u64,
    pub product: ProductRef,
}

/// What a potion or candy is used on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The player.
    None,
    Item(u64),
    /// Slot 0 to 5 of the tower.
    Slot(u8),
}

/// One step of the player, or the end of a fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Buys 4 XP.
    BuyXp,
    /// Buys the XP that is missing for the next level.
    BuyLevel,
    SellItem {
        item: u64,
    },
    /// Sells a chest or present without opening it.
    SellProduct {
        product: u64,
    },
    /// Opens a chest or present. Its offers wait as [`Pending::Reward`].
    Open {
        product: u64,
    },
    /// Takes one offer of the oldest [`Pending::Reward`].
    TakeReward {
        choice: usize,
    },
    /// Uses up a potion or candy.
    Use {
        product: u64,
        target: Target,
    },
    /// Puts an item on a slot. An item that is already there takes its old place.
    Place {
        item: u64,
        slot: u8,
    },
    /// Puts an item into the inventory.
    Store {
        item: u64,
    },
    /// Turns an item to this many clockwise quarter turns from its default direction.
    Turn {
        item: u64,
        quarter_turns: u8,
    },
    /// Chooses an option of an offered encounter, both as an index.
    ChooseOption {
        encounter: usize,
        option: usize,
        target: Option<u64>,
    },
    /// Chooses one of the two blessings.
    ChooseBlessing {
        choice: usize,
    },
    /// Ends the fruit game with everything the player hit.
    FinishFruitGame {
        lemons: u16,
        limes: u16,
        bombs: u16,
    },
    /// Pays for a spin of the wheel, which stops at this prize.
    SpinWheel {
        prize: WheelPrize,
    },
    LeaveWheel,
    /// Ends the shop. Items and slots do not change.
    LeaveShop,
    /// Ends the fight and starts the next day. Apply what items gained in the fight first.
    FinishFight {
        won: bool,
    },
}

/// Why an action was not possible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The action does not fit to the current [`Phase`].
    WrongPhase,
    NotEnoughGold,
    /// The player does not own an item or product with this ID.
    UnknownItem(u64),
    /// The catalog has no such record.
    UnknownRecord(String),
    NoSuchSlot,
    NoSuchOption,
    /// The effect needs an owned item.
    TargetNeeded,
    /// The effect does nothing for this item or slot.
    InvalidTarget,
    NotUsable,
    NotSellable,
    /// The item is locked, or only an encounter allows turning items.
    Locked,
    /// [`RunState::pending`] is not empty.
    PendingEffects,
    Merge(MergeError),
    Open(OpenError),
}

impl From<MergeError> for RunError {
    fn from(err: MergeError) -> Self {
        Self::Merge(err)
    }
}

impl From<OpenError> for RunError {
    fn from(err: OpenError) -> Self {
        Self::Open(err)
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongPhase => f.write_str("not possible in this phase"),
            Self::NotEnoughGold => f.write_str("not enough gold"),
            Self::UnknownItem(id) => write!(f, "no owned item or product with ID {id}"),
            Self::UnknownRecord(id) => write!(f, "'{id}' is not in the catalog"),
            Self::NoSuchSlot => f.write_str("slots count from 0 to 5"),
            Self::NoSuchOption => f.write_str("this option is not offered"),
            Self::TargetNeeded => f.write_str("choose an owned item"),
            Self::InvalidTarget => f.write_str("the effect does nothing for this target"),
            Self::NotUsable => f.write_str("this product cannot be used"),
            Self::NotSellable => f.write_str("this product cannot be sold"),
            Self::Locked => f.write_str("the item is locked or cannot be turned"),
            Self::PendingEffects => f.write_str("resolve the pending effects first"),
            Self::Merge(err) => err.fmt(f),
            Self::Open(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for RunError {}

/// Everything that is known about a run between two actions.
#[derive(Debug, Clone, PartialEq)]
pub struct RunState {
    pub phase: Phase,
    pub day: u16,
    pub level: u16,
    pub xp: i64,
    pub gold: i64,
    /// Gold at the start of each day.
    pub income: i64,
    pub max_hp: i64,
    /// Levels gained in a row with at least 20000 max HP.
    pub levels_past_cap: u16,
    pub lives: u8,
    pub trophies: u8,
    /// Chance of a lucky reroll in percent.
    pub luck: i64,
    pub free_rerolls: u32,
    pub cheap_rerolls: u32,
    /// Rerolls that are guaranteed to be lucky.
    pub lucky_rerolls: u32,
    /// Gold taken off the price of every reroll.
    pub reroll_discount: i64,
    /// Added to the damage of every Shock trigger.
    pub shock_damage: i64,
    /// XP, free rerolls and max HP that encounters add to each day.
    pub daily_xp: i64,
    pub daily_free_rerolls: u32,
    pub daily_max_hp: i64,
    /// Candies used so far. Each one makes the next stronger.
    pub candies_used: u32,

    pub packs: Vec<String>,
    pub pools: ItemPools,
    pub perk: Option<String>,
    pub endless: bool,
    pub shady_dealer: bool,
    /// The player lost all lives once and came back.
    pub revived: bool,
    /// Lasting changes to the shop, chests, fights and encounters.
    pub rules: BTreeSet<RunRule>,

    pub slots: [SlotKind; SLOTS],
    /// Slots without a bonus. The last one gets the next bonus.
    pub free_slots: Vec<u8>,
    /// Copies that each Pandora's Slot makes per day.
    pub pandora_copies: [u8; SLOTS],
    /// All owned items in the order they were gained. `state.slot` tells where they stand.
    pub items: Vec<OwnedItem>,
    pub products: Vec<OwnedProduct>,
    /// What the caller has to resolve before the player can leave the shop.
    pub pending: Vec<Pending>,
    /// ID of the next item or product.
    pub next_id: u64,
}

impl RunState {
    /// Starts a run on day 1. Mixes the order in which slots get a bonus (96 words), then
    /// applies the perk.
    pub fn new(setup: RunSetup, rules: &Rules, rng: &mut impl Random) -> Result<Self, RunError> {
        let mut free_slots: Vec<u8> = (0..SLOTS as u8).collect();
        shuffle(rng, &mut free_slots);
        let mut state = Self {
            phase: Phase::Shop,
            day: 1,
            level: 1,
            xp: 0,
            gold: economy::START_GOLD,
            income: economy::START_INCOME,
            max_hp: economy::START_MAX_HP,
            levels_past_cap: 0,
            lives: economy::START_LIVES,
            trophies: 0,
            luck: 0,
            free_rerolls: 0,
            cheap_rerolls: 0,
            lucky_rerolls: 0,
            reroll_discount: 0,
            shock_damage: 0,
            daily_xp: 0,
            daily_free_rerolls: 0,
            daily_max_hp: 0,
            candies_used: 0,
            packs: setup.packs,
            pools: setup.pools,
            perk: setup.perk,
            endless: setup.endless,
            shady_dealer: setup.shady_dealer,
            revived: false,
            rules: BTreeSet::new(),
            slots: [const { SlotKind::Normal }; SLOTS],
            free_slots,
            pandora_copies: [0; SLOTS],
            items: Vec::new(),
            products: Vec::new(),
            pending: Vec::new(),
            next_id: 1,
        };
        let mut context = Context {
            state: &mut state,
            rules,
            rng,
            merge_chests: true,
        };
        context.perk_start()?;
        Ok(state)
    }

    /// Carries out one action. After an error, neither the state nor `rng` has changed.
    pub fn apply(
        &mut self,
        action: Action,
        rules: &Rules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), RunError> {
        let mut next = self.clone();
        let mut stream = rng.clone();
        next.check_phase(&action)?;
        match action {
            Action::SellProduct { product } => next.sell_product(product, rules)?,
            Action::Place { item, slot } => next.place(item, slot)?,
            Action::Store { item } => next.owned_mut(item)?.state.slot = None,
            Action::Turn {
                item,
                quarter_turns,
            } => {
                let turns = next.has_rule(RunRule::TurnItems);
                let item = next.owned_mut(item)?;
                if !turns {
                    return Err(RunError::Locked);
                }
                item.state.quarter_turns = quarter_turns % 4;
            }
            Action::LeaveShop => {
                if !next.pending.is_empty() {
                    return Err(RunError::PendingEffects);
                }
                next.phase = Phase::Fight;
            }
            Action::BuyXp
            | Action::BuyLevel
            | Action::Use { .. }
            | Action::SellItem { .. }
            | Action::Open { .. }
            | Action::TakeReward { .. }
            | Action::ChooseOption { .. }
            | Action::ChooseBlessing { .. }
            | Action::FinishFruitGame { .. }
            | Action::SpinWheel { .. }
            | Action::LeaveWheel
            | Action::FinishFight { .. } => {
                let mut context = Context {
                    state: &mut next,
                    rules,
                    rng: &mut stream,
                    merge_chests: true,
                };
                context.act(action)?;
            }
        }
        *self = next;
        *rng = stream;
        Ok(())
    }

    fn check_phase(&self, action: &Action) -> Result<(), RunError> {
        let allowed = match action {
            Action::BuyXp | Action::BuyLevel | Action::LeaveShop => self.phase == Phase::Shop,
            Action::ChooseOption { .. } => matches!(self.phase, Phase::Encounter { .. }),
            Action::ChooseBlessing { .. } => matches!(self.phase, Phase::Blessing { .. }),
            Action::FinishFight { .. } => self.phase == Phase::Fight,
            Action::SellItem { .. }
            | Action::SellProduct { .. }
            | Action::Open { .. }
            | Action::TakeReward { .. }
            | Action::Use { .. }
            | Action::Place { .. }
            | Action::Store { .. }
            | Action::FinishFruitGame { .. }
            | Action::SpinWheel { .. }
            | Action::LeaveWheel
            | Action::Turn { .. } => !matches!(self.phase, Phase::Fight | Phase::Over(_)),
        };
        if allowed {
            Ok(())
        } else {
            Err(RunError::WrongPhase)
        }
    }

    fn sell_product(&mut self, id: u64, rules: &Rules) -> Result<(), RunError> {
        let product = self.take_product(id).map_err(|err| match err {
            RunError::NotUsable => RunError::NotSellable,
            err => err,
        })?;
        let price = match product.kind {
            ProductKind::Chest => rules.chests.get(&product.id).and_then(|c| c.sell_price),
            _ => rules.presents.get(&product.id).map(|p| p.sell_price),
        };
        self.gold += price.ok_or(RunError::NotSellable)? as i64;
        Ok(())
    }

    fn place(&mut self, id: u64, slot: u8) -> Result<(), RunError> {
        let slot = usize::from(slot);
        if slot >= SLOTS {
            return Err(RunError::NoSuchSlot);
        }
        let item = self.owned(id)?;
        if item.locked {
            return Err(RunError::Locked);
        }
        let from = item.state.slot;
        if let Some(old) = self.on_slot_mut(slot) {
            old.state.slot = from;
        }
        self.owned_mut(id)?.state.slot = Some(slot);
        Ok(())
    }

    /// Takes a chest or present away.
    pub(crate) fn take_product(&mut self, id: u64) -> Result<ProductRef, RunError> {
        let index = self.products.iter().position(|owned| owned.id == id);
        let index = index.ok_or(RunError::UnknownItem(id))?;
        match self.products[index].product.kind {
            ProductKind::Chest | ProductKind::Present => Ok(self.products.remove(index).product),
            _ => Err(RunError::NotUsable),
        }
    }
}

impl<R: Random> Context<'_, R> {
    fn act(&mut self, action: Action) -> Result<(), RunError> {
        match action {
            Action::BuyXp => {
                self.state.pay(economy::XP_PACK)?;
                self.gain_xp(economy::XP_PACK)
            }
            Action::BuyLevel => {
                let price = economy::level_price(self.state.level, self.state.xp);
                self.state.pay(price)?;
                self.gain_xp(price)
            }
            Action::SellItem { item } => self.sell_item(item),
            Action::Open { product } => self.open(product),
            Action::TakeReward { choice } => self.take_reward(choice),
            Action::Use { product, target } => self.use_product(product, target),
            Action::ChooseOption {
                encounter,
                option,
                target,
            } => self.choose_option(encounter, option, target),
            Action::ChooseBlessing { choice } => self.choose_blessing(choice),
            Action::FinishFruitGame {
                lemons,
                limes,
                bombs,
            } => self.finish_fruit_game(lemons, limes, bombs),
            Action::SpinWheel { prize } => self.spin_wheel(prize),
            Action::LeaveWheel => self.leave_wheel(),
            Action::FinishFight { won } => self.finish_fight(won),
            // `RunState::apply` handles the rest.
            _ => Err(RunError::WrongPhase),
        }
    }

    /// Sells an item for half its price. A Treasure Chest also gives Goblets.
    fn sell_item(&mut self, id: u64) -> Result<(), RunError> {
        let item = self.state.take_item(id)?.state;
        self.state.gold += economy::sell_value(item.stats.cost);
        let chest = self.rules.chests.get(&item.slug);
        if let Some(ChestContents::Sale(sales)) = chest.map(|chest| &chest.contents) {
            let sale = sales[usize::from(item.star)];
            for _ in 0..sale.goblets {
                self.gain_product(&ProductRef::item("goblet"))?;
            }
            self.state.gold += i64::from(sale.gold);
            self.state.income += i64::from(sale.income);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use oakentower_rng::{Random, Well512};

    /// Counts the words that were drawn.
    pub struct Counting {
        rng: Well512,
        pub words: usize,
    }

    impl Counting {
        pub fn new(seed: u32) -> Self {
            Self {
                rng: Well512::seeded(seed),
                words: 0,
            }
        }
    }

    impl Random for Counting {
        fn next_u32(&mut self) -> u32 {
            self.words += 1;
            self.rng.next_u32()
        }
    }
}
