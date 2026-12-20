use super::*;
use chrono::Local;
use codex_adapter::{AnalysisRequest, Error, Mode, Provider};
use enhance_engine::gateway::Catalog;
use tokio::sync::watch;

#[derive(Default)]
pub(super) struct Assistant {
    enabled: bool,
    attempted: String,
    phase: &'static str,
    job: Option<(Mode, Option<String>)>,
    provider: Option<Provider>,
    stop: Option<watch::Sender<bool>>,
    size: usize,
    result: Option<Value>,
    archive: Vec<String>,
}

impl Assistant {
    pub(super) fn load(db: &Vault, profile: &str) -> Result<Self, VaultError> {
        Ok(Self {
            enabled: db.get(profile, "assistant", "enabled")?.unwrap_or_default(),
            archive: db.get(profile, "assistant", "reports")?.unwrap_or_default(),
            ..Default::default()
        })
    }

    pub(super) fn cancel(&mut self) {
        if let Some(stop) = &self.stop {
            let _ = stop.send(true);
        }
        self.job = None;
        self.provider = None;
    }
    pub(super) fn status(&self) -> Value {
        json!({"providers":Provider::list(),"auto":self.enabled,"state":self.phase,"bytes":self.size,"result":self.result,
            "busy":self.job.is_some()||self.stop.is_some(),"archive":self.archive})
    }
}

fn catalog(s: &State) -> Option<Catalog> {
    let frame = s.account.snapshots.last()?;
    let view = select(&s.account, -1, -1)?;
    let mut data = Catalog::from_view(
        &format!("frame-{}", s.account.snapshots.len()),
        frame,
        &view,
    );
    if let Some(bars) = s.notes.series.get(".NDX.US") {
        if let Some(last) = bars.last() {
            data.add_market(
                ".NDX.US",
                &last.day.to_string(),
                last.close,
                bars.iter().rev().take(120).rev().map(|b| b.close).collect(),
            );
        }
    }
    add_local_data(&mut data, s, frame);
    Some(data)
}

fn add_local_data(data: &mut Catalog, s: &State, frame: &enhance_engine::ledger::Snapshot) {
    use enhance_engine::{journal::review, market::align, technical::indicators};
    let notes = &s.notes;
    data.attach("memory.propose", json!({"status":"pending_confirmation"}));
    if let Some(day) = chrono::DateTime::from_timestamp(frame.at, 0) {
        data.approved_topics(&notes.journal, day.date_naive());
    }
    if !s.watchlist.is_empty() {
        data.attach("market.watchlist", json!(s.watchlist));
    }
    if notes.schedule.synced > 0 {
        data.attach("market.events", json!(notes.schedule.events));
    }
    if let Some(bars) = notes.series.get(".VIX.US") {
        if let Some(stats) = indicators(bars, true, None) {
            data.attach(
                "market.vix",
                json!({"day":stats.day,"close":stats.close,"percentile":stats.percentile}),
            );
            data.attach(
                "market.regime",
                json!({"day":stats.day,"percentile":stats.percentile,"samples":stats.samples}),
            );
        }
    }
    if let Some(bars) = notes.series.get(".NDX.US") {
        if let Some(stats) = indicators(bars, false, None) {
            data.attach("technical.indicators", json!(stats));
            data.attach(
                "technical.support_resistance",
                json!({"support":stats.support,"resistance":stats.resistance}),
            );
        }
    }
    let tape = notes
        .db
        .as_ref()
        .zip(s.profile.as_deref())
        .and_then(|(db, profile)| {
            db.get::<longbridge_adapter::derivatives::Tape>(
                profile,
                "contracts",
                &frame.at.to_string(),
            )
            .ok()
            .flatten()
        })
        .unwrap_or_default();
    if !tape.contracts.is_empty() {
        let expiries: Vec<_> = tape.contracts.values().filter_map(|c| c.expiry).collect();
        let sensitivities: Vec<_> = tape.contracts.values().filter_map(|c| c.greeks).collect();
        if !expiries.is_empty() {
            data.attach("options.expirations", json!(expiries));
        }
        if !sensitivities.is_empty() {
            data.attach("options.greeks", json!(sensitivities));
        }
        let mut roots = std::collections::BTreeMap::<String, Vec<String>>::new();
        for (symbol, contract) in &tape.contracts {
            if let Some(name) = &contract.underlying {
                roots.entry(name.clone()).or_default().push(symbol.clone());
            }
        }
        if !roots.is_empty() {
            data.attach(
                "options.groups",
                json!({"candidates":roots,"confirmed":false}),
            );
        }
    }
    if let Some(report) = notes
        .policy
        .as_ref()
        .unwrap_or(&super::exposure::Policy::default())
        .report(&s.account, s.account.snapshots.len() - 1, &tape)
    {
        data.attach("risk.exposure", report);
    }
    if let Some(case) = &notes.option_case {
        if case["at"] == frame.at {
            data.attach("options.payoff", case["result"].clone());
        }
    }
    if !notes.journal.decisions.is_empty() {
        let mut reviews = vec![];
        for entry in notes.journal.decisions.values() {
            if let Some(bars) = notes.series.get(&entry.symbol) {
                let benchmark = notes
                    .series
                    .get(".NDX.US")
                    .filter(|_| entry.symbol.ends_with(".US"))
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                reviews.extend(review(entry, &align(bars, benchmark)));
            }
        }
        data.attach(
            "decision.history",
            json!({"samples":notes.journal.decisions.len()}),
        );
        if !reviews.is_empty() {
            data.attach("decision.review", json!(reviews));
        }
    }
    if !notes.shadows.is_empty() {
        data.attach(
            "strategy.list",
            json!(notes.shadows.keys().collect::<Vec<_>>()),
        );
    }
    if let Some(study) = &notes.study {
        data.attach("strategy.draft", study["draft"].clone());
        data.attach("strategy.validate", json!({"valid":true}));
        data.attach(
            "strategy.backtest",
            json!({"summary":study["summary"],"dates":study["dates"]}),
        );
        data.attach("strategy.compare", study["comparisons"].clone());
        data.attach(
            "strategy.signals",
            json!({"pending":study["pending"],"dates":study["dates"]}),
        );
    }
}

