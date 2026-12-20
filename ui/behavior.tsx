import { Text, View } from "nsh";
import type { Workspace } from "enhance-native";
import { Row } from "./controls";
import { instant, amount } from "./model";
type Review={
  audit:{from:number;to:number;entries:unknown[]|null;checked:string[];
    official:{start:string;end:string;profit:number;currency:string}|null;
    actions:{day:string;symbol:string;kind:string;description:string;ratio:number|null}[]};
  actual:number;currency:string;baseline:number|null;advantage:number|null;
  difference:number|null;fees:number|null;weekly:number;turnover:number|null;matched:number;
  unresolved:number;mean_days:number|null;median_days:number|null;win:number|null;expectation:number|null;
  payoff:number|null;after_add:number|null;after_sale:number|null;chase:number;panic:number;after_loss:number;
  premium:number|null;option_profit:number;periods:Record<string,{mean:number;n:number}>;
};
const pct=(v:number|null)=> v==null?"暂无":(100*v).toFixed(2)+"%";
const fixed=(v:number|null)=>v==null?"暂无":v.toFixed(2);
export function Behavior(p:{session:Workspace;real:boolean;revision:number}){
  let previous=-1;
  let review:Review|null=null;
  const current=()=>{
    if (previous!==p.revision){
      previous=p.revision;
      review=JSON.parse(p.session.behavior(p.real));
    }
    return review;
  };
  return <If when={current()} else={<Text>暂缺两次快照或月度同步尚未完成。同步期间可继续查看原始流水。</Text>}>{r=><View class="gap-4">
    <View class="rounded-xl p-5 bg-white gap-2">
      <Text class="text-lg font-semibold text-[#102f3c]">如果没有操作</Text>
      <Text class="text-sm text-[#637885]">近 30 天可用区间 · {r().currency}</Text>
      <Text class="text-xs text-[#637885]">{instant(r().audit.from)+"  →  "+instant(r().audit.to)}</Text>
      <Row label="实际期末净资产" value={amount(r().actual)}/>
      <Row label="冻结期初持仓" value={amount(r().baseline)}/>
      <Row label="实际相对不操作" value={amount(r().advantage,true)}/>
      <Text class="text-sm text-[#637885]">期初数量按已确认的拆合股调整，使用期末单位估值。沿用实际外部流水、股息、费用及汇率影响。缺少期末报价、公司行动或对账不平时不估算。</Text>
    </View>
    <View class="rounded-xl p-5 bg-white gap-2">
      <Text class="font-semibold text-[#102f3c]">官方收益核对</Text>
      <If when={r().audit.official} else={<Text>没有可用的官方收益摘要</Text>}>{o=><View>
        <Row label={o().start+" → "+o().end} value={amount(o().profit,true)+" "+o().currency}/>
        <Row label="本地收益减官方收益" value={r().difference==null?"统计口径未对齐":amount(r().difference,true)}/>
      </View>}</If>
      <Row label="已检查公司行动的证券数" value={String(r().audit.checked.length)}/>
      {r().audit.actions.map(a=><Text class="text-sm text-[#42576a]">{a.day+"   "+a.symbol+"  "+a.kind+"  "+a.description+(a.ratio==null?" · 待核对":"")}</Text>)}
      <Row label="区间费用" value={amount(r().fees,true)}/>
    </View>
    <View class="rounded-xl p-5 bg-white gap-2">
      <Text class="font-semibold text-[#102f3c]">成交行为</Text>
      <If when={r().audit.entries!=null} else={<Text>成交数据缺失或方向不明，暂停行为统计。</Text>}>
        <Row label="成交笔数 / 折合每周" value={r().audit.entries?.length+" / "+fixed(r().weekly)}/>
        <Row label="双边成交额折半换手率" value={pct(r().turnover)}/>
        <Row label="闭合批次 / 未纳入成交" value={r().matched+" / "+r().unresolved}/>
        <Row label="持有天数 · 均值 / 中位数" value={fixed(r().mean_days)+" / "+fixed(r().median_days)}/>
        <Row label="胜率 / 平均盈亏比" value={pct(r().win)+" / "+fixed(r().payoff)}/>
        <Row label="等权批次平均收益" value={pct(r().expectation)}/>
        <Row label="加仓后 / 卖出后 5 日标的变化" value={pct(r().after_add)+" / "+pct(r().after_sale)}/>
        <Row label="涨幅 ≥ 3% 时买入 / 跌幅 ≥ 3% 时卖出" value={r().chase+" / "+r().panic}/>
        <Row label="亏损后 24 小时内成交" value={String(r().after_loss)}/>
        <Row label="期权净权利金" value={fixed(r().premium)}/>
        <Row label="匹配期权的已实现毛损益" value={r().matched?fixed(r().option_profit):"暂无"}/>
        {Object.entries(r().periods).map(([name,v])=><Row label={name+" · "+v.n+" 个闭合批次"} value={pct(v.mean)}/>)}
        <Text class="text-sm text-[#637885]">按成交顺序先进先出，不含手续费。期初已有持仓、公司行动、缺乘数及跨币种的成交不参与配对。仅描述已取得的样本，不能据此认定交易动机。</Text>
      </If>
    </View>
  </View>}</If>;
}
