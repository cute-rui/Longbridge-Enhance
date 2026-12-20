# Longbridge Enhance v2.0 · 产品与工程规划

> 本文描述目标设计。当前实现与 CI 覆盖范围见 [README](README.md)。
> 所有示例持仓、金额、比例、阈值和证券代号均为演示用合成数据。公开指数名称仅用于描述接口和算法。
> 本项目仅用于分析与模拟，不提交真实委托。

## 一、产品定位

Longbridge Enhance 是一个长期了解你投资行为、持仓结构和风险偏好的个人 AI 投资助手。v2.0 重点强化 **个人投资记忆、盈亏变化归因、期权风控、决策复盘和策略验证**。

它每天需要回答六个问题。

1. 我的资产发生了什么变化？
2. 为什么会发生这些变化？
3. 我的哪些风险正在增加？
4. 我之前的投资判断是否仍然成立？
5. 如果现在调整持仓，会产生什么影响？
6. 我的交易模型和实际操作，哪个表现更好？

### 技术架构

| 核心组件 | 技术方案 |
|---|---|
| 原生桌面应用 | nsh Mixed + TSX |
| 核心计算 | Rust |
| 金融数据 | Longbridge CLI |
| 首选 AI | Codex App Server + ChatGPT 订阅 |
| 备用 AI | OpenAI API、兼容 API、本地模型 |
| AI 行为规范 | 独立 Longbridge Enhance Skill |
| 交易策略 | JSON DSL + Rust 算子 |
| 本地数据库 | SQLite + SQLCipher |
| 图表 | Rust 原生绘图组件 |
| 自动化任务 | Tokio 后台调度 |

首版面向 Windows 个人用户。首页以个人简报和中文对话为主，按需展开持仓、风险和图表。默认关注长桥账户持仓、自选股与相关指数。策略仅生成信号、回测和模拟交易，应用不提交真实委托。

---

## 二、新增核心功能

### 2.1 投资记忆系统 Investment Memory

**优先级 P0**

让 AI 能够长期理解你的投资背景，跨会话保留经过确认的投资偏好和判断。

记忆划分为四类。

| 类型 | 内容 |
|---|---|
| 个人投资偏好 | 风险承受能力、交易周期、行业偏好 |
| 个股投资逻辑 | 为什么持有、预期催化剂、看空因素 |
| 投资决策历史 | 何时买入、为什么调整仓位、当时的市场环境 |
| 风险偏好 | 仓位限制、回撤容忍度、现金储备要求 |

例如，演示用户希望在下次定期报告发布后复查示例公司的经营假设。

系统可以生成一条待确认的投资记忆。

```json
{
  "type": "investment_thesis",
  "symbol": "DEMO.US",
  "thesis": "示例产品的需求可能持续增加",
  "risk_factors": [
    "订单增长放缓",
    "新产品延期"
  ],
  "horizon": "long_term",
  "status": "pending_confirmation",
  "review_interval_days": 30
}
```

后续出现财报、重大事件、价格异常时，AI 将结合原有投资逻辑进行分析。

记忆支持查看、修改、删除、过期和版本追踪。模型推断出的偏好必须经过用户确认才能成为长期记忆。

### 2.2 自上次查看以来发生了什么

**优先级 P0，首页核心功能**

首页增加 `Since Last Visit` 模块，记录上一次打开应用时的资产、持仓和市场状态。

```text
自上次查看以来

总资产变化                         +$100

  股票价格变化                       +$80
  期权持仓变化                       +$20
  汇率变化                            -$3
  股息与利息                          +$5
  交易费用                            -$2

风险变化

  DEMO 风险贡献                    10% → 12%
  示例行业权重                     20% → 25%
  波动率指数                        15 → 20

需要关注

  · 一份期权将在本周到期
  · 一只持仓进入历史压力区
  · 一项投资假设需要重新评估
```

以上均为界面示例数据。

提供三个时间基准。

- 自上次查看以来。
- 自上个交易日收盘以来。
- 自定义时间范围。