impl Desktop {
    pub fn analysis(&self, action: &str, param: &str) -> Option<Value> {
        let mut s = self.state.lock().ok()?;
        if action == "cancel" {
            s.assistant.cancel();
            return Some(json!(true));
        }
        let profile = s.profile.as_deref()?;
        let db = s.notes.db.as_ref()?;
        match action {
            "scenario" => {
                if param.len() > 64000 {
                    return None;
                }
                let input: Value = serde_json::from_str(param).ok()?;
                let at = s.account.snapshots.last()?.at;
                if input["at"] != at {
                    return None;
                }
                let book: enhance_engine::options::Book =
                    serde_json::from_value(input["book"].clone()).ok()?;
                let result = book.analyze().ok()?;
                let case = json!({"at":at,"result":result});
                db.put(profile, "quotes", "case", &case).ok()?;
                s.notes.option_case = Some(case);
                Some(json!(true))
            }
            "preview" => Some(catalog(&s)?.projection()),
            "automatic" => {
                let enabled = param == "on";
                db.put(profile, "assistant", "enabled", &enabled).ok()?;
                s.assistant.enabled = enabled;
                if !enabled {
                    s.assistant.cancel();
                }
                Some(json!(true))
            }
            "history" => {
                if !s.assistant.archive.iter().any(|id| id == param) {
                    return None;
                }
                let value = db.get::<Value>(profile, "report", param).ok()??;
                s.assistant.result = Some(value);
                s.assistant.phase = "history";
                Some(json!(true))
            }
            _ => {
                let mode = match action {
                    "Brief" => Mode::Brief,
                    "Quick" => Mode::Quick,
                    "Standard" => Mode::Standard,
                    "Deep" => Mode::Deep,
                    "Review" => Mode::Review,
                    "Strategy" => Mode::Strategy,
                    _ => return None,
                };
                if s.assistant.stop.is_some() || s.assistant.job.is_some() {
                    return None;
                }
                let provider = if let Some(channel) = param.strip_prefix("api/") {
                    Some(Provider::configured(channel)?)
                } else {
                    None
                };
                let model = provider
                    .as_ref()
                    .map(|p| p.model.clone())
                    .or_else(|| (!param.is_empty()).then(|| param.to_string()));
                s.assistant.provider = provider;
                s.assistant.job = Some((mode, model));
                s.assistant.phase = "queued";
                Some(json!(true))
            }
        }
    }
}

struct Task {
    provider: Option<Provider>,
    req: AnalysisRequest,
    profile: String,
    key: String,
    date: String,
    snapshot: i64,
    cancel: watch::Receiver<bool>,
}

fn take(s: &mut State, dir: &Path, date: &str) -> Option<Task> {
    let profile = s.profile.as_ref()?;
    let db = s.notes.db.as_ref()?;
    let snapshot = s.account.snapshots.last()?.at;
    let auto = s.assistant.job.is_none();
    let (mode, model) = if let Some(job) = s.assistant.job.take() {
        job
    } else {
        if !s.assistant.enabled
            || s.assistant.attempted == date
            || s.status != "connected"
            || !s
                .codex
                .as_ref()
                .is_some_and(codex_adapter::Status::allow_automatic)
        {
            return None;
        }
        s.assistant.attempted = date.to_string();
        if let Some(key) = db.get::<String>(profile, "daily", date).ok()? {
            s.assistant.result = db.get(profile, "report", &key).ok()?;
            s.assistant.phase = "cached";
            return None;
        }
        (Mode::Brief, None)
    };
    let provider = s.assistant.provider.take();
    let key = format!(
        "{}-{}-{:?}-{}-{}-{}",
        snapshot,
        s.account.last_visit.unwrap_or_default(),
        mode,
        provider.as_ref().map_or("Codex", |p| p.name),
        model.as_deref().unwrap_or("default"),
        s.notes.journal.revision
    );
    if let Some(report) = db.get::<Value>(profile, "report", &key).ok()? {
        s.assistant.result = Some(report);
        s.assistant.phase = "cached";
        if auto {
            db.put(profile, "daily", date, &key).ok()?;
        }
        return None;
    }
    let data = catalog(s)?;
    let (stop, cancel) = watch::channel(false);
    s.assistant.stop = Some(stop);
    s.assistant.size = 0;
    s.assistant.phase = "analyzing";
    s.assistant.result = None;
    Some(Task {
        provider,
        profile: profile.clone(),
        key,
        date: date.to_owned(),
        snapshot,
        cancel,
        req: AnalysisRequest {
            directory: dir.to_path_buf(),
            mode,
            model,
            automatic: auto,
            catalog: data,
        },
    })
}

