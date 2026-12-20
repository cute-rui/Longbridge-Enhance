use chrono::NaiveDate;
use enhance_engine::journal::*;
fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 1, day).unwrap()
}

#[test]
fn revised_memory_requires_new_confirmation_and_explicit_consent() {
    let mut j = Journal::default();
    j.apply(
        Command::Propose {
            topic: Topic::Risk,
            symbol: "".into(),
            text: "first".into(),
            review: date(5),
        },
        1,
    )
    .unwrap();
    assert!(j.search("", false).is_empty());
    assert_eq!(
        j.apply(
            Command::Share {
                id: 1,
                enabled: true
            },
            2
        ),
        Err(Problem::ConfirmationRequired)
    );
    j.apply(Command::Confirm { id: 1 }, 3).unwrap();
    assert!(j.search("first", true).is_empty());
    j.apply(
        Command::Share {
            id: 1,
            enabled: true,
        },
        4,
    )
    .unwrap();
    assert_eq!(j.search("first", true).len(), 1);
    j.apply(
        Command::Revise {
            id: 1,
            text: "second".into(),
            review: date(6),
        },
        5,
    )
    .unwrap();
    assert_eq!(j.memories[&1].versions.len(), 2);
    assert!(j.search("", true).is_empty());
    assert!(!j.memories[&1].confirmed);
    j.apply(Command::Expire { id: 1 }, 6).unwrap();
    assert_eq!(
        j.apply(Command::Confirm { id: 1 }, 7),
        Err(Problem::Invalid)
    );
    j.apply(Command::Delete { id: 1 }, 8).unwrap();
    assert!(j.memories.is_empty());
}

#[test]
fn session_review_stops_at_gaps_and_records_relative_return() {
    let entry = Decision {
        symbol: "DEMO.US".into(),
        price: 20.,
        benchmark: Some(100.),
        frame: date(3).and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp(),
        action: "observe".into(),
        market: String::new(),
        executed: String::new(),
        assistant: String::new(),
        horizon: String::new(),
        invalidation: "invalid".into(),
        rationale: "reason".into(),
        windows: vec![],
    };
    let mut journal = Journal::default();
    journal
        .apply(Command::Log { entry }, 1_800_000_000)
        .unwrap();
    let saved = &journal.decisions[&1];
    assert_eq!(saved.windows, [1, 5, 20, 60]);
    let mut series = (6..=10)
        .map(|d| (date(d), Some(18.), Some(105.)))
        .collect::<Vec<_>>();
    let reports = review(saved, &series);
    assert_eq!(reports.len(), 2);
    assert!((reports[1].relative.unwrap() + 0.15).abs() < 1e-9);
    series[2].1 = None;
    assert_eq!(review(saved, &series).len(), 1);
}
