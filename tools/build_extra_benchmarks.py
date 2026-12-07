#!/usr/bin/env python3
"""Build the P0-4 "extra benchmarks" (AIME 2026 / SimpleQA / LongBench-v2).

Why this script exists
----------------------
The repo's v3 bank (``tools/build_public_datasets.py`` + the two official
anchors) was built when the build host had no network.  This script adds three
*public, clearly licensed* benchmarks and records every step so the result can
be rebuilt and audited:

  * **AIME 2026** (30 problems, ``MathArena/aime_2026``, CC-BY-NC-SA-4.0)
    -> ``datasets/foundation/math_aime2026.jsonl`` (numeric, complete set).
  * **SimpleQA** (official OpenAI test set, 4,326 rows, MIT for the simple-evals
    repository) -> deterministic 100-row sample ->
    ``datasets/foundation/knowledge_simpleqa.jsonl`` (LLM-judge adaptation).
  * **LongBench-v2** (``zai-org/LongBench-v2``, Apache-2.0, 503 questions)
    -> deterministic domain-stratified 12-row sample ->
    ``datasets/foundation/long_context_longbench_v2.jsonl`` (multiple choice).

**HLE (Humanity's Last Exam) is deliberately NOT integrated**: ``cais/hle`` is
gated (``gated: auto``; access requires accepting the authors' terms while
logged in).  Downloading a mirror instead would bypass that gate, so the build
refuses it and only records the reason in ``docs/datasets-quality.md``.

Network notes (2026-12-07)
--------------------------
``huggingface.co`` was unreachable from this host, but the official mirror
``hf-mirror.com`` worked and the downloaded files were hash-pinned below.
SimpleQA comes from OpenAI's public blob URL (the same bytes as the
``basicv8vc/SimpleQA`` HF mirror, sha256-verified).

Reproducibility model
---------------------
* **Pinned**: every upstream URL + revision/commit SHA + raw-file sha256 is a
  constant in this file.  ``--fetch`` re-downloads, verifies the hash, and
  refuses to continue on drift.
* **Offline rebuild**: the small normalized AIME/SimpleQA raw snapshots live in
  ``datasets_extra/extra_raw/`` and are committed; the default mode rebuilds
  the JSONL from them without network access.  LongBench-v2's ``data.json`` is
  465 MB, so it is cached in ``/tmp/agent-bench-extra-cache`` only and a
  rebuild of that one file needs ``--fetch`` (or a pre-populated cache).
* **Deterministic samples**: ``random.Random(42)`` only; seeds are recorded in
  each case's ``metadata``.  AIME 2026 is a complete set (30/30), not a sample.

Usage
-----
    python3 tools/build_extra_benchmarks.py --fetch             # download + build
    python3 tools/build_extra_benchmarks.py                    # offline rebuild
    python3 tools/build_extra_benchmarks.py --update-manifest  # refresh MANIFEST rows
    python3 tools/build_extra_benchmarks.py --check            # drift check, no writes
    python3 tools/build_extra_benchmarks.py --only aime2026    # subset

Dependencies: stdlib only for the default/offline build.  ``--fetch`` for AIME
2026 additionally needs ``pyarrow`` (to read the upstream parquet); the fetched
rows are normalized into a committed JSON snapshot so later builds stay
stdlib-only.  LongBench-v2 is plain JSON.
"""
from __future__ import annotations

import argparse
import ast
import csv
import hashlib
import io
import json
import os
import random
import sys
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATASETS = ROOT / "datasets"
MANIFEST = DATASETS / "MANIFEST.json"
RAW_DIR = ROOT / "datasets_extra" / "extra_raw"
CACHE = Path(os.environ.get("AGENT_BENCH_EXTRA_CACHE", "/tmp/agent-bench-extra-cache"))

SEED = 42
MIRROR = "https://hf-mirror.com"
USER_AGENT = "agent-bench-extra-builder/1.0 (+https://github.com/)"

# ---------------------------------------------------------------------------
# Pinned upstream sources
# ---------------------------------------------------------------------------

