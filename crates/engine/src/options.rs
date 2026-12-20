//! Piecewise-linear expiry analysis. Prices use a consistent currency unit.
//! Each expiry is independent. Deliverables come from explicit contract terms.
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Right {
    Call,
    Put,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Greeks {
    pub delta: f64,
    pub gamma: f64,
    pub theta: f64,
    pub vega: f64,
    pub rho: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub symbol: String,
    pub right: Right,
    pub contracts: i32,
    pub expiry: NaiveDate,
    pub strike: f64,
    pub paid: f64,
    pub multiplier: f64,
    pub shares: f64,
    pub cash: f64,
    pub american: bool,
    pub greeks: Option<Greeks>,
    pub group: Option<String>,
}

impl Leg {
    fn direction(&self) -> f64 {
        if self.right == Right::Call {
            1.
        } else {
            -1.
        }
    }
    fn obligation(&self) -> f64 {
        self.strike * self.multiplier - self.cash
    }
    fn kink(&self) -> f64 {
        self.obligation() / self.shares
    }
    fn value(&self, price: f64) -> f64 {
        let intrinsic = ((price * self.shares - self.obligation()) * self.direction()).max(0.);
        (intrinsic - self.paid * self.multiplier) * self.contracts as f64
    }
    fn valid(&self) -> bool {
        !self.symbol.is_empty()
            && self.contracts != 0
            && self.contracts.unsigned_abs() <= 1_000_000
            && [self.strike, self.multiplier, self.shares]
                .iter()
                .all(|v| *v >= 0.000001 && *v <= 1e10)
            && [self.paid, self.cash]
                .iter()
                .all(|v| *v >= 0. && *v <= 1e10)
            && self.obligation() > 0.
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub underlying: String,
    pub as_of: NaiveDate,
    pub price: f64,
    pub held: f64,
    pub stock_cost: f64,
    pub reserved_cash: f64,
    pub ex_dividend: Option<NaiveDate>,
    pub legs: Vec<Leg>,
    pub confirmed: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Problem {
    MissingTerms,
    ConfirmGroup,
    Expired,
}

#[derive(Serialize, Debug)]
pub struct Assignment {
    pub symbol: String,
    pub shares: f64,
    pub cash: f64,
    pub early: bool,
    pub urgent: bool,
}

#[derive(Serialize, Debug)]
pub struct Expiry {
    pub date: NaiveDate,
    pub days: i64,
    pub premium: f64,
    pub breakevens: Vec<f64>,
    pub best: Option<f64>,
    pub worst: Option<f64>,
    pub uncovered_shares: f64,
    pub unreserved_cash: f64,
    pub assignments: Vec<Assignment>,
    pub spot_result: f64,
    pub curve: Vec<[f64; 2]>,
}

#[derive(Serialize, Debug)]
pub struct Analysis {
    pub shape: &'static str,
    pub expiries: Vec<Expiry>,
    pub net: Option<Greeks>,
    pub conditional: bool,
    pub surface: Option<[[f64; 5]; 5]>,
}

fn shape(legs: &[&Leg], held: f64, cash: f64) -> &'static str {
    let same = |l: &Leg| {
        l.right == legs[0].right
            && l.expiry == legs[0].expiry
            && l.multiplier == legs[0].multiplier
            && l.shares == legs[0].shares
    };
    match legs {
        [a] => match (a.right, a.contracts > 0) {
            (Right::Call, true) => "买入看涨",
            (Right::Put, true) if held >= a.shares * a.contracts as f64 => "保护性看跌",
            (Right::Put, true) => "买入看跌",
            (Right::Call, false) if held >= a.shares * (-a.contracts) as f64 => "备兑看涨",
            (Right::Call, false) => "卖出看涨",
            (Right::Put, false) if cash >= a.obligation() * (-a.contracts) as f64 => {
                "现金担保卖出看跌"
            }
            (Right::Put, false) => "卖出看跌",
        },
        [a, b]
            if a.right == b.right
                && a.contracts == -b.contracts
                && a.multiplier == b.multiplier
                && a.shares == b.shares =>
        {
            match (a.expiry == b.expiry, a.kink() == b.kink()) {
                (true, false) => "垂直价差",
                (false, true) => "日历价差",
                (false, false) => "对角价差",
                _ => "对冲腿",
            }
        }
        [a, b]
            if a.expiry == b.expiry
                && a.contracts == b.contracts
                && a.right != b.right
                && a.shares == b.shares =>
        {
            if a.kink() == b.kink() {
                "跨式组合"
            } else if a.right == Right::Put {
                "宽跨式组合"
            } else {
                "其他组合"
            }
        }
        [a, b, c]
            if same(b)
                && same(c)
                && a.contracts == c.contracts
                && b.contracts == -2 * a.contracts
                && a.kink() < b.kink()
                && (a.kink() + c.kink() - 2. * b.kink()).abs() < 1e-7 =>
        {
            "蝶式组合"
        }
        [a, b, c, d]
            if same(b)
                && a.right == Right::Put
                && c.right == Right::Call
                && d.right == Right::Call
                && legs
                    .iter()
                    .all(|l| l.expiry == a.expiry && l.shares == a.shares)
                && legs.windows(2).all(|pair| pair[0].kink() < pair[1].kink())
                && a.contracts == d.contracts
                && b.contracts == c.contracts
                && a.contracts == -b.contracts =>
        {
            "铁鹰组合"
        }
        _ => "其他组合",
    }
}

impl Book {
    pub fn analyze(&self) -> Result<Analysis, Problem> {
        if self.underlying.trim().is_empty()
            || self.legs.is_empty()
            || self.legs.len() > 64
            || ![self.price, self.held, self.stock_cost, self.reserved_cash]
                .iter()
                .all(|v| *v >= 0. && *v <= 1e12)
            || self.price == 0.
            || self.legs.iter().any(|l| !l.valid())
        {
            return Err(Problem::MissingTerms);
        }
        if self.legs.iter().any(|l| l.expiry < self.as_of) {
            return Err(Problem::Expired);
        }
        let group = &self.legs[0].group;
        let linked = group.as_ref().is_some_and(|g| !g.trim().is_empty())
            && self.legs.iter().all(|l| l.group == *group);
        if !self.confirmed && (self.held > 0. || (self.legs.len() > 1 && !linked)) {
            return Err(Problem::ConfirmGroup);
        }
        let mut sorted: Vec<_> = self.legs.iter().collect();
        sorted.sort_by(|a, b| a.kink().total_cmp(&b.kink()));
        let mut dates = BTreeMap::<NaiveDate, Vec<&Leg>>::new();
        for leg in &sorted {
            dates.entry(leg.expiry).or_default().push(leg);
        }
        let conditional = dates.len() > 1;
        let expiries = dates
            .into_iter()
            .map(|(date, legs)| self.expiry(date, &legs, conditional))
            .collect();
        let net = sorted.iter().try_fold(
            Greeks {
                delta: self.held,
                gamma: 0.,
                theta: 0.,
                vega: 0.,
                rho: 0.,
            },
            |mut sum, l| {
                let g = l.greeks?;
                let units = l.multiplier * l.contracts as f64;
                sum.delta += g.delta * units;
                sum.gamma += g.gamma * units;
                sum.theta += g.theta * units;
                sum.vega += g.vega * units;
                sum.rho += g.rho * units;
                Some(sum)
            },
        );
        // Local Taylor approximation. Vega is quoted per volatility point.
        let surface = net.map(|s| {
            std::array::from_fn(|i| {
                let change = self.price * (i as f64 - 2.) * 0.025;
                std::array::from_fn(|j| {
                    s.delta * change
                        + s.gamma * change * change / 2.
                        + s.vega * (j as f64 - 2.) * 2.
                })
            })
        });
        Ok(Analysis {
            surface,
            shape: shape(&sorted, self.held, self.reserved_cash),
            expiries,
            net,
            conditional,
        })
    }

    fn expiry(&self, date: NaiveDate, legs: &[&Leg], conditional: bool) -> Expiry {
        let days = (date - self.as_of).num_days();
        let held = if conditional { 0. } else { self.held };
        let payoff =
            |s: f64| held * (s - self.stock_cost) + legs.iter().map(|l| l.value(s)).sum::<f64>();
        let premium = -legs
            .iter()
            .map(|l| l.paid * l.multiplier * l.contracts as f64)
            .sum::<f64>();
        let mut strikes = vec![0.];
        let mut slope = held;
        let mut calls = 0.;
        let mut puts = 0.;
        let mut assignments = Vec::new();
        for l in legs {
            strikes.push(l.kink());
            if l.right == Right::Call {
                slope += l.shares * l.contracts as f64;
            }
            if l.contracts < 0 {
                let shares = l.shares * l.direction() * l.contracts as f64;
                let cash = -l.obligation() * l.direction() * l.contracts as f64;
                if shares < 0. {
                    calls -= shares;
                } else {
                    puts -= cash;
                }
                let dividend = self
                    .ex_dividend
                    .is_some_and(|d| d >= self.as_of && d <= date);
                assignments.push(Assignment {
                    symbol: l.symbol.clone(),
                    shares,
                    cash,
                    early: l.american,
                    urgent: l.american && (days <= 7 || (dividend && l.right == Right::Call)),
                });
            }
        }
        strikes.dedup();
        let mut roots = Vec::new();
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for &price in &strikes {
            let v = payoff(price);
            min = min.min(v);
            max = max.max(v);
        }
        for pair in strikes.windows(2) {
            let a = payoff(pair[0]);
            let b = payoff(pair[1]);
            if a.abs() < 1e-8 {
                roots.push(pair[0]);
            }
            if a * b < 0. && a.abs() >= 1e-8 && b.abs() >= 1e-8 {
                roots.push(pair[0] - a * (pair[1] - pair[0]) / (b - a));
            }
        }
        let last = *strikes.last().unwrap();
        let final_value = payoff(last);
        if final_value.abs() < 1e-8 {
            roots.push(last);
        } else if slope.abs() > 1e-8 && slope * final_value < 0. {
            roots.push(last - final_value / slope);
        }
        let bound = last.max(self.price).max(*roots.last().unwrap_or(&0.)) * 1.25;
        strikes.extend([self.price, bound]);
        strikes.extend(roots.iter().copied());
        strikes.extend((1..80).map(|n| n as f64 * bound / 80.));
        strikes.sort_by(f64::total_cmp);
        strikes.dedup();
        Expiry {
            date,
            days,
            premium,
            breakevens: roots,
            best: (slope <= 1e-8).then_some(max),
            worst: (slope >= -1e-8).then_some(min),
            uncovered_shares: (calls - held).max(0.),
            unreserved_cash: (puts - self.reserved_cash).max(0.),
            assignments,
            spot_result: payoff(self.price),
            curve: strikes.into_iter().map(|x| [x, payoff(x)]).collect(),
        }
    }
}
