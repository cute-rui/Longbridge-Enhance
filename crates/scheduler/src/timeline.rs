use super::*;
use chrono::{Days, Local};
use enhance_engine::{demo, ledger::Kind};
use longbridge_adapter::calendar::{enrich, expiration, today, Event, SOURCES};

pub(super) async fn sync(state: Shared) {
    loop {
        sleep(Duration::from_secs(5)).await;
        let Some(profile) = state.lock().ok().and_then(|s| {
            (s.status == "connected"
                && (at_least_an_hour(s.notes.schedule.updated)
                    || (s.notes.audit.is_none()
                        && s.account.snapshots.len() > 1
                        && Utc::now().timestamp() - s.notes.schedule.updated >= 60)))
                .then(|| s.profile.clone())
                .flatten()
        }) else {
            continue;
        };
        let Ok(mut feed) = Feed::connect().await else {
            sleep(Duration::from_secs(60)).await;
            continue;
        };
        let mut schedule = feed.sessions().await;
        let range = state.lock().ok().and_then(|s| {
            let b = s.account.snapshots.last()?;
            let a = s
                .account
                .snapshots
                .iter()
                .find(|v| v.at >= b.at - 30 * 86400 && v.at < b.at)?;
            let tape = s
                .notes
                .db
                .as_ref()?
                .get(&profile, "contracts", &b.at.to_string())
                .ok()
                .flatten()
                .unwrap_or_default();
            Some((a.clone(), b.clone(), tape))
        });
        let audit = if let Some((a, b, tape)) = range {
            feed.audit(&a, &b, &tape).await
        } else {
            None
        };
        drop(feed);
        enrich(&mut schedule).await;
        if longbridge_adapter::identity().await != Ok(Some(profile.clone())) {
            continue;
        }
        if let Ok(mut s) = state.lock() {
            if s.profile.as_ref() != Some(&profile) {
                continue;
            }
            if let Some(db) = &s.notes.db {
                if db.put(&profile, "market", "schedule", &schedule).is_err() {
                    continue;
                }
            }
            if let Some(audit) = audit {
                if let Some(db) = &s.notes.db {
                    if db.put(&profile, "review", "month", &audit).is_ok() {
                        s.notes.audit = Some(audit);
                    }
                }
            }
            s.account.last_close = schedule.close(&s.account);
            s.notes.schedule = schedule;
            s.revision = s.revision.wrapping_add(1);
        }
    }
}

