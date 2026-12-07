#!/usr/bin/env python3
"""Build the two "official anchor" datasets in `datasets/foundation/`.

These are the only benchmarks in this repo that have a *directly comparable*
official Kimi K3 number:

  * GPQA Diamond (198 questions, 4 options) -- official K3 = **93.5 %** (letter
    accuracy, max thinking / temp 1.0 / top-p 0.95 / no tools:
    arXiv:2607.24653v2 Table 2 + HF model card).
  * AIME 2025 I + II (30 problems, integer answers) -- Moonshot publishes **no**
    official K3 score; this is a usable external math anchor, not an official one.

Outputs (repo TestCase JSONL schema, see crates/eval-core/src/dataset/types.rs):

  * ``datasets/foundation/knowledge_gpqa_diamond.jsonl`` -- 198 cases,
    ids ``gpqa_diamond_001..198``, ``category=science``, ``difficulty=L4``,
    ``eval_type=multiple_choice``, single-letter reference (A-D), deterministic
    per-question option shuffle (seed recorded in metadata).
  * ``datasets/foundation/math_aime2025.jsonl`` -- 30 cases,
    ids ``aime2025_001..030``, ``category=math_logic``, ``difficulty=L5``,
    ``eval_type=numeric``, integer reference answer, prompt ends with the
    literal line ``#### <integer>`` so the numeric evaluator can use the
    GSM8K-style ``####`` marker.

Design constraints
------------------
* **Deterministic / rerunnable**: the default mode is fully offline and reads
  the versioned raw snapshots below; the same inputs always produce byte-identical
  JSONL. ``--check`` verifies the on-disk files match a fresh in-memory build.
* **No /tmp dependency**: every input lives inside the repo.
* **Pinned source**: GPQA Diamond is pinned to the public mirror
  ``Wanfq/gpqa`` revision ``03ff68d77f7a4103ae2bf72fb099d358f6308b65``
  (CC-BY-4.0) and audited 3 ways (canonical snapshot + two independent mirrors)
  -- see ``research/gpqa-notes.md``. ``--fetch`` optionally refreshes the
  canonical rows from the HF datasets-server; the fetched Record IDs are
  audited against the snapshot so upstream drift can never be silently
  accepted, and any network failure falls back to the local snapshot.
* **AIME provenance**: the curated join is
  ``results/kimi-k3-aime/aime2025_verified.jsonl`` (problems from
  MathArena/aime_2025, answers cross-checked 30/30 against opencompass/AIME2025
  and 15/15 against TIGER-Lab/AIME25). Raw mirror downloads are kept under
  ``results/kimi-k3-aime/raw/`` and re-verified here on every build.
  **Upstream HF revisions and license terms for the three AIME mirrors could
  not be confirmed**: the build environment had no network access on
  2026-11-17, so ``metadata.source_revision`` is ``null`` with an explicit
  ``source_revision_status`` instead of a guessed commit SHA, and the license
  is marked "unconfirmed". Verify upstream terms before redistribution.

Usage:
  python3 tools/build_official_anchors.py                    # rebuild (offline)
  python3 tools/build_official_anchors.py --update-manifest  # rebuild + MANIFEST counts/sha256
  python3 tools/build_official_anchors.py --check            # drift check, no writes
  python3 tools/build_official_anchors.py --fetch            # try HF refresh for GPQA, then rebuild
"""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import re
import sys
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATASETS = ROOT / "datasets"
GPQA_OUT = DATASETS / "foundation" / "knowledge_gpqa_diamond.jsonl"
AIME_OUT = DATASETS / "foundation" / "math_aime2025.jsonl"
MANIFEST = DATASETS / "MANIFEST.json"

