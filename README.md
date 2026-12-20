# Longbridge Enhance

[![CI](https://github.com/cute-rui/Longbridge-Enhance/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/cute-rui/Longbridge-Enhance/actions/workflows/ci.yml)

面向 Windows x64 的中文投资组合桌面应用。它用本地快照回答三个日常问题。资产发生了什么变化，哪些风险需要复查，之前的决策和模拟策略表现如何。

**应用只分析和模拟，不提交委托或移动资金。** 当前为预览版。演示工作区内的账户、持仓、成交和行情均为合成数据。

## 获取应用

1. 打开 [main 分支的 CI](https://github.com/cute-rui/Longbridge-Enhance/actions/workflows/ci.yml?query=branch%3Amain)，选择对应提交且全部通过的运行。
2. 在页面底部下载 `Longbridge-Enhance-Windows-x64`。GitHub 可能要求先登录。每份 Actions 产物保留 14 天。
3. 解压外层归档。运行 `Longbridge Enhance-setup.exe` 安装，或解压内层便携包后启动 `Longbridge Enhance.exe`。同目录有 CI 输出的 `SHA256SUMS.txt`。预览包未做代码签名。
4. 首次体验无需登录。没有账户数据时显示演示工作区。已经接入账户时，可在左下角切换演示与账户。两者的记忆、策略和行情相互隔离。

如需更新安装包，由维护者在 Actions 选择 **CI → Run workflow**。本项目的编译、格式化、检查、测试和打包统一在 CI 内执行。

## 第一次使用

| 想做的事 | 操作 |
| --- | --- |
| 查看资产变化 | 在「今日简报」选「上次查看」「上日收盘」「全部记录」或「自定义」。首次采集需要等到下一份快照才能比较。 |
| 浏览行情 | 在底部输入「查看 VIX 走势」。底栏只做本地意图匹配，不发送输入原文。 |
| 分析期权 | 打开「期权组合」，选择同一标的的合约，核对方向、乘数、交割物和权利金。没有可靠关联时需确认分组。 |
| 追踪判断 | 保存待确认的投资记忆，确认后按计划复查。在「决策复盘」记录依据、失效条件和执行结果，并回看当时快照。 |
| 比较策略 | 在「策略实验室」试用中文条件或粘贴 JSON，完成回测后另行审核是否开启模拟。 |
| 保护数据 | 在「连接与备份」查看同步时间、缺失情况、服务状态和加密备份。 |

## 可选接入

- **长桥**。将 [Longbridge CLI](https://open.longbridge.com/docs/cli/serve) 放入应用可用的 PATH，通过原客户端完成登录。应用读取当前会话并在本机按账户分区。当前适配 `serve` 协议 1 的标准余额、证券持仓和流水接口。仅提供美国本土专用接口的账户、缺失标识的账户和返回多组余额的账户暂不支持自动合并。交易美股与账户接口类型是两个独立概念。
- **Codex**。将已登录订阅的 Codex CLI 放入 PATH。进入「AI 报告」先预览可发送的数据。仅主动请求或明确开启的每日简报会发起分析。也可在不安装任何模型服务的情况下使用本地功能。
- **其他模型**。按[接入说明](docs/CODEX-INTEGRATION.md)配置一次性调用。应用不会把请求自动转发到其他收费服务。

真实可用内容取决于 CLI 版本、市场、行情权限和账户数据覆盖。缺字段时请以应用的时间戳和缺口提示为准。CI 仅使用合成数据及离线服务替身，不验证真实订阅、实际券商余额或生产行情权限。

## 开发与安全

[GitHub Actions](.github/workflows/ci.yml) 对提交和拉取请求扫描历史与敏感模式、验证 JSON 契约、检查 Rust 格式和依赖锁、运行 Windows 与 Linux 的 Clippy、测试、Release 构建及原生界面测试，在 Windows 生成安装包和便携包并执行安装检查。只使用公开源码、工具依赖与合成样本。

公开仓库中的推送立即可见。请勿提交真实持仓、个人路径、凭据、原始需求、交易流水或客户端输出。禁止在公开问题中粘贴个人截图和日志。详细边界见[安全与备份](docs/SECURITY.md)。

| 文档 | 内容 |
| --- | --- |
| [应用架构](docs/ARCHITECTURE.md) | 桌面、计算、存储、进程和 CI |
| [金融指标](docs/FINANCIAL-METRICS.md) | 计价口径、归因、期权、风控和数据缺口 |
| [策略协议](docs/STRATEGY-SPEC.md) | 中文条件、JSON、回测和影子账户 |
| [AI 接入](docs/CODEX-INTEGRATION.md) | 订阅保护、工具隔离和可选接口 |
| [交付范围](docs/ROADMAP.md) | 当前实现、验收证据及限制 |
| [公开规划](PLAN.md) | 产品长期目标 |