impl Desktop {
    pub fn behavior(&self, real: bool) -> Option<Value> {
        use enhance_engine::behavior::{review, Audit};
        if real {
            let s = self.state.lock().ok()?;
            review(&s.account, s.notes.audit.as_ref()?, &s.notes.series)
        } else {
            let history = demo::history();
            let audit = Audit {
                from: history.snapshots.first()?.at,
                to: history.snapshots.last()?.at,
                entries: Some(vec![]),
                checked: vec!["DEMO.US".into(), "INDEX.US".into()],
                ..Default::default()
            };
            review(&history, &audit, &demo::series())
        }
    }
    pub fn timeline(&self, real: bool, settings: &str) -> Option<Value> {
        let mut state = self.state.lock().ok()?;
        let s = &mut *state;
        let history;
        let (notes, frame, profile) = if real {
            (
                &mut s.notes,
                s.account.snapshots.last()?,
                Some(s.profile.as_ref()?),
            )
        } else {
            history = demo::history();
            (&mut s.sandbox, history.snapshots.last()?, None)
        };
        if !settings.is_empty() {
            let mut days = settings
                .split([',', '，'])
                .map(|v| v.trim().parse::<i64>().ok())
                .collect::<Option<Vec<_>>>()?;
            if days.len() > 16 || days.iter().any(|n| !(0..=90).contains(n)) {
                return None;
            }
            days.sort_unstable_by(|a, b| b.cmp(a));
            days.dedup();
            if let Some(id) = profile {
                notes
                    .db
                    .as_ref()?
                    .put(id, "journal", "reminders", &days)
                    .ok()?;
            }
            notes.reminders = Some(days);
        }
        let offsets = notes
            .reminders
            .clone()
            .unwrap_or_else(|| vec![14, 7, 3, 1, 0]);
        let now = if real {
            Utc::now().timestamp()
        } else {
            frame.at
        };
        let us = if real {
            today("US", now)?
        } else {
            chrono::DateTime::from_timestamp(now, 0)?.date_naive()
        };
        let hk = today("HK", now)?;
        let local = if real { Local::now().date_naive() } else { us };
        let mut rows: Vec<Event> = notes
            .schedule
            .events
            .iter()
            .filter(|e| {
                let start = match e.zone.as_str() {
                    "America/New_York" => us,
                    "Asia/Hong_Kong" => hk,
                    _ => local,
                };
                (0..=14).contains(&(e.day - start).num_days())
            })
            .cloned()
            .collect();
        let mut missing = 0;
        for p in frame.positions.iter().filter(|p| p.kind == Kind::Option) {
            let Some(day) = expiration(&p.symbol).or_else(|| (!real).then_some(us + Days::new(7)))
            else {
                missing += 1;
                continue;
            };
            let left = (day - us).num_days();
            let due = offsets.contains(&left);
            if left > 14 && !due {
                continue;
            }
            let warning = if p.units.starts_with('-') {
                " · 检查提前指派"
            } else {
                ""
            };
            rows.push(Event {
                day,
                zone: "America/New_York".into(),
                source: "持仓合约代码 · 请核实条款".into(),
                updated: frame.at,
                title: if left < 0 {
                    "到期日已过 · 请同步持仓".into()
                } else {
                    format!("期权到期 · 剩余 {left} 天{warning}")
                },
                subject: p.symbol.clone(),
                due,
            });
        }
        for m in notes
            .journal
            .memories
            .values()
            .filter(|m| m.confirmed && !m.expired && m.review <= local + Days::new(14))
        {
            rows.push(Event {
                day: m.review,
                zone: "本机".into(),
                source: "投资记忆".into(),
                updated: m.versions.last()?.written,
                title: "投资假设复查".into(),
                subject: m.symbol.clone(),
                due: m.review <= local,
            });
        }
        for (id, account) in &notes.shadows {
            if !account.active {
                continue;
            }
            let hk = account.symbol.ends_with(".HK");
            let market = if hk { "HK" } else { "US" };
            let next = notes
                .schedule
                .sessions
                .iter()
                .filter(|(m, _, at)| m == market && *at > now)
                .min_by_key(|s| s.2);
            let day = if let Some((_, d, _)) = next {
                *d
            } else if !real {
                us + Days::new(1)
            } else {
                missing += 1;
                continue;
            };
            rows.push(Event {
                day,
                zone: if hk {
                    "Asia/Hong_Kong"
                } else {
                    "America/New_York"
                }
                .into(),
                source: "影子账户".into(),
                updated: frame.at,
                title: format!("收盘后检查模拟信号 · {id}"),
                subject: account.symbol.clone(),
                due: false,
            });
        }
        if !real {
            rows.push(Event {
                day: us + Days::new(4),
                zone: "America/New_York".into(),
                source: "演示日历".into(),
                updated: frame.at,
                title: "示例财报".into(),
                subject: "DEMO.US".into(),
                due: false,
            });
        }
        rows.sort_by_key(|r| (!r.due, r.day));
        Some(
            json!({"events":rows,"offsets":offsets,"missing":missing,"synced":notes.schedule.synced,"total":SOURCES,"updated":notes.schedule.updated}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reminders_cannot_cross_profiles() {
        let desktop = Desktop {
            state: Default::default(),
            sender: mpsc::channel(1).0,
            worker: None,
            stop: None,
        };
        let timeline = desktop.timeline(false, "").unwrap();
        assert_eq!(timeline["events"][0]["due"], true);
        assert!(desktop.timeline(false, "-1").is_none());
        assert_eq!(
            desktop.timeline(false, "3,3,1").unwrap()["offsets"],
            json!([3, 1])
        );
        assert!(desktop.timeline(true, "7").is_none());
    }
}
