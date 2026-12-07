#!/usr/bin/env python3
"""Tokenizer / chat-template fingerprint comparison against official model families.

Why
---
A relay can claim any model id. Text output can be superficially similar across
models, but the **tokenizer + chat template** are model-family fingerprints:
different families (Kimi / DeepSeek / Qwen / Llama) segment text differently.
Kimi K3 ships a custom tiktoken vocabulary (``tiktoken.model``), a custom XTML
chat template (``encoding_k3.py``) and an internal ``thinking_effort`` system
message. If an endpoint's reported ``usage.prompt_tokens`` matches the official
K3 tokenizer+template (modulo a constant relay wrapper), that is strong
consistency evidence; if it does not, the endpoint is very likely a different
model family (or the relay fakes usage numbers).

What it does
------------
1. Downloads the official K3 tokenizer artifacts at a pinned Hugging Face
   revision into ``~/.cache/agent-bench/kimi-k3-tokenizer/<rev>/``.
2. Rebuilds the exact official encoding (tiktoken vocab + XTML segments +
   ``thinking_effort`` internal system message, default ``max``).
3. Recomputes prompt tokens for every recorded case in an ``eval_results_*.json``
   file (cases without tools, which this offline analysis can render exactly)
   and compares with the upstream-reported ``usage.prompt_tokens``.
4. Runs the same comparison on a *control* results file (any other model). A
   matching tokenizer yields a small, constant residual; a different tokenizer
   yields large, content-dependent residuals.

Usage
-----
  # live probe (no results file): fingerprint a running endpoint against
  # official DeepSeek-V4.1-Flash and Kimi-K3 tokenizer + chat templates
  /usr/bin/python3 tools/tokenizer_compare.py --live \
      --base-url https://relay.example/v1 --model deepseek-v4.1-flash \
      --api-key env:KEY --out analysis/tokenizer

  # kimi-k3 run + dsv4.1 control
  /usr/bin/python3 tools/tokenizer_compare.py \
      --results results/kimi-k3-full/eval_results_20261117_125715.json \
      --control results/dsv4.1-full/eval_results_20261021_174621.json \
      --datasets datasets --out analysis/tokenizer

Notes
-----
* Requires ``tiktoken`` (the repo-wide python may not have it):
      pip3 install --user tiktoken
  then run with ``/usr/bin/python3`` (or any interpreter that has tiktoken).
* The relay wrapper system message is configurable (``--relay-system``); pass
  ``--relay-system ''`` to compare against the bare user prompt.
* Offline only: no API calls, no quota consumed.
"""

from __future__ import annotations

import argparse
import glob
import hashlib
import json
import os
import statistics
import sys
import urllib.request
from collections import defaultdict

REVISION = "f831ab66814297da540d832a5235f8e904f29d06"  # moonshotai/Kimi-K3 @ 2026-09-02
BASE = f"https://huggingface.co/moonshotai/Kimi-K3/resolve/{REVISION}"
CACHE = os.path.expanduser("~/.cache/agent-bench/kimi-k3-tokenizer") + "/" + REVISION[:12]

FILES = ["tiktoken.model", "tokenizer_config.json", "encoding_k3.py", "tokenization_kimi.py"]

# --- DeepSeek-V4.1-Flash (official weights repo, pinned) ---------------------
DS_REPO = "deepseek-ai/DeepSeek-V4.1-Flash"
DS_REVISION = "314113f8a7dadb388215396ba5fbee2c610a04d6"  # 2026-12
DS_FILES = ["tokenizer.json", "tokenizer_config.json", "chat_template.jinja"]
DS_CACHE = os.path.expanduser("~/.cache/agent-bench/deepseek-v4.1-flash-tokenizer") + "/" + DS_REVISION[:12]

