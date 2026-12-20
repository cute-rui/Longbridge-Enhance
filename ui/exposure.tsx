import { computed, signal, Text, View } from "nsh";
import type { Workspace } from "enhance-native";
import { Action, Field, Row } from "./controls";
import { instant, type Overview } from "./model";

type Values={direct:number;replica:number;nominal:number;delta:number;time:number|null};
type Details={
  rows:Record<string,Values>;funds:{symbol:string;day:string|null;covered:number}[];
  alerts:string[];covered:number;total:number;missing:number;sectors:Record<string,number>;
  rank:number|null;samples:number;settings:{limit:number|null;min_cash:number|null;funds:unknown;sectors:unknown};
};
const pct=(v:number|null)=>v==null?"暂无":(100*v).toFixed(1)+"%";
export function Exposure(p:{real:boolean;session:Workspace;data:Overview}){
  const read=(raw=""):Details|null=>JSON.parse(p.session.exposure(p.real,p.data.end,raw));
  const version=signal(0);
  const result=computed(()=>{version();return read();});
  const initial=result()?.settings;
  const open=signal(false);
  const limit=signal(initial?.limit==null?"":String(initial.limit*100));
  const reserve=signal(initial?.min_cash==null?"":String(initial.min_cash*100));
  const weights=signal(JSON.stringify({funds:initial?.funds??{},sectors:initial?.sectors??{}},null,2));
  const message=signal("");
  const save=()=>{
    const fraction=(s:string)=>s.trim()?Number(s)/100:null;
    try{
      if(![limit(),reserve()].every(v=>Number.isFinite(Number(v))))throw new Error();
      const source=JSON.parse(weights());
      if(!read(JSON.stringify({...source,limit:fraction(limit()),min_cash:fraction(reserve())})))throw new Error();
      message.set("已保存至当前工作区");
      version.update(v=>v+1);
    }catch{message.set("请核对权重、日期和格式，单只基金的成分权重总和不能超过 1。");}
  };
  return <View class="bg-white rounded-xl p-5 gap-2">
    <Text class="text-lg font-semibold text-[#102f3c]">穿透敞口与个人限额</Text>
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
    <Action label={open()?"收起风险设置":"设置个人限额与成分"} run={()=>open.update(v=>!v)}/>
    <If when={open()}>
      <View class="flex-row gap-2">
        <Field label="直接持仓上限 %（可留空）" value={limit()} edit={v=>limit.set(v)}/>
        <Field label="现金下限 %（可留空）" value={reserve()} edit={v=>reserve.set(v)}/>
      </View>
      <Text class="text-xs text-[#637885]">手动录入已核实的 ETF 成分和行业。未提供或晚于快照的成分不会用于计算。</Text>
      <Text class="text-xs text-[#637885]">{'示例  {"funds":{"INDEX.US":{"as_of":"2025-01-01","weights":{"DEMO.US":0.2}}},"sectors":{"DEMO.US":"合成行业"}}'}</Text>
      <Field label="成分与行业 JSON" multiline value={weights()} edit={v=>weights.set(v)}/>
      <Action label="保存风险设置" active run={save}/>
      <Text class="text-sm text-[#42576a]">{message()}</Text>
    </If>
  </View>;
}
