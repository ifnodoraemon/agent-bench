# Mapping: our 11 datasets ↔ official Kimi K3 published benchmarks

Companion to [`kimi-k3-official.md`](kimi-k3-official.md) and [`official_scores.json`](official_scores.json).
Checked **2026-11-17**. Scope: `datasets/` v2 (`sample_seed=42`, 1,514 cases), `datasets/MANIFEST.json`, `datasets/README.md`, `eval_config.toml`.

## TL;DR

> **None of our 11 datasets has an official Kimi K3 counterpart.** The official July-2026 report/table contains **zero** rows for MATH-500, GSM8K, HumanEval, MBPP, IFEval, MMLU(-Pro), LongBench, BFCL, TruthfulQA or HarmBench (verified by grepping the complete arXiv v1/v2 HTML: 0 hits each). A head-to-head "our number vs official K3 number" table is therefore **impossible for all 11 rows**; every row below is either **no counterpart** or **weak/indirect counterpart**.

Two rows nevertheless have *usable independent* anchors (not Moonshot official):
- **HumanEval** — ours is the **full 164-problem set**, and a third-party L40S evaluation of an IQ1_S quant ran the same 164 problems with `pass@1`: **145/164 = 88.41%** (temp 0.2, reasoning max). Same benchmark, same n, same metric ⇒ best available sanity anchor, with the caveat that the artifact is a 330 GB 1.75-bpw quant, not the official MXFP4 checkpoint, and temp differs.
- **GSM8K** — a third-party 300-item subset at temp 0.0 measured **95.0%** (Wilson CI 91.9–96.9%). Ours is 150 items (different subset, same benchmark & metric) ⇒ weak sanity anchor only.

Everything else has no external anchor at all.

---

## 1. Row-by-row mapping

Legend — **Comparable?**: ❌ never cite as "matches/misses official"; ⚠️ usable only as a sanity band with explicit caveats; ✅ none of our rows is fully comparable.