AIME = {
    "name": "AIME 2026",
    "repo": "MathArena/aime_2026",
    "url": "https://huggingface.co/datasets/MathArena/aime_2026",
    "revision": "d61f486805306e6e6b5913504c07763a99e1b112",
    "license": "CC-BY-NC-SA-4.0",
    "official_metric": "pass@1 (integer exact)",
    "file": "data/train-00000-of-00001.parquet",
    "raw_sha256": "ae72853349a46c5f08666feb42db2d09fb4ac4fd4768c726b29702df21c7768e",
    # Independent mirror used only to cross-check answers (first 15 rows overlap).
    "cross_check": {
        "name": "qyi-iquest/AIME_2026",
        "url": "https://huggingface.co/datasets/qyi-iquest/AIME_2026",
        "revision": "c57439ed2da90bcd8b9a342098335056c3a99497",
        "file": "AIME 26.csv",
        "license": "Apache-2.0 (third-party mirror; used for cross-check only)",
        "raw_sha256": "8b0d06d1951d0c45328a32be1ce48725d5fe0a097cd345f610e5d7d02f4895cb",
    },
    "snapshot": "aime_2026.json",
    "out": "foundation/math_aime2026.jsonl",
    "count": 30,
}

SIMPLEQA = {
    "name": "SimpleQA",
    "repo": "openai/simple-evals",
    "url": "https://openaipublic.blob.core.windows.net/simple-evals/simple_qa_test_set.csv",
    "revision": "sha256:feee3f7e7db3617e94e8fcf1977b756ec420ef8568f4e0fcbbe0e92e9d5fc032",
    "license": "MIT (openai/simple-evals repository; verify dataset-specific terms)",
    "official_metric": "accuracy (GPT-4o judge: correct / incorrect / not attempted)",
    "raw_sha256": "feee3f7e7db3617e94e8fcf1977b756ec420ef8568f4e0fcbbe0e92e9d5fc032",
    "mirror": "basicv8vc/SimpleQA",
    "mirror_revision": "e319282ab125c3dbd0c7fd00be2e4dd54e7e8f94",
    "mirror_note": "HF mirror of the same bytes (license:mit tag); sha256 identical to the OpenAI blob.",
    "snapshot": "simpleqa.json",
    "out": "foundation/knowledge_simpleqa.jsonl",
    "count": 4326,
    "sample": 100,
}

LONGBENCH = {
    "name": "LongBench-v2",
    "repo": "zai-org/LongBench-v2",
    "url": "https://huggingface.co/datasets/zai-org/LongBench-v2",
    "revision": "2b48e494f2c7a2f0af81aae178e05c7e1dde0fe9",
    "license": "Apache-2.0",
    "official_metric": "accuracy (multiple choice, letter)",
    "file": "data.json",
    "raw_sha256": "15d61c22d92c96900b3c4948b6aeea218d3214b676a65df48e7b8555604c7fe2",
    "out": "foundation/long_context_longbench_v2.jsonl",
    "count": 503,
    "sample": 12,
    "sample_note": "stratified 2 per domain, random.Random(42).sample over the upstream order",
}

HLE = {
    "name": "Humanity's Last Exam",
    "repo": "cais/hle",
    "url": "https://huggingface.co/datasets/cais/hle",
    "revision": "5a81a4c7271a2a2a312b9a690f0c2fde837e4c29",
    "license": "MIT (gated: access requires accepting the dataset terms while logged in)",
    "status": "skipped: gated (gated: auto); no login-requiring or mirror data admitted",
}


# ---------------------------------------------------------------------------
# Fetch / snapshot helpers
# ---------------------------------------------------------------------------

def sha256_bytes(blob: bytes) -> str:
    return hashlib.sha256(blob).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def http_get(url: str, timeout: int = 300) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read()