通过账户快照、成交记录和资金流水对账，区分本金变化与投资收益，无法解释的差额单独展示。

Codex 基于这些变化生成个人简报，避免每天重复介绍没有变化的持仓。

### 2.3 投资决策日志与自动复盘

**优先级 P0**

每一次重要操作、AI 建议和策略信号均可保存为决策记录。

```text
DEMO.US · 投资决策记录

决策时间          YYYY-MM-DD
操作              增加仓位
当时价格          $xxx.xx
市场环境          VIX 上升，NDX 回调
投资理由          ...
失效条件          ...
预期持有周期      30 天
当时 AI 判断      ...
实际执行结果      ...

后续表现

  1 日收益         +x.xx%
  5 日收益         +x.xx%
  20 日收益        -x.xx%
  最大期间回撤     -x.xx%
  相对 NDX 收益    +x.xx%
```

自动分析以下问题。

- 是否过早卖出。
- 是否频繁追涨杀跌。
- 是否在亏损后过度交易。
- 哪类决策历史表现最好。
- AI 建议与实际操作之间的差异。
- 原有投资假设是否已经失效。
- 是否存在盈利仓位过早兑现、亏损仓位长期持有等行为特征。

默认在 1、5、20、60 个交易日后生成复盘数据。支持自定义观察周期，样本不足时仅展示事实。

### 2.4 美股期权和多腿组合管理

**优先级 P0**

将期权作为独立资产类别管理。

#### 数据可用性

启动后分别探测正股行情、期权到期日、期权链、合约条款、实时行情与 Greeks 的可用性。能力检测结果仅保留在本地，公开示例使用合成数据。

首版采用账户快照和到期损益图。实时数据不可用时，展示快照时间、缺失字段和受影响的分析。

#### 支持识别的组合

| 策略 | 中文名称 |
|---|---|
| Long Call / Put | 买入看涨／看跌 |
| Short Call / Put | 卖出看涨／看跌 |
| Covered Call | 备兑看涨 |
| Cash Secured Put | 现金担保卖出看跌 |
| Protective Put | 保护性看跌 |
| Vertical Spread | 垂直价差 |
| Calendar Spread | 日历价差 |
| Diagonal Spread | 对角价差 |
| Straddle | 跨式组合 |
| Strangle | 宽跨式组合 |
| Iron Condor | 铁鹰组合 |
| Butterfly | 蝶式组合 |

系统根据组合订单标识、标的、方向、到期日、行权价、数量及成交记录识别组合关系。

没有可靠组合标识时，生成候选分组供用户确认，避免将独立持仓错误合并。

#### 到期损益分析

```text
                       到期损益
                           ↑
 最大盈利                  ┌──────────
                          ╱
                         ╱
 盈亏平衡 ──────────────●────────────→ 标的价格
                       ╱
 最大亏损 ─────────────┘

                    K1     K2
```

支持以下计算。

- 盈亏平衡点。
- 最大盈利和最大亏损。
- 到期行权结果。
- 标的不同价格下的损益。
- 被指派后的股票和现金敞口。
- 剩余到期天数。
- 组合净权利金。
- 覆盖不足的卖出期权。

合约乘数和交割物优先读取实际条款，正确处理拆股及调整合约。不同到期日组合需要剩余期权估值，数据不足时分别展示各到期日的条件情景，避免给出错误的整体损益曲线。

