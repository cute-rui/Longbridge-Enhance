# 应用架构

入口为 [App.tsx](../App.tsx)。Native Shell Mixed 项目通过 [Rust 扩展](../ext/enhance-native/src/lib.rs)注册 `Workspace`、纯计算模块 `Desk` 和两个原生画布组件。工作区实例拥有会话。退出窗口时释放会话并取消后台任务。

```mermaid
flowchart LR
  UI[Native Shell TSX] --> Bridge[Rust 扩展]
  Bridge --> Engine[收益、风险、期权、技术与复盘]
  Bridge --> Scheduler[桌面会话与 Tokio]
  Scheduler --> Vault[SQLCipher]
  Scheduler --> Engine
  Scheduler --> Broker[只读长桥适配器]
  Broker --> CLI[Longbridge CLI]
  Scheduler --> Strategy[策略与模拟引擎]
  Scheduler --> Catalog[本轮数据目录]
  Catalog --> Projection[有限字段投影]
  Projection --> Model[选定的模型接口]
  Model --> Validation[结构和数据引用检查]
  Validation --> UI
```

## 工作区

- [engine](../crates/engine/src) 提供金额、快照、归因、市场序列、风险、决策和模型引用逻辑。平台服务只依赖公开的领域结构。
- [scheduler](../crates/scheduler/src) 持有账户和演示两套状态。按账户加载上一份快照、日线、日历、记忆、策略和报告。切换账户会取消原来的模型工作并刷新视图。
- [longbridge-adapter](../crates/longbridge-adapter/src) 将枚举映射为固定 JSON-RPC 方法。报价与响应可交错到达，按请求编号分流，旧报价不能覆盖较新的带时间戳报价。独立进程处理补充查询。
- [platform](../crates/platform/src) 提供各系统的数据目录、密钥、服务凭证及固定程序的可执行文件查找。Linux 使用带加密传输的同步 Secret Service，macOS 使用登录钥匙串。Windows 沿用既有凭据名称。
- [storage](../crates/storage/src) 维护版本化的快照与区间流水表、按账户隔离的记录表。每个区间的快照和流水在一次数据库事务内追加。附加行情、策略和报告独立写入，缺失时单独降级。
- [strategy-engine](../crates/strategy-engine/src) 只依赖行情和纯计算。它无法取得券商客户端。回测和模拟共用成交算法。
- [codex-adapter](../crates/codex-adapter/src) 负责 App Server 协议和显式选择的结构化 API 请求。模型只能引用本轮投影。
- [privacy-engine](../crates/privacy-engine/src) 将可覆盖的非负持仓汇总为粗粒度集中度。金额、成本、账户标识和具体数量不会作为该模块的输出。

## 数据周期

账户每 60 秒刷新，行情推送合并后向视图发布。重连等待从 2 秒起步，最长 60 秒。日线按小时排队增量获取，并重新读取最后一个交易日。发现前复权收盘变更后重取近期窗口。风险日历及近月对账在独立任务中执行。断开后保留已持久化的快照，界面标明来源和时间。机器休眠、服务不可用和应用退出期间不采样。

快照只包含实际观测，缺少流水的区间带缺口标记。图表传输限制为 1,024 个点，起止点保留，其余点沿观测序号等距采样。极短的盘中尖峰可能不出现在图上。风险、归因和回撤使用采样前的序列。长周期历史仍在打开工作区时加载进内存，尚无自动清理。

## CI 约束

根 Cargo 工作区和独立的 Native Shell 扩展分别提交锁文件。CI 生成规范化格式与依赖锁差异并阻止不一致的版本通过。Windows、Linux 和两种 macOS 架构分别编译、测试计算层并执行原生界面用例。打包任务使用固定版本 Native Shell，执行平台专属检查和签名清单演练。[发布工作流](../.github/workflows/release.yml)按主分支提交提取通过验收的产物。工作流缓存仅用于加速编译。应按最终提交检查全部任务，不能将中途生成的包当作完整验收。

CI 设置隔离模式。原生应用不会启动任何真实账户或模型进程，协议测试直接启动 [broker.py](../fixtures/broker.py) 和 [codex.py](../fixtures/codex.py) 两个合成对端。