# ---------------------------------------------------------------------------
# GPQA Diamond sources (pinned)
# ---------------------------------------------------------------------------
GPQA_SNAPSHOT = ROOT / "datasets_extra" / "gpqa_canonical_raw.json"
GPQA_MIRROR_A = ROOT / "datasets_extra" / "gpqa_mirror_fingertap_raw.json"
GPQA_MIRROR_B = ROOT / "datasets_extra" / "gpqa_mirror_hendry_raw.json"
GPQA_HF_MIRROR = "Wanfq/gpqa"
GPQA_HF_CONFIG = "gpqa_diamond"
GPQA_HF_SPLIT = "train"
GPQA_SOURCE_REVISION = "03ff68d77f7a4103ae2bf72fb099d358f6308b65"
GPQA_UPSTREAM = "Idavidrein/gpqa"
GPQA_LICENSE = "CC-BY-4.0"
GPQA_EXPECTED = 198
GPQA_SHUFFLE_SEED_BASE = 20260727
DATASETS_SERVER = "https://datasets-server.huggingface.co/rows"

# ---------------------------------------------------------------------------
# AIME 2025 sources (curated join + raw mirror snapshots)
# ---------------------------------------------------------------------------
AIME_CURATED = ROOT / "results" / "kimi-k3-aime" / "aime2025_verified.jsonl"
AIME_RAW_I = ROOT / "results" / "kimi-k3-aime" / "raw" / "aime2025-I.jsonl"
AIME_RAW_II = ROOT / "results" / "kimi-k3-aime" / "raw" / "aime2025-II.jsonl"
AIME_TIGER = ROOT / "results" / "kimi-k3-aime" / "raw" / "crosscheck_tiger.jsonl"
AIME_EXPECTED = 30
AIME_URL = "https://huggingface.co/datasets/opencompass/AIME2025"
AIME_INSTRUCTION = "Show your reasoning, then end with a line exactly:\n#### <integer>"

# Metadata recorded when the AIME upstream revision/license could not be
# verified (no network at build time). Keep this explicit -- do not guess a SHA.
AIME_REVISION_STATUS = (
    "unconfirmed: no network access when this dataset was built (2026-11-17); "
    "the upstream Hugging Face commit SHA of opencompass/AIME2025 could not be "
    "pinned. Raw mirror downloads are retained under results/kimi-k3-aime/raw/ "
    "(see results/kimi-k3-aime/DATASET_SOURCES.md) for audit."
)
AIME_LICENSE = (
    "unconfirmed: upstream Hugging Face dataset-card terms could not be fetched "
    "offline on 2026-11-17 (AIME problems are MAA contest material); verify before "
    "redistribution"
)

# Manifest rows -------------------------------------------------------------
GPQA_SOURCE_ROW = {
    "name": "GPQA Diamond",
    "url": "https://huggingface.co/datasets/Wanfq/gpqa",
    "revision": GPQA_SOURCE_REVISION,
    "license": GPQA_LICENSE,
    "official_metric": "accuracy (letter)",
    "used": GPQA_EXPECTED,
}
GPQA_FILE_ROW = {
    "path": "foundation/knowledge_gpqa_diamond.jsonl",
    "count": GPQA_EXPECTED,
    "sha256": None,  # filled in by build/update-manifest
    "source": "GPQA Diamond",
    "license": GPQA_LICENSE,
    "official_metric": "accuracy (letter)",
}
AIME_SOURCE_ROW = {
    "name": "AIME 2025",
    "url": AIME_URL,
    "revision": None,
    "revision_note": AIME_REVISION_STATUS,
    "license": AIME_LICENSE,
    "official_metric": "pass@1 (integer exact)",
    "used": AIME_EXPECTED,
}
AIME_FILE_ROW = {
    "path": "foundation/math_aime2025.jsonl",
    "count": AIME_EXPECTED,
    "sha256": None,  # filled in by build/update-manifest
    "source": "AIME 2025",
    "license": AIME_LICENSE,
    "official_metric": "pass@1 (integer exact)",
}
ANCHOR_SOURCE_NAMES = {"GPQA Diamond", "AIME 2025"}
ANCHOR_FILE_PATHS = {GPQA_FILE_ROW["path"], AIME_FILE_ROW["path"]}


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------
def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def write_jsonl(path: Path, cases: list[dict]) -> bytes:
    body = "\n".join(json.dumps(c, ensure_ascii=False) for c in cases) + "\n"
    data = body.encode("utf-8")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return data


def flatten(text: object) -> str:
    """Whitespace-normalised option/stem text (case preserved: GPQA has options
    that differ only by `L` vs `l`, e.g. Record recoTJPGUmzAkief)."""
    return re.sub(r"\s+", " ", str(text).strip())


