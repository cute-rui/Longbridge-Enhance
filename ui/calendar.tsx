import { Text, View, signal } from "nsh";
import type { Workspace } from "enhance-native";
import { Action, Field } from "./controls";
import { instant } from "./model";

export type Timeline = {
  offsets:number[]; missing:number; synced:number; total:number; updated:number;
  events:{day:string;title:string;subject:string;source:string;zone:string;updated:number;due:boolean}[];
};

export function Calendar(p:{session:Workspace;real:boolean;timeline:Timeline;update:(t:Timeline)=>void}) {
  const days = signal(p.timeline.offsets.join(", "));
  const msg = signal("");
  const save = () => {
    const t:Timeline|null = days().trim() ? JSON.parse(p.session.timeline(p.real,days())) : null;
    if (!t) {msg.set("请填写 0 到 90 之间的整数，用逗号分隔，最多 16 项。");return;}
    p.update(t);
    days.set(t.offsets.join(", "));
    msg.set("已更新提醒");
  };
  return <View class="gap-3">
    <View class="bg-white p-4 rounded-xl gap-2">
      <Text class="font-semibold text-[#102f3c]">未来 14 天及到期提醒</Text>
      <Text class="text-sm text-[#637885]">{p.real ? "完成同步 "+p.timeline.synced+" / "+p.timeline.total+" 个来源  ·  "+instant(p.timeline.updated) : "合成日历，日期相对演示快照计算"}</Text>
      <If when={p.real && p.timeline.synced < p.timeline.total}>
        <Text class="text-sm text-[#98601f]">来源不完整，部分财报、公司行动、宏观或休市事件可能缺失。</Text>
      </If>
      <If when={p.timeline.missing > 0}><Text>无法确定日期的计划或合约共 {p.timeline.missing} 项</Text></If>
      <View class="flex-row gap-2 items-end">
        <Field label="到期前提醒天数（0 表示当天）" value={days()} edit={days.set}/>
        <Action label="保存提醒" run={save} active/>
      </View>
      <Text class="text-xs text-[#007969]">{msg()}</Text>
    </View>
    {p.timeline.events.map(event=><View class="rounded-xl p-4 bg-white gap-2">
      <View class="flex-row items-center justify-between">
        <Text class="font-semibold text-[#102f3c]">{event.day+"   "+event.subject}</Text>
        <Text class="text-sm text-[#98601f]">{event.due?"需要检查":event.zone}</Text>
      </View>
      <Text class="text-sm text-[#42576a]">{event.title}</Text>
      <Text class="text-xs text-[#637885]">{event.source+"   ·   "+event.zone+"   ·   "+instant(event.updated)}</Text>
    </View>)}
    <If when={!p.timeline.events.length}><Text>当前已同步范围内没有近期事件。</Text></If>
  </View>;
}
