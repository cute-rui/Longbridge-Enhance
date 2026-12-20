use super::{calendar, decode, Feed, Read};
use chrono::NaiveDate;
use enhance_engine::options::Greeks;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Tape {
    #[serde(default)]
    pub financing: Financing,
    pub contracts: BTreeMap<String, Contract>,
    pub expiries: Option<bool>,
    pub chain: Option<bool>,
    pub probe: Option<String>,
}
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Contract {
    pub at: Option<i64>,
    pub underlying: Option<String>,
    pub spot: Option<f64>,
    pub right: Option<String>,
    pub expiry: Option<NaiveDate>,
    pub american: Option<bool>,
    pub strike: Option<f64>,
    pub multiplier: Option<f64>,
    pub size: Option<f64>,
    pub paid: Option<f64>,
    pub iv: Option<f64>,
    pub percentile: Option<f64>,
    pub greeks: Option<Greeks>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Financing {
    pub initial: Option<i64>,
    pub maintenance: Option<i64>,
    pub call: Option<i64>,
    pub remaining: Option<i64>,
}

pub type Archive = BTreeMap<String, BTreeMap<NaiveDate, f64>>;

impl Tape {
    pub fn record(&mut self, archive: &mut Archive) {
        for (symbol, c) in &mut self.contracts {
            let (Some(day), Some(iv)) = (c.at.and_then(|t| calendar::today("US", t)), c.iv) else {
                continue;
            };
            let data = archive.entry(symbol.clone()).or_default();
            data.insert(day, iv);
            while data.len() > 252 {
                data.pop_first();
            }
            let sample: Vec<_> = data.range(..=day).map(|(_, v)| *v).collect();
            if sample.len() >= 60 {
                c.percentile =
                    Some(sample.iter().filter(|v| **v <= iv).count() as f64 / sample.len() as f64);
            }
        }
    }
}

pub(super) fn underlying(symbol: &str) -> Option<String> {
    calendar::expiration(symbol)?;
    let (left, _) = symbol.rsplit_once(['P', 'C'])?;
    let code = format!("{}.US", left.get(..left.len() - 6)?);
    decode::symbol_ok(&code).then_some(code)
}

fn num(raw: &Value) -> Option<f64> {
    raw.as_f64()
        .or_else(|| raw.as_str()?.parse().ok())
        .filter(|v| v.is_finite())
}
fn positive(raw: &Value) -> Option<f64> {
    num(raw).filter(|n| *n > 0.)
}
fn greeks(raw: &Value) -> Option<Greeks> {
    Some(Greeks {
        delta: num(&raw["delta"])?,
        gamma: num(&raw["gamma"])?,
        vega: num(&raw["vega"])?,
        theta: num(&raw["theta"])?,
        rho: num(&raw["rho"])?,
    })
}

impl Feed {
    pub(super) async fn derivatives(
        &mut self,
        options: &[String],
        positions: &[&Value],
        quotes: &BTreeMap<String, Value>,
    ) -> Tape {
        let mut tape = Tape::default();
        let sensitivities = if options.is_empty() {
            Value::Null
        } else {
            self.0
                .wire
                .call(Read::Greeks(options))
                .await
                .unwrap_or_default()
        };
        for symbol in options {
            let q = quotes.get(symbol).unwrap_or(&Value::Null);
            let row = positions
                .iter()
                .find(|p| p["symbol"] == *symbol)
                .copied()
                .unwrap_or(&Value::Null);
            let asset = q["underlying_symbol"]
                .as_str()
                .filter(|s| decode::symbol_ok(s))
                .map(String::from)
                .or_else(|| underlying(symbol));
            let g = sensitivities
                .as_array()
                .and_then(|v| v.iter().find(|r| r["symbol"] == *symbol))
                .and_then(greeks);
            let right = match q["direction"].as_str() {
                Some("Call" | "C") => Some("Call"),
                Some("Put" | "P") => Some("Put"),
                _ => calendar::expiration(symbol).map(|_| {
                    if symbol.rfind('P') > symbol.rfind('C') {
                        "Put"
                    } else {
                        "Call"
                    }
                }),
            };
            tape.contracts.insert(
                symbol.clone(),
                Contract {
                    at: decode::timestamp(&q["timestamp"]),
                    spot: asset
                        .as_ref()
                        .and_then(|s| quotes.get(s))
                        .and_then(|v| positive(&v["last_done"])),
                    underlying: asset,
                    right: right.map(String::from),
                    expiry: calendar::date(&q["expiry_date"])
                        .or_else(|| calendar::expiration(symbol)),
                    american: match q["contract_type"].as_str() {
                        Some("American" | "A") => Some(true),
                        Some("European" | "E") => Some(false),
                        _ => None,
                    },
                    strike: positive(&q["strike_price"]),
                    multiplier: positive(&q["contract_multiplier"])
                        .or_else(|| positive(&row["contract_multiplier"])),
                    size: positive(&q["contract_size"]),
                    paid: num(&row["cost_price"]),
                    iv: positive(&q["implied_volatility"]),
                    percentile: None,
                    greeks: g,
                },
            );
        }
        if let Some(root) = tape
            .contracts
            .values()
            .find_map(|c| c.underlying.clone())
            .or_else(|| {
                positions
                    .iter()
                    .filter_map(|p| p["symbol"].as_str())
                    .find(|s| s.ends_with(".US") && !decode::is_option(s))
                    .map(String::from)
            })
        {
            if self.1.as_ref().is_none_or(|probe| probe.0 != root) {
                let dates = self
                    .0
                    .wire
                    .call(Read::Expiries(&root))
                    .await
                    .unwrap_or_default();
                let expiry = dates
                    .as_array()
                    .and_then(|v| v.iter().find_map(calendar::date));
                let chain = if let Some(day) = expiry {
                    self.0
                        .wire
                        .call(Read::Chain(&root, day))
                        .await
                        .ok()
                        .is_some_and(|v| v.as_array().is_some_and(|rows| !rows.is_empty()))
                } else {
                    false
                };
                self.1 = Some((root, expiry.is_some(), chain));
            }
            if let Some((name, dates, chain)) = &self.1 {
                tape.probe = Some(name.clone());
                tape.expiries = Some(*dates);
                tape.chain = Some(*chain);
            }
        }
        tape
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn missing_is_not_zero_and_intraday_ticks_are_not_daily_samples() {
        assert_eq!(
            underlying("SAMPLE250207P45000.US").as_deref(),
            Some("SAMPLE.US")
        );
        assert!(greeks(&json!({"delta":"0.2","theta":0})).is_none());
        let mut tape = Tape::default();
        let mut history = Archive::new();
        tape.contracts.insert(
            "TEST".into(),
            Contract {
                at: Some(1735776000),
                iv: Some(0.25),
                ..Default::default()
            },
        );
        for _ in 0..70 {
            tape.record(&mut history);
        }
        assert!(tape.contracts["TEST"].percentile.is_none());
        for day in 1..60 {
            tape.contracts.get_mut("TEST").unwrap().at = Some(1735776000 + day * 86400);
            tape.record(&mut history);
        }
        assert_eq!(tape.contracts["TEST"].percentile, Some(1.));
    }
}
