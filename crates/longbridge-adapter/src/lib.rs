#![forbid(unsafe_code)]
//! A restricted Longbridge session. No externally supplied method names or CLI flags.
mod audit;
pub mod calendar;
mod decode;
pub mod derivatives;
mod rpc;

use chrono::{DateTime, Utc};
use enhance_engine::ledger::{Flow, Snapshot};
use rpc::{Bridge, Read};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

pub const BENCHMARKS: [&str; 3] = [".NDX.US", ".SPX.US", ".VIX.US"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedError {
    MissingCli,
    Offline,
    Timeout,
    Contract,
    Unavailable,
}
pub type Result<T> = std::result::Result<T, FeedError>;

pub struct Feed(Bridge, Option<(String, bool, bool)>);

#[derive(Clone, Serialize, Deserialize)]
pub struct Update {
    pub snapshot: Snapshot,
    pub flows: Option<Vec<Flow>>,
    pub watchlist: Vec<String>,
    pub marks: Vec<Value>,
    pub streaming: bool,
    pub option_quotes: bool,
    pub contracts: derivatives::Tape,
}

fn watch_symbols(raw: &Value) -> Vec<String> {
    raw.as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["securities"].as_array().into_iter().flatten())
        .filter_map(|s| s["symbol"].as_str())
        .filter(|s| decode::symbol_ok(s))
        .map(String::from)
        .collect()
}

impl Feed {
    pub async fn connect() -> Result<Self> {
        Bridge::connect().await.map(|bridge| Self(bridge, None))
    }
    pub async fn tick(&mut self) -> Result<()> {
        self.0.wire.next_tick().await
    }
    pub fn marks(&self) -> Vec<Value> {
        self.0.wire.quotes.values().map(|q|json!({
            "symbol":q["symbol"],"price":q["last_done"],"previous":q["prev_close"],"asOf":decode::timestamp(&q["timestamp"])
        })).collect()
    }
    pub async fn daily(
        &mut self,
        symbol: &str,
        last: Option<chrono::NaiveDate>,
        closed_today: bool,
    ) -> Result<Vec<enhance_engine::market::Bar>> {
        if !decode::symbol_ok(symbol) {
            return Err(FeedError::Contract);
        }
        let zone = if symbol.ends_with(".US") {
            chrono_tz::America::New_York
        } else if symbol.ends_with(".HK") {
            chrono_tz::Asia::Hong_Kong
        } else {
            return Err(FeedError::Unavailable);
        };
        let request = last.map_or(Read::Daily(symbol), |date| Read::Since(symbol, date));
        let raw = self.0.wire.call(request).await?;
        decode::candles(&raw, zone, Utc::now(), closed_today)
    }