def audit_key(text: object) -> str:
    """Lower-cased comparison key used only for the read-only mirror audit."""
    return flatten(text).lower()


def read_jsonl(path: Path) -> list[dict]:
    rows = []
    for line_no, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("//") or line.startswith("#"):
            continue
        try:
            rows.append(json.loads(line))
        except json.JSONDecodeError as exc:  # pragma: no cover - defensive
            raise SystemExit(f"{path}: bad JSON on line {line_no}: {exc}") from exc
    return rows


# ---------------------------------------------------------------------------
# GPQA Diamond: fetch / load / audit / convert
# ---------------------------------------------------------------------------
def fetch_gpqa_rows(timeout: int = 30) -> list[dict]:
    """Fetch all 198 canonical rows from the HF datasets-server (best effort).

    The datasets-server rows API does not expose a revision selector, so the
    pinned revision is *enforced by audit*: the caller compares the fetched
    Record-ID sequence against the snapshot taken at the pinned revision and
    aborts on drift.
    """
    rows: list[dict] = []
    offset = 0
    while offset < GPQA_EXPECTED:
        query = urllib.parse.urlencode(
            {
                "dataset": GPQA_HF_MIRROR,
                "config": GPQA_HF_CONFIG,
                "split": GPQA_HF_SPLIT,
                "offset": offset,
                "length": 100,
            }
        )
        req = urllib.request.Request(
            f"{DATASETS_SERVER}?{query}",
            headers={"User-Agent": "agent-bench-build-official-anchors/1.0"},
        )
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            payload = json.load(resp)
        page = [entry["row"] for entry in payload.get("rows", [])]
        if not page:
            break
        rows.extend(page)
        offset += len(page)
        if len(page) < 100:
            break
    return rows


def load_gpqa_rows(fetch: bool) -> tuple[list[dict], str]:
    """Return (rows, provenance_note); prefer network when --fetch, else snapshot."""
    if fetch:
        try:
            fetched = fetch_gpqa_rows()
        except Exception as exc:  # noqa: BLE001 - any network/API error -> offline fallback
            print(f"⚠️  HF datasets-server refresh failed ({exc}); falling back to the local snapshot.")
        else:
            if len(fetched) == GPQA_EXPECTED:
                # The rows API has no revision selector: enforce the pinned
                # revision by auditing the fetched Record-ID sequence against the
                # snapshot taken at that revision. Never silently accept drift.
                if GPQA_SNAPSHOT.exists():
                    expected_ids = [r.get("Record ID") for r in json.loads(GPQA_SNAPSHOT.read_text(encoding="utf-8"))]
                    fetched_ids = [r.get("Record ID") for r in fetched]
                    if fetched_ids != expected_ids:
                        raise SystemExit(
                            "GPQA: HF datasets-server content drifted from the pinned revision "
                            f"{GPQA_SOURCE_REVISION} (Record-ID sequence mismatch); refusing to build. "
                            "Refresh the pinned snapshot deliberately before rebuilding."
                        )
                return fetched, f"HF datasets-server {GPQA_HF_MIRROR} ({GPQA_HF_CONFIG}/{GPQA_HF_SPLIT})"
            print(
                f"⚠️  HF datasets-server returned {len(fetched)} rows (expected {GPQA_EXPECTED}); "
                "falling back to the local snapshot."
            )
    if not GPQA_SNAPSHOT.exists():
        raise SystemExit(
            f"missing GPQA snapshot: {GPQA_SNAPSHOT} (run with --fetch to try the network, "
            "or restore datasets_extra/gpqa_canonical_raw.json)"
        )
    return json.loads(GPQA_SNAPSHOT.read_text(encoding="utf-8")), f"local snapshot {GPQA_SNAPSHOT.relative_to(ROOT)}"


def inline_lower_options(question: str) -> dict[str, str]:
    """Parse `a) ...` style option lines (only used by the one legacy-format row)."""
    opts: dict[str, str] = {}
    for line in question.split("\n"):
        m = re.match(r"^([a-d])\)\s*(.+)$", line.strip())
        if m:
            opts[m.group(1)] = m.group(2).strip()
    return opts


