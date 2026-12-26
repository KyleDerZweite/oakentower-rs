//! The run with its shop, and every action on it.

use oakentower_catalog::lucky_shops::LuckyBonus;
use oakentower_catalog::{Catalog, CatalogError, RunRule, StatChange};
use oakentower_environment::{
    Action, Pending, Phase, Purchase, Rules, RunError, RunSetup, RunState, potions,
};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::Random;
use oakentower_shop::{
    Offer, OwnedItem, PotionShop, RerollCredits, Shop, ShopCatalog, ShopContext, ShopModifiers,
    TypeReads,
};

use crate::{FightResult, StepError};

/// Day on which the Dragon's Hoard starts to wait for a reroll.
const HOARD_DAY: u16 = 10;

/// Catalog views a run needs. They stay the same for all runs.
#[derive(Debug, Clone)]
pub struct GameRules {
    pub environment: Rules,
    pub shop: ShopCatalog,
}

impl GameRules {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        Ok(Self {
            environment: Rules::from_catalog(catalog)?,
            shop: ShopCatalog::from_catalog(catalog)?,
        })
    }
}

/// One step of a run.
#[derive(Debug, Clone, PartialEq)]
pub enum RunAction {
    /// An action without the shop. [`Action::FinishFight`] settles a fight without gains.
    Player(Action),
    /// Opens the potion shop of Granny's encounter. The ordinary shop opens after it.
    OpenPotionShop,
    /// Buys the potion with this [`Offer::index`]. A thief gets one for free, which closes the shop.
    TakePotion {
        offer: usize,
    },
    LeavePotionShop,
    /// Opens the first shop of the day. The encounters of the day come before it.
    OpenShop,
    Reroll,
    /// Buys the offer with this [`Offer::index`].
    Buy {
        offer: usize,
    },
    /// Freezes an offer or releases it.
    SetFrozen {
        offer: usize,
        frozen: bool,
    },
    /// Takes an item offer for free, after a Value Potion or Royal Drops.
    TakeOffer {
        offer: usize,
    },
    /// Takes the product of the fountain on day 14. The player cannot refuse it.
    TakeFountain,
    /// Gives up the oldest pending effect without a known rule. It moves to [`Run::skipped`].
    SkipPending,
    /// Applies the result of the fight and starts the next day.
    SettleFight(FightResult),
}

impl From<Action> for RunAction {
    fn from(action: Action) -> Self {
        Self::Player(action)
    }
}

/// A run between two actions.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub state: RunState,
    /// Today's shop. `None` before it opens and during the fight.
    pub shop: Option<Shop>,
    /// The potion shop while the player is in it.
    pub potion_shop: Option<PotionShop>,
    /// Frozen products that return with the next first shop of a day.
    pub frozen: Vec<ProductRef>,
    /// What the game client looked up before. It decides how many words an offer draws.
    pub reads: TypeReads,
    /// The next reroll that is not lucky opens the Dragon's Hoard.
    pub hoard_ready: bool,
    /// The player turned flashing effects off, which changes the draws of a Lucky Shop.
    pub flashes_off: bool,
    /// Effects that were given up because their rule is not known.
    pub skipped: Vec<Pending>,
}

impl Run {
    /// Starts a run on day 1 with a closed shop.
    pub fn new(
        setup: RunSetup,
        reads: TypeReads,
        rules: &GameRules,
        rng: &mut impl Random,
    ) -> Result<Self, RunError> {
        Ok(Self {
            state: RunState::new(setup, &rules.environment, rng)?,
            shop: None,
            potion_shop: None,
            frozen: Vec::new(),
            reads,
            hoard_ready: false,
            flashes_off: false,
            skipped: Vec::new(),
        })
    }

