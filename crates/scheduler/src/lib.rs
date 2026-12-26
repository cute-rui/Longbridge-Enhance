#![forbid(unsafe_code)]
//! Each desktop session owns a cancellable Tokio loop. Never run a process on the UI thread.
mod assistant;
mod cache;
mod exposure;
mod notes;
mod paper;
#[cfg(test)]
mod perf;
mod timeline;
use chrono::Utc;
use codex_adapter::CodexManager;
use enhance_engine::{dashboard, ledger::History};
use enhance_storage::{Vault, VaultError};
use longbridge_adapter::{Feed, FeedError, Update};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{interval, sleep, MissedTickBehavior},
};

#[derive(Default)]
struct State {
    account: History,
    views: cache::Views,
    assistant: assistant::Assistant,
    notes: notes::Notes,
    sandbox: notes::Notes,
    profile: Option<String>,
    status: &'static str,
    codex: Option<codex_adapter::Status>,
    marks: Vec<Value>,
    watchlist: Vec<String>,
    streaming: bool,
    option_quotes: bool,
    volatility: longbridge_adapter::derivatives::Archive,
    backed_up: Option<bool>,
    copies: Vec<String>,
    recovery: &'static str,
    revision: u32,
    workspace: u32,
}

impl State {
    fn load(&mut self, db: &Vault, profile: &str) -> Result<(), VaultError> {
        if self.profile.as_deref() == Some(profile) {
            return Ok(());
        }
        let mut history = db.history(profile)?;
        history.last_visit = history.snapshots.last().map(|s| s.at);
        let notes = notes::Notes::load(db, profile)?;
        let marks = db.get(profile, "quotes", "marks")?.unwrap_or_default();
        self.watchlist = db.get(profile, "quotes", "watchlist")?.unwrap_or_default();
        self.streaming = false;
        self.option_quotes = false;
        self.volatility = db.get(profile, "quotes", "iv")?.unwrap_or_default();
        self.assistant.cancel();
        self.assistant = assistant::Assistant::load(db, profile)?;
        self.workspace = self.workspace.wrapping_add(1);
        history.last_close = notes.schedule.close(&history);
        self.notes = notes;
        self.marks = marks;
        self.views.clear();
        self.account = history;
        self.profile = Some(profile.into());
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    fn commit(&mut self, db: &mut Vault, profile: &str, update: Update) -> Result<(), VaultError> {
        if self.profile.as_deref() != Some(profile) {
            return Err(VaultError::Conflict);
        }
        if self
            .account
            .snapshots
            .last()
            .is_some_and(|s| s.currency != update.snapshot.currency)
        {
            return Err(VaultError::Conflict);
        }
        let at = update.snapshot.at;
        db.append(profile, &update.snapshot, update.flows.as_deref())?;
        self.account
            .append(update.snapshot)
            .map_err(|_| VaultError::Conflict)?;
        self.views.clear();
        match update.flows {
            Some(entries) => self
                .account
                .book
                .get_or_insert_with(Vec::new)
                .extend(entries),
            None => self.account.missing_book_at.push(at),
        }
        self.account.last_close = self.notes.schedule.close(&self.account);
        self.marks = update.marks;
        self.watchlist = update.watchlist;
        self.streaming = update.streaming;
        self.option_quotes = update.option_quotes;
        let mut tape = update.contracts;
        tape.record(&mut self.volatility);
        db.put(profile, "quotes", "iv", &self.volatility)?;
        db.put(profile, "contracts", &at.to_string(), &tape)?;
        self.revision = self.revision.wrapping_add(1);
        db.put(profile, "quotes", "marks", &self.marks)?;
        db.put(profile, "quotes", "watchlist", &self.watchlist)?;
        db.put("app", "profile", "latest", profile)?;
        self.status = "connected";
        Ok(())
    }
}

type Shared = Arc<Mutex<State>>;
enum Action {
    Refresh,
    Backup,
    Recover(String),
}

pub struct Desktop {
    state: Shared,
    stop: Option<oneshot::Sender<()>>,
    sender: mpsc::Sender<Action>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Desktop {
    pub fn launch() -> Self {
        let state = Arc::new(Mutex::new(State {
            status: "starting",
            ..State::default()
        }));
        let (stop, halt) = oneshot::channel();
        let (sender, commands) = mpsc::channel(4);
        let shared = state.clone();
        let worker = std::thread::spawn(move || {
            if std::env::var_os("CI").is_some() {
                status(&shared, "isolated");
                return;
            }
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                status(&shared, "offline");
                return;
            };
            let Ok((vault, root)) = open_store() else {
                status(&shared, "locked");
                return;
            };
            runtime.block_on(async {
                tokio::select! {
                    _=halt=>{},
                    _=run(vault,root,shared,commands)=>{}
                }
            });
        });
        Self {
            state,
            stop: Some(stop),
            sender,
            worker: Some(worker),
        }
    }
    pub fn refresh(&self) {
        let _ = self.sender.try_send(Action::Refresh);
    }
    pub fn backup(&self) {
        let _ = self.sender.try_send(Action::Backup);
    }