# Fixed, content-diverse probe prompts for live tokenizer fingerprinting. The
# differences between prompts (not their absolute counts) carry the signal: a
# matching tokenizer keeps a constant offset across every row.
LIVE_PROMPTS = {
    "hello_en": "hello",
    "hello_zh": "你好",
    "en_sentence": "The quick brown fox jumps over the lazy dog near the river bank at dawn.",
    "zh_sentence": "请用中文解释什么是贝叶斯定理，并给出一个生活中的例子。",
    "mixed": "Transformer 架构中的 self-attention 计算复杂度是 O(n^2)，为什么？",
    "code": "def fib(n):\n    a, b = 0, 1\n    for _ in range(n):\n        a, b = b, a + b\n    return a",
    "numbers": "3.14159265358979323846264338327950288419716939937510",
    "long_en": ("Retrieval-augmented generation combines a parametric language model with a "
                "non-parametric memory index. Documents are embedded, indexed, and retrieved by "
                "similarity, then concatenated into the prompt context before generation. The "
                "approach improves factuality on knowledge-intensive tasks while introducing new "
                "failure modes such as retrieval noise and context overflow."),
}

# Verbatim from tokenization_kimi.py (TikTokenTokenizer.pat_str). Kept here so we
# do not need `transformers` just to read the regex.
PAT_STR = "|".join(
    [
        r"""[\p{Han}]+""",
        r"""[^\r\n\p{L}\p{N}]?[\p{Lu}\p{Lt}\p{Lm}\p{Lo}\p{M}&&[^\p{Han}]]*[\p{Ll}\p{Lm}\p{Lo}\p{M}&&[^\p{Han}]]+(?i:'s|'t|'re|'ve|'m|'ll|'d)?""",
        r"""[^\r\n\p{L}\p{N}]?[\p{Lu}\p{Lt}\p{Lm}\p{Lo}\p{M}&&[^\p{Han}]]+[\p{Ll}\p{Lm}\p{Lo}\p{M}&&[^\p{Han}]]*(?i:'s|'t|'re|'ve|'m|'ll|'d)?""",
        r"""\p{N}{1,3}""",
        r""" ?[^\s\p{L}\p{N}]+[\r\n]*""",
        r"""\s*[\r\n]+""",
        r"""\s+(?!\S)""",
        r"""\s+""",
    ]
)

DEFAULT_RELAY_SYSTEM = "You are an AI assistant accessed via an API"

MAX_ENCODE_CHARS = 400_000
MAX_NO_WHITESPACES_CHARS = 25_000


def ensure_hf_files(base_url: str, files: list[str], cache_dir: str) -> str:
    """Download pinned Hugging Face artifacts into ``cache_dir`` (idempotent)."""
    os.makedirs(cache_dir, exist_ok=True)
    for name in files:
        path = os.path.join(cache_dir, name)
        if os.path.exists(path) and os.path.getsize(path) > 0:
            continue
        url = f"{base_url}/{name}"
        print(f"  downloading {name} ...", flush=True)
        req = urllib.request.Request(url, headers={"User-Agent": "agent-bench-tokenizer-compare"})
        with urllib.request.urlopen(req, timeout=180) as resp, open(path + ".tmp", "wb") as out:
            out.write(resp.read())
        os.replace(path + ".tmp", path)
    return cache_dir


def ensure_tokenizer_files() -> str:
    return ensure_hf_files(BASE, FILES, CACHE)


def build_encoding(cache_dir: str):
    import tiktoken
    from tiktoken.load import load_tiktoken_bpe

    vocab_path = os.path.join(cache_dir, "tiktoken.model")
    ranks = load_tiktoken_bpe(vocab_path)
    num_base = len(ranks)
    config = json.load(open(os.path.join(cache_dir, "tokenizer_config.json"), encoding="utf-8"))
    added = config.get("added_tokens_decoder", {})
    specials = {}
    for i in range(num_base, num_base + 256):
        content = (added.get(str(i)) or {}).get("content")
        specials[content or f"<|reserved_token_{i}|>"] = i
    enc = tiktoken.Encoding(
        name="kimi-k3",
        pat_str=PAT_STR,
        mergeable_ranks=ranks,
        special_tokens=specials,
    )
    return enc, specials


def import_chat_builder(cache_dir: str):
    sys.path.insert(0, cache_dir)
    from encoding_k3 import build_chat_segments  # type: ignore

    return build_chat_segments


