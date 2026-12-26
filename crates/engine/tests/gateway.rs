use enhance_engine::{dashboard, demo, gateway::*};
use serde_json::json;

#[test]
fn injected_tools_amounts_and_stale_refs_are_blocked() {
    let h = demo::history();
    let view = dashboard::overview(&h, 0, 29).unwrap();
    let c = Catalog::from_view("view-a", &h.snapshots[29], &view);
    for name in [
        "trade.submit_order",
        "shell",
        "api.post",
        "memory.confirm",
        "strategy.enable",
    ] {
        assert_eq!(c.call(name, &json!({})), Err(Denied::Unknown));
    }
    assert_eq!(
        c.call("portfolio.summary", &json!({"includeRaw":true})),
        Err(Denied::Invalid)
    );
    let payload = c.projection().to_string();
    assert!(!payload.contains("DEMO.US"));
    assert!(!payload.contains("basis"));
    assert!(!payload.contains(&h.snapshots[29].net.to_string()));
    let mut report = json!({"snapshot":"view-a","blocks":[{"dataset":"portfolio.summary","component":"metric","kind":"FACT","comment":""}]});
    assert_eq!(
        c.render(&report.to_string()).unwrap()["blocks"][0]["data"]["net"],
        h.snapshots[29].net
    );
    report["blocks"][0]["comment"] = json!("999.99");
    assert_eq!(c.render(&report.to_string()), Err(Denied::Untrusted));
    report["blocks"][0]["comment"] = json!("");
    report["snapshot"] = json!("previous");
    assert_eq!(c.render(&report.to_string()), Err(Denied::Untrusted));
    report["blocks"][0]["amount"] = json!(42);
    assert_eq!(c.render(&report.to_string()), Err(Denied::Invalid));
    assert_eq!(intent("提交真实委托").0, "deny");
    assert_eq!(intent("查看 VIX 的日线图表").0, "市场与自选");
}

#[test]
fn local_mcp_can_only_replay_the_same_projection() {
    let history = demo::history();
    let mut data = Catalog::from_view(
        "synthetic",
        &history.snapshots[29],
        &dashboard::overview(&history, 0, 29).unwrap(),
    );
    data.attach("strategy.signals", json!({"never-export":12345}));
    data.attach("strategy.draft", json!({"exit_drawdown":"never-export"}));
    data.attach("risk.exposure", json!({"settings":"never-export"}));
    let mcp = data.mcp_projection().unwrap();
    assert_eq!(mcp, data.projection());
    assert!(!mcp.to_string().contains("never-export"));
    assert!(data
        .mcp(
            "tools/call",
            &json!({"name":"memory.confirm","arguments":{}})
        )
        .is_err());
    assert!(data
        .mcp(
            "tools/call",
            &json!({"name":"portfolio_summary","arguments":{"raw":true}})
        )
        .is_err());
    assert!(data.mcp("resources/read", &json!({})).is_err());
}

#[test]
fn first_frame_has_no_change_and_notes_only_share_explicit_topics() {
    use enhance_engine::journal::{Command, Journal, Topic};
    let h = demo::history();
    let mut c = Catalog::from_view(
        "frame",
        &h.snapshots[0],
        &dashboard::overview(&h, 0, 0).unwrap(),
    );
    assert_eq!(
        c.call("portfolio.changes", &json!({})),
        Err(Denied::Missing)
    );
    let mut journal = Journal::default();
    let review = "2025-01-31".parse().unwrap();
    journal
        .apply(
            Command::Propose {
                topic: Topic::Thesis,
                symbol: "DEMO.US".into(),
                text: "private synthetic thesis".into(),
                review,
            },
            1,
        )
        .unwrap();
    journal.apply(Command::Confirm { id: 1 }, 2).unwrap();
    c.approved_topics(&journal, review);
    assert_eq!(c.call("memory.search", &json!({})), Err(Denied::Missing));
    journal
        .apply(
            Command::Share {
                id: 1,
                enabled: true,
            },
            3,
        )
        .unwrap();
    c.approved_topics(&journal, review);
    assert_eq!(
        c.call("memory.search", &json!({})).unwrap()["data"],
        json!([{"topic":"Thesis","due":true}])
    );
    assert!(!c
        .projection()
        .to_string()
        .contains("private synthetic thesis"));
}