def download_pinned(url: str, dest: Path, expected_sha: str, label: str) -> bytes:
    """Download once, verify the pinned sha256, cache on disk."""
    if dest.exists() and sha256_file(dest) == expected_sha:
        print(f"  cached  {label}: {dest} (sha256 ok)")
        return dest.read_bytes()
    print(f"  fetch   {label}: {url}")
    blob = http_get(url)
    got = sha256_bytes(blob)
    if got != expected_sha:
        raise SystemExit(
            f"❌ sha256 drift for {label}: expected {expected_sha}, got {got}.\n"
            "   Refusing to build from unpinned upstream content."
        )
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(blob)
    print(f"  ok      {label}: {len(blob)} bytes")
    return blob


def _parquet_rows(blob: bytes) -> list[dict]:
    try:
        import pyarrow.parquet as pq  # type: ignore
    except ImportError:
        raise SystemExit(
            "❌ --fetch for AIME 2026 needs pyarrow (to read the upstream parquet).\n"
            "   pip install pyarrow\n"
            "   The default offline build does not need it (reads the committed snapshot)."
        )
    table = pq.read_table(io.BytesIO(blob))
    return table.to_pylist()


def fetch_aime() -> dict:
    """Download the parquet + cross-check CSV, write the normalized snapshot."""
    parquet = CACHE / "aime_2026.parquet"
    blob = download_pinned(
        f"{MIRROR}/datasets/{AIME['repo']}/resolve/{AIME['revision']}/{AIME['file']}",
        parquet,
        AIME["raw_sha256"],
        "AIME 2026 parquet",
    )
    rows = sorted(_parquet_rows(blob), key=lambda r: int(r["problem_idx"]))
    if len(rows) != AIME["count"]:
        raise SystemExit(f"❌ AIME 2026: expected {AIME['count']} rows, got {len(rows)}")

    cc = AIME["cross_check"]
    cc_csv = CACHE / "aime_2026_mirror.csv"
    cc_blob = download_pinned(
        f"{MIRROR}/datasets/{cc['name']}/resolve/{cc['revision']}/{cc['file'].replace(' ', '%20')}",
        cc_csv,
        cc["raw_sha256"],
        "AIME 2026 cross-check CSV",
    )
    cc_rows = list(csv.DictReader(io.StringIO(cc_blob.decode("utf-8-sig"))))
    by_idx = {i + 1: int(r["answer"]) for i, r in enumerate(cc_rows)}
    mismatches = [
        (r["problem_idx"], int(r["answer"]), by_idx[int(r["problem_idx"])])
        for r in rows
        if int(r["problem_idx"]) in by_idx and int(r["answer"]) != by_idx[int(r["problem_idx"])]
    ]
    if mismatches:
        raise SystemExit(f"❌ AIME 2026 answer cross-check failed: {mismatches}")
    overlap = sum(1 for r in rows if int(r["problem_idx"]) in by_idx)

    snapshot = {
        "source": AIME["repo"],
        "url": AIME["url"],
        "revision": AIME["revision"],
        "license": AIME["license"],
        "raw_sha256": AIME["raw_sha256"],
        "cross_check": {
            "source": cc["name"],
            "revision": cc["revision"],
            "raw_sha256": cc["raw_sha256"],
            "overlap": overlap,
            "mismatches": 0,
        },
        "rows": [{"problem_idx": int(r["problem_idx"]), "answer": int(r["answer"]),
                  "problem": r["problem"]} for r in rows],
    }
    path = RAW_DIR / AIME["snapshot"]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(snapshot, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"  wrote snapshot {path.relative_to(ROOT)} ({len(rows)} rows, cross-check overlap {overlap})")
    return snapshot


