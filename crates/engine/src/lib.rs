#![forbid(unsafe_code)]

pub mod behavior;
pub mod dashboard;
pub mod demo;
pub mod ledger;

pub mod gateway;
pub mod journal;
pub mod market;
pub mod options;
pub mod risk;
pub mod technical;

fn privacy_projection(frame: &ledger::Snapshot) -> serde_json::Value {
    let positions: Option<Vec<_>> = frame
        .positions
        .iter()
        .map(|p| {
            Some(privacy_engine::LocalPosition {
                asset_id: &p.symbol,
                market_value_minor: p.value?,
            })
        })
        .collect();
    positions
        .filter(|_| frame.complete_marks)
        .and_then(|p| privacy_engine::concentration_json(&p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({"coverage":"incomplete"}))
}
