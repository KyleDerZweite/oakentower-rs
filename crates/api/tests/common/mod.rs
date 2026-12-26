//! Modules built from a catalog bundle, like a consumer without a filesystem does it.
#![allow(dead_code, reason = "every test binary uses another part")]

use oakentower_api::build_code::BuildCode;
use oakentower_api::encounters::Encounters;
use oakentower_api::fight::Fight;
use oakentower_api::loot::Loot;
use oakentower_api::placement::Placer;
use oakentower_api::run::Run;
use oakentower_api::shop::{Shop, ShopStep};
use oakentower_api::{ApiError, Catalog, ErrorCode, Request, call, game_version};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

pub static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let bundle = Catalog::load_default().expect("load catalog").to_bundle();
    Catalog::from_bundle(&bundle).expect("load bundle")
});
pub static SHOP: LazyLock<Shop> = LazyLock::new(|| Shop::new(&CATALOG).expect("shop"));
pub static LOOT: LazyLock<Loot> = LazyLock::new(|| Loot::new(&CATALOG).expect("loot"));
pub static FIGHT: LazyLock<Fight> = LazyLock::new(|| Fight::new(&CATALOG).expect("fight"));
pub static PLACER: LazyLock<Placer> = LazyLock::new(|| Placer::new(&CATALOG).expect("placer"));

pub static BUILD_CODE: LazyLock<BuildCode> =
    LazyLock::new(|| BuildCode::new(&CATALOG).expect("build code"));
pub static RUN: LazyLock<Run> = LazyLock::new(|| Run::new(&CATALOG).expect("run"));
pub static ENCOUNTERS: LazyLock<Encounters> =
    LazyLock::new(|| Encounters::new(&CATALOG).expect("encounters"));

/// Runs an entry point on JSON.
pub fn run<R: Request, T: Serialize>(
    request: &Value,
    entry: impl FnOnce(&R) -> Result<T, ApiError>,
) -> Result<Value, ErrorCode> {
    match call(&request.to_string(), entry) {
        Ok(result) => Ok(serde_json::from_str(&result).expect("valid result")),
        Err(err) => {
            let err: ApiError = serde_json::from_str(&err).expect("valid error");
            assert!(!err.message.is_empty());
            Err(err.code)
        }
    }
}

pub fn start(request: &Value) -> Result<Value, ErrorCode> {
    run(request, |r| SHOP.start(r))
}

pub fn apply(saved: &Value, action: Value) -> Result<Value, ErrorCode> {
    run(&json!({"saved": saved, "action": action}), |r| {
        SHOP.apply(r)
    })
}

pub fn typed<R: Request>(request: Value) -> R {
    oakentower_api::parse(&request.to_string()).expect("valid request")
}

pub fn offers(step: &ShopStep) -> &[oakentower_api::shop::Offer] {
    &step.saved.state.shop.offers
}

/// Largest distance between an observed share and its chance that is not suspicious.
pub fn tolerance(chance: f64, samples: u32) -> f64 {
    let samples = f64::from(samples);
    5.0 * (chance * (1.0 - chance) / samples).sqrt() + 5.0 / samples
}

pub fn version() -> &'static str {
    game_version()
}
