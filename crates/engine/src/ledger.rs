//! Values and cash movements are in minor units of one reporting currency.
//! Each interval is open at its start and closed at its end.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Kind {
    Stock,
    Etf,
    Option,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Holding {
    /// Reporting currency units per unit of native currency, scaled by 1e9.
    #[serde(default)]
    pub conversion: Option<Conversion>,
    pub symbol: String,
    pub kind: Kind,
    pub units: String,
    pub value: Option<i64>,
    /// Aggregate basis, unaffected by splits.
    pub basis: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Conversion {
    pub native: String,
    pub rate_nano: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub at: i64,
    pub currency: String,
    pub net: i64,
    pub cash: i64,
    pub buying_power: Option<i64>,
    pub positions: Vec<Holding>,
    pub complete_marks: bool,
    pub benchmark: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Movement {
    Principal,
    Income,
    Fee,
    Fx,
    /// Signed cash paid to acquire an asset. Positive for buys.
    Trade(Kind),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Flow {
    pub at: i64,
    pub movement: Movement,
    pub amount: i64,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attribution {
    pub change: i128,
    pub principal: i128,
    pub investment: i128,
    pub equity: Option<i128>,
    pub options: Option<i128>,
    pub income: i128,
    pub fees: i128,
    pub fx: i128,
    pub translation: i128,
    pub residual: i128,
    pub official_difference: Option<i128>,
}

fn marks(s: &Snapshot, options: bool) -> Option<i128> {
    s.positions
        .iter()
        .filter(|p| (p.kind == Kind::Option) == options)
        .map(|p| p.value.map(i128::from))
        .sum()
}

#[derive(Debug, PartialEq, Eq)]
pub enum LedgerError {
    Currency,
    Interval,
    IncompleteCashBook,
    InconsistentMarks,
}

/// Revalue the opening notional at closing rates. Price effects use closing FX.
/// Only paired, same-currency holdings with known positive rates can contribute.
fn translation(start: &Snapshot, end: &Snapshot, option: bool) -> i128 {
    start
        .positions
        .iter()
        .filter(|p| (p.kind == Kind::Option) == option)
        .filter_map(|p| {
            let rate = p.conversion.as_ref()?;
            let closing = end
                .positions
                .iter()
                .find(|v| v.symbol == p.symbol && v.kind == p.kind)?
                .conversion
                .as_ref()?;
            if rate.native != closing.native || rate.rate_nano <= 0 || closing.rate_nano <= 0 {
                return None;
            }
            let scale = i128::from(rate.rate_nano);
            let numerator = i128::from(p.value?) * i128::from(closing.rate_nano - rate.rate_nano);
            Some((numerator + numerator.signum() * (scale / 2)) / scale)
        })
        .sum()
}

pub fn reconcile(
    start: &Snapshot,
    end: &Snapshot,
    book: Option<&[Flow]>,
    official: Option<i64>,
) -> Result<Attribution, LedgerError> {
    if start.currency != end.currency || start.currency.is_empty() {
        return Err(LedgerError::Currency);
    }
    if end.at <= start.at {
        return Err(LedgerError::Interval);
    }
    let mut report = Attribution {
        change: i128::from(end.net) - i128::from(start.net),
        ..Default::default()
    };
    let mut buys = [0_i128; 2];
    for flow in book
        .ok_or(LedgerError::IncompleteCashBook)?
        .iter()
        .filter(|f| f.at > start.at && f.at <= end.at)
    {
        let value = i128::from(flow.amount);
        match flow.movement {
            Movement::Principal => report.principal += value,
            Movement::Income => report.income += value,
            Movement::Fee => report.fees += value,
            Movement::Fx => report.fx += value,
            Movement::Trade(kind) => buys[usize::from(kind == Kind::Option)] += value,
        }
    }
    report.investment = report.change - report.principal;
    if start.complete_marks && end.complete_marks {
        let equity_fx = translation(start, end, false);
        let option_fx = translation(start, end, true);
        report.translation = equity_fx + option_fx;
        report.fx += report.translation;
        report.equity = marks(end, false)
            .zip(marks(start, false))
            .map(|(b, a)| b - a - buys[0] - equity_fx);
        report.options = marks(end, true)
            .zip(marks(start, true))
            .map(|(b, a)| b - a - buys[1] - option_fx);
    }
    report.residual = report.investment
        - report.income
        - report.fees
        - report.fx
        - report.equity.unwrap_or_default()
        - report.options.unwrap_or_default();
    report.official_difference = official.map(|v| report.investment - i128::from(v));
    Ok(report)
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct History {
    pub snapshots: Vec<Snapshot>,
    /// None means flows have not been retrieved. An empty book is authoritative.
    pub book: Option<Vec<Flow>>,
    #[serde(default)]
    pub missing_book_at: Vec<i64>,
    pub last_visit: Option<i64>,
    pub last_close: Option<i64>,
}

impl History {
    pub fn append(&mut self, snapshot: Snapshot) -> Result<(), LedgerError> {
        if snapshot.currency.is_empty() {
            return Err(LedgerError::Currency);
        }
        if snapshot
            .positions
            .iter()
            .any(|p| p.symbol.trim().is_empty())
            || snapshot
                .benchmark
                .is_some_and(|v| !v.is_finite() || v <= 0.)
        {
            return Err(LedgerError::InconsistentMarks);
        }
        if let Some(last) = self.snapshots.last() {
            if snapshot.at <= last.at {
                return Err(LedgerError::Interval);
            }
            if snapshot.currency != last.currency {
                return Err(LedgerError::Currency);
            }
        }
        self.snapshots.push(snapshot);
        Ok(())
    }

    pub fn interval(&self, start: i64, end: i64) -> Result<Attribution, LedgerError> {
        let get = |at: i64| {
            self.snapshots
                .binary_search_by_key(&at, |s| s.at)
                .ok()
                .map(|i| &self.snapshots[i])
                .ok_or(LedgerError::Interval)
        };
        if self
            .missing_book_at
            .iter()
            .any(|at| *at > start && *at <= end)
        {
            return Err(LedgerError::IncompleteCashBook);
        }
        reconcile(get(start)?, get(end)?, self.book.as_deref(), None)
    }
}
