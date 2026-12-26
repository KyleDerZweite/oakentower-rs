//! Field access with error messages for catalog records.

use crate::loader::Catalog;
use oakentower_model::{ProductKind, ProductRef};
use serde_json::Value;

pub(crate) fn text(record: &Value, field: &str) -> Result<String, String> {
    record[field]
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| format!("missing text '{field}'"))
}

pub(crate) fn array<'a>(record: &'a Value, field: &str) -> Result<&'a [Value], String> {
    record[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("missing list '{field}'"))
}

pub(crate) fn strings(record: &Value, field: &str) -> Result<Vec<String>, String> {
    array(record, field)?
        .iter()
        .map(|entry| entry.as_str().map(ToOwned::to_owned))
        .collect::<Option<_>>()
        .ok_or_else(|| format!("'{field}' must hold only text"))
}

pub(crate) fn count(record: &Value, field: &str) -> Result<u32, String> {
    record[field]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("missing whole number '{field}'"))
}

pub(crate) fn amount(record: &Value, field: &str) -> Result<f64, String> {
    record[field]
        .as_f64()
        .filter(|n| *n >= 0.0)
        .ok_or_else(|| format!("missing amount '{field}'"))
}

/// A reference that is known to point to a record.
pub(crate) fn product(
    catalog: &Catalog,
    kind: ProductKind,
    id: &str,
) -> Result<ProductRef, String> {
    let product = ProductRef::new(kind, id);
    catalog
        .collection(kind.collection())
        .is_some_and(|records| records.contains_key(id))
        .then_some(product)
        .ok_or_else(|| format!("no record for '{}/{id}'", kind.collection()))
}
