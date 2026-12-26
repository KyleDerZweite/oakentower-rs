//! Moves an open shop between a run and the shop module.

use super::state::check_whole;
use super::{Run, RunState, RunStep};
use crate::error::in_range;
use crate::player::{Phase, Player, PlayerItem, RunRule};
use crate::shop::{Modifiers, OwnedItem, ShopSetup, ShopState, ShopStock};
use crate::{ApiError, ErrorCode, Request, Saved};
use oakentower_rng::Well512;
use oakentower_shop::Shop as Simulator;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Shops the player can open in the shop module before the run takes them back.
const MAX_REROLLS: u32 = 100_000;

/// Hands the open shop to the shop module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToShopRequest {
    pub saved: Saved<RunState>,
}

impl Request for ToShopRequest {
    fn check_saved(raw: &Value) -> Result<(), ApiError> {
        Saved::<RunState>::check_header(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShopOfRun {
    /// Works with every entry point of the shop module.
    pub saved: Saved<ShopState>,
}

/// Starts a run at a shop of the shop module. These are the values a shop does not know.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FromShopRequest {
    /// Its setup needs `gold`.
    pub shop: Saved<ShopState>,
    /// XP since the last level.
    pub xp: i64,
    /// Gold at the start of each day.
    pub income: i64,
    pub max_hp: i64,
    pub lives: u8,
    pub trophies: u8,
}

impl Request for FromShopRequest {
    fn check_header(raw: &Value) -> Result<(), ApiError> {
        Saved::<ShopState>::check_header(&raw["shop"])
    }
}

/// Goes on with a run after rerolls and freezing in the shop module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnShopRequest {
    /// The run that [`Run::to_shop`] got.
    pub saved: Saved<RunState>,
    /// The shop on the same day, without purchases. The run has to make them, because only it
    /// knows merges and potions.
    pub shop: Saved<ShopState>,
}

impl Request for ReturnShopRequest {
    fn check_header(raw: &Value) -> Result<(), ApiError> {
        Saved::<RunState>::check_header(&raw["saved"])?;
        Saved::<ShopState>::check_header(&raw["shop"])
    }
}

impl Run {
    /// The open shop with its offers, prices and random state.
    pub fn to_shop(&self, request: &ToShopRequest) -> Result<ShopOfRun, ApiError> {
        let random = request.saved.stream()?;
        let run = self.normal(&request.saved.state)?;
        let state = shop_state(&run)?;
        Ok(ShopOfRun {
            saved: Saved::new(&random, state),
        })
    }

    /// Starts a run at an open shop. Items get their plain stats and stay in the inventory.
    ///
    /// The perk is not part of a shop, only its effects on the offers. Change `player` in the
    /// result for everything else, such as slots or changed items.
    pub fn from_shop(&self, request: &FromShopRequest) -> Result<RunStep, ApiError> {
        let random = request.shop.stream()?;
        let ShopState {
            setup,
            shop,
            known_items,
        } = &request.shop.state;
        let gold = setup.gold.ok_or_else(|| {
            ApiError::new(ErrorCode::InvalidState, "a run needs 'gold' in the setup")
        })?;
        check_whole(gold)?;
        let modifiers = &setup.modifiers;
        let rules = [
            (modifiers.eight_offers, RunRule::ExtraShopOffer),
            (modifiers.mass_production, RunRule::MassProduction),
            (modifiers.flash_sale, RunRule::FlashSale),
            (modifiers.salesman, RunRule::ShopSales),
            (modifiers.deep_freeze, RunRule::DeepFreeze),
            (modifiers.trick_or_treat, RunRule::CandyInShop),
            (modifiers.presents, RunRule::PresentsInShop),
        ];
        let items = (1..).zip(&setup.owned).map(|(id, owned)| PlayerItem {
            star: owned.star,
            ..PlayerItem::plain(id, &owned.item)
        });
        let player = Player {
            day: setup.day,
            level: setup.level,
            xp: request.xp,
            gold: gold as i64,
            income: request.income,
            max_hp: request.max_hp,
            lives: request.lives,
            trophies: request.trophies,
            luck: setup.luck.into(),
            free_rerolls: setup.credits.free,
            cheap_rerolls: setup.credits.half_price,
            lucky_rerolls: setup.credits.lucky,
            reroll_discount: modifiers.cheaper_rerolls.into(),
            packs: setup.packs.clone(),
            duos: setup.duos,
            extra_copies: setup.extra_copies.clone(),
            rules: rules
                .into_iter()
                .filter_map(|(on, rule)| on.then_some(rule))
                .collect(),
            items: items.collect(),
            ..Player::default()
        };
        let state = RunState {
            phase: Phase::Shop {},
            player,
            shop: Some(shop.clone()),
            potion_shop: None,
            frozen: Vec::new(),
            known_items: known_items.clone(),
            hoard_ready: setup.credits.dragons_hoard,
            flashes_off: modifiers.flashes_off,
        };
        self.checked(&random, &state)
    }

