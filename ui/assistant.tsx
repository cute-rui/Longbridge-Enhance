import { signal, Text, View } from "nsh";
import { PerformanceChart, type Workspace } from "enhance-native";
import { Action, Row } from "./controls";
import { amount, instant, type Health } from "./model";

const modes:Record<string,string>={Brief:"今日简报",Quick:"快速回答",Standard:"标准分析",Deep:"深度研究",Review:"决策复盘",Strategy:"策略分析"};
const messages:Record<string,string>={
  queued:"已排队",analyzing:"正在生成",completed:"已完成",history:"历史报告",cached:"本机缓存",
  unsafe:"隔离检查未通过，已停止云端分析。",quota:"订阅未登录、额度未知或已耗尽。",
  interrupted:"已中断",rejected:"服务拒绝请求或返回了无效的数据引用。",offline:"Codex 未连接或请求超时。",
  storage:"无法保存加密报告。"
};
const labels:Record<string,string>={
  "portfolio.summary":"资产净值","portfolio.changes":"资产变化","portfolio.positions":"持仓",
  "portfolio.history":"组合与基准","portfolio.attribution":"投资收益","portfolio.cash_flow":"资金流水",
  "risk.drawdown":"最大回撤","risk.concentration":"绝对市值集中度","risk.summary":"风险概览",
  "market.quote":"指数收盘价","market.candles":"历史收盘价","market.watchlist":"关注标的","market.events":"市场事件",
  "options.positions":"期权持仓","options.expirations":"到期日","options.greeks":"合约敏感度","options.assignment_risk":"空头合约",
  "memory.search":"获授权的记忆类别","decision.review":"已完成复盘","decision.history":"决策记录",
  "strategy.list":"模拟策略","strategy.compare":"同区间策略对比","strategy.signals":"最近模拟信号",
  "technical.indicators":"NDX 日线","risk.exposure":"穿透敞口"
};
const comments:Record<string,string>={
  review_concentration:"建议结合集中度变化复查单项敞口。",
  review_attribution:"建议检查收益归因与未解释差额。",
  check_coverage:"覆盖不足时，请先核对缺失数据。",
  review_thesis:"请对照原有投资假设和失效条件复查。"
};
export type AnalysisState = {
  providers:{name:string;origin:string;model:string}[];
  auto:boolean; busy:boolean; state:string; bytes:number; archive:string[];
  result:{frame?:number;model:string;at:number;effort:string;projection:unknown;mode:string;
    rendered:{blocks:{block:{kind:string;comment:string;dataset:string};data:unknown}[]}}|null;
};

function Observation(props:{name:string;data:unknown}){
  const label=labels[props.name]??props.name;
  const v=props.data;
  if(props.name==="chart.create"&&Array.isArray(v))return <PerformanceChart series={JSON.stringify(v)}/>;
  if(props.name==="risk.correlation"&&typeof v==="number")return <Row label="与基准相关系数" value={v.toFixed(3)}/>;
  if ((props.name==="portfolio.history"||props.name==="market.candles")&&Array.isArray(v)){
    return <View><Text>{label}</Text><PerformanceChart series={JSON.stringify(props.name==="portfolio.history"?v:[v])}/></View>;
  }
  if(Array.isArray(v))return <Row label={label} value={v.length+" 条记录"}/>;
  if(typeof v==="number")return <Row label={label} value={props.name==="risk.drawdown"?(100*v).toFixed(2)+"%":amount(v,true)}/>;
  const data=v as Record<string,unknown>;
  if(props.name==="portfolio.summary")return <Row label={label} value={amount(Number(data.net))+" "+String(data.currency)}/>;
  if(props.name==="portfolio.attribution")return <View>
    <Row label={label} value={amount(Number(data.investment),true)}/>
    <Row label="未解释差额" value={amount(Number(data.residual),true)}/>
  </View>;
  if(props.name==="risk.concentration")return <Row label={label} value={data.hhi==null?"覆盖不足":Number(data.hhi).toFixed(3)}/>;
  if(props.name==="market.quote")return <Row label={String(data.symbol)} value={String(data.close)}/>;
  if(props.name==="market.vix")return <Row label={"VIX · "+String(data.day)} value={Number(data.close).toFixed(2)}/>;
  if(props.name==="market.regime")return <Row label="VIX 历史分位" value={data.percentile==null?"样本不足":(100*Number(data.percentile)).toFixed(1)+"%"}/>;
  if(props.name==="risk.exposure")return <Row label="已计 Delta 合约 / 总数" value={String(data.covered)+" / "+String(data.total)}/>;
  if(props.name==="risk.stress_test")return <Row label="现货价格下跌 5% 的模拟影响" value={amount(Math.round(Number(data.impact_minor)),true)}/>;
  if(props.name==="options.groups")return <Row label="候选标的 · 需要核实" value={String(Object.keys(data.candidates??{}).length)}/>;
  if(props.name==="options.payoff")return <Row label="到期情景" value={String(data.shape)}/>;
  if(props.name==="technical.support_resistance")return <Row label="NDX · 支撑 / 压力区数" value={String((data.support as unknown[]).length)+" / "+String((data.resistance as unknown[]).length)}/>;
  if(props.name==="strategy.backtest"){
    const study=data.summary as {total_return:number;drawdown:number};
    return <Row label="模拟收益 / 最大回撤" value={(100*study.total_return).toFixed(2)+"% / "+(100*study.drawdown).toFixed(2)+"%"}/>;
  }
  if(props.name==="strategy.signals")return <Row label={label} value={String(data.pending??"无")}/>;
  if(props.name==="strategy.validate")return <Text>最近的模拟草案已通过本地校验</Text>;
  if(props.name==="strategy.draft")return <Row label="模拟草案" value={String(data.name)+" · "+String(data.version)}/>;
  if(props.name==="memory.propose")return <Text>可将判断保存为待确认记忆。</Text>;
  return <Row label={label} value={data.samples==null ? "覆盖不足" : data.samples+" 个样本"}/>;
}

