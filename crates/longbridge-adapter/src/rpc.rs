use crate::{FeedError, Result};
use serde_json::{json, Value};
use std::{collections::BTreeMap, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

const FRAME_LIMIT: u64 = 8 * 1024 * 1024;

pub(super) enum Read<'a> {
    Initialize,
    Days(&'a str, chrono::NaiveDate, chrono::NaiveDate),
    Balance,
    Positions,
    Executions(&'a str, &'a str),
    Cash(&'a str, &'a str),
    Quotes(&'a [String]),
    Subscribe(&'a [String]),
    Unsubscribe(&'a [String]),
    Watchlist,
    Daily(&'a str),
    Since(&'a str, chrono::NaiveDate),
    Expiries(&'a str),
    Chain(&'a str, chrono::NaiveDate),
    Greeks(&'a [String]),
    Options(&'a [String]),
}

impl Read<'_> {
    fn message(&self, id: u64) -> Value {
        let (method, params) = match self {
            Self::Initialize => ("initialize", json!({})),
            Self::Days(market, start, end) => (
                "quote.trading_days",
                json!({"market":market,"start":start,"end":end}),
            ),
            Self::Balance => ("trade.account_balance", json!({})),
            Self::Positions => ("trade.stock_positions", json!({})),
            Self::Executions(start, end) => {
                ("trade.history_executions", json!({"start":start,"end":end}))
            }
            Self::Cash(a, b) => ("trade.cash_flow", json!({"start":a,"end":b})),
            Self::Quotes(symbols) => ("quote.quote", json!({"symbols":symbols})),
            Self::Subscribe(symbols) => (
                "quote.subscribe",
                json!({"symbols":symbols,"fields":["quote"]}),
            ),
            Self::Unsubscribe(symbols) => ("quote.unsubscribe", json!({"symbols":symbols})),
            Self::Watchlist => ("quote.watchlist", json!({})),
            Self::Since(symbol, start) => (
                "quote.history_candlesticks_by_date",
                json!({"symbol":symbol,"period":"day","adjust":"forward","start":start}),
            ),
            Self::Daily(symbol) => (
                "quote.candlesticks",
                json!({"symbol":symbol,"period":"day","adjust":"forward","count":320}),
            ),
            Self::Expiries(symbol) => (
                "quote.option_chain_expiry_date_list",
                json!({"symbol":symbol}),
            ),
            Self::Chain(symbol, expiry_date) => (
                "quote.option_chain_info_by_date",
                json!({"symbol":symbol,"expiry_date":expiry_date}),
            ),
            Self::Greeks(symbols) => (
                "quote.calc_indexes",
                json!({"symbols":symbols,"indexes":["delta","gamma","theta","vega","rho"]}),
            ),
            Self::Options(symbols) => ("quote.option_quote", json!({"symbols":symbols})),
        };
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
    }
}

pub(super) struct Session<R, W> {
    incoming: BufReader<R>,
    outgoing: W,
    pending: Vec<u8>,
    counter: u64,
    pub quotes: BTreeMap<String, Value>,
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Session<R, W> {
    fn new(input: R, output: W) -> Self {
        Self {
            incoming: BufReader::new(input),
            outgoing: output,
            pending: Vec::new(),
            counter: 0,
            quotes: BTreeMap::new(),
        }
    }

    pub fn merge_quote(&mut self, update: &Value) {
        let Some(symbol) = update["symbol"].as_str() else {
            return;
        };
        let entry = self
            .quotes
            .entry(symbol.into())
            .or_insert_with(|| json!({}));
        if let (Some(a), Some(b)) = (
            crate::decode::timestamp(&entry["timestamp"]),
            crate::decode::timestamp(&update["timestamp"]),
        ) {
            if b < a {
                return;
            }
        }
        if let (Some(dst), Some(src)) = (entry.as_object_mut(), update.as_object()) {
            dst.extend(src.clone());
        }
    }

    async fn read(&mut self) -> Result<Value> {
        let max = FRAME_LIMIT.saturating_sub(self.pending.len() as u64);
        let n = (&mut self.incoming)
            .take(max)
            .read_until(b'\n', &mut self.pending)
            .await
            .map_err(|_| FeedError::Offline)?;
        if n == 0 || self.pending.last() != Some(&b'\n') {
            return Err(FeedError::Offline);
        }
        let parsed = serde_json::from_slice::<Value>(&self.pending);
        self.pending.clear();
        let frame = parsed.map_err(|_| FeedError::Contract)?;
        if frame["jsonrpc"] != "2.0" {
            return Err(FeedError::Contract);
        }
        if frame["method"] == "quote.updated" {
            self.merge_quote(&frame["params"]);
        }
        Ok(frame)
    }

    pub async fn next_tick(&mut self) -> Result<()> {
        self.read().await.map(|_| ())
    }

    pub async fn call(&mut self, method: Read<'_>) -> Result<Value> {
        self.counter += 1;
        let id = self.counter;
        let line = format!("{}\n", method.message(id));
        timeout(Duration::from_secs(15), async {
            self.outgoing
                .write_all(line.as_bytes())
                .await
                .map_err(|_| FeedError::Offline)?;
            self.outgoing
                .flush()
                .await
                .map_err(|_| FeedError::Offline)?;
            loop {
                let frame = self.read().await?;
                if frame["id"] != id {
                    continue;
                }
                if frame.get("error").is_some() {
                    return Err(FeedError::Unavailable);
                }
                return frame.get("result").cloned().ok_or(FeedError::Contract);
            }
        })
        .await
        .map_err(|_| FeedError::Timeout)?
    }
}

pub(super) struct Bridge {
    _process: Child,
    pub wire: Session<ChildStdout, ChildStdin>,
    pub symbols: Vec<String>,
}

pub(super) fn command() -> Result<Command> {
    let (exe, path) =
        enhance_platform::cli(enhance_platform::Tool::Longbridge).ok_or(FeedError::MissingCli)?;
    let mut cmd = Command::new(exe);
    cmd.env("PATH", path);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.kill_on_drop(true).stderr(Stdio::null());
    Ok(cmd)
}

impl Bridge {
    pub async fn connect() -> Result<Self> {
        let mut cli = command()?;
        cli.arg("serve");
        Self::open(cli).await
    }

    pub(super) async fn open(mut cli: Command) -> Result<Self> {
        let mut process = cli
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| FeedError::MissingCli)?;
        let mut wire = Session::new(
            process.stdout.take().ok_or(FeedError::Offline)?,
            process.stdin.take().ok_or(FeedError::Offline)?,
        );
        let capabilities = wire.call(Read::Initialize).await?;
        if capabilities["protocolVersion"] != "1" {
            return Err(FeedError::Contract);
        }
        Ok(Self {
            _process: process,
            wire,
            symbols: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn push_and_late_responses_do_not_replace_newer_marks() {
        let stream = concat!(
            r#"{"jsonrpc":"2.0","method":"quote.updated","params":{"symbol":"DEMO.US","timestamp":300,"last_done":"9"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":99,"result":false}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":1,"result":true}"#,
            "\n"
        );
        let mut s = Session::new(stream.as_bytes(), Vec::new());
        s.merge_quote(&json!({"symbol":"DEMO.US","prev_close":"1","timestamp":100}));
        assert_eq!(s.call(Read::Balance).await.unwrap(), true);
        s.merge_quote(&json!({"symbol":"DEMO.US","last_done":"2","timestamp":200}));
        assert_eq!(s.quotes["DEMO.US"]["last_done"], "9");
        assert_eq!(s.quotes["DEMO.US"]["prev_close"], "1");
        let req: Value = serde_json::from_slice(&s.outgoing).unwrap();
        assert_eq!(req["method"], "trade.account_balance");
        assert_eq!(s.next_tick().await, Err(FeedError::Offline));
    }
}
