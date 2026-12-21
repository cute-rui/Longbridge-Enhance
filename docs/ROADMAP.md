# 交付范围与验收

[公开规划](../PLAN.md)记录产品方向。预览版的验证范围以对应提交的 [GitHub Actions](https://github.com/cute-rui/Longbridge-Enhance/actions/workflows/ci.yml) 为准。所有账户、行情、决策和协议样本均为合成数据。

| 阶段 | 预览版能力 | 主要 CI 证据 |
| --- | --- | --- |
| 0 原生桌面 | 中文本地查询、导航、双曲线和期权画布 | [界面交互](../App.test.tsx) |
| 1 账户 | 只读余额、持仓、现金、融资、推送、日线、公司行动与官方收益核对 | [模拟长桥服务](../fixtures/broker.py)、[账户适配器](../crates/longbridge-adapter/src/lib.rs)、[账本](../crates/engine/tests/ledger.rs) |
| 2 简报 | 本地简报、显式订阅请求、每日去重、用量保护、结构化报告和可选模型 | [模拟 Codex](../fixtures/codex.py)、[工具边界](../crates/engine/tests/gateway.rs)、[调度](../crates/scheduler/src/assistant.rs) |
| 3 记忆 | 逐版本确认、授权、过期、决策记录和按交易日复盘 | [记忆及决策](../crates/engine/tests/journal.rs) |
| 4 期权 | 合约候选分组、手动核实交割、多腿到期图、敏感度与风险日历 | [到期情景](../crates/engine/tests/options.rs)、[日历](../crates/longbridge-adapter/src/calendar.rs) |
| 5 风险 | 集中度、收益、回撤、尾部损失、现货压力测试、指数分位与支撑压力区 | [风险](../crates/engine/tests/risk.rs)、[技术指标](../crates/engine/tests/technical.rs) |
| 6 策略 | 受限中文条件、JSON 校验、训练与验证窗口、滑点及费用、模拟审批 | [规则生成](../crates/strategy-engine/src/author.rs)、[回放](../crates/strategy-engine/tests/replay.rs) |
| 7 长期比较 | 近月成交行为、冻结组合、多版本单标的影子账户、手工 ETF 穿透 | [行为](../crates/engine/src/behavior.rs)、[模拟](../crates/scheduler/src/paper.rs)、[穿透](../crates/scheduler/src/exposure.rs) |
| 8 数据保护与发布 | SQLCipher、三系统凭据、备份恢复、安装与签名更新 | [加密存储](../crates/storage/tests/vault.rs)、[升级](../crates/storage/tests/upgrade.rs)、[CI](../.github/workflows/ci.yml) |

## 仍受限制的场景

- 真实券商、行情、模型订阅和付费 API 不在 CI 中使用。支持范围取决于可见字段、当前 CLI 协议和市场权限。多币种资产可能缺少可靠汇率，缺失的成交方向、交割物、公司行动和不匹配的对账时间不能补造。
- 组合关系必须由用户核实。敏感度和 IV 分位需要真实返回及历史积累。没有可验证历史期权序列时不启用期权回测。ETF 成分和行业需自行提供来源日期。
- 本地查询和策略生成采用受限中文表达。云端报告使用有限评论和已登记数据引用。保留本地分析记录，不跨启动复用外部会话。不能把自然语言输出作为真实金融事实。
- 应用关闭后停止后台进程，无常驻托盘任务。当前提供 Windows x64、macOS Apple Silicon 与 Intel、Linux x64 预览包和签名更新。尚无商用系统签名、Apple 公证、跨设备密钥迁移或真实账户环境的长期运行保证。

## 后续工作

按真实接口可提供的公开契约扩展币种与公司行动覆盖，增加完整多资产模拟、用户批准的外部会话恢复、长期归档与性能观测。新增接口应同时附带脱敏离线样本、缺失数据用例和 CI 验证。