    /// Carries out one action. After an error, neither the run nor `rng` has changed.
    pub fn apply(
        &mut self,
        action: &RunAction,
        rules: &GameRules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), StepError> {
        self.check(action, rules)?;
        match action {
            RunAction::Player(Action::FinishFight { won }) => {
                self.settle(&FightResult::without_gains(*won), rules, rng)
            }
            RunAction::Player(action) => {
                self.state.apply(*action, &rules.environment, rng)?;
                if *action == Action::LeaveShop
                    && let Some(shop) = self.shop.take()
                {
                    self.frozen = shop.frozen().to_vec();
                }
                Ok(())
            }
            RunAction::OpenPotionShop => self.open_potion_shop(rules, rng),
            RunAction::TakePotion { offer } => {
                let purchase = purchase(self.potion(*offer)?)?;
                self.state.buy(&purchase, &rules.environment, rng)?;
                if let Some(shop) = &mut self.potion_shop {
                    shop.take(*offer);
                    if shop.offers().is_empty() {
                        self.potion_shop = None;
                    }
                }
                Ok(())
            }
            RunAction::LeavePotionShop => {
                self.potion_shop = None;
                Ok(())
            }
            RunAction::OpenShop => self.open_shop(rules, rng),
            RunAction::Reroll => self.reroll(rules, rng),
            RunAction::Buy { offer } => {
                let purchase = purchase(self.offer(*offer)?)?;
                self.state.buy(&purchase, &rules.environment, rng)?;
                self.remove_offer(*offer);
                Ok(())
            }
            RunAction::TakeOffer { offer } => {
                let purchase = purchase(self.offer(*offer)?)?;
                self.state.take_offer(&purchase, &rules.environment, rng)?;
                self.remove_offer(*offer);
                Ok(())
            }
            RunAction::SetFrozen { offer, frozen } => {
                let shop = self.shop.as_mut().ok_or(StepError::ShopClosed)?;
                if shop.set_frozen(*offer, *frozen) {
                    Ok(())
                } else {
                    Err(StepError::NoSuchOffer)
                }
            }
            RunAction::TakeFountain => {
                let product = self.take_pending(|pending| match pending {
                    Pending::Fountain(product) => Some(product.clone()),
                    _ => None,
                })?;
                self.state.add_product(product);
                Ok(())
            }
            RunAction::SkipPending => {
                let skipped =
                    self.take_pending(|pending| has_no_rule(pending).then(|| pending.clone()))?;
                self.skipped.push(skipped);
                Ok(())
            }
            RunAction::SettleFight(result) => self.settle(result, rules, rng),
        }
    }

    /// Rules that only the run as a whole can check. [`RunState`] checks its own.
    pub(crate) fn check(&self, action: &RunAction, rules: &GameRules) -> Result<(), StepError> {
        let state = &self.state;
        let waits = |wanted: fn(&Pending) -> bool| state.pending.iter().any(wanted);
        if waits(|pending| matches!(pending, Pending::TakeOffer { .. }))
            && !matches!(action, RunAction::TakeOffer { .. })
        {
            return Err(RunError::PendingEffects.into());
        }
        match action {
            RunAction::Player(Action::BuyXp | Action::BuyLevel | Action::LeaveShop) => {
                self.in_shop().map(drop)
            }
            RunAction::Player(Action::Use { product, target }) => {
                let owned = state.products.iter().find(|owned| owned.id == *product);
                let effect =
                    owned.and_then(|owned| potions::effect_of(&owned.product, state.candies_used));
                // The potion takes effect at once, so it needs an offer.
                if let Some(potions::Use::TakeOffer(_)) = effect {
                    self.can_shop()?;
                    let mut offers = self.in_shop()?.offers().iter();
                    if !offers.any(|offer| offer.product.kind == ProductKind::Item) {
                        return Err(StepError::NoSuchOffer);
                    }
                }
                let without_target = matches!(
                    effect,
                    Some(potions::Use::Run(_) | potions::Use::Level | potions::Use::TakeOffer(_))
                );
                if without_target && *target != oakentower_environment::Target::None {
                    return Err(RunError::InvalidTarget.into());
                }
                Ok(())
            }
            RunAction::Player(Action::FinishFight { .. }) if state.phase != Phase::Fight => {
                Err(RunError::WrongPhase.into())
            }
            RunAction::SettleFight(_) if state.phase != Phase::Fight => {
                Err(RunError::WrongPhase.into())
            }
            RunAction::SettleFight(result) => {
                let mut gains = result.gains.permanent_gains.iter();
                match gains.find(|gain| state.item(gain.instance_id).is_none()) {
                    Some(gain) => Err(RunError::UnknownItem(gain.instance_id).into()),
                    None => Ok(()),
                }
            }
            RunAction::Player(_) => Ok(()),
            RunAction::OpenPotionShop => {
                if waits(|pending| matches!(pending, Pending::PotionShop { .. })) {
                    Ok(())
                } else {
                    Err(StepError::NothingPending)
                }
            }
            RunAction::TakePotion { offer } => {
                self.nothing_pending()?;
                if purchase(self.potion(*offer)?)?.price > state.gold {
                    return Err(RunError::NotEnoughGold.into());
                }
                Ok(())
            }
            RunAction::LeavePotionShop => match self.potion_shop {
                Some(_) => Ok(()),
                None => Err(StepError::ShopClosed),
            },
            RunAction::OpenShop => {
                self.can_shop()?;
                match self.shop {
                    _ if self.potion_shop.is_some() => Err(StepError::ShopOpen),
                    Some(_) => Err(StepError::ShopOpen),
                    None => Ok(()),
                }
            }
            RunAction::Reroll => {
                self.can_shop()?;
                if self.reroll_price()? > state.gold {
                    return Err(RunError::NotEnoughGold.into());
                }
                Ok(())
            }
            RunAction::Buy { offer } => {
                self.can_shop()?;
                let offer = purchase(self.offer(*offer)?)?;
                if offer.price > state.gold {
                    return Err(RunError::NotEnoughGold.into());
                }
                known(&offer.product, rules)
            }
            RunAction::SetFrozen { offer, .. } => {
                self.can_shop()?;
                self.offer(*offer).map(drop)
            }
            RunAction::TakeOffer { offer } => {
                if !waits(|pending| matches!(pending, Pending::TakeOffer { .. })) {
                    return Err(StepError::NothingPending);
                }
                let offer = self.offer(*offer)?;
                if offer.product.kind != ProductKind::Item {
                    return Err(RunError::InvalidTarget.into());
                }
                known(&offer.product, rules)
            }
            RunAction::TakeFountain => {
                if waits(|pending| matches!(pending, Pending::Fountain(_))) {
                    Ok(())
                } else {
                    Err(StepError::NothingPending)
                }
            }
            RunAction::SkipPending => {
                if waits(has_no_rule) {
                    Ok(())
                } else {
                    Err(StepError::NothingPending)
                }
            }
        }
    }

