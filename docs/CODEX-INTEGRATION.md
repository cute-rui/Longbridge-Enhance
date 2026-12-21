# AI 接入与用量

## 默认订阅路径

登录原有 Codex 客户端后，从「连接与备份」查看账号状态、可用模型数量、用量和恢复时间。应用通过标准输入输出启动 [Codex App Server](https://learn.chatgpt.com/docs/app-server)，在独立目录运行。状态探测不会开始模型对话。模型分析默认关闭。

在「AI 报告」中选择分析模式，预览投影，再主动提交。界面展示经校验的结果和接收进度。未完成的流式文本不会直接显示为金融事实。可以中断，已发生的订阅消耗无法撤回。套餐可能使用已有付费 Credits，详见[官方用量说明](https://help.openai.com/en/articles/9793128-about-chatgpt-pro-tiers)。

每日自动简报须显式开启，仅使用 Codex。按本机日期和账户记录成功结果，已有同快照、基准、模式、模型及记忆版本的分析会复用。后台串行运行。额度未知时停止后台分析，额度耗尽时停止发起新的订阅分析。应用不购买额度，不自动切换付费接口。

## 权限与结果

[应用 Skill](../.agents/skills/longbridge-enhance/SKILL.md) 的固定指令在构建时嵌入。服务启动后，客户端检查只读沙箱、网络、审批、Shell、应用、插件及外部 MCP 状态。无法确认隔离时停止当前后端。Codex 使用临时线程。应用通过加密报告和原快照恢复分析视图，不依赖持久化服务端线程。

[工具目录](../crates/engine/src/gateway.rs) 只开放本轮已有的只读观察值，参数必须是空对象。动态工具不可用时，客户端可通过进程内 [MCP 工具接口](https://modelcontextprotocol.io/specification/2025-06-18/server/tools) 汇总相同的投影。该适配器不监听网络、不提供外部工具发现，也不写入账户、记忆或策略。

用户输入原文、金额、数量、成本、个人标识、具体持仓及日记内容不进入投影。授权记忆仅提供类别与复查是否到期，修改内容将撤销授权。模型可见内容还包括必要的粗化比例、方向、公开指数、快照代号和数据可用性。应用以本轮目录收窄[输出契约](../schemas/response.schema.json)，对快照、数据引用、分类与组件再次校验。评论仅可使用预定义代码，真实数值由本地解析。保存的报告包括模式、时间、模型、投影、版本和当时的渲染数据。撤回授权不会逆转已经发出的请求。

## 可选的一次性模型

为应用进程设置下表的环境变量。环境变量只放模型标识和不带密钥的 URL。密钥由操作系统保管。Windows 使用凭据管理器的普通凭据，macOS 使用登录钥匙串的通用密码，Linux 使用 Secret Service。Windows 的目标名、macOS 和 Linux 的服务名均见下表，用户名使用 `analysis`。严禁将服务配置提交到仓库。

| 后端 | 模型标识 | 完整接口地址 | 凭据目标或服务名 |
| --- | --- | --- | --- |
| OpenAI | `LBE_OPENAI_MODEL` | 固定为 OpenAI Chat Completions | `LongbridgeEnhance-OpenAI` |
| 兼容服务 | `LBE_COMPATIBLE_MODEL` | `LBE_COMPATIBLE_URL`，仅 HTTPS | `LongbridgeEnhance-Compatible` |
| 本地服务 | `LBE_LOCAL_MODEL` | `LBE_LOCAL_URL`，默认 `http://127.0.0.1:11434/v1/chat/completions` | 无 |

接口须支持 [JSON Schema 结构化输出](https://developers.openai.com/api/docs/guides/structured-outputs)，路径以 `/chat/completions` 结尾。兼容服务须自行确认可信及收费规则。本地模式只允许 HTTP 回环地址 `127.0.0.1`。请求不跟随重定向，不注册工具。选择备用服务后核对界面显示的接收方和模型，每次另行确认发送。

若接口不兼容、授权失败或无法验证输出，请继续使用本地分析。真实服务的权限、协议兼容性和费用均不属于离线 CI 验收范围。
