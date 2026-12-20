import type { AnalysisState } from "./assistant";
import { Desk } from "enhance-native";

export type Holding = {
  symbol: string;
  kind: "Stock" | "Etf" | "Option";
  units: string;
  conversion?:{native:string;rate_nano:number}|null;
  value: number | null;
  basis: number | null;
};
export type Report = {
  change: number;
  principal: number;
  investment: number;
  equity: number | null;
  options: number | null;
  fees: number;
  fx: number;
  income: number;
  residual: number;
};
export type Greeks = {delta:number; gamma:number; theta:number; rho:number; vega:number};
export type Contract = {
  underlying:string|null; expiry:string|null; spot:number|null; right:string|null; strike:number|null; american:boolean|null;
  multiplier:number|null; size:number|null; paid:number|null; iv:number|null; percentile:number|null; at:number|null; greeks:Greeks|null;
};
export type Overview = {
  initial:{cash:number;net:number;at:number;options:number;hhi:number|null};
  options:number; count:number;
  tape?:{financing?:{initial:number|null;maintenance:number|null;call:number|null;remaining:number|null};contracts:Record<string,Contract>;probe:string|null;expiries:boolean|null;chain:boolean|null}|null;
  snapshot: { at:number; benchmark:number|null; currency: string; net: number; cash: number; buying_power: number | null; positions: Holding[] };
  report: Report | null;
  change: number;
  concentration: {gross:number; marked:number; total:number; hhi:number|null; weights: [string,number][]};
  risk: {samples:number; volatility:number|null; beta:number|null; correlation:number|null; var95:number|null; cvar95:number|null} | null;
  twr:number|null;
  mwr:number|null;
  drawdown:number|null;
  largest: number | null;
  curves: number[][] | null;
  dates: string[];
  start: number;
  end: number;
  visit: number | null;
  close: number | null;
  flows: {at: number; movement: string; amount: number}[];
};

export function overview(from = -1, to = -1): Overview {
  return JSON.parse(Desk.overview(from, to));
}

export function amount(value: number | null | undefined, signed = false): string {
  if (value == null || !Number.isSafeInteger(value)) return "暂无数据";
  const prefix = value < 0 ? "−" : signed && value > 0 ? "+" : "";
  const parts = (Math.abs(value) / 100).toFixed(2).split(".");
  return prefix + parts[0].replace(/\B(?=(\d{3})+(?!\d))/g, ",") + "." + parts[1];
}

export function performance(series: number[][] | null, i: number): string {
  if (!series?.[i]?.length) return "暂无数据";
  const pct = series[i][series[i].length - 1] - 100;
  return (pct > 0 ? "+" : "") + pct.toFixed(2) + "%";
}

export type Quote = { symbol: string; price: string | null; previous: string | null; asOf: number | null };
export type Health = {
  analysis:AnalysisState;
  state: string;
  count: number;
  asOf: number | null;
  streaming: boolean;
  options: boolean;
  revision: number;
  workspace: number;
  backup: boolean | null;
  copies:string[]; recovery:string; gaps:number;
  marks: Quote[];
  watchlist: string[];
  codex: {
    installed: boolean; signed_in: boolean; subscription: boolean;
    used: number | null; reset: number | null; exhausted: boolean; models: string[];
  } | null;
};

export function connection(state: string): string {
  const messages: Record<string, string> = {
    starting: "正在查找客户端", isolated: "合成数据环境", locked: "无法打开加密存储",
    missing: "找不到 Longbridge CLI", offline: "已断开，等待重连", cached: "正在读取缓存",
    unavailable: "未登录或缺少读取权限", incompatible: "接口或数据格式不兼容", connected: "已连接"
  };
  return messages[state] ?? "状态未知";
}

export function instant(at: number | null): string {
  return at ? new Date(at * 1000).toISOString().slice(0, 19).replace("T", " ") + " UTC" : "暂无记录";
}

export function flowLabel(value: string | {Trade: string}): string {
  if (typeof value === "object") return "成交净支出";
  const labels: Record<string, string> = {Principal:"本金",Fee:"费用",Income:"股息与利息",Fx:"汇率"};
  return labels[value] ?? "待核对";
}