def encode_segments(enc, segments) -> int:
    """Replicate TikTokenTokenizer._encode_text_piece exactly (segment by segment)."""
    total = 0
    for seg in segments:
        text = seg.text
        for i in range(0, len(text), MAX_ENCODE_CHARS):
            chunk = text[i:i + MAX_ENCODE_CHARS]
            # Split pathological whitespace/non-whitespace runs like the official code.
            piece_start = 0
            run_char = chunk[0].isspace() if chunk else False
            run_len = 0
            for idx, ch in enumerate(chunk):
                is_space = ch.isspace()
                if is_space == run_char and run_len < MAX_NO_WHITESPACES_CHARS:
                    run_len += 1
                    continue
                if run_len >= MAX_NO_WHITESPACES_CHARS:
                    sub = chunk[piece_start:idx]
                    total += len(enc.encode(sub, allowed_special="all" if seg.allow_special else (), disallowed_special=()))
                    piece_start = idx
                run_char = is_space
                run_len = 1
            sub = chunk[piece_start:]
            if sub:
                if seg.allow_special:
                    total += len(enc.encode(sub, allowed_special="all"))
                else:
                    total += len(enc.encode(sub, disallowed_special=()))
    return total


def render_prompt_tokens(build_chat_segments, enc, prompt: str, relay_system: str,
                         thinking_effort: str | None = "max") -> int:
    messages = []
    if relay_system:
        messages.append({"role": "system", "content": relay_system})
    messages.append({"role": "user", "content": prompt})
    kwargs = {"add_generation_prompt": True, "thinking": True}
    if thinking_effort is not None:
        kwargs["thinking_effort"] = thinking_effort
    segments = build_chat_segments(messages, tools=None, **kwargs)
    return encode_segments(enc, segments)


def load_cases(datasets_dir: str) -> dict:
    cases = {}
    for path in glob.glob(os.path.join(datasets_dir, "**", "*.jsonl"), recursive=True):
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                if not line.strip():
                    continue
                row = json.loads(line)
                cases[row["id"]] = row
    return cases


def pct(n: int, d: int) -> float:
    return round(100.0 * n / d, 2) if d else 0.0


def summarize(deltas: list[int]) -> dict:
    if not deltas:
        return {"n": 0}
    abs_d = [abs(d) for d in deltas]
    return {
        "n": len(deltas),
        "median": statistics.median(deltas),
        "mean": round(statistics.fmean(deltas), 2),
        "stdev": round(statistics.pstdev(deltas), 2) if len(deltas) > 1 else 0.0,
        "min": min(deltas),
        "max": max(deltas),
        "p95_abs": sorted(abs_d)[max(0, int(0.95 * len(abs_d)) - 1)],
        "within_2": pct(sum(1 for d in abs_d if d <= 2), len(deltas)),
        "within_5": pct(sum(1 for d in abs_d if d <= 5), len(deltas)),
        "within_10": pct(sum(1 for d in abs_d if d <= 10), len(deltas)),
    }


HYPOTHESES = {
    # name: (relay system prompt or "", thinking_effort or None)
    "official_bare_effort_max": ("", "max"),
    "official_bare_no_effort": ("", None),
    "relay_wrapper_plus_effort_max": (DEFAULT_RELAY_SYSTEM, "max"),
    "relay_wrapper_no_effort": (DEFAULT_RELAY_SYSTEM, None),
}


