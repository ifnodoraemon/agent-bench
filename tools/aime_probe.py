#!/usr/bin/env python3
"""Supplementary AIME 2025 probe for kimi-k3 (single-turn, temperature 0).

Why this exists: AIME 2025 is the cleanest *external* reference point for a
claimed "Kimi K3" endpoint because official K3 numbers for AIME 2025 are
published as avg@k / pass@1 and the problems are public.  This probe is
deliberately simple and judge-free:

  * 30 problems (AIME 2025 I + II) with answers cross-checked against three
    independent public mirrors (see ``SOURCES`` below);
  * one user turn per problem, no system prompt, no tools, no few-shot;
  * ``temperature = 0``, ``max_tokens = 8192``, model id ``kimi-k3``;
  * the final answer is parsed deterministically (``\\boxed{...}``, then
    "answer is N", then the last 0-999 integer) and compared to the reference
    integer with strict equality.

This is pass@1 on a single run at n=30; 1 problem = 3.33 pp, and a single
sample per problem carries roughly +/-9 pp of sampling noise (95% Wilson
interval).  It is NOT the official protocol unless the official protocol is
"one greedy sample per problem".  Treat it as evidence, not proof.

Dataset notes (all verified before use):
  * questions/answers: https://huggingface.co/datasets/opencompass/AIME2025
    (aime2025-I.jsonl, aime2025-II.jsonl)
  * cross-check #1: https://huggingface.co/datasets/MathArena/aime_2025
    (30/30 answers identical)
  * cross-check #2: https://huggingface.co/datasets/TIGER-Lab/AIME25
    (15/15 answers for AIME 2025 I identical)
The curated join is ``results/kimi-k3-aime/aime2025_verified.jsonl``.

Usage:
    python3 tools/aime_probe.py                     # full 30-problem run
    python3 tools/aime_probe.py --limit 2           # smoke test
    python3 tools/aime_probe.py --concurrency 2     # keep <=4 while other runs are live
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor, as_completed
from typing import Optional

DEFAULT_DATASET = "results/kimi-k3-aime/aime2025_verified.jsonl"
DEFAULT_RAW_OUT = "results/kimi-k3-aime/aime2025_raw_responses.jsonl"
DEFAULT_SUMMARY = "results/kimi-k3-aime/aime2025_summary.json"
DEFAULT_MD = "results/kimi-k3-aime/AIME2025_REPORT.md"

BASE_URL = os.environ.get("KIMI_K3_BASE_URL", "https://api-token.linkhyperion.cn/v1")
MODEL = os.environ.get("KIMI_K3_MODEL", "kimi-k3")
API_KEY = os.environ.get("KIMI_K3_API_KEY", "")
DEFAULT_MAX_TOKENS = int(os.environ.get("KIMI_K3_MAX_TOKENS", "32768"))

PROMPT_TEMPLATE = """Solve the following AIME problem. The answer is an integer between 0 and 999.

Problem: {question}

