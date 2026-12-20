use crate::risk::drawdown;
use chrono::{DateTime, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize, Copy, PartialEq, Eq, Debug)]
pub enum Topic {
    Preference,
    Thesis,
    History,
    Risk,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Version {
    pub text: String,
    pub written: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Memory {
    pub id: u64,
    pub topic: Topic,
    pub symbol: String,
    pub versions: Vec<Version>,
    pub confirmed: bool,
    pub expired: bool,
    pub allow_cloud: bool,
    pub review: NaiveDate,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub frame: i64,
    pub symbol: String,
    pub action: String,
    pub rationale: String,
    pub invalidation: String,
    pub market: String,
    pub horizon: String,
    pub assistant: String,
    pub executed: String,
    pub price: f64,
    pub benchmark: Option<f64>,
    pub windows: Vec<usize>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Journal {
    pub memories: BTreeMap<u64, Memory>,
    pub decisions: BTreeMap<u64, Decision>,
    pub revision: u64,
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Command {
    Propose {
        topic: Topic,
        symbol: String,
        text: String,
        review: NaiveDate,
    },
    Revise {
        id: u64,
        text: String,
        review: NaiveDate,
    },
    Confirm {
        id: u64,
    },
    Share {
        id: u64,
        enabled: bool,
    },
    Expire {
        id: u64,
    },
    Delete {
        id: u64,
    },
    Log {
        entry: Decision,
    },
    Result {
        id: u64,
        executed: String,
    },
    ForgetDecision {
        id: u64,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    Missing,
    Invalid,
    ConfirmationRequired,
}

fn check(text: &str) -> Result<(), Problem> {
    if text.trim().is_empty() || text.len() > 8192 {
        Err(Problem::Invalid)
    } else {
        Ok(())
    }
}

impl Journal {
    pub fn apply(&mut self, command: Command, now: i64) -> Result<(), Problem> {
        let next = self.revision.checked_add(1).ok_or(Problem::Invalid)?;
        match command {
            Command::Propose {
                topic,
                symbol,
                text,
                review,
            } => {
                check(&text)?;
                if topic == Topic::Thesis {
                    check(&symbol)?;
                }
                self.memories.insert(
                    next,
                    Memory {
                        id: next,
                        topic,
                        symbol,
                        versions: vec![Version { text, written: now }],
                        confirmed: false,
                        expired: false,
                        allow_cloud: false,
                        review,
                    },
                );
            }
            Command::Revise { id, text, review } => {
                check(&text)?;
                let note = self.memories.get_mut(&id).ok_or(Problem::Missing)?;
                note.versions.push(Version { text, written: now });
                note.confirmed = false;
                note.expired = false;
                note.allow_cloud = false;
                note.review = review;
            }
            Command::Confirm { id } => {
                let note = self.memories.get_mut(&id).ok_or(Problem::Missing)?;
                if note.expired {
                    return Err(Problem::Invalid);
                }
                note.confirmed = true;
            }
            Command::Share { id, enabled } => {
                let note = self.memories.get_mut(&id).ok_or(Problem::Missing)?;
                if enabled && (!note.confirmed || note.expired) {
                    return Err(Problem::ConfirmationRequired);
                }
                note.allow_cloud = enabled;
            }
            Command::Expire { id } => {
                let note = self.memories.get_mut(&id).ok_or(Problem::Missing)?;
                note.expired = true;
                note.allow_cloud = false;
            }
            Command::Delete { id } => {
                self.memories.remove(&id).ok_or(Problem::Missing)?;
            }
            Command::Log { mut entry } => {
                for s in [
                    &entry.symbol,
                    &entry.action,
                    &entry.rationale,
                    &entry.invalidation,
                ] {
                    check(s)?;
                }
                if entry.frame > now
                    || DateTime::from_timestamp(entry.frame, 0).is_none()
                    || !entry.price.is_finite()
                    || entry.price <= 0.
                    || entry.benchmark.is_some_and(|p| !p.is_finite() || p <= 0.)
                    || entry.windows.iter().any(|n| *n == 0 || *n > 2520)
                {
                    return Err(Problem::Invalid);
                }
                if entry.windows.is_empty() {
                    entry.windows = vec![1, 5, 20, 60];
                }
                entry.windows.sort_unstable();
                entry.windows.dedup();
                self.decisions.insert(next, entry);
            }
            Command::Result { id, executed } => {
                check(&executed)?;
                self.decisions
                    .get_mut(&id)
                    .ok_or(Problem::Missing)?
                    .executed = executed;
            }
            Command::ForgetDecision { id } => {
                self.decisions.remove(&id).ok_or(Problem::Missing)?;
            }
        }
        self.revision = next;
        Ok(())
    }

    pub fn search(&self, term: &str, cloud: bool) -> Vec<&str> {
        self.memories
            .values()
            .filter(|m| {
                m.confirmed
                    && !m.expired
                    && (!cloud || m.allow_cloud)
                    && (m.symbol.contains(term)
                        || m.versions.last().is_some_and(|v| v.text.contains(term)))
            })
            .filter_map(|m| m.versions.last().map(|v| v.text.as_str()))
            .collect()
    }
}

#[derive(Serialize)]
pub struct Review {
    pub sessions: usize,
    pub through: NaiveDate,
    pub gain: f64,
    pub drawdown: f64,
    pub relative: Option<f64>,
}

/// Calendar-aligned completed sessions after the decision date. Stop at the first missing close.
pub fn review(entry: &Decision, sessions: &[(NaiveDate, Option<f64>, Option<f64>)]) -> Vec<Review> {
    let Some(start) = DateTime::from_timestamp(entry.frame, 0) else {
        return vec![];
    };
    let mut previous = start.date_naive();
    let mut results = Vec::new();
    let mut marks = vec![entry.price];
    for &(date, price, benchmark) in sessions {
        if date <= start.date_naive() {
            continue;
        }
        let Some(v) = price.filter(|p| p.is_finite() && *p > 0.) else {
            break;
        };
        if date <= previous {
            break;
        }
        previous = date;
        let n = marks.len();
        marks.push(v);
        if entry.windows.contains(&n) {
            let gain = v / entry.price - 1.;
            let Some(worst) = drawdown(&marks) else {
                break;
            };
            results.push(Review {
                sessions: n,
                through: date,
                gain,
                drawdown: worst,
                relative: benchmark
                    .filter(|p| *p > 0.)
                    .zip(entry.benchmark)
                    .map(|(b, a)| gain - (b / a - 1.)),
            });
        }
    }
    results
}
