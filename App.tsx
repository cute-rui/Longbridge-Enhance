import { mount, Scroll, signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { PerformanceChart } from "enhance-native";
import { amount, overview, performance } from "./ui/model";

function Action(props: {label: string; active?: boolean; run: () => void}) {
  return <View role="button" onPress={() => props.run()}
    class={props.active ? "rounded-lg bg-[#dff4ed] px-3 py-2" : "rounded-lg px-3 py-2 hover:bg-[#edf2f4]"}>
    <Text class={props.active ? "text-sm font-semibold text-[#006356]" : "text-sm text-[#42576a]"}>{props.label}</Text>
  </View>;
}

function Row(props: {label: string; value: string}) {
  return <View class="flex-row justify-between items-center gap-3 py-2">
    <Text class="text-sm text-[#667987]">{props.label}</Text>
    <Text class="text-sm font-semibold text-[#17374a]">{props.value}</Text>
  </View>;
}

function App() {
  const page = signal("今日简报");
  const data = signal(overview());
  const sidebar = signal(true);
  const custom = signal(false);
  const a = () => data().start;
  const b = () => data().end;
  const setRange = (from: number, to: number) => {
    if (from >= 0 && from < to && to < data().dates.length) data.set(overview(from, to));
  };
  const preset = (from: number) => {
    custom.set(false);
    data.set(overview(from));
  };
  const snap = () => data().snapshot;
  const report = () => data().report;
  const curve = () => data().curves;
  const dates = () => data().dates;

  return <View class="flex-1 bg-[#f3f6f7]">
    <View class="flex-row items-center justify-between bg-[#102f3c] px-6 py-4">
      <View class="flex-row items-center gap-3">
        <View class="bg-[#64dfc1] rounded-lg px-2 py-1"><Text class="font-bold text-[#102f3c]">LE</Text></View>
        <Text class="font-semibold text-white text-lg">Longbridge Enhance</Text>
      </View>
      <Text class="text-sm text-[#abead9]">仅本机   /   演示数据</Text>
    </View>
    <View class="flex-1 flex-row">
      <View class="w-44 bg-white gap-2 px-3 py-6">
        <Text class="text-xs text-[#748990] px-3 mb-2">工作区</Text>
        {["今日简报","我的持仓","资金流水"].map(label =>
          <Action label={label} active={page() === label} run={() => page.set(label)} />)}
        <View class="flex-1" />
        <Action label={sidebar() ? "收起概览" : "展开概览"} run={() => sidebar.update(x=>!x)} />
      </View>
      <Scroll class="flex-1">
        <View class="px-6 py-5 gap-4">
          <View class="flex-row items-center justify-between">
            <Text class="text-2xl font-semibold text-[#102f3c]">{page()}</Text>
            <Text class="text-xs text-[#566d7b]">{dates()[a()] + "   —   " + dates()[b()]}</Text>
          </View>
          <View class="flex-row items-center gap-1">
            <Action label="上次查看" run={() => preset(-1)} active={!custom() && a() === data().visit}/>
            <Action label="上日收盘" run={() => preset(-2)} active={!custom() && a() === data().close}/>
            <Action label="全部记录" run={() => preset(0)} active={!custom() && a() === 0}/>
            <Action label="自定义" run={() => custom.set(true)} active={custom()}/>
          </View>
          <If when={custom()}>
            <View class="flex-row items-center gap-1 bg-white p-2 rounded-lg">
              <Action label="前移起点" run={() => setRange(a()-1,b())}/>
              <Action label="后移起点" run={() => setRange(a()+1,b())}/>
              <Action label="前移终点" run={() => setRange(a(),b()-1)}/>
              <Action label="后移终点" run={() => setRange(a(),b()+1)}/>
            </View>
          </If>
          <If when={page() === "今日简报"}>
            <View class="bg-white p-5 rounded-xl gap-3">
              <View class="flex-row justify-between">
                <View class="gap-1">
                  <Text class="text-sm text-[#637885]">资产变化 · {snap().currency}</Text>
                  <Text class="text-3xl font-semibold text-[#102f3c]">{amount(report()?.change,true)}</Text>
                </View>
                <View class="gap-1">
                  <Text class="text-sm text-[#637885]">投资收益</Text>
                  <Text class="text-2xl font-semibold text-[#007969]">{amount(report()?.investment,true)}</Text>
                </View>
                <View class="gap-1">
                  <Text class="text-sm text-[#637885]">净入金</Text>
                  <Text class="text-2xl text-[#102f3c]">{amount(report()?.principal,true)}</Text>
                </View>
              </View>
              <View class="flex-row gap-5 pt-3">
                <Text class="text-sm text-[#007969]">●  组合 {performance(curve(),0)}</Text>
                <Text class="text-sm text-[#7085a1]">●  基准 {performance(curve(),1)}</Text>
              </View>
              <If when={!!curve()} else={<Text class="text-[#637885]">缺少完整流水或基准序列</Text>}>
                <PerformanceChart series={JSON.stringify(curve())}/>
              </If>
              <Text class="text-xs text-[#748990]">期初归一为 100，按期末入出金调整组合收益</Text>
            </View>
            <View class="bg-white rounded-xl p-5">
              <Text class="font-semibold text-[#102f3c] mb-2">收益归因</Text>
              <Row label="股票与 ETF" value={amount(report()?.equity,true)}/>
              <Row label="期权" value={amount(report()?.options,true)}/>
              <Row label="股息与利息" value={amount(report()?.income,true)}/>
              <Row label="交易费用" value={amount(report()?.fees,true)}/>
              <Row label="汇率变化" value={amount(report()?.fx,true)}/>
              <Row label="未解释差额" value={amount(report()?.residual,true)}/>
            </View>
          </If>
          <If when={page() === "我的持仓"}>
            {snap().positions.map(p => <View class="rounded-xl bg-white p-5">
              <Text class="text-lg text-[#102f3c] font-semibold">{p.symbol}</Text>
              <Row label="持有数量" value={p.units}/>
              <Row label="市值" value={amount(p.value)}/>
              <Row label="总成本" value={amount(p.basis)}/>
              <Row label="浮动盈亏" value={amount(p.basis == null || p.value == null ? null : p.value - p.basis,true)}/>
            </View>)}
          </If>
          <If when={page() === "资金流水"}>
            <View class="rounded-xl bg-white p-5">
              <Text class="font-semibold text-[#102f3c] mb-3">区间明细</Text>
              {data().flows.map(f=><Row label={new Date(f.at*1000).toISOString().slice(0,10)+"  ·  "+({Principal:"本金",Fee:"费用",Income:"股息与利息",Fx:"汇率"} as Record<string,string>)[f.movement]} value={amount(f.amount,true)}/>)}
              <If when={data().flows.length===0}><Text>所选区间无记录</Text></If>
            </View>
          </If>
        </View>
      </Scroll>
      <If when={sidebar()}>
        <View class="w-64 bg-white px-5 py-6 gap-3">
          <Text class="text-sm text-[#637885]">资产净值 · {snap().currency}</Text>
          <Text class="text-2xl font-semibold text-[#102f3c]">{amount(snap().net)}</Text>
          <View>
            <Row label="现金" value={amount(snap().cash)}/>
            <Row label="购买力" value={amount(snap().buying_power)}/>
            <Row label="最大单项占比" value={data().largest == null ? "暂无数据" : ((data().largest ?? 0)*100).toFixed(1)+"%"}/>
          </View>
          <View class="mt-3 rounded-xl p-4 bg-[#edf7f4] gap-2">
            <Text class="font-semibold text-[#006356]">数据来源</Text>
            <Text class="text-sm text-[#42576a]">合成持仓及基准，仅供体验。未连接交易账户。</Text>
          </View>
        </View>
      </If>
    </View>
  </View>;
}

mount(() => <Window id="main">{App}</Window>);
