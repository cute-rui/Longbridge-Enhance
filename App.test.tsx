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
  await app.press("资金流水");
  expect(app.texts()).toContain("区间明细");
  await app.press("收起概览");
  expect(app.texts()).toContain("展开概览");
});