    pub fn return_shop(&self, request: &ReturnShopRequest) -> Result<RunStep, ApiError> {
        request.saved.stream()?;
        let random = request.shop.stream()?;
        let mut run = self.normal(&request.saved.state)?;
        let before = shop_state(&run)?;
        let ShopState {
            setup,
            shop,
            known_items,
        } = &request.shop.state;
        check_continues(&before, setup, shop)?;
        let player = &mut run.player;
        // Equal to a whole number after the check.
        player.gold = setup.gold.unwrap_or_default() as i64;
        player.free_rerolls = setup.credits.free;
        player.cheap_rerolls = setup.credits.half_price;
        player.lucky_rerolls = setup.credits.lucky;
        if !setup.modifiers.flash_sale {
            player.rules.remove(&RunRule::FlashSale);
        }
        run.hoard_ready = setup.credits.dragons_hoard;
        run.shop = Some(shop.clone());
        run.known_items.clone_from(known_items);
        self.checked(&random, &run)
    }

    /// The state with every field that can be left out.
    fn normal(&self, state: &RunState) -> Result<RunState, ApiError> {
        Ok(RunState::of(&state.restore(&self.rules)?, &self.rules))
    }

    fn checked(&self, random: &Well512, state: &RunState) -> Result<RunStep, ApiError> {
        Ok(self.step(random, &state.restore(&self.rules)?))
    }
}

/// The shop of a run as the shop module saves it.
fn shop_state(run: &RunState) -> Result<ShopState, ApiError> {
    let shop = run
        .shop
        .clone()
        .ok_or_else(|| ApiError::new(ErrorCode::ShopClosed, "open the shop of the run first"))?;
    let player = &run.player;
    if !player.pending.is_empty() {
        return Err(ApiError::new(
            ErrorCode::PendingEffects,
            "resolve the pending effects first",
        ));
    }
    let has = |rule| player.rules.contains(&rule);
    let setup = ShopSetup {
        level: player.level,
        day: player.day,
        packs: player.packs.clone(),
        duos: player.duos,
        extra_copies: player.extra_copies.clone(),
        luck: player.luck as u8,
        credits: crate::shop::Credits {
            free: player.free_rerolls,
            half_price: player.cheap_rerolls,
            lucky: player.lucky_rerolls,
            dragons_hoard: run.hoard_ready,
        },
        modifiers: Modifiers {
            eight_offers: has(RunRule::ExtraShopOffer),
            mass_production: has(RunRule::MassProduction),
            flash_sale: has(RunRule::FlashSale),
            salesman: has(RunRule::ShopSales),
            cheaper_rerolls: player.reroll_discount > 0,
            deep_freeze: has(RunRule::DeepFreeze),
            flashes_off: run.flashes_off,
            trick_or_treat: has(RunRule::CandyInShop),
            presents: has(RunRule::PresentsInShop),
        },
        owned: player
            .items
            .iter()
            .map(|item| OwnedItem {
                item: item.item.clone(),
                star: item.star,
            })
            .collect(),
        gold: Some(player.gold as f64),
    };
    Ok(ShopState {
        setup,
        shop,
        known_items: run.known_items.clone(),
    })
}

/// Checks that only rerolls and freezing lie between two states of a shop.
///
/// A potion taken for free before another reroll leaves no trace, so it is not found.
fn check_continues(
    before: &ShopState,
    setup: &ShopSetup,
    shop: &ShopStock,
) -> Result<(), ApiError> {
    let mismatch = |message| Err(ApiError::new(ErrorCode::ShopMismatch, message));
    let Some(rerolls) = shop.rerolls.checked_sub(before.shop.rerolls) else {
        return mismatch("the shop is older than that of the run");
    };
    in_range("number of new rerolls", rerolls, 0, MAX_REROLLS)?;

    // What the same rerolls make of the shop of the run.
    let mut expected = before.setup.clone();
    let mut credits = (&expected.credits).into();
    let mut stock = Simulator::restore(before.shop.restore());
    let paid = stock.pay_rerolls(&mut credits, rerolls);
    expected.gold = expected.gold.map(|gold| gold - paid);
    expected.credits = credits.into();
    if rerolls > 0 {
        expected.credits.lucky = expected.credits.lucky.saturating_sub(rerolls);
        expected.modifiers.flash_sale = false;
        // Whether the Hoard still waits depends on the random stream.
        expected.credits.dragons_hoard &= setup.credits.dragons_hoard;
    }
    let stock = ShopStock::of(&stock);
    if expected != *setup
        || (stock.reroll_price, stock.paid_rerolls) != (shop.reroll_price, shop.paid_rerolls)
    {
        return mismatch("only rerolls and freezing can change the shop outside of the run");
    }
    let complete = match rerolls {
        0 => {
            let place = |offer: &crate::shop::Offer| crate::shop::Offer {
                frozen: false,
                ..offer.clone()
            };
            let old = before.shop.offers.iter().map(place);
            old.eq(shop.offers.iter().map(place))
        }
        _ => shop.offers.len() == setup.shop_size(),
    };
    if !complete {
        return mismatch("buy offers in the run, not in its shop");
    }
    Ok(())
}
