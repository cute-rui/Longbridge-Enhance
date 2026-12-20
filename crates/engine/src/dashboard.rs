use crate::ledger::*;
use chrono::DateTime;
use serde_json::{json, Value};

pub fn date(at: i64) -> String {
    DateTime::from_timestamp(at, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Compare the portfolio after removing cash flows at the end of each interval.
/// Break the series rather than implying performance when deposits are unknown.
pub fn curves(history: &History) -> Option<(Vec<f64>, Vec<f64>)> {
    let first = history.snapshots.first()?;
    let benchmark = first.benchmark?;
    let mut base = 100.;
    let mut nav = vec![base];
    let mut index = vec![base];
    for pair in history.snapshots.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        if a.net <= 0 {
            return None;
        }
        let row = history.interval(a.at,b.at).ok()?;
        base *= 1. + row.investment as f64 / a.net as f64;
        if !base.is_finite() {
            return None;
        }
        nav.push(base);
        index.push(100. * b.benchmark? / benchmark);
    }
    Some((nav, index))
}

pub fn overview(history: &History, start: usize, end: usize) -> Option<Value> {
    let s = history.snapshots.get(start)?;
    let e = history.snapshots.get(end)?;
    if start > end {
        return None;
    }
    let report = history.interval(s.at, e.at).ok();
    let mut range = History {
        snapshots: history.snapshots[start..=end].to_vec(),
        ..Default::default()
    };
    range.book.clone_from(&history.book);
    range.missing_book_at.clone_from(&history.missing_book_at);
    let weights = if e.complete_marks && e.net > 0 {
        e.positions
            .iter()
            .filter_map(|p| p.value.map(|v|v.unsigned_abs() as f64 / e.net as f64))
            .reduce(f64::max)
    } else {
        None
    };
    let flows: Vec<_> = history
        .book
        .iter()
        .flatten()
        .filter(|v| v.at > s.at && v.at <= e.at)
        .collect();
    Some(json!({
        "snapshot":e,"report":report,"largest":weights,"curves":curves(&range),
        "flows":flows, "dates":history.snapshots.iter().map(|v|date(v.at)).collect::<Vec<_>>(),
        "visit":history.snapshots.iter().position(|v|Some(v.at)==history.last_visit),
        "close":history.snapshots.iter().position(|v|Some(v.at)==history.last_close),
        "start":start,"end":end
    }))
}
