use super::*;
use chrono::Utc;
use enhance_engine::{
    demo,
    journal::{review, Command, Journal},
    market::{align, Series},
};
use std::collections::BTreeMap;

/// Journal access is only available to explicit desktop commands, never dynamic tools.
#[derive(Default)]
pub(super) struct Notes {
    pub(super) study: Option<Value>,
    pub(super) checks: super::cache::Cache<usize, Value>,
    pub(super) simulations: super::cache::Simulations,
    pub(super) option_case: Option<Value>,
    pub(super) policy: Option<super::exposure::Policy>,
    pub(super) audit: Option<enhance_engine::behavior::Audit>,
    pub(super) schedule: longbridge_adapter::calendar::Schedule,
    pub(super) reminders: Option<Vec<i64>>,
    pub(super) journal: Journal,
    pub(super) series: Series,
    pub(super) shadows: super::paper::Shadows,
    pub(super) db: Option<Vault>,
}

impl Notes {
    pub(super) fn load(db: &Vault, profile: &str) -> Result<Self, VaultError> {
        Ok(Self {
            checks: Default::default(),
            simulations: Default::default(),
            study: db.get(profile, "strategies", "last-study")?,
            option_case: db.get(profile, "quotes", "case")?,
            policy: db.get(profile, "risk", "limits")?,
            audit: db.get(profile, "review", "month")?,
            schedule: db.get(profile, "market", "schedule")?.unwrap_or_default(),
            reminders: db.get(profile, "journal", "reminders")?,
            journal: db.get(profile, "journal", "v1")?.unwrap_or_default(),
            series: db.get(profile, "market", "daily")?.unwrap_or_default(),
            shadows: db.get(profile, "strategies", "paper")?.unwrap_or_default(),
            db: Some(db.second_connection()?),
        })
    }

    fn dispatch(&mut self, profile: Option<&str>, history: &History, raw: &str) -> Option<Value> {
        if raw.len() > 64 * 1024 {
            return None;
        }
        if !raw.is_empty() {
            let op: Command = serde_json::from_str(raw).ok()?;
            if let Command::Log { entry } = &op {
                if history
                    .snapshots
                    .binary_search_by_key(&entry.frame, |v| v.at)
                    .is_err()
                {
                    return None;
                }
            }
            let mut journal = self.journal.clone();
            journal.apply(op, Utc::now().timestamp()).ok()?;
            if let Some(id) = profile {
                self.db.as_ref()?.put(id, "journal", "v1", &journal).ok()?;
            }
            self.journal = journal;
        }
        let mut reviews = BTreeMap::new();
        let mut indices = BTreeMap::new();
        for (id, entry) in &self.journal.decisions {
            if let Ok(index) = history
                .snapshots
                .binary_search_by_key(&entry.frame, |v| v.at)
            {
                indices.insert(id, index);
            }
            let Some(bars) = self.series.get(&entry.symbol) else {
                continue;
            };
            let benchmark = if entry.symbol.ends_with(".US") {
                self.series
                    .get(".NDX.US")
                    .map(Vec::as_slice)
                    .unwrap_or_default()
            } else {
                &[]
            };
            reviews.insert(id, review(entry, &align(bars, benchmark)));
        }
        Some(json!({"journal":self.journal,"reviews":reviews,"indices":indices}))
    }
}

impl Desktop {
    pub fn journal(&self, real: bool, raw: &str) -> Option<Value> {
        let mut state = self.state.lock().ok()?;
        let s = &mut *state;
        if real {
            s.notes
                .dispatch(Some(s.profile.as_deref()?), &s.account, raw)
        } else {
            if s.sandbox.series.is_empty() {
                s.sandbox.series = demo::series();
            }
            s.sandbox.dispatch(None, demo::shared_history(), raw)
        }
    }

    pub fn technical(&self, real: bool, symbol: &str) -> Option<Value> {
        use enhance_engine::{market::Bar, technical::indicators};
        let analyze = |bars: &[Bar], tick| {
            let stats = indicators(bars, symbol == ".VIX.US", tick)?;
            let series = bars
                .iter()
                .rev()
                .take(120)
                .map(|b| b.close)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>();
            Some(json!({"stats":stats,"series":[series]}))
        };
        if real {
            let state = self.state.lock().ok()?;
            let value = state
                .marks
                .iter()
                .find(|v| v["symbol"] == symbol)
                .and_then(|v| v["price"].as_str())
                .and_then(|v| v.parse::<f64>().ok());
            analyze(state.notes.series.get(symbol)?, value)
        } else {
            analyze(demo::shared_series().get(symbol)?, None)
        }
    }

    pub fn bars(&self, real: bool, symbol: &str) -> Option<Value> {
        if real {
            let state = self.state.lock().ok()?;
            state.notes.series.get(symbol).map(|v| json!(v))
        } else {
            demo::shared_series().get(symbol).map(|v| json!(v))
        }
    }
}
