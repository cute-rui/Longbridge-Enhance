use super::{notes::Notes, Desktop};
use chrono::NaiveDate;
use enhance_engine::{
    demo,
    ledger::{Kind, Snapshot},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use strategy_engine::{Config, Problem, Strategy, DRAFT};

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Request {
    Compose {
        phrase: String,
    },
    Study {
        draft: String,
        symbol: String,
        config: Config,
    },
    Approve {
        draft: String,
        symbol: String,
        config: Config,
        approved: bool,
    },
    List,
    Stop {
        id: String,
    },
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Shadow {
    draft: String,
    pub(super) symbol: String,
    kind: Kind,
    config: Config,
    first: NaiveDate,
    last: NaiveDate,
    pub(super) active: bool,
    rebuilt: Vec<NaiveDate>,
}

pub(super) type Shadows = BTreeMap<String, Shadow>;

fn subject(frame: &Snapshot, symbol: &str) -> Result<Kind, Problem> {
    frame
        .positions
        .iter()
        .find(|p| p.symbol == symbol)
        .map(|p| p.kind)
        .ok_or(Problem::Unsupported)
}

// All statistics and comparisons use complete runs. Bound only the desktop projection.
fn project(run:&strategy_engine::Run)->Value {
    let tail=run.fills.len().saturating_sub(5);
    let line=|values:&[f64]|->Vec<f64>{
        if values.len()<=1024 {return values.to_vec();}
        (0..1024).map(|i|values[i*(values.len()-1)/1023]).collect()
    };
    json!({"first":run.first,"last":run.last,"equity":line(&run.equity),"hold":line(&run.hold),
        "total_return":run.total_return,"hold_return":run.hold_return,"benchmark_return":run.benchmark_return,
        "drawdown":run.drawdown,"hold_drawdown":enhance_engine::risk::drawdown(&run.hold),
        "cash":run.cash,"units":run.units,"pending":run.pending,
        "fill_count":run.fills.len(),"fills":&run.fills[tail..]})
}

fn summary(s:&strategy_engine::Study)->Value {
    let stats=|r:&strategy_engine::Run|json!({"total_return":r.total_return,"drawdown":r.drawdown});
    json!({"full":project(&s.full),"train":s.train.as_ref().map(stats),"test":s.test.as_ref().map(stats),
        "rolling_count":s.rolling.len(),"worst_window":s.rolling.iter().map(|r|r.total_return).reduce(f64::min),
        "higher_cost":stats(&s.higher_cost),"higher_slippage":stats(&s.higher_slippage),"smaller_target":stats(&s.smaller_target)})
}

impl Notes {
    pub(super) fn replace_bars(&mut self, symbol:String, bars:Vec<enhance_engine::market::Bar>) {
        self.simulations.clear();
        self.series.insert(symbol, bars);
    }

    fn save_study(&mut self, profile: Option<&str>, saved: Value) -> Result<(),Problem> {
        if self.study.as_ref() == Some(&saved) {return Ok(());}
        if let Some(profile) = profile {
            self.db.as_ref().ok_or(Problem::History)?
                .put(profile,"strategies","last-study",&saved)
                .map_err(|_|Problem::History)?;
        }
        self.study=Some(saved);
        Ok(())
    }

    fn reply(&mut self, profile:Option<&str>, frame:&Snapshot, raw:&str) -> Result<String,Problem> {
        let key=(frame.at,raw.to_string());
        if let Some((response,saved))=self.simulations.get(&key) {
            if let Some(study)=saved {self.save_study(profile,study)?;}
            return Ok(response);
        }
        let request=serde_json::from_str(raw).map_err(|_|Problem::Schema)?;
        let study=matches!(request,Request::Study{..});
        let reusable=study || matches!(request,Request::List);
        let value=self.request(profile,frame,request)?;
        let result=value.to_string();
        if reusable && value.get("error").is_none() && result.len()<=512*1024 {
            let saved=if study {self.study.clone()} else {None};
            self.simulations.insert(key,(result.clone(),saved));
        }
        Ok(result)
    }

    pub(super) fn advance(&mut self, profile: Option<&str>) -> Value {
        let mut result = Vec::new();
        let mut updates = self.shadows.clone();
        for (id, s) in &mut updates {
            let Ok(strategy) = Strategy::parse(&s.draft) else {
                continue;
            };
            let Ok(prepared) = strategy.prepare(&self.series, &s.symbol, s.kind) else {
                result
                    .push(json!({"id":id,"symbol":s.symbol,"active":s.active,"unavailable":true}));
                continue;
            };
            if !s.active {
                result.push(json!({"id":id,"symbol":s.symbol,"active":false}));
                continue;
            }
            if let Ok(mut run) = prepared.paper(s.config, true, s.first, s.last) {
                for fill in &mut run.fills {
                    if fill.rebuilt && !s.rebuilt.contains(&fill.fill_day) {
                        s.rebuilt.push(fill.fill_day);
                    }
                    fill.rebuilt = s.rebuilt.contains(&fill.fill_day);
                }
                s.last = run.last;
                result.push(json!({"id":id,"symbol":s.symbol,"active":true,"run":project(&run)}));
            } else {
                result.push(json!({"id":id,"symbol":s.symbol,"active":true,"unavailable":true}));
            }
        }
        if self.save_shadows(profile, updates).is_err() {
            return json!({"error":"Storage"});
        }
        json!({"accounts":result})
    }

    fn save_shadows(&mut self, profile: Option<&str>, shadows: Shadows) -> Result<(), Problem> {
        if let Some(profile) = profile {
            self.db
                .as_ref()
                .ok_or(Problem::History)?
                .put(profile, "strategies", "paper", &shadows)
                .map_err(|_| Problem::History)?;
        }
        self.simulations.clear();
        self.shadows = shadows;
        Ok(())
    }

    fn request(
        &mut self,
        profile: Option<&str>,
        frame: &Snapshot,
        r: Request,
    ) -> Result<Value, Problem> {
        match r {
            Request::Compose { phrase } => Ok(json!({"draft":strategy_engine::compose(&phrase)?})),
            Request::Study {
                draft,
                symbol,
                config,
            } => {
                let strategy = Strategy::parse(&draft)?;
                let prepared = strategy.prepare(&self.series, &symbol, subject(frame, &symbol)?)?;
                let report = prepared.study(config)?;
                let mut comparisons = Vec::new();
                for (id, prior) in self
                    .shadows
                    .iter()
                    .filter(|(_, a)| a.symbol == symbol)
                    .take(24)
                {
                    let old = Strategy::parse(&prior.draft)?;
                    let Ok(base) = old
                        .prepare(&self.series, &symbol, prior.kind)
                        .and_then(|p| p.backtest(config))
                    else {
                        continue;
                    };
                    if base.first != report.full.first || base.last != report.full.last {
                        continue;
                    }
                    let a: Value =
                        serde_json::from_str(&prior.draft).map_err(|_| Problem::Schema)?;
                    let b: Value = serde_json::from_str(&draft).map_err(|_| Problem::Schema)?;
                    let changed: Vec<_> =
                        ["indicators", "rules", "risk", "requirements", "universe"]
                            .into_iter()
                            .filter(|name| a[*name] != b[*name])
                            .collect();
                    comparisons.push(json!({"id":id,"changed":changed,"lift":report.full.total_return-base.total_return,"drawdown":report.full.drawdown-base.drawdown}));
                }
                let saved = json!({"at":frame.at,"summary":{"total_return":report.full.total_return,"hold_return":report.full.hold_return,"drawdown":report.full.drawdown},
                    "draft":serde_json::from_str::<Value>(&draft).map_err(|_|Problem::Schema)?,
                    "comparisons":comparisons,"pending":report.full.pending,"dates":[report.full.first,report.full.last]});
                self.save_study(profile,saved)?;
                Ok(json!({"report":summary(&report),"version":strategy.version(),"comparisons":comparisons}))
            }
            Request::Approve {
                draft,
                symbol,
                config,
                approved,
            } => {
                if !approved {
                    return Err(Problem::ReviewRequired);
                }
                let strategy = Strategy::parse(&draft)?;
                let kind = subject(frame, &symbol)?;
                let prepared = strategy.prepare(&self.series, &symbol, kind)?;
                let last = prepared.backtest(config)?.last;
                let (name, version) = strategy.version();
                let id = format!("{name} · {version} · {symbol}");
                if self.shadows.contains_key(&id) {
                    return Err(Problem::Duplicate);
                }
                let mut rows = self.shadows.clone();
                rows.insert(
                    id,
                    Shadow {
                        draft,
                        config,
                        kind,
                        symbol,
                        first: last,
                        last,
                        active: true,
                        rebuilt: Vec::new(),
                    },
                );
                self.save_shadows(profile, rows)?;
                Ok(self.advance(profile))
            }
            Request::Stop { id } => {
                let mut rows = self.shadows.clone();
                rows.get_mut(&id).ok_or(Problem::UnknownInput)?.active = false;
                self.save_shadows(profile, rows)?;
                Ok(self.advance(profile))
            }
            Request::List => Ok(self.advance(profile)),
        }
    }
}

impl Desktop {
    pub fn strategy_json(&self, real: bool, raw: &str) -> String {
        if raw.is_empty() {
            return json!({"draft":DRAFT}).to_string();
        }
        if raw.len() > 96 * 1024 {
            return json!({"error":"Schema"}).to_string();
        }
        let Ok(mut state) = self.state.lock() else {
            return json!({"error":"Storage"}).to_string();
        };
        let s = &mut *state;
        let result = if real {
            match (s.profile.as_deref(), s.account.snapshots.last()) {
                (Some(profile), Some(frame)) => s.notes.reply(Some(profile), frame, raw),
                _ => Err(Problem::History),
            }
        } else {
            if s.sandbox.series.is_empty() {
                s.sandbox.series = demo::series();
            }
            s.sandbox
                .reply(None, demo::shared_history().snapshots.last().unwrap(), raw)
        };
        result.unwrap_or_else(|problem| json!({"error":problem}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_freezes_the_version_and_replays_only_new_sessions() {
        let mut notes = Notes {
            series: demo::series(),
            ..Default::default()
        };
        let history = demo::history();
        let frame = history.snapshots.last().unwrap();
        let order = |approved| Request::Approve {
            draft: DRAFT.into(),
            symbol: "DEMO.US".into(),
            config: Config {
                capital: 10000.,
                initial_weight: 1.,
                commission_bps: 2.,
                slippage_bps: 1.,
            },
            approved,
        };
        assert_eq!(
            notes.request(None, frame, order(false)),
            Err(Problem::ReviewRequired)
        );
        assert!(notes.shadows.is_empty());
        let state = notes.request(None, frame, order(true)).unwrap();
        assert_eq!(
            state["accounts"][0]["run"]["equity"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            notes.request(None, frame, order(true)),
            Err(Problem::Duplicate)
        );
        for data in notes.series.values_mut() {
            let mut bar = *data.last().unwrap();
            bar.day = bar.day.succ_opt().unwrap();
            data.push(bar);
        }
        let update = notes.advance(None);
        assert_eq!(
            update["accounts"][0]["run"]["equity"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(notes.advance(None), update);
    }
}
