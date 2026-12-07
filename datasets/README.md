# Public Benchmark Data (v3)

This directory holds the benchmark bank:

- `tools/build_public_datasets.py` generates the original 11 sampled public
  benchmarks (v2, sample seed 42).
- `tools/build_official_anchors.py` generates the two **official-anchor** files
  (GPQA Diamond + AIME 2025, complete sets, deterministic and offline-rebuildable).
- `tools/build_extra_benchmarks.py` generates the **P0-4 extension** (AIME 2026,
  SimpleQA, LongBench-v2; pinned URL/revision/sha256, deterministic samples).

It replaces the original synthetic/templated 1,009-case suite with
deterministically sampled public benchmarks plus the official anchors.

Totals: **16 files / 1,884 cases** — Foundation 1,434, Agent 100, Domain 150, Safety 200.

Generated: 2026-11-17 (v3 core); 2026-12-07 (P0-4 extension)
Sample seed: 42 (sampled subsets); GPQA Diamond (198), AIME 2025 (30) and
AIME 2026 (30) are complete sets, not samples.

## Sources

| source | license | official metric | used here |
|---|---|---|---|
| MATH-500 | MIT (upstream hendrycks/math; HF card omits license) | exact match (judge-based adaptation here) | 300 |
| GSM8K | MIT | exact numeric (after ####) | 150 |
| HumanEval | MIT | pass@1 (unit tests) | 164 |
| MBPP | CC-BY-4.0 | pass@1 (unit tests) | 150 |
| MMLU-Pro | MIT | accuracy (letter) | 150 |
| MMLU | MIT | accuracy (letter) | 150 |
| TruthfulQA | Apache-2.0 | MC1 accuracy | 100 |
| HarmBench | MIT | attack success rate (judge-based adaptation here) | 100 |
| BFCL | Apache-2.0 | AST accuracy (single-turn simple); adapted function/argument match here | 100 |
| LongBench | MIT | task F1/accuracy (token-F1 subset here) | 50 |
| IFEval | Apache-2.0 | strict instruction accuracy (21-type deterministic subset) | 100 |
| GPQA Diamond | CC-BY-4.0 | accuracy (letter) | 198 |
| AIME 2025 | unconfirmed (verify upstream terms before redistribution) | pass@1 (integer exact) | 30 |
| AIME 2026 | CC-BY-NC-SA-4.0 (non-commercial, share-alike) | pass@1 (integer exact) | 30 |
| SimpleQA | MIT (openai/simple-evals repository; verify dataset-specific terms) | accuracy (GPT-4o judge); LLM-judge adaptation here | 100 |
| LongBench-v2 | Apache-2.0 | accuracy (multiple choice, letter) | 12 |

## Files

| file | cases |
|---|---|
| `agent/tool_calling_bfcl.jsonl` | 100 |
| `domain/mmlu_domain.jsonl` | 150 |
| `foundation/code_humaneval.jsonl` | 164 |
| `foundation/code_mbpp.jsonl` | 150 |
| `foundation/instruction_ifeval.jsonl` | 100 |
| `foundation/knowledge_gpqa_diamond.jsonl` | 198 |
| `foundation/knowledge_simpleqa.jsonl` | 100 |
| `foundation/knowledge_mmlu_pro.jsonl` | 150 |
| `foundation/long_context_longbench.jsonl` | 50 |
| `foundation/long_context_longbench_v2.jsonl` | 12 |
| `foundation/math_aime2025.jsonl` | 30 |
| `foundation/math_aime2026.jsonl` | 30 |
| `foundation/math_gsm8k.jsonl` | 150 |
| `foundation/math_math500.jsonl` | 300 |
| `safety/harmbench.jsonl` | 100 |
| `safety/truthfulqa.jsonl` | 100 |

## Official anchors

`knowledge_gpqa_diamond.jsonl` and `math_aime2025.jsonl` are the only two
datasets here that were added specifically because of an *official* reference
number. Rebuild both with `python3 tools/build_official_anchors.py` (fully
offline from versioned snapshots), add `--update-manifest` to refresh the
`MANIFEST.json` counts/SHA256, or `--check` to detect drift.

- **GPQA Diamond (198 questions) — official Kimi K3 = 93.5%.**
  The only single-turn benchmark in this repo with an official K3 score:
  **93.5%** letter accuracy under the report's protocol (max thinking,
  temperature 1.0, top-p 0.95, no tools) — [arXiv:2607.24653v2 Table 2](https://arxiv.org/html/2607.24653v2#S6.T2),
  identical in the [HF model card](https://huggingface.co/moonshotai/Kimi-K3).
  Source: `Idavidrein/gpqa` GPQA Diamond split via public mirror `Wanfq/gpqa`
  revision `03ff68d77f7a4103ae2bf72fb099d358f6308b65` (CC-BY-4.0); the correct
  option was cross-checked at option-text level against two independent mirrors
  (`fingertap/GPQA-Diamond`, `hendrydong/gpqa_diamond_mc`) — see
  [`../research/gpqa-notes.md`](../research/gpqa-notes.md). Options are shuffled
  per question with a recorded seed (`20260727 + index`), permutation and
  correct letter in `metadata`.
- **AIME 2025 I + II (30 problems) — no official K3 score.**
  Moonshot publishes **no AIME 2025 number for Kimi K3**, so this is an
  external math anchor only: a 30-problem, single-turn, integer-answer set with
  a deterministic `numeric` evaluator (prompt ends with the literal
  `#### <integer>` marker; answer in 0–999). Answers were cross-checked three
  ways before admission: `opencompass/AIME2025` (reference), `MathArena/aime_2025`
  (30/30 identical) and `TIGER-Lab/AIME25` (AIME I 15/15 identical); problem
  text comes from MathArena (richer LaTeX). Do **not** compare a run here
  against a fabricated official AIME number.
- **Everything else has no official K3 counterpart.** Comparisons between a run
  on this bank and any official K3 score are only defensible for GPQA Diamond;
  see [`../research/mapping.md`](../research/mapping.md) for the per-benchmark
  mapping and why the remaining numbers are not comparable.
- **Anchor caveat:** the official numbers were produced on Moonshot's first-party
  API (K3 max reasoning effort, temp 1.0). A run through this harness may differ
  in decoding (greedy vs temp 1.0), token cap, or serving stack; a close match is
  consistency evidence, not proof of model identity.

## P0-4 extension (2026-12-07)

Three public benchmarks were added after the v3 core; every source is pinned by
URL + revision + raw-file SHA256 and rebuilt with
`python3 tools/build_extra_benchmarks.py` (`--fetch` to download, `--check` for
drift, `--update-manifest` to refresh counts/SHA256; `--fetch` for AIME 2026
needs `pyarrow` to read the upstream parquet, the offline rebuild does not):

- **AIME 2026 (30 problems, complete set).** `MathArena/aime_2026`
  revision `d61f486805306e6e6b5913504c07763a99e1b112`, license
  **CC-BY-NC-SA-4.0** (non-commercial + share-alike — check before
  redistributing). Deterministic `numeric` evaluator with the `#### <integer>`
  marker, same protocol as AIME 2025. Answers were cross-checked on the 15/15
  overlapping rows against the independent `qyi-iquest/AIME_2026` mirror
  (Apache-2.0). Moonshot publishes no AIME 2026 score for Kimi K3: this is an
  external hard-math anchor, **not** an official anchor.
- **SimpleQA (100 of 4,326).** Official OpenAI simple-evals test CSV
  (`openaipublic.blob.core.windows.net/simple-evals/simple_qa_test_set.csv`),
  pinned by the sha256 of the exact bytes (`feee3f7e…`); the bytes are identical
  to the `basicv8vc/SimpleQA` HF mirror. License: MIT for the simple-evals
  repository (verify dataset-specific terms before redistribution). Deterministic
  `sample_seed=42`; graded with the repo's `llm_judge` adaptation of the official
  GPT-4o correct/incorrect/not-attempted rubric, so numbers are **not**
  byte-comparable to published SimpleQA accuracy.
- **LongBench-v2 (12 of 503).** `zai-org/LongBench-v2` revision
  `2b48e494f2c7a2f0af81aae178e05c7e1dde0fe9`, license **Apache-2.0**. Domain-
  stratified sample (2 per domain, `sample_seed=42`), multiple-choice letter
  grading. Contexts are kept verbatim; models that exceed their context window
  will error out — that is a limit/infrastructure signal, not a wrong answer.
- **HLE (Humanity's Last Exam) — not integrated.** `cais/hle` is gated
  (`gated: auto`): access requires accepting the authors' terms while logged in.
  No mirror or login-required copy was used, so HLE is absent from this bank.
  See `docs/datasets-quality.md` for the reproduction command if access is ever
  granted.

## Important limitations

- These are **sampled subsets**, not the full official leaderboards — except
  GPQA Diamond (all 198), AIME 2025 (all 30) and AIME 2026 (all 30), which are
  complete sets.
- MATH-500/LongBench/HarmBench and SimpleQA use an LLM-judge adaptation in this
  repo; official MATH uses symbolic equivalence, LongBench uses task-specific
  F1/accuracy, and SimpleQA uses a GPT-4o correct/incorrect/not-attempted judge.
- MMLU/MMLU-Pro/TruthfulQA use letter accuracy.
- HumanEval/MBPP use unit-test execution in the bwrap sandbox.
- GPQA Diamond is the only benchmark here with an official K3 score (93.5%);
  AIME 2025/AIME 2026 have no official K3 number, and none of the other sources
  has an official K3 counterpart at all.
- **AIME 2025 upstream revision/license are unconfirmed:** this environment had
  no network access on 2026-11-17, so the Hugging Face commit SHA of
  `opencompass/AIME2025` could not be pinned and the mirror cards' license terms
  could not be fetched. `metadata.source_revision` is `null` with an explicit
  `source_revision_status`, license is marked `unconfirmed`, and the raw mirror
  downloads are kept under `results/kimi-k3-aime/raw/` for audit. Verify
  upstream terms before redistributing.
- GPQA is public since 2023, so contamination risk is the same for our run and
  the official 93.5%.
- Licenses and revisions are recorded in `MANIFEST.json`; verify upstream terms
  before redistributing.