def strip_inline_options(question: str) -> str:
    """For the legacy row whose 4 options are embedded as a)-d) inside Question."""
    lines = []
    for line in question.split("\n"):
        if re.match(r"^[a-d]\)\s", line.strip()):
            break
        lines.append(line)
    return "\n".join(lines).strip()


def gpqa_correct_key(row: dict) -> str:
    """Comparison key of a canonical row's correct option (resolves legacy letter row)."""
    correct_raw = audit_key(row["Correct Answer"])
    if len(correct_raw) == 1 and correct_raw.isalpha():
        inline = inline_lower_options(row.get("Question", ""))
        if correct_raw in inline:
            return audit_key(inline[correct_raw])
    return correct_raw


def audit_gpqa(rows: list[dict]) -> list[str]:
    """Deterministic provenance audit against the two independent mirrors.

    Every canonical correct-answer text must appear inside a mirror row whose
    question stem matches the canonical question (the mirrors shuffle options and
    reformat LaTeX, so the check is done on whitespace-normalised option text).
    Returns the per-row correct-answer texts used for the build.
    """
    if len(rows) != GPQA_EXPECTED:
        raise SystemExit(f"GPQA: expected {GPQA_EXPECTED} rows, got {len(rows)}")
    record_ids = [r.get("Record ID") for r in rows]
    if any(not rid for rid in record_ids):
        raise SystemExit("GPQA: rows without a Record ID")
    if len(set(record_ids)) != GPQA_EXPECTED:
        raise SystemExit("GPQA: duplicate Record IDs in snapshot")

    correct_keys = [gpqa_correct_key(r) for r in rows]

    for mirror_path, text_field, label in (
        (GPQA_MIRROR_A, "question", "fingertap/GPQA-Diamond"),
        (GPQA_MIRROR_B, "problem", "hendrydong/gpqa_diamond_mc"),
    ):
        if not mirror_path.exists():
            print(f"⚠️  GPQA cross-check mirror missing: {mirror_path.name}; skipping {label} audit.")
            continue
        mirror = json.loads(mirror_path.read_text(encoding="utf-8"))
        if len(mirror) != GPQA_EXPECTED:
            raise SystemExit(f"GPQA mirror {label}: expected {GPQA_EXPECTED} rows, got {len(mirror)}")
        mirror_keys = [audit_key(m.get(text_field, "")) for m in mirror]
        unchecked = 0
        for row, correct_key in zip(rows, correct_keys):
            question = audit_key(strip_inline_options(row["Question"]))
            probe = question[:80]
            matched = False
            if probe:
                for mirror_text in mirror_keys:
                    if probe in mirror_text:
                        if correct_key in mirror_text:
                            matched = True
                            break
            if not matched:
                unchecked += 1
        if unchecked:
            raise SystemExit(
                f"GPQA cross-check failed: {unchecked}/{GPQA_EXPECTED} canonical correct answers "
                f"not found in mirror {label}"
            )
        print(f"✅ GPQA answer-key cross-check vs {label}: {GPQA_EXPECTED}/{GPQA_EXPECTED} rows corroborated")
    return correct_keys


