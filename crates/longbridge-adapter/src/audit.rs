use super::{calendar, decode, derivatives::Tape, rpc, Feed, Read};
use chrono::{DateTime, Timelike};
use enhance_engine::{
    behavior::{Action, Audit, Fill, Official},
    ledger::{Kind, Snapshot},
};
use serde_json::Value;
use std::{process::Stdio, time::Duration};

pub(super) async fn read(args: &[&str]) -> Option<Value> {
    if std::env::var_os("CI").is_some() {
        return None;
    }
    let mut cmd = rpc::command().ok()?;
    cmd.args(args)
        .args(["--format", "json"])
        .stdin(Stdio::null());
    let out = tokio::time::timeout(Duration::from_secs(9), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() || out.stdout.len() > 8 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn official(raw: &Value) -> Option<Official> {
    Some(Official {
        currency: raw["currency"].as_str()?.into(),
        start: raw["start_date"].as_str()?.into(),
        end: raw["end_date"].as_str()?.into(),
        profit: decode::money(&raw["sum_profit"])?,
        initial: decode::money(&raw["initial_asset_value"]),
        final_net: decode::money(&raw["ending_asset_value"]),
    })
}

fn entries(data: &Value, a: &Snapshot, b: &Snapshot, tape: &Tape) -> Option<Vec<Fill>> {
    let mut result = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let rows = data.as_array()?;
    if rows.len() >= 1000 {
        return None;
    }
    for v in rows {
        let at = decode::timestamp(&v["trade_done_at"])?;
        if at <= a.at || at > b.at {
            continue;
        }
        if !seen.insert(v["trade_id"].as_str()?) {
            return None;
        }
        let symbol = v["symbol"].as_str()?;
        if !decode::symbol_ok(symbol) {
            return None;
        }
        let (zone, currency) = if symbol.ends_with(".HK") {
            (chrono_tz::Asia::Hong_Kong, "HKD")
        } else if symbol.ends_with(".US") {
            (chrono_tz::America::New_York, "USD")
        } else {
            return None;
        };
        let time = DateTime::from_timestamp(at, 0)?.with_timezone(&zone);
        let period = match time.hour() * 60 + time.minute() {
            0..570 => "盘前",
            570..720 => "上午",
            720..960 => "下午",
            _ => "盘后",
        };
        let positive = |v: &Value| {
            v.as_f64()
                .or_else(|| v.as_str()?.parse().ok())
                .filter(|n| n.is_finite() && *n > 0.)
        };
        let sign = match v["side"].as_str()? {
            "Buy" | "buy" => 1.,
            "Sell" | "sell" => -1.,
            _ => return None,
        };
        let option = decode::is_option(symbol);
        let multiplier = if currency != a.currency {
            None
        } else if option {
            tape.contracts.get(symbol).and_then(|v| v.multiplier)
        } else {
            Some(1.)
        };
        result.push(Fill {
            at,
            day: time.date_naive(),
            period: period.into(),
            symbol: symbol.into(),
            option,
            units: positive(&v["quantity"])? * sign,
            price: positive(&v["price"])?,
            multiplier,
        });
    }
    result.sort_by_key(|f| f.at);
    Some(result)
}

fn actions(raw: &Value, symbol: &str, from: i64, to: i64) -> Option<Vec<Action>> {
    let market = if symbol.ends_with(".US") {
        "US"
    } else if symbol.ends_with(".HK") {
        "HK"
    } else {
        return None;
    };
    let start = calendar::today(market, from)?;
    let end = calendar::today(market, to)?;
    let rows = raw
        .get("items")
        .or_else(|| raw.get("CompanyActItem"))?
        .as_array()?;
    let mut result = vec![];
    for row in rows {
        let day = calendar::date(&row["date"])?;
        if day <= start || day > end {
            continue;
        }
        let kind = row["act_type"].as_str()?.to_owned();
        let ratio = match kind.to_ascii_lowercase().as_str() {
            "cash dividend" | "dividend" | "现金股息" => Some(1.),
            "split" | "合股" | "拆股" => row["split_ratio"].as_f64().filter(|v| *v > 0.),
            _ => None,
        };
        let description = row["act_desc"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(110)
            .collect();
        result.push(Action {
            symbol: symbol.into(),
            kind,
            day,
            description,
            ratio,
        });
    }
    Some(result)
}

impl Feed {
    pub async fn audit(&mut self, a: &Snapshot, b: &Snapshot, tape: &Tape) -> Option<Audit> {
        let start = DateTime::from_timestamp(a.at, 0)?.to_rfc3339();
        let end = DateTime::from_timestamp(b.at, 0)?.to_rfc3339();
        let mut audit = Audit {
            from: a.at,
            to: b.at,
            ..Default::default()
        };
        if let Ok(v) = self.0.wire.call(Read::Executions(&start, &end)).await {
            audit.entries = entries(&v, a, b, tape);
        }
        if let Some(v) = read(&["profit-analysis", "--start", &start, "--end", &end]).await {
            audit.official = official(&v);
        }
        let mut names: Vec<_> = a
            .positions
            .iter()
            .chain(&b.positions)
            .filter(|p| p.kind != Kind::Option)
            .map(|p| p.symbol.clone())
            .collect();
        names.sort();
        names.dedup();
        for symbol in names
            .into_iter()
            .filter(|s| decode::symbol_ok(s) && !s.starts_with('-'))
            .take(48)
        {
            if let Some(rows) = read(&["corp-action", &symbol, "--all"])
                .await
                .and_then(|r| actions(&r, &symbol, a.at, b.at))
            {
                audit.actions.extend(rows);
                audit.checked.push(symbol);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Some(audit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fifo_uses_actual_execution_side_and_excludes_unknown_side() {
        let h = enhance_engine::demo::history();
        let a = &h.snapshots[0];
        let b = &h.snapshots[9];
        let mut raw = json!([{"trade_id":"one","trade_done_at":a.at+600,"symbol":"SYN.US","side":"Buy","price":"9","quantity":"2"},
            {"trade_id":"two","trade_done_at":a.at+88000,"symbol":"SYN.US","side":"Sell","price":"10","quantity":"1"}]);
        let fills = entries(&raw, a, b, &Tape::default()).unwrap();
        let audit = Audit {
            from: a.at,
            to: b.at,
            entries: Some(fills),
            ..Default::default()
        };
        let review = enhance_engine::behavior::review(&h, &audit, &Default::default()).unwrap();
        assert_eq!(review["matched"], 1);
        assert_eq!(review["win"], 1.);
        raw[1]["side"] = json!("Unknown");
        assert!(entries(&raw, a, b, &Tape::default()).is_none());
    }
}
