use enhance_engine::{demo, ledger::Kind};
use serde_json::{json, Value};
use strategy_engine::*;

fn draft() -> Value {
    serde_json::from_str(DRAFT).unwrap()
}
fn config() -> Config {
    Config {
        capital: 10000.,
        initial_weight: 1.,
        commission_bps: 1.,
        slippage_bps: 5.,
    }
}

#[test]
fn rejects_future_inputs_cycles_and_live_requests() {
    let mut d = draft();
    d["indicators"]["ma60"]["period"] = json!(-1);
    assert!(Strategy::parse(&d.to_string()).is_err());
    d = draft();
    d["indicators"]["ma60"]["input"] = json!("ma60");
    assert_eq!(Strategy::parse(&d.to_string()).unwrap_err(), Problem::Cycle);
    d = draft();
    d["rules"][0]["when"]["all"][0]["gt"][0]["ref"] = json!("next_close");
    assert_eq!(
        Strategy::parse(&d.to_string()).unwrap_err(),
        Problem::UnknownInput
    );
    for key in ["run", "cmd", "script"] {
        let mut bad = draft();
        bad[key] = json!("unsafe");
        assert!(Strategy::parse(&bad.to_string()).is_err());
    }
    d = draft();
    d["mode"] = json!("live");
    assert!(Strategy::parse(&d.to_string()).is_err());
}

#[test]
fn first_order_fills_at_next_open_and_replay_is_deterministic() {
    let series = demo::series();
    let mut d = draft();
    d["rules"][0]["when"] = json!({"all":[{"gt":[{"ref":"price"},0]}]});
    let strategy = Strategy::parse(&d.to_string()).unwrap();
    let prep = strategy.prepare(&series, "DEMO.US", Kind::Stock).unwrap();
    let bars = &series["DEMO.US"];
    let r = prep.backtest(config()).unwrap();
    assert_eq!(r, prep.backtest(config()).unwrap());
    let f = &r.fills[0];
    assert_eq!(f.signal_day, bars[251].day);
    assert_eq!(f.fill_day, bars[252].day);
    assert_eq!(f.price, bars[252].open * 0.9995);
    assert!(f.fee > 0. && f.units < 0.);
    assert_eq!(
        prep.paper(config(), false, r.first, r.last),
        Err(Problem::ReviewRequired)
    );
    assert_eq!(prep.paper(config(), true, r.first, r.last).unwrap(), r);
    assert!(prep.study(config()).unwrap().rolling.len() > 1);
}

#[test]
fn rejects_options_and_missing_benchmark_alignment() {
    let mut series = demo::series();
    let s = Strategy::parse(DRAFT).unwrap();
    assert!(s.prepare(&series, "DEMO.US", Kind::Option).is_err());
    series.get_mut(".VIX.US").unwrap().remove(280);
    assert!(s.prepare(&series, "DEMO.US", Kind::Stock).is_err());
}

#[test]
fn drawdown_only_exits_at_the_next_open_and_blocks_later_buys() {
    let mut d = draft();
    d["risk"]["exit_drawdown"] = json!(0.0);
    assert!(Strategy::parse(&d.to_string()).is_err());
    d["risk"]["exit_drawdown"] = json!(0.1);
    d["rules"][0]["when"] = json!({"all":[{"gt":[{"ref":"price"},0]}]});
    d["rules"][0]["then"] = json!({"action":"target_weight","weight":1.});
    let s = Strategy::parse(&d.to_string()).unwrap();
    let mut data = demo::series();
    for (bar, price) in data.get_mut("DEMO.US").unwrap()[251..]
        .iter_mut()
        .zip([100., 89., 75., 125.])
    {
        bar.close = price;
        bar.low = price;
        bar.open = price;
        bar.high = price;
    }
    let run = s
        .prepare(&data, "DEMO.US", Kind::Stock)
        .unwrap()
        .backtest(config())
        .unwrap();
    assert_eq!(run.exit_signal, Some(data["DEMO.US"][252].day));
    assert_eq!(run.fills.len(), 1);
    assert_eq!(run.fills[0].fill_day, data["DEMO.US"][253].day);
    assert_eq!(run.units, 0.);
    assert!(run.drawdown < -0.25);
    data.get_mut("DEMO.US").unwrap().truncate(253);
    let pending = s
        .prepare(&data, "DEMO.US", Kind::Stock)
        .unwrap()
        .backtest(config())
        .unwrap();
    assert_eq!(pending.pending.as_deref(), Some("drawdown_exit"));
    assert!(pending.fills.is_empty());
}

#[test]
fn disjunction_and_order_survive_bound_operands() {
    let series = demo::series();
    let mut d = draft();
    let rules = &mut d["rules"];
    rules[0]["when"] =
        json!({"any":[{"lte":[{"ref":"price"},0]},{"gte":[{"ref":"price"},{"ref":"price"}]}]});
    let mut second = rules[0].clone();
    second["id"] = json!("later");
    rules.as_array_mut().unwrap().push(second);
    let run = Strategy::parse(&d.to_string())
        .unwrap()
        .prepare(&series, "DEMO.US", Kind::Stock)
        .unwrap()
        .backtest(config())
        .unwrap();
    assert_eq!(run.fills[0].rule, "reduce_exposure");
}
