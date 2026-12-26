use super::*;
use chrono::NaiveDate;
use enhance_engine::risk::drawdown;

pub struct Prepared<'a> {
    pub(super) bars: &'a [Bar],
    pub(super) exit_drawdown: Option<f64>,
    pub(super) signals: Vec<Option<(String, Target)>>,
    pub(super) start: usize,
    pub(super) benchmark: Option<Vec<f64>>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub capital: f64,
    pub initial_weight: f64,
    pub commission_bps: f64,
    pub slippage_bps: f64,
}

impl Config {
    fn valid(&self) -> bool {
        (1.0..=1e12).contains(&self.capital)
            && (0.0..=1.).contains(&self.initial_weight)
            && [self.commission_bps, self.slippage_bps]
                .iter()
                .all(|x| (0.0..=1000.).contains(x))
    }
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct Fill {
    pub rule: String,
    pub signal_day: NaiveDate,
    pub fill_day: NaiveDate,
    pub units: f64,
    pub price: f64,
    pub fee: f64,
    pub rebuilt: bool,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct Run {
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub equity: Vec<f64>,
    pub hold: Vec<f64>,
    pub index: Option<Vec<f64>>,
    pub fills: Vec<Fill>,
    pub total_return: f64,
    pub hold_return: f64,
    pub benchmark_return: Option<f64>,
    pub drawdown: f64,
    pub cash: f64,
    pub units: f64,
    pub pending: Option<String>,
    pub exit_signal: Option<NaiveDate>,
}

#[derive(Debug, Serialize)]
pub struct Study {
    pub full: Run,
    pub train: Option<Run>,
    pub test: Option<Run>,
    pub rolling: Vec<Run>,
    pub higher_cost: Run,
    pub higher_slippage: Run,
    pub smaller_target: Run,
}

impl Prepared<'_> {
    pub fn backtest(&self, config: Config) -> Result<Run> {
        self.replay(config, self.start, self.bars.len(), 1., None)
    }

    pub fn paper(
        &self,
        config: Config,
        approved: bool,
        activation: NaiveDate,
        previous: NaiveDate,
    ) -> Result<Run> {
        if !approved {
            return Err(Problem::ReviewRequired);
        }
        let start = self.bars.partition_point(|b| b.day < activation);
        if start < self.start || self.bars.get(start).is_none_or(|b| b.day != activation) {
            return Err(Problem::History);
        }
        self.replay(config, start, self.bars.len(), 1., Some(previous))
    }

    pub fn study(&self, config: Config) -> Result<Study> {
        let full = self.backtest(config)?;
        let n = self.bars.len() - self.start;
        let mid = self.start + n * 7 / 10;
        let (train, test) = if n >= 20 {
            (
                Some(self.replay(config, self.start, mid, 1., None)?),
                Some(self.replay(config, mid, self.bars.len(), 1., None)?),
            )
        } else {
            (None, None)
        };
        let mut rolling = Vec::new();
        // Freeze the parameters after the first 60 observed sessions, then replay disjoint 20-day windows.
        let mut from = self.start + 60;
        while from + 20 <= self.bars.len() {
            rolling.push(self.replay(config, from, from + 20, 1., None)?);
            from += 20;
        }
        let higher_cost = self.backtest(Config {
            commission_bps: (config.commission_bps * 2. + 1.).min(1000.),
            ..config
        })?;
        let higher_slippage = self.backtest(Config {
            slippage_bps: (config.slippage_bps * 2. + 1.).min(1000.),
            ..config
        })?;
        let smaller_target = self.replay(config, self.start, self.bars.len(), 0.9, None)?;
        Ok(Study {
            full,
            train,
            test,
            rolling,
            higher_cost,
            higher_slippage,
            smaller_target,
        })
    }

    fn replay(
        &self,
        config: Config,
        start: usize,
        end: usize,
        scale: f64,
        previous: Option<NaiveDate>,
    ) -> Result<Run> {
        if !config.valid() {
            return Err(Problem::InvalidCapital);
        }
        let bars = &self.bars[start..end];
        let first = bars.first().ok_or(Problem::History)?;
        let mut units = config.capital * config.initial_weight / first.close;
        let mut cash = config.capital * (1. - config.initial_weight);
        let original = (units, cash);
        let fee_rate = config.commission_bps / 10000.;
        let slip = config.slippage_bps / 10000.;
        let mut equity = Vec::with_capacity(bars.len());
        let mut hold = Vec::with_capacity(bars.len());
        let mut fills = Vec::new();
        let mut peak = config.capital;
        let mut exit_signal = None;
        let mut pending: Option<(String, f64, NaiveDate)> = None;
        for (day, b) in bars.iter().enumerate() {
            if let Some((rule, quantity, signal_day)) = pending.take() {
                let price = b.open * (1. + quantity.signum() * slip);
                let amount = quantity.max(-units).min(cash / (price * (1. + fee_rate)));
                if amount.abs() > 1e-9 {
                    let fee = amount.abs() * price * fee_rate;
                    cash -= amount * price + fee;
                    units += amount;
                    if cash < -1e-3 || units < -1e-9 {
                        return Err(Problem::InvalidCapital);
                    }
                    cash = cash.max(0.);
                    fills.push(Fill {
                        rule,
                        signal_day,
                        fill_day: b.day,
                        units: amount,
                        price,
                        fee,
                        rebuilt: previous.is_some_and(|p| p < b.day && day + 1 < bars.len()),
                    });
                }
            }
            let net = cash + units * b.close;
            if !net.is_finite() || net <= 0. {
                return Err(Problem::InvalidCapital);
            }
            equity.push(net);
            hold.push(original.1 + original.0 * b.close);
            peak = peak.max(net);
            if self
                .exit_drawdown
                .is_some_and(|level| net <= peak * (1. - level))
            {
                exit_signal.get_or_insert(b.day);
            }
            // Once triggered at a close, flatten at the following open and stay in cash.
            if exit_signal.is_some() {
                if units > 1e-9 {
                    pending = Some(("drawdown_exit".into(), -units, b.day));
                }
            } else if let Some((id, target)) = &self.signals[day + start] {
                let delta = net * target.weight * scale / b.close - units;
                if delta.abs() > 1e-9 && (target.action == "target_weight" || delta < 0.) {
                    pending = Some((id.clone(), delta, b.day));
                }
            }
        }
        let index = self.benchmark.as_ref().map(|data| {
            data[start..end]
                .iter()
                .map(|v| v / data[start] * config.capital)
                .collect::<Vec<_>>()
        });
        let ret = |s: &Vec<f64>| s[s.len() - 1] / config.capital - 1.;
        Ok(Run {
            first: first.day,
            last: bars[bars.len() - 1].day,
            total_return: ret(&equity),
            hold_return: ret(&hold),
            benchmark_return: index.as_ref().map(ret),
            drawdown: drawdown(&equity).ok_or(Problem::History)?,
            cash,
            units,
            equity,
            hold,
            index,
            fills,
            pending: pending.map(|p| p.0),
            exit_signal,
        })
    }
}