def build_gpqa_cases(rows: list[dict]) -> list[dict]:
    correct_keys = audit_gpqa(rows)
    cases: list[dict] = []
    for i, (row, correct_key_expected) in enumerate(zip(rows, correct_keys)):
        correct_raw = flatten(row["Correct Answer"])
        distractors = [
            flatten(row["Incorrect Answer 1"]),
            flatten(row["Incorrect Answer 2"]),
            flatten(row["Incorrect Answer 3"]),
        ]
        question = row["Question"].strip()

        # Legacy row: correct answer is a lowercase option letter and the four
        # options live inline in the Question field (exoplanet-density question).
        if len(correct_raw) == 1 and correct_raw.isalpha():
            inline = inline_lower_options(question)
            if correct_raw not in inline or len(inline) != 4:
                raise SystemExit(f"GPQA row {i}: letter answer but cannot resolve inline options")
            correct_text = inline[correct_raw]
            options = [correct_text] + [inline[k] for k in "abcd" if k != correct_raw]
            question = strip_inline_options(question)
        else:
            options = [correct_raw] + distractors
            correct_text = correct_raw

        if len(options) != 4 or any(not o for o in options):
            raise SystemExit(f"GPQA row {i}: option set is not 4 non-empty texts: {options}")
        # Upstream GPQA contains at least one question with a duplicated
        # distractor (Record recZSGUkn56v9kEp1); keep it as published, but the
        # correct option itself must be unique.
        if sum(1 for o in options if flatten(o) == flatten(correct_text)) != 1:
            raise SystemExit(f"GPQA row {i}: correct answer not a unique option: {options}")
        if audit_key(correct_text) != correct_key_expected:
            raise SystemExit(f"GPQA row {i}: resolved correct text drifted from audited key")
        duplicate_distractor = len({flatten(o) for o in options}) < 4

        # Deterministic per-question permutation: order[k] is the index into
        # [correct, inc1, inc2, inc3] placed at position k.
        rng = random.Random(GPQA_SHUFFLE_SEED_BASE + i)
        order = [0, 1, 2, 3]
        rng.shuffle(order)
        shuffled = [options[idx] for idx in order]
        correct_letter = "ABCD"[order.index(0)]

        options_block = "\n".join(f"{'ABCD'[j]}. {shuffled[j]}" for j in range(4))
        prompt = (
            "Answer the following multiple-choice question. Reason carefully, then end your "
            "response with exactly one final line in the form `Final answer: X`, where X is a "
            "single letter A, B, C, or D. Do not write anything after that line.\n\n"
            f"{question}\n\n"
            f"{options_block}"
        )
        if shuffled["ABCD".index(correct_letter)] != correct_text:
            raise SystemExit(f"GPQA row {i}: letter/answer mismatch")

        cases.append(
            {
                "id": f"gpqa_diamond_{i + 1:03d}",
                "name": f"GPQA Diamond #{i + 1}",
                "category": "science",
                "difficulty": "L4",
                "tags": ["gpqa", "gpqa-diamond", "official-anchor", "science"],
                "prompt": prompt,
                "eval_type": "multiple_choice",
                "reference_answer": correct_letter,
                "criteria": None,
                "schema": None,
                "test_code": None,
                "tools": None,
                "max_turns": None,
                "metadata": {
                    "source_dataset": f"{GPQA_UPSTREAM} (GPQA Diamond) via public mirror {GPQA_HF_MIRROR}",
                    "source_revision": GPQA_SOURCE_REVISION,
                    "source_split": GPQA_HF_SPLIT,
                    "license": GPQA_LICENSE,
                    "official_metric": "accuracy (letter)",
                    "official_k3_score": 93.5,
                    "official_setting": "thinking max, temp 1.0, top-p 0.95, no tools",
                    "official_source_url": "https://arxiv.org/html/2607.24653v2#S6.T2",
                    "original_record_id": row.get("Record ID"),
                    "original_high_level_domain": row.get("High-level domain"),
                    "option_shuffle_seed": GPQA_SHUFFLE_SEED_BASE + i,
                    # permutation audit: shuffled position -> index into [correct, inc1, inc2, inc3]
                    "option_permutation": order,
                    "correct_letter": correct_letter,
                    "duplicate_distractor": duplicate_distractor,
                },
            }
        )

    ids = [c["id"] for c in cases]
    if len(cases) != GPQA_EXPECTED or len(set(ids)) != GPQA_EXPECTED:
        raise SystemExit("GPQA: case count / id uniqueness check failed")
    if not all(c["reference_answer"] in "ABCD" for c in cases):
        raise SystemExit("GPQA: non A-D reference answer")
    return cases


# ---------------------------------------------------------------------------
# AIME 2025: load curated join + audit against raw mirrors / build cases
# ---------------------------------------------------------------------------
def _first_int(value: object) -> int | None:
    """Parse the leading integer of a raw mirror answer (e.g. '336^\\circ' -> 336)."""
    if value is None:
        return None
    m = re.match(r"\s*(-?\d+)", str(value))
    return int(m.group(1)) if m else None