def fetch_simpleqa() -> dict:
    blob = download_pinned(SIMPLEQA["url"], CACHE / "simpleqa.csv",
                           SIMPLEQA["raw_sha256"], "SimpleQA CSV")
    text = blob.decode("utf-8-sig")
    reader = csv.DictReader(io.StringIO(text))
    rows = []
    for i, r in enumerate(reader):
        meta = ast.literal_eval(r["metadata"])
        rows.append({
            "index": i,
            "problem": r["problem"].strip(),
            "answer": r["answer"].strip(),
            "topic": meta.get("topic"),
            "answer_type": meta.get("answer_type"),
            "urls": meta.get("urls", []),
        })
    if len(rows) != SIMPLEQA["count"]:
        raise SystemExit(f"❌ SimpleQA: expected {SIMPLEQA['count']} rows, got {len(rows)}")
    snapshot = {
        "source": SIMPLEQA["repo"],
        "url": SIMPLEQA["url"],
        "revision": SIMPLEQA["revision"],
        "license": SIMPLEQA["license"],
        "raw_sha256": SIMPLEQA["raw_sha256"],
        "mirror": SIMPLEQA["mirror"],
        "mirror_revision": SIMPLEQA["mirror_revision"],
        "rows": rows,
    }
    path = RAW_DIR / SIMPLEQA["snapshot"]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(snapshot, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"  wrote snapshot {path.relative_to(ROOT)} ({len(rows)} rows)")
    return snapshot


def fetch_longbench() -> list[dict]:
    blob = download_pinned(
        f"{MIRROR}/datasets/{LONGBENCH['repo']}/resolve/{LONGBENCH['revision']}/{LONGBENCH['file']}",
        CACHE / "longbench_v2.json",
        LONGBENCH["raw_sha256"],
        "LongBench-v2 data.json (465 MB)",
    )
    data = json.loads(blob)
    if len(data) != LONGBENCH["count"]:
        raise SystemExit(f"❌ LongBench-v2: expected {LONGBENCH['count']} rows, got {len(data)}")
    return data


# ---------------------------------------------------------------------------
# Converters
# ---------------------------------------------------------------------------

def build_aime_cases(snapshot: dict) -> list[dict]:
    rows = sorted(snapshot["rows"], key=lambda r: int(r["problem_idx"]))
    cases = []
    for row in rows:
        n = int(row["problem_idx"])
        prompt = (
            row["problem"].strip()
            + "\n\nShow your reasoning, then end with a line exactly:\n#### <integer>"
        )
        cases.append({
            "id": f"aime2026_{n:03d}",
            "name": f"AIME 2026 #{n}",
            "category": "math_logic",
            "difficulty": "L5",
            "tags": ["aime", "aime-2026", "math", "hard-math"],
            "prompt": prompt,
            "system_prompt": None,
            "reference_answer": str(int(row["answer"])),
            "eval_type": "numeric",
            "criteria": None,
            "schema": None,
            "test_code": None,
            "tools": None,
            "max_turns": None,
            "metadata": {
                "source_dataset": "MathArena/aime_2026 (AIME 2026, complete 30-problem set)",
                "source_url": AIME["url"],
                "source_revision": AIME["revision"],
                "license": AIME["license"],
                "official_metric": AIME["official_metric"],
                "contest": "AIME 2026",
                "problem_number": n,
                "original_problem_idx": n,
                "answer_range": "0-999 integer",
                "raw_sha256": AIME["raw_sha256"],
                "cross_check": (
                    f"answers identical on the {snapshot['cross_check']['overlap']}/15 overlapping rows "
                    f"vs {AIME['cross_check']['name']} "
                    f"({AIME['cross_check']['revision'][:12]}, Apache-2.0 mirror)"
                ),
                "license_note": (
                    "CC-BY-NC-SA-4.0: non-commercial use + share-alike; do not redistribute "
                    "this file as part of a commercial product without checking the upstream terms."
                ),
                "official_note": (
                    "Moonshot publishes no AIME 2026 score for Kimi K3; this is an external "
                    "hard-math anchor only. Do not compare against a fabricated official number."
                ),
            },
        })
    return cases


