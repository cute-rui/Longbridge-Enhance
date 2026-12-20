use enhance_engine::{demo, risk::*};

#[test]
fn repeated_history_is_flow_adjusted_and_short_samples_are_explicit() {
    let series = vec![100., 120., 90., 110.];
    let r = performance(&series, &series).unwrap();
    assert_eq!(r.drawdown, -0.25);
    assert!(r.volatility.is_none());
    assert!(r.beta.is_none());
    let long: Vec<_> = (0..310).map(|i| 100. + (i % 7) as f64).collect();
    let r = performance(&long, &long).unwrap();
    assert_eq!(r.samples, 252);
    assert!((r.beta.unwrap() - 1.).abs() < 1e-9);
    assert!(r.cvar95.unwrap() + 1e-9 >= r.var95.unwrap());
    assert!(performance(&long, &vec![100.; 310]).unwrap().beta.is_none());
}

#[test]
fn one_year_gain_and_incomplete_exposure() {
    let a = demo::history().snapshots.remove(0);
    let mut b = a.clone();
    b.at += 31_536_000;
    b.net += a.net / 10;
    assert!((money_weighted(&a, &b, &[]).unwrap() - 0.1).abs() < 1e-9);
    let case = shock(&a.positions, None, -5.).unwrap();
    assert_eq!((case.included, case.excluded), (2, 1));
    assert!(concentration(&b.positions).hhi.is_some());
    b.positions[0].value = None;
    assert!(concentration(&b.positions).hhi.is_none());
}

#[test]
fn position_scenarios_do_not_open_leverage() {
    use enhance_engine::risk::allocation;
    let h = enhance_engine::demo::history();
    let frame = &h.snapshots[0];
    assert!(allocation(frame, "DEMO.US", 1., 0.).is_none());
    let flat = allocation(frame, "DEMO.US", 0., 0.).unwrap();
    assert_eq!(flat["cash"], frame.cash + frame.positions[0].value.unwrap());
    assert!(allocation(frame, "DEMO-C", 0., 0.).is_none());
}
