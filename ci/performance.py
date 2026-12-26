"""Compare public synthetic benchmark results, printing only timing and size totals."""
import json
from pathlib import Path
import os
import sys


def run_summary(run):
    stats = ("first", "last", "total_return", "hold_return", "drawdown",
             "benchmark_return", "pending", "units", "cash")
    result = {key: run[key] for key in stats}
    result["fills"] = run["fills"][-5:]
    result["count"] = run.get("fill_count", len(run["fills"]))
    for field in ("equity", "hold"):
        points = run[field]
        result[field] = (points if len(points) <= 1024 else
                         [points[i * (len(points) - 1) // 1023] for i in range(1024)])
    return result


def comparable(name, value):
    if name.startswith("study"):
        report = value["report"]
        if len(value["comparisons"]) != 3:
            raise SystemExit("Missing strategy comparisons")
        stats = [(report[k]["total_return"], report[k]["drawdown"]) for k in
                 ("train", "test", "higher_cost", "higher_slippage", "smaller_target")]
        return (run_summary(report["full"]), stats, value["comparisons"],
                report["rolling_count"] if "rolling_count" in report else len(report["rolling"]))
    if name.startswith("paper"):
        if len(value["accounts"]) != 3:
            raise SystemExit("Missing paper accounts")
        return [(row["id"], row["active"], run_summary(row["run"])) for row in value["accounts"]]
    return value


def compare(before, after):
    if ("rolling" not in before["study_cold"]["value"]["report"] or
            "rolling_count" not in after["study_cold"]["value"]["report"]):
        raise SystemExit("Unexpected baseline or candidate build")
    rows = ["| Request | v0.2.0 µs | Current µs | Speedup | Bytes before / after |",
            "|---|---:|---:|---:|---:|"]
    for name, old in before.items():
        new = after[name]
        if comparable(name, old["value"]) != comparable(name, new["value"]):
            raise SystemExit(f"Result divergence for {name}")
        ratio = old["ns"] / new["ns"]
        rows.append(f'| {name} | {old["ns"]/1000:.3f} | {new["ns"]/1000:.3f} | '
                    f'{ratio:.2f}× | {old["bytes"]} / {new["bytes"]} |')
    return "\n".join(rows)


if __name__ == "__main__":
    report = compare(*(json.loads(Path(p).read_text()) for p in sys.argv[1:]))
    print(report)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print("### Native request medians · synthetic data · 11 batches", report,
              "Ranges = previous close + all history. No disk, network, startup or UI timing.",
              sep="\n\n", file=summary)
