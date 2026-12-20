use super::*;
use enhance_engine::gateway::{Catalog, SKILL};
use std::path::PathBuf;
use tokio::sync::watch;

const DISABLED: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "apply_patch_freeform",
    "plugins",
    "apps",
    "multi_agent",
    "multi_agent_v2",
    "hooks",
    "js_repl",
    "web_search_request",
    "image_generation",
    "view_image",
    "memory_tool",
    "code_mode",
    "in_app_browser",
];

pub(super) fn overrides() -> Vec<String> {
    let mut config = vec![
        "sandbox_mode=\"read-only\"".into(),
        "approval_policy=\"never\"".into(),
        "web_search=\"disabled\"".into(),
        "history.persistence=\"none\"".into(),
        "mcp_servers={}".into(),
        "model_provider=\"openai\"".into(),
    ];
    config.extend(DISABLED.iter().map(|name| format!("features.{name}=false")));
    config
}

fn closed(config: &Value, mcp: &Value) -> bool {
    let absent =
        |key: &str| config[key].is_null() || config[key].as_object().is_some_and(|o| o.is_empty());
    config["sandbox_mode"] == "read-only"
        && config["approval_policy"] == "never"
        && config["web_search"] == "disabled"
        && config["model_provider"] == "openai"
        && DISABLED
            .iter()
            .all(|name| config["features"][*name] == false)
        && [
            "hooks",
            "mcp_servers",
            "plugins",
            "model_providers",
            "developer_instructions",
            "instructions",
            "notify",
            "model_instructions_file",
        ]
        .iter()
        .all(|key| absent(key))
        && mcp["data"].as_array().is_some_and(|items| items.is_empty())
        && mcp["nextCursor"].is_null()
}

fn verify_thread(response: &Value) -> bool {
    response["sandbox"]["type"] == "readOnly"
        && response["sandbox"]["networkAccess"] == false
        && response["approvalPolicy"] == "never"
        && response["modelProvider"] == "openai"
        && response["thread"]["ephemeral"] == true
        && response["thread"]["id"].is_string()
}

#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum Mode {
    Brief,
    Quick,
    Standard,
    Deep,
    Review,
    Strategy,
}

pub struct AnalysisRequest {
    pub directory: PathBuf,
    pub mode: Mode,
    pub model: Option<String>,
    pub automatic: bool,
    pub catalog: Catalog,
}

impl AnalysisRequest {
    pub(super) fn instructions(&self) -> String {
        let rules="Only use supplied datasets. Return an empty comment on data blocks. FACT for portfolio.summary, portfolio.positions, portfolio.cash_flow, market.quote, market.candles, market.events and decision.history. SCENARIO for risk.stress_test and options.payoff. Use CALCULATION for other metrics. For INFERENCE or SUGGESTION use component text and one code from review_concentration, review_attribution, check_coverage, review_thesis. No numbers or prose in comments.";
        format!("{SKILL}\n{rules}")
    }
    pub fn prompt(&self) -> String {
        let task = match self.mode {
            Mode::Quick => "选择最相关的概览。",
            Mode::Brief => "解释快照变化，优先展示本金、归因与缺失数据。",
            Mode::Standard => "按可用数据说明变化与风险，优先列出最大风险。",
            Mode::Deep => "对比区间收益、持仓集中度、回撤和数据缺口。",
            Mode::Review => "复查决策与历史记录，缺少记录时仅说明覆盖不足。",
            Mode::Strategy => "选择已有的停用策略草案与模拟结果，不授权启用。",
        };
        format!("{task}\n{}", self.catalog.projection())
    }
}

