#![forbid(unsafe_code)]
//! No broker dependency. Only declarative, schema-checked daily rules reach the simulator.
use enhance_engine::{
    ledger::Kind,
    market::{Bar, Series},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

mod author;
pub use author::compose;
mod simulation;
pub use simulation::*;

pub const DRAFT: &str = include_str!("../../../strategies/vix_risk_control.json");
pub const SCHEMA: &str = include_str!("../../../schemas/strategy.schema.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Problem {
    Phrase,
    Schema,
    Duplicate,
    Cycle,
    UnknownInput,
    History,
    Future,
    Unsupported,
    InvalidCapital,
    ReviewRequired,
    MissingLimits,
}

type Result<T> = std::result::Result<T, Problem>;
#[derive(Deserialize, Debug)]
struct Node {
    op: String,
    symbol: Option<String>,
    input: Option<String>,
    period: Option<usize>,
}
#[derive(Deserialize, Debug)]
struct Rule {
    id: String,
    when: BTreeMap<String, Vec<BTreeMap<String, [Value; 2]>>>,
    then: Target,
}
#[derive(Deserialize, Clone, Debug)]
struct Target {
    action: String,
    weight: f64,
}

#[derive(Deserialize, Debug)]
struct Requirements {
    min_bars: usize,
}
#[derive(Deserialize, Debug)]
struct Universe {
    asset_types: Vec<String>,
}

#[derive(Deserialize, Debug)]
struct Risk {
    exit_drawdown: Option<f64>,
}
#[derive(Deserialize, Debug)]
struct Definition {
    risk: Risk,
    id: String,
    version: String,
    universe: Universe,
    indicators: BTreeMap<String, Node>,
    rules: Vec<Rule>,
    requirements: Requirements,
}

#[derive(Debug)]
pub struct Strategy {
    definition: Definition,
    order: Vec<String>,
}

fn visit(
    name: &str,
    nodes: &BTreeMap<String, Node>,
    active: &mut BTreeSet<String>,
    order: &mut Vec<String>,
) -> Result<()> {
    if order.iter().any(|k| k == name) {
        return Ok(());
    }
    if !active.insert(name.to_owned()) {
        return Err(Problem::Cycle);
    }
    let node = nodes.get(name).ok_or(Problem::UnknownInput)?;
    if let Some(parent) = &node.input {
        visit(parent, nodes, active, order)?;
    }
    active.remove(name);
    order.push(name.into());
    Ok(())
}

impl Strategy {
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.len() > 65_536 {
            return Err(Problem::Schema);
        }
        static SCHEMA_CHECK: OnceLock<jsonschema::Validator> = OnceLock::new();
        let value: Value = serde_json::from_str(raw).map_err(|_| Problem::Schema)?;
        let validator = SCHEMA_CHECK.get_or_init(|| {
            jsonschema::validator_for(&serde_json::from_str(SCHEMA).expect("compiled schema"))
                .expect("strategy schema")
        });
        if !validator.is_valid(&value) {
            return Err(Problem::Schema);
        }
        let definition: Definition = serde_json::from_value(value).map_err(|_| Problem::Schema)?;
        let mut order = vec![];
        let mut active = BTreeSet::new();
        for name in definition.indicators.keys() {
            visit(name, &definition.indicators, &mut active, &mut order)?;
        }
        let mut ids = BTreeSet::new();
        for rule in &definition.rules {
            if !ids.insert(&rule.id) {
                return Err(Problem::Duplicate);
            }
            for pair in rule.when.values().flatten().flat_map(|v| v.values()) {
                for item in pair {
                    if let Some(name) = item["ref"].as_str() {
                        if !definition.indicators.contains_key(name) {
                            return Err(Problem::UnknownInput);
                        }
                    }
                }
            }
        }
        Ok(Self { definition, order })
    }

    pub fn version(&self) -> (&str, &str) {
        (&self.definition.id, &self.definition.version)
    }

    pub fn prepare<'a>(
        &self,
        series: &'a Series,
        symbol: &str,
        kind: Kind,
    ) -> Result<Prepared<'a>> {
        let asset_type = match kind {
            Kind::Stock => "stock",
            Kind::Etf => "etf",
            Kind::Option => return Err(Problem::Unsupported),
        };
        if !self
            .definition
            .universe
            .asset_types
            .iter()
            .any(|t| t == asset_type)
        {
            return Err(Problem::Unsupported);
        }
        let bars = series.get(symbol).ok_or(Problem::History)?;
        let min = self.definition.requirements.min_bars;
        if bars.len() < min
            || bars.len() > 10000
            || bars.iter().any(|b| !b.valid())
            || bars.windows(2).any(|w| w[0].day >= w[1].day)
        {
            return Err(Problem::History);
        }
        let mut columns = BTreeMap::<String, Vec<Option<f64>>>::new();
        for key in &self.order {
            let node = &self.definition.indicators[key];
            let column = if let Some(input) = &node.input {
                let prior = &columns[input];
                let period = node.period.ok_or(Problem::Schema)?;
                rolling(prior, period, &node.op)?
            } else {
                let ticker = node.symbol.as_deref().ok_or(Problem::Schema)?;
                let source = if ticker == "$symbol" { symbol } else { ticker };
                // A same-day US close must never be used before an Asian market signal.
                if symbol.ends_with(".HK") && source.ends_with(".US") {
                    return Err(Problem::Future);
                }
                let data = series.get(source).ok_or(Problem::History)?;
                if data.iter().any(|b| !b.valid()) || data.windows(2).any(|p| p[0].day >= p[1].day)
                {
                    return Err(Problem::History);
                }
                aligned(bars, data)
                    .map(|entry| {
                        let row = entry.ok_or(Problem::History)?;
                        Ok(Some(match node.op.as_str() {
                            "close" => row.close,
                            "open" => row.open,
                            "low" => row.low,
                            "high" => row.high,
                            "volume" => row.volume.ok_or(Problem::History)?,
                            _ => return Err(Problem::Schema),
                        }))
                    })
                    .collect::<Result<Vec<_>>>()?
            };
            if column[min - 1..].iter().any(Option::is_none) {
                return Err(Problem::History);
            }
            columns.insert(key.clone(), column);
        }
        let mut signals = vec![None; bars.len()];
        // Bind JSON operands once per rule rather than doing lookups on each session.
        let operand = |value: &Value| -> Result<Operand<'_>> {
            if let Some(n) = value.as_f64() {
                return Ok(Operand::Number(n));
            }
            let key = value["ref"].as_str().ok_or(Problem::Schema)?;
            Ok(Operand::Column(
                columns.get(key).ok_or(Problem::UnknownInput)?,
            ))
        };
        for rule in &self.definition.rules {
            let (group, tests) = rule.when.first_key_value().ok_or(Problem::Schema)?;
            let all = group == "all";
            let mut checks = Vec::with_capacity(tests.len());
            for comparison in tests {
                let (op, pair) = comparison.first_key_value().ok_or(Problem::Schema)?;
                checks.push((op.as_str(), operand(&pair[0])?, operand(&pair[1])?));
            }
            for (day, signal) in signals.iter_mut().enumerate().skip(min - 1) {
                if signal.is_some() {
                    continue;
                }
                let mut matches = all;
                for (op, left, right) in &checks {
                    let (l, r) = (left.at(day)?, right.at(day)?);
                    let pass = match *op {
                        "lt" => l < r,
                        "gt" => l > r,
                        "lte" => l <= r,
                        "gte" => l >= r,
                        _ => return Err(Problem::Schema),
                    };
                    if pass != all {
                        matches = pass;
                        break;
                    }
                }
                if matches {
                    *signal = Some((rule.id.clone(), rule.then.clone()));
                }
            }
        }
        let benchmark = series.get(".NDX.US").and_then(|data| {
            if data.windows(2).any(|p| p[0].day >= p[1].day) || data.iter().any(|b| !b.valid()) {
                return None;
            }
            aligned(bars, data)
                .map(|row| row.map(|b| b.close))
                .collect::<Option<Vec<_>>>()
        });
        Ok(Prepared {
            bars,
            signals,
            start: min - 1,
            exit_drawdown: self.definition.risk.exit_drawdown,
            benchmark,
        })
    }
}

