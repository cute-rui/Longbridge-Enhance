//! Isolated synthetic history. Never merge this stream with connected data.
use crate::ledger::*;
use std::sync::OnceLock;

/// Shared fixtures are immutable. Editable workspaces own separate data.
pub fn shared_history() -> &'static History {
    static SAMPLE: OnceLock<History> = OnceLock::new();
    SAMPLE.get_or_init(history)
}

pub fn shared_series() -> &'static crate::market::Series {
    static SAMPLE: OnceLock<crate::market::Series> = OnceLock::new();
    SAMPLE.get_or_init(series)
}

pub fn history() -> History {
    let prices = [
        4210, 4235, 4212, 4256, 4261, 4280, 4274, 4260, 4220, 4236, 4260, 4248, 4275, 4310, 4330,
        4320, 4350, 4380, 4340, 4310, 4330, 4350, 4320, 4326, 4355, 4382, 4370, 4412, 4420, 4460,
    ];
    let mut history = History::default();
    let at = |i: i64| 1_735_776_000 + i * 86_400;
    let mut book = Vec::new();
    for (i, price) in prices.into_iter().enumerate() {
        let n = i as i64;
        let mut cash = 240_000;
        if i >= 18 {
            cash += 50_000;
        }
        if i == 18 {
            book.push(Flow {
                at: at(n),
                movement: Movement::Principal,
                amount: 50_000,
            });
        }
        if i == 29 {
            cash += 300;
            book.push(Flow {
                at: at(n),
                movement: Movement::Income,
                amount: 500,
            });
            book.push(Flow {
                at: at(n),
                movement: Movement::Fee,
                amount: -200,
            });
        }
        let positions = vec![
            Holding {
                conversion: None,
                symbol: "DEMO.US".into(),
                kind: Kind::Stock,
                units: "100".into(),
                value: Some(price * 100),
                basis: Some(410_000),
            },
            Holding {
                conversion: None,
                symbol: "INDEX.US".into(),
                kind: Kind::Etf,
                units: "50".into(),
                value: Some(275_000 + n * 100),
                basis: Some(280_000),
            },
            Holding {
                conversion: None,
                symbol: "DEMO-C".into(),
                kind: Kind::Option,
                units: "1".into(),
                value: Some(12_000 + (price - 4200) * 10),
                basis: Some(12500),
            },
        ];
        let net = cash + positions.iter().filter_map(|p| p.value).sum::<i64>();
        history.snapshots.push(Snapshot {
            at: at(n),
            currency: "USD".into(),
            cash,
            net,
            buying_power: Some(cash),
            complete_marks: true,
            positions,
            benchmark: Some(100. + (n as f64) * 0.09 + (n as f64 * 0.8).sin() * 0.35),
        });
    }
    history.last_visit = Some(at(26));
    history.last_close = Some(at(28));
    history.book = Some(book);
    history
}

/// Deterministic synthetic market history, ending at the last demonstration snapshot.
pub fn series() -> crate::market::Series {
    use crate::market::{Bar, Series};
    use chrono::{DateTime, Datelike, Days};
    let mut series = Series::new();
    let history = history();
    let end = DateTime::from_timestamp(history.snapshots.last().unwrap().at, 0)
        .unwrap()
        .date_naive();
    for (name, base) in [
        ("DEMO.US", 42.),
        ("INDEX.US", 55.),
        (".NDX.US", 100.),
        (".SPX.US", 105.),
        (".VIX.US", 22.),
    ] {
        let mut prior = base;
        let mut bars = Vec::new();
        for i in 0..700 {
            let day = end - Days::new(699 - i);
            if day.weekday().number_from_monday() > 5 {
                continue;
            }
            let n = i as f64;
            let mut close = if name == ".VIX.US" {
                base + 7. * (n / 13.).sin()
            } else {
                base * (0.82 + n / 3500. + 0.055 * (n / 16. + base).sin() + 0.014 * (n / 3.).cos())
            };
            if let Some(frame) = history
                .snapshots
                .iter()
                .find(|s| DateTime::from_timestamp(s.at, 0).unwrap().date_naive() == day)
            {
                if name == ".NDX.US" {
                    close = frame.benchmark.unwrap();
                }
                if let Some(p) = frame.positions.iter().find(|p| p.symbol == name) {
                    close = p.value.unwrap() as f64 / 100. / p.units.parse::<f64>().unwrap();
                }
            }
            bars.push(Bar {
                day,
                open: prior,
                high: close.max(prior) * 1.012,
                low: close.min(prior) * 0.987,
                close,
                volume: if name.starts_with('.') {
                    None
                } else {
                    Some(1000. + (i % 20) as f64 * 10.)
                },
            });
            prior = close;
        }
        series.insert(name.into(), bars);
    }
    series
}
