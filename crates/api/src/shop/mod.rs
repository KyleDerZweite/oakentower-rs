//! Opens and rerolls shops with a free choice of level, day, packs, Luck and perks.

mod chances;
mod search;
mod state;

pub use chances::{LuckyChance, OfferChance, RarityChance, ShopChances, ShopChancesRequest};
pub use search::{PlanRequest, SearchRequest, SearchResult, ShopPlan};
pub use state::{Bonus, Credits, Modifiers, Offer, OwnedItem, ShopSetup, ShopState, ShopStock};

use state::check_frozen;

use crate::pools::{check_packs, run_pools};
use crate::rules::{RuleInfo, assumed, confirmed};
use crate::{ApiError, ErrorCode, Product, RandomInput, Request, Saved};
use oakentower_catalog::{Catalog, LuckyShopDef, RunPools};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::Well512;
use oakentower_shop::{Shop as Simulator, ShopCatalog, ShopContext, ShopModifiers, TypeReads};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Fills a pack selection up to [`oakentower_catalog::MIN_RUN_PACKS`] (8) with random packs.
///
/// Mirrors the in-game fallback when a player picks fewer than eight packs or none at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillPacksRequest {
    /// Slugs of the chosen packs. Empty or fewer than 8 draws random packs up to 8.
    #[serde(default)]
    pub packs: Vec<String>,
    pub random: RandomInput,
}

impl Request for FillPacksRequest {}

/// Result of [`Shop::fill_packs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilledPacks {
    /// Chosen packs followed by any randomly added packs.
    pub packs: Vec<String>,
    /// Packs drawn to reach the minimum of 8. Empty if at least 8 packs were already chosen.
    pub added: Vec<String>,
}

/// Opens the first shop of a day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRequest {
    pub setup: ShopSetup,
    pub random: RandomInput,
    /// Products frozen on the day before, in the order they were frozen.
    #[serde(default)]
    pub frozen: Vec<Product>,
    /// The game was just started, so the first look at every item draws two more words.
    /// This only matters to repeat a recorded shop.
    #[serde(default)]
    pub new_session: bool,
}

impl Request for StartRequest {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    pub saved: Saved<ShopState>,
    pub action: ShopAction,
}

impl Request for ApplyRequest {
    fn check_saved(raw: &Value) -> Result<(), ApiError> {
        Saved::<ShopState>::check_header(raw)
    }
}

/// `index` is [`Offer::index`], which an offer keeps until it is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShopAction {
    // Braces, because serde accepts unknown fields next to a plain variant.
    Reroll {},
    Buy { index: u8 },
    SetFrozen { index: u8, frozen: bool },
    NextDay {},
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PricesRequest {
    pub saved: Saved<ShopState>,
}

impl Request for PricesRequest {
    fn check_saved(raw: &Value) -> Result<(), ApiError> {
        Saved::<ShopState>::check_header(raw)
    }
}

