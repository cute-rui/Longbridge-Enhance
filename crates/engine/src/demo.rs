//! Isolated synthetic history. Never merge this stream with connected data.
use crate::ledger::*;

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
                symbol: "DEMO.US".into(),
                kind: Kind::Stock,
                units: "100".into(),
                value: Some(price * 100),
                basis: Some(410_000),
            },
            Holding {
                symbol: "INDEX.US".into(),
                kind: Kind::Etf,
                units: "50".into(),
                value: Some(275_000 + n * 100),
                basis: Some(280_000),
            },
            Holding {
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
