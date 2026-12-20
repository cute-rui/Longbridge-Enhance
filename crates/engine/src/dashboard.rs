use crate::{ledger::*, risk};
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
    chart(history, &history.snapshots)
}

fn chart(history: &History, frames: &[Snapshot]) -> Option<(Vec<f64>, Vec<f64>)> {
    let nav = nav(history, frames)?;
    let benchmark = frames.first()?.benchmark?;
    let index = frames
        .iter()
        .map(|s| s.benchmark.map(|v| 100. * v / benchmark))
        .collect::<Option<Vec<_>>>()?;
    Some((nav, index))
}

fn nav(history: &History, frames: &[Snapshot]) -> Option<Vec<f64>> {
    let first = frames.first()?;
    let last = frames.last()?;
    if frames.len() < 2
        || history
            .missing_book_at
            .iter()
            .any(|v| *v > first.at && *v <= last.at)
    {
        return None;
    }
    let mut deposits: Vec<_> = history
        .book
        .as_ref()?
        .iter()
        .filter(|f| matches!(f.movement, Movement::Principal) && f.at > first.at && f.at <= last.at)
        .collect();
    deposits.sort_by_key(|f| f.at);
    let mut flows = deposits.into_iter().peekable();

    let mut base = 100.;
    let mut nav = vec![base];

    for pair in frames.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        if a.net <= 0 {
            return None;
        }
        let mut net = i128::from(b.net);
        while let Some(f) = flows.next_if(|f| f.at <= b.at) {
            net -= i128::from(f.amount);
        }
        base *= net as f64 / a.net as f64;
        if !base.is_finite() {
            return None;
        }
        nav.push(base);
    }
    Some(nav)
}

pub fn overview(history: &History, start: usize, end: usize) -> Option<Value> {
    let s = history.snapshots.get(start)?;
    let e = history.snapshots.get(end)?;
    if start > end {
        return None;
    }
    let report = history.interval(s.at, e.at).ok();
    let range = &history.snapshots[start..=end];
    let weights = if e.complete_marks && e.net > 0 {
        e.positions
            .iter()
            .filter_map(|p| p.value.map(|v| v.unsigned_abs() as f64 / e.net as f64))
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
    let portfolio = nav(history, range);
    let stats = portfolio.as_ref().and_then(|values| {
        let mut closing = Vec::new();
        let mut market = Vec::new();
        for (n, v) in range.iter().enumerate() {
            if range
                .get(n + 1)
                .is_some_and(|next| next.at.div_euclid(86400) == v.at.div_euclid(86400))
            {
                continue;
            }
            closing.push(values[n]);
            market.push(v.benchmark);
        }
        let index = market
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .unwrap_or_else(|| vec![1.; closing.len()]);
        risk::performance(&closing, &index)
    });
    let mwr = report
        .as_ref()
        .and_then(|_| risk::money_weighted(s, e, history.book.as_deref()?));
    let dd = portfolio.as_deref().and_then(risk::drawdown);
    let twr = portfolio
        .as_ref()
        .and_then(|v| v.last())
        .map(|v| v / 100. - 1.);
    Some(json!({
        "concentration":risk::concentration(&e.positions),"risk":stats,"twr":twr,"mwr":mwr,"drawdown":dd,
        "snapshot":e,"change":i128::from(e.net)-i128::from(s.net),"report":report,"largest":weights,"curves":chart(history,range),
        "flows":flows, "dates":history.snapshots.iter().map(|v|date(v.at)).collect::<Vec<_>>(),
        "visit":history.snapshots.iter().position(|v|Some(v.at)==history.last_visit),
        "close":history.snapshots.iter().position(|v|Some(v.at)==history.last_close),
        "start":start,"end":end
    }))
}