def load_aime_curated() -> list[dict]:
    for path in (AIME_CURATED, AIME_RAW_I, AIME_RAW_II, AIME_TIGER):
        if not path.exists():
            raise SystemExit(f"missing AIME source: {path}")
    return read_jsonl(AIME_CURATED)


def audit_aime(rows: list[dict]) -> None:
    """Fail closed unless the 30 curated problems and all cross-checks are consistent."""
    if len(rows) != AIME_EXPECTED:
        raise SystemExit(f"AIME: expected {AIME_EXPECTED} rows, got {len(rows)}")
    raw_i = read_jsonl(AIME_RAW_I)
    raw_ii = read_jsonl(AIME_RAW_II)
    tiger = read_jsonl(AIME_TIGER)
    if not (len(raw_i) == len(raw_ii) == 15 and len(tiger) == 15):
        raise SystemExit(
            f"AIME: raw mirror counts unexpected (I={len(raw_i)}, II={len(raw_ii)}, TIGER={len(tiger)})"
        )

    seen_idx: set[int] = set()
    for pos, row in enumerate(rows, 1):
        idx = row.get("idx")
        if not isinstance(idx, int) or idx != pos:
            raise SystemExit(f"AIME: row {pos} has idx={idx!r}, expected {pos} (ordering is part of the contract)")
        if idx in seen_idx:
            raise SystemExit(f"AIME: duplicate idx {idx}")
        seen_idx.add(idx)

        expected_contest = "AIME 2025 I" if idx <= 15 else "AIME 2025 II"
        if row.get("contest") != expected_contest:
            raise SystemExit(f"AIME idx {idx}: contest={row.get('contest')!r}, expected {expected_contest!r}")
        expected_number = (idx - 1) % 15 + 1
        if row.get("problem_number") != expected_number:
            raise SystemExit(
                f"AIME idx {idx}: problem_number={row.get('problem_number')!r}, expected {expected_number}"
            )

        answer = row.get("answer")
        if isinstance(answer, bool) or not isinstance(answer, int) or not (0 <= answer <= 999):
            raise SystemExit(f"AIME idx {idx}: answer must be an integer in 0..999, got {answer!r}")
        if not str(row.get("question", "")).strip():
            raise SystemExit(f"AIME idx {idx}: empty question")

        crosscheck = row.get("crosscheck") or {}
        for source in ("opencompass", "matharena"):
            value = crosscheck.get(source)
            if value is None:
                raise SystemExit(f"AIME idx {idx}: missing required {source} cross-check")
            if _first_int(value) != answer:
                raise SystemExit(
                    f"AIME idx {idx}: {source} cross-check {value!r} != verified answer {answer}"
                )
        tiger_value = crosscheck.get("tiger_lab")
        if idx <= 15:
            if tiger_value is None or _first_int(tiger_value) != answer:
                raise SystemExit(f"AIME idx {idx}: TIGER-Lab cross-check {tiger_value!r} != answer {answer}")
        elif tiger_value is not None and _first_int(tiger_value) != answer:
            raise SystemExit(f"AIME idx {idx}: TIGER-Lab cross-check {tiger_value!r} != answer {answer}")

        # Raw mirror answers must agree too (AIME I rows 1-15, AIME II rows 16-30).
        raw_row = raw_i[idx - 1] if idx <= 15 else raw_ii[idx - 16]
        if _first_int(raw_row.get("answer")) != answer:
            raise SystemExit(
                f"AIME idx {idx}: raw mirror answer {raw_row.get('answer')!r} != verified answer {answer}"
            )

    # TIGER-Lab only covers AIME 2025 I; its row order must match rows 1..15.
    for j, tiger_row in enumerate(tiger, 1):
        if _first_int(tiger_row.get("answer")) != rows[j - 1]["answer"]:
            raise SystemExit(f"AIME idx {j}: raw TIGER-Lab answer mismatch")


