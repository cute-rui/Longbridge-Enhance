import { computed, Text, View } from "nsh";
import { PerformanceChart, type Workspace } from "enhance-native";
import { Action, Row } from "./controls";
import { instant, type Health, type Overview } from "./model";

type Zone={lower:number; upper:number; last:string; touches:number; touched:boolean; broken:boolean};
type Technical = {
  stats:{day:string;close:number; samples:number;ma20:number|null; ma60:number|null; ema20:number|null;
    atr:number|null; rsi:number|null; percentile:number|null; bands:number[]|null; macd:number[]|null;
    support:Zone[];resistance:Zone[]};
  series:number[][];
};
const num = (v?:number|null)=>v==null?"样本不足":v.toFixed(2);
function Zones(props:{name:string; values:Zone[]}) {
  return <View class="gap-1">
    <Text class="text-[#102f3c] font-semibold">{props.name}</Text>
    <If when={!props.values.length}><Text class="text-sm text-[#667987]">没有已确认的价格区间</Text></If>
    {props.values.map(z=><Row label={num(z.lower)+" — "+num(z.upper)}
      value={z.touches+" 次 · "+z.last+(z.broken?" · 收盘突破":z.touched?" · 已触及":"")}/>)}
  </View>;
}

export function Market(props:{real:boolean;session:Workspace; health:Health; data:Overview; selected:string; choose:(symbol:string)=>void}) {
  const current=()=>props.selected;
  const symbols=()=>Array.from(new Set([".NDX.US",".SPX.US",".VIX.US",
    ...props.data.snapshot.positions.filter(p=>p.kind!=="Option").map(p=>p.symbol),
    ...(props.real ? props.health.watchlist : [])]));
  const report=computed<Technical|null>(()=>{
    if(props.real) void props.health.marks;
    return JSON.parse(props.session.technical(props.real,current()));
  });
  const stat=()=>report()?.stats;
  const mark=()=>props.real ? props.health.marks.find(v=>v.symbol===current()) : undefined;
  return <View class="gap-3">
    <View class="flex-row flex-wrap gap-1">
      {symbols().map(symbol=><Action label={symbol} active={current()===symbol} run={()=>props.choose(symbol)}/>)}
    </View>
    <View class="bg-white p-5 gap-2 rounded-xl">
      <Text class="text-xs font-semibold text-[#007969]">行情 · {current()}</Text>
      <Row label={current()} value={props.real ? mark()?.price ?? "实时行情缺失" : "合成日线"}/>
      <If when={props.real}>
        <Row label="报价时间" value={instant(mark()?.asOf ?? null)}/>
      </If>
      <If when={!!report()} else={<Text class="text-sm text-[#98601f]">暂无完整日线，请等待缓存同步或检查行情权限。</Text>}>
        <Row label={"收盘 · "+stat()?.day} value={num(stat()?.close)}/>
        <PerformanceChart series={JSON.stringify(report()?.series ?? [])}/>
        <Text class="text-xs text-[#637885]">最近 120 根完整日线 · 价格前复权</Text>
        <Row label="收盘价历史分位" value={stat()?.percentile==null ? "不足 60 个样本" : num((stat()?.percentile??0)*100)+"%"}/>
        <Row label="MA 20 / 60" value={num(stat()?.ma20)+"  /  "+num(stat()?.ma60)}/>
        <Row label="EMA 20" value={num(stat()?.ema20)}/>
        <Row label="RSI 14" value={num(stat()?.rsi)}/>
        <Row label="ATR 14" value={num(stat()?.atr)}/>
        <Row label="MACD · 差值 / 信号 / 柱" value={stat()?.macd?.map(num).join("  /  ")??"样本不足"}/>
        <Row label="布林带 · 下 / 中 / 上" value={stat()?.bands?.map(num).join("  /  ")??"样本不足"}/>
      </If>
    </View>
    <If when={!!report()}>
      <View class="bg-white p-5 rounded-xl gap-4">
        <Zones name="压力区" values={stat()?.resistance??[]}/>
        <Zones name="支撑区" values={stat()?.support??[]}/>
        <Text class="text-xs text-[#637885]">历史样本 {stat()?.samples} 根 · 左右各三日确认，按 ATR 聚类。价格区间不代表方向预测。</Text>
      </View>
    </If>
    <View class="rounded-xl bg-white p-5 gap-2">
      <Text class="text-lg text-[#102f3c] font-semibold">指数与关注标的</Text>
      <If when={props.real} else={<Text class="text-sm text-[#42576a]">演示空间不展示个人自选。连接长桥后切换到账户查看。</Text>}>
        {props.health.marks.map(q => <View class="py-1">
          <Row label={(props.health.watchlist.includes(q.symbol) ? "★  " : "") + q.symbol} value={q.price ?? "报价缺失"}/>
          <Text class="text-xs text-[#637885]">{instant(q.asOf)}</Text>
        </View>)}
      </If>
    </View>
  </View>;
}
