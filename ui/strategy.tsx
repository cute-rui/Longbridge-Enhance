import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { PerformanceChart, type Workspace } from "enhance-native";
import { Action, Field, Row } from "./controls";
import type { Overview } from "./model";

type Run = {
  first:string;last:string;total_return:number;hold_return:number;benchmark_return:number|null;
  drawdown:number;hold_drawdown:number|null;fill_count:number;pending:string|null;exit_signal:string|null;
  equity:number[];hold:number[];
  fills:{signal_day:string;fill_day:string;units:number;fee:number;price:number;rebuilt:boolean}[];
};
type Stats={total_return:number;drawdown:number};
type Study={full:Run;train:Stats|null;test:Stats|null;rolling_count:number;worst_window:number|null;higher_cost:Stats;higher_slippage:Stats;smaller_target:Stats};
type Account={id:string;symbol:string;active:boolean;unavailable?:boolean;run?:Run};
type Comparison={id:string;lift:number;drawdown:number;changed:string[]};
type Reply={error?:string;comparisons?:Comparison[]; accounts?:Account[];report?:Study; version?:string[];draft?:string};
const errors:Record<string,string>={
  Phrase:"请按示例填写完整条件。支持 VIX、价格、RSI14 和日均线，以且或或连接，最后写仓位上限或目标仓位。",
  Schema:"草案格式或字段不符合约定，只允许停用的模拟策略。",
  Future:"无法保证跨市场信息在收盘时已可用。", History:"完整日线不足或日期无法对齐。",
  UnknownInput:"引用了未知的指标或账户。", Duplicate:"标识重复。请为新策略使用新版本。",
  Cycle:"指标依赖成环。",Unsupported:"只支持持仓中的股票和普通 ETF。",
  InvalidCapital:"请核对本金、仓位和费用参数。", Storage:"本地存储不可用。",
  MissingLimits:"请先在风险中心设置直接持仓上限和现金下限。回撤退出模型还需要回撤上限。",
  ReviewRequired:"需由本人审核后开启模拟。"
};
const pct=(n?:number|null)=>n==null?"暂无":(n*100).toFixed(2)+"%";

function Summary(props:{run:Run}){
  return <View class="gap-1">
    <Text class="text-sm text-[#637885]">{props.run.first+" 至 "+props.run.last}</Text>
    <If when={props.run.equity.length>1}>
      <PerformanceChart series={JSON.stringify([props.run.equity,props.run.hold])}/>
    </If>
    <Row label="策略收益 / 持有收益" value={pct(props.run.total_return)+" / "+pct(props.run.hold_return)}/>
    <Row label="NDX 收益" value={pct(props.run.benchmark_return)}/>
    <Row label="策略 / 持有最大回撤" value={pct(props.run.drawdown)+" / "+pct(props.run.hold_drawdown)}/>
    <If when={props.run.exit_signal}><Row label="触发回撤退出的收盘日" value={props.run.exit_signal??""}/></If>
    <Row label="未执行信号" value={props.run.pending ?? "无"}/>
    <Row label="成交笔数" value={String(props.run.fill_count)}/>
    {props.run.fills.slice(-5).reverse().map(f=><View class="bg-[#f3f6f7] p-3 rounded-lg">
      <Text class="text-xs text-[#637885]">{f.signal_day+" 收盘 → "+f.fill_day+" 开盘"+(f.rebuilt?" · 离线补算":"")}</Text>
      <Text class="text-sm text-[#102f3c]">{f.units.toFixed(4)+" × "+f.price.toFixed(2)+"　费用 "+f.fee.toFixed(2)}</Text>
    </View>)}
  </View>;
}

