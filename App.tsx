import { cleanup, computed, mount, Scroll, signal, Text, View, windowSize } from "nsh";
import { Window } from "nsh/desktop";
import { Input } from "nsh/base";
import { Desk, PerformanceChart, Workspace } from "enhance-native";
import { amount, overview, performance, connection, instant, flowLabel, type Health, type Overview } from "./ui/model";

import { Action, Field, Row } from "./ui/controls";
import { DecisionPage, MemoryPage } from "./ui/journal";
import { Market } from "./ui/market";
import { Assistant } from "./ui/assistant";
import { Strategy } from "./ui/strategy";
import { Behavior } from "./ui/behavior";
import { Calendar, type Timeline } from "./ui/calendar";
import { Risk } from "./ui/risk";
import { Guardrails } from "./ui/exposure";
import { desktopUpdates, system, Updates } from "./ui/updates";
import { Options } from "./ui/options";

function Flows(p:{data:Overview}) {
  const offset=signal(0);
  const rows=computed(()=>p.data.flows.slice().sort((a,b)=>b.at-a.at));
  const first=()=>offset()<rows().length?offset():0;
  const visible=()=>rows().slice(first(),first()+50);
  return <View class="rounded-xl bg-white p-5">
    <Text class="font-semibold text-[#102f3c] mb-3">区间明细</Text>
    <If when={rows().length>0} else={<Text>{p.data.report ? "所选区间无记录" : "无法确认区间流水"}</Text>}>
      <View class="flex-row items-center gap-2">
        <Text class="text-sm text-[#637885]">{(first()+1)+" – "+Math.min(first()+50,rows().length)+" / "+rows().length+" · 最新在前"}</Text>
        <If when={first()>0}><Action label="上一页" run={()=>offset.set(first()-50)}/></If>
        <If when={first()+50<rows().length}><Action label="下一页" run={()=>offset.set(first()+50)}/></If>
      </View>
      {visible().map(f=><Row label={new Date(f.at*1000).toISOString().slice(0,10)+"  ·  "+flowLabel(f.movement)} value={amount(f.amount,true)}/>)}
    </If>
  </View>;
}

