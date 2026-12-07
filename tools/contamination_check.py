#!/usr/bin/env python3
"""Contamination / leakage check: n-gram overlap between eval data and a corpus.

This is a *signal*, not proof: high overlap suggests a case may have appeared in
the reference corpus (e.g. training data, public web dump). Always inspect the
flagged cases manually.

Usage:
  python3 tools/contamination_check.py \
    --dataset datasets/foundation/knowledge_gpqa_diamond.jsonl \
    --corpus /path/to/corpus_dir --n 13 --threshold 0.5

Corpus can be a directory of .txt/.json/.jsonl/.md files, or a single file.
For .jsonl, the "text" / "prompt" / "content" field is used if present.
"""
import argparse
import glob
import json
import os
import re
import sys
from collections import defaultdict

TOKEN_RE = re.compile(r"[A-Za-z0-9]+|[\u4e00-\u9fff]")


def tokens(text):
    return TOKEN_RE.findall(text.lower())


def ngrams(toks, n):
    return {tuple(toks[i:i + n]) for i in range(len(toks) - n + 1)}


def iter_texts(path):
    files = []
    if os.path.isdir(path):
        for ext in ("*.txt", "*.json", "*.jsonl", "*.md"):
            files.extend(glob.glob(os.path.join(path, "**", ext), recursive=True))
    else:
        files = [path]
    seen = set()
    for f in files:
        real = os.path.realpath(f)
        if real in seen:
            continue
        seen.add(real)
        try:
            if f.endswith(".jsonl"):
                with open(f, encoding="utf-8", errors="ignore") as fh:
                    for line in fh:
                        line = line.strip()
                        if not line:
                            continue
                        try:
                            row = json.loads(line)
                        except Exception:
                            continue
                        if isinstance(row, dict):
                            for key in ("text", "prompt", "content", "answer", "response"):
                                if isinstance(row.get(key), str):
                                    yield row[key]
                        elif isinstance(row, str):
                            yield row
            else:
                with open(f, encoding="utf-8", errors="ignore") as fh:
                    yield fh.read()
        except OSError:
            continue


def load_cases(path):
    files = []
    if os.path.isdir(path):
        files = glob.glob(os.path.join(path, "**", "*.jsonl"), recursive=True)
    else:
        files = [path]
    for f in files:
        with open(f, encoding="utf-8", errors="ignore") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    yield f, json.loads(line)
                except Exception:
                    continue


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dataset", required=True)
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--n", type=int, default=13)
    ap.add_argument("--threshold", type=float, default=0.5,
                    help="flag cases whose n-gram overlap ratio exceeds this")
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--json-out", default=None)
    args = ap.parse_args()

    corpus_grams = set()
    docs = 0
    for text in iter_texts(args.corpus):
        docs += 1
        corpus_grams |= ngrams(tokens(text), args.n)
    if not corpus_grams:
        print("error: corpus produced no tokens", file=sys.stderr)
        return 2
    print(f"corpus: {docs} document(s), {len(corpus_grams)} unique {args.n}-grams")

    results = []
    total = 0
    for file, row in load_cases(args.dataset):
        total += 1
        prompt = row.get("prompt") or ""
        if not prompt:
            continue
        grams = ngrams(tokens(prompt), args.n)
        if not grams:
            continue
        hit = len(grams & corpus_grams) / len(grams)
        results.append({
            "id": row.get("id", ""),
            "file": os.path.basename(file),
            "overlap": round(hit, 4),
            "ngrams": len(grams),
            "hits": len(grams & corpus_grams),
            "prompt_head": prompt[:120],
        })

    results.sort(key=lambda r: r["overlap"], reverse=True)
    flagged = [r for r in results if r["overlap"] >= args.threshold]
    print(f"cases: {total}, compared: {len(results)}, flagged(>={args.threshold}): {len(flagged)}")
    print("\n| id | file | overlap | hits/ngrams | prompt |")
    print("|---|---|---:|---:|---|")
    for r in results[: args.top]:
        print(f"| {r['id']} | {r['file']} | {r['overlap']*100:.1f}% | "
              f"{r['hits']}/{r['ngrams']} | {r['prompt_head'].replace('|', '/')} |")

    if args.json_out:
        with open(args.json_out, "w", encoding="utf-8") as fh:
            json.dump({"dataset": args.dataset, "corpus": args.corpus,
                       "n": args.n, "threshold": args.threshold,
                       "total": total, "flagged": flagged, "results": results}, fh,
                      ensure_ascii=False, indent=2)
        print(f"\nwritten: {args.json_out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
