use crate::ledger::{Flow, Holding, Kind, Movement, Snapshot};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Concentration {
    pub gross: i128,
    pub marked: usize,
    pub total: usize,
    pub hhi: Option<f64>,
    pub top: Option<(String, f64)>,
    pub weights: Vec<(String, f64)>,
}

/// Gross market value over marked instruments. No look-through or delta adjustment.
pub fn concentration(positions: &[Holding]) -> Concentration {
    let mut by_asset = BTreeMap::<String, i128>::new();
    let mut marked = 0;
    for p in positions {
        if let Some(value) = p.value {
            marked += 1;
            *by_asset.entry(p.symbol.clone()).or_default() += i128::from(value);
        }
    }
    let gross = by_asset.values().map(|v| v.abs()).sum::<i128>();
    let mut weights: Vec<(String, f64)> = if gross > 0 {
        by_asset
            .into_iter()
            .map(|(k, v)| (k, v.abs() as f64 / gross as f64))
            .collect()
    } else {
        vec![]
    };
    weights.sort_by(|a, b| b.1.total_cmp(&a.1));
    let complete = gross > 0 && marked == positions.len();
    Concentration {
        gross,
        marked,
        total: positions.len(),
        hhi: complete.then(|| weights.iter().map(|(_, w)| w * w).sum()),
        top: if complete {
            weights.first().cloned()
        } else {
            None
        },
        weights,
    }
}

pub fn drawdown(series: &[f64]) -> Option<f64> {
    let mut peak = *series.first()?;
    if peak <= 0. {
        return None;
    }
    let mut worst = 0_f64;
    for &v in series {
        if !v.is_finite() {
            return None;
        }
        peak = peak.max(v);
        worst = worst.min(v / peak - 1.);
    }
    Some(worst)
}

#[derive(Debug, Serialize)]
pub struct Risk {
    pub samples: usize,
    pub twr: f64,
    pub drawdown: f64,
    pub volatility: Option<f64>,
    pub beta: Option<f64>,
    pub correlation: Option<f64>,
    pub var95: Option<f64>,
    pub cvar95: Option<f64>,
}

fn returns(v: &[f64]) -> Option<Vec<f64>> {
    v.windows(2)
        .map(|p| {
            if p[0] > 0. {
                let r = p[1] / p[0] - 1.;
                r.is_finite().then_some(r)
            } else {
                None
            }
        })
        .collect()
}

/// Aligned, flow-adjusted closing series. All risk statistics use at most 252 returns.
pub fn performance(series: &[f64], benchmark: &[f64]) -> Option<Risk> {
    if series.len() != benchmark.len() || series.len() < 2 || series[0] <= 0. {
        return None;
    }
    let from = series.len().saturating_sub(253);
    let mut r = returns(&series[from..])?;
    let b = returns(&benchmark[from..])?;
    let mut out = Risk {
        samples: r.len(),
        twr: series.last()? / series[0] - 1.,
        drawdown: drawdown(series)?,
        volatility: None,
        beta: None,
        correlation: None,
        var95: None,
        cvar95: None,
    };
    if r.len() < 60 {
        return Some(out);
    }
    let n = r.len() as f64;
    let center = r.iter().sum::<f64>() / n;
    let reference = b.iter().sum::<f64>() / n;
    let squared = r.iter().map(|v| (v - center).powi(2)).sum::<f64>();
    let benchmark_squared = b.iter().map(|v| (v - reference).powi(2)).sum::<f64>();
    let cross = r
        .iter()
        .zip(b)
        .map(|(v, u)| (v - center) * (u - reference))
        .sum::<f64>();
    out.volatility = Some((252. * squared / (n - 1.)).sqrt());
    if benchmark_squared > f64::EPSILON {
        out.beta = Some(cross / benchmark_squared);
        if squared > f64::EPSILON {
            out.correlation = Some((cross / (squared * benchmark_squared).sqrt()).clamp(-1., 1.));
        }
    }
    r.sort_by(f64::total_cmp);
    let tail = r.len().div_ceil(20);
    out.var95 = Some(-r[tail - 1]);
    out.cvar95 = Some(-r[..tail].iter().sum::<f64>() / tail as f64);
    Some(out)
}