    pub async fn refresh(&mut self, last: Option<i64>) -> Result<Update> {
        let balances = self.0.wire.call(Read::Balance).await?;
        let payload = self.0.wire.call(Read::Positions).await?;
        let at = Utc::now().timestamp();
        let positions = decode::positions(&payload)?;
        let watchlist = watch_symbols(&self.0.wire.call(Read::Watchlist).await.unwrap_or_default());
        let mut symbols: Vec<String> = BENCHMARKS.iter().map(|s| String::from(*s)).collect();
        let mut options = Vec::new();
        for item in &positions {
            let symbol = item["symbol"].as_str().ok_or(FeedError::Contract)?;
            if decode::is_option(symbol) || item["security_type"] == "Option" {
                options.push(symbol.to_string());
                if let Some(root) = derivatives::underlying(symbol) {
                    symbols.push(root);
                }
            } else {
                symbols.push(symbol.to_string());
            }
        }
        symbols.extend(
            watchlist
                .iter()
                .filter(|s| !decode::is_option(s))
                .take(64)
                .cloned(),
        );
        symbols.sort();
        symbols.dedup();
        self.0.wire.quotes.retain(|s, _| symbols.contains(s));
        if self.0.symbols != symbols {
            let old = std::mem::take(&mut self.0.symbols);
            if !old.is_empty() {
                self.0.wire.call(Read::Unsubscribe(&old)).await?;
            }
            match self.0.wire.call(Read::Subscribe(&symbols)).await {
                Ok(v) => {
                    self.0.symbols.clone_from(&symbols);
                    if let Some(quotes) = v["quotes"].as_array() {
                        for q in quotes {
                            self.0.wire.merge_quote(q);
                        }
                    }
                }
                Err(FeedError::Unavailable) => {}
                Err(e) => return Err(e),
            }
        }
        let mut refreshed = Vec::new();
        for group in symbols.chunks(100) {
            match self.0.wire.call(Read::Quotes(group)).await {
                Ok(quotes) => {
                    for q in quotes.as_array().ok_or(FeedError::Contract)? {
                        if let Some(ticker) = q["symbol"].as_str() {
                            refreshed.push(ticker.to_string());
                        }
                        self.0.wire.merge_quote(q);
                    }
                }
                Err(FeedError::Unavailable) => {}
                Err(e) => return Err(e),
            }
        }
        let mut option_quotes = false;
        if !options.is_empty() {
            match self.0.wire.call(Read::Options(&options)).await {
                Ok(quotes) => {
                    let rows = quotes.as_array().ok_or(FeedError::Contract)?;
                    option_quotes = rows.len() == options.len()
                        && rows.iter().all(|q| !q["last_done"].is_null());
                    for q in rows {
                        if let Some(ticker) = q["symbol"].as_str() {
                            refreshed.push(ticker.to_string());
                        }
                        self.0.wire.merge_quote(q);
                    }
                }
                Err(FeedError::Unavailable) => {}
                Err(e) => return Err(e),
            }
        }
        let fresh = self
            .0
            .wire
            .quotes
            .iter()
            .filter(|(s, _)| refreshed.contains(s))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let fx = if positions
            .iter()
            .any(|p| p["currency"] != balances[0]["currency"])
        {
            audit::read(&["exchange-rate"]).await.unwrap_or_default()
        } else {
            Value::Null
        };
        let snapshot = decode::snapshot(at, &balances, &positions, &fresh, &fx)?;
        let mut contracts = self.derivatives(&options, &positions, &fresh).await;
        let account = &balances[0];
        contracts.financing = derivatives::Financing {
            initial: decode::money(&account["init_margin"]),
            maintenance: decode::money(&account["maintenance_margin"]),
            call: decode::money(&account["margin_call"]),
            remaining: decode::money(&account["remaining_finance_amount"]),
        };
        let flows = if let Some(start) = last {
            let iso = |t| {
                DateTime::from_timestamp(t, 0)
                    .map(|d| d.to_rfc3339())
                    .ok_or(FeedError::Contract)
            };
            match self.0.wire.call(Read::Cash(&iso(start)?, &iso(at)?)).await {
                Ok(data) => decode::cash(&data, &snapshot.currency, start, at),
                Err(FeedError::Unavailable) => None,
                Err(e) => return Err(e),
            }
        } else {
            Some(Vec::new())
        };
        Ok(Update {
            snapshot,
            flows,
            watchlist,
            marks: self.marks(),
            streaming: !self.0.symbols.is_empty(),
            option_quotes,
            contracts,
        })
    }
}

/// Probe the installed CLI for local storage isolation. Never serialize its result into a UI or model response.
pub async fn identity() -> Result<Option<String>> {
    let mut cmd = rpc::command()?;
    let output = tokio::time::timeout(
        Duration::from_secs(8),
        cmd.args(["auth", "status", "--format", "json"])
            .stdin(std::process::Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| FeedError::Timeout)?
    .map_err(|_| FeedError::MissingCli)?;
    let data: Value = serde_json::from_slice(&output.stdout).map_err(|_| FeedError::Unavailable)?;
    match data["token"]["status"].as_str() {
        Some("not_found" | "expired" | "decrypt_failed") => Ok(None),
        Some("valid" | "present" | "refresh_pending") => {
            let id = &data["account"]["member_id"];
            let member = id
                .as_str()
                .map(str::to_owned)
                .or_else(|| id.as_u64().map(|v| v.to_string()))
                .filter(|s| !s.is_empty() && s != "0")
                .ok_or(FeedError::Unavailable)?;
            let channel = data["account"]["account_no"].as_str().unwrap_or_default();
            Ok(Some(format!("{member}/{channel}")))
        }
        _ => Err(FeedError::Contract),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn synthetic_process_disconnect_keeps_completed_snapshots_and_can_restart() {
        for _ in 0..2 {
            let mut child =
                tokio::process::Command::new(if cfg!(windows) { "python" } else { "python3" });
            child
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../fixtures/broker.py"
                ))
                .kill_on_drop(true);
            let mut feed = Feed(Bridge::open(child).await.unwrap(), None);
            let update = feed.refresh(Some(1735776000)).await.unwrap();
            assert!(update.streaming);
            assert!(!update.option_quotes);
            assert_eq!(update.watchlist, ["INDEX.US"]);
            assert_eq!(update.contracts.financing.maintenance, Some(500));
            assert_eq!(update.snapshot.net, 150000);
            assert_eq!(update.flows.unwrap()[0].amount, 5000);
            assert_eq!(update.snapshot.positions[0].value, Some(100000));
            assert_eq!(update.snapshot.positions[1].value, None);
            assert_eq!(
                update.contracts.contracts["DEMO250207P45000.US"]
                    .right
                    .as_deref(),
                Some("Put")
            );
            assert_eq!(
                feed.daily("DEMO.US", None, false).await.unwrap()[0].close,
                99.
            );
            feed.tick().await.unwrap();
            assert!(feed
                .marks()
                .iter()
                .any(|m| m["symbol"] == "DEMO.US" && m["price"] == "101"));
            assert_eq!(feed.tick().await, Err(FeedError::Offline));
        }
    }
}