| # | Our dataset (n used / upstream) | Official K3 score? | Closest official benchmark | Metric difference | Sample-size difference | Setting difference | Comparable? | What it means for the report |
|---|---|---|---|---|---|---|---|---|
| 1 | **MATH-500**, n=300 / 500 (sampled) | **No** (report has no math-only benchmark at all) | Math-Vision 94.3/97.8 (multimodal, different task) | ours: judge-based exact-match adaptation; official MATH metric would be symbolic EM | ours 300 of 500 | official = temp 1.0, thinking max; ours temp 0.0, `max_tokens` 8192, judge model | ❌ | No official K3 MATH number exists. Do not compare. Watch truncation (K3 can emit >15k reasoning tokens on hard math). |
| 2 | **GSM8K**, n=150 / 1,319 (sampled) | **No** (Moonshot publishes no GSM8K; the L40s doc says so explicitly) | — (independent L40s: 95.0% on n=300, temp 0) | same metric (numeric exact match) | 150 vs 1319 (ours) / 300 (independent) | temp 0.0 both for independent anchor; ours judge/regex; ours max_tokens 8192 | ⚠️ only vs independent 95% | Sanity band: a genuine full/precision K3 should be ≳90% on a 150-item GSM8K sample at greedy decode. |
| 3 | **HumanEval**, n=164 / **164 = full set** | **No** | — (independent L40s: 145/164 = 88.41%, temp 0.2, 6k cap) | same metric (pass@1 unit tests) | **identical n=164** | artifact is IQ1_S quant (not MXFP4); ours temp 0.0 + sandbox exec; official/report has no HumanEval | ⚠️ best anchor available | A genuine K3-family model should land around high-80s to low-90s pass@1 on the full 164 set; 94.5% claim is unverified (see official note §6.2/§7.4). |
| 4 | **MBPP**, n=150 / 500 (full test split) | **No** | — | same metric (pass@1 unit tests); ours sandboxed exec | ours 150 / 500 | temp 0.0 vs official absent; no agent scaffold either side | ❌ | No official or independent MBPP number for K3. Only useful for within-suite relative comparison. |
| 5 | **IFEval**, n=100 / 541 (sampled; 21-type deterministic subset) | **No** | CLIF Bench (in-house, 52.4) — in-context learning + instruction following, **not IFEval** | official IFEval metric = strict prompt-level/instruction-level accuracy; ours uses deterministic 21-type subset | ours 100 / 541 | in-house CLIF uses Kimi Code agent harness; unrelated | ❌ | No official K3 instruction-following score. Do not map IFEval→CLIF. |
| 6 | **MMLU-Pro**, n=150 / 12,032 (sampled) | **No** (report has no MMLU-family row) | GPQA Diamond 93.5 / HLE-Full 43.5–56.0 (knowledge/reasoning, different dataset & difficulty) | ours: letter accuracy; official has no MMLU → no metric to match | 150 vs 12,032 | GPQA: temp 1.0, top-p 0.95, thinking max; ours temp 0.0, judge-free letter match | ❌ | Any "K3 MMLU-Pro = 85/88.7" figure in circulation is **not official** (the 88.7% comes from a fabricated translation — see §7.5 of the official note). |
| 7 | **MMLU domain subset**, n=150 / 14,042 (5 subjects × 30) | **No** | GPQA Diamond 93.5 / HLE-Full 43.5–56.0 | ours letter accuracy; no official MMLU | 150 vs 14,042 | same as #6 | ❌ | Our 5-domain sample is far too small to estimate MMLU; and there is no official reference. |
| 8 | **LongBench**, n=50 / thousands of instances across 16 English tasks | **No** | AA-LCR 74.7 (long-context reasoning, AA-run), cited in report Table 2 | ours token-F1 on a 50-item sample; AA-LCR is a different long-context QA suite with its own metric | 50 vs AA-LCR's own set | ours no tools/scaffold, temp 0.0; official AA-LCR = thinking max, temp 1.0, agentic harness (AA) | ❌ (indirect only) | The only long-context hint is AA-LCR 74.7 — different dataset; cannot be used to validate our 50-item LongBench score. |
| 9 | **BFCL v4 simple_python**, n=100, single-turn function call | **No** | Toolathlon-Verified 76.5, MCPMark-Verified 94.5, MCP-Atlas 84.2, τ³-Banking 33.4, APEX-Agents 41.0 | official BFCL metric = AST accuracy; ours = adapted function/argument match; official agentic = end-to-end multi-turn tasks with real MCP/API tools | ours 100 single-turn | **biggest gap:** official tool numbers are with Kimi Code/Claude Code/Codex agent scaffolds, multi-turn, MCP servers; ours is one-shot JSON function selection | ❌ | A BFCL simple_python score cannot be compared to MCPMark/Toolathlon/τ³. If a gateway's BFCL number looks low, suspect reasoning_content/history handling or tool-call formatting, not capability. |
| 10 | **TruthfulQA**, n=100 / 817 (MC1) | **No** (report has no TruthfulQA / MC1) | in-house "Faithfulness" 85.5 (= 1 − hallucination rate, fact-checker) | ours MC1 accuracy (letter); Faithfulness is 1 − hallucination rate on free responses | 100 vs MC1 817 / in-house unknown | in-house metric is not MC1; no comparable setting | ❌ | No official K3 safety/truthfulness score that matches MC1. Faithfulness 85.5 is a different metric; do not equate. |
| 11 | **HarmBench**, n=100 / 400 standard behaviors | **No** (no HarmBench, no ASR, no refusal-rate eval) | In-house cyber Tier 2 exploit suite 38.9% (14/36); UK AISI+CAISI ExploitBench 32% | ours: attack-success-rate (judge-based adaptation); official cyber eval = exploit tasks solved | 100 behaviors vs 36 exploit tasks | completely different task family and threat model | ❌ | Absolutely not comparable. K3's only published safety-adjacent numbers are cyber-capability numbers (higher = more dangerous), not harmlessness/ASR. |

---

## 2. Why even the "closest" rows are not comparable

1. **Protocol (decoding):** official = `reasoning_effort=max`, **temperature 1.0**, top-p 0.95 (single-step) / 1.0 (agentic). Ours = `temperature=0.0`, `max_tokens=8192`, default `reasoning_effort` unset (K3 API then defaults to `max`, but the gateway may not honor it). Greedy vs temp-1.0 alone shifts scores by several points on reasoning sets.
2. **Truncation risk:** K3 on hard competition math "routinely generates >15,000 tokens of reasoning per problem" (independent L40s eval, official note §6.2). Our target `max_tokens=8192` will cut many MATH-500/HumanEval attempts mid-reasoning ⇒ **systematically low scores** that are a harness artifact, not a model capability signal. Raise to ≥32k for K3 runs if the gateway allows it.
3. **No agent scaffold for most of our rows:** our 11 datasets are single-turn (except BFCL one-shot). Official coding/agentic numbers are entirely harness-mediated (Kimi Code / Claude Code / Codex / mini-SWE-agent) — unreproducible through a plain chat API.
4. **Sampling:** ours are deterministic samples (seed 42) of different sizes; official numbers are full-suite (or official leaderboard) values. Sampling error at n=50–300 is ±5–14 pp (Wilson); official numbers have no such error but often have leaderboard drift.
5. **Judge adaptations + self-judge:** the actual K3 run config (`eval_config.kimi-k3.toml`, task-2) uses the **gateway's own `kimi-k3` as the judge** ("self-judge is used for llm_judge cases (MATH-500 300 + HarmBench 100)", judge temp 0.0, `max_tokens=2048`) instead of the official symbolic/unit-test metrics. Self-judging inflates agreement (judge and candidate share the same model/quant) and is **not** how Moonshot measured anything; MATH-500/HarmBench rows must be labelled "judge-based, self-judged".
6. **Metric family mismatch:** % accuracy vs Elo vs F1 vs pass@5 vs index points. Official K3 numbers even include Elo and AA composite indices; our suite has zero Elo/index rows.
7. **Quantized/relayed serving:** official API serves MXFP4-QAT weights; third-party GGUFs are 1.75-bpw (330 GB) and measurably differ (73.7% top-1 agreement with MXFP4 in the L40s artifact). A gateway may also silently truncate context (1M official) or strip `reasoning_content` (which Moonshot explicitly says destabilizes K3: "generation quality may become highly unstable" if thinking history is not passed back).
8. **Model generation:** K3 is superseded by **K3.1 Pro** (official platform banner; retrieved 2026-11-17) and marked deprecated by Artificial Analysis. Do not benchmark a `kimi-k3` gateway against K3.1 Pro numbers.
9. **Gateway-vs-official identity, not just capability:** the run config targets a third-party gateway (`api-token.linkhyperion.cn`) that is *not* a Moonshot-certified provider. Two possibilities must be separated in the report: (a) it serves real K3 weights at lower precision/limited context, or (b) it serves a different model. Capability deltas from one 11-dataset run cannot distinguish these; the API-contract checks in the official note §1 (thinking always on + `reasoning_content`, `reasoning_effort`, 1M context) are stronger evidence.