def analyze(results_path: str, cases: dict, build, enc,
            extra_hypotheses: dict | None, limit: int | None) -> dict:
    data = json.load(open(results_path, encoding="utf-8"))
    entry = data[0] if isinstance(data, list) else data
    hypotheses = dict(HYPOTHESES)
    if extra_hypotheses:
        hypotheses.update(extra_hypotheses)

    per_hyp = {name: {"deltas": [], "by_src": defaultdict(list), "examples": []} for name in hypotheses}
    skipped_tools = skipped_err = skipped_missing = skipped_judge = 0
    for c in entry.get("case_results", []):
        cid = c.get("test_case_id")
        row = cases.get(cid)
        if row is None:
            skipped_missing += 1
            continue
        if row.get("tools"):
            skipped_tools += 1
            continue
        if row.get("eval_type") in ("llm_judge", "agent_trajectory"):
            skipped_judge += 1
            continue
        if c.get("error") or not c.get("prompt_tokens"):
            skipped_err += 1
            continue
        prompt = row.get("prompt") or ""
        recorded = int(c["prompt_tokens"])
        src = row.get("metadata", {}).get("source_dataset", "unknown")
        for name, (sys_msg, effort) in hypotheses.items():
            try:
                expected = render_prompt_tokens(build, enc, prompt, sys_msg, effort)
            except Exception as exc:  # noqa: BLE001 - record template failures instead of crashing
                per_hyp[name]["examples"].append({"id": cid, "template_error": str(exc)[:200]})
                continue
            delta = recorded - expected
            per_hyp[name]["deltas"].append(delta)
            per_hyp[name]["by_src"][src].append(delta)
            if len(per_hyp[name]["examples"]) < 10 or abs(delta) > 10:
                per_hyp[name]["examples"].append({
                    "id": cid,
                    "source": src,
                    "recorded_prompt_tokens": recorded,
                    "expected_prompt_tokens": expected,
                    "delta": delta,
                    "relay_system": bool(sys_msg),
                    "thinking_effort": effort,
                })
        if limit and len(per_hyp[next(iter(hypotheses))]["deltas"]) >= limit:
            break

    results = {}
    for name, data_h in per_hyp.items():
        results[name] = {
            "relay_system": bool(hypotheses[name][0]),
            "thinking_effort": hypotheses[name][1],
            "delta": summarize(data_h["deltas"]),
            "per_source_median_delta": {
                src: statistics.median(vals) for src, vals in sorted(data_h["by_src"].items()) if vals
            },
            "examples": data_h["examples"][:10],
        }
    # pick the hypothesis that best explains the recorded token counts
    best_name, best = None, None
    for name, r in results.items():
        s = r["delta"]
        if not s.get("n"):
            continue
        score = (s["within_5"], -abs(s["median"]), -s["p95_abs"])
        if best is None or score > best:
            best, best_name = score, name
    return {
        "results_file": results_path,
        "model": entry.get("model_name"),
        "cases_compared": results[best_name]["delta"]["n"] if best_name else 0,
        "skipped": {
            "with_tools": skipped_tools,
            "judge_usage_in_case_tokens": skipped_judge,
            "errored": skipped_err,
            "missing_case": skipped_missing,
        },
        "best_hypothesis": best_name,
        "hypotheses": results,
    }


def verdict_for(analysis: dict) -> str:
    name = analysis.get("best_hypothesis")
    s = (analysis.get("hypotheses") or {}).get(name, {}).get("delta", {})
    if s.get("n", 0) < 20:
        return "insufficient_data"
    med = abs(s["median"])
    p95 = s["p95_abs"]
    within5 = s["within_5"]
    if med <= 2 and within5 >= 80:
        # Good median AND most cases exact: the residual p95 is driven by a
        # minority of requests that need separate explanation (see anomalies).
        return f"consistent_with_official_kimi_k3_tokenizer_and_template ({name}; {within5}% within +/-5 tokens, median offset {s['median']})"
    if within5 >= 50:
        return f"partial_match_check_template_variant ({name}; {within5}% within +/-5)"
    return "inconsistent_with_official_kimi_k3_tokenizer"


# --- DeepSeek-V4.1-Flash tokenizer ------------------------------------------

def build_deepseek_tokenizer(cache_dir: str):
    """Load the official DeepSeek-V4.1-Flash fast tokenizer (incl. jinja template)."""
    from transformers import AutoTokenizer  # heavy import, lazy

    return AutoTokenizer.from_pretrained(cache_dir, trust_remote_code=True)


def render_deepseek_prompt_tokens(tok, prompt: str,
                                  thinking_mode: str = "thinking",
                                  reasoning_effort: str = "high") -> int:
    """Official V4.1 chat template -> prompt token count (special tokens kept)."""
    messages = [{"role": "user", "content": prompt}]
    text = tok.apply_chat_template(
        messages,
        tokenize=False,
        add_generation_prompt=True,
        thinking_mode=thinking_mode,
        reasoning_effort=reasoning_effort,
    )
    return len(tok(text, add_special_tokens=False)["input_ids"])


# --- live probe -------------------------------------------------------------

def _post_chat(base_url: str, model: str, api_key: str, prompt: str, max_tokens: int) -> dict:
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
            "Authorization": f"Bearer {api_key}",
            "Content-Type": "application/json",
            "Accept": "application/json",
            # Some relays block the default "Python-urllib/x.y" UA (HTTP 403).
            "User-Agent": "agent-bench-tokenizer-compare/0.1",
        },
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=180) as resp:
        return json.load(resp)


