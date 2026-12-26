import { computed, signal, Text, View } from "nsh";
import type { Workspace } from "enhance-native";
import { Action, Field, Row } from "./controls";
import { amount, instant, type Overview } from "./model";

type Values={direct:number;replica:number;nominal:number;delta:number;time:number|null};
type Details={
  rows:Record<string,Values>;funds:{symbol:string;day:string|null;covered:number}[];
  alerts:string[];covered:number;total:number;missing:number;sectors:Record<string,number>;
  rank:number|null;samples:number;settings:{limit:number|null;min_cash:number|null;max_drawdown:number|null;funds:unknown;sectors:unknown};
};
const pct=(v:number|null)=>v==null?"暂无":(100*v).toFixed(1)+"%";
type Checks={
  from:number;at:number;current:number|null;worst:number|null;top:number|null;symbol:string|null;
  cash:number|null;shortfall:number|null;limit:number|null;min_cash:number|null;max_drawdown:number|null;alerts:string[];
};
const threshold=(v:number|null)=>v==null?"未设":pct(v);
const loss=(v:number|null)=>v==null?"未知":pct(-v);
const day=(at:number)=>new Date(at*1000).toISOString().slice(0,10);

export function Guardrails(p:{real:boolean;session:Workspace;data:Overview;version?:number;open?:()=>void}){
  const checks=computed<Checks|null>(()=>{
    p.version;
    return JSON.parse(p.session.checks(p.real,p.data.end));
  });
  return <View class="bg-white rounded-xl p-5 gap-1">
    <View class="flex-row justify-between items-center">
      <Text class="font-semibold text-[#102f3c]">个人风控</Text>
      <If when={!!p.open}><Action label="查看与设置限额" active run={()=>p.open?.()}/></If>
    </View>
    <If when={checks()} else={<Text>缺少可用快照。</Text>}>{c=><View class="gap-1">
      <Text class="text-xs text-[#637885]">{day(c().from)+" 至 "+day(c().at)+" · 最多 90 天 · 回撤已扣除出入金"}</Text>
      {c().alerts.map(a=><Text class="text-sm font-semibold text-[#b04035]">{a}</Text>)}
      <Row label="当前 / 最深回撤 · 上限" value={loss(c().current)+" / "+loss(c().worst)+" · "+threshold(c().max_drawdown)}/>
      <Row label={"最大直接持仓 "+(c().symbol??"")+" · 上限"} value={pct(c().top)+" · "+threshold(c().limit)}/>
      <Row label="现金占比 · 下限" value={pct(c().cash)+" · "+threshold(c().min_cash)}/>
      <If when={(c().shortfall??0)>0}><Row label="现金缺口" value={amount(c().shortfall)+" "+p.data.snapshot.currency}/></If>
      <If when={c().current==null}><Text class="text-xs text-[#98601f]">快照不足、流水缺失或净值异常，无法评估回撤。</Text></If>
      <If when={c().top==null||c().cash==null}><Text class="text-xs text-[#98601f]">净值或持仓估值不完整，部分限额无法评估。</Text></If>
      <Text class="text-xs text-[#637885]">按净资产计，直接持仓仅含股票和 ETF。现金不等于可用购买力。未设的项目不会提醒。</Text>
    </View>}</If>
  </View>;
}

