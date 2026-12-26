import { computed, signal, Text, View } from "nsh";
import { Exposure } from "./exposure";
import { Desk, type Workspace } from "enhance-native";
import { Action, Field, Row } from "./controls";
import { amount, type Overview } from "./model";

const pct = (n:number | null | undefined) => n == null ? "暂无数据" : (n*100).toFixed(2)+"%";
const number = (n:number | null | undefined) => n == null ? "暂无数据" : n.toFixed(3);

export function Risk(props:{data:Overview;session:Workspace;real:boolean}) {
  const mix = () => props.data.concentration;
  const stats = () => props.data.risk;
  const symbol = signal("");
  const move = signal("-5");
  const target=signal("20");
  const fx=signal("-2");
  const sizing=computed<{difference:number;original:number;after:number;cash:number;fx:number|null}|null>(()=>{
    if(!symbol()||![target(),fx()].every(v=>v.trim()&&Number.isFinite(Number(v))))return null;
    return JSON.parse(Desk.allocation(JSON.stringify(props.data.snapshot),symbol(),Number(target())/100,Number(fx())));
  });
  const test = computed<{impact_minor:number;included:number;excluded:number}|null>(() => {
    const value=Number(move());
    if (!move().trim() || !Number.isFinite(value)) return null;
    return JSON.parse(Desk.stress(JSON.stringify(props.data.snapshot.positions),symbol(),value));
  });

  return <View class="gap-4">
    <Exposure data={props.data} session={props.session} real={props.real}/>
    <View class="bg-white rounded-xl p-5 gap-2">
      <Text class="text-lg font-semibold text-[#102f3c]">持仓集中度</Text>
      <Row label="可估值标的" value={mix().marked+" / "+mix().total}/>
      <Row label="HHI · 按绝对市值归一" value={number(mix().hhi)}/>
      <If when={mix().marked < mix().total}><Text class="text-sm text-[#98601f]">仅展示已估值部分的构成，组合集中度未知。</Text></If>
      {mix().weights.map(([name,weight])=><View>
        <Row label={name} value={pct(weight)}/>
        <View class="bg-[#e6eef0] rounded-full h-1.5">
          <View class="bg-[#008779] rounded-full h-1.5" style={{width:`${weight*100}%` as const}}/>
        </View>
      </View>)}
    </View>
    <View class="bg-white rounded-xl p-5">
      <Text class="text-lg font-semibold text-[#102f3c]">压力测试</Text>
      <Text class="text-sm text-[#637885] py-2">股票和 ETF 按市值线性估算。未定价仓位与期权不纳入。</Text>
      <Field label="价格变化（%）" value={move()} edit={v=>move.set(v)}/>
      <View class="flex-row flex-wrap gap-1 items-center">
        <Action label="全部" active={!symbol()} run={()=>symbol.set("")}/>
        {props.data.snapshot.positions.filter(p=>p.kind!=="Option").map(p=>
          <Action label={p.symbol} active={symbol()===p.symbol} run={()=>symbol.set(p.symbol)}/>)}
      </View>
      <Row label="模拟市值变化" value={test() ? amount(Math.round(test()!.impact_minor),true) : "不可计算"}/>
      <Row label="已纳入 / 已排除" value={test() ? test()!.included+" / "+test()!.excluded : "—"}/>
    </View>
    <View class="bg-white rounded-xl p-5 gap-2">
      <Text class="text-lg font-semibold text-[#102f3c]">调整仓位与汇率情景</Text>
      <If when={!!symbol()} else={<Text class="text-sm text-[#637885]">请在上方选择一只股票或 ETF，查看调整后的现金余额和汇率影响。</Text>}>
        <View class="flex-row gap-2">
          <Field label={symbol()+" 目标权重 %"} value={target()} edit={v=>target.set(v)}/>
          <Field label="外币相对报告币种变化 %" value={fx()} edit={v=>fx.set(v)}/>
        </View>
        <If when={sizing()} else={<Text class="text-sm text-[#98601f]">请核对可用估值、现金和输入范围。情景不使用融资或卖空。</Text>}>{s=><View>
          <Row label="当前 / 模拟权重" value={pct(s().original)+" / "+pct(s().after)}/>
          <Row label="净增持市值" value={amount(s().difference,true)}/>
          <Row label="调整后现金" value={amount(s().cash)}/>
          <Row label="换算持仓的汇率影响" value={amount(s().fx,true)}/>
          <Text class="text-xs text-[#637885]">忽略佣金与交易单位。汇率冲击只作用于已换算的证券，不含外币现金。</Text>
        </View>}</If>
      </If>
    </View>
    <View class="bg-white rounded-xl p-5">
      <Text class="text-lg font-semibold text-[#102f3c] mb-2">区间表现</Text>
      <Row label="时间加权收益" value={pct(props.data.twr)}/>
      <Row label="资金加权收益 · 年化" value={pct(props.data.mwr)}/>
      <Row label="快照最大回撤" value={pct(props.data.drawdown)}/>
      <Text class="text-sm text-[#637885] py-2">按 UTC 每日最后一次观测，最多取 252 个收益样本。入出金按期末处理。</Text>
      <If when={(stats()?.samples ?? 0) >= 60} else={<Text class="text-sm text-[#98601f]">样本不足 60，暂不估计波动率和尾部损失。</Text>}>
        <Row label="年化波动率" value={pct(stats()?.volatility)}/>
        <Row label="Beta" value={number(stats()?.beta)}/>
        <Row label="与基准相关系数" value={number(stats()?.correlation)}/>
        <Row label="历史 VaR · 95%" value={pct(stats()?.var95)}/>
        <Row label="历史 CVaR · 95%" value={pct(stats()?.cvar95)}/>
      </If>
    </View>
  </View>;
}