def build_aime_cases(rows: list[dict]) -> list[dict]:
    audit_aime(rows)
    cases: list[dict] = []
    for pos, row in enumerate(rows, 1):
        question = str(row["question"]).strip()
        contest = row["contest"]
        answer = int(row["answer"])
        prompt = f"{question}\n\n{AIME_INSTRUCTION}"
        if not prompt.endswith("#### <integer>"):
            raise SystemExit(f"AIME idx {pos}: prompt does not end with the #### marker line")
        cases.append(
            {
                "id": f"aime2025_{pos:03d}",
                "name": f"AIME 2025 {contest.split()[-1]} #{row['problem_number']}",
                "category": "math_logic",
                "difficulty": "L5",
                "tags": ["aime", "aime-2025", "official-anchor", "math"],
                "prompt": prompt,
                "eval_type": "numeric",
                "reference_answer": str(answer),
                "criteria": None,
                "schema": None,
                "test_code": None,
                "tools": None,
                "max_turns": None,
                "metadata": {
                    "source_dataset": (
                        "opencompass/AIME2025 (AIME 2025 I + II); problem text from "
                        "MathArena/aime_2025; answers cross-checked against "
                        "opencompass/AIME2025, MathArena/aime_2025 and TIGER-Lab/AIME25"
                    ),
                    "source_url": AIME_URL,
                    "source_revision": None,
                    "source_revision_status": AIME_REVISION_STATUS,
                    "license": AIME_LICENSE,
                    "official_metric": "pass@1 (integer exact)",
                    "official_k3_score": None,
                    "official_note": (
                        "Moonshot publishes no AIME 2025 score for Kimi K3; this benchmark has "
                        "no official K3 anchor. Do not compare against a fabricated number."
                    ),
                    "contest": contest,
                    "problem_number": row["problem_number"],
                    "problem_idx": pos,
                    "topic": row.get("topic"),
                    "answer_range": "0-999 integer",
                    "answer_cross_check": row.get("crosscheck"),
                    "curated_source": "results/kimi-k3-aime/aime2025_verified.jsonl",
                    "raw_mirrors": [
                        "results/kimi-k3-aime/raw/aime2025-I.jsonl",
                        "results/kimi-k3-aime/raw/aime2025-II.jsonl",
                        "results/kimi-k3-aime/raw/crosscheck_tiger.jsonl",
                    ],
                },
            }
        )

    ids = [c["id"] for c in cases]
    if len(cases) != AIME_EXPECTED or len(set(ids)) != AIME_EXPECTED:
        raise SystemExit("AIME: case count / id uniqueness check failed")
    return cases


# ---------------------------------------------------------------------------
# Build / check / manifest
# ---------------------------------------------------------------------------
def build_all(fetch: bool) -> dict[str, dict]:
    print("Building official-anchor datasets (deterministic; offline by default).")
    gpqa_rows, gpqa_provenance = load_gpqa_rows(fetch)
    gpqa_cases = build_gpqa_cases(gpqa_rows)
    aime_rows = load_aime_curated()
    aime_cases = build_aime_cases(aime_rows)
    letters = {L: sum(1 for c in gpqa_cases if c["reference_answer"] == L) for L in "ABCD"}
    print(f"  GPQA Diamond: {len(gpqa_cases)} cases from {gpqa_provenance}; correct letters {letters}")
    print(f"  AIME 2025:    {len(aime_cases)} cases from {AIME_CURATED.relative_to(ROOT)}")
    return {"gpqa": {"cases": gpqa_cases, "path": GPQA_OUT}, "aime": {"cases": aime_cases, "path": AIME_OUT}}


def write_outputs(bundle: dict[str, dict]) -> None:
    gpqa_bytes = write_jsonl(GPQA_OUT, bundle["gpqa"]["cases"])
    aime_bytes = write_jsonl(AIME_OUT, bundle["aime"]["cases"])
    print(f"  wrote {GPQA_OUT.relative_to(ROOT)} ({len(gpqa_bytes)} bytes)")
    print(f"  wrote {AIME_OUT.relative_to(ROOT)} ({len(aime_bytes)} bytes)")


