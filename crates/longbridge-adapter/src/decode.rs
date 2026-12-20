use crate::{FeedError::Contract, Result};
use chrono::DateTime;
use enhance_engine::ledger::*;
use rust_decimal::{prelude::ToPrimitive, Decimal, RoundingStrategy};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn timestamp(v: &Value) -> Option<i64> {
    if let Some(t) = v.as_i64() {
        return Some(t);
    }
    let s = v.as_str()?;
    s.parse()
        .ok()
        .or_else(|| DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp()))
}

fn dec(v: &Value) -> Option<Decimal> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.to_string().parse().ok(),
        _ => None,
    }
}

fn cents(v: Decimal) -> Option<i64> {
    v.checked_mul(Decimal::ONE_HUNDRED)?
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
        .to_i64()
}
pub(super) fn money(v: &Value) -> Option<i64> {
    cents(dec(v)?)
}

pub fn symbol_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.contains('.')
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

pub fn is_option(symbol: &str) -> bool {
    let Some(root) = symbol.strip_suffix(".US") else {
        return false;
    };
    let Some((prefix, strike)) = root.rsplit_once(['C', 'P']) else {
        return false;
    };
    prefix.len() > 6
        && prefix.bytes().rev().take(6).all(|b| b.is_ascii_digit())
        && !strike.is_empty()
        && strike.bytes().all(|b| b.is_ascii_digit())
}

pub fn positions(payload: &Value) -> Result<Vec<&Value>> {
    let mut rows = Vec::new();
    let channels = payload
        .get("list")
        .or_else(|| payload.get("channels"))
        .ok_or(Contract)?;
    for channel in channels.as_array().ok_or(Contract)? {
        let entries = channel
            .get("positions")
            .or_else(|| channel.get("stock_info"))
            .and_then(Value::as_array)
            .ok_or(Contract)?;
        for p in entries {
            if !symbol_ok(p["symbol"].as_str().ok_or(Contract)?) {
                return Err(Contract);
            }
            rows.push(p);
        }
    }
    Ok(rows)
}

/// CLI convention: one unit of "other" buys average_rate units of "base".
fn conversions(currency: &str, raw: &Value) -> BTreeMap<String, Decimal> {
    let mut rates = BTreeMap::from([(currency.to_string(), Decimal::ONE)]);
    let Some(pairs) = raw["exchanges"].as_array() else {
        return rates;
    };
    for _ in 0..pairs.len().min(8) {
        let count = rates.len();
        for row in pairs.iter().take(1024) {
            let (Some(base), Some(other), Some(rate)) = (
                row["base_currency"].as_str(),
                row["other_currency"].as_str(),
                dec(&row["average_rate"]).filter(|d| *d > Decimal::ZERO),
            ) else {
                continue;
            };
            match (rates.get(base).copied(), rates.get(other).copied()) {
                (Some(v), None) => {
                    if let Some(n) = v.checked_mul(rate) {
                        rates.insert(other.into(), n);
                    }
                }
                (None, Some(v)) => {
                    if let Some(n) = v.checked_div(rate) {
                        rates.insert(base.into(), n);
                    }
                }
                _ => {}
            }
        }
        if rates.len() == count {
            break;
        }
    }
    rates
}