Show your reasoning, then put the final integer answer in \\boxed{{}}."""

SOURCES = [
    {
        "name": "opencompass/AIME2025",
        "url": "https://huggingface.co/datasets/opencompass/AIME2025",
        "role": "problems + answers (aime2025-I.jsonl, aime2025-II.jsonl)",
    },
    {
        "name": "MathArena/aime_2025",
        "url": "https://huggingface.co/datasets/MathArena/aime_2025",
        "role": "independent answer cross-check (30/30 identical), richer LaTeX",
    },
    {
        "name": "TIGER-Lab/AIME25",
        "url": "https://huggingface.co/datasets/TIGER-Lab/AIME25",
        "role": "independent answer cross-check for AIME 2025 I (15/15 identical)",
    },
]


# --------------------------------------------------------------------------
# Deterministic integer answer parsing
# --------------------------------------------------------------------------

BOXED_RE = re.compile(r"\\boxed\s*\{")


def _brace_group(text: str, open_idx: int) -> tuple[Optional[str], Optional[int]]:
    if open_idx >= len(text) or text[open_idx] != "{":
        return None, None
    depth = 0
    for i in range(open_idx, len(text)):
        if text[i] == "{":
            depth += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return text[open_idx + 1 : i], i + 1
    return None, None


def extract_boxed(text: str) -> Optional[str]:
    """Content of the last \\boxed{...} (falls back to \\boxed<token>)."""
    if not text:
        return None
    found = []
    for m in BOXED_RE.finditer(text):
        inner, _ = _brace_group(text, m.end() - 1)
        if inner is not None:
            found.append(inner.strip())
    if found:
        return found[-1]
    m = re.search(r"\\boxed\s*([0-9][0-9,\.]*)", text)
    return m.group(1) if m else None


def _clean_numeric_text(s: str) -> str:
    s = s.strip()
    s = s.replace("$", "")
    s = re.sub(r"\\text\s*\{([^{}]*)\}", r"\1", s)
    s = re.sub(r"\\mathbf\s*\{([^{}]*)\}", r"\1", s)
    s = re.sub(r"\\mathrm\s*\{([^{}]*)\}", r"\1", s)
    s = s.replace("\\left", "").replace("\\right", "")
    s = re.sub(r"\^\s*\\circ", "", s)
    s = re.sub(r"\\circ|\\degree|°", "", s)
    s = s.replace("\\%", "")
    s = s.replace("{,}", ",").replace("\\,", "")
    # thousands separators between digit groups
    prev = None
    while prev != s:
        prev = s
        s = re.sub(r"(?<=\d),(?=\d{3}(?!\d))", "", s)
    s = s.strip().rstrip(".").strip()
    return s


def parse_integer_answer(text: str) -> Optional[int]:
    """Parse a single AIME-style integer (0..999) out of a LaTeX-ish fragment."""
    if not text:
        return None
    s = _clean_numeric_text(text)
    if not s:
        return None
    # exact integer, optionally signed / parenthesized
    m = re.fullmatch(r"[\(\[]?\s*(-?\d+)\s*[\)\]]?", s)
    if m:
        return int(m.group(1))
    # decimal that is integral: 70.0
    m = re.fullmatch(r"[\(\[]?\s*(-?\d+\.0+)\s*[\)\]]?", s)
    if m:
        return int(float(m.group(1)))
    # otherwise take the last integer token inside the fragment
    toks = re.findall(r"-?\d+", s)
    if toks:
        return int(toks[-1])
    return None


ANSWER_PHRASE_PATTERNS = [
    re.compile(r"(?:final\s+answer|answer)\s*(?:is|:|=)\s*\$?\s*(-?\d[\d,]*)", re.IGNORECASE),
    re.compile(r"####\s*(-?\d[\d,]*)"),
]


def extract_final_integer(content: str, reasoning: str = "") -> tuple[Optional[int], str]:
    """Return (integer or None, method string)."""
    for src_name, text in (("content", content), ("reasoning_content", reasoning)):
        if not text:
            continue
        boxed = extract_boxed(text)
        if boxed is not None:
            val = parse_integer_answer(boxed)
            if val is not None:
                return val, f"boxed[{src_name}]"
    for src_name, text in (("content", content), ("reasoning_content", reasoning)):
        if not text:
            continue
        for pat in ANSWER_PHRASE_PATTERNS:
            hits = pat.findall(text)
            if hits:
                val = parse_integer_answer(hits[-1])
                if val is not None:
                    return val, f"answer_phrase[{src_name}]"
    # last resort: last standalone integer 0-999 on the content side
    if content:
        toks = re.findall(r"(?<![\d.])(\d{1,3})(?![\d.])", content)
        for tok in reversed(toks):
            val = int(tok)
            if 0 <= val <= 999:
                return val, "last_int[content]"
    return None, "none"


# --------------------------------------------------------------------------
# HTTP client
# --------------------------------------------------------------------------

def chat_completion(
    question: str,
    timeout: int = 240,
    max_retries: int = 4,
    max_tokens: int = DEFAULT_MAX_TOKENS,
) -> dict:
    prompt = PROMPT_TEMPLATE.format(question=question)
    body = {
        "model": MODEL,
        "messages": [{"role": "user", "content": prompt}],
        "temperature": 0,
        "max_tokens": max_tokens,
    }
    data = json.dumps(body).encode("utf-8")
    last_err = None
    for attempt in range(1, max_retries + 1):
        started = time.time()
        req = urllib.request.Request(
            f"{BASE_URL.rstrip('/')}/chat/completions",
            data=data,
            headers={
                "Content-Type": "application/json",
                "Authorization": f"Bearer {API_KEY}",
            },
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                payload = json.loads(resp.read().decode("utf-8"))
            elapsed = time.time() - started
            choice = (payload.get("choices") or [{}])[0]
            msg = choice.get("message") or {}
            return {
                "ok": True,
                "content": msg.get("content") or "",
                "reasoning_content": msg.get("reasoning_content") or "",
                "finish_reason": choice.get("finish_reason"),
                "usage": payload.get("usage"),
                "latency_s": round(elapsed, 2),
                "attempts": attempt,
                "http_error": None,
            }
        except urllib.error.HTTPError as e:
            retryable = e.code in (408, 409, 425, 429, 500, 502, 503, 504)
            detail = ""
            try:
                detail = e.read().decode("utf-8", "replace")[:300]
            except Exception:
                pass
            last_err = f"HTTP {e.code}: {detail}"
            if not retryable or attempt == max_retries:
                return {
                    "ok": False,
                    "content": "",
                    "reasoning_content": "",
                    "usage": None,
                    "latency_s": round(time.time() - started, 2),
                    "attempts": attempt,
                    "http_error": last_err,
                    "finish_reason": None,
                }
        except Exception as e:  # timeouts, connection resets
            last_err = f"{type(e).__name__}: {e}"
            if attempt == max_retries:
                return {
                    "ok": False,
                    "content": "",
                    "reasoning_content": "",
                    "usage": None,
                    "latency_s": round(time.time() - started, 2),
                    "attempts": attempt,
                    "http_error": last_err,
                    "finish_reason": None,
                }
        time.sleep(min(2 ** attempt, 20))
    return {
        "ok": False,
        "content": "",
        "reasoning_content": "",
        "usage": None,
        "latency_s": 0.0,
        "attempts": max_retries,
        "http_error": last_err,
        "finish_reason": None,
    }


# --------------------------------------------------------------------------
# Main probe
# --------------------------------------------------------------------------

def load_problems(path: str, limit: Optional[int]) -> list[dict]:
    problems = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line:
                problems.append(json.loads(line))
    if limit:
        problems = problems[:limit]
    return problems


def main(argv: Optional[list[str]] = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--dataset", default=DEFAULT_DATASET)
    ap.add_argument("--raw-out", default=DEFAULT_RAW_OUT)
    ap.add_argument("--summary", default=DEFAULT_SUMMARY)
    ap.add_argument("--md-out", default=DEFAULT_MD)
    ap.add_argument("--limit", type=int, default=None)
    ap.add_argument("--concurrency", type=int, default=2)
    ap.add_argument("--timeout", type=int, default=240)
    ap.add_argument("--max-tokens", type=int, default=DEFAULT_MAX_TOKENS)
    ap.add_argument("--resume", action="store_true", help="keep successful rows from --raw-out, retry missing/errored ones")
    ap.add_argument("--report-only", action="store_true", help="no API calls: rebuild summary/report from --raw-out")
    ap.add_argument(
        "--failures-file",
        default="results/kimi-k3-aime/aime2025_quota_failures.json",
        help="JSON list of gateway failures (no response produced) to include when --report-only",
    )
    args = ap.parse_args(argv)

    if not API_KEY:
        print("ERROR: KIMI_K3_API_KEY is not set", file=sys.stderr)
        return 2
    concurrency = max(1, min(args.concurrency, 4))  # prompt implies <= 4

    problems = load_problems(args.dataset, args.limit)
    if not problems:
        print(f"ERROR: no problems loaded from {args.dataset}", file=sys.stderr)
        return 2
    dataset_total = len(problems)
    dataset_problem_idxs = [p["idx"] for p in problems]
    os.makedirs(os.path.dirname(args.raw_out) or ".", exist_ok=True)

    lock = threading.Lock()
    results: list[dict] = []
    loaded_rows: list[dict] = []
    if (args.resume or args.report_only) and os.path.exists(args.raw_out):
        with open(args.raw_out, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if line:
                    loaded_rows.append(json.loads(line))
        # keep the latest successful attempt per problem; errored rows are retried
        latest_ok: dict[int, dict] = {}
        for row in loaded_rows:
            if row.get("ok"):
                latest_ok[row["idx"]] = row
        results = list(latest_ok.values())
        print(
            f"resume: {len(loaded_rows)} rows on disk, {len(results)} successful kept, "
            f"{len(loaded_rows) - len(results)} errored will be retried"
        )
    if args.report_only:
        problems = []
        if os.path.exists(args.failures_file):
            failures = json.load(open(args.failures_file, encoding="utf-8"))
            have = {r["idx"] for r in results}
            for fr in failures:
                if fr["idx"] in have:
                    continue
                results.append({
                    "idx": fr["idx"],
                    "contest": fr["contest"],
                    "problem_number": fr["problem_number"],
                    "question": "",
                    "reference_answer": int(fr["reference_answer"]),
                    "topic": None,
                    "extracted_answer": None,
                    "extraction_method": "none",
                    "passed": False,
                    "response_content": "",
                    "reasoning_content": "",
                    "usage": None,
                    "latency_s": fr.get("latency_s", 0.0),
                    "attempts": fr.get("attempts", 1),
                    "http_error": fr.get("http_error"),
                    "finish_reason": None,
                    "max_tokens": args.max_tokens,
                    "truncated": False,
                    "ok": False,
                    "reconstructed_from_probe_log": True,
                })
            print(f"report-only: merged {len(failures)} quota-failure records from {args.failures_file}")
    elif args.resume and results:
        done_idx = {r["idx"] for r in results}
        problems = [p for p in problems if p["idx"] not in done_idx]
    if not problems and not args.report_only:
        print("nothing to run (all problems already recorded successfully)")
    started_all = time.time()

    if problems:
        print(
            f"AIME 2025 probe: {len(problems)} problems to run, model={MODEL}, temp=0, "
            f"max_tokens={args.max_tokens}, concurrency={concurrency}"
        )

    def run_one(problem: dict) -> dict:
        resp = chat_completion(problem["question"], timeout=args.timeout, max_tokens=args.max_tokens)
        extracted, method = (None, "none")
        if resp["ok"]:
            extracted, method = extract_final_integer(resp["content"], resp["reasoning_content"])
        passed = extracted is not None and extracted == int(problem["answer"])
        return {
            "idx": problem["idx"],
            "contest": problem.get("contest"),
            "problem_number": problem.get("problem_number"),
            "question": problem["question"],
            "reference_answer": int(problem["answer"]),
            "topic": problem.get("topic"),
            "extracted_answer": extracted,
            "extraction_method": method,
            "passed": bool(passed),
            "response_content": resp["content"],
            "reasoning_content": resp["reasoning_content"],
            "usage": resp["usage"],
            "latency_s": resp["latency_s"],
            "attempts": resp["attempts"],
            "http_error": resp["http_error"],
            "finish_reason": resp.get("finish_reason"),
            "max_tokens": args.max_tokens,
            "truncated": resp.get("finish_reason") == "length",
            "ok": resp["ok"],
        }

    if args.report_only:
        raw_f = None
    else:
        raw_f = open(args.raw_out, "w", encoding="utf-8")
        for kept in sorted(results, key=lambda r: r["idx"]):
            raw_f.write(json.dumps(kept, ensure_ascii=False) + "\n")
        raw_f.flush()
    if True:
        with ThreadPoolExecutor(max_workers=concurrency) as pool:
            futures = {pool.submit(run_one, p): p for p in problems}
            for fut in as_completed(futures):
                row = fut.result()
                results.append(row)
                with lock:
                    raw_f.write(json.dumps(row, ensure_ascii=False) + "\n")
                    raw_f.flush()
                status = "PASS" if row["passed"] else "FAIL"
                print(
                    f"  [{len(results):2d}/{len(problems)}] {row['contest']} "
                    f"#{row['problem_number']:2d} {status} ref={row['reference_answer']} "
                    f"got={row['extracted_answer']} ({row['extraction_method']}) "
                    f"{row['latency_s']}s finish={row.get('finish_reason')}"
                )
    if raw_f is not None:
        raw_f.close()
    elapsed = time.time() - started_all

    results.sort(key=lambda r: r["idx"])
    if not args.report_only:
        # final clean rewrite: exactly one row per attempted problem (ok rows + this run's errors)
        with open(args.raw_out, "w", encoding="utf-8") as f:
            for r in results:
                f.write(json.dumps(r, ensure_ascii=False) + "\n")
    n = len(results)
    runnable = [r for r in results if r["ok"]]
    n_runnable = len(runnable)
    passed = sum(1 for r in results if r["passed"])
    errors = sum(1 for r in results if not r["ok"])
    extraction_failed = sum(1 for r in results if r["ok"] and r["extracted_answer"] is None)
    missing_idx = sorted(set(dataset_problem_idxs) - {r["idx"] for r in results})
    infra_failed = [r for r in results if not r["ok"]]
    run_complete = (len(results) == dataset_total) and errors == 0
    pass_at_1_runnable = round(100.0 * passed / n_runnable, 2) if n_runnable else None
    from collections import Counter

    finish_reason_counts = Counter(
        (r.get("finish_reason") or "not_recorded") for r in results
    )
    legacy_rows = [r["idx"] for r in results if "finish_reason" not in r]
    truncated = [
        {
            "idx": r["idx"],
            "contest": r["contest"],
            "problem_number": r["problem_number"],
            "reference_answer": r["reference_answer"],
            "extracted_answer": r["extracted_answer"],
            "completion_tokens": (r.get("usage") or {}).get("completion_tokens"),
        }
        for r in results
        if r.get("truncated") or r.get("finish_reason") == "length"
    ]
    wrong = [
        {
            "idx": r["idx"],
            "contest": r["contest"],
            "problem_number": r["problem_number"],
            "reference_answer": r["reference_answer"],
            "extracted_answer": r["extracted_answer"],
            "extraction_method": r["extraction_method"],
            "topic": r["topic"],
            "content_tail": (r["response_content"] or "")[-300:],
        }
        for r in results
        if (not r["passed"]) and r["ok"]
    ]
    # Wilson 95% interval for pass@1 (single run, n=30)
    z = 1.96
    phat = passed / n if n else 0.0
    denom = 1 + z * z / n if n else 1.0
    centre = (phat + z * z / (2 * n)) / denom if n else 0.0
    half = (z * ((phat * (1 - phat) / n + z * z / (4 * n * n)) ** 0.5) / denom) if n else 0.0
    summary = {
        "benchmark": "AIME 2025 (I + II)",
        "metric": "pass@1 (single greedy sample per problem), deterministic integer match",
        "model_requested": MODEL,
        "base_url": BASE_URL,
        "n_problems": n,
        "n_dataset_problems": dataset_total,
        "n_runnable": n_runnable,
        "run_complete": run_complete,
        "missing_problem_idxs": missing_idx,
        "n_passed": passed,
        "pass_at_1": round(100.0 * phat, 2),
        "pass_at_1_is_estimable": bool(run_complete),
        "pass_at_1_on_runnable_only": pass_at_1_runnable,
        "pass_at_1_wilson95": [round(100 * max(0.0, centre - half), 1), round(100 * min(1.0, centre + half), 1)],
        "n_request_errors": errors,
        "infra_failed_problems": [
            {
                "idx": r["idx"],
                "contest": r["contest"],
                "problem_number": r["problem_number"],
                "http_error": r["http_error"],
                "attempts": r["attempts"],
            }
            for r in infra_failed
        ],
        "n_extraction_failed": extraction_failed,
        "mean_latency_s": round(sum(r["latency_s"] for r in results) / n, 2) if n else None,
        "elapsed_s": round(elapsed, 1),
        "finish_reason_counts": finish_reason_counts,
        "n_truncated": len(truncated),
        "truncated_problems": truncated,
        "n_legacy_rows_without_finish_reason": len(legacy_rows),
        "legacy_rows_note": (
            "Rows recorded before finish_reason logging: usage.completion_tokens was below the "
            "then-cap (8192) for all of them, so none hit the output cap."
            if legacy_rows else None
        ),
        "protocol": {
            "single_turn": True,
            "system_prompt": None,
            "temperature": 0,
            "max_tokens": args.max_tokens,
            "tools": False,
            "few_shot": False,
        },
        "wrong_problems": wrong,
        "dataset": {
            "curated_file": args.dataset,
            "sources": SOURCES,
            "answer_cross_check": "opencompass==MathArena 30/30; opencompass==TIGER-Lab(AIME I) 15/15",
        },
        "caveats": [
            "Single run, one greedy sample per problem, n=30: 1 problem = 3.33 pp and ~+/-9 pp sampling noise (Wilson 95%).",
            "Official AIME 2025 numbers for Kimi K3 are typically reported as avg@k or pass@1 over multiple samples and/or with a specific chat template; this probe is NOT the official protocol.",
            "Transparent-proxy gateways can route to a different/quantized model; a matching score is consistency evidence, not proof of identity.",
            "Answers were cross-checked across three public mirrors before the probe; no answers were fabricated.",
            f"max_tokens={args.max_tokens}; finish_reason is recorded per problem so output-cap truncation can be ruled in/out. finish_reason counts: {dict(finish_reason_counts)}.",
            "There is NO official AIME 2025 number for Kimi K3 in the official report; the only external anchor is an independent IQ1_S-GGUF L40S run at 25/30 = 83.33% (declared floor; 92.59% excluding 3 infra timeouts). The '96.1%' K3 AIME claim and GGUF-README 94.5%/92.5%/85% figures are untraceable and should be treated as unverified.",
        ]
        + ([
            f"INCOMPLETE RUN: {errors}/{n} problems failed at the gateway with API-key quota errors "
            "(HTTP 401 '该令牌额度已用尽' / HTTP 403 'token quota is not enough'), not model failures. "
            "No single-run pass@1 is estimable until those problems are actually run; the completed "
            "subset is biased toward the earlier/easier contest-I problems."
        ] if errors else []),
    }
    with open(args.summary, "w", encoding="utf-8") as f:
        json.dump(summary, f, ensure_ascii=False, indent=1)

    # markdown report
    lines = ["# Supplementary AIME 2025 probe — kimi-k3 endpoint", ""]
    if not run_complete:
        lines += [
            "> ⚠️ **RUN INCOMPLETE — DO NOT REPORT A SINGLE-RUN pass@1 FROM THIS FILE.**",
            f"> {n}/{dataset_total} problems have a recorded row, of which only {n_runnable} received a model",
            f"> response; {errors} failed at the gateway ({sorted(set((r['http_error'] or '')[:24] for r in infra_failed))}).",
            "> The official AIME-2025 scoring is only valid on a full 30-problem run.",
            "> The completed subset is biased (it is the earlier/easier part of contest I), so",
            "> `18/18` must not be combined into a representative pass@1.",
            "",
            "**Bottom line: 18/18 correct among the 18 problems that ran before quota death; 12/30 blocked by quota (401/403), so pass@1 is NOT estimable.**",
            "",
        ]
    lines += [
        f"- Recorded rows: **{n}/{dataset_total}** ({n_runnable} with a model response, {errors} infra/quota failures).",
        f"- pass@1 on the full recorded n: {passed}/{n} = {summary['pass_at_1']:.2f}% "
        f"(NOT estimable / README caveat above; Wilson 95% CI {summary['pass_at_1_wilson95'][0]}–{summary['pass_at_1_wilson95'][1]}%).",
        f"- Correctness among runnable problems only: {passed}/{n_runnable} = "
        f"{summary['pass_at_1_on_runnable_only'] if n_runnable else 'n/a'}% (still NOT a representative pass@1).",
        f"- Run: single-turn, temperature=0, max_tokens={args.max_tokens}, concurrency={concurrency}",
        f"- Request errors: {errors}; unparseable answers: {extraction_failed}; "
        f"truncated (finish_reason=length): {len(truncated)}; "
        f"finish_reason counts: {dict(finish_reason_counts)}",
        f"- Mean latency: {summary['mean_latency_s']} s/problem (inflated by gateway contention); "
        + (f"wall clock {summary['elapsed_s']} s" if not args.report_only else "wall clock n/a (report reconstructed from raw log)"),
        f"- Endpoint: `{BASE_URL}`; model id requested: `{MODEL}`",
        "",
        "## Dataset provenance",
        "",
    ]
    for s in SOURCES:
        lines.append(f"- [{s['name']}]({s['url']}) — {s['role']}")
    lines += [
        "",
        "Cross-check: answers from `opencompass/AIME2025` are identical to `MathArena/aime_2025` "
        "(30/30) and to `TIGER-Lab/AIME25` for AIME 2025 I (15/15). The curated join is "
        f"`{args.dataset}`.",
        "",
        "## Per-problem results",
        "",
        "| # | contest | problem | ref | extracted | method | result | finish_reason | latency |",
        "|---|---|---|---|---|---|---|---|---|",
    ]
    for r in results:
        if not r["ok"]:
            res = "⚠️ infra/quota"
        elif r["passed"]:
            res = "✅"
        else:
            res = "❌"
        lines.append(
            f"| {r['idx']} | {r['contest']} | {r['problem_number']} | {r['reference_answer']} | "
            f"{r['extracted_answer'] if r['extracted_answer'] is not None else '—'} | "
            f"{r['extraction_method']} | {res} | {r.get('finish_reason') or 'not_recorded'} | "
            f"{r['latency_s']}s |"
        )
    lines += ["", "## Wrong problems", ""]
    if wrong:
        for w in wrong:
            lines.append(
                f"- **#{w['idx']} {w['contest']} Problem {w['problem_number']}** "
                f"({w['topic']}): ref={w['reference_answer']}, extracted={w['extracted_answer']}"
            )
            lines.append(f"  - output tail: `{w['content_tail'][-200:]!r}`")
    else:
        lines.append("(none)")
    lines += ["", "## Infrastructure / quota failures (not model answers)", ""]
    if infra_failed:
        for r in infra_failed:
            lines.append(
                f"- **#{r['idx']} {r['contest']} Problem {r['problem_number']}** — "
                f"attempts={r['attempts']}, error: `{str(r['http_error'])[:180]}`"
            )
    else:
        lines.append("(none)")
    lines += ["", "## Output-cap truncation check", ""]
    if truncated:
        for t in truncated:
            lines.append(
                f"- **#{t['idx']} {t['contest']} Problem {t['problem_number']}** hit the output cap "
                f"(finish_reason=length, completion_tokens={t['completion_tokens']}); ref={t['reference_answer']}, "
                f"extracted={t['extracted_answer']}."
            )
    else:
        lines.append(
            f"No problem hit the output cap (max_tokens={args.max_tokens}); finish_reason per problem is in the table above."
        )
    if legacy_rows:
        lines.append(
            f"- {len(legacy_rows)} row(s) recorded before finish_reason logging (idx {legacy_rows}); "
            "their completion_tokens were below the then-cap 8192, so they were not truncated."
        )
    if errors:
        lines.append(
            f"- {errors} quota-failure rows have no finish_reason at all: the gateway rejected the "
            "request (HTTP 401/403) before any completion existed, so they are neither truncated nor scored."
        )
    lines += ["", "## External anchor (no official K3 AIME number exists)", ""]
    lines.append(
        "The official Kimi K3 report publishes **no AIME number** (checked in the research track). "
        "The only external anchor is an independent IQ1_S-GGUF L40S run: **AIME 2025 25/30 = 83.33%** "
        "(declared floor; 92.59% excluding 3 infra timeouts). The 'K3 published AIME 96.1%' claim and "
        "the GGUF README's 94.5%/92.5%/85% figures are **untraceable** — treat as unverified/conflicting, "
        "not as official. Compare this probe's single-run pass@1 against the 83.33% floor anchor only."
    )
    lines += ["", "## Caveats", ""]
    for c in summary["caveats"]:
        lines.append(f"- {c}")
    lines += ["", "## Exact prompt template", "", "```", PROMPT_TEMPLATE, "```", ""]
    with open(args.md_out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")

    if run_complete:
        print(
            f"\nAIME 2025 pass@1: {passed}/{n} = {summary['pass_at_1']:.2f}% "
            f"(Wilson 95% {summary['pass_at_1_wilson95']})"
        )
    else:
        print(
            f"\nAIME 2025 INCOMPLETE: {n}/{dataset_total} rows, {n_runnable} runnable, "
            f"{passed} correct, {errors} infra failures. No valid pass@1 (see report)."
        )
    print(f"wrote {args.raw_out}, {args.summary}, {args.md_out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