impl CodexManager {
    pub async fn analyze(
        &mut self,
        req: &AnalysisRequest,
        mut stop: watch::Receiver<bool>,
        progress: impl Fn(usize),
    ) -> Result<Value> {
        let status = self.status().await?;
        if !status.subscription || status.exhausted || (req.automatic && !status.allow_automatic())
        {
            return Err(Error::NoQuota);
        }
        if req
            .model
            .as_ref()
            .is_some_and(|model| !status.models.contains(model))
        {
            return Err(Error::Rejected);
        }
        let config = self
            .request(
                "config/read",
                json!({"includeLayers":false,"cwd":req.directory}),
            )
            .await?;
        let mcp = self
            .request("mcpServerStatus/list", json!({"limit":1}))
            .await?;
        if !closed(&config["config"], &mcp) {
            return Err(Error::UnsafeConfig);
        }
        let mut params = json!({"cwd":req.directory,"sandbox":"read-only","approvalPolicy":"never","ephemeral":true,
            "model":req.model,"modelProvider":"openai","dynamicTools":req.catalog.tools(),
            "baseInstructions":req.instructions()});
        let (thread, transport) = match self.request("thread/start", params.clone()).await {
            Ok(thread) => (thread, "dynamic"),
            Err(Error::Rejected) => {
                // Compatibility retry occurs before a turn exists, with identical isolation.
                // Resolve all tool observations through a private MCP adapter instead.
                if req.catalog.mcp_projection().map_err(|_| Error::Rejected)?
                    != req.catalog.projection()
                {
                    return Err(Error::Rejected);
                }
                params
                    .as_object_mut()
                    .ok_or(Error::Rejected)?
                    .remove("dynamicTools");
                (self.request("thread/start", params).await?, "local-mcp")
            }
            Err(e) => return Err(e),
        };
        if !verify_thread(&thread) {
            return Err(Error::UnsafeConfig);
        }
        let thread_id = &thread["thread"]["id"];
        let effort = match req.mode {
            Mode::Deep => "high",
            Mode::Quick => "low",
            _ => "medium",
        };
        let params = json!({"threadId":thread_id,"effort":effort,"approvalPolicy":"never","sandboxPolicy":{"type":"readOnly","networkAccess":false},
            "input":[{"type":"text","text":req.prompt()}],"outputSchema":req.catalog.schema()});
        if *stop.borrow() {
            return Err(Error::Interrupted);
        }
        let started = self.request("turn/start", params).await?;
        let turn_id = started["turn"]["id"].as_str().ok_or(Error::Incompatible)?;
        let listen = async {
            let mut size = 0;
            let mut output = None;
            for _ in 0..4096 {
                let msg = self.receive().await?;
                let p = &msg["params"];
                if let Some(id) = msg.get("id") {
                    if msg["method"] != "item/tool/call"
                        || p["threadId"] != *thread_id
                        || p["turnId"] != turn_id
                    {
                        self.send(
                            json!({"id":id,"error":{"code":-32601,"message":"Access denied"}}),
                        )
                        .await?;
                        return Err(Error::Rejected);
                    }
                    let tool = p["tool"].as_str().ok_or(Error::Rejected)?;
                    let value = req
                        .catalog
                        .call(tool, &p["arguments"])
                        .map_err(|_| Error::Rejected)?;
                    self.send(json!({"id":id,"result":{"success":true,"contentItems":[{"type":"inputText","text":value.to_string()}]}})).await?;
                    continue;
                }
                if p["threadId"] != *thread_id {
                    continue;
                }
                match msg["method"].as_str() {
                    Some("item/agentMessage/delta") if p["turnId"] == turn_id => {
                        size += p["delta"].as_str().map_or(0, str::len);
                        if size > 65536 {
                            return Err(Error::Rejected);
                        }
                        progress(size);
                    }
                    Some("item/completed")
                        if p["turnId"] == turn_id && p["item"]["type"] == "agentMessage" =>
                    {
                        output = p["item"]["text"].as_str().map(str::to_owned);
                    }
                    Some("turn/completed") if p["turn"]["id"] == turn_id => {
                        if p["turn"]["status"] != "completed" {
                            return Err(Error::Rejected);
                        }
                        return req
                            .catalog
                            .render(&output.ok_or(Error::Incompatible)?)
                            .map_err(|_| Error::Rejected);
                    }
                    Some("error") => return Err(Error::Rejected),
                    _ => {}
                }
            }
            Err(Error::Rejected)
        };
        let failure = tokio::select! {
            _=stop.changed()=>Error::Interrupted,
            response=timeout(Duration::from_secs(120),listen)=>match response{
                Ok(Ok(result))=>return Ok(json!({"rendered":result,"transport":transport,"effort":effort,"model":thread["model"]})),
                Ok(Err(e))=>e,
                Err(_)=>Error::Timeout,
            }
        };
        let _ = self
            .request(
                "turn/interrupt",
                json!({"threadId":thread_id,"turnId":turn_id}),
            )
            .await;
        Err(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsafe_or_missing_settings_prevent_analysis() {
        let mut cfg = json!({"sandbox_mode":"read-only","approval_policy":"never","web_search":"disabled","model_provider":"openai","features":{}});
        for name in DISABLED {
            cfg["features"][*name] = json!(false);
        }
        assert!(closed(&cfg, &json!({"data":[]})));
        assert!(!closed(&cfg, &json!({"data":[{}]})));
        cfg["features"]["shell_tool"] = json!(true);
        assert!(!closed(&cfg, &json!({"data":[]})));
        assert!(!verify_thread(
            &json!({"sandbox":{"type":"dangerFullAccess"}})
        ));
    }

    #[tokio::test]
    async fn stdio_tool_call_only_sees_a_coarse_projection() {
        use enhance_engine::{dashboard, demo};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut spawn = Command::new(if cfg!(windows) { "python" } else { "python3" });
        spawn
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/codex.py"
            ))
            .args(DISABLED);
        let mut manager = CodexManager::open(spawn).await.unwrap();
        let history = demo::history();
        let snapshot = &history.snapshots[29];
        let catalog = Catalog::from_view(
            "synthetic",
            snapshot,
            &dashboard::overview(&history, 0, 29).unwrap(),
        );
        let request = AnalysisRequest {
            directory: ".".into(),
            mode: Mode::Brief,
            automatic: true,
            model: None,
            catalog,
        };
        let (_tx, rx) = watch::channel(false);
        let streamed = AtomicUsize::new(0);
        let answer = manager
            .analyze(&request, rx, |n| streamed.store(n, Ordering::SeqCst))
            .await
            .unwrap();
        assert_eq!(streamed.load(Ordering::SeqCst), 7);
        assert_eq!(answer["rendered"]["blocks"][0]["data"]["net"], snapshot.net);
    }
}
