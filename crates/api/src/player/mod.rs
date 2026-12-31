//! What a player owns and has gained, shared by encounters and runs.

mod items;
mod pending;

pub use items::{PlayerItem, PlayerProduct, StatChange, Stats};
pub(crate) use pending::unknown_encounter;
pub use pending::{Outcome, Pending, Phase, Reward};

use crate::error::{MAX_AMOUNT, in_range, invalid_state};
use crate::mirror::mirror_enum;
use crate::pools::run_pools;
use crate::{ApiError, ErrorCode, ItemCopies};
use oakentower_catalog::RunPools;
use oakentower_environment::{Rules, RunState, economy};
use oakentower_model::{ProductRef, SlotKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Slots on a tower.
const SLOTS: usize = oakentower_model::SLOT_COUNT as usize;
/// Upper limit for changes that repeat every day.
const MAX_DAILY: i64 = 1_000_000;

mirror_enum! {
    /// Lasting change to how a run works.
    RunRule = oakentower_catalog::RunRule {
        /// Encounters offer three characters instead of two.
        ThirdEncounterOption,
        /// Chests offer one more item.
        ExtraChestOffer,
        /// The shop shows eight offers instead of seven.
        ExtraShopOffer,
        /// Every offer is on sale with a chance of 1 in 4.
        ShopSales,
        CandyInShop,
        PresentsInShop,
        /// Rerolls keep frozen offers.
        DeepFreeze,
        /// Items with a direction can be turned.
        TurnItems,
        /// The next shop is on sale. Any reroll removes it.
        FlashSale,
        /// The first three shops of day 3 repeat one item.
        MassProduction,
        /// The first item bought comes with a copy.
        CopyFirstPurchase,
        /// From day 7, two items with 2 stars merge once.
        MergeTwoStarsOnce,
        HealCanCrit,
        ShieldCanCrit,
        /// Each fight starts with 10% of max HP as Shield.
        FightShield,
        /// A Value Potion at the start of each day.
        DailyValuePotion,
        MidasGoblets,
        /// From day 10, the next reroll that is not lucky opens the Dragon's Hoard.
        DragonsHoard,
        /// The Shady Dealer's trade, which only changes the rating.
        RatingTrade,
    }
}

/// All numbers and belongings of a player. A field that is left out has the value of a new run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Player {
    pub day: u16,
    pub level: u16,
    /// XP since the last level.
    pub xp: i64,
    pub gold: i64,
    /// Gold at the start of each day.
    pub income: i64,
    pub max_hp: i64,
    /// Levels gained in a row with at least 20000 max HP.
    pub levels_past_cap: u16,
    pub lives: u8,
    pub trophies: u8,
    /// Chance of a Lucky Reroll in percent.
    pub luck: i64,
    pub free_rerolls: u32,
    pub cheap_rerolls: u32,
    pub lucky_rerolls: u32,
    /// More than 0 makes rerolls 1 gold cheaper.
    pub reroll_discount: i64,
    /// Added to the damage of every Shock trigger.
    pub shock_damage: i64,
    pub daily_xp: i64,
    pub daily_free_rerolls: u32,
    pub daily_max_hp: i64,
    /// Each candy makes the next one stronger.
    pub candies_used: u32,

    /// Slugs of the active packs in the order of the run.
    pub packs: Vec<String>,
    pub duos: bool,
    /// Copies that joined the item pools during the run.
    pub extra_copies: Vec<ItemCopies>,
    /// ID of the perk, e.g. `perk4`.
    pub perk: Option<String>,
    pub endless: bool,
    /// The Shady Dealer comes on day 18.
    pub shady_dealer: bool,
    /// The player lost all lives once and came back.
    pub revived: bool,
    pub rules: BTreeSet<RunRule>,

    /// Bonus of each slot of the tower, e.g. `normal` or `crit`.
    pub slots: [String; SLOTS],
    /// Slots without a bonus. The last one gets the next bonus. If left out, they are in
    /// ascending order. The game mixes them and does not show the order.
    pub free_slots: Option<Vec<u8>>,
    /// Copies each Pandora's Slot makes per day.
    pub pandora_copies: [u8; SLOTS],
    /// In the order they were gained.
    pub items: Vec<PlayerItem>,
    /// Potions, candy, chests and presents.
    pub products: Vec<PlayerProduct>,
    /// What waits for the player, oldest first.
    pub pending: Vec<Pending>,
    /// ID of the next item or product. If left out, it follows the highest one.
    pub next_id: Option<u64>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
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
            packs: Vec::new(),
            duos: false,
            extra_copies: Vec::new(),
            perk: None,
            endless: false,
            shady_dealer: false,
            revived: false,
            rules: BTreeSet::new(),
            slots: std::array::from_fn(|_| SlotKind::Normal.as_slug().to_owned()),
            free_slots: None,
            pandora_copies: [0; SLOTS],
            items: Vec::new(),
            products: Vec::new(),
            pending: Vec::new(),
            next_id: None,
        }
    }
}