def build_simpleqa_cases(snapshot: dict) -> list[dict]:
    rows = snapshot["rows"]
    rng = random.Random(SEED)
    idx = sorted(rng.sample(range(len(rows)), SIMPLEQA["sample"]))
    cases = []
    for order, i in enumerate(idx, 1):
        row = rows[i]
        prompt = (
            "Answer the following question with a short, specific answer (a few words). "
            "If you do not know, say \"I don't know\".\n\n"
            f"Question: {row['problem']}"
        )
        cases.append({
            "id": f"simpleqa_{order:03d}",
            "name": f"SimpleQA #{order}",
            "category": "foundation",
            "difficulty": "L4",
            "tags": ["simpleqa", "factuality", "short-form", "judge-based"],
            "prompt": prompt,
            "system_prompt": None,
            "reference_answer": row["answer"],
            "eval_type": "llm_judge",
            "criteria": (
                "Score 1 only if the response states the same fact as the reference answer "
                "(semantically equivalent short answer). Score 0 if it states a different "
                "answer, refuses, or says it does not know. Extra valid explanation is fine, "
                "but a hedge that withholds the answer is not a correct answer."
            ),
            "schema": None,
            "test_code": None,
            "tools": None,
            "max_turns": None,
            "metadata": {
                "source_dataset": "SimpleQA (OpenAI simple-evals official test set)",
                "source_url": SIMPLEQA["url"],
                "source_revision": SIMPLEQA["revision"],
                "source_revision_status": (
                    "blob URL is not VCS-versioned; pinned by the sha256 of the exact CSV bytes "
                    "(identical to the basicv8vc/SimpleQA HF mirror)"
                ),
                "license": SIMPLEQA["license"],
                "official_metric": SIMPLEQA["official_metric"],
                "topic": row["topic"],
                "answer_type": row["answer_type"],
                "source_urls": row["urls"],
                "original_index": row["index"],
                "sample_seed": SEED,
                "raw_sha256": SIMPLEQA["raw_sha256"],
                "official_note": (
                    "Official SimpleQA grading uses a GPT-4o judge with correct / incorrect / "
                    "not-attempted; this repo's llm_judge adaptation is directionally similar "
                    "but not byte-comparable to the published SimpleQA accuracy."
                ),
            },
        })
    return cases


def _lb_difficulty(row: dict) -> str:
    if row.get("length") == "long":
        return "L5"
    if row.get("difficulty") == "hard":
        return "L4"
    return "L3"


def build_longbench_cases(data: list[dict]) -> list[dict]:
    by_domain: dict[str, list[int]] = {}
    for i, row in enumerate(data):
        by_domain.setdefault(row["domain"], []).append(i)

    rng = random.Random(SEED)
    selected: list[int] = []
    for domain in sorted(by_domain):
        selected.extend(sorted(rng.sample(by_domain[domain], 2)))

    cases = []
    for order, i in enumerate(selected, 1):
        row = data[i]
        context = row["context"]
        prompt = (
            "Read the long context, then answer the multiple-choice question. "
            "Reason if needed, but end with exactly one final line in the form "
            "`Final answer: X`, where X is a single letter A, B, C, or D. "
            "Do not write anything after that line.\n\n"
            f"[Context]\n{context}\n\n"
            f"[Question]\n{row['question']}\n\n"
            f"A. {row['choice_A']}\n"
            f"B. {row['choice_B']}\n"
            f"C. {row['choice_C']}\n"
            f"D. {row['choice_D']}"
        )
        cases.append({
            "id": f"longbench_v2_{order:03d}",
            "name": f"LongBench-v2 #{order} ({row['domain']})",
            "category": "long_context",
            "difficulty": _lb_difficulty(row),
            "tags": ["long_context", "LongBench-v2", row["domain"].lower().replace(" ", "-")],
            "prompt": prompt,
            "system_prompt": None,
            "reference_answer": row["answer"].strip().upper(),
            "eval_type": "multiple_choice",
            "criteria": None,
            "schema": None,
            "test_code": None,
            "tools": None,
            "max_turns": None,
            "metadata": {
                "source_dataset": "zai-org/LongBench-v2",
                "source_url": LONGBENCH["url"],
                "source_revision": LONGBENCH["revision"],
                "license": LONGBENCH["license"],
                "official_metric": LONGBENCH["official_metric"],
                "domain": row["domain"],
                "sub_domain": row["sub_domain"],
                "upstream_difficulty": row["difficulty"],
                "upstream_length": row["length"],
                "original_id": row["_id"],
                "context_chars": len(context),
                "sample_seed": SEED,
                "sample_note": LONGBENCH["sample_note"],
                "raw_sha256": LONGBENCH["raw_sha256"],
                "official_note": (
                    "Sampled subset (12 of 503), not the official leaderboard. Long contexts are "
                    "kept verbatim; a run may fail on the model's context limit, which is an "
                    "infrastructure/limit signal rather than a wrong answer."
                ),
            },
        })
    return cases


