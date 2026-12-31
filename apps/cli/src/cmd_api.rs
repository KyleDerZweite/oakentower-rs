//! Runs any endpoint of the JSON API, with the same names as in the WASM package.

use std::path::Path;
use std::process::ExitCode;

use clap::Args;
use oakentower_api::build_code::BuildCode;
use oakentower_api::encounters::Encounters;
use oakentower_api::fight::Fight;
use oakentower_api::loot::Loot;
use oakentower_api::placement::Placer;
use oakentower_api::run::Run;
use oakentower_api::shop::Shop;
use oakentower_api::static_rules::static_rules;
use oakentower_api::{ApiError, Catalog, ErrorCode, call, health, progression};
use serde::Serialize;

use crate::{catalog, io};

/// Every endpoint, in the order of `--list`. [`dispatch`] has an arm for each.
const ENDPOINTS: &[&str] = &[
    "shop.start",
    "shop.apply",
    "shop.prices",
    "shop.chances",
    "shop.search",
    "shop.plan",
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
    "run.start",
    "run.legal_actions",
    "run.apply",
    "run.tower",
    "run.to_shop",
    "run.from_shop",
    "run.return_shop",
    "run.rules",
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

#[derive(Debug, Args)]
pub struct ApiArgs {
    /// Name of the endpoint, for example shop.start or fight.run
    pub endpoint: Option<String>,
    /// Request as JSON, a file or - for stdin. Stdin if left out. static_rules and the rules of
    /// a module need none
    #[arg(long, value_name = "DATA|FILE|-")]
    pub json: Option<String>,
    /// List the endpoints and exit
    #[arg(long)]
    pub list: bool,
}

/// Prints the result to stdout, or an [`ApiError`] as JSON to stderr.
pub fn run_api(args: &ApiArgs, data_dir: Option<&Path>, print_help: impl FnOnce()) -> ExitCode {
    if args.list {
        for endpoint in ENDPOINTS {
            println!("{endpoint}");
        }
        return ExitCode::SUCCESS;
    }
    let Some(endpoint) = args.endpoint.as_deref() else {
        print_help();
        return ExitCode::SUCCESS;
    };
    match respond(endpoint, args.json.as_deref(), data_dir) {
        Ok(result) => {
            println!("{result}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

/// Checks the name first, so that a typo does not wait for stdin.
fn respond(endpoint: &str, json: Option<&str>, data_dir: Option<&Path>) -> Result<String, String> {
    if !ENDPOINTS.contains(&endpoint) {
        return Err(unknown_endpoint(endpoint));
    }
    let request = if needs_request(endpoint) {
        io::read_json_input(json.unwrap_or("-"))
            .map_err(|message| to_json(&api_error(ErrorCode::InvalidInput, message)))?
    } else {
        String::new()
    };
    dispatch(endpoint, &request, data_dir)
}

fn needs_request(endpoint: &str) -> bool {
    endpoint != "static_rules" && !endpoint.ends_with(".rules")
}

/// Each arm builds only the module it needs, after the request was read.
fn dispatch(endpoint: &str, request: &str, data_dir: Option<&Path>) -> Result<String, String> {
    let dir = data_dir;
    match endpoint {
        "shop.start" => call(request, |r| load(dir, Shop::new)?.start(r)),
        "shop.apply" => call(request, |r| load(dir, Shop::new)?.apply(r)),
        "shop.prices" => call(request, |r| load(dir, Shop::new)?.prices(r)),
        "shop.chances" => call(request, |r| load(dir, Shop::new)?.chances(r)),
        "shop.search" => call(request, |r| load(dir, Shop::new)?.search(r)),
        "shop.plan" => call(request, Shop::plan),
        "shop.rules" => Ok(to_json(&Shop::rules())),
        "loot.open" => call(request, |r| load(dir, Loot::new)?.open(r)),
        "loot.open_next" => call(request, |r| load(dir, Loot::new)?.open_next(r)),
        "loot.chances" => call(request, |r| load(dir, Loot::new)?.chances(r)),
        "loot.batch" => call(request, |r| load(dir, Loot::new)?.batch(r)),
        "loot.rules" => Ok(to_json(&Loot::rules())),
        "health.table" => call(request, health::table),
        "health.rules" => Ok(to_json(&health::rules())),
        "progression.start" => call(request, progression::start),
        "progression.apply" => call(request, progression::apply),
        "encounters.options" => call(request, |r| load(dir, Encounters::new)?.options(r)),
        "encounters.draw" => call(request, |r| load(dir, Encounters::new)?.draw(r)),
        "encounters.choose" => call(request, |r| load(dir, Encounters::new)?.choose(r)),
        "encounters.choose_blessing" => {
            call(request, |r| load(dir, Encounters::new)?.choose_blessing(r))
        }
        "encounters.rules" => Ok(to_json(&Encounters::rules())),
        "run.start" => call(request, |r| load(dir, Run::new)?.start(r)),
        "run.legal_actions" => call(request, |r| load(dir, Run::new)?.legal_actions(r)),
        "run.apply" => call(request, |r| load(dir, Run::new)?.apply(r)),
        "run.tower" => call(request, |r| load(dir, Run::new)?.tower(r)),
        "run.to_shop" => call(request, |r| load(dir, Run::new)?.to_shop(r)),
        "run.from_shop" => call(request, |r| load(dir, Run::new)?.from_shop(r)),
        "run.return_shop" => call(request, |r| load(dir, Run::new)?.return_shop(r)),
        "run.rules" => Ok(to_json(&Run::rules())),
        "fight.run" => call(request, |r| load(dir, Fight::new)?.run(r)),
        "fight.batch" => call(request, |r| load(dir, Fight::new)?.batch(r)),
        "fight.support" => call(request, |r| load(dir, Fight::new)?.support(r)),
        "fight.rules" => Ok(to_json(&Fight::rules())),
        "placement.score" => call(request, |r| load(dir, Placer::new)?.score(r)),
        "placement.compare" => call(request, |r| load(dir, Placer::new)?.compare(r)),
        "placement.finish" => call(request, |r| load(dir, Placer::new)?.finish(r)),
        "placement.oak_score" => call(request, |r| load(dir, Placer::new)?.oak_score(r)),
        "placement.oak_compare" => call(request, |r| load(dir, Placer::new)?.oak_compare(r)),
        "placement.oak_finish" => call(request, |r| load(dir, Placer::new)?.oak_finish(r)),
        "placement.rules" => Ok(to_json(&Placer::rules())),
        "build_code.decode" => call(request, |r| load(dir, BuildCode::new)?.decode(r)),
        "build_code.encode" => call(request, |r| load(dir, BuildCode::new)?.encode(r)),
        "build_code.rules" => Ok(to_json(&BuildCode::rules())),
        "static_rules" => load(dir, static_rules)
            .map(|rules| to_json(&rules))
            .map_err(|err| to_json(&err)),
        _ => Err(unknown_endpoint(endpoint)),
    }
}

/// Loads the catalog and builds a value from it.
fn load<T>(
    data_dir: Option<&Path>,
    build: impl FnOnce(&Catalog) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let catalog = catalog::load_catalog(data_dir)
        .map_err(|message| api_error(ErrorCode::InvalidCatalog, message))?;
    build(&catalog)
}

fn unknown_endpoint(endpoint: &str) -> String {
    let message = format!("unknown endpoint '{endpoint}'");
    to_json(&api_error(ErrorCode::InvalidInput, message))
}

fn api_error(code: ErrorCode, message: String) -> ApiError {
    ApiError { code, message }
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("results have text keys and are valid JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(result: Result<String, String>) -> ApiError {
        serde_json::from_str(&result.unwrap_err()).unwrap()
    }

    #[test]
    fn every_listed_endpoint_exists() {
        for endpoint in ENDPOINTS {
            let result = dispatch(endpoint, "", None);
            if needs_request(endpoint) {
                let message = error(result).message;
                assert!(!message.contains("unknown endpoint"), "{endpoint}");
            } else {
                assert!(result.is_ok(), "{endpoint}");
            }
        }
    }

    #[test]
    fn the_endpoints_are_those_of_the_wasm_package() {
        let source = include_str!("../../../crates/wasm/src/lib.rs");
        let wasm: Vec<&str> = source
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"')?.split_once("\" => call("))
            .map(|(endpoint, _)| endpoint)
            .collect();
        let ours: Vec<&str> = ENDPOINTS
            .iter()
            .copied()
            .filter(|endpoint| needs_request(endpoint))
            .collect();
        assert_eq!(ours, wasm);
    }

    #[test]
    fn errors_are_api_errors() {
        let unknown = error(respond("shop.nothing", None, None));
        assert_eq!(unknown.code, ErrorCode::InvalidInput);
        assert_eq!(unknown.message, "unknown endpoint 'shop.nothing'");

        let missing_file = error(respond("shop.plan", Some("/nonexistent.json"), None));
        assert_eq!(missing_file.code, ErrorCode::InvalidInput);

        let bad_dir = Some(Path::new("/nonexistent/catalog"));
        let no_catalog = error(respond("static_rules", None, bad_dir));
        assert_eq!(no_catalog.code, ErrorCode::InvalidCatalog);
        assert!(respond("fight.rules", None, bad_dir).is_ok());
    }
}
