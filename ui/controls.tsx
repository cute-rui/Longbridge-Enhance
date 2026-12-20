import { Text, View } from "nsh";
import { Input } from "nsh/base";

export function Action(props: {label: string; active?: boolean; run: () => void}) {
  return <View role="button" onPress={() => props.run()}
    class={props.active ? "rounded-lg bg-[#dff4ed] px-3 py-2" : "rounded-lg px-3 py-2 hover:bg-[#edf2f4]"}>
    <Text class={props.active ? "text-sm font-semibold text-[#006356]" : "text-sm text-[#42576a]"}>{props.label}</Text>
  </View>;
}

export function Row(props: {label: string; value: string}) {
  return <View class="flex-row justify-between items-center gap-3 py-2">
    <Text class="text-sm text-[#667987]">{props.label}</Text>
    <Text class="text-sm font-semibold text-[#17374a]">{props.value}</Text>
  </View>;
}

export function Field(props: {label: string; value: string; edit: (s:string)=>void; multiline?: boolean}) {
  return <View class="flex-1 gap-1">
    <Text class="text-xs text-[#657a87]">{props.label}</Text>
    <Input value={props.value} onChange={({value})=>props.edit(value)}
      accessibilityLabel={props.label} multiline={props.multiline}
      class={props.multiline ? "min-h-24 rounded-lg px-3 py-2 text-sm bg-[#edf2f4] text-[#102f3c]" : "h-9 rounded-lg px-3 text-sm bg-[#edf2f4] text-[#102f3c]"}/>
  </View>;
}