export function Strategy(props:{data:Overview; real:boolean; session:Workspace}){
  const send=(req?:object):Reply=>JSON.parse(props.session.strategy(props.real,req ? JSON.stringify(req):""));
  const template=send().draft ?? "";
  const draft=signal(template);
  const phrase=signal("当 VIX 高于 25 且价格低于 60 日均线时，将仓位限制在 8%");
  const comparisons=signal<Comparison[]>([]);
  const generated=signal(false);
  const eligible=()=>props.data.snapshot.positions.filter(p=>p.kind!=="Option");
  const symbol=signal(eligible()[0]?.symbol??"");
  const initial=signal("10000");
  const fraction=signal("100");
  const commission=signal("2");
  const slippage=signal("5");
  const study=signal<Study|null>(null);
  const pair=signal<{cap:Study;exit:Study}|null>(null);
  const error=signal("");
  const paper=signal(false);
  const accounts=signal<Account[]>([]);
  const review=signal(false);
  const clear=()=>{pair.set(null);study.set(null);generated.set(false);error.set("");review.set(false);};
  const change=(setter:(v:string)=>void,v:string)=>{setter(v);clear();};
  const loadModel=(exit:boolean)=>{
    clear();
    const reply=send({op:"Model",exit});
    if(reply.draft){draft.set(reply.draft);generated.set(true);}
    else error.set(errors[reply.error??"MissingLimits"]??errors.MissingLimits);
  };
  const run=(op:string,id?:string)=>{
    const config={capital:Number(initial()),initial_weight:Number(fraction())/100,
      commission_bps:Number(commission()),slippage_bps:Number(slippage())};
    let request:object={op};
    if(op==="Compare") {pair.set(null);review.set(false);}
    if(op==="Study"||op==="Approve"||op==="Compare"){
      if([initial(),fraction(),commission(),slippage()].some(v=>!v.trim()||!Number.isFinite(Number(v)))){
        error.set(errors.InvalidCapital);return;
      }
      if(op==="Compare"){
        const models=[false,true].map(exit=>send({op:"Model",exit}));
        const [left,right]=models;
        if(!left.draft||!right.draft){error.set(errors.MissingLimits);return;}
        const check=(draft:string)=>send({op:"Study",draft,symbol:symbol(),config});
        const a=check(left.draft), b=check(right.draft);
        if(!a.report||!b.report||a.report.full.first!==b.report.full.first||a.report.full.last!==b.report.full.last){
          error.set(errors[a.error??b.error??"History"]??errors.History);return;
        }
        error.set("");
        pair.set({cap:a.report,exit:b.report});
        return;
      }
      request={op,draft:draft(),symbol:symbol(),config,...(op==="Approve"?{approved:true}:{})};
    }
    if(op==="Stop")request={op,id};
    const response=send(request);
    error.set(response.error ? errors[response.error]??"无法完成模拟。" : "");
    if(response.report){study.set(response.report);comparisons.set(response.comparisons??[]);}
    if(response.accounts){
      accounts.set(response.accounts);
      paper.set(true);
      review.set(false);
    }
  };
  return <View class="gap-4">
    <View class="flex-row gap-2">
      <Action label="策略回测" active={!paper()} run={()=>{paper.set(false);error.set("");}}/>
      <Action label="模拟账户" active={paper()} run={()=>run("List")}/>
    </View>
    <Text class="text-sm text-[#637885]">股票与普通 ETF · 单标的模拟，允许碎股。信号在收盘产生，最早下一交易日开盘模拟成交。</Text>
    <If when={!!error()}><Text class="text-sm text-[#b04035]">{error()}</Text></If>
    <If when={paper()} else={<View class="gap-3">
      <View class="bg-white rounded-xl p-5 gap-3">
        <View class="flex-row gap-1 flex-wrap">
          {eligible().map(p=><Action label={p.symbol} active={symbol()===p.symbol} run={()=>change(symbol.set,p.symbol)}/>)}
        </View>
        <View class="flex-row gap-2">
          <Field label="模拟本金" value={initial()} edit={v=>change(initial.set,v)}/>
          <Field label="起始仓位 %" value={fraction()} edit={v=>change(fraction.set,v)}/>
          <Field label="佣金 bp" value={commission()} edit={v=>change(commission.set,v)}/>
          <Field label="滑点 bp" value={slippage()} edit={v=>change(slippage.set,v)}/>
        </View>
        <Action label="使用快照净值和单项权重" run={()=>{
          const snap=props.data.snapshot;
          const value=snap.positions.find(p=>p.symbol===symbol())?.value;
          if(snap.net<=0||value==null||value<0||value>snap.net){error.set(errors.InvalidCapital);return;}
          clear();initial.set((snap.net/100).toFixed(2));fraction.set((100*value/snap.net).toFixed(6));
        }}/>
        <Text class="text-xs text-[#637885]">套用快照后，其余资产在模拟中按现金处理。多个版本可使用相同的起始设置。</Text>
        <View class="rounded-lg bg-[#edf7f4] p-3 gap-2">
          <Text class="font-semibold text-[#006356]">从个人限额生成模型</Text>
          <Text class="text-sm text-[#42576a]">仅减仓。取直接持仓上限与扣除现金储备后比例的较小值。回撤退出按本轮单标的模拟净值从峰值计算，触线后下一开盘清仓，不再买回。跳空和成本可能使实际回撤超过上限。</Text>
          <View class="flex-row gap-2 flex-wrap">
            <Action label="限仓与现金储备" run={()=>loadModel(false)}/>
            <Action label="限仓与回撤退出" run={()=>loadModel(true)}/>
            <Action label="对比两种模型" active run={()=>run("Compare")}/>
          </View>
          <If when={pair()}>{v=><View class="rounded-lg bg-white p-3">
            <Text class="font-semibold text-[#102f3c]">同一标的与费用 · 限仓 / 限仓加退出</Text>
            <Text class="text-sm text-[#637885]">{symbol()+"　"+v().cap.full.first+" 至 "+v().cap.full.last}</Text>
            <Row label="策略收益" value={pct(v().cap.full.total_return)+" / "+pct(v().exit.full.total_return)}/>
            <Row label="最大回撤" value={pct(v().cap.full.drawdown)+" / "+pct(v().exit.full.drawdown)}/>
            <Row label="后 30% 收益" value={pct(v().cap.test?.total_return)+" / "+pct(v().exit.test?.total_return)}/>
            <Row label="成本提高后收益" value={pct(v().cap.higher_cost.total_return)+" / "+pct(v().exit.higher_cost.total_return)}/>
            <Row label="退出信号日" value={v().exit.full.exit_signal??"未触发"}/>
            <Text class="text-xs text-[#637885]">对比不会改写下方草案或开启模拟。</Text>
          </View>}</If>
          <Text class="text-xs text-[#637885]">仅生成可编辑草案。保存新限额后请重新生成，已审核模拟保持原规则。</Text>
        </View>
        <Field label="中文策略条件" value={phrase()} edit={v=>change(phrase.set,v)}/>
        <View class="flex-row gap-2">
          <Action label="生成模拟草案" active run={()=>{
            clear();
            const reply=send({op:"Compose",phrase:phrase()});
            if(reply.draft){draft.set(reply.draft);generated.set(true);}
            else error.set(errors[reply.error??"Phrase"]??errors.Phrase);
          }}/>
          <Action label="趋势示例" run={()=>change(phrase.set,"价格高于20日均线时目标仓位60%")}/>
          <Action label="RSI 示例" run={()=>change(phrase.set,"RSI14低于30时目标仓位20%")}/>
        </View>
        <If when={generated()}><Text class="text-sm text-[#007969]">本地草案已生成，尚未开启模拟</Text></If>
        <Text class="text-sm text-[#102f3c]">策略 JSON · 可粘贴修改</Text>
        <Input accessibilityLabel="策略 JSON" multiline value={draft()} onChange={({value})=>change(draft.set,value)}
          class="h-48 rounded-lg bg-[#f3f6f7] p-3 text-xs text-[#17374a]"/>
        <View class="flex-row gap-2">
          <Action label="校验并回测" active run={()=>run("Study")}/>
          <Action label="恢复示例" run={()=>change(draft.set,template)}/>
        </View>
      </View>
      <If when={study()}>{result=><View class="rounded-xl bg-white p-5 gap-2">
        <Text class="font-semibold text-[#102f3c]">净值对比 · 策略与持有</Text>
        <Summary run={result().full}/>
        <Text class="mt-3 font-semibold text-[#102f3c]">稳定性检查</Text>
        <Row label="前 70% / 后 30%" value={pct(result().train?.total_return)+" / "+pct(result().test?.total_return)}/>
        <Row label="样本外最大回撤" value={pct(result().test?.drawdown)}/>
        <Row label="20 日窗口数 / 最差收益" value={result().rolling_count+" / "+pct(result().worst_window)}/>
        <Row label="提高佣金后" value={pct(result().higher_cost.total_return)}/>
        <Row label="提高滑点后" value={pct(result().higher_slippage.total_return)}/>
        <Row label="目标权重缩小一成" value={pct(result().smaller_target.total_return)}/>
        {comparisons().map(c=><View class="rounded-lg p-3 bg-[#edf7f4]">
          <Text class="font-semibold text-[#006356]">对比 {c.id}</Text>
          <Text class="text-sm text-[#42576a]">相同本金、费用与区间 · 变动项 {c.changed.join(" / ")||"无"}</Text>
          <Row label="收益差 / 最大回撤差" value={pct(c.lift)+" / "+pct(c.drawdown)}/>
        </View>)}
        <If when={review()} else={<Action label="审核模拟设置" run={()=>review.set(true)}/>}>
          <Text>即将以最近完整日线为起点创建独立模拟账户。仅在应用运行时更新，历史回测成交不计入账户。</Text>
          <View class="flex-row gap-2">
            <Action label="确认并开启模拟" active run={()=>run("Approve")}/>
            <Action label="取消" run={()=>review.set(false)}/>
          </View>
        </If>
      </View>}</If>
    </View>}>
      <If when={!accounts().length}><Text class="text-sm text-[#637885]">暂无模拟账户，请先审核回测结果。</Text></If>
      {accounts().map(a=><View class="rounded-xl bg-white p-5 gap-2">
        <Row label={a.id} value={!a.active?"已停用":a.unavailable?"数据不足":"模拟中"}/>
        <If when={a.run}>{run=><Summary run={run()}/>}</If>
        <If when={a.active}><Action label="停止模拟" run={()=>run("Stop",a.id)}/></If>
      </View>)}
    </If>
  </View>;
}
