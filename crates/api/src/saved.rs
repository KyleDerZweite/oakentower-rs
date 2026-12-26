use crate::{ApiError, ErrorCode, RandomState, game_version};
use oakentower_rng::Well512;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// State of a module that can be saved.
pub trait ModuleState {
    const MODULE: &'static str;
    /// Goes up with every change to the layout or the meaning of the state.
    const SCHEMA: u32;
}

/// A state with all it needs to go on later, on any machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saved<S> {
    pub module: String,
    pub schema: u32,
    pub game_version: String,
    pub random: RandomState,
    pub state: S,
}

impl<S: ModuleState> Saved<S> {
    pub(crate) fn new(random: &Well512, state: S) -> Self {
        Self {
            module: S::MODULE.to_owned(),
            schema: S::SCHEMA,
            game_version: game_version().to_owned(),
            random: RandomState::of(random),
            state,
        }
    }

    /// Checks where the state comes from and returns its random stream.
    pub(crate) fn stream(&self) -> Result<Well512, ApiError> {
        check_module::<S>(&self.module)?;
        check_schema::<S>(self.schema.into())?;
        check_game_version(&self.game_version)?;
        self.random.restore()
    }

    /// Checks the header alone. A state of another version can have fields that are unknown here,
    /// and the version is the more helpful error.
    pub(crate) fn check_header(raw: &Value) -> Result<(), ApiError> {
        if let Some(module) = raw["module"].as_str() {
            check_module::<S>(module)?;
        }
        if let Some(schema) = raw["schema"].as_u64() {
            check_schema::<S>(schema)?;
        }
        if let Some(version) = raw["game_version"].as_str() {
            check_game_version(version)?;
        }
        Ok(())
    }
}

fn check_module<S: ModuleState>(module: &str) -> Result<(), ApiError> {
    if module == S::MODULE {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::WrongModule,
        format!("expected a state of '{}', got '{module}'", S::MODULE),
    ))
}

fn check_schema<S: ModuleState>(schema: u64) -> Result<(), ApiError> {
    if schema == u64::from(S::SCHEMA) {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::UnsupportedSchema,
        format!("expected schema {}, got {schema}", S::SCHEMA),
    ))
}

fn check_game_version(version: &str) -> Result<(), ApiError> {
    let expected = game_version();
    if version == expected {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::UnsupportedGameVersion,
        format!("expected game version {expected}, got {version}"),
    ))
}
