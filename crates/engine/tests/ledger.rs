use enhance_engine::{dashboard::*, demo, ledger::*};

#[test]
fn deposits_are_not_returns_and_unknowns_are_visible() {
    let h = demo::history();
    let a = &h.snapshots[17];
    let b = &h.snapshots[18];
    let r = reconcile(a, b, h.book.as_deref(), Some(-4_250)).unwrap();
    assert_eq!(r.principal, 50_000);
    assert_eq!(r.investment, -4300);
    assert_eq!(r.residual, 0);
    assert_eq!(r.official_difference, Some(-50));
    assert_eq!(
        reconcile(a, b, None, None),
        Err(LedgerError::IncompleteCashBook)
    );
    let mut missing = b.clone();
    missing.complete_marks = false;
    let r = reconcile(a, &missing, h.book.as_deref(), None).unwrap();
    assert_eq!((r.equity, r.options, r.residual), (None, None, -4300));
}

#[test]
fn split_preserves_cost_and_purchase_is_not_a_price_change() {
    let a = demo::history().snapshots.remove(0);
    let mut b = a.clone();
    b.at += 1;
    b.positions[0].units = "200".into();
    let r = reconcile(&a, &b, Some(&[]), None).unwrap();
    assert_eq!(a.positions[0].basis, b.positions[0].basis);
    assert_eq!(r.equity, Some(0));
    *b.positions[0].value.as_mut().unwrap() += 3000;
    b.cash -= 3000;
    let flow = Flow {
        at: b.at,
        movement: Movement::Trade(Kind::Stock),
        amount: 3000,
    };
    let r = reconcile(&a, &b, Some(&[flow]), None).unwrap();
    assert_eq!(r.residual, 0);
    assert_eq!(r.equity, Some(0));
}

#[test]
fn intervals_are_open_closed_and_currency_checked() {
    let h = demo::history();
    let r = h
        .interval(h.last_close.unwrap(), h.snapshots.last().unwrap().at)
        .unwrap();
    assert_eq!(
        (
            r.principal,
            r.income,
            r.fees,
            r.equity,
            r.options,
            r.residual
        ),
        (0, 500, -200, Some(4100), Some(400), 0)
    );
    assert!(overview(&h, 8, 5).is_none());
    let mut b = h.snapshots[1].clone();
    b.currency = "HKD".into();
    assert_eq!(
        reconcile(&h.snapshots[0], &b, Some(&[]), None),
        Err(LedgerError::Currency)
    );
    assert!(curves(&h).unwrap().0.last().unwrap() < &104.0);
}
