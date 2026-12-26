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

/// Peak-to-end and worst drawdowns use all observed points and exclude external cash flows.
pub fn drawdowns(history:&History, start:usize, end:usize) -> Option<(f64,f64)> {
    let values=nav(history,history.snapshots.get(start..=end)?)?;
    if values.iter().any(|v| *v<=0.) {return None;}
    let peak=values.iter().copied().reduce(f64::max)?;
    Some((values.last()?/peak-1., risk::drawdown(&values)?))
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

/// Preserve the full calculation series and transfer a bounded chart to the UI.
fn plot(nav: &[f64], frames: &[Snapshot]) -> Vec<Vec<f64>> {
    let n = nav.len();
    let indices: Vec<_> = if n <= 1024 {
        (0..n).collect()
    } else {
        (0..1024).map(|i| i * (n - 1) / 1023).collect()
    };
    let mut lines = vec![indices.iter().map(|&i| nav[i]).collect()];
    if let Some(base) = frames.first().and_then(|s| s.benchmark) {
        if frames.iter().all(|s| s.benchmark.is_some()) {
            lines.push(
                indices
                    .iter()
                    .map(|&i| 100. * frames[i].benchmark.unwrap_or_default() / base)
                    .collect(),
            );
        }
    }
    lines
}

pub fn indices(history: &History, start: &str, end: &str) -> Option<[usize; 2]> {
    let midnight = |day: &str| {
        Some(
            day.parse::<chrono::NaiveDate>()
                .ok()?
                .and_hms_opt(0, 0, 0)?
                .and_utc()
                .timestamp(),
        )
    };
    let from = midnight(start)?;
    let to = midnight(end)? + 86400;
    let a = history.snapshots.partition_point(|s| s.at < from);
    let b = history
        .snapshots
        .partition_point(|s| s.at < to)
        .checked_sub(1)?;
    (a < b).then_some([a, b])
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
    let start_mix = risk::concentration(&s.positions);
    let end_mix = risk::concentration(&e.positions);
    let index = |at: Option<i64>| history.snapshots.binary_search_by_key(&at?, |v| v.at).ok();
    let shares = |f: &Snapshot| {
        f.positions
            .iter()
            .filter(|p| p.kind == Kind::Option)
            .count()
    };
    Some(json!({
        "initial":{"cash":s.cash,"net":s.net,"hhi":start_mix.hhi,"options":shares(s),"at":s.at},
        "options":shares(e),"count":history.snapshots.len(),
        "concentration":end_mix,"risk":stats,"twr":twr,"mwr":mwr,"drawdown":dd,
        "snapshot":e,"change":i128::from(e.net)-i128::from(s.net),"report":report,"largest":weights,"curves":portfolio.as_deref().map(|v|plot(v,range)),
        "flows":flows, "dates":[date(s.at),date(e.at)],
        "visit":index(history.last_visit),
        "close":index(history.last_close),
        "start":start,"end":end
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_chart_keeps_both_endpoints_without_an_index() {
        let mut h = crate::demo::history();
        let mut template = h.snapshots.last().unwrap().clone();
        template.benchmark = None;
        for _ in 0..2000 {
            template.at += 60;
            h.append(template.clone()).unwrap();
        }
        let view = overview(&h, 0, h.snapshots.len() - 1).unwrap();
        assert_eq!(view["curves"].as_array().unwrap().len(), 1);
        let nav = view["curves"][0].as_array().unwrap();
        assert_eq!(nav.len(), 1024);
        assert_eq!(nav[0], 100.);
        let full = indices(&h, &date(h.snapshots[0].at), &date(template.at)).unwrap();
        assert_eq!(full, [0, h.snapshots.len() - 1]);
    }
}