pub fn snapshot(
    at: i64,
    balances: &Value,
    positions: &[&Value],
    quotes: &BTreeMap<String, Value>,
    fx: &Value,
) -> Result<Snapshot> {
    let [balance] = balances.as_array().ok_or(Contract)?.as_slice() else {
        return Err(Contract);
    };
    let currency = balance["currency"].as_str().ok_or(Contract)?;
    let rates = conversions(currency, fx);
    let mut holdings = Vec::new();
    for item in positions {
        let symbol = item["symbol"].as_str().ok_or(Contract)?;
        let quantity = dec(&item["quantity"]).ok_or(Contract)?;
        let quote = quotes.get(symbol).unwrap_or(&Value::Null);
        let option = is_option(symbol) || item["security_type"] == "Option";
        let kind = if option {
            Kind::Option
        } else if item["security_type"] == "ETF" {
            Kind::Etf
        } else {
            Kind::Stock
        };
        let multiplier = if option {
            dec(&quote["contract_multiplier"])
                .or_else(|| dec(&item["contract_multiplier"]))
                .filter(|n| *n > Decimal::ZERO)
        } else {
            Some(Decimal::ONE)
        };
        let native = item["currency"].as_str().unwrap_or_default();
        let rate = rates.get(native).copied().filter(|r| *r > Decimal::ZERO);
        let conversion = if native == currency {
            None
        } else {
            rate.and_then(|r| {
                r.checked_mul(Decimal::from(1_000_000_000))
                    .and_then(|v| v.round().to_i64())
            })
            .filter(|n| *n > 0)
            .map(|rate_nano| Conversion {
                native: native.into(),
                rate_nano,
            })
        };
        let mark = |price: &Value| {
            if native != currency && conversion.is_none() {
                return None;
            }
            cents(
                quantity
                    .checked_mul(multiplier?)?
                    .checked_mul(dec(price)?)?
                    .checked_mul(rate?)?,
            )
        };
        holdings.push(Holding {
            symbol: symbol.into(),
            kind,
            units: quantity.normalize().to_string(),
            value: mark(&quote["last_done"]),
            basis: mark(&item["cost_price"]),
            conversion,
        });
    }
    let benchmark = quotes
        .get(".NDX.US")
        .and_then(|q| dec(&q["last_done"]))
        .and_then(|n| n.to_f64())
        .filter(|v| *v > 0.);
    Ok(Snapshot {
        at,
        currency: currency.into(),
        net: money(&balance["net_assets"]).ok_or(Contract)?,
        cash: money(&balance["total_cash"]).ok_or(Contract)?,
        buying_power: money(&balance["buy_power"]),
        complete_marks: holdings.iter().all(|h| h.value.is_some()),
        positions: holdings,
        benchmark,
    })
}

/// Refuse ambiguous labels, currency conversion and possibly truncated pages.
pub fn cash(rows: &Value, currency: &str, start: i64, end: i64) -> Option<Vec<Flow>> {
    let rows = rows.as_array()?;
    if rows.len() >= 50 {
        return None;
    }
    let mut flows = Vec::new();
    for row in rows {
        let at = timestamp(&row["business_time"])?;
        if at <= start || at > end {
            continue;
        }
        if row["currency"] != currency {
            return None;
        }
        let value = money(&row["balance"])?.checked_abs()?;
        let mut amount = match row["direction"]
            .as_str()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("out" | "outflow" | "1") => -value,
            Some("in" | "inflow" | "2") => value,
            _ => match row["direction"].as_i64()? {
                1 => -value,
                2 => value,
                _ => return None,
            },
        };
        let movement = match row["transaction_flow_name"]
            .as_str()?
            .to_ascii_lowercase()
            .as_str()
        {
            "deposit" | "withdrawal" | "cash deposit" | "cash withdrawal" | "入金" | "出金" => {
                Movement::Principal
            }
            "dividend" | "interest" | "cash dividend" | "股息" | "利息" => Movement::Income,
            "commission" | "fee" | "手续费" | "佣金" => Movement::Fee,
            "buycontract-stocks"
            | "sellcontract-stocks"
            | "buycontract-options"
            | "sellcontract-options" => {
                let symbol = row["symbol"].as_str()?;
                amount = -amount;
                Movement::Trade(if is_option(symbol) {
                    Kind::Option
                } else {
                    Kind::Stock
                })
            }
            _ => return None,
        };
        flows.push(Flow {
            at,
            movement,
            amount,
        });
    }
    Some(flows)
}