美式卖出期权增加提前指派风险提醒，特别关注除息和临近到期的合约。相关规则参考 [OIC 期权指派说明](https://www.optionseducation.org/referencelibrary/faq/options-assignment)及[合约调整说明](https://www.optionseducation.org/referencelibrary/optionsglossary?filter=a)。

#### 后续自动解锁

当实时期权 OpenAPI 行情可用时，启用以下功能。

- Delta、Gamma、Theta、Vega、Rho。
- IV、历史 IV 分位。
- 组合净 Delta。
- 每日时间价值损耗。
- 波动率冲击测试。
- 标的价格与波动率二维损益热力图。

历史 IV 分位需要积累足够数据，缺失的 Greeks 不作为零值参与组合计算。

### 2.5 个人风险日历

**优先级 P0**

首页右侧增加未来事件时间线。以下为示例。

```text
接下来 14 天

周一
  ● DEMO 期权到期
  ● 一份卖出期权需要检查

周三
  ● FOMC 相关事件
  ● 持仓公司除息

周五
  ● 示例行业重要财报
  ● 组合策略再平衡

下周
  ● 3 份期权剩余到期时间不足 7 天
```

整合以下事件。

- 期权到期日。
- 持仓及自选股财报。
- 除息、拆股和其他公司行动。
- 重要宏观经济事件。
- 美股、港股休市与提前收市。
- 个人投资逻辑复查日期。
- 策略计划执行日期。

每项事件显示来源、时区、更新时间与受影响的持仓。

期权默认在剩余 14、7、3、1 天及到期日提醒，支持用户修改。

### 2.6 穿透式风险敞口

**优先级 P1**

传统持仓市值可能无法完整反映实际风险，特别是同时拥有股票、ETF 和期权时。

```text
DEMO 相关风险敞口

直接持有 DEMO                  ███████████
通过 ETF 间接持有              ███
DEMO Call 等效敞口             ██████
DEMO Put 对冲敞口              ░░░

直接市值权重                     xx%
穿透后估计权重                   xx%
Delta 调整后等效敞口             xx%
```

提供以下四种口径。

- 直接持仓市值。
- 名义风险敞口。
- ETF 穿透后的风险敞口。
- Delta 调整后的风险敞口。

ETF 成分权重及期权敏感度必须注明数据时间和覆盖率。不同口径分别展示，避免重复计算。

### 2.7 个人投资行为分析

**优先级 P1**

系统长期积累交易记录后，生成个人行为报告。

| 分析项目 | 指标 |
|---|---|
| 交易频率 | 每周交易次数、换手率 |
| 持有周期 | 平均持有天数、中位数 |
| 盈亏结构 | 胜率、盈亏比、期望收益 |
| 时间偏好 | 不同交易时段表现 |
| 加仓效果 | 加仓后的历史收益 |
| 止损效果 | 卖出后的价格变化 |
| 期权表现 | 权利金净收入、组合实际盈亏 |
| 交易成本 | 手续费、融资利息、借券费用 |
| 行为偏差 | 追涨、恐慌卖出、频繁交易特征 |

增加一个重要问题。

> 如果我过去一个月完全不操作，结果会怎样？

使用期初实际持仓构建买入持有反事实组合，在相同外部资金流、公司行动、费用及汇率假设下与实际账户比较。

### 2.8 多策略影子账户

**优先级 P1**

允许多个策略使用同一个起始资产快照独立模拟运行。

```text
策略跟踪

                      收益率       最大回撤      风险
────────────────────────────────────────────────────
模拟基线               +4.0%        -3.0%       中
完全不操作             +3.0%        -4.0%       中
VIX 动态控制           +2.0%        -2.0%       低
趋势跟踪               +5.0%        -6.0%       高
定期再平衡             +3.5%        -3.5%       中
```

以上为示例数据。

系统持续记录真实操作与策略建议之间的差距，使用户可以长期验证模型价值。

影子账户只在应用运行期间实时更新，重新启动时补算缺失的完整交易日，并标记使用历史数据重建的记录。

---

## 三、首页设计

默认打开「今日简报」。示例内容仅使用合成数据，金额和数量由本机填充。

| 区域 | 内容 |
|---|---|
| 顶栏 | 应用名称、模型选择、连接状态、设置 |
| 左侧导航 | 今日简报、资产、持仓、自选、期权组合、风险中心、市场环境、风险日历 |
| 二级导航 | 策略实验室、模拟交易、决策复盘、投资记忆、最近对话 |
| 中央简报 | 自上次查看以来的资产变化、主要贡献、主要风险、净值与基准对比图、待关注事件 |
| 中文对话 | 例如「今天的风险有什么变化？」 |
| 右侧面板 | 资产概览、集中度、保证金、期权到期、指数、近期事件、数据健康状态 |

用户可隐藏右侧面板并调整信息密度。

---

## 四、Codex 深度集成

### 4.1 后台 AI 引擎

首选通过本机运行的 Codex App Server 接入。

```powershell
codex app-server --listen stdio://
```

由 Rust 实现 `CodexManager`，管理以下功能。

- ChatGPT 订阅登录状态。
- 当前可用模型和推理强度。
- 会话创建、恢复、中断。
- 流式输出。
- 工具调用。
- 结构化 JSON 输出。
- 额度查询。
- 崩溃恢复。
- 协议版本兼容。

官方协议参考 [Codex App Server](https://learn.chatgpt.com/docs/app-server)。

| 操作 | App Server 接口 |
|---|---|
| 初始化连接 | `initialize` |
| 获取登录状态 | `account/read` |
| 查询套餐额度 | `account/rateLimits/read` |
| 获取模型 | `model/list` |
| 创建与恢复对话 | `thread/start`、`thread/resume` |
| 发起与中断分析 | `turn/start`、`turn/interrupt` |
| 动态工具调用 | `item/tool/call` |
| 加载专属 Skill | `skills/list` 及显式 Skill 输入 |

使用 `turn/start` 的 `outputSchema` 约束每轮最终输出。启动时探测当前客户端的协议能力。

### 4.2 AI 用量保护

ChatGPT 套餐的包含额度用完后，符合条件的请求可能继续使用已有付费 Credits。详见 [OpenAI Pro 套餐与用量说明](https://help.openai.com/en/articles/9793128-about-chatgpt-pro-tiers)。

默认仅在用户主动对话和每日首次打开应用时调用 Codex。

- 每日自动简报按本地日期和账户去重，最多成功生成一次。
- 同一份数据快照复用已有分析。
- 后台请求并发上限为 1。
- 显示实际可读取的额度和恢复时间。
- 额度信息不可用时禁止自动后台分析，允许用户主动调用。
- 额度耗尽后停止应用发起的新后台请求。
- 禁止自动购买额度、自动使用其他付费 API。
- 明确提示应用无法控制订阅服务内部已经发生的 Credits 消耗。

实时行情、技术指标、风险计算、策略运行和图表全部本地完成。

### 4.3 AI 分析模式

| 模式 | 行为 |
|---|---|
| 快速回答 | 使用已有快照与指标 |
| 标准分析 | 按需请求多项金融工具 |
| 深度研究 | 使用可用的较高推理强度，多轮验证 |
| 策略设计 | 输出 JSON 策略草案 |
| 投资复盘 | 对比历史决策与实际表现 |
| 本地模式 | 不调用云端模型 |

---

## 五、专属 Longbridge Enhance Skill

新增应用专属 Skill。

```text
.agents/skills/longbridge-enhance/
├── SKILL.md
├── agents/
│   └── openai.yaml
├── references/
│   ├── tools.md
│   ├── output-protocol.md
│   ├── portfolio-analysis.md
│   ├── risk-analysis.md
│   ├── options-analysis.md
│   ├── technical-analysis.md
│   ├── investment-memory.md
│   ├── decision-review.md
│   ├── strategy-authoring.md
│   ├── backtest-analysis.md
│   └── privacy-policy.md
└── assets/
    ├── response.schema.json
    ├── strategy.schema.json
    └── chart.schema.json
```

复用现有 Longbridge 官方 Skill 的分析知识，增加应用专属的调用规范、数据引用协议和金融输出组件。

### 工具注册表

```text
portfolio.summary
portfolio.positions
portfolio.history
portfolio.changes
portfolio.attribution
portfolio.cash_flow

market.quote
market.candles
market.watchlist
market.regime
market.vix
market.events

options.positions
options.groups
options.expirations
options.payoff
options.greeks
options.assignment_risk

risk.summary
risk.concentration
risk.correlation
risk.drawdown
risk.stress_test
risk.exposure

technical.indicators
technical.support_resistance

memory.search
memory.propose
decision.history
decision.review

strategy.list
strategy.validate
strategy.draft
strategy.backtest
strategy.compare
strategy.signals

chart.create
```

所有工具由 Rust 实现，并通过明确的参数 Schema 注册。

Codex 的 `dynamicTools` 属于实验性协议，因此保留本地受限 MCP 适配器作为兼容方案。

### 结构化输出

Codex 返回文字、指标、表格、图表、风险提示、情景模拟、策略草案、回测报告及后续操作等内容块。nsh 用注册过的原生组件渲染。Rust 验证工具名称、参数、数据集引用和组件类型，实际金额、数量及成本在本机填充。模型输出不能执行任意代码。

---

## 六、AI 分析可信度体系

### 6.1 区分事实、计算、推断和建议

每份 AI 报告标明信息性质。

| 类型 | 示例 |
|---|---|
| FACT | DEMO 当前持仓占比 |
| CALCULATION | Rust 计算的风险贡献 |
| INFERENCE | AI 判断风险可能正在集中 |
| SCENARIO | 纳指下跌 5% 的模拟结果 |
| SUGGESTION | 可考虑的仓位调整方案 |

模型无法将推断作为实际账户数据展示。

### 6.2 分析结果可复现

每次分析保存以下信息。

- 数据快照 ID。
- 数据时间。
- 使用的指标。
- 模型和推理设置。
- Skill 版本。
- 风控规则版本。
- JSON 策略版本。
- 计算结果和最终报告。

支持从历史对话重新打开当时的图表和数值，并与最新数据比较。确定性计算必须可复现，LLM 再次生成的措辞允许不同。

### 6.3 数据健康中心

```text
数据健康状态

Longbridge CLI          ● 正常
账户资产                ● 已同步
持仓数据                ● 已同步
美股实时行情            ● 正常
港股实时行情            ● 正常
期权实时行情            ○ 权限缺失
风险计算覆盖率          86%
历史数据完整性          98%
Codex                   ● 已连接
```

示例百分比仅表示界面设计。

数据缺失、延迟、权限不足、历史样本不足时，明确显示受影响的功能，避免将缺失风险显示为安全。

---

## 七、金融计算和风控引擎

全部使用 Rust，本地独立运行。

| 模块 | 计算内容 |
|---|---|
| 资产分析 | 净值、现金、购买力、融资、盈亏 |
| 收益分析 | TWR、资金加权收益、收益归因 |
| 风险分析 | 波动率、Beta、VaR、CVaR、最大回撤 |
| 集中度 | HHI、单股、行业、相关性 |
| 期权风险 | 到期损益、指派、Greeks、组合敞口 |
| 技术分析 | MA、EMA、RSI、MACD、ATR、BOLL |
| 市场环境 | SPX、NDX、VIX 历史分位 |
| 压力测试 | 市场、个股、波动率、汇率及仓位冲击 |

### 数据接入与风险提醒

Rust 管理 `longbridge serve` 子进程，通过标准输入输出上的 JSON-RPC 订阅持仓及重点指数，日线按交易日增量更新，账户默认每 60 秒刷新。缺少的只读能力使用 CLI 的 `--format json` 接口补充。

默认基准为 `.SPX.US`、`.NDX.US` 和 `.VIX.US`。风险提醒结合个人历史分位和自定义限额。使用最近 252 个有效交易日，少于 60 个样本时显示样本不足。未设置个人限额时展示实际指标及历史异常程度。

### 支撑压力计算

- 默认 252 根完整日 K。
- 局部高低点左右各三根 K 线确认。
- 0.5 倍 ATR14 聚类。
- 根据触及次数、时间、反转幅度和成交量排序。
- 展示最近三个支撑区和三个压力区。
- VIX 采用纯价格算法。
- 支持盘中触及提醒和收盘突破确认。

### 财务数据对账

按 CLI 版本探测 `profit-analysis`、`cash-flow`、`corp-action` 和历史成交查询的可用性。

新增长桥官方收益数据与本地计算结果双向核对机制，处理入出金、股息、费用、汇率、拆股及到期行权。存在差额时保留差额记录和来源，不通过自动平账掩盖问题。

---

## 八、JSON 可插拔交易模型

保持原方案的 Rust 算子注册机制，并增加模型版本、输入数据要求和可执行条件。普通策略通过 JSON 导入，新增算法通过 Rust crate 实现、注册并重新编译。

```json
{
  "schema_version": 1,
  "id": "vix_risk_control",
  "name": "VIX 风险控制模型",
  "version": "1.0.0",
  "enabled": false,
  "mode": "paper",
  "universe": {
    "source": "positions",
    "asset_types": ["stock", "etf"]
  },
  "requirements": {
    "min_bars": 252,
    "period": "day",
    "require_complete_data": true
  },
  "indicators": {
    "vix": {
      "op": "close",
      "symbol": ".VIX.US"
    },
    "price": {
      "op": "close",
      "symbol": "$symbol"
    },
    "ma60": {
      "op": "sma",
      "input": "price",
      "period": 60
    }
  },
  "rules": [
    {
      "id": "reduce_exposure",
      "when": {
        "all": [
          { "gt": [{ "ref": "vix" }, 25] },
          { "lt": [{ "ref": "price" }, { "ref": "ma60" }] }
        ]
      },
      "then": {
        "action": "cap_weight",
        "weight": 0.08
      }
    }
  ],
  "risk": {
    "allow_short": false,
    "allow_leverage": false
  }
}
```

示例参数用于演示策略协议。

### 策略验证机制

- JSON Schema 校验。
- 类型和算子依赖检查。
- 历史数据完整性检查。
- 未来数据泄漏检查。
- 样本内和样本外测试。
- 参数敏感性测试。
- Walk-forward 滚动验证。
- 交易成本和滑点敏感性测试。
- 与基准及买入持有策略比较。
- 策略版本之间的差异报告。

策略必须经过用户审核才能启用。禁止策略包含任意脚本和外部命令。回测与模拟交易共用 Rust 执行逻辑。日线策略默认收盘产生信号，下一交易日开盘模拟成交。

首版股票及普通 ETF 支持完整回测和模拟交易。期权支持组合风险分析和到期情景模拟，未取得可靠历史期权行情前不提供虚构的期权历史回测。

---

## 九、隐私、安全与可靠性

### 数据保护

- 本地数据库加密。
- Windows 系统凭证管理。
- Longbridge 和 Codex 登录令牌由原客户端管理。
- 账户金额、数量、真实成本和个人标识默认留在本机。
- 云端只接收脱敏比例、公开行情和必要指标。
- 投资记忆可逐条决定是否允许发送给模型。
- 模型出站上下文可审计，日志默认不记录敏感原文。

### Codex 权限隔离

- 独立应用会话和工作目录。
- 仅开放应用注册的金融工具。
- 禁止任意 Shell、真实交易及资金操作。
- 禁用无关插件及外部 MCP。
- 不允许模型修改风险阈值或自行激活交易策略。
- 无法验证隔离时禁用对应 AI 后端。

### 可靠性

- Longbridge CLI 自动重连。
- Codex 子进程异常恢复。
- 请求超时和限流退避。
- 行情增量缓存。
- 数据库迁移和加密备份。
- 离线快照浏览。
- 交易日历、夏令时和跨市场时区处理。
- 关闭应用后停止后台服务，托盘模式由用户开启。

---

## 十、工程结构

构建、测试和验证统一在 GitHub Actions 中执行。CI 只处理源代码和合成数据，禁止连接个人账户。公开仓库不收录实际终端输出、登录状态、权限记录、持仓快照、用户配置或未脱敏的规划原稿。

以下为规划中的工程结构。

```text
Longbridge-Enhance/
├── .github/workflows/
├── PLAN.md
├── README.md
├── nsh.json
├── App.tsx
├── Cargo.toml
│
├── ui/
│   ├── pages/
│   ├── components/
│   ├── conversation/
│   ├── charts/
│   └── theme/
│
├── ext/
│   └── enhance-native/
│
├── crates/
│   ├── domain/
│   ├── longbridge-adapter/
│   ├── codex-adapter/
│   ├── ai-gateway/
│   ├── tool-registry/
│   ├── privacy-engine/
│   ├── portfolio/
│   ├── attribution/
│   ├── options-engine/
│   ├── risk-engine/
│   ├── technical-analysis/
│   ├── investment-memory/
│   ├── decision-journal/
│   ├── strategy-engine/
│   ├── backtest/
│   ├── paper-trading/
│   ├── chart-engine/
│   ├── scheduler/
│   └── storage/
│
├── .agents/
│   └── skills/
│       └── longbridge-enhance/
│
├── schemas/
├── strategies/
├── fixtures/
├── tests/
└── docs/
    ├── ARCHITECTURE.md
    ├── CODEX-INTEGRATION.md
    ├── STRATEGY-SPEC.md
    ├── FINANCIAL-METRICS.md
    ├── SECURITY.md
    └── ROADMAP.md
```

---

## 十一、开发路线

| 阶段 | 开发内容 | 验收目标 |
|---|---|---|
| Phase 0 | nsh、Codex、Longbridge 技术原型 | 自然语言调用行情并生成原生图表 |
| Phase 1 | 资产、持仓、流水、数据库 | 账户数据与长桥对账 |
| Phase 2 | Codex Skill、对话、个人简报 | 每日自动回答资产变化 |
| Phase 3 | 投资记忆、盈亏归因、决策复盘 | 能长期跟踪个人投资判断 |
| Phase 4 | 期权组合、到期损益、风险日历 | 正确显示多腿组合及到期风险 |
| Phase 5 | 技术分析、VIX、组合风控 | 支持压力测试和关键位置提醒 |
| Phase 6 | JSON 策略、回测、模拟交易 | 可通过自然语言创建并验证策略 |
| Phase 7 | 行为分析、影子账户、穿透风险 | 长期比较个人操作与模型表现 |
| Phase 8 | 性能、安全、安装包、备份 | 可长期稳定作为个人桌面应用使用 |

---

## 十二、关键验收测试

| 测试场景 | 预期结果 |
|---|---|
| 首次打开应用 | 自动识别 Longbridge 和 Codex 登录状态 |
| 账户发生入金 | 区分本金变化和投资收益 |
| 公司发生拆股 | 历史收益和持仓成本保持一致 |
| 期权实时行情无权限 | 显示持仓快照、到期图及数据缺口 |
| 多腿期权存在歧义 | 要求用户确认组合关系 |
| 卖出期权可能被指派 | 展示对应现金或股票交割风险 |
| Codex 额度耗尽 | 停止自动调用，保留全部本地计算 |
| 未登录或离线 | 显示连接状态及缓存时间，允许浏览已有快照 |
| LLM 返回虚构金额 | 数据引用校验失败，拒绝展示 |
| JSON 策略引用未来数据 | 回测校验失败 |
| 相同数据重复运行策略 | 确定性输出一致 |
| Longbridge 服务断开 | 显示快照时间并自动重连 |
| 模型尝试真实下单 | Rust 权限层直接拒绝 |
| 查看历史投资判断 | 恢复当时的数据、图表和判断依据 |

---

## 十三、最终产品愿景

Longbridge Enhance 应当具备四种长期能力。

**第一，了解你现在拥有什么。**  
掌握资产、现金、持仓、期权、负债和实际风险敞口。

**第二，记住你为什么持有。**  
长期保存投资逻辑、决策背景、预期和失效条件。

**第三，持续验证你的判断。**  
利用真实数据、历史回测、影子账户和自动复盘，检验个人与 AI 的投资决策。

**第四，帮助你建立自己的交易体系。**  
将自然语言投资想法转化为可解释、可验证、可持续运行的 JSON 交易模型。

完整的个人投资流程如下。

```text
个人资产
    ↓
市场与风险监测
    ↓
Codex 智能分析
    ↓
投资判断与策略设计
    ↓
历史回测与模拟验证
    ↓
个人决策
    ↓
真实结果与自动复盘
    ↓
长期投资记忆
    ↓
下一次更有依据的决策
```
