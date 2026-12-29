//! `bundle` and `rules`: export the catalog or static rules as a single JSON file.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use oakentower_api::static_rules::static_rules;
use oakentower_catalog::Catalog;

use crate::catalog;

#[derive(Debug, Args)]
pub struct BundleArgs {
    /// JSON file to write
    pub out_path: PathBuf,
}

#[derive(Debug, Args)]
pub struct RulesArgs {
    /// JSON file to write
    pub out_path: PathBuf,
}

/// Writes the whole catalog as one JSON file for programs without a filesystem.
pub fn run_bundle(args: &BundleArgs, data_dir: Option<&Path>) -> ExitCode {
    write_json(&args.out_path, data_dir, |catalog| Ok(catalog.to_bundle()))
}

/// Writes the fixed numbers and rules as one JSON file, for a website that shows them.
pub fn run_rules(args: &RulesArgs, data_dir: Option<&Path>) -> ExitCode {
    write_json(&args.out_path, data_dir, |catalog| {
        let rules = static_rules(catalog).map_err(|err| err.to_string())?;
        let text = serde_json::to_string(&rules).map_err(|err| err.to_string())?;
        Ok(text + "\n")
    })
}

fn write_json(
    path: &Path,
    data_dir: Option<&Path>,
    text: impl FnOnce(&Catalog) -> Result<String, String>,
) -> ExitCode {
    let text = match catalog::load_catalog(data_dir).and_then(|catalog| text(&catalog)) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = std::fs::write(path, &text) {
        eprintln!("error: {}: {err}", path.display());
        return ExitCode::FAILURE;
    }
    println!("OK {} ({} bytes)", path.display(), text.len());
    ExitCode::SUCCESS
}