pub fn candles(
    raw: &Value,
    zone: chrono_tz::Tz,
    now: chrono::DateTime<chrono::Utc>,
    closed_today: bool,
) -> Result<Vec<enhance_engine::market::Bar>> {
    let today = now.with_timezone(&zone).date_naive();
    let mut out = Vec::new();
    for p in raw.as_array().ok_or(Contract)? {
        let day = DateTime::from_timestamp(timestamp(&p["timestamp"]).ok_or(Contract)?, 0)
            .ok_or(Contract)?
            .with_timezone(&zone)
            .date_naive();
        if day > today
            || (day == today
                && p["confirmed"] != true
                && !(closed_today && p["confirmed"].is_null()))
        {
            continue;
        }
        let number = |k: &str| dec(&p[k]).and_then(|v| v.to_f64()).ok_or(Contract);
        let bar = enhance_engine::market::Bar {
            day,
            open: number("open")?,
            high: number("high")?,
            low: number("low")?,
            close: number("close")?,
            volume: number("volume").ok(),
        };
        if !bar.valid() {
            return Err(Contract);
        }
        out.push(bar);
    }
    out.sort_by_key(|v| v.day);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn incomplete_contracts_and_fx_never_become_flat_positions() {
        let payload = json!({"channels":[{"positions":[
            {"symbol":"DEMO.US","quantity":"2.5","cost_price":"1.01","currency":"USD"},
            {"symbol":"DEMO300120C50000.US","quantity":"-1","cost_price":"2","currency":"USD"},
            {"symbol":"00000.HK","quantity":"1","currency":"HKD"}
        ]}]});
        let rows = positions(&payload).unwrap();
        let q = BTreeMap::from([
            ("DEMO.US".into(), json!({"last_done":"1.234"})),
            ("DEMO300120C50000.US".into(), json!({"last_done":"3.10"})),
        ]);
        let snap = snapshot(
            42,
            &json!([{"currency":"USD","net_assets":"40","total_cash":"3.05"}]),
            &rows,
            &q,
            &Value::Null,
        )
        .unwrap();
        assert_eq!(snap.positions[0].basis, Some(253));
        assert_eq!(snap.positions[0].value, Some(309));
        assert_eq!(snap.positions[1].kind, Kind::Option);
        assert_eq!(snap.positions[1].value, None);
        assert_eq!(snap.positions[2].value, None);
        assert!(!snap.complete_marks);
    }

    #[test]
    fn rates_resolve_inverse_and_cross_without_converting_historical_cash() {
        let raw = json!({"exchanges":[
            {"base_currency":"AAA","other_currency":"BBB","average_rate":"4"},
            {"base_currency":"AAA","other_currency":"USD","average_rate":"8"}
        ]});
        let rates = conversions("USD", &raw);
        assert_eq!(rates["AAA"].normalize().to_string(), "0.125");
        assert_eq!(rates["BBB"].normalize().to_string(), "0.5");
        let position =
            json!({"symbol":"DEMO.US","quantity":"2","cost_price":"12","currency":"BBB"});
        let account = json!([{"currency":"USD","net_assets":"20","total_cash":"10"}]);
        let marks = BTreeMap::from([("DEMO.US".into(), json!({"last_done":"10"}))]);
        let a = snapshot(1, &account, &[&position], &marks, &raw).unwrap();
        assert_eq!(a.positions[0].value, Some(1000));
        let mut changed = raw.clone();
        changed["exchanges"][0]["average_rate"] = json!("6");
        let mut b = snapshot(2, &account, &[&position], &marks, &changed).unwrap();
        b.net += 500;
        let result = reconcile(&a, &b, Some(&[]), None).unwrap();
        assert_eq!(
            (result.fx, result.equity, result.residual),
            (500, Some(0), 0)
        );
        let flows = json!([{"transaction_flow_name":"Deposit","currency":"BBB","direction":"In","balance":"1","business_time":2}]);
        assert!(cash(&flows, "USD", 1, 2).is_none());
    }

    #[test]
    fn cash_book_is_signed_and_unknown_labels_fail_closed() {
        let mut row = json!({"transaction_flow_name":"Withdrawal","balance":"5.00","direction":1,"business_time":42,"currency":"USD"});
        assert_eq!(cash(&json!([row]), "USD", 41, 42).unwrap()[0].amount, -500);
        row["transaction_flow_name"] = json!("Unknown");
        assert!(cash(&json!([row]), "USD", 41, 42).is_none());
        assert!(!symbol_ok("A.US\nquote.quote"));
    }
}
