//! JavaScript bindings of [`oakentower_api`].
//!
//! One class takes the catalog bundle once and then runs every entry point on JSON text. The
//! guide is `docs/internals/14_wasm.md`.

use oakentower_api::build_code::BuildCode;
use oakentower_api::dispatch::{ModuleProvider, try_call_request};
use oakentower_api::encounters::Encounters;
use oakentower_api::fight::Fight;
use oakentower_api::loot::Loot;
use oakentower_api::placement::Placer;
use oakentower_api::shop::Shop;
use oakentower_api::static_rules::static_rules;
use oakentower_api::{ApiError, Catalog, ErrorCode};
use wasm_bindgen::prelude::wasm_bindgen;

/// All modules of the API with their catalog.
#[wasm_bindgen]
pub struct Simulator {
    catalog: Catalog,
    shop: Shop,
    loot: Loot,
    encounters: Encounters,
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
        try_call_request(self, entry, request).unwrap_or_else(|| {
            Err(to_json(&ApiError {
                code: ErrorCode::InvalidInput,
                message: format!("unknown entry point '{entry}'"),
            }))
        })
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

impl ModuleProvider for Simulator {
    fn shop<R>(&self, f: impl FnOnce(&Shop) -> Result<R, ApiError>) -> Result<R, ApiError> {
        f(&self.shop)
    }

    fn loot<R>(&self, f: impl FnOnce(&Loot) -> Result<R, ApiError>) -> Result<R, ApiError> {
        f(&self.loot)
    }

    fn encounters<R>(
        &self,
        f: impl FnOnce(&Encounters) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        f(&self.encounters)
    }

    fn fight<R>(&self, f: impl FnOnce(&Fight) -> Result<R, ApiError>) -> Result<R, ApiError> {
        f(&self.fight)
    }

    fn placer<R>(&self, f: impl FnOnce(&Placer) -> Result<R, ApiError>) -> Result<R, ApiError> {
        f(&self.placement)
    }

    fn build_code<R>(
        &self,
        f: impl FnOnce(&BuildCode) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        f(&self.build_code)
    }

    fn catalog<R>(&self, f: impl FnOnce(&Catalog) -> Result<R, ApiError>) -> Result<R, ApiError> {
        f(&self.catalog)
    }
}

impl Simulator {
    fn from_bundle(bundle: &str) -> Result<Self, ApiError> {
        let catalog = Catalog::from_bundle(bundle)?;
        Ok(Self {
            shop: Shop::new(&catalog)?,
            loot: Loot::new(&catalog)?,
            encounters: Encounters::new(&catalog)?,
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
