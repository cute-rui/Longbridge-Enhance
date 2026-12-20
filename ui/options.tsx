import { signal, Text, View } from "nsh";
import { Desk, PayoffChart, type Workspace } from "enhance-native";
import { Action, Field, Row } from "./controls";
import { instant, type Holding, type Overview, type Greeks } from "./model";

type Leg = {
  key: number; symbol: string; right: string; expiry: string; contracts: string;
  strike: string; paid: string; multiplier: string; shares: string; cash: string; american: boolean;
};
type Expiry = {
  date: string; days: number; premium: number; best: number | null; worst: number | null;
  spot_result: number; breakevens: number[]; curve: number[][];
  unreserved_cash: number; uncovered_shares: number;
  assignments: { symbol: string; cash: number; shares: number; early: boolean; urgent: boolean }[];
};
type Analysis = { shape: string; conditional: boolean; expiries: Expiry[]; net: Greeks | null; surface:number[][]|null };

const numeric = (v: string) => v.trim() && Number.isFinite(Number(v)) ? Number(v) : null;
const fixed = (n: number) => n.toFixed(2);

export function Options(props: {session:Workspace;snapshot: Overview["snapshot"]; date: string; connected: boolean;tape?:Overview["tape"]}) {
  let next = 0;
  const synthetic = !props.connected;
  const tape = props.tape;
  const fixedAt=props.snapshot.at;
  const fixedDate=props.date;
  const terms=tape?.contracts??{};
  const leg = (p?: Holding): Leg => {
    const c = p ? terms[p.symbol] : undefined;
    return {
      key: next++, symbol: p?.symbol ?? "", right: c?.right??"Call", expiry: c?.expiry??"", contracts: p?.units ?? "1",
      strike: String(c?.strike??""), paid: String(c?.paid??""), multiplier: String(c?.multiplier??""),
      shares: "", cash: synthetic?"0":"", american:c?.american??true
    };
  };
  const initial = props.snapshot.positions.filter(p => p.kind === "Option").map(p => leg(p));
  const candidates = [...new Set(Object.values(terms).map(c=>c.underlying).filter((s):s is string=>!!s))];
  const root = candidates[0]??"";
  const choose = (s:string) => initial.filter(row=>!s||terms[row.symbol]?.underlying===s);
  const spot = (s:string)=>String(Object.values(terms).find(c=>c.underlying===s)?.spot??"");
  const greek = (r:Leg) => {
    const c=terms[r.symbol];
    return c && c.underlying===underlying() && c.expiry===r.expiry && c.right===r.right &&
      c.strike===Number(r.strike) && c.multiplier===Number(r.multiplier) && c.size===Number(r.shares) &&
      c.spot===Number(price()) && Number(r.cash)===0 ? c.greeks : null;
  };
  if (synthetic && initial[0]) Object.assign(initial[0], {
    expiry: "2025-02-07", strike: "45", paid: "1.25", multiplier: "100", shares: "100"
  });
  const legs = signal(initial.length ? choose(root) : [leg()]);
  const underlying = signal(synthetic ? "DEMO.US" : root);
  const price = signal(synthetic ? "44.60" : spot(root));
  const held = signal("0");
  const cost = signal("0");
  const reserve = signal("0");
  const dividend = signal("");
  const analysis = signal<Analysis | null>(null);
  const error = signal("");
  const edit = (id: number, patch: Partial<Leg>) => {
    legs.update(old=>old.map(row=>row.key === id ? {...row,...patch} : row));
    analysis.set(null);
    error.set("");
  };
  const compute = (confirmed: boolean) => {
    const book={
      underlying: underlying(), as_of: fixedDate, price: numeric(price()), held: numeric(held()),
      stock_cost: numeric(cost()), reserved_cash: numeric(reserve()), ex_dividend: dividend() || null, confirmed,
      legs: legs().map(row=>({
        symbol: row.symbol, right: row.right, expiry: row.expiry, contracts: numeric(row.contracts),
        strike: numeric(row.strike), paid: numeric(row.paid), multiplier: numeric(row.multiplier),
        shares: numeric(row.shares), cash: numeric(row.cash), american: row.american, greeks:greek(row)
      }))
    };
    const result = JSON.parse(Desk.payoff(JSON.stringify(book)));
    if(result.Ok && !synthetic) props.session.analysis("scenario",JSON.stringify({at:fixedAt,book}));
    error.set(result.Err ?? "");
    analysis.set(result.Ok ?? null);
  };
  const change = (set:(s:string)=>void, v:string) => {
    set(v); analysis.set(null); error.set("");
  };
  if (synthetic) compute(false);
  return <View class="gap-4">
    <View class="rounded-xl p-5 bg-white gap-3">
      <Text class="font-semibold text-[#102f3c]">到期情景 · {fixedDate}</Text>
      <If when={!synthetic}>
        <Text class="text-sm text-[#637885]">当前页固定打开时的快照 · {instant(fixedAt)}。重新进入可加载新数据。</Text>
        <Text class="text-xs text-[#637885]">{tape?.probe ? tape.probe+" 探测   到期日 "+(tape.expiries?"可用":"缺失")+"   期权链 "+(tape.chain?"可用":"缺失"):"未取得到期日和期权链信息"}</Text>
        <View class="flex-row flex-wrap">
          {candidates.map(name=><Action label={name} active={underlying()===name} run={()=>{
            underlying.set(name);legs.set(choose(name));price.set(spot(name));
            held.set("0");cost.set("0");reserve.set("0");dividend.set("");analysis.set(null);error.set("");
          }}/>)}
          <Action label="全部合约" run={()=>{legs.set(initial);underlying.set("");price.set("");analysis.set(null);}}/>
        </View>
        <Text class="text-sm text-[#98601f]">按标的列出候选合约。请核实交割股数和现金，合约规模不能直接代替调整后的交割条款。行权方式未知时默认提示美式风险。</Text>
      </If>
      <Text class="text-sm text-[#637885]">同一标的、一种币种。请核对方向与实际交割条款。卖出张数填负值，权利金按每单位填写。</Text>
      <View class="flex-row gap-3">
        <Field label="标的" value={underlying()} edit={v=>change(underlying.set,v)}/>
        <Field label="情景价格" value={price()} edit={v=>change(price.set,v)}/>
        <Field label="除息日（可选）" value={dividend()} edit={v=>change(dividend.set,v)}/>
      </View>
      <View class="flex-row gap-3">
        <Field label="纳入正股数量" value={held()} edit={v=>change(held.set,v)}/>
        <Field label="正股单位成本" value={cost()} edit={v=>change(cost.set,v)}/>
        <Field label="已预留现金" value={reserve()} edit={v=>change(reserve.set,v)}/>
      </View>
    </View>
    <Each of={legs()} key={row=>row.key}>
      {(row,index)=><View class="rounded-xl bg-white p-5 gap-3">
        <View class="flex-row items-center gap-2">
          <Text class="font-semibold text-[#102f3c]">合约 {index()+1}</Text>
          <Action label="看涨" active={row().right==="Call"} run={()=>edit(row().key,{right:"Call"})}/>
          <Action label="看跌" active={row().right==="Put"} run={()=>edit(row().key,{right:"Put"})}/>
          <Action label={row().american ? "美式" : "欧式"} active run={()=>edit(row().key,{american:!row().american})}/>
          <If when={legs().length>1}>
            <Action label="移除" run={()=>{
              legs.update(all=>all.filter(l=>l.key!==row().key)); analysis.set(null); error.set("");
            }}/>
          </If>
        </View>
        <If when={terms[row().symbol]}>{c=><View class="gap-1">
          <Text class="text-xs text-[#637885]">报价 {instant(c().at)} · 合约规模 {String(c().size??"未知")}</Text>
          <Text class="text-sm text-[#42576a]">IV {String(c().iv??"缺失")} · 历史分位 {c().percentile==null?"样本不足":(100*Number(c().percentile)).toFixed(1)+"%"} · {c().greeks?"Greeks 已取得":"Greeks 不完整"}</Text>
        </View>}</If>
        <View class="flex-row gap-3">
          <Field label="合约代码" value={row().symbol} edit={v=>edit(row().key,{symbol:v})}/>
          <Field label="到期日 YYYY-MM-DD" value={row().expiry} edit={v=>edit(row().key,{expiry:v})}/>
        </View>
        <View class="flex-row gap-3">
          <Field label="张数" value={row().contracts} edit={v=>edit(row().key,{contracts:v})}/>
          <Field label="行权价" value={row().strike} edit={v=>edit(row().key,{strike:v})}/>
          <Field label="权利金" value={row().paid} edit={v=>edit(row().key,{paid:v})}/>
        </View>
        <View class="flex-row gap-3">
          <Field label="合约乘数" value={row().multiplier} edit={v=>edit(row().key,{multiplier:v})}/>
          <Field label="每张交割股数" value={row().shares} edit={v=>edit(row().key,{shares:v})}/>
          <Field label="每张交割现金" value={row().cash} edit={v=>edit(row().key,{cash:v})}/>
        </View>
      </View>}
    </Each>
    <View class="flex-row gap-2">
      <Action label="添加合约" run={()=>{legs.update(all=>[...all,leg()]);analysis.set(null);error.set("");}}/>
      <Action label="计算到期损益" active run={()=>compute(false)}/>
    </View>
    <If when={error()==="ConfirmGroup"}>
      <Text class="text-sm text-[#98601f]">缺少可靠组合标识。请确认以上合约及正股属于同一标的和策略。</Text>
      <Action label="确认组合并计算" active run={()=>compute(true)}/>
    </If>
    <If when={error()==="MissingTerms"}><Text>请补齐有效合约条款、价格和日期。</Text></If>
    <If when={error()==="Expired"}><Text>存在已过期合约，请选择更早的账户快照。</Text></If>
    <If when={analysis()}>{result=><View class="gap-3">
      <Text class="text-lg font-semibold text-[#102f3c]">{result().shape}</Text>
      <Text class="text-sm text-[#637885]">{result().net ? "净 Delta " + result().net?.delta : "Greeks 覆盖不足，未计算净 Delta"}</Text>
      <If when={result().net}>{g=><View class="rounded-xl bg-white p-4 gap-2">
        <Row label="Gamma / 每日 Theta" value={fixed(g().gamma)+" / "+fixed(g().theta)}/>
        <Row label="Vega / Rho" value={fixed(g().vega)+" / "+fixed(g().rho)}/>
        <Text class="text-sm font-semibold text-[#102f3c]">价格与隐含波动率冲击 · 损益估计</Text>
        <Text class="text-xs text-[#637885]">按当前敏感度局部估算，Vega 按每个波动率点。未含时间流逝。</Text>
        <View class="flex-row">
          {["价格 / IV","−4","−2","0","+2","+4"].map(label=><Text class="flex-1 text-xs text-[#637885]">{label}</Text>)}
        </View>
        {(result().surface??[]).map((line,i)=><View class="flex-row gap-1 items-center">
          <Text class="flex-1 text-xs">{(i-2)*2.5}%</Text>
          {line.map(value=><View class={value>=0?"flex-1 bg-[#dff4ed] p-2":"flex-1 bg-[#fce4e1] p-2"}>
            <Text class="text-xs">{fixed(value)}</Text>
          </View>)}
        </View>)}
      </View>}</If>
      <If when={result().conditional}><Text>各到期日独立计算，不含正股及其他日期的合约价值。预留现金不得重复使用。</Text></If>
      {result().expiries.map(e=><View class="rounded-xl bg-white p-5 gap-1">
        <Text class="font-semibold text-[#102f3c]">{e.date} · 剩余 {e.days} 天</Text>
        <PayoffChart points={JSON.stringify(e.curve)}/>
        <View class="flex-row justify-between">
          <Text class="text-xs text-[#637885]">0</Text>
          <Text class="text-xs text-[#637885]">到期标的价格</Text>
          <Text class="text-xs text-[#637885]">{fixed(e.curve[e.curve.length-1][0])}</Text>
        </View>
        <Row label="情景损益" value={fixed(e.spot_result)}/>
        <Row label="净收权利金" value={fixed(e.premium)}/>
        <Row label="盈亏平衡点" value={e.breakevens.map(fixed).join("  /  ") || "无"}/>
        <Row label="最高损益" value={e.best == null ? "无上限" : fixed(e.best)}/>
        <Row label="最低损益" value={e.worst == null ? "亏损无上限" : fixed(e.worst)}/>
        <Row label="交割股数缺口" value={fixed(e.uncovered_shares)}/>
        <Row label="指派资金缺口" value={fixed(e.unreserved_cash)}/>
        {e.assignments.map(a=><View class="p-3 rounded-lg bg-[#fff5df]">
          <Text>{a.symbol} · 若被指派，股数变化 {a.shares}，现金变化 {fixed(a.cash)}</Text>
          <If when={a.early}><Text>{a.urgent ? "临近到期或除息，注意提前指派" : "存在提前指派可能"}</Text></If>
        </View>)}
      </View>)}
    </View>}</If>
  </View>;
}
