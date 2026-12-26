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
    let mut nav = Vec::with_capacity(frames.len());
    walk(history, frames, |_, value| nav.push(value))?;
    let benchmark = frames.first()?.benchmark?;
    let index = frames
        .iter()
        .map(|s| s.benchmark.map(|v| 100. * v / benchmark))
        .collect::<Option<Vec<_>>>()?;
    Some((nav, index))
}

/// Peak-to-end and worst drawdowns use all observed points and exclude external cash flows.
pub fn drawdowns(history: &History, start: usize, end: usize) -> Option<(f64, f64)> {
    let mut peak = 100_f64;
    let mut worst = 0_f64;
    let mut positive = true;
    let last = walk(history, history.snapshots.get(start..=end)?, |_, value| {
        positive &= value > 0.;
        peak = peak.max(value);
        worst = worst.min(value / peak - 1.);
    })?;
    positive.then_some((last / peak - 1., worst))
}

fn walk(
    history: &History,
    frames: &[Snapshot],
    mut observe: impl FnMut(usize, f64),
) -> Option<f64> {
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
    observe(0, base);
    for (i, pair) in frames.windows(2).enumerate() {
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
        observe(i + 1, base);
    }
    Some(base)
}

struct Summary {
    twr: f64,
    drawdown: f64,
    curves: Vec<Vec<f64>>,
    stats: Option<risk::Risk>,
}

/// Collect day closes, full-resolution risk and at most 1024 chart points in one pass.
fn summarize(history: &History, frames: &[Snapshot]) -> Option<Summary> {
    let n = frames.len();
    let mut peak = 100_f64;
    let mut drawdown = 0_f64;
    let mut line = Vec::with_capacity(n.min(1024));
    let mut market = Vec::with_capacity(n.min(1024));
    let mut closing = Vec::new();
    let mut index = Vec::new();
    let base = frames.first()?.benchmark;
    let mut complete = base.is_some();
    let mut next = 0;
    let last = walk(history, frames, |i, value| {
        let frame = &frames[i];
        peak = peak.max(value);
        drawdown = drawdown.min(value / peak - 1.);
        complete &= frame.benchmark.is_some();
        if i == next {
            line.push(value);
            if let (Some(initial), Some(current)) = (base, frame.benchmark) {
                market.push(100. * current / initial);
            }
            next = if n <= 1024 {
                i + 1
            } else {
                line.len() * (n - 1) / 1023
            };
        }
        if frames
            .get(i + 1)
            .is_none_or(|next| next.at.div_euclid(86400) != frame.at.div_euclid(86400))
        {
            closing.push(value);
            if let Some(v) = frame.benchmark {
                index.push(v);
            }
        }
    })?;
    if index.len() != closing.len() {
        index = vec![1.; closing.len()];
    }
    let mut curves = vec![line];
    if complete {
        curves.push(market);
    }
    Some(Summary {
        twr: last / 100. - 1.,
        drawdown,
        curves,
        stats: risk::performance(&closing, &index),
    })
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
    let portfolio = summarize(history, range);
    let stats = portfolio.as_ref().and_then(|v| v.stats.as_ref());
    let mwr = report
        .as_ref()
        .and_then(|_| risk::money_weighted(s, e, history.book.as_deref()?));
    let dd = portfolio.as_ref().map(|v| v.drawdown);
    let twr = portfolio.as_ref().map(|v| v.twr);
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
        "snapshot":e,"change":i128::from(e.net)-i128::from(s.net),"report":report,"largest":weights,"curves":portfolio.as_ref().map(|v|&v.curves),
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
    fn streaming_summary_keeps_day_closes_and_missing_data_semantics() {
        let mut h = crate::demo::history();
        let (line, market) = curves(&h).unwrap();
        let full = overview(&h, 0, 29).unwrap();
        assert_eq!(full["curves"], json!([line, market]));
        assert_eq!(full["drawdown"], json!(risk::drawdown(&line)));
        assert_eq!(full["risk"], json!(risk::performance(&line, &market)));
        h.snapshots[12].benchmark = None;
        assert_eq!(overview(&h, 0, 29).unwrap()["curves"], json!([line]));
        h.missing_book_at.push(h.snapshots[16].at);
        let gap = overview(&h, 0, 29).unwrap();
        assert!(gap["drawdown"].is_null() && gap["curves"].is_null());
    }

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
