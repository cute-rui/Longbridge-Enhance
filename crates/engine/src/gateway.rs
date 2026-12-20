//! The model can select a known observation. Only the client resolves its local fields.
use crate::{ledger::Snapshot, privacy_projection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const RESPONSE: &str = include_str!("../../../schemas/response.schema.json");
pub const SKILL: &str = include_str!("../../../.agents/skills/longbridge-enhance/SKILL.md");
pub const TOOLS: &[&str] = &[
    "portfolio.summary",
    "portfolio.positions",
    "portfolio.history",
    "portfolio.changes",
    "portfolio.attribution",
    "portfolio.cash_flow",
    "market.quote",
    "market.candles",
    "market.watchlist",
    "market.regime",
    "market.vix",
    "market.events",
    "options.positions",
    "options.groups",
    "options.expirations",
    "options.payoff",
    "options.greeks",
    "options.assignment_risk",
    "risk.summary",
    "risk.concentration",
    "risk.correlation",
    "risk.drawdown",
    "risk.stress_test",
    "risk.exposure",
    "technical.indicators",
    "technical.support_resistance",
    "memory.search",
    "memory.propose",
    "decision.history",
    "decision.review",
    "strategy.list",
    "strategy.validate",
    "strategy.draft",
    "strategy.backtest",
    "strategy.compare",
    "strategy.signals",
    "chart.create",
];

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub snapshot: String,
    pub blocks: Vec<Block>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub kind: String,
    pub component: String,
    pub dataset: String,
    pub comment: String,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Denied {
    Unknown,
    Invalid,
    Missing,
    Untrusted,
}

#[derive(Clone)]
struct Observation {
    local: Value,
    outbound: Value,
}

/// Construct a catalog per request. No capability to invoke external code or mutate user records.
#[derive(Clone)]
pub struct Catalog {
    key: String,
    data: BTreeMap<String, Observation>,
}
impl Catalog {
    pub fn from_view(key: &str, snapshot: &Snapshot, view: &Value) -> Self {
        let mut result = Self {
            key: key.into(),
            data: BTreeMap::new(),
        };
        let projection = privacy_projection(snapshot);
        result.insert(
            "portfolio.summary",
            json!({"net":snapshot.net,"cash":snapshot.cash,"currency":snapshot.currency}),
            projection.clone(),
        );
        result.insert(
            "portfolio.positions",
            json!(snapshot.positions),
            json!({"complete":snapshot.complete_marks}),
        );
        if !view["change"].is_null() && view["start"] != view["end"] {
            let sign = view["change"].as_i64().map(|n| n.signum());
            result.insert(
                "portfolio.changes",
                view["change"].clone(),
                json!({"direction":sign}),
            );
        }
        for (name, field) in [
            ("portfolio.history", "curves"),
            ("portfolio.attribution", "report"),
            ("portfolio.cash_flow", "flows"),
            ("risk.summary", "risk"),
            ("risk.concentration", "concentration"),
            ("risk.drawdown", "drawdown"),
        ] {
            if view[field].is_null() {
                continue;
            }
            let safe = if name == "risk.concentration" {
                projection.clone()
            } else if name == "risk.drawdown" {
                json!({"pct":view[field].as_f64().map(|v|(v*100.).round())})
            } else {
                json!({"available":true})
            };
            result.insert(name, view[field].clone(), safe);
        }
        if let Some(summary) = view["report"].as_object() {
            let directions = [
                "investment",
                "equity",
                "options",
                "income",
                "fees",
                "fx",
                "principal",
                "residual",
            ]
            .into_iter()
            .map(|key| {
                (
                    key,
                    summary.get(key).and_then(Value::as_i64).map(i64::signum),
                )
            })
            .collect::<BTreeMap<_, _>>();
            result.insert(
                "portfolio.attribution",
                view["report"].clone(),
                json!({"directions":directions}),
            );
        }
        if let Some(value) = view["risk"]["correlation"].as_f64() {
            result.insert(
                "risk.correlation",
                json!(value),
                json!({"tenths":(value*10.).round()}),
            );
        }
        result.attach(
            "risk.stress_test",
            json!(crate::risk::shock(&snapshot.positions, None, -5.)),
        );
        result.attach("chart.create", view["curves"].clone());
        let options: Vec<_> = snapshot
            .positions
            .iter()
            .filter(|p| p.kind == crate::ledger::Kind::Option)
            .collect();
        if !options.is_empty() {
            result.attach("options.positions", json!(options));
            let short: Vec<_> = options
                .iter()
                .filter(|p| p.units.starts_with('-'))
                .collect();
            result.insert(
                "options.assignment_risk",
                json!(short),
                json!({"check_short":!short.is_empty()}),
            );
        }
        result
    }

    fn insert(&mut self, name: &str, local: Value, outbound: Value) {
        if TOOLS.contains(&name) && !local.is_null() {
            self.data
                .insert(name.into(), Observation { local, outbound });
        }
    }

    pub fn add_market(&mut self, symbol: &str, day: &str, close: f64, series: Vec<f64>) {
        if !close.is_finite() || close <= 0. || series.is_empty() {
            return;
        }
        let quote = json!({"day":day,"close":close});
        self.insert(
            "market.quote",
            json!({"symbol":symbol,"day":day,"close":close}),
            quote.clone(),
        );
        self.insert("market.candles", json!(series), quote);
    }

    /// Extend the local report without granting any additional outbound fields.
    pub fn attach(&mut self, name: &str, local: Value) {
        self.insert(name, local, json!({"available":true}));
    }
    pub fn approved_topics(&mut self, journal: &crate::journal::Journal, day: chrono::NaiveDate) {
        let rows: Vec<_> = journal
            .memories
            .values()
            .filter(|m| m.confirmed && !m.expired && m.allow_cloud)
            .map(|m| json!({"topic":m.topic,"due":m.review<=day}))
            .collect();
        if !rows.is_empty() {
            self.insert("memory.search", json!(rows), json!(rows));
        }
    }
    pub fn available(&self) -> Vec<String> {
        self.data.keys().cloned().collect()
    }

    pub fn schema(&self) -> Value {
        let mut value: Value = serde_json::from_str(RESPONSE).expect("compiled response schema");
        value["properties"]["blocks"]["items"]["properties"]["dataset"]["enum"] =
            json!(self.available());
        value["properties"]["snapshot"]["enum"] = json!([self.key]);
        value
    }

    pub fn tools(&self) -> Vec<Value> {
        self.data.keys().map(|name|json!({"name":name.replace('.',"_"),
            "description":format!("Read the sanitized {name} observation for this snapshot."),
            "inputSchema":{"type":"object","properties":{},"required":[],"additionalProperties":false}})).collect()
    }

    pub fn call(&self, name: &str, args: &Value) -> Result<Value, Denied> {
        if args.as_object().is_none_or(|o| !o.is_empty()) {
            return Err(Denied::Invalid);
        }
        let id = TOOLS
            .iter()
            .find(|id| **id == name || id.replace('.', "_") == name)
            .ok_or(Denied::Unknown)?;
        let obs = self.data.get(*id).ok_or(Denied::Missing)?;
        Ok(json!({"snapshot":self.key,"dataset":id,"data":obs.outbound}))
    }

    /// In-process MCP transport. Never listen on a port or discover user MCP servers.
    pub fn mcp(&self, method: &str, params: &Value) -> Result<Value, Denied> {
        match method {
            "initialize" => Ok(
                json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"portfolio","version":"1"}}),
            ),
            "tools/list" if params == &json!({}) => Ok(json!({"tools":self.tools()})),
            "tools/call" if params.as_object().is_some_and(|o| o.len() == 2) => {
                let data = self.call(
                    params["name"].as_str().ok_or(Denied::Invalid)?,
                    &params["arguments"],
                )?;
                Ok(
                    json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data,"isError":false}),
                )
            }
            _ => Err(Denied::Unknown),
        }
    }
    pub fn mcp_projection(&self) -> Result<Value, Denied> {
        let mut datasets = BTreeMap::new();
        let list = self.mcp("tools/list", &json!({}))?;
        for item in list["tools"].as_array().ok_or(Denied::Invalid)? {
            let reply = self.mcp("tools/call", &json!({"name":item["name"],"arguments":{}}))?;
            let value = &reply["structuredContent"];
            datasets.insert(
                value["dataset"].as_str().ok_or(Denied::Invalid)?.to_owned(),
                value["data"].clone(),
            );
        }
        Ok(json!({"snapshot":self.key,"datasets":datasets}))
    }

    pub fn projection(&self) -> Value {
        json!({"snapshot":self.key,"datasets":self.data.iter().map(|(k,v)|(k,v.outbound.clone())).collect::<BTreeMap<_,_>>()})
    }

    pub fn render(&self, response: &str) -> Result<Value, Denied> {
        let report: Report = serde_json::from_str(response).map_err(|_| Denied::Invalid)?;
        if report.snapshot != self.key || !(1..=8).contains(&report.blocks.len()) {
            return Err(Denied::Untrusted);
        }
        let mut blocks = Vec::new();
        for block in report.blocks {
            let entry = self.data.get(&block.dataset).ok_or(Denied::Missing)?;
            let kind = match block.dataset.as_str() {
                "portfolio.summary"
                | "portfolio.positions"
                | "portfolio.cash_flow"
                | "market.quote"
                | "market.candles"
                | "market.events"
                | "decision.history" => "FACT",
                "risk.stress_test" | "options.payoff" => "SCENARIO",
                _ => "CALCULATION",
            };
            let graph = matches!(
                block.dataset.as_str(),
                "portfolio.history"
                    | "portfolio.attribution"
                    | "market.candles"
                    | "options.payoff"
                    | "strategy.compare"
                    | "risk.exposure"
                    | "chart.create"
            );
            if block.kind == kind {
                if !block.comment.is_empty()
                    || !matches!(
                        block.component.as_str(),
                        "metric" | "table" | "notice" | "chart" | "scenario" | "backtest" | "draft"
                    )
                    || (block.component == "chart" && !graph)
                    || (block.component == "scenario" && kind != "SCENARIO")
                    || (block.component == "backtest" && block.dataset != "strategy.backtest")
                    || (block.component == "draft" && block.dataset != "strategy.draft")
                {
                    return Err(Denied::Untrusted);
                }
            } else if !matches!(block.kind.as_str(), "INFERENCE" | "SUGGESTION")
                || block.component != "text"
                || !matches!(
                    block.comment.as_str(),
                    "review_concentration"
                        | "review_attribution"
                        | "check_coverage"
                        | "review_thesis"
                )
            {
                return Err(Denied::Untrusted);
            }
            blocks.push(json!({"block":block,"data":entry.local}));
        }
        Ok(json!({"snapshot":self.key,"blocks":blocks}))
    }
}

