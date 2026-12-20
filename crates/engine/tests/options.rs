use chrono::NaiveDate;
use enhance_engine::options::*;
fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2030, 1, day).unwrap()
}
fn leg(strike: f64, contracts: i32, paid: f64) -> Leg {
    Leg {
        symbol: "DEMO-C".into(),
        right: Right::Call,
        contracts,
        expiry: date(20),
        strike,
        paid,
        multiplier: 100.,
        shares: 100.,
        cash: 0.,
        american: true,
        greeks: None,
        group: None,
    }
}
fn book(legs: Vec<Leg>) -> Book {
    Book {
        underlying: "DEMO.US".into(),
        as_of: date(15),
        price: 105.,
        held: 0.,
        stock_cost: 0.,
        reserved_cash: 0.,
        ex_dividend: None,
        legs,
        confirmed: true,
    }
}
#[test]
fn debit_spread_and_confirmation() {
    let mut b = book(vec![leg(100., 1, 6.), leg(110., -1, 2.)]);
    b.confirmed = false;
    assert_eq!(b.analyze().unwrap_err(), Problem::ConfirmGroup);
    b.confirmed = true;
    let r = b.analyze().unwrap();
    assert_eq!(r.shape, "垂直价差");
    assert!(r.net.is_none());
    let e = &r.expiries[0];
    assert_eq!(
        (e.worst, e.best, e.spot_result),
        (Some(-400.), Some(600.), 100.)
    );
    assert_eq!(e.breakevens, [104.]);
    assert!(e.assignments[0].urgent);
}

#[test]
fn adjusted_deliverable_and_unbounded_short() {
    let mut call = leg(100., -2, 4.);
    call.shares = 50.;
    call.cash = 200.;
    let e = &book(vec![call]).analyze().unwrap().expiries[0];
    assert_eq!(e.worst, None);
    assert_eq!(e.best, Some(800.));
    assert_eq!(e.breakevens, [204.]);
    assert_eq!(
        (e.assignments[0].shares, e.assignments[0].cash),
        (-100., 19600.)
    );
    assert_eq!(e.uncovered_shares, 100.);
}

#[test]
fn calendar_and_protective_put() {
    let mut b = book(vec![leg(100., -1, 5.), leg(100., 1, 6.)]);
    b.legs[1].expiry = date(30);
    let analysis = b.analyze().unwrap();
    assert!(analysis.conditional);
    assert_eq!(analysis.shape, "日历价差");
    assert_eq!(analysis.expiries.len(), 2);
    let mut put = leg(100., 1, 4.);
    put.right = Right::Put;
    let mut covered = book(vec![put]);
    covered.held = 100.;
    covered.stock_cost = 100.;
    let result = covered.analyze().unwrap();
    assert_eq!(result.shape, "保护性看跌");
    assert_eq!(result.expiries[0].worst, Some(-400.));
}

#[test]
fn recognizes_butterfly_and_condor() {
    let fly = book(vec![leg(90., 1, 10.), leg(100., -2, 5.), leg(110., 1, 1.)]);
    assert_eq!(fly.analyze().unwrap().shape, "蝶式组合");
    let mut condor = book(vec![
        leg(85., 1, 1.),
        leg(90., -1, 2.),
        leg(110., -1, 2.),
        leg(115., 1, 1.),
    ]);
    for l in &mut condor.legs[0..2] {
        l.right = Right::Put;
    }
    let r = condor.analyze().unwrap();
    assert_eq!(r.shape, "铁鹰组合");
    assert_eq!(r.expiries[0].worst, Some(-300.));
}