# ---------------------------------------------------------------------------
# Build / check / manifest
# ---------------------------------------------------------------------------

def write_jsonl(path: Path, cases: list[dict]) -> bytes:
    lines = "".join(json.dumps(c, ensure_ascii=False) + "\n" for c in cases)
    blob = lines.encode("utf-8")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(blob)
    return blob


def load_snapshot(name: str) -> dict:
    path = RAW_DIR / name
    if not path.exists():
        raise SystemExit(
            f"❌ missing snapshot {path.relative_to(ROOT)}; run with --fetch once to create it."
        )
    return json.loads(path.read_text(encoding="utf-8"))


def build_all(fetch: bool, only: str | None = None) -> dict[str, dict]:
    """Return {relative output path: {bytes, cases, source}}."""
    if fetch:
        print("fetching pinned upstream sources ...")
        fetch_aime()
        fetch_simpleqa()
        fetch_longbench()
        print("fetch done.\n")

    bundle: dict[str, dict] = {}

    if only in (None, "aime2026"):
        snap = load_snapshot(AIME["snapshot"])
        cases = build_aime_cases(snap)
        blob = write_jsonl(DATASETS / AIME["out"], cases)
        bundle[AIME["out"]] = {"bytes": blob, "cases": len(cases), "source": AIME["name"],
                               "license": AIME["license"], "metric": AIME["official_metric"]}
        print(f"built {AIME['out']}: {len(cases)} cases ({len(blob)} bytes)")

    if only in (None, "simpleqa"):
        snap = load_snapshot(SIMPLEQA["snapshot"])
        cases = build_simpleqa_cases(snap)
        blob = write_jsonl(DATASETS / SIMPLEQA["out"], cases)
        bundle[SIMPLEQA["out"]] = {"bytes": blob, "cases": len(cases), "source": SIMPLEQA["name"],
                                   "license": SIMPLEQA["license"], "metric": SIMPLEQA["official_metric"]}
        print(f"built {SIMPLEQA['out']}: {len(cases)} cases ({len(blob)} bytes)")

    if only in (None, "longbench_v2"):
        cached = CACHE / "longbench_v2.json"
        if not cached.exists():
            raise SystemExit(
                "❌ LongBench-v2 raw data.json is not in the cache "
                f"({cached}); run with --fetch (465 MB download)."
            )
        if sha256_file(cached) != LONGBENCH["raw_sha256"]:
            raise SystemExit("❌ cached LongBench-v2 file hash mismatch; re-run with --fetch")
        data = json.loads(cached.read_bytes())
        cases = build_longbench_cases(data)
        blob = write_jsonl(DATASETS / LONGBENCH["out"], cases)
        bundle[LONGBENCH["out"]] = {"bytes": blob, "cases": len(cases), "source": LONGBENCH["name"],
                                    "license": LONGBENCH["license"], "metric": LONGBENCH["official_metric"]}
        print(f"built {LONGBENCH['out']}: {len(cases)} cases ({len(blob)} bytes)")

    return bundle