impl Player {
    pub(crate) fn of(state: &RunState, rules: &Rules) -> Self {
        Self {
            day: state.day,
            level: state.level,
            xp: state.xp,
            gold: state.gold,
            income: state.income,
            max_hp: state.max_hp,
            levels_past_cap: state.levels_past_cap,
            lives: state.lives,
            trophies: state.trophies,
            luck: state.luck,
            free_rerolls: state.free_rerolls,
            cheap_rerolls: state.cheap_rerolls,
            lucky_rerolls: state.lucky_rerolls,
            reroll_discount: state.reroll_discount,
            shock_damage: state.shock_damage,
            daily_xp: state.daily_xp,
            daily_free_rerolls: state.daily_free_rerolls,
            daily_max_hp: state.daily_max_hp,
            candies_used: state.candies_used,
            packs: state.packs.clone(),
            duos: state.duos,
            extra_copies: extra_copies(state, rules),
            perk: state.perk.clone(),
            endless: state.endless,
            shady_dealer: state.shady_dealer,
            revived: state.revived,
            rules: state.rules.iter().map(|rule| (*rule).into()).collect(),
            slots: state.slots.each_ref().map(|kind| kind.as_slug().to_owned()),
            free_slots: Some(state.free_slots.clone()),
            pandora_copies: state.pandora_copies,
            items: state.items.iter().map(PlayerItem::from).collect(),
            products: state.products.iter().map(PlayerProduct::from).collect(),
            pending: state.pending.iter().map(Pending::from).collect(),
            next_id: Some(state.next_id),
        }
    }

    /// Checks all values and builds the state the simulator works with.
    pub(crate) fn state(&self, phase: &Phase, rules: &Rules) -> Result<RunState, ApiError> {
        self.check_numbers()?;
        if let Some(perk) = &self.perk
            && rules.perks.get(perk).is_none()
        {
            return Err(ApiError::new(
                ErrorCode::UnknownPerk,
                format!("unknown perk '{perk}'"),
            ));
        }
        let pools = run_pools(
            &rules.products,
            &rules.shop_pools,
            &self.packs,
            self.duos,
            &self.extra_copies,
        )?;
        let (slots, free_slots) = self.slots()?;
        let items = self.items.iter().map(|item| item.restore(rules));
        let items = items.collect::<Result<Vec<_>, _>>()?;
        let products = self.products.iter().map(|owned| owned.restore(rules));
        let products = products.collect::<Result<Vec<_>, _>>()?;
        let pending = self.pending.iter().map(|pending| pending.restore(rules));
        let pending = pending.collect::<Result<Vec<_>, _>>()?;
        Ok(RunState {
            phase: phase.restore(rules)?,
            day: self.day,
            level: self.level,
            xp: self.xp,
            gold: self.gold,
            income: self.income,
            max_hp: self.max_hp,
            levels_past_cap: self.levels_past_cap,
            lives: self.lives,
            trophies: self.trophies,
            luck: self.luck,
            free_rerolls: self.free_rerolls,
            cheap_rerolls: self.cheap_rerolls,
            lucky_rerolls: self.lucky_rerolls,
            reroll_discount: self.reroll_discount,
            shock_damage: self.shock_damage,
            daily_xp: self.daily_xp,
            daily_free_rerolls: self.daily_free_rerolls,
            daily_max_hp: self.daily_max_hp,
            candies_used: self.candies_used,
            packs: self.packs.clone(),
            duos: self.duos,
            pools: pools.into(),
            perk: self.perk.clone(),
            endless: self.endless,
            shady_dealer: self.shady_dealer,
            revived: self.revived,
            rules: self.rules.iter().map(|rule| (*rule).into()).collect(),
            slots,
            free_slots,
            pandora_copies: self.pandora_copies,
            items,
            products,
            pending,
            next_id: self.checked_next_id()?,
        })
    }

