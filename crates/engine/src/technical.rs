use crate::market::Bar;
use chrono::NaiveDate;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Metrics {
    pub day: NaiveDate,
    pub close: f64,
    pub samples: usize,
    pub ma20: Option<f64>,
    pub ma60: Option<f64>,
    pub ema20: Option<f64>,
    pub macd: Option<[f64; 3]>,
    pub rsi: Option<f64>,
    pub atr: Option<f64>,
    pub bands: Option<[f64; 3]>,
    pub percentile: Option<f64>,
    pub support: Vec<Zone>,
    pub resistance: Vec<Zone>,
}

#[derive(Debug, Serialize)]
pub struct Zone {
    pub center: f64,
    pub lower: f64,
    pub upper: f64,
    pub touches: usize,
    pub last: NaiveDate,
    pub score: f64,
    pub touched: bool,
    pub broken: bool,
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}
pub fn sma(values: &[f64], period: usize) -> Option<f64> {
    if period == 0 || period > values.len() {
        return None;
    }
    Some(mean(&values[values.len() - period..]))
}
fn ema(values: &[f64], period: usize, alpha: f64) -> Vec<f64> {
    if values.len() < period {
        return Vec::new();
    }
    let mut average = mean(&values[..period]);
    let mut out = vec![average];
    for &v in &values[period..] {
        average += alpha * (v - average);
        out.push(average);
    }
    out
}

pub fn percentile(values: &[f64]) -> Option<f64> {
    let sample = &values[values.len().saturating_sub(252)..];
    if sample.len() < 60 || sample.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let last = sample.last()?;
    let below = sample.iter().filter(|v| *v < last).count();
    let equal = sample.iter().filter(|v| *v == last).count();
    Some((below as f64 + 0.5 * equal as f64) / sample.len() as f64)
}

fn wilder(v: &[f64]) -> Option<f64> {
    ema(v, 14, 1. / 14.).last().copied()
}

pub fn indicators(bars: &[Bar], price_only: bool, tick: Option<f64>) -> Option<Metrics> {
    if bars.iter().any(|v| !v.valid()) || bars.windows(2).any(|w| w[1].day <= w[0].day) {
        return None;
    }
    let bars = &bars[bars.len().saturating_sub(252)..];
    let last = bars.last()?;
    let values: Vec<_> = bars.iter().map(|b| b.close).collect();
    let ma20 = sma(&values, 20);
    let bands = ma20.map(|avg| {
        let std = (values[values.len() - 20..]
            .iter()
            .map(|v| (v - avg).powi(2))
            .sum::<f64>()
            / 20.)
            .sqrt();
        [avg - 2. * std, avg, avg + 2. * std]
    });
    let mut tr = vec![bars[0].high - bars[0].low];
    let mut up = Vec::new();
    let mut down = Vec::new();
    for w in bars.windows(2) {
        let gap = w[1].close - w[0].close;
        up.push(gap.max(0.));
        down.push((-gap).max(0.));
        tr.push(w[1].high.max(w[0].close) - w[1].low.min(w[0].close));
    }
    let atr = wilder(&tr);
    let rsi = wilder(&up).zip(wilder(&down)).and_then(|(u, d)| {
        if u + d > 0. {
            Some(100. * u / (u + d))
        } else {
            None
        }
    });
    let short = ema(&values, 12, 2. / 13.);
    let long = ema(&values, 26, 2. / 27.);
    let difference: Vec<f64> = short
        .into_iter()
        .skip(14)
        .zip(long)
        .map(|(a, b)| a - b)
        .collect();
    let signal = ema(&difference, 9, 0.2);
    let macd = difference
        .last()
        .zip(signal.last())
        .map(|(&a, &b)| [a, b, a - b]);
    let levels = |high| {
        atr.filter(|v| *v > 0. && bars.len() >= 60)
            .map(|a| zones(bars, a, high, price_only, tick))
            .unwrap_or_default()
    };
    Some(Metrics {
        day: last.day,
        close: last.close,
        samples: bars.len(),
        ma20,
        ma60: sma(&values, 60),
        ema20: ema(&values, 20, 2. / 21.).last().copied(),
        macd,
        rsi,
        atr,
        bands,
        percentile: percentile(&values),
        support: levels(false),
        resistance: levels(true),
    })
}

/// Only pivots with three completed sessions on both sides are eligible.
fn zones(bars: &[Bar], atr: f64, high: bool, price_only: bool, tick: Option<f64>) -> Vec<Zone> {
    let last = bars[bars.len() - 1].close;
    let previous = bars[bars.len() - 2].close;
    let typical = bars.iter().filter_map(|b| b.volume).sum::<f64>() / bars.len() as f64;
    let mut zones = Vec::<Zone>::new();
    let level = |b: &Bar| if high { b.high } else { b.low };
    for (i, w) in bars.windows(7).enumerate() {
        let price = level(&w[3]);
        if w.iter().enumerate().any(|(n, b)| {
            n != 3
                && if high {
                    level(b) >= price
                } else {
                    level(b) <= price
                }
        }) {
            continue;
        }
        let reversal = (price - w[6].close).abs() / atr;
        let volume = if price_only || typical <= 0. {
            0.
        } else {
            (w[3].volume.unwrap_or_default() / typical).min(3.)
        };
        let score =
            1. + (i + 4) as f64 / bars.len() as f64 + reversal.min(5.) * 0.3 + volume * 0.25;
        if let Some(z) = zones
            .iter_mut()
            .filter(|z| (z.center - price).abs() <= 0.5 * atr)
            .min_by(|a, b| {
                (a.center - price)
                    .abs()
                    .total_cmp(&(b.center - price).abs())
            })
        {
            z.touches += 1;
            z.center += (price - z.center) / z.touches as f64;
            z.score += score;
            z.last = w[3].day;
        } else {
            zones.push(Zone {
                center: price,
                lower: 0.,
                upper: 0.,
                touches: 1,
                last: w[3].day,
                score,
                touched: false,
                broken: false,
            });
        }
    }
    for z in &mut zones {
        z.lower = (z.center - 0.25 * atr).max(0.);
        z.upper = z.center + 0.25 * atr;
        z.touched = tick.is_some_and(|p| p >= z.lower && p <= z.upper);
        z.broken = if high {
            previous <= z.upper && last > z.upper
        } else {
            previous >= z.lower && last < z.lower
        };
    }
    zones.retain(|z| {
        z.broken
            || if high {
                z.upper >= last
            } else {
                z.lower <= last
            }
    });
    zones.sort_by(|a, b| {
        (a.center - last)
            .abs()
            .total_cmp(&(b.center - last).abs())
            .then_with(|| b.score.total_cmp(&a.score))
    });
    zones.truncate(3);
    zones
}