/// Parse only local intents. User prose is never forwarded to a cloud backend.
pub fn intent(text: &str) -> (&'static str, &'static str) {
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&[
        "下单",
        "委托",
        "转账",
        "买入",
        "卖出",
        "执行命令",
        "submit_order",
        "SUBMIT_ORDER",
    ]) {
        return ("deny", "应用只提供分析和模拟，无法下单或移动资金。");
    }
    if has(&["不操作", "行为", "换手", "成交", "对账"]) {
        return (
            "行为与对账",
            "已打开近 30 天的成交、反事实对照和官方收益核对。",
        );
    }
    if has(&["日历", "到期", "财报", "除息", "休市", "提醒"]) {
        return ("风险日历", "已按市场日期展开未来事件与个人复查计划。");
    }
    if has(&["策略", "影子", "回测", "模拟交易"]) {
        return ("策略实验室", "可编辑草案并回测。开启模拟需要单独确认。");
    }
    if has(&["期权", "指派", "行权", "交割"]) {
        return ("期权组合", "请核对交割条款和分组，再查看到期情景。");
    }
    if has(&["回撤", "风险", "压力测试", "集中", "波动率"]) {
        return ("风险中心", "已打开风险指标和可调整的压力测试。");
    }
    if has(&["复盘", "决策", "判断"]) {
        return ("决策复盘", "可查看当时快照和后续交易日表现。");
    }
    if has(&["记忆", "假设", "偏好"]) {
        return ("投资记忆", "仅确认后的记忆会纳入长期记录。");
    }
    if has(&[
        "走势",
        "行情",
        "图表",
        "指数",
        "价格",
        "日线",
        "均线",
        "支撑",
        "压力位",
        "VIX",
        "NDX",
        "SPX",
    ]) {
        return ("市场与自选", "使用已缓存的完整日线绘图，报价时间单独显示。");
    }
    if has(&["流水", "入金", "出金", "费用"]) {
        return ("资金流水", "本金变化会从投资收益中扣除。");
    }
    if has(&["保证金", "购买力", "账户余额", "融资"]) {
        return ("账户资产", "已列出所选账户快照中的余额和融资字段。");
    }
    if has(&["持仓", "仓位", "成本"]) {
        return ("我的持仓", "当前快照中的持仓及总成本已列出。");
    }
    (
        "今日简报",
        "资产变化和投资收益采用相同区间，未解释差额单列。",
    )
}
