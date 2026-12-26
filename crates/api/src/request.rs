use crate::{ApiError, ErrorCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Input of one entry point.
pub trait Request: DeserializeOwned {
    /// Checks the header of a saved state before the request is read in full.
    #[doc(hidden)]
    fn check_saved(_raw: &Value) -> Result<(), ApiError> {
        Ok(())
    }

    /// The same for a request that keeps saved states elsewhere.
    #[doc(hidden)]
    fn check_header(raw: &Value) -> Result<(), ApiError> {
        Self::check_saved(&raw["saved"])
    }
}

/// Reads a request from JSON.
pub fn parse<R: Request>(json: &str) -> Result<R, ApiError> {
    let invalid = |err: serde_json::Error| ApiError::new(ErrorCode::InvalidInput, err.to_string());
    let raw: Value = serde_json::from_str(json).map_err(invalid)?;
    R::check_header(&raw)?;
    // From the text, because errors then name the line and repeated fields are found.
    serde_json::from_str(json).map_err(invalid)
}

/// Runs one entry point on JSON text. An error is the JSON of an [`ApiError`].
pub fn call<R: Request, T: Serialize>(
    json: &str,
    entry: impl FnOnce(&R) -> Result<T, ApiError>,
) -> Result<String, String> {
    match parse(json).and_then(|request| entry(&request)) {
        Ok(result) => Ok(to_json(&result)),
        Err(err) => Err(to_json(&err)),
    }
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("results have text keys and are valid JSON")
}
