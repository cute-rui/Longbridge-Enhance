import { signal, Text, View } from "nsh";
import type { Workspace } from "enhance-native";
import type { Overview } from "./model";
import { instant } from "./model";
import { Action, Field, Row } from "./controls";

const topics: Record<string,string> = {
  Preference:"投资偏好", Thesis:"持有逻辑", Risk:"风险偏好", History:"决策背景"
};
type Memory = {
  id:number; topic:string; symbol:string; confirmed:boolean; expired:boolean;
  review:string; allow_cloud:boolean; versions:{written:number;text:string}[];
};
type Decision = {
  symbol:string; frame:number; action:string; price:number; rationale:string;
  invalidation:string; market:string; executed:string; assistant:string; horizon:string;
};
type Review = {sessions:number; through:string; gain:number; drawdown:number; relative:number|null};
type Data = {
  journal: {memories:Record<string,Memory>; decisions:Record<string,Decision>; revision:number};
  reviews:Record<string,Review[]>; indices:Record<string,number>;
};
type Props = {
  draft?:string;session:Workspace; real:boolean; data:Overview; openFrame:(index:number)=>void;
};
const empty:Data={journal:{memories:{},decisions:{},revision:0},reviews:{},indices:{}};

function notebook(props:Props){
  const read=(cmd?:object):Data|null => JSON.parse(props.session.journal(props.real,cmd ? JSON.stringify(cmd) : ""));
  const result=signal<Data>(read() ?? empty);
  const error=signal("");
  const save=(command:object)=>{
    const next=read(command);
    if(!next){
      error.set("无法保存。请检查日期、必填项和当前工作区。");
      return false;
    }
    result.set(next);
    error.set("");
    return true;
  };
  return {result,save,error};
}

export function MemoryPage(props:Props){
  const {result,save,error}=notebook(props);
  const topic=signal("Thesis");
  const symbol=signal(props.data.snapshot.positions[0]?.symbol ?? "");
  const text=signal(props.draft??"");
  const editing=signal(0);
  const revisions=signal(0);
  const date=()=>new Date((props.data.snapshot.at+30*86400)*1000).toISOString().slice(0,10);
  const review=signal(date());
  const current=(note:Memory)=>note.versions[note.versions.length-1].text;
  const reset=()=>{text.set("");editing.set(0);review.set(date());};
  const submit=()=>{
    const common={text:text().trim(),review:review()};
    if(save(editing()?{op:"Revise",id:editing(),...common}:{op:"Propose",topic:topic(),symbol:symbol().trim(),...common}))reset();
  };
  return <View class="gap-4">
    <View class="rounded-xl bg-white p-5 gap-3">
      <Text class="text-lg font-semibold text-[#102f3c]">{editing() ? "修订记忆" : "新建记忆草稿"}</Text>
      <If when={!editing()} else={<Text>{symbol()} · {topics[topic()]}</Text>}>
        <View class="flex-row">
          {Object.keys(topics).map(t=><Action label={topics[t]} active={topic()===t} run={()=>topic.set(t)}/>)}
        </View>
        <Field label="关联标的" value={symbol()} edit={v=>symbol.set(v)}/>
      </If>
      <Field label="记忆内容" multiline value={text()} edit={v=>text.set(v)}/>
      <Field label="复查日期 YYYY-MM-DD" value={review()} edit={v=>review.set(v)}/>
      <View class="flex-row gap-3">
        <Action label="保存为待确认" active run={submit}/>
        <If when={editing()!==0}><Action label="取消修改" run={reset}/></If>
      </View>
      <Text class="text-xs text-[#637885]">{props.real ? "确认后保存在本机。允许模型引用需另行开启，修改后需重新确认。" : "演示空间中的草稿只保留到本次关闭应用。"}</Text>
      <If when={!!error()}><Text>{error()}</Text></If>
    </View>
    {Object.values(result().journal.memories).reverse().map(m=><View class="rounded-xl bg-white p-5 gap-2">
      <Row label={topics[m.topic]+" · "+m.symbol} value={m.expired?"已过期":m.confirmed?"已确认":"待确认"}/>
      <Text class="text-[#17374a]">{current(m)}</Text>
      <Row label={"第 "+m.versions.length+" 版"} value={"复查于 "+m.review}/>
      <View class="flex-row flex-wrap gap-1">
        <If when={!m.confirmed&&!m.expired}>
          <Action label="确认记忆" active run={()=>save({op:"Confirm",id:m.id})}/>
        </If>
        <If when={m.confirmed&&!m.expired}>
          <Action label={m.allow_cloud?"撤回引用许可":"允许模型引用类别"} run={()=>save({op:"Share",id:m.id,enabled:!m.allow_cloud})}/>
        </If>
        <Action label="修订" run={()=>{editing.set(m.id);text.set(current(m));symbol.set(m.symbol);topic.set(m.topic);review.set(m.review);}}/>
        <Action label="版本记录" run={()=>revisions.set(revisions()===m.id?0:m.id)}/>
        <If when={!m.expired}><Action label="标为过期" run={()=>save({op:"Expire",id:m.id})}/></If>
        <Action label="删除记忆" run={()=>{if(save({op:"Delete",id:m.id})&&editing()===m.id)reset();}}/>
      </View>
      <If when={revisions()===m.id}>
        {m.versions.map(v=><View class="gap-1 p-2"><Text class="text-xs text-[#657a87]">{instant(v.written)}</Text><Text>{v.text}</Text></View>)}
      </If>
    </View>)}
  </View>;
}