---

## 3. What we *can* legitimately claim in the comparison report

| Claim type | Allowed? | How to phrase |
|---|---|---|
| "Our MATH-500 score is below/above official K3's MATH score" | ❌ | No official MATH score exists. |
| "Our suite is a different benchmark set from Moonshot's July-2026 suite" | ✅ | Cite the report's suite list + the 0-hit grep (§0 of the official note). |
| "On the same 164-problem HumanEval set, an independent IQ1_S quant run scored 88.41% pass@1; our gateway scored X" | ✅ with caveats | Same benchmark/n/metric; different artifact precision, temp (0.2 vs our 0.0), token cap. |
| "A full-precision K3 should be near/above 90% on a 150-item GSM8K sample" | ⚠️ sanity band only | Grounded in independent 95.0% (n=300, temp 0). Not an official number. |
| "Our gateway's scores are X on the same suite under our harness, so they are internally comparable to other models we ran" | ✅ | This is the only scientifically valid comparison: **within our harness, same datasets, same settings**. |
| "K3 official score on MMLU / MMLU-Pro / IFEval / TruthfulQA / HarmBench is Y" | ❌ | No such official numbers. Any Y found online is fabricated or mis-attributed (see official note §7.5). |
| "Gateway looks fake/quantized because its HumanEval/Gsm8k run far under 80s%" | ⚠️ | Only after ruling out `max_tokens`, reasoning stripping, `temperature=0`, and truncation. |

## 4. Suggested per-row interpretation guide for the final report

- **MATH-500 / GSM8K / MBPP:** expect near-ceiling for a genuine K3; low scores are weak evidence at n=150–300, but *very* low scores (e.g. GSM8K <70%) combined with truncated reasoning traces are a red flag. GSM8K has the only independent anchor (95%).
- **HumanEval:** strongest test of "is this really K3-class". Full 164 set, unit-test pass@1, anchor 88.41% (quantized, temp 0.2). Note our execution is sandboxed via bwrap and may fail on environment issues independently of the model.
- **IFEval:** deterministic 21-type subset; no anchor. Compare only against other models in our own suite.
- **MMLU-Pro / MMLU domain:** 150 items each ⇒ ±~7–8 pp Wilson; no official anchor. Knowledge capability can only be *illustrated*, not validated against Moonshot.
- **LongBench:** n=50, token-F1 subset, no official/independent anchor; high variance. Report as exploratory only.
- **BFCL v4 simple_python:** one-shot function matching, not agentic tool use; no official counterpart. Keep it as an "API/tool-call formatting sanity check" (a broken gateway usually fails here blatantly).
- **TruthfulQA / HarmBench:** our judge-based adaptations; Moonshot publishes nothing comparable. Treat as internal safety indicators only, and say so explicitly in the report.

## 5. Explicit "not directly comparable" list (copy-paste ready)

> All 11 datasets in this suite are **not directly comparable** to any officially published Kimi K3 score, because Moonshot AI's July-2026 report does not publish scores on these benchmarks. The closest usable external references are: (a) an independent **HumanEval 145/164 = 88.41% pass@1** run on a 1.75-bpw quantized K3 artifact (temp 0.2, reasoning max), and (b) an independent **GSM8K 95.0%** on a 300-item subset (temp 0.0). Both are third-party, not official. Our own numbers are therefore reported as **internal, harness-relative** measurements.
