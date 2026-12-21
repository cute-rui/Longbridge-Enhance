#![forbid(unsafe_code)]
//! Local Codex App Server client. Account queries never start a turn.
mod provider;
pub use provider::Provider;
mod turn;
use serde::Serialize;
use serde_json::{json, Value};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
pub use turn::{AnalysisRequest, Mode};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Error {
    Missing,
    Offline,
    Incompatible,
    Rejected,
    Timeout,
    UnsafeConfig,
    Interrupted,
    NoQuota,
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Default, Clone, Serialize)]
pub struct Status {
    pub installed: bool,
    pub signed_in: bool,
    pub subscription: bool,
    pub used: Option<u64>,
    pub reset: Option<i64>,
    pub exhausted: bool,
    pub models: Vec<String>,
}

impl Status {
    pub fn allow_automatic(&self) -> bool {
        self.signed_in && self.subscription && !self.exhausted && self.used.is_some_and(|n| n < 100)
    }
    fn read_limits(&mut self, result: &Value) {
        let bucket = if result["rateLimitsByLimitId"]["codex"].is_object() {
            &result["rateLimitsByLimitId"]["codex"]
        } else {
            &result["rateLimits"]
        };
        self.exhausted = !bucket["rateLimitReachedType"].is_null();
        self.used = None;
        self.reset = None;
        for name in ["primary", "secondary"] {
            let item = &bucket[name];
            if item.is_null() {
                continue;
            }
            let Some(used) = item["usedPercent"].as_u64() else {
                self.used = None;
                self.reset = None;
                return;
            };
            self.exhausted |= used >= 100;
            if self.used.is_none_or(|v| used >= v) {
                self.used = Some(used);
                self.reset = item["resetsAt"].as_i64();
            }
        }
    }
}

pub struct CodexManager {
    _process: Child,
    reader: BufReader<ChildStdout>,
    writer: ChildStdin,
    next: u64,
}

impl CodexManager {
    pub async fn connect(dir: &Path) -> Result<Self> {
        let (exe, path) =
            enhance_platform::cli(enhance_platform::Tool::Codex).ok_or(Error::Missing)?;
        let mut spawn = Command::new(exe);
        spawn.env("PATH", path);
        #[cfg(windows)]
        spawn.creation_flags(0x08000000);
        spawn.current_dir(dir);
        for option in turn::overrides() {
            spawn.arg("-c").arg(option);
        }
        spawn.args(["app-server", "--listen", "stdio://"]);
        Self::open(spawn).await
    }
    async fn open(mut spawn: Command) -> Result<Self> {
        let mut child = spawn
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Error::Missing)?;
        let mut manager = Self {
            reader: BufReader::new(child.stdout.take().ok_or(Error::Offline)?),
            writer: child.stdin.take().ok_or(Error::Offline)?,
            _process: child,
            next: 0,
        };
        manager.request("initialize",json!({"clientInfo":{"name":"longbridge_enhance","title":"Longbridge Enhance","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}})).await?;
        manager.send(json!({"method":"initialized"})).await?;
        Ok(manager)
    }

    async fn send(&mut self, data: Value) -> Result<()> {
        let frame = format!("{data}\n");
        self.writer
            .write_all(frame.as_bytes())
            .await
            .map_err(|_| Error::Offline)?;
        self.writer.flush().await.map_err(|_| Error::Offline)
    }

    async fn receive(&mut self) -> Result<Value> {
        let mut line = Vec::new();
        (&mut self.reader)
            .take(4 * 1024 * 1024)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| Error::Offline)?;
        if line.last() != Some(&b'\n') {
            return Err(Error::Offline);
        }
        serde_json::from_slice(&line).map_err(|_| Error::Incompatible)
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next += 1;
        let id = self.next;
        timeout(Duration::from_secs(8), async {
            self.send(json!({"id":id,"method":method,"params":params}))
                .await?;
            loop {
                let message = self.receive().await?;
                if message.get("method").is_some() {
                    if let Some(call) = message.get("id") {
                        self.send(
                            json!({"id":call,"error":{"code":-32601,"message":"Not allowed"}}),
                        )
                        .await?;
                    }
                    continue;
                }
                if message["id"] != id {
                    continue;
                }
                return message.get("result").cloned().ok_or(Error::Rejected);
            }
        })
        .await
        .map_err(|_| Error::Timeout)?
    }

    pub async fn status(&mut self) -> Result<Status> {
        let data = self
            .request("account/read", json!({"refreshToken":false}))
            .await?;
        let mut state = Status {
            installed: true,
            signed_in: data["account"].is_object(),
            subscription: data["account"]["type"] == "chatgpt",
            ..Status::default()
        };
        if state.subscription {
            if let Ok(limits) = self.request("account/rateLimits/read", json!({})).await {
                state.read_limits(&limits);
            }
        }
        if state.signed_in {
            if let Ok(list) = self.request("model/list", json!({"limit":100})).await {
                state.models = list["data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| m["id"].as_str().map(str::to_owned))
                    .collect();
            }
        }
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_requires_a_subscription_and_known_remaining_quota() {
        let mut state = Status {
            signed_in: true,
            subscription: true,
            ..Status::default()
        };
        assert!(!state.allow_automatic());
        state.read_limits(&json!({"rateLimits":{"primary":{"usedPercent":30},"secondary":{"usedPercent":100,"resetsAt":99}}}));
        assert_eq!(state.reset, Some(99));
        assert!(!state.allow_automatic());
        state.read_limits(&json!({"rateLimits":{"primary":{"usedPercent":21}}}));
        assert!(state.allow_automatic());
        state.subscription = false;
        assert!(!state.allow_automatic());
    }
}
