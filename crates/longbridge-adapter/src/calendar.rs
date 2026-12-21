//! Exchange dates stay in their market's local time, independently of the desktop zone.
use super::{decode, rpc, Feed, Read};
use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone, Utc};
use chrono_tz::{America::New_York, Asia::Hong_Kong};
use enhance_engine::ledger::History;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{process::Stdio, time::Duration};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Event {
    pub day: NaiveDate,
    pub zone: String,
    pub source: String,
    pub updated: i64,
    pub title: String,
    pub subject: String,
    pub due: bool,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Schedule {
    pub events: Vec<Event>,
    pub sessions: Vec<(String, NaiveDate, i64)>,
    pub synced: usize,
    pub updated: i64,
}

const CALENDARS: [(&str, &str, &str); 9] = [
    ("report", "--filter", "positions"),
    ("report", "--filter", "watchlist"),
    ("dividend", "--filter", "positions"),
    ("dividend", "--filter", "watchlist"),
    ("split", "--filter", "positions"),
    ("split", "--filter", "watchlist"),
    ("macrodata", "--star", "3"),
    ("closed", "--market", "US"),
    ("closed", "--market", "HK"),
];
pub const SOURCES: usize = CALENDARS.len() + 2;
fn zone(market: &str) -> chrono_tz::Tz {
    if market == "HK" {
        Hong_Kong
    } else {
        New_York
    }
}

pub fn expiration(code: &str) -> Option<NaiveDate> {
    if !decode::is_option(code) {
        return None;
    }
    let (root, _) = code.rsplit_once(['C', 'P'])?;
    NaiveDate::parse_from_str(&format!("20{}", root.get(root.len() - 6..)?), "%Y%m%d").ok()
}
pub fn today(market: &str, now: i64) -> Option<NaiveDate> {
    Some(
        DateTime::from_timestamp(now, 0)?
            .with_timezone(&zone(market))
            .date_naive(),
    )
}

pub(super) fn date(v: &Value) -> Option<NaiveDate> {
    if let Some(text) = v.as_str() {
        return text
            .parse()
            .ok()
            .or_else(|| NaiveDate::parse_from_str(text, "%Y%m%d").ok());
    }
    let [year, ordinal] = v.as_array()?.as_slice() else {
        return None;
    };
    NaiveDate::from_yo_opt(
        year.as_i64()?.try_into().ok()?,
        ordinal.as_u64()?.try_into().ok()?,
    )
}

fn records(data: &Value, updated: i64) -> Option<Vec<Event>> {
    let mut result = vec![];
    for group in data["list"].as_array()? {
        let day = date(&group["date"])?;
        for item in group["infos"].as_array()? {
            let kind = match item["type"].as_str()? {
                "report" => "财报",
                "split" => "拆合股",
                "dividend" => "股息 / 除息",
                "macrodata" => "重要宏观数据",
                "closed" => "休市",
                _ => continue,
            };
            let market = item["market"].as_str().unwrap_or_default();
            let symbol = item["symbol"]
                .as_str()
                .filter(|v| decode::symbol_ok(v))
                .map(String::from)
                .or_else(|| {
                    item["counter_id"].as_str().and_then(|id| {
                        let (m, name) = id.split_once('/')?;
                        let code = format!("{}.{}", name, m.split('.').next()?);
                        decode::symbol_ok(&code).then_some(code)
                    })
                })
                .unwrap_or_else(|| market.to_owned());
            let zone = match market {
                "US" | "HK" => zone(market).to_string(),
                _ if symbol.ends_with(".US") => New_York.to_string(),
                _ if symbol.ends_with(".HK") => Hong_Kong.to_string(),
                _ => "来源未注明时区".into(),
            };
            let detail: String = item["content"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(110)
                .collect();
            result.push(Event {
                day,
                zone,
                source: "Longbridge · finance-calendar".into(),
                updated,
                title: format!("{kind} {detail}").trim_end().into(),
                subject: symbol,
                due: false,
            });
        }
    }
    Some(result)
}

impl Schedule {
    fn days(&mut self, market: &str, raw: &Value, from: NaiveDate, to: NaiveDate) -> Option<()> {
        let dates = |key: &str| {
            raw[key]
                .as_array()?
                .iter()
                .map(date)
                .collect::<Option<Vec<_>>>()
        };
        let open = dates("trading_days")?;
        let half = dates("half_trading_days")?;
        if open.is_empty() {
            return None;
        }
        let z = zone(market);
        for d in from.iter_days().take_while(|d| *d <= to) {
            let short = half.contains(&d);
            let closed = !open.contains(&d) && !short;
            if !closed {
                let hour = match (market, short) {
                    ("HK", true) => 12,
                    (_, true) => 13,
                    _ => 16,
                };
                let at = z
                    .from_local_datetime(&d.and_hms_opt(hour, 0, 0)?)
                    .single()?
                    .timestamp();
                self.sessions.push((market.to_owned(), d, at));
            }
            if short || (closed && d.weekday().number_from_monday() <= 5) {
                self.events.push(Event {
                    day: d,
                    zone: z.to_string(),
                    source: "Longbridge · trading_days".into(),
                    updated: self.updated,
                    title: if short { "提前收市" } else { "休市" }.into(),
                    subject: market.into(),
                    due: false,
                });
            }
        }
        Some(())
    }

    /// Only admit a current-day bar after a known regular or half-session close.
    pub fn closed_today(&self, symbol: &str, now: i64) -> bool {
        let market = if symbol.ends_with(".US") {
            "US"
        } else if symbol.ends_with(".HK") {
            "HK"
        } else {
            return false;
        };
        self.sessions.iter().any(|(m, d, close)| {
            m == market && Some(*d) == today(market, now) && now >= *close + 300
        })
    }

    /// Require an observed account frame within five minutes after the latest prior close.
    pub fn close(&self, history: &History) -> Option<i64> {
        let latest = history.snapshots.last()?;
        let market = if !latest.positions.is_empty()
            && latest.positions.iter().all(|p| p.symbol.ends_with(".HK"))
        {
            "HK"
        } else {
            "US"
        };
        let day = today(market, latest.at)?;
        if self.updated.abs_diff(latest.at) > 86_400 {
            return None;
        }
        let at = self
            .sessions
            .iter()
            .filter(|(m, d, _)| m == market && *d < day)
            .map(|s| s.2)
            .max()?;
        let ix = history.snapshots.partition_point(|s| s.at < at);
        history
            .snapshots
            .get(ix)
            .filter(|s| s.at <= at + 300)
            .map(|s| s.at)
    }
}

impl Feed {
    pub async fn sessions(&mut self) -> Schedule {
        let updated = Utc::now().timestamp();
        let mut s = Schedule {
            updated,
            ..Default::default()
        };
        let from = Utc::now().date_naive() - Days::new(12);
        let to = from + Days::new(29);
        for market in ["US", "HK"] {
            if let Ok(raw) = self.0.wire.call(Read::Days(market, from, to)).await {
                if s.days(market, &raw, from, to).is_some() {
                    s.synced += 1;
                }
            }
        }
        s
    }
}

/// Only call fixed CLI subcommands. Never pass event content, watch symbols or model text to a shell.
pub async fn enrich(s: &mut Schedule) {
    let day = Utc::now().date_naive();
    let start = (day - Days::new(1)).to_string();
    let end = (day + Days::new(15)).to_string();
    for (kind, by, filter) in CALENDARS {
        let Ok(mut cmd) = rpc::command() else { return };
        cmd.args([
            "finance-calendar",
            kind,
            by,
            filter,
            "--start",
            &start,
            "--end",
            &end,
            "--format",
            "json",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
        let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(7), cmd.output()).await else {
            continue;
        };
        if !out.status.success() || out.stdout.len() > 4 * 1024 * 1024 {
            continue;
        }
        let Ok(raw) = serde_json::from_slice::<Value>(&out.stdout) else {
            continue;
        };
        if let Some(rows) = records(&raw, s.updated) {
            if rows.len() < 100 {
                s.synced += 1;
            }
            for row in rows {
                if !s.events.contains(&row) {
                    s.events.push(row);
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn holidays_and_short_sessions_are_market_local() {
        let from = "2025-07-03".parse().unwrap();
        let to = "2025-07-07".parse().unwrap();
        let mut s = Schedule::default();
        s.days(
            "US",
            &json!({"trading_days":["2025-07-07"],"half_trading_days":["2025-07-03"]}),
            from,
            to,
        )
        .unwrap();
        assert_eq!(s.events.len(), 2);
        assert!(!s.closed_today("DEMO.US", s.sessions[0].2 - 1));
        assert!(s.closed_today("DEMO.US", s.sessions[0].2 + 300));
        assert_eq!(
            s.sessions[0].2,
            from.and_hms_opt(17, 0, 0).unwrap().and_utc().timestamp()
        );
        assert_eq!(
            s.sessions[1].2,
            to.and_hms_opt(20, 0, 0).unwrap().and_utc().timestamp()
        );
        assert_eq!(expiration("SAMPLE250703C45000.US"), Some(from));
        assert_eq!(expiration("SAMPLE250231C45000.US"), None);
    }
    #[test]
    fn fail_on_malformed_group_and_use_event_group_date() {
        assert!(records(&json!({"list":[{}]}), 1).is_none());
        let rows=records(&json!({"list":[{"date":"2025-02-04","infos":[{"date":"14:00","type":"macrodata","content":"sample"}]}]}),1).unwrap();
        assert_eq!(rows[0].day.to_string(), "2025-02-04");
        assert_eq!(rows[0].zone, "来源未注明时区");
    }
}