/// Annualized money-weighted return on conventional dated cash flows only.
/// Report no result when multiple sign changes make the root ambiguous.
pub fn money_weighted(start: &Snapshot, end: &Snapshot, flows: &[Flow]) -> Option<f64> {
    if start.net <= 0 || end.net <= 0 || end.at <= start.at {
        return None;
    }
    let mut payments = BTreeMap::new();
    payments.insert(start.at, -i128::from(start.net));
    payments.insert(end.at, i128::from(end.net));
    for f in flows
        .iter()
        .filter(|f| matches!(f.movement, Movement::Principal) && f.at > start.at && f.at <= end.at)
    {
        *payments.entry(f.at).or_default() -= i128::from(f.amount);
    }
    let signs = payments
        .values()
        .filter(|v| **v != 0)
        .map(|x| x.signum())
        .collect::<Vec<_>>();
    if signs.windows(2).filter(|w| w[0] != w[1]).count() != 1 {
        return None;
    }
    let npv = |r: f64| {
        payments
            .iter()
            .map(|(t, v)| *v as f64 / (1. + r).powf((*t - start.at) as f64 / 31_536_000.))
            .sum::<f64>()
    };
    let (mut lo, mut hi) = (-0.999999, 1e6);
    if npv(lo) < 0. || npv(hi) > 0. {
        return None;
    }
    for _ in 0..110 {
        let mid = (lo + hi) / 2.;
        if mid == lo || mid == hi {
            break;
        }
        if npv(mid) > 0. {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((lo + hi) / 2.)
}

#[derive(Serialize)]
pub struct Shock {
    pub impact_minor: f64,
    pub included: usize,
    pub excluded: usize,
}

/// A linear spot shock excludes options unless explicit option repricing is supplied separately.
pub fn shock(positions: &[Holding], target: Option<&str>, move_pct: f64) -> Option<Shock> {
    if !(-100.0..=1000.0).contains(&move_pct) {
        return None;
    }
    let mut result = Shock {
        impact_minor: 0.,
        included: 0,
        excluded: 0,
    };
    for p in positions
        .iter()
        .filter(|p| target.is_none_or(|s| s == p.symbol))
    {
        match p.value {
            Some(mark) if p.kind != Kind::Option => {
                result.included += 1;
                result.impact_minor += mark as f64 * move_pct / 100.;
            }
            _ => result.excluded += 1,
        }
    }
    (result.included > 0).then_some(result)
}

/// Small, local what-if. Sizing never creates orders, shorts or borrowing.
pub fn allocation(
    snapshot: &Snapshot,
    symbol: &str,
    weight: f64,
    fx_percent: f64,
) -> Option<serde_json::Value> {
    if snapshot.net <= 0 || !(0.0..=1.).contains(&weight) || !(-100.0..=100.).contains(&fx_percent)
    {
        return None;
    }
    let mut matches = snapshot
        .positions
        .iter()
        .filter(|p| p.symbol == symbol && p.kind != Kind::Option);
    let selected = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let old = selected.value?;
    let desired = (weight * snapshot.net as f64).round() as i64;
    let change = desired.checked_sub(old)?;
    let cash = snapshot.cash.checked_sub(change)?;
    if old < 0 || cash < 0 {
        return None;
    }
    let mut converted = 0_i128;
    for entry in &snapshot.positions {
        if entry.conversion.is_some() {
            converted += i128::from(if entry.symbol == symbol {
                desired
            } else {
                entry.value?
            });
        }
    }
    let impact = snapshot
        .complete_marks
        .then(|| (converted as f64 * fx_percent / 100.).round() as i64);
    Some(
        serde_json::json!({"difference":change,"cash":cash,"fx":impact,
        "original":old as f64/snapshot.net as f64,"after":desired as f64/snapshot.net as f64}),
    )
}
