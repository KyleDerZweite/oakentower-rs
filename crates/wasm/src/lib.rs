//! JavaScript bindings of [`oakentower_api`].
//!
//! One class takes the catalog bundle once and then runs every entry point on JSON text. The
//! guide is `docs/internals/14_wasm.md`.

use oakentower_api::build_code::BuildCode;
use oakentower_api::encounters::Encounters;
use oakentower_api::fight::Fight;
use oakentower_api::loot::Loot;
use oakentower_api::placement::Placer;
use oakentower_api::run::Run;
use oakentower_api::shop::Shop;
use oakentower_api::static_rules::static_rules;
use oakentower_api::{ApiError, Catalog, ErrorCode, call, health, progression};
use wasm_bindgen::prelude::wasm_bindgen;

/// All modules of the API with their catalog.
#[wasm_bindgen]
pub struct Simulator {
    catalog: Catalog,
    shop: Shop,
    loot: Loot,
    encounters: Encounters,
    run: Run,
    fight: Fight,
    placement: Placer,
    build_code: BuildCode,
}

/// Errors are the JSON of an [`ApiError`], which JavaScript gets as a thrown string.
#[wasm_bindgen]
impl Simulator {
    /// Takes the text of a catalog bundle, which `oaken-rs bundle` writes.
    #[wasm_bindgen(constructor)]
    pub fn new(bundle: &str) -> Result<Simulator, String> {
        Self::from_bundle(bundle).map_err(|err| to_json(&err))
    }

    /// Runs an entry point such as `shop.start` on the JSON of its request.
    pub fn call(&self, entry: &str, request: &str) -> Result<String, String> {
        match entry {
            "shop.start" => call(request, |r| self.shop.start(r)),
            "shop.apply" => call(request, |r| self.shop.apply(r)),
            "shop.prices" => call(request, |r| self.shop.prices(r)),
            "shop.chances" => call(request, |r| self.shop.chances(r)),
            "shop.search" => call(request, |r| self.shop.search(r)),
            "shop.plan" => call(request, Shop::plan),
            "loot.open" => call(request, |r| self.loot.open(r)),
            "loot.open_next" => call(request, |r| self.loot.open_next(r)),
            "loot.chances" => call(request, |r| self.loot.chances(r)),
            "loot.batch" => call(request, |r| self.loot.batch(r)),
            "health.table" => call(request, health::table),
            "progression.start" => call(request, progression::start),
            "progression.apply" => call(request, progression::apply),
            "encounters.options" => call(request, |r| self.encounters.options(r)),
            "encounters.draw" => call(request, |r| self.encounters.draw(r)),
            "encounters.choose" => call(request, |r| self.encounters.choose(r)),
            "encounters.choose_blessing" => call(request, |r| self.encounters.choose_blessing(r)),
            "run.start" => call(request, |r| self.run.start(r)),
            "run.legal_actions" => call(request, |r| self.run.legal_actions(r)),
            "run.apply" => call(request, |r| self.run.apply(r)),
            "run.tower" => call(request, |r| self.run.tower(r)),
            "run.to_shop" => call(request, |r| self.run.to_shop(r)),
            "run.from_shop" => call(request, |r| self.run.from_shop(r)),
            "run.return_shop" => call(request, |r| self.run.return_shop(r)),
            "fight.run" => call(request, |r| self.fight.run(r)),
            "fight.batch" => call(request, |r| self.fight.batch(r)),
            "fight.support" => call(request, |r| self.fight.support(r)),
            "placement.score" => call(request, |r| self.placement.score(r)),
            "placement.compare" => call(request, |r| self.placement.compare(r)),
            "placement.finish" => call(request, |r| self.placement.finish(r)),
            "placement.oak_score" => call(request, |r| self.placement.oak_score(r)),
            "placement.oak_compare" => call(request, |r| self.placement.oak_compare(r)),
            "placement.oak_finish" => call(request, |r| self.placement.oak_finish(r)),
            "build_code.decode" => call(request, |r| self.build_code.decode(r)),
            "build_code.encode" => call(request, |r| self.build_code.encode(r)),
            _ => Err(to_json(&ApiError {
                code: ErrorCode::InvalidInput,
                message: format!("unknown entry point '{entry}'"),
            })),
        }
    }

    /// Everything that needs no input, including the rules of every module.
    #[wasm_bindgen(js_name = staticRules)]
    pub fn static_rules(&self) -> Result<String, String> {
        match static_rules(&self.catalog) {
            Ok(rules) => Ok(to_json(&rules)),
            Err(err) => Err(to_json(&err)),
        }
    }
}

impl Simulator {
    fn from_bundle(bundle: &str) -> Result<Self, ApiError> {
        let catalog = Catalog::from_bundle(bundle)?;
        Ok(Self {
            shop: Shop::new(&catalog)?,
            loot: Loot::new(&catalog)?,
            encounters: Encounters::new(&catalog)?,
            run: Run::new(&catalog)?,
            fight: Fight::new(&catalog)?,
            placement: Placer::new(&catalog)?,
            build_code: BuildCode::new(&catalog)?,
            catalog,
        })
    }
}

/// Game version of the simulators. The bundle must have the same one.
#[wasm_bindgen(js_name = gameVersion)]
pub fn game_version() -> String {
    oakentower_api::game_version().to_owned()
}

/// Decode a binary `.otrr` run record into its JSON representation.
#[wasm_bindgen(js_name = decodeOtrr)]
pub fn decode_otrr(bytes: &[u8]) -> Result<String, String> {
    use oakentower_records::{RunRecord, decode};
    let record: RunRecord = decode(bytes).map_err(record_error)?;
    serde_json::to_string(&record).map_err(|err| err.to_string())
}

/// Decode a binary `.otfr` fight record into its JSON representation.
#[wasm_bindgen(js_name = decodeOtfr)]
pub fn decode_otfr(bytes: &[u8]) -> Result<String, String> {
    use oakentower_records::{FightRecord, decode};
    let record: FightRecord = decode(bytes).map_err(record_error)?;
    serde_json::to_string(&record).map_err(|err| err.to_string())
}

/// Decode and validate an `.otrr` run record, returning `{ valid, issues }`.
#[wasm_bindgen(js_name = validateOtrr)]
pub fn validate_otrr(bytes: &[u8]) -> Result<String, String> {
    use oakentower_records::{RunRecord, decode, validate_run};
    let record: RunRecord = decode(bytes).map_err(record_error)?;
    let issues = validate_run(&record).err().unwrap_or_default();
    validation_json(issues)
}

/// Decode and validate an `.otfr` fight record, returning `{ valid, issues }`.
#[wasm_bindgen(js_name = validateOtfr)]
pub fn validate_otfr(bytes: &[u8]) -> Result<String, String> {
    use oakentower_records::{FightRecord, decode, validate_fight};
    let record: FightRecord = decode(bytes).map_err(record_error)?;
    let issues = validate_fight(&record).err().unwrap_or_default();
    validation_json(issues)
}

fn validation_json(issues: Vec<oakentower_records::Issue>) -> Result<String, String> {
    serde_json::to_string(&serde_json::json!({
        "valid": issues.is_empty(),
        "issues": issues,
    }))
    .map_err(|err| err.to_string())
}

fn record_error(err: oakentower_records::WireError) -> String {
    match err.recovery_hint() {
        Some(hint) => format!("{err}\nhint: {hint}"),
        None => err.to_string(),
    }
}

fn to_json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("results have text keys and are valid JSON")
}