enum Operand<'a> {
    Number(f64),
    Column(&'a [Option<f64>]),
}
impl Operand<'_> {
    fn at(&self, i: usize) -> Result<f64> {
        match self {
            Self::Number(n) => Ok(*n),
            Self::Column(values) => values[i].ok_or(Problem::History),
        }
    }
}

// Both series are strictly chronological. Never carry yesterday's value across a gap.
fn aligned<'a>(days: &'a [Bar], source: &'a [Bar]) -> impl Iterator<Item = Option<&'a Bar>> + 'a {
    let mut rows = source.iter().peekable();
    days.iter().map(move |bar| {
        while rows.next_if(|v| v.day < bar.day).is_some() {}
        rows.next_if(|v| v.day == bar.day)
    })
}

fn rolling(values: &[Option<f64>], period: usize, op: &str) -> Result<Vec<Option<f64>>> {
    let mut out = vec![None; values.len()];
    let start = values
        .iter()
        .position(Option::is_some)
        .ok_or(Problem::History)?;
    let data: Vec<_> = values[start..]
        .iter()
        .copied()
        .collect::<Option<Vec<_>>>()
        .ok_or(Problem::History)?;
    if data.len() < period {
        return Err(Problem::History);
    }
    match op {
        "lag" => out[start + period..].copy_from_slice(&values[start..values.len() - period]),
        "sma" | "ema" => {
            let mut avg = data[..period].iter().sum::<f64>() / period as f64;
            for i in period - 1..data.len() {
                if i >= period {
                    if op == "sma" {
                        avg += (data[i] - data[i - period]) / period as f64;
                    } else {
                        avg += (data[i] - avg) * 2. / (period as f64 + 1.);
                    }
                }
                out[start + i] = Some(avg);
            }
        }
        "rsi" => {
            let (mut gain, mut loss) = (0., 0.);
            for i in 1..data.len() {
                let change = data[i] - data[i - 1];
                let n = period.min(i) as f64;
                gain += (change.max(0.) - gain) / n;
                loss += ((-change).max(0.) - loss) / n;
                if i >= period && gain + loss > 0. {
                    out[start + i] = Some(100. * gain / (gain + loss));
                }
            }
        }
        _ => return Err(Problem::Schema),
    }
    Ok(out)
}
