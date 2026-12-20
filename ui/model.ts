import { Desk } from "enhance-native";

export type Holding = {
  symbol: string;
  kind: "Stock" | "Etf" | "Option";
  units: string;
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
export type Overview = {
  snapshot: { currency: string; net: number; cash: number; buying_power: number | null; positions: Holding[] };
  report: Report | null;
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