export function DecisionPage(props:Props){
  const {result,save,error}=notebook(props);
  const symbol=signal(props.data.snapshot.positions[0]?.symbol ?? "");
  const action=signal("观察");
  const price=signal("");
  const reason=signal("");
  const invalid=signal("");
  const market=signal("");
  const horizon=signal("");
  const assistant=signal(props.draft??"");
  const executed=signal("");
  const windows=signal("1,5,20,60");
  const update=signal("");
  const edit=signal("");
  const record=()=>{
    if(save({op:"Log",entry:{
      frame:props.data.snapshot.at,symbol:symbol().trim(),action:action(),price:Number(price()),
      benchmark:props.data.snapshot.benchmark,rationale:reason(),invalidation:invalid(),
      market:market(),horizon:horizon(),assistant:assistant(),executed:executed(),
      windows:windows().split(/[,， ]+/).filter(Boolean).map(Number)
    }})){reason.set("");invalid.set("");executed.set("");}
  };
  const pct=(v:number|null)=>v==null?"暂无":(v*100).toFixed(2)+"%";
  return <View class="gap-4">
    <View class="rounded-xl bg-white p-5 gap-3">
      <Text class="font-semibold text-lg text-[#102f3c]">记录判断</Text>
      <Text class="text-xs text-[#637885]">{instant(props.data.snapshot.at)} · {props.real?"本机快照":"演示快照，关闭后清空日志"}</Text>
      <View class="flex-row gap-3">
        <Field label="证券代码" value={symbol()} edit={v=>symbol.set(v)}/>
        <Field label="操作" value={action()} edit={v=>action.set(v)}/>
        <Field label="当时价格" value={price()} edit={v=>price.set(v)}/>
      </View>
      <Field label="判断依据" value={reason()} edit={v=>reason.set(v)}/>
      <Field label="失效条件" value={invalid()} edit={v=>invalid.set(v)}/>
      <View class="flex-row gap-3">
        <Field label="市场环境" value={market()} edit={v=>market.set(v)}/>
        <Field label="预期持有周期" value={horizon()} edit={v=>horizon.set(v)}/>
      </View>
      <Field label="当时的 AI 判断或策略信号" value={assistant()} edit={v=>assistant.set(v)}/>
      <Field label="实际执行" value={executed()} edit={v=>executed.set(v)}/>
      <Field label="复盘交易日，逗号分隔" value={windows()} edit={v=>windows.set(v)}/>
      <Action label="保存决策" active run={record}/>
      <If when={!!error()}><Text>{error()}</Text></If>
    </View>
    {Object.entries(result().journal.decisions).reverse().map(([id,d])=><View class="rounded-xl bg-white gap-2 p-5">
      <Text class="text-lg text-[#102f3c] font-semibold">{d.symbol} · {d.action} · {d.price}</Text>
      <Text class="text-xs text-[#637885]">{instant(d.frame)}</Text>
      <Text>依据　{d.rationale}</Text>
      <Text>失效　{d.invalidation}</Text>
      <Text>环境　{d.market||"未记录"}　周期　{d.horizon||"未记录"}</Text>
      <Text>信号　{d.assistant||"未记录"}</Text>
      <Text>执行　{d.executed||"未记录"}</Text>
      <If when={!!result().reviews[id]?.length} else={<Text class="text-sm text-[#98601f]">完整交易日样本不足，暂不评价。</Text>}>
        {(result().reviews[id]??[]).map(r=><View>
          <Row label={r.sessions+" 日 · "+r.through} value={pct(r.gain)}/>
          <Row label="最大回撤 / 相对 NDX" value={pct(r.drawdown)+"  /  "+pct(r.relative)}/>
        </View>)}
      </If>
      <View class="flex-row">
        <Action label="回到当时快照" active run={()=>props.openFrame(result().indices[id])}/>
        <Action label="补记执行" run={()=>{edit.set(id);update.set(d.executed);}}/>
        <Action label="删除决策" run={()=>save({op:"ForgetDecision",id:Number(id)})}/>
      </View>
      <If when={edit()===id}>
        <Field label="最新执行记录" value={update()} edit={v=>update.set(v)}/>
        <Action label="更新执行结果" run={()=>{if(save({op:"Result",id:Number(id),executed:update()}))edit.set("");}}/>
      </If>
    </View>)}
  </View>;
}