/// Result of [`Shop::start`] and [`Shop::apply`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShopStep {
    pub event: ShopEvent,
    pub prices: ShopPrices,
    pub saved: Saved<ShopState>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShopEvent {
    DayOpened {
        day: u16,
    },
    Rerolled {
        paid: f64,
        lucky_shop: Option<LuckyShop>,
    },
    Bought {
        offer: Offer,
    },
    FrozenSet {
        index: u8,
        frozen: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LuckyShop {
    pub id: String,
    pub display_name: String,
    /// Whether a recorded shop or a static check confirms this variant.
    pub confirmed: bool,
}

impl From<&LuckyShopDef> for LuckyShop {
    fn from(def: &LuckyShopDef) -> Self {
        Self {
            id: def.id.clone(),
            display_name: def.display_name.clone(),
            confirmed: def.is_confirmed(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShopPrices {
    pub reroll: Price,
    pub offers: Vec<OfferPrice>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Price {
    pub price: f64,
    /// `null` if the setup has no gold.
    pub affordable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OfferPrice {
    pub index: u8,
    /// Price without a sale.
    pub base_price: f64,
    /// What the player pays for all copies.
    pub price: f64,
    pub affordable: Option<bool>,
    /// Place on the screen of the game, both from 0.
    pub row: usize,
    pub column: usize,
}

/// The shop simulator.
#[derive(Debug, Clone)]
pub struct Shop {
    catalog: ShopCatalog,
}

impl Shop {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            catalog: ShopCatalog::from_catalog(catalog)?,
        })
    }

    pub fn rules() -> Vec<RuleInfo> {
        oakentower_shop::RULES
            .iter()
            .map(|rule| match rule.confirmed {
                true => confirmed(rule.name),
                false => assumed(rule.name),
            })
            .collect()
    }

    /// Fills a pack selection with distinct random packs up to the in-game minimum of eight.
    ///
    /// Pass the resulting `packs` to [`Shop::start`], [`Shop::chances`], [`Shop::search`],
    /// or [`crate::loot::Loot`] requests.
    pub fn fill_packs(&self, request: &FillPacksRequest) -> Result<FilledPacks, ApiError> {
        let mut random = request.random.stream()?;
        check_packs(&self.catalog.pools, &request.packs)?;
        let packs = oakentower_shop::fill_packs(&self.catalog.pools, &request.packs, &mut random)
            .map_err(|err| ApiError::new(ErrorCode::UnknownPack, err.to_string()))?;
        let added = packs[request.packs.len()..].to_vec();
        Ok(FilledPacks { packs, added })
    }

    pub fn start(&self, request: &StartRequest) -> Result<ShopStep, ApiError> {
        let mut random = request.random.stream()?;
        let reads = match request.new_session {
            true => TypeReads::new_session(),
            false => TypeReads::complete(),
        };
        let setup = request.setup.clone();
        self.check_setup(&setup)?;
        check_frozen(&request.frozen, &self.catalog.products)?;
        let frozen = request.frozen.iter().map(ProductRef::from).collect();
        self.open_day(&mut random, setup, reads, frozen)
    }

    /// Carries out one action. The request keeps the state before it.
    pub fn apply(&self, request: &ApplyRequest) -> Result<ShopStep, ApiError> {
        let mut random = request.saved.stream()?;
        let state = &request.saved.state;
        self.check_state(state)?;
        let mut setup = state.setup.clone();
        let mut shop = Simulator::restore(state.shop.restore());
        let mut reads = TypeReads::restore(state.known_items.clone());

        let event = match request.action {
            ShopAction::Reroll {} => {
                let mut credits = (&setup.credits).into();
                pay(&mut setup, shop.reroll_price(&credits))?;
                let result = self.with_context(&setup, |ctx| {
                    let luck = setup.luck.into();
                    Ok(shop.reroll(&mut random, ctx, &mut reads, &mut credits, luck)?)
                })?;
                setup.credits = credits.into();
                setup.modifiers.flash_sale = false;
                let number = result.lucky_shop;
                let lucky = number.and_then(|number| self.catalog.lucky_shops.get(number));
                ShopEvent::Rerolled {
                    paid: result.paid,
                    lucky_shop: lucky.map(LuckyShop::from),
                }
            }
            ShopAction::Buy { index } => {
                let bought = shop.buy(index.into()).ok_or_else(|| no_such_offer(index))?;
                pay(&mut setup, bought.price)?;
                if bought.product.kind == ProductKind::Item {
                    let item = OwnedItem {
                        item: bought.product.id.clone(),
                        star: bought.star,
                    };
                    setup
                        .owned
                        .extend(std::iter::repeat_n(item, bought.copies.into()));
                }
                ShopEvent::Bought {
                    offer: (&bought).into(),
                }
            }
            ShopAction::SetFrozen { index, frozen } => {
                if !shop.set_frozen(index.into(), frozen) {
                    return Err(no_such_offer(index));
                }
                ShopEvent::FrozenSet { index, frozen }
            }
            ShopAction::NextDay {} => {
                setup.day = setup.day.saturating_add(1);
                self.check_setup(&setup)?;
                return self.open_day(&mut random, setup, reads, shop.frozen().to_vec());
            }
        };
        self.step(event, &random, setup, &shop, &reads)
    }

    /// Prices of the next reroll and of all offers. [`ShopStep`] already contains them. This is for
    /// a state whose setup changed.
    pub fn prices(&self, request: &PricesRequest) -> Result<ShopPrices, ApiError> {
        request.saved.stream()?;
        let state = &request.saved.state;
        self.check_state(state)?;
        self.prices_of(&state.setup, &Simulator::restore(state.shop.restore()))
    }

    fn open_day(
        &self,
        random: &mut Well512,
        setup: ShopSetup,
        mut reads: TypeReads,
        frozen: Vec<ProductRef>,
    ) -> Result<ShopStep, ApiError> {
        let shop = self.with_context(&setup, |ctx| {
            Ok(Simulator::open_day(random, ctx, &mut reads, frozen)?)
        })?;
        let event = ShopEvent::DayOpened { day: setup.day };
        self.step(event, random, setup, &shop, &reads)
    }

    fn step(
        &self,
        event: ShopEvent,
        random: &Well512,
        setup: ShopSetup,
        shop: &Simulator,
        reads: &TypeReads,
    ) -> Result<ShopStep, ApiError> {
        let prices = self.prices_of(&setup, shop)?;
        let state = ShopState {
            setup,
            shop: ShopStock::of(shop),
            known_items: reads.known().cloned(),
        };
        Ok(ShopStep {
            event,
            prices,
            saved: Saved::new(random, state),
        })
    }

    fn prices_of(&self, setup: &ShopSetup, shop: &Simulator) -> Result<ShopPrices, ApiError> {
        let affordable = |price| setup.gold.map(|gold| price <= gold);
        let reroll = shop.reroll_price(&(&setup.credits).into());
        let offers = shop
            .offers()
            .iter()
            .map(|offer| {
                let (row, column) = Simulator::screen_position(offer.index, setup.shop_size());
                Ok(OfferPrice {
                    index: offer.index as u8,
                    base_price: self.product(&offer.product)?.price,
                    price: offer.price,
                    affordable: affordable(offer.price),
                    row,
                    column,
                })
            })
            .collect::<Result<_, ApiError>>()?;
        Ok(ShopPrices {
            reroll: Price {
                price: reroll,
                affordable: affordable(reroll),
            },
            offers,
        })
    }

    fn pools(&self, setup: &ShopSetup) -> Result<RunPools, ApiError> {
        run_pools(
            &self.catalog.products,
            &self.catalog.pools,
            &setup.packs,
            setup.duos,
            &setup.extra_copies,
        )
    }

    fn with_context<T>(
        &self,
        setup: &ShopSetup,
        run: impl FnOnce(&ShopContext) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let pools = self.pools(setup)?;
        let owned: Vec<_> = setup.owned.iter().map(Into::into).collect();
        run(&ShopContext {
            catalog: &self.catalog,
            pools: &pools,
            level: setup.level.into(),
            day: setup.day.into(),
            owned: &owned,
            modifiers: ShopModifiers::from(&setup.modifiers),
        })
    }
}

fn pay(setup: &mut ShopSetup, price: f64) -> Result<(), ApiError> {
    if let Some(gold) = &mut setup.gold {
        if price > *gold {
            return Err(ApiError::new(
                ErrorCode::NotEnoughGold,
                format!("this costs {price} gold, {gold} are left"),
            ));
        }
        *gold -= price;
    }
    Ok(())
}

fn no_such_offer(index: u8) -> ApiError {
    ApiError::new(
        ErrorCode::NoSuchOffer,
        format!("the shop has no offer {index}"),
    )
}
