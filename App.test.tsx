import { expect, open, test } from "nsh/test";

test("reconciles intervals through the Rust bridge", async () => {
  const app = await open("./App.tsx", { width: 1260, height: 820 });
  expect(app.texts()).toContain("收益归因");
  await app.press("上日收盘");
  expect(app.texts()).toContain("+48.00");
  await app.press("全部记录");
  expect(app.texts()).toContain("+500.00");
  await app.press("我的持仓");
  expect(app.texts()).toContain("DEMO.US");
  await app.press("按市值绝对值排序");
  await app.type("label:搜索持仓代码","index");
  expect(app.texts()).toContain("1 / 3");
  await app.press("资金流水");
  expect(app.texts()).toContain("区间明细");
  await app.press("收起概览");
  expect(app.texts()).toContain("展开概览");
});

test("keeps private quotes separate and allows custom ranges", async () => {
  const app = await open("./App.tsx", {width: 1200, height: 800});
  await app.press("全部记录");
  await app.press("自定义");
  await app.press("应用日期");
  await app.press("后移起点");
  await app.press("前移终点");
  await app.press("市场与自选");
  expect(app.texts()).toContain("演示空间不展示个人自选。连接长桥后切换到账户查看。");
  await app.press("账户资产");
  expect(app.texts()).toContain("剩余融资额度");
  await app.press("连接与备份");
  expect(app.texts()).toContain("创建加密备份");
  expect(app.texts()).toContain("版本与更新");
  expect(app.texts().some(t => t.includes("GitHub Releases 稳定版"))).toBe(true);
  expect(app.texts().includes("下载更新")).toBe(false);
});

test("requires real terms before adding another option", async () => {
  const app = await open("./App.tsx", {width: 1320, height: 1200});
  await app.press("期权组合");
  expect(app.texts()).toContain("买入看涨");
  expect(app.texts()).toContain("46.25");
  await app.press("添加合约");
  await app.press("计算到期损益");
  expect(app.texts()).toContain("请补齐有效合约条款、价格和日期。");
});

test("retains confirmed notes across navigation then deletes them", async () => {
  const app = await open("./App.tsx", {width: 1280, height: 1000});
  await app.press("投资记忆");
  await app.type("label:记忆内容","Review synthetic demand");
  await app.press("保存为待确认");
  expect(app.texts()).toContain("待确认");
  await app.press("确认记忆");
  await app.press("风险中心");
  expect(app.texts()).toContain("压力测试");
  await app.press("INDEX.US");
  expect(app.texts()).toContain("调整后现金");
  expect(app.texts()).toContain("穿透敞口与个人限额");
  await app.press("设置个人限额与成分");
  await app.press("保存风险设置");
  expect(app.texts()).toContain("已保存至当前工作区");
  await app.press("投资记忆");
  expect(app.texts()).toContain("已确认");
  await app.press("标为过期");
  expect(app.texts()).toContain("已过期");
  await app.press("删除记忆");
  expect(app.texts().includes("已过期")).toBe(false);
});

test("routes a local quote request to native price and technical charts", async () => {
  const app = await open("./App.tsx", {width: 1320, height: 1100});
  await app.type("label:本地查询","VIX");
  await app.press("查询");
  expect(app.texts()).toContain("RSI 14");
  expect(app.texts()).toContain("合成日线");
  expect(app.texts()).toContain("行情 · .VIX.US");
  await app.press(".SPX.US");
  expect(app.texts()).toContain("行情 · .SPX.US");
  await app.type("label:本地查询","VIX");
  await app.press("查询");
  expect(app.texts()).toContain("行情 · .VIX.US");
});

test("runs a paper-only backtest and requires a separate confirmation", async () => {
  const app = await open("./App.tsx", {width: 1280, height: 1600});
  await app.press("策略实验室");
  await app.press("生成模拟草案");
  expect(app.texts()).toContain("本地草案已生成，尚未开启模拟");
  await app.press("校验并回测");
  expect(app.texts()).toContain("稳定性检查");
  await app.press("审核模拟设置");
  await app.press("确认并开启模拟");
  expect(app.texts()).toContain("模拟中");
  await app.press("停止模拟");
  expect(app.texts()).toContain("已停用");
  await app.press("策略回测");
  await app.press("趋势示例");
  await app.press("生成模拟草案");
  await app.press("校验并回测");
  expect(app.texts()).toContain("收益差 / 最大回撤差");
});

test("demo mode cannot submit a cloud request", async () => {
  const app = await open("./App.tsx", {width: 1280, height: 950});
  await app.press("AI 报告");
  expect(app.texts()).toContain("演示空间不会调用云端。连接账户后可预览脱敏内容。");
  expect(app.texts().includes("分析最新快照")).toBe(false);
});

test("shows expiry reminders with explicit data provenance", async () => {
  const app = await open("./App.tsx", {width: 1280, height: 1000});
  await app.press("接下来 14 天");
  expect(app.texts()).toContain("未来 14 天及到期提醒");
  expect(app.texts()).toContain("需要检查");
  await app.press("保存提醒");
  expect(app.texts()).toContain("已更新提醒");
});

test("renders the same-flow counterfactual only for covered books", async () => {
  const app = await open("./App.tsx",{width:1280,height:1200});
  await app.press("行为与对账");
  expect(app.texts()).toContain("如果没有操作");
  expect(app.texts()).toContain("冻结期初持仓");
  expect(app.texts()).toContain("官方收益核对");
});

test("preserves the observed frame when revisiting a recorded decision", async () => {
  const app=await open("./App.tsx",{width:1280,height:1300});
  await app.press("决策复盘");
  await app.type("label:当时价格","44.60");
  await app.type("label:判断依据","Synthetic review");
  await app.type("label:失效条件","Recheck sample");
  await app.press("保存决策");
  expect(app.texts()).toContain("回到当时快照");
  await app.press("回到当时快照");
  expect(app.texts()).toContain("收益归因");
  expect(app.texts()).toContain("应用日期");
});

test("shares local limits with the briefing and creates review-only models", async () => {
  const app = await open("./App.tsx", {width: 1280, height: 1500});
  await app.press("查看与设置限额");
  await app.press("设置个人限额与成分");
  await app.type("label:回撤上限 %","5");
  await app.type("label:直接持仓上限 %（可留空）","20");
  await app.type("label:现金下限 %（可留空）","40");
  await app.press("保存风险设置");
  expect(app.texts()).toContain("现金缺口");
  await app.press("今日简报");
  expect(app.texts()).toContain("单项直接持仓超限");
  await app.press("上日收盘");
  expect(app.texts()).toContain("现金储备不足");
  await app.press("策略实验室");
  await app.press("对比两种模型");
  expect(app.texts()).toContain("同一标的与费用 · 限仓 / 限仓加退出");
  await app.press("限仓与现金储备");
  await app.press("校验并回测");
  expect(app.texts()).toContain("样本外最大回撤");
  await app.press("限仓与回撤退出");
  await app.press("校验并回测");
  expect(app.texts()).toContain("策略 / 持有最大回撤");
  await app.press("模拟账户");
  expect(app.texts()).toContain("暂无模拟账户，请先审核回测结果。");
});
