//! How many shops an item takes, and what those shops cost.

use super::{Credits, Shop, ShopSetup};
use crate::error::in_range;
use crate::{ApiError, BatchBlock, ErrorCode, Product, Request};
use oakentower_model::ProductRef;
use oakentower_shop::{RerollCredits, SearchGoal, ShopModifiers, ShopPlan as Plan, ShopSearch};
use serde::{Deserialize, Serialize};

/// Most shops one sample or plan can have.
const MAX_SHOPS: u32 = 100_000;

/// Counts the shops until enough copies of a product were offered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    /// Stays the same for the whole search: the day does not advance and found copies do not
    /// count as owned. `gold`, `credits` and the sale prices do not matter.
    pub setup: ShopSetup,
    pub product: Product,
    /// Offered copies to find.
    pub copies: u32,
    /// Rerolls after the free shop of each day.
    pub rerolls_per_day: u32,
    /// Shops after which a sample gives up.
    pub limit: u32,
    pub block: BatchBlock,
}

impl Request for SearchRequest {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchResult {
    /// Shops each sample of the block needed, in order. `null` if the limit came first. The lists
    /// of neighboring blocks, one after the other, are the list of one large block.
    pub shops: Vec<Option<u32>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanRequest {
    pub shops: u32,
    /// Rerolls after the free shop of each day.
    pub rerolls_per_day: u32,
    /// The first rerolls use them up.
    #[serde(default)]
    pub credits: Credits,
    /// Discount License contract: rerolls cost 1 gold less.
    #[serde(default)]
    pub cheaper_rerolls: bool,
}

impl Request for PlanRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShopPlan {
    pub days: u32,
    pub rerolls: u32,
    /// Gold for all rerolls, without any purchase.
    pub gold: f64,
}

impl Shop {
    /// Preparing the search takes some milliseconds, so prefer blocks of many samples.
    ///
    /// With Luck, `owned` needs an item, because one Lucky Shop sells owned items. Without any, the
    /// search answers `empty_pool` before the first sample, whatever the seed and block are.
    pub fn search(&self, request: &SearchRequest) -> Result<SearchResult, ApiError> {
        let setup = &request.setup;
        self.check_setup(setup)?;
        in_range("copies", request.copies, 1, MAX_SHOPS)?;
        in_range("rerolls_per_day", request.rerolls_per_day, 0, MAX_SHOPS)?;
        in_range("limit", request.limit, 1, MAX_SHOPS)?;
        let streams = request.block.streams()?;
        let rerolls = request.rerolls_per_day > 0 && request.limit > 1;
        if rerolls && self.needs_owned_item(setup, &RerollCredits::default()) {
            return Err(ApiError::new(
                ErrorCode::EmptyPool,
                "with Luck, a reroll can open the Lucky Shop that sells owned items: \
                 add an item to setup.owned, or set setup.luck to 0",
            ));
        }
        let product = ProductRef::from(&request.product);
        self.with_context(setup, |ctx| {
            let goal = SearchGoal {
                product: &product,
                copies: request.copies,
                rerolls_per_day: request.rerolls_per_day,
                luck: setup.luck.into(),
                limit: request.limit,
            };
            let shops = ShopSearch::new(*ctx, goal)?.run(streams)?;
            Ok(SearchResult { shops })
        })
    }

    /// Days, rerolls and gold it takes to see a number of shops. Needs no catalog.
    pub fn plan(request: &PlanRequest) -> Result<ShopPlan, ApiError> {
        in_range("shops", request.shops, 1, MAX_SHOPS)?;
        in_range("rerolls_per_day", request.rerolls_per_day, 0, MAX_SHOPS)?;
        let modifiers = ShopModifiers {
            cheaper_rerolls: request.cheaper_rerolls,
            ..Default::default()
        };
        let plan = Plan::new(
            request.shops,
            request.rerolls_per_day,
            &modifiers,
            (&request.credits).into(),
        );
        Ok(ShopPlan {
            days: plan.days,
            rerolls: plan.rerolls,
            gold: plan.gold,
        })
    }
}