def run_live_probe(base_url: str, model: str, api_key: str, out_dir: str,
                   max_tokens: int = 8, limit: int | None = None) -> dict:
    """Send fixed prompts to a live endpoint and fingerprint its reported usage."""
    print("== live tokenizer probe ==")
    print(f"  endpoint: {base_url}  model: {model}")

    ds_cache = ensure_hf_files(f"https://huggingface.co/{DS_REPO}/resolve/{DS_REVISION}",
                               DS_FILES, DS_CACHE)
    ds_tok = build_deepseek_tokenizer(ds_cache)
    print(f"  DeepSeek-V4.1-Flash tokenizer: {ds_cache}")

    k3_cache = ensure_tokenizer_files()
    k3_enc, _ = build_encoding(k3_cache)
    k3_build = import_chat_builder(k3_cache)
    print(f"  Kimi-K3 tokenizer: {k3_cache}")

    candidates = {
        "deepseek_v4.1_thinking_high": lambda p: render_deepseek_prompt_tokens(ds_tok, p),
        "deepseek_v4.1_thinking_low": lambda p: render_deepseek_prompt_tokens(ds_tok, p, reasoning_effort="low"),
        "kimi_k3_bare": lambda p: render_prompt_tokens(k3_build, k3_enc, p, "", None),
        "kimi_k3_effort_max": lambda p: render_prompt_tokens(k3_build, k3_enc, p, "", "max"),
    }

    items = list(LIVE_PROMPTS.items())
    if limit:
        items = items[:limit]
    rows = []
    for name, text in items:
        data = _post_chat(base_url, model, api_key, text, max_tokens)
        observed = int(data["usage"]["prompt_tokens"])
        row = {"name": name, "chars": len(text), "observed_prompt_tokens": observed}
        for cand, fn in candidates.items():
            row[cand] = observed - fn(text)
        rows.append(row)
        print(f"  {name:12s} chars={len(text):4d} observed={observed:4d} " +
              " ".join(f"{c}={row[c]:+d}" for c in candidates))

    def summarize(key: str) -> dict:
        d = [r[key] for r in rows]
        return {
            "median": statistics.median(d),
            "min": min(d),
            "max": max(d),
            "spread": max(d) - min(d),
            "exact_within_2": sum(1 for x in d if abs(x) <= 2),
            "n": len(d),
        }

    summaries = {c: summarize(c) for c in candidates}
    # A family matches when every probe keeps the same small offset (spread ~0).
    best, best_score = None, None
    for c, s in summaries.items():
        score = (s["exact_within_2"], -s["spread"], -abs(s["median"]))
        if best_score is None or score > best_score:
            best, best_score = c, score
    best_s = summaries[best]
    if best_s["exact_within_2"] == best_s["n"] and best_s["spread"] <= 2:
        verdict = f"consistent_with_{best} (all {best_s['n']} probes within +/-2, spread {best_s['spread']})"
    elif best_s["spread"] <= 4:
        verdict = f"partial_match_{best} (spread {best_s['spread']}, exact {best_s['exact_within_2']}/{best_s['n']})"
    else:
        verdict = "no_candidate_matches"

    report = {
        "mode": "live",
        "endpoint": base_url,
        "model": model,
        "max_tokens": max_tokens,
        "tokenizers": {
            "deepseek_v4.1": {"repo": DS_REPO, "revision": DS_REVISION, "files": DS_FILES},
            "kimi_k3": {"repo": "moonshotai/Kimi-K3", "revision": REVISION, "files": FILES},
        },
        "rows": rows,
        "summaries": summaries,
        "best_candidate": best,
        "verdict": verdict,
    }
    os.makedirs(out_dir, exist_ok=True)
    stem = model.replace("/", "_")
    json_path = os.path.join(out_dir, f"tokenizer_live_{stem}.json")
    md_path = os.path.join(out_dir, f"tokenizer_live_{stem}.md")
    json.dump(report, open(json_path, "w", encoding="utf-8"), indent=2, ensure_ascii=False)

    lines = [
        "# Live tokenizer / chat-template fingerprint",
        "",
        f"- endpoint: `{base_url}`",
        f"- model id: `{model}`",
        f"- verdict: **`{verdict}`**",
        "",
        "`delta = upstream-reported usage.prompt_tokens − candidate-tokenizer expected`",
        "",
        "| prompt | chars | observed | " + " | ".join(candidates) + " |",
        "|---|---:|---:|" + "---:|" * len(candidates),
    ]
    for r in rows:
        lines.append(f"| {r['name']} | {r['chars']} | {r['observed_prompt_tokens']} | " +
                     " | ".join(f"{r[c]:+d}" for c in candidates) + " |")
    lines += ["", "## Summary", "", "| candidate | median | spread | exact ±2 |", "|---|---:|---:|---:|"]
    for c, s in summaries.items():
        lines.append(f"| {c} | {s['median']} | {s['spread']} | {s['exact_within_2']}/{s['n']} |")
    lines += ["", "A matching family keeps a **constant** offset across all prompts; "
                  "content-dependent deltas mean a different tokenizer."]
    open(md_path, "w", encoding="utf-8").write("\n".join(lines) + "\n")

    print(f"\nverdict: {verdict}")
    print(f"written: {json_path}\nwritten: {md_path}")
    return report


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--results", default=None, help="target eval_results_*.json (offline mode)")
    ap.add_argument("--control", default=None, help="optional control model results file")
    ap.add_argument("--datasets", default="datasets")
    ap.add_argument("--out", default="analysis/tokenizer")
    ap.add_argument("--relay-system", default=DEFAULT_RELAY_SYSTEM,
                    help="system prompt the relay injects ('' to compare against bare prompt)")
    ap.add_argument("--thinking-effort", default="max", help="'max' (default), 'low', 'high', or 'none'")
    ap.add_argument("--limit", type=int, default=None)
    ap.add_argument("--live", action="store_true",
                    help="live mode: probe a running endpoint with fixed prompts (no results file needed)")
    ap.add_argument("--base-url", default=None, help="live mode: e.g. https://host/v1")
    ap.add_argument("--model", default=None, help="live mode: model id to send")
    ap.add_argument("--api-key", default=None, help="live mode: API key, or env:NAME")
    ap.add_argument("--max-tokens", type=int, default=8, help="live mode: max_tokens per probe")
    args = ap.parse_args()

    if args.live:
        if not (args.base_url and args.model and args.api_key):
            print("error: --live requires --base-url, --model and --api-key", file=sys.stderr)
            return 2
        api_key = args.api_key
        if api_key.startswith("env:"):
            api_key = os.environ.get(api_key[4:], "")
        if not api_key:
            print("error: API key is empty (env var not set?)", file=sys.stderr)
            return 2
        try:
            run_live_probe(args.base_url, args.model, api_key, args.out,
                           max_tokens=args.max_tokens, limit=args.limit)
        except Exception as exc:  # noqa: BLE001 - surface network/template errors clearly
            print(f"error: live probe failed: {exc}", file=sys.stderr)
            return 2
        return 0

    if not args.results:
        print("error: offline mode requires --results (or use --live)", file=sys.stderr)
        return 2

    try:
        import tiktoken  # noqa: F401
    except Exception:  # noqa: BLE001
        print("error: tiktoken is required. Install with:  pip3 install --user tiktoken "
              "and run with /usr/bin/python3", file=sys.stderr)
        return 2

    print("== official Kimi K3 tokenizer artifacts ==")
    cache_dir = ensure_tokenizer_files()
    enc, specials = build_encoding(cache_dir)
    build = import_chat_builder(cache_dir)
    print(f"  vocab size: {len(enc._mergeable_ranks)} base tokens, {len(specials)} special tokens")
    print(f"  cache: {cache_dir}")

    cases = load_cases(args.datasets)
    print(f"== reconstructing prompt tokens for {len(cases)} dataset cases ==")
    extra = {}
    if args.relay_system != DEFAULT_RELAY_SYSTEM:
        extra[f"custom_relay_system_effort_max"] = (args.relay_system, "max")
    target = analyze(args.results, cases, build, enc, extra or None, args.limit)
    target["verdict"] = verdict_for(target)
    report = {
        "official_tokenizer": {
            "repo": "moonshotai/Kimi-K3",
            "revision": REVISION,
            "files": FILES,
            "source": "https://huggingface.co/moonshotai/Kimi-K3",
            "chat_template_source": "encoding_k3.py (XTML), thinking_effort internal system message",
        },
        "method": {
            "hypotheses": {
                "official_bare_effort_max": "official XTML template + default thinking_effort=max, no relay system prompt",
                "official_bare_no_effort": "official XTML template, no thinking_effort message, no relay system prompt",
                "relay_wrapper_plus_effort_max": "assumes a relay-injected system prompt 'You are an AI assistant accessed via an API' + effort=max",
                "relay_wrapper_no_effort": "assumes the relay wrapper but no thinking_effort message",
            },
            "note": "expected tokens = official K3 tokenizer + XTML chat template; "
                    "delta = upstream-reported usage.prompt_tokens - expected; "
                    "best_hypothesis = the template variant that explains the counts",
        },
        "target": target,
        "control": None,
    }
    if args.control:
        print(f"== control comparison: {args.control} ==")
        control = analyze(args.control, cases, build, enc, extra or None, args.limit)
        control["verdict"] = verdict_for(control)
        report["control"] = control

    os.makedirs(args.out, exist_ok=True)
    stem = os.path.splitext(os.path.basename(args.results))[0]
    json_path = os.path.join(args.out, f"tokenizer_compare_{stem}.json")
    md_path = os.path.join(args.out, f"tokenizer_compare_{stem}.md")
    json.dump(report, open(json_path, "w", encoding="utf-8"), indent=2, ensure_ascii=False)

    lines = [
        "# Tokenizer / chat-template fingerprint comparison",
        "",
        f"- target: `{target['model']}` — `{args.results}`",
        f"- official tokenizer: moonshotai/Kimi-K3 @ `{REVISION[:12]}` (tiktoken.model + encoding_k3 XTML)",
        f"- best-matching template hypothesis: **`{target['best_hypothesis']}`**",
        f"- verdict: **`{target['verdict']}`**",
        "",
        "## Target model — delta = reported prompt_tokens − expected, per hypothesis",
        "",
        "| hypothesis | n | median | p95_abs | within±2 | within±5 | within±10 |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for name, h in target["hypotheses"].items():
        s = h["delta"]
        lines.append(
            f"| {name} | {s.get('n')} | {s.get('median')} | {s.get('p95_abs')} | "
            f"{s.get('within_2')}% | {s.get('within_5')}% | {s.get('within_10')}% |"
        )
    best = target["hypotheses"][target["best_hypothesis"]]
    lines += ["", f"- per-source median delta (best hypothesis): `{json.dumps(best['per_source_median_delta'], ensure_ascii=False)}`", ""]
    if report["control"]:
        ctl = report["control"]
        lines += [
            "## Control model (same official-K3 expectation)",
            "",
            f"- control: `{ctl['model']}` — best hypothesis `{ctl['best_hypothesis']}`, verdict `{ctl['verdict']}`",
            "",
            "| hypothesis | n | median | p95_abs | within±5 |",
            "|---|---:|---:|---:|---:|",
        ]
        for name, h in ctl["hypotheses"].items():
            s = h["delta"]
            lines.append(f"| {name} | {s.get('n')} | {s.get('median')} | {s.get('p95_abs')} | {s.get('within_5')}% |")
        lines.append("")
    lines += ["## Sample cases (best hypothesis)", "", "| case | source | recorded | expected | delta |", "|---|---|---:|---:|---:|"]
    for c in best["examples"][:10]:
        if "template_error" in c:
            continue
        lines.append(
            f"| `{c['id']}` | {c['source']} | {c['recorded_prompt_tokens']} | "
            f"{c['expected_prompt_tokens']} | {c['delta']} |"
        )
    open(md_path, "w", encoding="utf-8").write("\n".join(lines) + "\n")

    print(f"\nbest hypothesis: {target['best_hypothesis']} -> verdict: {target['verdict']}")
    for name, h in target["hypotheses"].items():
        s = h["delta"]
        print(f"  {name:32s} n={s.get('n')} median={s.get('median')} p95_abs={s.get('p95_abs')} within5={s.get('within_5')}%")
    if report["control"]:
        print(f"  control best: {report['control']['best_hypothesis']}")
        for name, h in report["control"]["hypotheses"].items():
            s = h["delta"]
            print(f"    {name:32s} median={s.get('median')} p95_abs={s.get('p95_abs')} within5={s.get('within_5')}%")
    print(f"written: {json_path}\nwritten: {md_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