    /// Gold the next reroll costs.
    pub fn reroll_price(&self) -> Result<i64, StepError> {
        Ok(self.in_shop()?.reroll_price(&self.credits()) as i64)
    }

    fn in_shop(&self) -> Result<&Shop, StepError> {
        self.shop.as_ref().ok_or(StepError::ShopClosed)
    }

    /// Whether the shop can be used: no encounter, fight or open reward is in the way.
    fn can_shop(&self) -> Result<(), StepError> {
        if self.state.phase != Phase::Shop {
            return Err(RunError::WrongPhase.into());
        }
        self.nothing_pending()
    }

    fn nothing_pending(&self) -> Result<(), StepError> {
        if !self.state.pending.is_empty() {
            return Err(RunError::PendingEffects.into());
        }
        Ok(())
    }

    fn offer(&self, index: usize) -> Result<&Offer, StepError> {
        let mut offers = self.in_shop()?.offers().iter();
        offers
            .find(|offer| offer.index == index)
            .ok_or(StepError::NoSuchOffer)
    }

    fn potion(&self, index: usize) -> Result<&Offer, StepError> {
        let shop = self.potion_shop.as_ref().ok_or(StepError::ShopClosed)?;
        let mut offers = shop.offers().iter();
        offers
            .find(|offer| offer.index == index)
            .ok_or(StepError::NoSuchOffer)
    }

    fn remove_offer(&mut self, index: usize) {
        if let Some(shop) = &mut self.shop {
            shop.buy(index);
        }
    }

    /// Removes the oldest pending effect that `pick` accepts.
    fn take_pending<T>(&mut self, pick: impl Fn(&Pending) -> Option<T>) -> Result<T, StepError> {
        let pending = &mut self.state.pending;
        let mut found = pending.iter().enumerate();
        let (index, picked) = found
            .find_map(|(index, pending)| Some((index, pick(pending)?)))
            .ok_or(StepError::NothingPending)?;
        pending.remove(index);
        Ok(picked)
    }

    fn open_potion_shop(
        &mut self,
        rules: &GameRules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), StepError> {
        let waiting = |pending: &Pending| match pending {
            Pending::PotionShop { steal } => Some(*steal),
            _ => None,
        };
        let steal = self.state.pending.iter().find_map(waiting);
        let steal = steal.ok_or(StepError::NothingPending)?;
        let mut stream = rng.clone();
        let context = self.shop_context(rules, &[]);
        self.potion_shop = Some(PotionShop::open(&mut stream, &context, steal)?);
        self.take_pending(waiting)?;
        *rng = stream;
        Ok(())
    }

    fn open_shop(
        &mut self,
        rules: &GameRules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), StepError> {
        let owned = self.owned_items();
        let mut stream = rng.clone();
        let mut reads = self.reads.clone();
        let context = self.shop_context(rules, &owned);
        let shop = Shop::open_day(&mut stream, &context, &mut reads, self.frozen.clone())?;
        self.shop = Some(shop);
        self.frozen.clear();
        self.reads = reads;
        *rng = stream;
        Ok(())
    }

