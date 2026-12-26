//! Reconstruct only covered, matched lots. Never infer an execution from a price change.
use crate::{ledger::*, market::Series};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

#[derive(Serialize, Deserialize, Clone)]
pub struct Fill {
    pub at: i64,
    pub day: NaiveDate,
    pub period: String,
    pub symbol: String,
    pub units: f64,
    pub price: f64,
    pub option: bool,
    pub multiplier: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Action {
    pub symbol: String,
    pub day: NaiveDate,
    pub kind: String,
    pub description: String,
    pub ratio: Option<f64>,
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Audit {
    pub from: i64,
    pub to: i64,
    pub entries: Option<Vec<Fill>>,
    pub actions: Vec<Action>,
    pub checked: Vec<String>,
    pub official: Option<Official>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Official {
    pub start: String,
    pub end: String,
    pub currency: String,
    pub profit: i64,
    pub initial: Option<i64>,
    pub final_net: Option<i64>,
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Opening quantities are re-marked using closing unit prices. Retain external flows,
/// actual financing/fee and distribution cash amounts, adjusted for confirmed splits.
fn hold(start: &Snapshot, end: &Snapshot, report: &Attribution, audit: &Audit) -> Option<i128> {
    if report.residual != 0 || !start.complete_marks || !end.complete_marks {
        return None;
    }
    let mut total = i128::from(start.net) + report.principal + report.fx - report.translation
        + report.income
        + report.fees;
    for p in &start.positions {
        let mut matches = end.positions.iter().filter(|v| v.symbol == p.symbol);
        let mark = matches.next()?;
        if matches.next().is_some()
            || start
                .positions
                .iter()
                .filter(|v| v.symbol == p.symbol)
                .count()
                != 1
        {
            return None;
        }
        let mut units = p.units.parse::<f64>().ok()?;
        let ending = mark.units.parse::<f64>().ok()?;
        if !units.is_finite() || !ending.is_finite() || ending == 0. {
            return None;
        }
        if p.kind == Kind::Option {
            if units != ending {
                return None;
            }
        } else if !audit.checked.contains(&p.symbol) {
            return None;
        }
        for record in audit.actions.iter().filter(|a| a.symbol == p.symbol) {
            let factor = record.ratio.filter(|v| v.is_finite() && *v > 0.)?;
            units *= factor;
        }
        let value = mark.value? as f64 * units / ending;
        if !value.is_finite() || value.abs() > i64::MAX as f64 {
            return None;
        }
        total += value.round() as i128 - i128::from(p.value?);
    }
    Some(total)
}

pub fn review(h: &History, audit: &Audit, series: &Series) -> Option<Value> {
    let get = |stamp| {
        h.snapshots
            .binary_search_by_key(&stamp, |v| v.at)
            .ok()
            .map(|i| &h.snapshots[i])
    };
    let a = get(audit.from)?;
    let b = get(audit.to)?;
    if a.at >= b.at {
        return None;
    }
    let report = h.interval(a.at, b.at).ok();
    let baseline = report.as_ref().and_then(|v| hold(a, b, v, audit));
    let difference = audit.official.as_ref().and_then(|x| {
        // A date-only summary is not automatically the same intraday window.
        if x.currency != a.currency
            || x.initial != Some(a.net)
            || x.final_net != Some(b.net)
            || x.start != crate::dashboard::date(a.at)
            || x.end != crate::dashboard::date(b.at)
        {
            return None;
        }
        Some(report.as_ref()?.investment - i128::from(x.profit))
    });
    let fills = audit.entries.as_deref().unwrap_or_default();
    let mut lots = BTreeMap::<String, VecDeque<(f64, f64, i64)>>::new();
    let mut periods = BTreeMap::<String, Vec<f64>>::new();
    let (mut returns, mut durations, mut add, mut sold) = (vec![], vec![], vec![], vec![]);
    let mut unresolved = 0;
    let mut volume = Some(0.);
    let mut premium = Some(0.);
    let mut option_profit = 0.;
    let (mut chase, mut panic) = (0, 0);
    let mut last_loss = None;
    let mut after_loss = 0;
    for f in fills {
        if last_loss.is_some_and(|t| f.at - t <= 86400) {
            after_loss += 1;
        }
        let gross = f.multiplier.map(|k| f.price * f.units * k);
        volume = volume.zip(gross).map(|(a, v)| a + v.abs());
        if f.option {
            premium = premium.zip(gross).map(|(p, v)| p - v);
        }
        if !f.option {
            if let Some(bars) = series.get(&f.symbol) {
                let idx = bars.partition_point(|v| v.day < f.day);
                if idx > 0 && bars.get(idx).is_some_and(|bar| bar.day == f.day) {
                    let change = f.price / bars[idx - 1].close - 1.;
                    if f.units > 0. && change >= 0.03 {
                        chase += 1;
                    }
                    if f.units < 0. && change <= -0.03 {
                        panic += 1;
                    }
                    if let Some(after) = bars
                        .get(idx + 5)
                        .filter(|bar| bar.day.to_string() <= crate::dashboard::date(b.at))
                    {
                        let result = after.close / f.price - 1.;
                        if f.units < 0. {
                            sold.push(result);
                        } else if lots.get(&f.symbol).is_some_and(|l| !l.is_empty()) {
                            add.push(result);
                        }
                    }
                }
            }
        }
        if audit.actions.iter().any(|act| act.symbol == f.symbol)
            || a.positions.iter().any(|p| p.symbol == f.symbol)
            || gross.is_none()
        {
            unresolved += 1;
            continue;
        }
        let queue = lots.entry(f.symbol.clone()).or_default();
        let mut remaining = f.units;
        while let Some((qty, cost, entered)) = queue.front_mut() {
            if remaining.abs() < 1e-9 || qty.signum() == remaining.signum() {
                break;
            }
            let size = remaining.abs().min(qty.abs()) * qty.signum();
            let change = (f.price / *cost - 1.) * size.signum();
            if change < 0. {
                last_loss = Some(f.at);
            }
            if f.option {
                option_profit += size * (f.price - *cost) * f.multiplier?;
            }
            durations.push((f.at - *entered) as f64 / 86400.);
            periods.entry(f.period.clone()).or_default().push(change);
            returns.push(change);
            remaining += size;
            *qty -= size;
            if qty.abs() < 1e-9 {
                queue.pop_front();
            }
        }
        if remaining.abs() > 1e-9 {
            queue.push_back((remaining, f.price, f.at));
        }
    }
    durations.sort_by(f64::total_cmp);
    let n = returns.len();
    let median = (n > 0).then(|| (durations[(n - 1) / 2] + durations[n / 2]) / 2.);
    let wins: Vec<_> = returns.iter().copied().filter(|v| *v > 0.).collect();
    let losses: Vec<_> = returns.iter().copied().filter(|v| *v < 0.).collect();
    let ratio = mean(&wins).zip(mean(&losses)).map(|(w, l)| -w / l);
    let timed: BTreeMap<_, _> = periods
        .iter()
        .map(|(k, v)| (k, json!({"mean":mean(v),"n":v.len()})))
        .collect();
    let avg = (a.net as f64 + b.net as f64) / 200.;
    let turnover = volume.filter(|_| avg > 0.).map(|v| v / (2. * avg));
    let weekly = fills.len() as f64 * 604800. / (b.at - a.at).max(86400) as f64;
    Some(
        json!({"audit":audit,"actual":b.net,"currency":b.currency,"baseline":baseline,"difference":difference,
        "advantage":baseline.map(|v|i128::from(b.net)-v),"fees":report.as_ref().map(|r|r.fees),
        "unresolved":unresolved,"weekly":weekly,"turnover":turnover,"matched":n,
        "mean_days":mean(&durations),"median_days":median,"win":(n>0).then_some(wins.len() as f64/n as f64),
        "expectation":mean(&returns),"payoff":ratio,"after_add":mean(&add),"after_sale":mean(&sold),
        "chase":chase,"panic":panic,"after_loss":after_loss,"periods":timed,
        "premium":premium,"option_profit":option_profit}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_restates_shares_once_and_never_changes_basis() {
        let mut h = crate::demo::history();
        let b = h.snapshots.last_mut().unwrap();
        b.positions[0].units = "200".into();
        let mut audit = Audit {
            from: h.snapshots[0].at,
            to: h.snapshots.last().unwrap().at,
            checked: vec!["DEMO.US".into(), "INDEX.US".into()],
            ..Default::default()
        };
        audit.actions.push(Action {
            symbol: "DEMO.US".into(),
            kind: "split".into(),
            description: String::new(),
            day: "2025-01-15".parse().unwrap(),
            ratio: None,
        });
        assert!(review(&h, &audit, &Series::new()).unwrap()["baseline"].is_null());
        audit.actions[0].ratio = Some(2.);
        assert_eq!(review(&h, &audit, &Series::new()).unwrap()["advantage"], 0);
        assert_eq!(
            h.snapshots[0].positions[0].basis,
            h.snapshots.last().unwrap().positions[0].basis
        );
    }
}
