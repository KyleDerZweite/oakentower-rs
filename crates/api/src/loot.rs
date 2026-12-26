//! Opens chests and presents.

use crate::pools::run_pools;
use crate::rules::{RuleInfo, assumed};
use crate::{
    ApiError, BatchBlock, ErrorCode, ItemCopies, ModuleState, Product, ProductKind, RandomInput,
    Request, Saved,
};
use oakentower_catalog::{
    Catalog, ChestDef, PresentDef, RunPools, TypedChestCatalog, TypedPresentCatalog,
    TypedProductCatalog, TypedShopPools,
};
use oakentower_model::ProductRef;
use oakentower_rewards::{
    OpenContext, OpenError, RarityPools, RewardChance, chest_chances, open_chest, open_present,
    present_chances,
};
use oakentower_rng::Well512;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Evidence for these rules: `docs/internals/09_rewards.md`.
const RULES: &[RuleInfo] = &[
    assumed("pools of all presents and chests"),
    assumed("every entry of a pool is equally likely and offered at most once"),
    assumed("order of the random draws"),
    assumed("a present shows three offers, a chest three and the Essence Chest two"),
    assumed("the Treasure perk adds one offer to every chest"),
    assumed("conditional rewards of the Blue and the Red Present"),
    assumed("a Leftover Package picks each rarity equally often"),
    assumed("Midas' Goblet replaces Goblet in the Shiny Present"),
    assumed("the Essence Chest holds the Essences of the active packs"),
];

/// Everything that decides what a container offers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootSetup {
    /// Slugs of the active packs. Their order matters only for the draws of the Essence Chest.
    pub packs: Vec<String>,
    #[serde(default)]
    pub duos: bool,
    #[serde(default)]
    pub extra_copies: Vec<ItemCopies>,
    /// Treasure perk: chests show one more offer.
    #[serde(default)]
    pub treasure_perk: bool,
    /// Goblets have become Midas' Goblets.
    #[serde(default)]
    pub midas_goblets: bool,
}

/// Opens a container with new randomness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenRequest {
    /// A chest or a present.
    pub container: Product,
    pub setup: LootSetup,
    pub random: RandomInput,
}

impl Request for OpenRequest {}

/// Opens another container after a saved one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenNextRequest {
    pub saved: Saved<LootState>,
    pub container: Product,
}

