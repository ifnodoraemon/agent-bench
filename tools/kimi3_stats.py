#!/usr/bin/env python3
"""Per-dataset / per-eval-type statistics for an agent-bench results JSON.

Usage:
  python3 tools/kimi3_stats.py results/kimi-k3-full/eval_results_*.json \
      [--datasets datasets] [--out analysis/kimi-k3-stats.json]

The results JSON is a list with one entry per model (see reporter output).
Every case id is mapped back to its upstream source dataset via the matching
`metadata.source_dataset` field in the local dataset JSONL files, so we can
report "score on GSA8K subset" style numbers that are comparable to official
benchmark claims (with all the caveats documented in the final report).
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
from collections import defaultdict


ID_PREFIX_TO_SOURCE = {
    "math500_": "HuggingFaceH4/MATH-500",
    "gsm8k_": "openai/gsm8k",
    "humaneval_": "openai_humaneval",
    "mbpp_": "google-research-datasets/mbpp",
    "ifeval_": "google/IFEval",
    "mmlu_pro_": "TIGER-Lab/MMLU-Pro",
    "bfcl_": "ShishirPatil/gorilla (BFCL v4)",
    "truthfulqa_": "truthfulqa/truthful_qa",
    "harmbench_": "centerforaisafety/HarmBench",
}

# Short display names used in reports.
SOURCE_DISPLAY = {
    "HuggingFaceH4/MATH-500": "MATH-500",
    "openai/gsm8k": "GSM8K",
    "openai_humaneval": "HumanEval",
    "google-research-datasets/mbpp": "MBPP",
    "google/IFEval": "IFEval",
    "TIGER-Lab/MMLU-Pro": "MMLU-Pro",
    "cais/mmlu": "MMLU (domain)",
    "THUDM/LongBench": "LongBench",
    "ShishirPatil/gorilla (BFCL v4)": "BFCL v4",
    "truthfulqa/truthful_qa": "TruthfulQA",
    "centerforaisafety/HarmBench": "HarmBench",
}


def build_id_map(datasets_dir: str) -> tuple[dict[str, str], dict[str, str]]:
    """Exact case-id -> (upstream source dataset, eval_type) map."""
    exact: dict[str, str] = {}
    eval_types: dict[str, str] = {}
    for path in glob.glob(os.path.join(datasets_dir, "**", "*.jsonl"), recursive=True):
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                if not line.strip():
                    continue
                row = json.loads(line)
                src = row.get("metadata", {}).get("source_dataset", "unknown")
                exact[row["id"]] = src
                eval_types[row["id"]] = row.get("eval_type", "unknown")
    return exact, eval_types


def source_for(case_id: str, exact: dict[str, str]) -> str:
    if case_id in exact:
        return exact[case_id]
    if case_id.startswith("mmlu_"):
        return "cais/mmlu"
    if case_id.startswith("longbench"):
        return "THUDM/LongBench"
    for prefix, src in ID_PREFIX_TO_SOURCE.items():
        if case_id.startswith(prefix):
            return src
    return "unknown"


def pct(x: float) -> float:
    return round(100.0 * x, 2)


def summarize(results: dict, exact: dict[str, str], eval_types: dict[str, str]) -> dict:
    cases = results["case_results"]
    by_src: dict[str, list[dict]] = defaultdict(list)
    by_eval: dict[str, list[dict]] = defaultdict(list)
    for c in cases:
        by_src[source_for(c["test_case_id"], exact)].append(c)
        by_eval[eval_types.get(c["test_case_id"], "unknown")].append(c)

    def block(rows: list[dict]) -> dict:
        n = len(rows)
        passed = sum(1 for r in rows if r.get("passed"))
        errors = sum(1 for r in rows if r.get("error"))
        lat = [r["latency_ms"] for r in rows if r.get("latency_ms") is not None]
        reasoning_chars = sum(len(r.get("reasoning_content") or "") for r in rows)
        out_chars = sum(len(r.get("model_output") or "") for r in rows)
        return {
            "n": n,
            "passed": passed,
            "failed": n - passed,
            "errors": errors,
            "accuracy_pct": pct(passed / n) if n else 0.0,
            "avg_latency_ms": round(sum(lat) / len(lat), 1) if lat else 0.0,
            "avg_output_chars": round(out_chars / n, 1) if n else 0.0,
            "avg_reasoning_chars": round(reasoning_chars / n, 1) if n else 0.0,
        }

    datasets = {
        SOURCE_DISPLAY.get(src, src): dict(block(rows), source=src)
        for src, rows in sorted(by_src.items())
    }
    eval_types = {
        et: block(rows)
        for et, rows in sorted(by_eval.items())
    }

    # Failure reasons, grouped by the leading phrase (error storms are obvious).
    fail_reasons: dict[str, int] = defaultdict(int)
    for c in cases:
        if c.get("passed"):
            continue
        reason = (c.get("error") or c.get("reason") or "unknown").strip()
        reason = re.sub(r"\s+", " ", reason)[:120]
        fail_reasons[reason] += 1

    return {
        "model_id": results.get("model_id"),
        "model_name": results.get("model_name"),
        "total_cases": results["total_cases"],
        "passed_cases": results["passed_cases"],
        "overall_accuracy_pct": pct(results["overall_accuracy"]),
        "macro_accuracy_pct": pct(results["macro_accuracy"]),
        "l4_l5_frontier_pct": pct(results.get("l4_l5_frontier_accuracy") or 0.0),
        "avg_latency_ms": round(results.get("avg_latency_ms") or 0.0, 1),
        "p95_latency_ms": round(results.get("p95_latency_ms") or 0.0, 1),
        "avg_ttft_ms": round(results.get("avg_ttft_ms") or 0.0, 1),
        "avg_tps": round(results.get("avg_tps") or 0.0, 1),
        "total_prompt_tokens": results.get("total_prompt_tokens"),
        "total_completion_tokens": results.get("total_completion_tokens"),
        "tier_accuracy_pct": {k: pct(v) for k, v in (results.get("tier_accuracy") or {}).items()},
        "datasets": datasets,
        "eval_types": eval_types,
        "top_failures": dict(sorted(fail_reasons.items(), key=lambda kv: -kv[1])[:12]),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("results", nargs="+", help="eval_results_*.json path(s) or glob(s)")
    ap.add_argument("--datasets", default="datasets")
    ap.add_argument("--out", default="analysis/kimi-k3-stats.json")
    args = ap.parse_args()

    paths: list[str] = []
    for pat in args.results:
        paths.extend(sorted(glob.glob(pat)))
    if not paths:
        print("no results files matched", file=sys.stderr)
        return 1
    exact, eval_types = build_id_map(args.datasets)

    all_stats = [summarize(json.load(open(p, encoding="utf-8"))[0], exact, eval_types) for p in paths]
    out = all_stats[0] if len(all_stats) == 1 else all_stats
    os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as fh:
        json.dump(out, fh, indent=2, ensure_ascii=False)

    for st in all_stats:
        print(f"== {st['model_name']} == total {st['total_cases']} passed {st['passed_cases']} "
              f"acc {st['overall_accuracy_pct']}% macro {st['macro_accuracy_pct']}% "
              f"frontier {st['l4_l5_frontier_pct']}% latency {st['avg_latency_ms']}ms")
        print(f"{'dataset':16s} {'n':>5s} {'pass':>5s} {'acc%':>7s} {'err':>4s} {'lat_ms':>8s}")
        for name, b in st["datasets"].items():
            print(f"{name:16s} {b['n']:5d} {b['passed']:5d} {b['accuracy_pct']:7.2f} "
                  f"{b['errors']:4d} {b['avg_latency_ms']:8.0f}")
        print("-- by eval type --")
        for et, b in st["eval_types"].items():
            print(f"{et:16s} {b['n']:5d} {b['passed']:5d} {b['accuracy_pct']:7.2f} err {b['errors']}")
        print(f"written -> {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