function App() {
  const page = signal("今日简报");
  const updates = desktopUpdates(() => page.set("连接与备份"));
  const question = signal("");
  const answer = signal("");
  let noteDraft="";
  let decisionDraft="";
  const ticker = signal(".NDX.US");
  const session = new Workspace();
  let lastStatus = session.status();
  const health = signal<Health>(JSON.parse(lastStatus));
  const local = signal(false);
  const data = signal(overview());
  const events = signal<Timeline>(JSON.parse(session.timeline(false,"")));
  const updateCalendar = () => {
    const value = JSON.parse(session.timeline(local(),""));
    if(value) events.set(value);
  };
  // Avoid re-parsing large chart payloads when alternating between presets.
  const recent = new Map<string,Overview>();
  const read = (from = -1, to = -1): Overview | null => {
    const key=from+"/"+to;
    const hit=recent.get(key);
    if(hit)return hit;
    const value:Overview|null = local() ? JSON.parse(session.overview(from,to)) : overview(from,to);
    if(value && value.flows.length<=1000 && value.snapshot.positions.length<=500){
      if(recent.size>=4)recent.delete(recent.keys().next().value??"");
      recent.set(key,value);
    }
    return value;
  };
  const source = (account: boolean) => {
    if (account && !health().count) return;
    recent.clear();
    local.set(account);
    noteDraft="";decisionDraft="";
    search.set("");byValue.set(false);
    question.set(""); answer.set(""); ticker.set(".NDX.US");
    const updated = read();
    if (!updated) {
      local.set(false);
      data.set(overview());
      return;
    }
    data.set(updated);
    updateCalendar();
    custom.set(false);
    presetChoice.set(-1);
    page.set("今日简报");
  };
  const ask = () => {
    const message = question().trim();
    if (!message) return;
    const text = message.toUpperCase();
    const route = JSON.parse(Desk.route(text));
    let response = route.reply;
    if (route.page === "市场与自选") {
      const universe = [".VIX.US",".NDX.US",".SPX.US",...snap().positions.map(p=>p.symbol),...(local()?health().watchlist:[])];
      const name = universe.find(s=>text.includes(s) || text.includes(s.replace(/^\./,"").split(".")[0]));
      if (name) {
        ticker.set(name);
        const quote=local()?health().marks.find(v=>v.symbol===name):undefined;
        const stats=JSON.parse(session.technical(local(),name))?.stats;
        response=quote?.price ? name+" 最新观测 "+quote.price+" · "+instant(quote.asOf) :
          stats ? name+" "+stats.day+(local()?" 收盘 ":" 演示收盘 ")+stats.close.toFixed(2) : name+" 暂无可用行情。";
      }
    }
    if (route.page === "今日简报" && report()) response =
      "资产变化 " + amount(report()?.change,true) + "，扣除净入金后的投资收益 " + amount(report()?.investment,true) +
      "，未解释差额 " + amount(report()?.residual,true) + " " + snap().currency + "。";
    if (route.page==="风险中心") {
      const hhi=data().concentration.hhi;
      const then=data().initial.hhi;
      response=hhi==null||then==null ? "当前估值覆盖不足，请先检查缺失的行情。" :
        "区间持仓集中度 HHI 从 "+then.toFixed(3)+" 变为 "+hhi.toFixed(3)+"。"+
        (data().drawdown!=null?"净值最大回撤 "+(100*Number(data().drawdown)).toFixed(2)+"%。":"完整回撤数据暂缺。");
    }
    if (route.page==="风险日历"){
      updateCalendar();
      response="已同步 "+events().events.length+" 项近期事件，其中 "+events().events.filter(e=>e.due).length+" 项需要检查。";
    }
    if (route.page !== "deny") page.set(route.page);
    answer.set(response);
    question.set("");
  };
  const sidebar = signal(windowSize().width >= 1120);
  const restore = signal("");
  const compact = signal(false);
  const custom = signal(false);
  const startDay=signal("");
  const endDay=signal("");
  const dateWarning=signal("");
  const presetChoice=signal(-1);
  const chooseDates=()=>{
    const range=JSON.parse(session.indices(local(),startDay(),endDay()));
    dateWarning.set(range?"":"日期范围无效或可用快照少于两份。");
    if(range)setRange(range[0],range[1]);
  };
  let selected = false;
  let polls = 0;
  const poll = setInterval(() => {
    const raw = session.poll();
    if(!raw) return;
    const updateEvents = ++polls % 10 === 0;
    if(raw===lastStatus && (selected || !health().count)){
      if(updateEvents) updateCalendar();
      return;
    }
    lastStatus = raw;
    const next: Health = JSON.parse(raw);
    const changed = next.revision !== health().revision;
    const switched = next.workspace !== health().workspace;
    if(changed||switched) recent.clear();
    health.set(next);
    if(switched && local()) {source(next.count>0);selected=next.count>0;return;}
    if(changed || updateEvents) updateCalendar();
    if (next.count && !selected) {
      selected = true;
      source(true);
    } else if (changed && local()) {
      const updated = read(custom() ? data().start : presetChoice(), custom() ? data().end : -1);
      if (updated) data.set(updated);
      else if(next.count){presetChoice.set(-1);custom.set(false);data.set(read()??data());}
      else source(false);
    }
  }, 1200);
  cleanup(() => { clearInterval(poll); session.dispose(); });
  const a = () => data().start;
  const b = () => data().end;
  const setRange = (from: number, to: number) => {
    if (from >= 0 && from < to && to < data().count) {
      data.set(read(from, to) ?? data());
      startDay.set(dates()[0]);endDay.set(dates()[1]);dateWarning.set("");
    }
  };
  const preset = (from: number) => {
    custom.set(false);
    presetChoice.set(from);
    data.set(read(from) ?? data());
  };
  const openFrame = (index:number) => {
    if (index == null) return;
    const previous = read(Math.max(0,index-20),index);
    if (previous) {data.set(previous);startDay.set(previous.dates[0]);endDay.set(previous.dates[1]);custom.set(true);page.set("今日简报");}
  };
  const transfer=(text:string,decision:boolean,index:number)=>{
    if(!local()||!text)return;
    openFrame(index);
    if(decision)decisionDraft=text;else noteDraft=text;
    page.set(decision?"决策复盘":"投资记忆");
  };
  const takeDraft=(decision:boolean)=>{
    const text=decision?decisionDraft:noteDraft;
    if(decision)decisionDraft="";else noteDraft="";
    return text;
  };
  const snap = () => data().snapshot;
  const report = () => data().report;
  const curve = () => data().curves;
  const search = signal("");
  const byValue = signal(false);
  const holdings = computed(()=>{
    const query=search().toUpperCase().trim();
    const entries=snap().positions.filter(p=>p.symbol.toUpperCase().includes(query));
    if(byValue())entries.sort((a,b)=>(b.value==null?-1:Math.abs(b.value))-(a.value==null?-1:Math.abs(a.value)));
    return entries;
  });
  const dates = () => data().dates;

  return <View class="flex-1 bg-[#f3f6f7]">
    <View class="flex-row items-center justify-between bg-[#102f3c] px-6 py-4">
      <View class="flex-row items-center gap-3">
        <View class="bg-[#64dfc1] rounded-lg px-2 py-1"><Text class="font-bold text-[#102f3c]">LE</Text></View>
        <Text class="font-semibold text-white text-lg">Longbridge Enhance</Text>
      </View>
      <If when={!!updates.state().release}>
        <Action label={"更新  v"+updates.state().release?.version} active run={()=>page.set("连接与备份")}/>
      </If>
      <If when={local()}>
        <Action label={connection(health().state)} active run={()=>page.set("连接与备份")}/>
        <Action label={health().codex?.signed_in?"模型与报告":"本地分析"} active run={()=>page.set("AI 报告")}/>
      </If>
      <Text class="text-sm text-[#abead9]">{local() ? (health().state === "connected" ? "只读   /   账户快照" : "离线   /   缓存快照") : "仅本机   /   演示数据"}</Text>
    </View>
    <View class="flex-1 flex-row">
      <View class="w-44 bg-white gap-2 px-3 py-6">
        <Text class="text-xs text-[#748990] px-3 mb-2">工作区</Text>
        <Scroll class="flex-1"><View class="gap-1">
        {["今日简报","账户资产","我的持仓","资金流水","期权组合","风险中心","风险日历","市场与自选","策略实验室","投资记忆","决策复盘","行为与对账","AI 报告","连接与备份"].map(label =>
          <Action label={label} active={page() === label} run={() => page.set(label)} />)}
        </View></Scroll>
        <If when={health().count > 0}>
          <Action label={local() ? "查看演示" : "查看账户"} run={() => source(!local())}/>
        </If>
        <Action label={sidebar() ? "收起概览" : "展开概览"} run={() => sidebar.update(x=>!x)} />
      </View>
      <View class="flex-1">
      <Scroll class="flex-1">
        <View class={compact()?"px-4 py-3 gap-2":"px-6 py-5 gap-4"}>
          <View class="flex-row items-center justify-between">
            <Text class="text-2xl font-semibold text-[#102f3c]">{page()}</Text>
            <Text class="text-xs text-[#566d7b]">{dates()[0] + "   —   " + dates()[1]}</Text>
          </View>
          <If when={page() !== "行为与对账" && page() !== "风险日历" && page() !== "连接与备份" && page() !== "市场与自选" && page() !== "期权组合" && page() !== "策略实验室" && page() !== "AI 报告"}>
          <View class="flex-row items-center gap-1">
            <Action label="上次查看" run={() => preset(-1)} active={!custom() && a() === data().visit}/>
            <If when={data().close != null}><Action label="上日收盘" run={() => preset(-2)} active={!custom() && a() === data().close}/></If>
            <Action label="全部记录" run={() => preset(0)} active={!custom() && a() === 0}/>
            <Action label="自定义" run={() => {custom.set(true);startDay.set(dates()[0]);endDay.set(dates()[1]);dateWarning.set("");}} active={custom()}/>
          </View>
          <If when={custom()}>
            <View class="gap-1 rounded-lg bg-white p-3">
            <View class="flex-row gap-2 items-end">
              <Field label="起始日 UTC" value={startDay()} edit={v=>startDay.set(v)}/>
              <Field label="截止日 UTC" value={endDay()} edit={v=>endDay.set(v)}/>
              <Action label="应用日期" run={chooseDates} active/>
            </View>
            <Text class="text-xs text-[#637885]">{dateWarning()||instant(data().initial.at)+" → "+instant(snap().at)}</Text>
            <View class="flex-row items-center gap-1 bg-white p-2 rounded-lg">
              <Action label="前移起点" run={() => setRange(a()-1,b())}/>
              <Action label="后移起点" run={() => setRange(a()+1,b())}/>
              <Action label="前移终点" run={() => setRange(a(),b()-1)}/>
              <Action label="后移终点" run={() => setRange(a(),b()+1)}/>
            </View>
            </View>
          </If>
          </If>
          <If when={page() === "行为与对账"}><Behavior real={local()} session={session} revision={health().revision}/></If>
          <If when={page() === "风险日历"}>
            <Calendar session={session} real={local()} timeline={events()} update={v=>events.set(v)}/>
          </If>
          <If when={page() === "AI 报告"}>
            <Assistant transfer={transfer} openFrame={openFrame} session={session} real={local()} health={health()}/>
          </If>
          <If when={page() === "连接与备份"}>
            <Updates updates={updates} busy={health().analysis.busy}/>
            <If when={health().state === "locked"}>
              <View class="rounded-xl bg-[#fff3dd] p-4 gap-2">
                <Text class="font-semibold text-[#98601f]">加密账户库未能打开</Text>
                <Text class="text-sm text-[#42576a]">{system.help+" 确认数据目录可访问后重新启动。请保留原数据库及密钥，当前可使用演示模式。"}</Text>
              </View>
            </If>
            <View class="rounded-xl bg-white p-5 gap-1">
              <Text class="text-lg text-[#102f3c] font-semibold">本机连接</Text>
              <Row label="Longbridge CLI" value={connection(health().state)}/>
              <Row label="最后同步" value={instant(health().asOf)}/>
              <Row label="已存快照 / 流水缺口" value={health().count+" / "+health().gaps}/>
              <Row label="当前视图市值覆盖" value={data().concentration.marked+" / "+data().concentration.total}/>
              <Row label="当前视图历史表现" value={data().twr==null?"缺少完整流水或区间过短":"可计算"}/>
              <Row label="行情订阅" value={health().streaming ? "推送中" : "无实时推送"}/>
              <Row label="期权报价" value={health().options ? "可用" : "未取得完整报价"}/>
              <Row label="Codex" value={!health().codex ? "检查中" : !health().codex?.installed ? "未检测到服务" : health().codex?.signed_in ? "已登录" : "未登录"}/>
              <Row label="最高窗口用量" value={health().codex?.used == null ? "未知 · 停用自动调用" : health().codex?.used + "%"}/>
              <Row label="窗口恢复时间" value={instant(health().codex?.reset ?? null)}/>
              <Row label="可用模型" value={String(health().codex?.models.length ?? 0)}/>
              <View class="flex-row">
                <Action label="立即刷新账户" active run={()=>session.refresh()}/>
                <Action label={compact()?"恢复标准间距":"紧凑间距"} run={()=>compact.update(v=>!v)}/>
              </View>
            </View>
            <View class="rounded-xl bg-white p-5 gap-3">
              <Text class="text-lg text-[#102f3c] font-semibold">加密备份</Text>
              <Text class="text-sm text-[#42576a]">{system.name+" 的备份保存在"+system.folder+"下的 LongbridgeEnhance 文件夹。恢复需要原"+system.keys+"中的密钥。仅备份账户工作区。"}</Text>
              <Action label="创建加密备份" active run={()=>session.backup()}/>
              <If when={health().backup != null}><Text>{health().backup ? "备份已写入" : "备份失败"}</Text></If>
              <If when={health().recovery==="queued"} else={<View class="gap-2">
                <If when={health().recovery==="restored"}><Text>已恢复。恢复前的数据库已备份，自动简报已关闭。</Text></If>
                <If when={health().recovery==="error"}><Text>恢复失败，原工作区保留。</Text></If>
                {health().copies.map(id=><Action label={"选择备份  "+instant(Number(id)/1000)} active={restore()===id} run={()=>restore.set(id)}/>)}
                <If when={!!restore()}>
                  <Text class="text-sm text-[#98601f]">下次启动将恢复所有工作区，恢复前保留一份当前数据库的加密副本。需要原系统凭据。</Text>
                  <View class="flex-row">
                    <Action label="确认下次启动恢复" active run={()=>{session.recover(restore());restore.set("");}}/>
                    <Action label="返回" run={()=>restore.set("")}/>
                  </View>
                </If>
              </View>}>
                <Text>已安排在下次启动恢复，重启前可撤销。</Text>
                <Action label="撤销恢复" run={()=>session.recover("")}/>
              </If>
            </View>
          </If>
          <If when={page() === "市场与自选"}>
            <Market session={session} real={local()} data={data()} health={health()} selected={ticker()} choose={v=>ticker.set(v)}/>
          </If>
          <If when={page() === "今日简报"}>
            <If when={!report()}>
              <Text class="text-sm text-[#98601f]">{a() === b() ? "等待第二份快照，当前仅展示账户余额。" : "流水不完整，无法区分本金与投资收益。"}</Text>
            </If>
            <View class="bg-white p-5 rounded-xl gap-3">
              <View class="flex-row justify-between">
                <View class="gap-1">
                  <Text class="text-sm text-[#637885]">资产变化 · {snap().currency}</Text>
                  <Text class="text-3xl font-semibold text-[#102f3c]">{amount(a()===b() ? null : data().change,true)}</Text>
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
            <Guardrails real={local()} session={session} data={data()} open={()=>page.set("风险中心")}/>
            <View class="bg-white rounded-xl p-5">
              <Text class="font-semibold text-[#102f3c] mb-2">风险变化</Text>
              <Row label="期权合约种类" value={data().initial.options+"  →  "+data().options}/>
              <Row label="持仓集中度 · HHI" value={(data().initial.hhi?.toFixed(3)??"未知")+"  →  "+(data().concentration.hhi?.toFixed(3)??"未知")}/>
              <Row label="区间最大回撤" value={data().drawdown==null?"暂无数据":(100*Number(data().drawdown)).toFixed(2)+"%"}/>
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
          <If when={page() === "账户资产"}>
            <View class="bg-white p-5 gap-1 rounded-xl">
              <Text class="font-semibold text-[#102f3c]">账户余额 · {snap().currency}</Text>
              <Row label="期初 / 期末净资产" value={amount(data().initial.net)+"  →  "+amount(snap().net)}/>
              <Row label="期初 / 期末现金" value={amount(data().initial.cash)+"  →  "+amount(snap().cash)}/>
              <Row label="购买力" value={amount(snap().buying_power)}/>
              <Row label="初始保证金" value={amount(data().tape?.financing?.initial)}/>
              <Row label="维持保证金" value={amount(data().tape?.financing?.maintenance)}/>
              <Row label="追缴保证金" value={amount(data().tape?.financing?.call)}/>
              <Row label="剩余融资额度" value={amount(data().tape?.financing?.remaining)}/>
              <Text class="text-xs text-[#637885]">账户快照 {instant(snap().at)} · 余额与保证金采用账户接口的报告币种。</Text>
            </View>
          </If>
          <If when={page() === "我的持仓"}>
            <View class="rounded-xl bg-white p-4 flex-row items-center gap-3">
              <Field label="搜索持仓代码" value={search()} edit={v=>search.set(v)}/>
              <Action label="按市值绝对值排序" active={byValue()} run={()=>byValue.update(v=>!v)}/>
              <Text class="text-sm text-[#637885]">{holdings().length+" / "+snap().positions.length}</Text>
            </View>
            <If when={!holdings().length}><Text>没有匹配的持仓</Text></If>
            {holdings().map(p => <View class="rounded-xl bg-white p-5">
              <Text class="text-lg text-[#102f3c] font-semibold">{p.symbol}</Text>
              <Row label="持有数量" value={p.units}/>
              <Row label="市值" value={amount(p.value)}/>
              <Row label={p.conversion?"总成本 · 按快照汇率折算":"总成本"} value={amount(p.basis)}/>
              <If when={p.conversion}>{c=><Row label={c().native+" → "+snap().currency} value={(c().rate_nano/1e9).toFixed(6)}/>}</If>
              <Row label="浮动盈亏" value={amount(p.basis == null || p.value == null ? null : p.value - p.basis,true)}/>
            </View>)}
          </If>
          <If when={page() === "投资记忆"}><MemoryPage draft={takeDraft(false)} data={data()} session={session} real={local()} openFrame={openFrame}/></If>
          <If when={page() === "决策复盘"}><DecisionPage draft={takeDraft(true)} data={data()} session={session} real={local()} openFrame={openFrame}/></If>
          <If when={page() === "策略实验室"}><Strategy data={data()} real={local()} session={session}/></If>
          <If when={page() === "风险中心"}><Risk data={data()} session={session} real={local()}/></If>
          <If when={page() === "期权组合"}>
            <Options session={session} snapshot={snap()} tape={data().tape} date={dates()[1]} connected={local()}/>
          </If>
          <If when={page() === "资金流水"}>
            <Flows data={data()}/>
          </If>
        </View>
      </Scroll>
      <View class="mx-6 my-3 bg-white p-3 rounded-xl gap-2">
        <If when={!!answer()}>
          <Text class="text-sm text-[#17374a]">{answer()}</Text>
        </If>
        <View class="flex-row gap-2 items-center">
          <Text class="text-xs font-semibold text-[#007969]">本地</Text>
          <Input accessibilityLabel="本地查询" class="flex-1 h-10 text-sm text-[#102f3c] px-2"
            value={question()} onChange={({value})=>question.set(value)} onSubmit={ask}
            placeholder="上次查看后有什么变化？或输入「查看 VIX 走势」"/>
          <Action label="查询" active run={ask}/>
        </View>
      </View>
      </View>
      <If when={sidebar()}>
        <View class="w-64 bg-white px-5 py-6 gap-3">
          <Text class="text-sm text-[#637885]">资产净值 · {snap().currency}</Text>
          <Text class="text-2xl font-semibold text-[#102f3c]">{amount(snap().net)}</Text>
          <View>
            <Row label="现金" value={amount(snap().cash)}/>
            <Row label="购买力" value={amount(snap().buying_power)}/>
            <If when={local()}><Row label="维持保证金" value={amount(data().tape?.financing?.maintenance)}/></If>
            <Row label="最大单项占比" value={data().largest == null ? "暂无数据" : ((data().largest ?? 0)*100).toFixed(1)+"%"}/>
          </View>
          <View class="mt-3 rounded-xl p-4 bg-[#edf7f4] gap-2">
            <Text class="font-semibold text-[#006356]">数据来源</Text>
            <Text class="text-sm text-[#42576a]">{local() ? "Longbridge · " + instant(health().asOf) : "合成持仓及基准，仅供体验。"}</Text>
          </View>
          <Action label="接下来 14 天" run={()=>{updateCalendar();page.set("风险日历");}}/>
          <Scroll class="flex-1"><View class="gap-3">
            {events().events.slice(0,4).map(e=><View class="gap-1">
              <Text class="text-xs text-[#637885]">{e.day.slice(5)+"   "+e.subject}</Text>
              <Text class={e.due?"text-sm font-semibold text-[#98601f]":"text-sm text-[#42576a]"}>{e.title}</Text>
            </View>)}
            <If when={local() && events().synced<events().total}><Text class="text-xs text-[#98601f]">日历来源不完整</Text></If>
          </View></Scroll>
        </View>
      </If>
    </View>
  </View>;
}

mount(() => <Window id="main">{App}</Window>);
