use privacy_engine::{concentration_json, LocalPosition, SummaryError};

fn lot(asset_id: &str, market_value_minor: i64) -> LocalPosition<'_> {
    LocalPosition {
        asset_id,
        market_value_minor,
    }
}

#[test]
fn only_the_coarse_percentage_leaves_the_boundary() {
    let positions = [lot("DEMO-ALPHA", 592_137), lot("DEMO-BETA", 407_863)];
    let result = concentration_json(&positions).unwrap();
    assert_eq!(result, r#"{"largest_weight_floor_pct":50}"#);
    let renamed = [lot("OTHER", 40), lot("NAME\"\n", 59)];
    assert_eq!(concentration_json(&renamed).unwrap(), result);
}

#[test]
fn aggregates_lots_before_rounding() {
    let input = [lot("A", 35), lot("B", 30), lot(" A ", 35)];
    let result = concentration_json(&input).unwrap();
    assert_eq!(result, r#"{"largest_weight_floor_pct":70}"#);
}

#[test]
fn handles_full_weight_and_totals_beyond_i64() {
    let input = [lot("A", i64::MAX), lot("A", i64::MAX)];
    let result = concentration_json(&input).unwrap();
    assert_eq!(result, r#"{"largest_weight_floor_pct":100}"#);
}

#[test]
fn rejects_incomplete_or_unsupported_inputs() {
    use SummaryError::*;
    assert_eq!(concentration_json(&[]), Err(NoExposure));
    assert_eq!(concentration_json(&[lot("A", 0)]), Err(NoExposure));
    assert_eq!(concentration_json(&[lot(" ", 1)]), Err(MissingAsset));
    let input = [lot("A", 10), lot("B", -1)];
    assert_eq!(concentration_json(&input), Err(NegativeValue));
}
