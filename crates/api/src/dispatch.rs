//! Single-source-of-truth dispatch table for the JSON API entry points.

use serde::Serialize;

use crate::build_code::BuildCode;
use crate::encounters::Encounters;
use crate::fight::Fight;
use crate::loot::Loot;
use crate::placement::Placer;
use crate::shop::Shop;
use crate::static_rules::static_rules;
use crate::{ApiError, Catalog, call, health, progression};

/// All request-taking entry points, in stable order.
pub const REQUEST_ENDPOINTS: &[&str] = &[
    "shop.start",
    "shop.apply",
    "shop.prices",
    "shop.chances",
    "shop.search",
    "shop.plan",
    "shop.fill_packs",
    "loot.open",
    "loot.open_next",
    "loot.chances",
    "loot.batch",
    "health.table",
    "progression.start",
    "progression.apply",
    "encounters.options",
    "encounters.draw",
    "encounters.choose",
    "encounters.choose_blessing",
    "fight.run",
    "fight.batch",
    "fight.support",
    "placement.score",
    "placement.compare",
    "placement.finish",
    "placement.oak_score",
    "placement.oak_compare",
    "placement.oak_finish",
    "build_code.decode",
    "build_code.encode",
];

/// Every CLI endpoint, including `.rules` and `static_rules`, in the order of `--list`.
pub const ALL_ENDPOINTS: &[&str] = &[
    "shop.start",
    "shop.apply",
    "shop.prices",
    "shop.chances",
    "shop.search",
    "shop.plan",
    "shop.fill_packs",
    "shop.rules",
    "loot.open",
    "loot.open_next",
    "loot.chances",
    "loot.batch",
    "loot.rules",
    "health.table",
    "health.rules",
    "progression.start",
    "progression.apply",
    "encounters.options",
    "encounters.draw",
    "encounters.choose",
    "encounters.choose_blessing",
    "encounters.rules",
    "fight.run",
    "fight.batch",
    "fight.support",
    "fight.rules",
    "placement.score",
    "placement.compare",
    "placement.finish",
    "placement.oak_score",
    "placement.oak_compare",
    "placement.oak_finish",
    "placement.rules",
    "build_code.decode",
    "build_code.encode",
    "build_code.rules",
    "static_rules",
];

/// Whether `endpoint` expects a JSON request body.
pub fn needs_request(endpoint: &str) -> bool {
    endpoint != "static_rules" && !endpoint.ends_with(".rules")
}

/// Supplies API modules either eagerly (e.g. WASM) or lazily on demand (e.g. CLI).
pub trait ModuleProvider {
    fn shop<R>(&self, f: impl FnOnce(&Shop) -> Result<R, ApiError>) -> Result<R, ApiError>;
    fn loot<R>(&self, f: impl FnOnce(&Loot) -> Result<R, ApiError>) -> Result<R, ApiError>;
    fn encounters<R>(
        &self,
        f: impl FnOnce(&Encounters) -> Result<R, ApiError>,
    ) -> Result<R, ApiError>;
    fn fight<R>(&self, f: impl FnOnce(&Fight) -> Result<R, ApiError>) -> Result<R, ApiError>;
    fn placer<R>(&self, f: impl FnOnce(&Placer) -> Result<R, ApiError>) -> Result<R, ApiError>;
    fn build_code<R>(
        &self,
        f: impl FnOnce(&BuildCode) -> Result<R, ApiError>,
    ) -> Result<R, ApiError>;
    fn catalog<R>(&self, f: impl FnOnce(&Catalog) -> Result<R, ApiError>) -> Result<R, ApiError>;
}

/// Dispatches a request-taking entry point, returning `None` if `entry` is not a known request
/// entry point.
pub fn try_call_request(
    provider: &impl ModuleProvider,
    entry: &str,
    request: &str,
) -> Option<Result<String, String>> {
    let result = match entry {
        "shop.start" => call(request, |r| provider.shop(|m| m.start(r))),
        "shop.apply" => call(request, |r| provider.shop(|m| m.apply(r))),
        "shop.prices" => call(request, |r| provider.shop(|m| m.prices(r))),
        "shop.chances" => call(request, |r| provider.shop(|m| m.chances(r))),
        "shop.search" => call(request, |r| provider.shop(|m| m.search(r))),
        "shop.plan" => call(request, Shop::plan),
        "shop.fill_packs" => call(request, |r| provider.shop(|m| m.fill_packs(r))),
        "loot.open" => call(request, |r| provider.loot(|m| m.open(r))),
        "loot.open_next" => call(request, |r| provider.loot(|m| m.open_next(r))),
        "loot.chances" => call(request, |r| provider.loot(|m| m.chances(r))),
        "loot.batch" => call(request, |r| provider.loot(|m| m.batch(r))),
        "health.table" => call(request, health::table),
        "progression.start" => call(request, progression::start),
        "progression.apply" => call(request, progression::apply),
        "encounters.options" => call(request, |r| provider.encounters(|m| m.options(r))),
        "encounters.draw" => call(request, |r| provider.encounters(|m| m.draw(r))),
        "encounters.choose" => call(request, |r| provider.encounters(|m| m.choose(r))),
        "encounters.choose_blessing" => {
            call(request, |r| provider.encounters(|m| m.choose_blessing(r)))
        }
        "fight.run" => call(request, |r| provider.fight(|m| m.run(r))),
        "fight.batch" => call(request, |r| provider.fight(|m| m.batch(r))),
        "fight.support" => call(request, |r| provider.fight(|m| m.support(r))),
        "placement.score" => call(request, |r| provider.placer(|m| m.score(r))),
        "placement.compare" => call(request, |r| provider.placer(|m| m.compare(r))),
        "placement.finish" => call(request, |r| provider.placer(|m| m.finish(r))),
        "placement.oak_score" => call(request, |r| provider.placer(|m| m.oak_score(r))),
        "placement.oak_compare" => call(request, |r| provider.placer(|m| m.oak_compare(r))),
        "placement.oak_finish" => call(request, |r| provider.placer(|m| m.oak_finish(r))),
        "build_code.decode" => call(request, |r| provider.build_code(|m| m.decode(r))),
        "build_code.encode" => call(request, |r| provider.build_code(|m| m.encode(r))),
        _ => return None,
    };
    Some(result)
}

/// Dispatches a `.rules` or `static_rules` entry point, returning `None` if `entry` is not a
/// rules endpoint.
pub fn try_call_rules(
    provider: &impl ModuleProvider,
    entry: &str,
) -> Option<Result<String, String>> {
    let result = match entry {
        "shop.rules" => Ok(to_json(&Shop::rules())),
        "loot.rules" => Ok(to_json(&Loot::rules())),
        "health.rules" => Ok(to_json(&health::rules())),
        "encounters.rules" => Ok(to_json(&Encounters::rules())),
        "fight.rules" => Ok(to_json(&Fight::rules())),
        "placement.rules" => Ok(to_json(&Placer::rules())),
        "build_code.rules" => Ok(to_json(&BuildCode::rules())),
        "static_rules" => provider
            .catalog(static_rules)
            .map(|rules| to_json(&rules))
            .map_err(|err| to_json(&err)),
        _ => return None,
    };
    Some(result)
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("results have text keys and are valid JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_endpoints_match_all_endpoints_request_subset() {
        let request_subset: Vec<&str> = ALL_ENDPOINTS
            .iter()
            .copied()
            .filter(|endpoint| needs_request(endpoint))
            .collect();
        assert_eq!(request_subset, REQUEST_ENDPOINTS);
    }
}