    pub fn recover(&self, id: String) {
        let _ = self.sender.try_send(Action::Recover(id));
    }

    pub fn status(&self) -> Value {
        let Ok(s) = self.state.lock() else {
            return json!({"state":"offline","count":0});
        };
        Self::health(&s)
    }
    pub fn poll(&self) -> Option<Value> {
        Some(Self::health(&*self.state.try_lock().ok()?))
    }
    fn health(s: &State) -> Value {
        json!({"workspace":s.workspace,"analysis":s.assistant.status(),"state":s.status,"count":s.account.snapshots.len(),"codex":s.codex,
            "streaming":s.streaming,"options":s.option_quotes,"asOf":s.account.snapshots.last().map(|v|v.at),
            "marks":s.marks,"watchlist":s.watchlist,"revision":s.revision,"backup":s.backed_up,"copies":s.copies,"recovery":s.recovery,"gaps":s.account.missing_book_at.len()})
    }
    pub fn indices(&self, real: bool, from: &str, to: &str) -> Option<[usize; 2]> {
        if real {
            dashboard::indices(&self.state.lock().ok()?.account, from, to)
        } else {
            dashboard::indices(enhance_engine::demo::shared_history(), from, to)
        }
    }
    pub fn overview_json(&self, from: i32, to: i32) -> Option<String> {
        self.state.lock().ok()?.render(from, to)
    }
}

pub fn select(h: &History, from: i32, to: i32) -> Option<Value> {
    let last = h.snapshots.len().checked_sub(1)?;
    let find = |at: Option<i64>| h.snapshots.binary_search_by_key(&at?, |v| v.at).ok();
    let start = match from {
        -1 => find(h.last_visit).unwrap_or(0),
        -2 => find(h.last_close)?,
        _ => usize::try_from(from).ok()?,
    };
    let end = if to < 0 { last } else { to as usize };
    dashboard::overview(h, start, end)
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.worker.take() {
            let _ = thread.join();
        }
    }
}

fn open_store() -> Result<(Vault, PathBuf), VaultError> {
    Ok((Vault::system()?, enhance_storage::data_dir()?))
}

fn status(shared: &Shared, msg: &'static str) {
    if let Ok(mut s) = shared.lock() {
        s.status = msg;
        if msg != "connected" {
            s.streaming = false;
        }
    }
}

