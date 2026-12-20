use enhance_engine::{demo, technical::*};
#[test]
fn short_samples_missing_bars_and_rising_prices() {
    let mut bars = demo::series().remove("DEMO.US").unwrap();
    assert!(indicators(&bars[..59], false, None)
        .unwrap()
        .percentile
        .is_none());
    for (i, b) in bars.iter_mut().enumerate() {
        let value = i as f64 + 10.;
        b.open = value;
        b.close = value;
        b.high = value + 1.;
        b.low = value - 1.;
    }
    let m = indicators(&bars, false, None).unwrap();
    assert_eq!(m.atr, Some(2.));
    assert_eq!(m.rsi, Some(100.));
    assert_eq!(m.ma20, Some(m.close - 9.5));
    assert_eq!(m.macd, Some([7., 7., 0.]));
    assert!(m.support.is_empty() && m.resistance.is_empty());
    bars[3].close = f64::NAN;
    assert!(indicators(&bars, false, None).is_none());
}
#[test]
fn vix_ignores_volume_and_zones_require_confirmation() {
    let mut bars = demo::series().remove(".VIX.US").unwrap();
    let a = indicators(&bars, true, None).unwrap();
    for b in &mut bars {
        b.volume = Some(5_000.);
    }
    let b = indicators(&bars, true, None).unwrap();
    assert_eq!(
        serde_json::to_value(a).unwrap(),
        serde_json::to_value(&b).unwrap()
    );
    assert!(b.resistance.len() <= 3 && b.support.len() <= 3);
    assert!(b
        .support
        .iter()
        .chain(&b.resistance)
        .all(|v| v.last <= bars[bars.len() - 4].day));
}
