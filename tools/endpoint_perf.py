#!/usr/bin/env python3
"""Endpoint performance probe: concurrency, latency percentiles, success rate, throughput.

Usage:
  export MY_KEY=...
  python3 tools/endpoint_perf.py \
    --base-url https://wjapi.vip/v1 --model deepseek-v4.1-flash \
    --api-key env:MY_KEY --levels 1,8,24 --requests 16

Outputs a Markdown table plus JSON (`--json-out`).
"""
import argparse
import json
import os
import statistics
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor, as_completed


def call(base_url, model, key, prompt, max_tokens, timeout):
    body = json.dumps({
        "model": model,
        "messages": [{"role": "user", "content": prompt}],
        "temperature": 0.0,
        "max_tokens": max_tokens,
    }).encode()
    req = urllib.request.Request(
        base_url.rstrip("/") + "/chat/completions",
        data=body,
        headers={
            "Authorization": f"Bearer {key}",
            "Content-Type": "application/json",
            "Accept": "application/json",
            "User-Agent": "agent-bench-endpoint-perf/0.1",
        },
        method="POST",
    )
    start = time.perf_counter()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            data = json.load(resp)
        latency = time.perf_counter() - start
        usage = data.get("usage", {})
        return {
            "ok": True,
            "latency": latency,
            "completion_tokens": usage.get("completion_tokens", 0),
            "prompt_tokens": usage.get("prompt_tokens", 0),
        }
    except urllib.error.HTTPError as e:
        return {"ok": False, "latency": time.perf_counter() - start,
                "error": f"HTTP {e.code}: {e.read()[:120]!r}"}
    except Exception as e:  # noqa: BLE001
        return {"ok": False, "latency": time.perf_counter() - start, "error": str(e)[:160]}


def pct(values, p):
    if not values:
        return 0.0
    values = sorted(values)
    idx = min(len(values) - 1, int(round((p / 100.0) * (len(values) - 1))))
    return values[idx]


def run_level(base_url, model, key, level, requests, max_tokens, timeout, prompt):
    wall_start = time.perf_counter()
    results = []
    with ThreadPoolExecutor(max_workers=level) as pool:
        futures = [
            pool.submit(call, base_url, model, key, prompt, max_tokens, timeout)
            for _ in range(requests)
        ]
        for fut in as_completed(futures):
            results.append(fut.result())
    wall = time.perf_counter() - wall_start
    ok = [r for r in results if r["ok"]]
    lat = [r["latency"] for r in ok]
    out_tokens = sum(r.get("completion_tokens", 0) for r in ok)
    return {
        "concurrency": level,
        "requests": requests,
        "success": len(ok),
        "success_rate": round(len(ok) / requests * 100, 1),
        "wall_s": round(wall, 2),
        "rps": round(len(ok) / wall, 2) if wall else 0,
        "p50_s": round(pct(lat, 50), 2),
        "p95_s": round(pct(lat, 95), 2),
        "p99_s": round(pct(lat, 99), 2),
        "output_tok_s": round(out_tokens / wall, 1) if wall else 0,
        "errors": [r.get("error") for r in results if not r["ok"]][:5],
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base-url", required=True)
    ap.add_argument("--model", required=True)
    ap.add_argument("--api-key", required=True, help="literal or env:NAME")
    ap.add_argument("--levels", default="1,8,24")
    ap.add_argument("--requests", type=int, default=16)
    ap.add_argument("--max-tokens", type=int, default=16)
    ap.add_argument("--timeout", type=int, default=180)
    ap.add_argument("--prompt", default="Reply with exactly: OK")
    ap.add_argument("--json-out", default=None)
    args = ap.parse_args()

    key = args.api_key
    if key.startswith("env:"):
        key = os.environ.get(key[4:], "")
    if not key:
        raise SystemExit("API key is empty")

    rows = []
    for level in [int(x) for x in args.levels.split(",") if x.strip()]:
        row = run_level(args.base_url, args.model, key, level, args.requests,
                        args.max_tokens, args.timeout, args.prompt)
        rows.append(row)
        print(f"concurrency={level:2d} ok={row['success']}/{row['requests']} "
              f"p50={row['p50_s']}s p95={row['p95_s']}s rps={row['rps']} "
              f"out_tok/s={row['output_tok_s']}")
        if row["errors"]:
            print("  errors:", row["errors"][:2])

    print("\n| 并发 | 请求 | 成功 | 成功率 | p50 | p95 | p99 | 墙钟 | RPS | 输出 tok/s |")
    print("|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
    for r in rows:
        print(f"| {r['concurrency']} | {r['requests']} | {r['success']} | "
              f"{r['success_rate']}% | {r['p50_s']}s | {r['p95_s']}s | {r['p99_s']}s | "
              f"{r['wall_s']}s | {r['rps']} | {r['output_tok_s']} |")

    if args.json_out:
        payload = {"base_url": args.base_url, "model": args.model,
                   "max_tokens": args.max_tokens, "levels": rows}
        with open(args.json_out, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False, indent=2)
        print(f"\nwritten: {args.json_out}")


if __name__ == "__main__":
    main()
