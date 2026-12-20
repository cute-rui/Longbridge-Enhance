//! Produce a coarse concentration summary without serializing source records.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

/// Local input. Callers must normalize asset identifiers and currency first.
/// Deliberately has no Debug or serialization implementation.
pub struct LocalPosition<'a> {
    pub asset_id: &'a str,
    pub market_value_minor: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SummaryError {
    MissingAsset,
    NegativeValue,
    NoExposure,
}

/// Group lots by asset and round the largest share down to a multiple of 10%.
/// Only the resulting integer is allowed into the JSON output.
pub fn concentration_json(positions: &[LocalPosition<'_>]) -> Result<String, SummaryError> {
    let mut assets = BTreeMap::new();
    let mut total = 0_u128;
    for position in positions {
        let key = position.asset_id.trim();
        if key.is_empty() {
            return Err(SummaryError::MissingAsset);
        }
        let amount = position.market_value_minor;
        let value = u128::try_from(amount).map_err(|_| SummaryError::NegativeValue)?;
        *assets.entry(key).or_insert(0_u128) += value;
        total += value;
    }
    if total == 0 {
        return Err(SummaryError::NoExposure);
    }

    let largest = assets.into_values().max().unwrap_or_default();
    let lower_pct = (largest * 10 / total) * 10;
    Ok(format!(r#"{{"largest_weight_floor_pct":{lower_pct}}}"#))
}