impl Request for OpenNextRequest {
    fn check_saved(raw: &Value) -> Result<(), ApiError> {
        Saved::<LootState>::check_header(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootState {
    /// Can be changed between two openings.
    pub setup: LootSetup,
    /// The container opened last.
    pub container: Product,
    /// Its rewards, from left to right. The player takes one of them.
    pub offers: Vec<Product>,
}

impl ModuleState for LootState {
    const MODULE: &'static str = "loot";
    const SCHEMA: u32 = 1;
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Opened {
    pub saved: Saved<LootState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootChancesRequest {
    pub container: Product,
    pub setup: LootSetup,
}

impl Request for LootChancesRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LootChances {
    /// Number of offers in one opening.
    pub offers: usize,
    pub rewards: Vec<LootChance>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LootChance {
    pub product: Product,
    /// Chance from 0 to 1 that the opening offers this reward.
    pub chance: f64,
    /// Average number of offers with this reward.
    pub expected: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootBatchRequest {
    pub container: Product,
    pub setup: LootSetup,
    pub block: BatchBlock,
}

impl Request for LootBatchRequest {}

/// Counts of one block. All numbers can be added across blocks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LootTally {
    pub openings: u32,
    /// Every possible reward, in the order of [`LootChances::rewards`].
    pub rewards: Vec<RewardTally>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RewardTally {
    pub product: Product,
    /// Openings that offered this reward.
    pub openings: u32,
    /// Offers with this reward. An opening can have several.
    pub offers: u32,
}

/// The loot simulator.
#[derive(Debug, Clone)]
pub struct Loot {
    products: TypedProductCatalog,
    pools: TypedShopPools,
    chests: TypedChestCatalog,
    presents: TypedPresentCatalog,
}

enum Container<'a> {
    Chest(&'a ChestDef),
    Present(&'a PresentDef),
}

impl Container<'_> {
    fn open(&self, random: &mut Well512, context: &OpenContext) -> Result<Vec<Product>, OpenError> {
        let offers = match self {
            Self::Chest(chest) => open_chest(random, chest, context),
            Self::Present(present) => open_present(random, present, context),
        }?;
        Ok(offers.as_slice().iter().map(Product::from).collect())
    }

    fn chances(&self, context: &OpenContext) -> Result<Vec<RewardChance>, OpenError> {
        match self {
            Self::Chest(chest) => chest_chances(chest, context),
            Self::Present(present) => present_chances(present, context),
        }
    }

    fn offers(&self, context: &OpenContext) -> usize {
        match self {
            Self::Chest(chest) => chest.offers + usize::from(context.treasure_perk),
            Self::Present(present) => present.offers,
        }
    }
}

impl Loot {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            products: TypedProductCatalog::from_catalog(catalog)?,
            pools: TypedShopPools::from_catalog(catalog)?,
            chests: TypedChestCatalog::from_catalog(catalog)?,
            presents: TypedPresentCatalog::from_catalog(catalog)?,
        })
    }

    pub fn rules() -> &'static [RuleInfo] {
        RULES
    }

    pub fn open(&self, request: &OpenRequest) -> Result<Opened, ApiError> {
        let random = request.random.stream()?;
        self.open_with(random, &request.setup, &request.container)
    }

    pub fn open_next(&self, request: &OpenNextRequest) -> Result<Opened, ApiError> {
        let random = request.saved.stream()?;
        self.open_with(random, &request.saved.state.setup, &request.container)
    }

    /// Chance of every reward. Shuffled pools count as evenly mixed, which is off by less than
    /// one in a million.
    pub fn chances(&self, request: &LootChancesRequest) -> Result<LootChances, ApiError> {
        let container = self.container(&request.container)?;
        self.with_context(&request.setup, |context| {
            let rewards = container.chances(context)?;
            Ok(LootChances {
                offers: container.offers(context),
                rewards: rewards
                    .into_iter()
                    .map(|reward| LootChance {
                        product: (&reward.product).into(),
                        chance: reward.chance,
                        expected: reward.expected,
                    })
                    .collect(),
            })
        })
    }

    /// Opens the same container many times and counts the offers.
    pub fn batch(&self, request: &LootBatchRequest) -> Result<LootTally, ApiError> {
        let container = self.container(&request.container)?;
        let streams = request.block.streams()?;
        self.with_context(&request.setup, |context| {
            let mut rewards: Vec<_> = container
                .chances(context)?
                .iter()
                .map(|reward| RewardTally {
                    product: (&reward.product).into(),
                    openings: 0,
                    offers: 0,
                })
                .collect();
            let places: BTreeMap<_, _> = rewards
                .iter()
                .enumerate()
                .map(|(place, reward)| (reward.product.clone(), place))
                .collect();
            for mut random in streams {
                let offers = container.open(&mut random, context)?;
                for (index, product) in offers.iter().enumerate() {
                    let reward = &mut rewards[places[product]];
                    reward.offers += 1;
                    reward.openings += u32::from(!offers[..index].contains(product));
                }
            }
            Ok(LootTally {
                openings: request.block.count,
                rewards,
            })
        })
    }

    fn open_with(
        &self,
        mut random: Well512,
        setup: &LootSetup,
        product: &Product,
    ) -> Result<Opened, ApiError> {
        let container = self.container(product)?;
        let offers =
            self.with_context(setup, |context| Ok(container.open(&mut random, context)?))?;
        let state = LootState {
            setup: setup.clone(),
            container: product.clone(),
            offers,
        };
        Ok(Opened {
            saved: Saved::new(&random, state),
        })
    }

    fn container(&self, product: &Product) -> Result<Container<'_>, ApiError> {
        let found = match product.kind {
            ProductKind::Chest => self.chests.get(&product.id).map(Container::Chest),
            ProductKind::Present => self.presents.get(&product.id).map(Container::Present),
            _ => None,
        };
        found.ok_or_else(|| {
            ApiError::new(
                ErrorCode::UnknownContainer,
                format!("no chest or present '{}'", ProductRef::from(product)),
            )
        })
    }

    fn with_context<T>(
        &self,
        setup: &LootSetup,
        run: impl FnOnce(&OpenContext) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let RunPools { items, .. } = run_pools(
            &self.products,
            &self.pools,
            &setup.packs,
            setup.duos,
            &setup.extra_copies,
        )?;
        let [common, rare, epic, legendary] = &items;
        let packs: Vec<&str> = setup.packs.iter().map(String::as_str).collect();
        run(&OpenContext {
            pools: RarityPools {
                common,
                rare,
                epic,
                legendary,
            },
            active_packs: &packs,
            treasure_perk: setup.treasure_perk,
            midas_goblets: setup.midas_goblets,
        })
    }
}
