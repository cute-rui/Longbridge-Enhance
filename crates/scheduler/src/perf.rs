//! Run the same synthetic requests on a pinned release and the candidate in Actions.
use super::*;
use enhance_engine::demo;
use std::{hint::black_box, time::Instant};
use strategy_engine::DRAFT;

fn measure(mut setup: impl FnMut(), mut run: impl FnMut() -> String, repeat: u32) -> Value {
    setup();
    let expected = run();
    let mut times = Vec::new();
    for _ in 0..11 {
        setup();
        let start = Instant::now();
        for _ in 0..repeat {
            black_box(run());
        }
        times.push(start.elapsed().as_nanos() as u64 / u64::from(repeat));
    }
    assert_eq!(run(), expected);
    times.sort_unstable();
    json!({"ns":times[5],"bytes":expected.len(),"value":serde_json::from_str::<Value>(&expected).unwrap()})
}

fn invalidate(s: &mut State) {
    s.views.clear();
    s.sandbox.simulations.clear();
}

#[test]
#[ignore = "release benchmark on CI"]
fn desktop_workloads() {
    let mut h = demo::history();
    let mut last = h.snapshots.last().unwrap().clone();
    while h.snapshots.len() < 250_000 {
        last.at += 60;
        last.net += 1;
        last.cash += 1;
        h.append(last.clone()).unwrap();
    }
    h.last_visit = Some(last.at - 600);
    h.last_close = Some(last.at - 86400);
    let mut state = State {
        account: h,
        ..Default::default()
    };
    state.sandbox.series = demo::series();
    let extend = |series: &mut enhance_engine::market::Series, n: usize| {
        for data in series.values_mut() {
            let seed = data.clone();
            while data.len() < n {
                let mut bar = seed[data.len() % seed.len()];
                bar.day = data.last().unwrap().day.succ_opt().unwrap();
                data.push(bar);
            }
        }
    };
    extend(&mut state.sandbox.series, 2000);
    let desktop = Desktop {
        state: Arc::new(Mutex::new(state)),
        sender: mpsc::channel(1).0,
        stop: None,
        worker: None,
    };
    let reset = || invalidate(&mut desktop.state.lock().unwrap());
    let brief = || desktop.overview_json(-1, -1).unwrap();
    let close = || desktop.overview_json(-2, -1).unwrap();
    let ranges = || {
        let _ = black_box(desktop.overview_json(-2, -1).unwrap());
        desktop.overview_json(0, -1).unwrap()
    };
    let mut results = json!({});
    results["brief_cold"] = measure(reset, brief, 1);
    results["brief_repeat"] = measure(|| {}, brief, 100);
    results["close_cold"] = measure(reset, close, 1);
    results["ranges_cold"] = measure(reset, ranges, 1);
    results["ranges_repeat"] = measure(|| {}, ranges, 8);
    let query = |op: &str, draft: &str| {
        let mut request = json!({"op":op,"symbol":"DEMO.US","draft":draft,"config":{"capital":10000.0,"initial_weight":1.0,"slippage_bps":5.0,"commission_bps":2.0}});
        if op == "Approve" {
            request["approved"] = json!(true);
        }
        request.to_string()
    };
    for id in 1..=3 {
        let mut draft: Value = serde_json::from_str(DRAFT).unwrap();
        draft["version"] = json!(format!("1.0.{id}"));
        draft["rules"][0]["then"]["weight"] = json!(0.05 * id as f64);
        draft["rules"][0]["when"]["all"][0]["gt"][1] = json!(20 + id);
        let draft = draft.to_string();
        let reply = desktop.strategy_json(false, &query("Approve", &draft));
        let value: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(value["accounts"].as_array().unwrap().len(), id);
    }
    extend(&mut desktop.state.lock().unwrap().sandbox.series, 2500);
    reset();
    let request = query("Study", DRAFT);
    let study = || desktop.strategy_json(false, &request);
    let paper = || desktop.strategy_json(false, r#"{"op":"List"}"#);
    results["study_cold"] = measure(reset, study, 1);
    results["study_repeat"] = measure(|| {}, study, 8);
    results["paper_cold"] = measure(reset, paper, 1);
    results["paper_repeat"] = measure(|| {}, paper, 12);
    std::fs::write(std::env::var("PERF_OUTPUT").unwrap(), results.to_string()).unwrap();
}
