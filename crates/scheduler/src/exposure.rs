//! Keep direct, replicated and delta-adjusted views separate. Never allocate uncovered fund weights.
use super::*;
use chrono::{DateTime, NaiveDate};
use enhance_engine::{
    demo,
    ledger::{Kind, Snapshot},
    technical::percentile,
};
use longbridge_adapter::derivatives::{Contract, Tape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    limit: Option<f64>,
    min_cash: Option<f64>,
    #[serde(default)]
    funds: BTreeMap<String, Fund>,
    #[serde(default)]
    sectors: BTreeMap<String, String>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Fund {
    as_of: NaiveDate,
    weights: BTreeMap<String, f64>,
}
#[derive(Default, Serialize)]
struct Exposure {
    direct: f64,
    replica: f64,
    nominal: f64,
    delta: f64,
    time: Option<i64>,
}
impl Policy {
    fn parse(input: &str) -> Option<Self> {
        if input.len() > 256 * 1024 {
            return None;
        }
        let p: Self = serde_json::from_str(input).ok()?;
        let valid = |v: f64| (0.0..=1.).contains(&v);
        if p.limit.is_some_and(|v| !valid(v)) || p.min_cash.is_some_and(|v| !valid(v)) {
            return None;
        }
        for (name, f) in &p.funds {
            if f.weights.contains_key(name)
                || f.weights.values().any(|v| !valid(*v))
                || f.weights.values().sum::<f64>() > 1.000000001
            {
                return None;
            }
        }
        Some(p)
    }
    pub(super) fn report(&self, history: &History, end: usize, tape: &Tape) -> Option<Value> {
        let frame = history.snapshots.get(end)?;
        let day = DateTime::from_timestamp(frame.at, 0)?.date_naive();
        if frame.net <= 0 {
            return None;
        }
        let net = frame.net as f64;
        let mut rows = BTreeMap::<String, Exposure>::new();
        let mut sectors = BTreeMap::<String, f64>::new();
        let mut alerts = Vec::new();
        let (mut missing, mut total, mut covered) = (0, 0, 0);
        let mut funds = vec![];
        let mut foreign = BTreeMap::<String, f64>::new();
        for p in &frame.positions {
            if p.kind == Kind::Option {
                total += 1;
                let Some(c) = tape.contracts.get(&p.symbol) else {
                    continue;
                };
                let (Some(root), Some(price), Some(multiplier), Ok(units)) =
                    (&c.underlying, c.spot, c.multiplier, p.units.parse::<f64>())
                else {
                    continue;
                };
                if !root.ends_with(".US") || frame.currency != "USD" || !units.is_finite() {
                    continue;
                }
                let nominal = price * 100. * multiplier * units / net;
                let row = rows.entry(root.clone()).or_default();
                row.nominal += nominal;
                if let (Some(g), Some(at)) = (c.greeks, c.at) {
                    row.time = Some(row.time.map_or(at, |previous| previous.min(at)));
                    row.delta += nominal * g.delta;
                    covered += 1;
                }
                continue;
            }
            let Some(value) = p.value else {
                missing += 1;
                continue;
            };
            let weight = value as f64 / net;
            rows.entry(p.symbol.clone()).or_default().direct += weight;
            let currency = if p.symbol.ends_with(".US") {
                "USD"
            } else if p.symbol.ends_with(".HK") {
                "HKD"
            } else {
                "其他"
            };
            *foreign.entry(currency.to_owned()).or_default() += weight;
            if self.limit.is_some_and(|v| weight.abs() > v) {
                alerts.push(format!("{} 超出直接持仓限额", p.symbol));
            }
            let fund = self.funds.get(&p.symbol);
            if p.kind == Kind::Etf || fund.is_some() {
                let mut used = 0.;
                let mut date = None;
                if let Some(f) = fund.filter(|f| f.as_of <= day) {
                    date = Some(f.as_of);
                    for (name, w) in &f.weights {
                        rows.entry(name.clone()).or_default().replica += weight * w;
                        used += w;
                    }
                }
                funds.push(json!({"symbol":p.symbol,"covered":used,"day":date}));
                rows.entry(p.symbol.clone()).or_default().replica += weight * (1. - used);
            } else {
                rows.entry(p.symbol.clone()).or_default().replica += weight;
            }
        }
        for (name, item) in &rows {
            let sector = self
                .sectors
                .get(name)
                .map(String::as_str)
                .unwrap_or("未分类");
            *sectors.entry(sector.to_string()).or_default() += item.replica;
        }
        if self.min_cash.is_some_and(|v| frame.cash as f64 / net < v) {
            alerts.push("现金比例低于个人下限".into());
        }
        let mut daily = vec![];
        let mut previous = None;
        for s in history.snapshots[..=end].iter().rev() {
            let day = s.at.div_euclid(86400);
            if previous == Some(day) {
                continue;
            }
            previous = Some(day);
            if let Some(x) = largest(s) {
                daily.push(x);
            }
            if daily.len() == 252 {
                break;
            }
        }
        daily.reverse();
        let rank = largest(frame).and_then(|_| percentile(&daily));
        Some(
            json!({"settings":self,"rows":rows,"alerts":alerts,"missing":missing,"funds":funds,"currencies":foreign,"total":total,
            "covered":covered,"sectors":sectors,"rank":rank,"samples":daily.len()}),
        )
    }
}
fn largest(s: &Snapshot) -> Option<f64> {
    if s.net <= 0 || !s.complete_marks {
        return None;
    }
    s.positions
        .iter()
        .filter_map(|p| p.value.map(|n| n.unsigned_abs() as f64 / s.net as f64))
        .reduce(f64::max)
}
fn sample() -> Option<(Policy, Tape)> {
    let mut tape = Tape::default();
    tape.contracts.insert(
        "DEMO-C".into(),
        Contract {
            underlying: Some("DEMO.US".into()),
            spot: Some(44.60),
            multiplier: Some(100.),
            greeks: Some(enhance_engine::options::Greeks {
                delta: 0.48,
                gamma: 0.07,
                theta: -0.03,
                vega: 0.05,
                rho: 0.01,
            }),
            at: Some(1738281600),
            ..Default::default()
        },
    );
    Some((
        Policy::parse(
            r#"{"funds":{"INDEX.US":{"as_of":"2025-01-01","weights":{"DEMO.US":0.2,"SAMPLE.US":0.3}}},"sectors":{"DEMO.US":"合成行业"}}"#,
        )?,
        tape,
    ))
}

impl Desktop {
    pub fn exposure(&self, real: bool, end: u32, raw: &str) -> Option<Value> {
        let mut state = self.state.lock().ok()?;
        let s = &mut *state;
        let index = end as usize;
        let edit = if raw.is_empty() {
            None
        } else {
            Some(Policy::parse(raw)?)
        };
        if real {
            let profile = s.profile.as_ref()?;
            let db = s.notes.db.as_ref()?;
            let at = s.account.snapshots.get(index)?.at;
            let tape = db
                .get(profile, "contracts", &at.to_string())
                .ok()?
                .unwrap_or_default();
            if let Some(policy) = edit {
                db.put(profile, "risk", "limits", &policy).ok()?;
                s.notes.policy = Some(policy);
            }
            s.notes
                .policy
                .as_ref()
                .unwrap_or(&Policy::default())
                .report(&s.account, index, &tape)
        } else {
            let (default, mut tape) = sample()?;
            let history = demo::history();
            if index + 1 != history.snapshots.len() {
                tape = Tape::default();
            }
            if let Some(policy) = edit {
                s.sandbox.policy = Some(policy);
            }
            s.sandbox
                .policy
                .as_ref()
                .unwrap_or(&default)
                .report(&history, index, &tape)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fund_replication_conserves_value_and_future_weights_are_hidden() {
        let (mut rules, tape) = sample().unwrap();
        let h = demo::history();
        let result = rules.report(&h, 29, &tape).unwrap();
        let rows = result["rows"].as_object().unwrap();
        let sum = |k: &str| rows.values().map(|v| v[k].as_f64().unwrap()).sum::<f64>();
        assert!((sum("replica") - sum("direct")).abs() < 1e-10);
        assert!((sum("nominal") * 0.48 - sum("delta")).abs() < 1e-10);
        rules.funds.get_mut("INDEX.US").unwrap().as_of = "2025-02-01".parse().unwrap();
        assert_eq!(
            rules.report(&h, 29, &tape).unwrap()["funds"][0]["covered"],
            0.
        );
        assert!(Policy::parse(r#"{"limit":1.1}"#).is_none());
    }
}