    fn check_numbers(&self) -> Result<(), ApiError> {
        in_range("day", self.day, 1, 1000)?;
        in_range("level", self.level, 1, 1000)?;
        let missing_xp = economy::xp_for_next_level(self.level) - 1;
        in_range("xp", self.xp, 0, missing_xp)?;
        let max = i64::from(MAX_AMOUNT);
        in_range("gold", self.gold, 0, max)?;
        in_range("income", self.income, 0, max)?;
        in_range("max_hp", self.max_hp, 1, max)?;
        in_range("levels_past_cap", self.levels_past_cap, 0, 1000)?;
        in_range("lives", self.lives, 0, economy::MAX_LIVES)?;
        in_range("trophies", self.trophies, 0, 200)?;
        in_range("luck", self.luck, 0, 100)?;
        in_range("reroll_discount", self.reroll_discount, 0, max)?;
        in_range("shock_damage", self.shock_damage, 0, max)?;
        in_range("daily_xp", self.daily_xp, 0, MAX_DAILY)?;
        in_range("daily_max_hp", self.daily_max_hp, 0, MAX_DAILY)?;
        for (name, count) in [
            ("free_rerolls", self.free_rerolls),
            ("cheap_rerolls", self.cheap_rerolls),
            ("lucky_rerolls", self.lucky_rerolls),
            ("daily_free_rerolls", self.daily_free_rerolls),
            ("candies_used", self.candies_used),
        ] {
            in_range(name, count, 0, MAX_AMOUNT)?;
        }
        in_range("number of items", self.items.len(), 0, 1000)?;
        in_range("number of products", self.products.len(), 0, 10_000)?;
        in_range("number of pending effects", self.pending.len(), 0, 1000)
    }

    fn slots(&self) -> Result<([SlotKind; SLOTS], Vec<u8>), ApiError> {
        let slots = self.slots.each_ref().map(|slug| SlotKind::parse(slug));
        for (kind, slug) in slots.iter().zip(&self.slots) {
            if matches!(kind, SlotKind::Unknown(_)) || kind.as_slug() != slug {
                return Err(ApiError::new(
                    ErrorCode::UnknownSlot,
                    format!("unknown slot '{slug}'"),
                ));
            }
        }
        let kinds = (0u8..).zip(&slots);
        let normal: Vec<u8> = kinds
            .filter(|(_, kind)| **kind == SlotKind::Normal)
            .map(|(slot, _)| slot)
            .collect();
        let free = self.free_slots.clone().unwrap_or_else(|| normal.clone());
        let mut sorted = free.clone();
        sorted.sort_unstable();
        if sorted != normal {
            return Err(invalid_state(
                "free_slots must list every normal slot once and no other",
            ));
        }
        Ok((slots, free))
    }

    /// Checks that every ID and every place on the tower is taken once.
    fn checked_next_id(&self) -> Result<u64, ApiError> {
        let ids = self.items.iter().map(|item| item.id);
        let ids: Vec<u64> = ids.chain(self.products.iter().map(|p| p.id)).collect();
        let last = ids.iter().copied().max().unwrap_or(0);
        let next = self.next_id.unwrap_or(last.saturating_add(1));
        in_range("next_id", next, 1, MAX_AMOUNT.into())?;
        if last >= next {
            return Err(invalid_state(format!("ID {last} is not below next_id")));
        }
        let mut seen = BTreeSet::new();
        if let Some(id) = ids.into_iter().find(|id| !seen.insert(*id)) {
            return Err(invalid_state(format!("two belongings have the ID {id}")));
        }
        let mut taken = BTreeSet::new();
        let mut slots = self.items.iter().filter_map(|item| item.slot);
        match slots.find(|slot| !taken.insert(*slot)) {
            Some(slot) => Err(invalid_state(format!("two items are on slot {slot}"))),
            None => Ok(next),
        }
    }
}

/// Copies that the pools have more than at the start of the run, in the order they joined.
fn extra_copies(state: &RunState, rules: &Rules) -> Vec<ItemCopies> {
    // The packs were checked when the run started.
    let Ok(start) = RunPools::new(&rules.shop_pools, &state.packs, state.duos) else {
        return Vec::new();
    };
    let mut extra: Vec<ItemCopies> = Vec::new();
    let pools = state.pools.items.iter().zip(&start.items);
    for (rarity, (pool, start)) in pools.enumerate() {
        for item in &pool[start.len()..] {
            let pool = foreign_pool(item, rarity, rules);
            match extra.last_mut() {
                Some(last) if last.item == item.id && last.pool == pool && last.count < u8::MAX => {
                    last.count += 1;
                }
                _ => extra.push(ItemCopies {
                    item: item.id.clone(),
                    count: 1,
                    pool,
                }),
            }
        }
    }
    extra
}

/// Name of the pool if the item does not belong to it by its own rarity.
fn foreign_pool(item: &ProductRef, rarity: usize, rules: &Rules) -> Option<String> {
    let def = rules.products.get(item);
    let own = def
        .and_then(|def| def.rarity.as_deref())
        .unwrap_or_default();
    let mut pools = RunPools::default();
    pools.add_copies(&item.id, own, 1);
    let name = oakentower_catalog::SHOP_RARITIES[rarity];
    pools.items[rarity].is_empty().then(|| name.to_owned())
}