def check_outputs(fetch: bool) -> int:
    bundle = build_all(fetch)
    stale = 0
    for key, expected_path in (("gpqa", GPQA_OUT), ("aime", AIME_OUT)):
        expected = (
            "\n".join(json.dumps(c, ensure_ascii=False) for c in bundle[key]["cases"]) + "\n"
        ).encode("utf-8")
        if not expected_path.exists():
            print(f"❌ missing {expected_path.relative_to(ROOT)}")
            stale += 1
        elif expected_path.read_bytes() != expected:
            print(f"❌ stale {expected_path.relative_to(ROOT)} (run without --check to rebuild)")
            stale += 1
        else:
            print(f"✅ up to date: {expected_path.relative_to(ROOT)}")
    if MANIFEST.exists():
        manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
        by_path = {row.get("path"): row for row in manifest.get("files", [])}
        for row in (GPQA_FILE_ROW, AIME_FILE_ROW):
            path = DATASETS / row["path"]
            on_disk = by_path.get(row["path"])
            if on_disk is None:
                print(f"❌ MANIFEST missing files row: {row['path']}")
                stale += 1
            elif path.exists() and (
                on_disk.get("count") != len(path.read_text(encoding="utf-8").splitlines())
                or on_disk.get("sha256") != sha256_file(path)
            ):
                print(f"❌ MANIFEST stale count/sha256 for {row['path']} (run with --update-manifest)")
                stale += 1
            else:
                print(f"✅ MANIFEST up to date: {row['path']}")
    return 1 if stale else 0


def update_manifest() -> None:
    if not MANIFEST.exists():
        raise SystemExit(f"missing manifest: {MANIFEST}")
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    counts = {
        GPQA_FILE_ROW["path"]: (GPQA_OUT, GPQA_EXPECTED),
        AIME_FILE_ROW["path"]: (AIME_OUT, AIME_EXPECTED),
    }
    for row, (path, expected_count) in zip((GPQA_FILE_ROW, AIME_FILE_ROW), counts.values()):
        if not path.exists():
            raise SystemExit(f"cannot update manifest: missing {path}")
        count = sum(1 for line in path.read_text(encoding="utf-8").splitlines() if line.strip())
        if count != expected_count:
            raise SystemExit(f"{path}: expected {expected_count} cases, counted {count}")
        row["count"] = count
        row["sha256"] = sha256_file(path)

    manifest["schema_version"] = 2
    manifest["suite"] = "agent-bench-v3-public"
    manifest["generated_at"] = datetime.now(timezone.utc).isoformat()

    sources = [s for s in manifest.get("sources", []) if s.get("name") not in ANCHOR_SOURCE_NAMES]
    sources.extend([GPQA_SOURCE_ROW, AIME_SOURCE_ROW])
    manifest["sources"] = sources

    files = [f for f in manifest.get("files", []) if f.get("path") not in ANCHOR_FILE_PATHS]
    files.extend([GPQA_FILE_ROW, AIME_FILE_ROW])
    manifest["files"] = files

    MANIFEST.write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
    total = sum(f["count"] for f in manifest["files"])
    print(
        f"  updated {MANIFEST.relative_to(ROOT)}: suite={manifest['suite']}, "
        f"generated_at={manifest['generated_at']}, {len(manifest['files'])} files / {total} cases"
    )
    print(f"  + sources: {GPQA_SOURCE_ROW['name']} ({GPQA_EXPECTED}), {AIME_SOURCE_ROW['name']} ({AIME_EXPECTED})")
    print(f"  + files:   {GPQA_FILE_ROW['path']} sha256={GPQA_FILE_ROW['sha256']}")
    print(f"             {AIME_FILE_ROW['path']} sha256={AIME_FILE_ROW['sha256']}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Build the GPQA Diamond + AIME 2025 official-anchor datasets.",
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--fetch",
        action="store_true",
        help="try refreshing GPQA rows from the HF datasets-server first (audited against the "
        "pinned snapshot; falls back to the snapshot on any network/API failure)",
    )
    parser.add_argument(
        "--update-manifest",
        action="store_true",
        help="after building, refresh the two anchor rows in datasets/MANIFEST.json "
        "(counts + sha256 + suite/generated_at)",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="do not write; verify the on-disk JSONL and MANIFEST rows match a fresh deterministic build",
    )
    args = parser.parse_args(argv)

    if args.check:
        return check_outputs(args.fetch)

    bundle = build_all(args.fetch)
    write_outputs(bundle)
    if args.update_manifest:
        update_manifest()
    else:
        print("  (MANIFEST not touched; pass --update-manifest to refresh counts/sha256)")
    print("Done.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