export function Exposure(p:{real:boolean;session:Workspace;data:Overview}){
  const read=(raw=""):Details|null=>JSON.parse(p.session.exposure(p.real,p.data.end,raw));
  const version=signal(0);
  const result=computed(()=>{version();return read();});
  const initial=result()?.settings;
  const open=signal(false);
  const limit=signal(initial?.limit==null?"":String(initial.limit*100));
  const drawdown=signal(initial?.max_drawdown==null?"":String(Number((initial.max_drawdown*100).toFixed(8))));
  const reserve=signal(initial?.min_cash==null?"":String(initial.min_cash*100));
  const weights=signal(JSON.stringify({funds:initial?.funds??{},sectors:initial?.sectors??{}},null,2));
  const message=signal("");
  const save=()=>{
    const fraction=(s:string)=>s.trim()?Number(s)/100:null;
    try{
      if(![limit(),reserve(),drawdown()].every(v=>!v.trim()||(/^\d+(\.\d+)?$/.test(v.trim())&&Number(v)<=100))||
          (drawdown().trim()&&Number(drawdown())===0)){
        message.set("限额请填 0 到 100 的百分数，回撤上限须大于 0。留空可关闭提醒。");return;
      }
      const source=JSON.parse(weights());
      if(!read(JSON.stringify({...source,limit:fraction(limit()),min_cash:fraction(reserve()),max_drawdown:fraction(drawdown())})))throw new Error();
      message.set("已保存至当前工作区");
      version.update(v=>v+1);
    }catch{message.set("请核对权重、日期和格式，单只基金的成分权重总和不能超过 1。");}
  };
  return <View class="gap-3">
    <Guardrails real={p.real} session={p.session} data={p.data} version={version()}/>
    <View class="bg-white rounded-xl p-5 gap-2">
    <Text class="text-lg font-semibold text-[#102f3c]">穿透敞口与个人限额</Text>
    <Action label={open()?"收起风险设置":"设置个人限额与成分"} run={()=>open.update(v=>!v)}/>
    <If when={open()}>
      <Text class="text-xs text-[#637885]">留空关闭对应提醒。回撤填写正数。演示设置仅在本次运行有效。</Text>
      <View class="flex-row gap-2">
        <Field label="回撤上限 %" value={drawdown()} edit={v=>drawdown.set(v)}/>
        <Field label="直接持仓上限 %（可留空）" value={limit()} edit={v=>limit.set(v)}/>
        <Field label="现金下限 %（可留空）" value={reserve()} edit={v=>reserve.set(v)}/>
      </View>
      <Text class="text-xs text-[#637885]">手动录入已核实的 ETF 成分和行业。未提供或晚于快照的成分不会用于计算。</Text>
      <Text class="text-xs text-[#637885]">{'示例  {"funds":{"INDEX.US":{"as_of":"2025-01-01","weights":{"DEMO.US":0.2}}},"sectors":{"DEMO.US":"合成行业"}}'}</Text>
      <Field label="成分与行业 JSON" multiline value={weights()} edit={v=>weights.set(v)}/>
      <Action label="保存风险设置" active run={save}/>
      <Text class="text-sm text-[#42576a]">{message()}</Text>
    </If>
    <If when={result()} else={<Text>需要正净资产及持仓快照。</Text>}>{r=><View class="gap-2">
      <Text class="text-sm text-[#637885]">按净资产计。名义和 Delta 列仅展示期权增量。穿透列保留未分配的 ETF 权重。</Text>
      <Row label="期权 Delta 覆盖 / 未估值现货" value={r().covered+" / "+r().total+"　·　"+r().missing}/>
      <Row label="最大单项占比历史分位" value={r().samples<60?"不足 60 个观测日":pct(r().rank)}/>
      {r().alerts.map(a=><Text class="text-sm text-[#98601f]">{a}</Text>)}
      {r().funds.map(f=><Row label={f.symbol+" · "+(f.day??"缺成分日期")} value={"已分配 "+pct(f.covered)}/>)}
      <View class="flex-row bg-[#edf7f4] p-2 rounded-lg">
        {["标的","直接","穿透","名义","Delta","穿透 + Δ"].map(k=><Text class="flex-1 text-xs text-[#006356]">{k}</Text>)}
      </View>
      {Object.entries(r().rows).map(([name,v])=><View class="gap-1 px-2">
        <View class="flex-row">
          <Text class="flex-1 text-xs">{name}</Text>
          {[v.direct,v.replica,r().covered===r().total?v.nominal:null,r().covered===r().total?v.delta:null,r().covered===r().total?v.replica+v.delta:null].map(x=>
            <Text class="flex-1 text-xs text-[#17374a]">{pct(x)}</Text>)}
        </View>
        <If when={v.time!=null}><Text class="text-xs text-[#637885]">期权报价 {instant(v.time)}</Text></If>
      </View>)}
      {Object.entries(r().sectors).map(([name,v])=><Row label={"行业 · "+name} value={pct(v)}/>)}
    </View>}</If>
    </View>
  </View>;
}