    fn reroll(
        &mut self,
        rules: &GameRules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), StepError> {
        let owned = self.owned_items();
        let mut shop = self.in_shop()?.clone();
        let mut stream = rng.clone();
        let mut reads = self.reads.clone();
        let mut credits = self.credits();
        let luck = u32::try_from(self.state.luck).unwrap_or(0);
        let context = self.shop_context(rules, &owned);
        let result = shop.reroll(&mut stream, &context, &mut reads, &mut credits, luck)?;

        self.shop = Some(shop);
        self.reads = reads;
        *rng = stream;
        self.hoard_ready = credits.dragons_hoard;
        let state = &mut self.state;
        state.gold -= result.paid as i64;
        state.free_rerolls = credits.free;
        state.cheap_rerolls = credits.half_price;
        state.lucky_rerolls = credits.lucky;
        state.rules.remove(&RunRule::FlashSale);
        Ok(())
    }

    fn settle(
        &mut self,
        result: &FightResult,
        rules: &GameRules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), StepError> {
        let mut next = self.state.clone();
        let gains = &result.gains;
        for gain in &gains.permanent_gains {
            let item = next.item_mut(gain.instance_id);
            let item = item.ok_or(RunError::UnknownItem(gain.instance_id))?;
            gain.apply(&mut item.state.stats);
        }
        next.max_hp += gains.max_hp_gain.round() as i64;
        next.shock_damage += gains.shock_damage_gain.round() as i64;
        next.gold += gains.gold_gain.round() as i64;
        next.apply(
            Action::FinishFight { won: result.won },
            &rules.environment,
            rng,
        )?;
        if next.day == HOARD_DAY && next.day != self.state.day {
            self.hoard_ready = next.rules.remove(&RunRule::DragonsHoard);
        }
        self.state = next;
        Ok(())
    }

    fn credits(&self) -> RerollCredits {
        RerollCredits {
            free: self.state.free_rerolls,
            half_price: self.state.cheap_rerolls,
            lucky: self.state.lucky_rerolls,
            dragons_hoard: self.hoard_ready,
        }
    }

    fn owned_items(&self) -> Vec<OwnedItem> {
        let items = self.state.items.iter().map(|item| OwnedItem {
            item: item.state.slug.clone(),
            star: item.state.star,
        });
        items.collect()
    }

    fn shop_context<'a>(&'a self, rules: &'a GameRules, owned: &'a [OwnedItem]) -> ShopContext<'a> {
        let has = |rule| self.state.has_rule(rule);
        ShopContext {
            catalog: &rules.shop,
            pools: &self.state.pools,
            level: i32::from(self.state.level),
            day: u32::from(self.state.day),
            owned,
            modifiers: ShopModifiers {
                eight_offers: has(RunRule::ExtraShopOffer),
                mass_production: has(RunRule::MassProduction),
                flash_sale: has(RunRule::FlashSale),
                salesman: has(RunRule::ShopSales),
                // Only one Discount License counts.
                cheaper_rerolls: self.state.reroll_discount > 0,
                deep_freeze: has(RunRule::DeepFreeze),
                flashes_off: self.flashes_off,
                trick_or_treat: has(RunRule::CandyInShop),
                presents: has(RunRule::PresentsInShop),
            },
        }
    }
}

/// Whether no action can carry out this pending effect.
pub(crate) fn has_no_rule(pending: &Pending) -> bool {
    matches!(
        pending,
        Pending::DiscoverMostOwnedType | Pending::SideEvent(_)
    )
}

fn known(product: &ProductRef, rules: &GameRules) -> Result<(), StepError> {
    if product.kind == ProductKind::Item && rules.environment.items.get(&product.id).is_none() {
        return Err(RunError::UnknownRecord(product.id.clone()).into());
    }
    Ok(())
}

fn purchase(offer: &Offer) -> Result<Purchase, StepError> {
    let bonus = offer.bonus.as_ref().map(stat_change).transpose()?;
    Ok(Purchase {
        product: offer.product.clone(),
        star: offer.star,
        copies: offer.copies,
        price: offer.price as i64,
        bonus: bonus.unwrap_or_default(),
    })
}

fn stat_change(bonus: &LuckyBonus) -> Result<StatChange, StepError> {
    let mut change = StatChange::default();
    let stat = match bonus.stat.as_str() {
        "bleed" => &mut change.bleed,
        "burn" => &mut change.burn,
        "heal" => &mut change.heal,
        "multicast" => &mut change.multicast,
        "poison" => &mut change.poison,
        other => return Err(RunError::UnknownRecord(other.to_owned()).into()),
    };
    *stat = bonus.amount;
    Ok(change)
}