fn copies(root: &Path) -> Vec<String> {
    let mut result: Vec<_> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| {
            name.strip_prefix("backup-")?
                .strip_suffix(".db")?
                .parse::<u64>()
                .ok()
        })
        .filter(|stamp| (1_000_000_000_000..10_000_000_000_000).contains(stamp))
        .map(|n| n.to_string())
        .collect();
    result.sort_by(|a, b| b.cmp(a));
    result
}
fn queue_restore(db: &Vault, root: &Path, state: &Shared, id: &str) {
    let msg = if id.is_empty() && db.remove("app", "restore", "next").is_ok() {
        "cancelled"
    } else if copies(root).iter().any(|v| v == id) && db.put("app", "restore", "next", id).is_ok() {
        "queued"
    } else {
        "error"
    };
    if let Ok(mut s) = state.lock() {
        s.recovery = msg;
    }
}
fn restore(db: &mut Vault, root: &Path) -> &'static str {
    let Ok(Some(id)) = db.get::<String>("app", "restore", "next") else {
        return "";
    };
    if db.remove("app", "restore", "next").is_err() || !copies(root).contains(&id) {
        return "error";
    }
    let source = root.join(format!("backup-{id}.db"));
    let safe = root.join(format!("backup-{}.db", Utc::now().timestamp_millis()));
    if db.recover(&source, &safe).is_ok() {
        "restored"
    } else {
        "error"
    }
}

fn save_copy(db: &Vault, root: &Path, shared: &Shared) {
    let copy = root.join(format!("backup-{}.db", Utc::now().timestamp_millis()));
    let result = db.backup(&copy).is_ok();
    if let Ok(mut s) = shared.lock() {
        s.backed_up = Some(result);
        s.copies = copies(root);
    }
}

async fn run(mut db: Vault, root: PathBuf, shared: Shared, mut commands: mpsc::Receiver<Action>) {
    let outcome = restore(&mut db, &root);
    if let Ok(mut state) = shared.lock() {
        state.recovery = outcome;
        state.copies = copies(&root);
    }
    if let Ok(Some(last)) = db.get::<String>("app", "profile", "latest") {
        if let Ok(mut state) = shared.lock() {
            if state.load(&db, &last).is_ok() {
                state.status = "cached";
            }
        }
    }
    let assistant = assistant::run(&root, shared.clone());
    let events = timeline::sync(shared.clone());
    let broker = async {
        let mut delay = 2;
        loop {
            let error = online(&mut db, &root, &shared, &mut commands, &mut delay)
                .await
                .err();
            status(
                &shared,
                match error {
                    Some(FeedError::MissingCli) => "missing",
                    Some(FeedError::Unavailable) => "unavailable",
                    Some(FeedError::Contract) => "incompatible",
                    _ => "offline",
                },
            );
            tokio::select! {
                _=sleep(Duration::from_secs(delay))=>{delay=(delay*2).min(60);},
                action=commands.recv()=>match action{
                    Some(Action::Backup)=>save_copy(&db,&root,&shared),
                    Some(Action::Recover(id))=>queue_restore(&db,&root,&shared,&id),
                    Some(Action::Refresh)=>delay=2,
                    None=>return,
                }
            }
        }
    };
    tokio::join!(assistant, broker, events);
}

fn at_least_an_hour(stamp: i64) -> bool {
    Utc::now().timestamp() - stamp >= 3600
}