export function Assistant(props:{transfer:(s:string,decision:boolean,i:number)=>void;openFrame:(i:number)=>void;real:boolean;session:Workspace;health:Health}){
  const model=signal("");
  const channel=signal("");
  const consent=signal(false);
  const mode=signal("Brief");
  const preview=signal("");
  const error=signal("");
  const status=()=>props.health.analysis;
  const action=(name:string,param="")=>{
    const result=JSON.parse(props.session.analysis(name,param));
    error.set(result===null?"暂时无法执行，请检查账户与连接状态。":"");
    return result;
  };
  return <View class="gap-3">
    <View class="bg-white rounded-xl p-5 gap-3">
      <Text class="font-semibold text-lg text-[#102f3c]">只读分析 · {channel()||"Codex"}</Text>
      <Text class="text-sm text-[#566d7b]">底栏查询在本机处理。此处可主动提交脱敏快照，原始金额、持仓数量和成本在本机填充。订阅服务可能使用已有付费额度，应用无法撤回已发生的消耗。</Text>
      <If when={props.real} else={<Text class="text-sm text-[#98601f]">演示空间不会调用云端。连接账户后可预览脱敏内容。</Text>}>
        <View class="flex-row flex-wrap">
          {Object.keys(modes).map(m=><Action label={modes[m]} active={mode()===m} run={()=>mode.set(m)}/>)}
        </View>
        <View class="flex-row flex-wrap">
          <Action label="Codex" active={!channel()} run={()=>{channel.set("");consent.set(false);}}/>
          {status().providers.map(p=><Action label={p.name} active={channel()===p.name} run={()=>{channel.set(p.name);consent.set(false);}}/>)}
        </View>
        <If when={!!channel()} else={<Text class="text-sm text-[#637885]">订阅模型</Text>}>
          {status().providers.filter(p=>p.name===channel()).map(p=><Text class="text-sm text-[#98601f]">本次接收方 {p.origin} · {p.model}。备用服务可能单独收费。每日简报仅使用 Codex。</Text>)}
        </If>
        <If when={!channel()}>
        <View class="flex-row flex-wrap">
          <Action label="订阅默认" active={!model()} run={()=>model.set("")}/>
          {(props.health.codex?.models??[]).map(m=><Action label={m} active={model()===m} run={()=>model.set(m)}/>)}
        </View>
        </If>
        <Action label="预览最新快照的出站数据" run={()=>preview.set(JSON.stringify(action("preview"),null,2))}/>
        <If when={!!preview()}><Text class="text-xs text-[#42576a]">{preview()}</Text></If>
        <View class="flex-row gap-2 flex-wrap">
          <If when={status().busy} else={<Action label={!channel()?"分析最新快照":!consent()?"使用所选接口":"确认本次发送"} active run={()=>{
            if(channel()&&!consent()){consent.set(true);return;}
            action(mode(),channel()?"api/"+channel():model());consent.set(false);
          }}/>}>
            <Action label="中断请求" run={()=>action("cancel")}/>
          </If>
          <Action label={status().auto?"停用 Codex 每日简报":"启用 Codex 每日简报"} run={()=>action("automatic",status().auto?"off":"on")}/>
        </View>
        <Text class="text-sm text-[#42576a]">{messages[status().state]??"等待请求"}{status().busy?" · 已接收 "+status().bytes+" 字节":""}</Text>
        <If when={!!error()}><Text>{error()}</Text></If>
      </If>
    </View>
    <If when={props.real ? status().result : null}>{item=><View class="bg-white rounded-xl p-5 gap-2">
      <Text class="font-semibold">{modes[item().mode]} · {item().model} · {item().effort}</Text>
      <Text class="text-xs text-[#637885]">{instant(item().at)}</Text>
      {item().rendered.blocks.map(b=><View>
        <Text class="text-xs text-[#007969]">{b.block.kind}</Text>
        <If when={!!b.block.comment} else={<Observation name={b.block.dataset} data={b.data}/>}>
          <Text>{comments[b.block.comment]}</Text>
          <If when={item().frame!=null}>
            <View class="flex-row gap-1">
              <Action label="带入记忆草稿" run={()=>props.transfer(comments[b.block.comment],false,item().frame!)}/>
              <Action label="带入决策草稿" run={()=>props.transfer(comments[b.block.comment],true,item().frame!)}/>
            </View>
          </If>
        </If>
      </View>)}
      <If when={item().frame!=null}><Action label="重新打开当时快照" run={()=>props.openFrame(item().frame!)}/></If>
      <Action label="查看本次出站数据" run={()=>preview.set(JSON.stringify(item().projection,null,2))}/>
    </View>}</If>
    <If when={props.real&&status().archive.length>0}>
      <View class="rounded-xl bg-white p-5 gap-2">
        <Text class="font-semibold">历史报告</Text>
        {status().archive.map(id=><Action label={instant(Number(id.split("-")[0]))+" · "+id.split("-").slice(2).join("-")} run={()=>action("history",id)}/>)}
      </View>
    </If>
  </View>;
}