fn finish(s: &mut State, task: &Task, outcome: Result<Value, Error>) -> Result<(), VaultError> {
    if s.profile.as_ref() != Some(&task.profile) {
        return Ok(());
    }
    s.assistant.stop = None;
    match outcome {
        Ok(mut report) => {
            let db = s.notes.db.as_ref().ok_or(VaultError::Missing)?;
            report["at"] = json!(task.snapshot);
            report["frame"] = json!(s
                .account
                .snapshots
                .binary_search_by_key(&task.snapshot, |v| v.at)
                .ok());
            report["projection"] = task.req.catalog.projection();
            report["mode"] = json!(task.req.mode);
            report["versions"] = json!({"skill":1,"data":1,"risk":1,"strategy":1});
            db.put(&task.profile, "report", &task.key, &report)?;
            if !s.assistant.archive.contains(&task.key) {
                s.assistant.archive.insert(0, task.key.clone());
                db.put(&task.profile, "assistant", "reports", &s.assistant.archive)?;
            }
            if task.req.automatic {
                db.put(&task.profile, "daily", &task.date, &task.key)?;
            }
            s.assistant.result = Some(report);
            s.assistant.phase = "completed";
        }
        Err(e) => {
            s.assistant.phase = match e {
                Error::UnsafeConfig => "unsafe",
                Error::NoQuota => "quota",
                Error::Interrupted => "interrupted",
                Error::Rejected => "rejected",
                _ => "offline",
            }
        }
    }
    Ok(())
}

pub(super) async fn run(root: &Path, state: Shared) {
    let dir = root.join("analysis");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut timer = interval(Duration::from_millis(500));
    let mut last_probe = 0;
    loop {
        timer.tick().await;
        if Utc::now().timestamp() - last_probe >= 300 {
            last_probe = Utc::now().timestamp();
            let status = match CodexManager::connect(&dir).await {
                Ok(mut manager) => manager.status().await.ok(),
                Err(_) => None,
            };
            if let Ok(mut s) = state.lock() {
                s.codex = Some(status.unwrap_or_default());
            }
        }
        let date = Local::now().date_naive().to_string();
        let Some(task) = state
            .lock()
            .ok()
            .and_then(|mut s| take(&mut s, &dir, &date))
        else {
            continue;
        };
        let outcome = if let Some(provider) = &task.provider {
            provider.analyze(&task.req, task.cancel.clone()).await
        } else {
            match CodexManager::connect(&dir).await {
                Ok(mut manager) => {
                    manager
                        .analyze(&task.req, task.cancel.clone(), |n| {
                            if let Ok(mut s) = state.lock() {
                                s.assistant.size = n;
                            }
                        })
                        .await
                }
                Err(e) => Err(e),
            }
        };
        if let Ok(mut s) = state.lock() {
            if finish(&mut s, &task, outcome).is_err() {
                s.assistant.phase = "storage";
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daily_success_and_snapshot_cache_are_account_scoped() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Vault::open(
            &dir.path().join("demo.db"),
            zeroize::Zeroizing::new(vec![7; 32]),
        )
        .unwrap();
        let profile = "demo";
        db.append(profile, &enhance_engine::demo::history().snapshots[0], None)
            .unwrap();
        let mut s = State::default();
        s.load(&db, profile).unwrap();
        s.status = "connected";
        s.assistant.enabled = true;
        assert!(take(&mut s, dir.path(), "day1").is_none());
        s.codex = Some(codex_adapter::Status {
            subscription: true,
            signed_in: true,
            used: Some(1),
            ..Default::default()
        });
        let task = take(&mut s, dir.path(), "day1").unwrap();
        finish(&mut s, &task, Ok(json!({}))).unwrap();
        assert!(take(&mut s, dir.path(), "day1").is_none());
        assert!(take(&mut s, dir.path(), "day2").is_none());
        assert_eq!(s.assistant.phase, "cached");
        assert!(db
            .get::<String>("other", "daily", "day1")
            .unwrap()
            .is_none());
    }
}