async fn online(
    db: &mut Vault,
    root: &Path,
    state: &Shared,
    commands: &mut mpsc::Receiver<Action>,
    delay: &mut u64,
) -> longbridge_adapter::Result<()> {
    let profile = longbridge_adapter::identity()
        .await?
        .ok_or(FeedError::Unavailable)?;
    state
        .lock()
        .map_err(|_| FeedError::Offline)?
        .load(db, &profile)
        .map_err(|_| FeedError::Contract)?;
    let mut feed = Feed::connect().await?;
    let mut timer = interval(Duration::from_secs(60));
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut paint = interval(Duration::from_millis(750));
    paint.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut dirty = false;
    let mut daily = interval(Duration::from_secs(2));
    daily.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut requests = std::collections::VecDeque::<String>::new();
    let mut last_sync = None;
    loop {
        tokio::select! {
            _=timer.tick()=>{
                let last=state.lock().map_err(|_|FeedError::Offline)?.account.snapshots.last().map(|v|v.at);
                if last.is_some_and(|stamp|stamp>=Utc::now().timestamp()){continue;}
                let update=feed.refresh(last).await?;
                if longbridge_adapter::identity().await?.as_deref()!=Some(&profile){return Err(FeedError::Offline);}
                state.lock().map_err(|_|FeedError::Offline)?.commit(db,&profile,update).map_err(|_|FeedError::Contract)?;
                if last_sync.is_none_or(at_least_an_hour){
                    let s=state.lock().map_err(|_|FeedError::Offline)?;
                    requests.extend(longbridge_adapter::BENCHMARKS.map(String::from));
                    if let Some(snap)=s.account.snapshots.last(){
                        requests.extend(snap.positions.iter().filter(|p|p.kind!=enhance_engine::ledger::Kind::Option).map(|p|p.symbol.clone()));
                    }
                    requests.extend(s.notes.journal.decisions.values().map(|d|d.symbol.clone()));
                    requests.extend(s.watchlist.iter().take(64).cloned());
                    let mut seen=std::collections::BTreeSet::new();
                    requests.retain(|v|seen.insert(v.clone()));
                    last_sync=Some(Utc::now().timestamp());
                }
                *delay=2;
            }
            _=daily.tick(),if !requests.is_empty()=>{
                let Some(name)=requests.pop_front() else{continue;};
                let last=state.lock().map_err(|_|FeedError::Offline)?.notes.series.get(&name).and_then(|bars|bars.last()).map(|v|v.day);
                let closed=state.lock().map_err(|_|FeedError::Offline)?.notes.schedule.closed_today(&name,Utc::now().timestamp());
                if let Ok(mut rows)=feed.daily(&name,last,closed).await{
                    let corrected=state.lock().map_err(|_|FeedError::Offline)?.notes.series.get(&name).and_then(|bars|bars.last()).zip(rows.first()).is_some_and(|(a,b)|a.day==b.day&&a.close!=b.close);
                    if corrected{rows=feed.daily(&name,None,closed).await?;}
                    let mut s=state.lock().map_err(|_|FeedError::Offline)?;
                    let old=if corrected{&[][..]}else{s.notes.series.get(&name).map(Vec::as_slice).unwrap_or_default()};
                    if let Some(merged)=enhance_engine::market::merge(old,&rows){
                        if s.notes.series.get(&name) != Some(&merged) {
                            let previous=s.notes.series.remove(&name);
                            s.notes.replace_bars(name.clone(),merged);
                            if db.put(&profile,"market","daily",&s.notes.series).is_err() {
                                s.notes.series.remove(&name);
                                if let Some(bars)=previous {s.notes.replace_bars(name,bars);}
                                return Err(FeedError::Contract);
                            }
                        }
                        if requests.is_empty() && !s.notes.shadows.is_empty(){s.notes.advance(Some(&profile));}
                    }
                }
            }
            tick=feed.tick()=>{tick?;dirty=true;}
            _=paint.tick(),if dirty=>{
                if let Ok(mut s)=state.lock(){s.marks=feed.marks();}
                dirty=false;
            }
            action=commands.recv()=>match action{
                Some(Action::Backup)=>save_copy(db,root,state),
                Some(Action::Recover(id))=>queue_restore(db,root,state,&id),
                Some(Action::Refresh)=>timer.reset_immediately(),
                None=>return Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_restores_only_the_selected_accounts_frames() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Vault::open(
            &dir.path().join("demo.db"),
            zeroize::Zeroizing::new(vec![8; 32]),
        )
        .unwrap();
        let mut state = State::default();
        let demo = enhance_engine::demo::history();
        let update = |i: usize| Update {
            snapshot: demo.snapshots[i].clone(),
            flows: Some(vec![]),
            watchlist: vec![],
            marks: vec![],
            streaming: true,
            option_quotes: false,
            contracts: Default::default(),
        };
        state.load(&db, "first").unwrap();
        state.commit(&mut db, "first", update(0)).unwrap();
        state.load(&db, "second").unwrap();
        assert!(state.account.snapshots.is_empty());
        assert_eq!(
            state.commit(&mut db, "first", update(1)),
            Err(VaultError::Conflict)
        );
        state.load(&db, "first").unwrap();
        state.commit(&mut db, "first", update(1)).unwrap();
        assert_eq!(select(&state.account, -1, -1).unwrap()["start"], 0);
        assert!(select(&state.account, -2, -1).is_none());
    }
}