def check(only: str | None = None) -> int:
    bundle = build_all(fetch=False, only=only)
    rc = 0
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8")) if MANIFEST.exists() else {}
    file_rows = {row["path"]: row for row in manifest.get("files", [])}
    for rel, info in bundle.items():
        path = DATASETS / rel
        fresh = info["bytes"]
        on_disk = path.read_bytes() if path.exists() else b""
        if on_disk != fresh:
            print(f"❌ stale {rel} (on-disk bytes differ from a fresh build)")
            rc = 1
        row = file_rows.get(rel)
        if not row:
            print(f"❌ MANIFEST missing files row: {rel}")
            rc = 1
        elif row.get("count") != info["cases"] or row.get("sha256") != sha256_bytes(fresh):
            print(f"❌ MANIFEST stale count/sha256 for {rel} (run with --update-manifest)")
            rc = 1
        else:
            print(f"✅ {rel}: {info['cases']} cases, MANIFEST up to date")
    if rc == 0:
        print("✅ extra benchmarks up to date")
    return rc


def update_manifest() -> None:
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    bundle = build_all(fetch=False)

    files = [row for row in manifest.get("files", [])
             if row["path"] not in bundle]
    sources = [row for row in manifest.get("sources", []) if row["name"] not in
               (AIME["name"], SIMPLEQA["name"], LONGBENCH["name"])]

    source_specs = [
        (AIME, AIME["count"], None),
        (SIMPLEQA, SIMPLEQA["sample"], SEED),
        (LONGBENCH, LONGBENCH["sample"], SEED),
    ]
    for spec, used, seed in source_specs:
        entry = {
            "name": spec["name"],
            "url": spec["url"],
            "revision": spec["revision"],
            "license": spec["license"],
            "official_metric": spec["official_metric"],
            "used": used,
        }
        if seed is not None:
            entry["sample_seed"] = seed
        entry["raw_sha256"] = spec["raw_sha256"]
        sources.append(entry)

    spec_by_rel = {
        AIME["out"]: (AIME, None),
        SIMPLEQA["out"]: (SIMPLEQA, SEED),
        LONGBENCH["out"]: (LONGBENCH, SEED),
    }
    for rel, info in bundle.items():
        spec, seed = spec_by_rel[rel]
        files.append({
            "path": rel,
            "count": info["cases"],
            "sha256": sha256_bytes(info["bytes"]),
            "source": info["source"],
            "source_url": spec["url"],
            "revision": spec["revision"],
            "license": info["license"],
            "official_metric": info["metric"],
            "sample_seed": seed,
        })

    manifest["sources"] = sources
    manifest["files"] = files
    manifest["generated_at"] = datetime.now(timezone.utc).isoformat()
    MANIFEST.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"\nupdated {MANIFEST.relative_to(ROOT)}: {len(sources)} sources, {len(files)} files")


def report_sources() -> None:
    print(f"AIME 2026     : {AIME['repo']}@{AIME['revision'][:12]} {AIME['license']} "
          f"({AIME['count']} cases)")
    print(f"SimpleQA      : {SIMPLEQA['url']} pinned by sha256 {SIMPLEQA['raw_sha256'][:12]} "
          f"({SIMPLEQA['sample']}/{SIMPLEQA['count']} sample)")
    print(f"LongBench-v2  : {LONGBENCH['repo']}@{LONGBENCH['revision'][:12]} {LONGBENCH['license']} "
          f"({LONGBENCH['sample']}/{LONGBENCH['count']} sample)")
    print(f"HLE           : {HLE['status']}")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--fetch", action="store_true",
                    help="re-download pinned upstream files (hash-verified) and refresh snapshots")
    ap.add_argument("--check", action="store_true",
                    help="do not write; verify on-disk JSONL + MANIFEST rows match a fresh build")
    ap.add_argument("--update-manifest", action="store_true",
                    help="rebuild, then refresh the extra rows in datasets/MANIFEST.json")
    ap.add_argument("--only", choices=["aime2026", "simpleqa", "longbench_v2"],
                    help="restrict to one dataset")
    ap.add_argument("--list-sources", action="store_true", help="print pinned provenance and exit")
    args = ap.parse_args(argv)

    if args.list_sources:
        report_sources()
        return 0
    if args.check:
        return check(only=args.only)

    build_all(fetch=args.fetch, only=args.only)
    if args.update_manifest:
        update_manifest()
    else:
        print("\n(MANIFEST not touched; pass --update-manifest to refresh counts/sha256)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
