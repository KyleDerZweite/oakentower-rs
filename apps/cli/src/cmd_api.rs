//! Runs any endpoint of the JSON API, with the same names as in the WASM package.

use std::path::Path;
use std::process::ExitCode;

use clap::Args;
use oakentower_api::build_code::BuildCode;
use oakentower_api::dispatch::{
    ALL_ENDPOINTS, ModuleProvider, needs_request, try_call_request, try_call_rules,
};
use oakentower_api::encounters::Encounters;
use oakentower_api::fight::Fight;
use oakentower_api::loot::Loot;
use oakentower_api::placement::Placer;
use oakentower_api::shop::Shop;
use oakentower_api::{ApiError, Catalog, ErrorCode};
use serde::Serialize;

use crate::{catalog, io};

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
        for endpoint in ALL_ENDPOINTS {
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
    if !ALL_ENDPOINTS.contains(&endpoint) {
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

/// Builds only the module each endpoint needs, after the request was read.
fn dispatch(endpoint: &str, request: &str, data_dir: Option<&Path>) -> Result<String, String> {
    let modules = LazyModules(data_dir);
    try_call_request(&modules, endpoint, request)
        .or_else(|| try_call_rules(&modules, endpoint))
        .unwrap_or_else(|| Err(unknown_endpoint(endpoint)))
}

struct LazyModules<'a>(Option<&'a Path>);

impl LazyModules<'_> {
    fn load<T>(&self, build: impl FnOnce(&Catalog) -> Result<T, ApiError>) -> Result<T, ApiError> {
        let catalog = catalog::load_catalog(self.0)
            .map_err(|message| api_error(ErrorCode::InvalidCatalog, message))?;
        build(&catalog)
    }
}

impl ModuleProvider for LazyModules<'_> {
    fn shop<R>(&self, f: impl FnOnce(&Shop) -> Result<R, ApiError>) -> Result<R, ApiError> {
        let module = self.load(Shop::new)?;
        f(&module)
    }

    fn loot<R>(&self, f: impl FnOnce(&Loot) -> Result<R, ApiError>) -> Result<R, ApiError> {
        let module = self.load(Loot::new)?;
        f(&module)
    }

    fn encounters<R>(
        &self,
        f: impl FnOnce(&Encounters) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        let module = self.load(Encounters::new)?;
        f(&module)
    }

    fn fight<R>(&self, f: impl FnOnce(&Fight) -> Result<R, ApiError>) -> Result<R, ApiError> {
        let module = self.load(Fight::new)?;
        f(&module)
    }

    fn placer<R>(&self, f: impl FnOnce(&Placer) -> Result<R, ApiError>) -> Result<R, ApiError> {
        let module = self.load(Placer::new)?;
        f(&module)
    }

    fn build_code<R>(
        &self,
        f: impl FnOnce(&BuildCode) -> Result<R, ApiError>,
    ) -> Result<R, ApiError> {
        let module = self.load(BuildCode::new)?;
        f(&module)
    }

    fn catalog<R>(&self, f: impl FnOnce(&Catalog) -> Result<R, ApiError>) -> Result<R, ApiError> {
        self.load(f)
    }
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
    use oakentower_api::dispatch::REQUEST_ENDPOINTS;

    use super::*;

    fn error(result: Result<String, String>) -> ApiError {
        serde_json::from_str(&result.unwrap_err()).unwrap()
    }

    #[test]
    fn every_listed_endpoint_exists() {
        for endpoint in ALL_ENDPOINTS {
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
    fn the_endpoints_match_the_shared_request_endpoints() {
        let ours: Vec<&str> = ALL_ENDPOINTS
            .iter()
            .copied()
            .filter(|endpoint| needs_request(endpoint))
            .collect();
        assert_eq!(ours, REQUEST_ENDPOINTS);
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
