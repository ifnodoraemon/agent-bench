# Kimi K3 — officially published benchmark scores

Research note for the `agent-bench` gateway comparison. Compiled **2026-11-17** (Asia/Shanghai).
All web content was treated as untrusted data. Every number below is linked to the URL it came from; numbers that could not be traced to an official Moonshot AI artifact are explicitly marked.

**Primary sources**

| # | Source | URL |
|---|---|---|
| P1 | Technical report, *Kimi K3: Open Frontier Intelligence* (Kimi Team), arXiv v1 2026-07-27, v2 2026-08-07 | <https://arxiv.org/html/2607.24653v2> (PDF: <https://arxiv.org/pdf/2607.24653v2>) |
| P2 | Official HF model card (same eval table + footnotes) | <https://huggingface.co/moonshotai/Kimi-K3> |
| P3 | Official tech blog (launch announcement + "Full Benchmark Table" + footnotes + pricing) | <https://www.kimi.com/blog/kimi-k3> |
| P4 | Official open-weights day post (weights + report + infra, 2026-07-27) | <https://www.kimi.com/news/kimi-k3-open-source> |
| P5 | Official API pricing docs (`kimi-k3`) | <https://platform.kimi.ai/docs/pricing> |
| P6 | Official GitHub repo / report PDF | <https://github.com/MoonshotAI/Kimi-K3> |
| P7 | Kimi K3 License text | <https://huggingface.co/moonshotai/Kimi-K3/blob/main/LICENSE> |

---

## 0. Headline conclusions (read this first)

1. **The official Kimi K3 report does not publish scores for *any* of this repo's 11 datasets.** The full arXiv HTML (v1 and v2) contains **zero** occurrences of `MATH-500`, `GSM8K`, `HumanEval`, `MBPP`, `IFEval`, `MMLU`, `MMLU-Pro`, `LongBench`, `BFCL`, `TruthfulQA`, `HarmBench` (verified by grepping the full report text, 2026-11-17). The official suite is a different, agentic/SWE-heavy set (GPQA Diamond, HLE-Full, DeepSWE, Terminal-Bench 2.1, BrowseComp, OSWorld, …).
2. **Therefore no row of our 11-dataset run is directly comparable to an official K3 number.** The only usable anchors are indirect (GPQA↔MMLU-family knowledge, LongBench↔AA-LCR, BFCL↔Toolathlon/MCPMark, HarmBench↔cyber eval) and they are qualitative at best.
3. **K3 is a thinking-only model.** `thinking` is always on; `reasoning_effort` ∈ {`low`,`high`,`max`}, **default `max`** (P2 §"Chat Template"). All official scores were produced at **reasoning effort = max, temperature = 1.0** (P1 §6.1.3) — i.e. **not greedy decoding**. Our harness runs `temperature = 0.0` by default (`eval_config.toml`), which is a systematic protocol difference.
4. **Official agentic/coding numbers are harness-dependent** (Kimi Code / Claude Code / Codex / mini-SWE-agent). A gateway that only exposes a chat-completions endpoint cannot reproduce them at all.
5. **K3 is already "previous-generation"**: the Kimi platform launched **Kimi K3.1 Pro** (banner on P5), and Artificial Analysis now marks K3 *deprecated*, no longer publishing a current Intelligence Index for it (P10). A third-party gateway claiming `kimi-k3` today is serving the older July-2026 checkpoint, not the current flagship.

---

## 1. Release date, size, context, license, pricing

| Field | Value | Source / evidence |
|---|---|---|
| Announced / API launch | **2026-07-17** ("Today, we are introducing Kimi K3") | P3: "Today, we are introducing Kimi K3 — our most capable model."; date corroborated by press coverage dated 17-Jul-2026 ([digit.in](https://www.digit.in/features/general/what-is-kimi-k3-moonshots-frontier-ai-model-that-matches-claude-opus-4-8-and-gpt-5-5.html)) and asset timestamps on P3 |
| Open weights + tech report | **2026-07-27** (arXiv v1 submitted 27 Jul 2026; report v2 07 Aug 2026) | P3: "The full model weights will be released by July 27, 2026."; P4 (updated 2026-07-27); P1 arXiv submission history |
| Total parameters | **2.8T** (2,779,931,837,184 per HF safetensors, per secondary P11) | P1 abstract: "a 2.8T parameter Mixture-of-Experts model" |
| Activated parameters | **104B** | P1 abstract: "with 104 billion activated parameters"; P2 model table "Activated Parameters 104B" |
| Architecture | MoE, 93 layers (1 dense), 69 KDA + 24 Gated MLA, 896 routed experts, 16 selected/token + 2 shared | P2 model table; P4 §ch.2 |
| Context length | **1,048,576 tokens (1M)** | P2 table "Context Length 1048576"; P5 "All K3 series models support a 1,048,576-token context window" |
| Modalities | text + image input (native vision, MoonViT-V2 401M) | P2 table; P1 §2.4 |
| License | **Kimi K3 License** — open weights, MIT-like permissions plus a Model-as-a-Service clause (separate agreement required above $20M/12-month revenue) and a naming clause for very large consumer products | P7 full text; P2 §7 |
| HF weights | `moonshotai/Kimi-K3` (MXFP4 QAT weights / MXFP8 activations) | P2; P1 §4.1.4 |
| API pricing (`kimi-k3`, standard) | **$3.00 / MTok input, $15.00 / MTok output, $0.30 / MTok cached input**, cache writes $3.00 (5m) / $6.00 (1h); batch = 60% of standard | P5 pricing table (retrieved 2026-11-17); P3 "Pricing is $0.30/MTok for cache-hit input, $3.00/MTok for cache-miss input, and $15.00/MTok for output"; P8 (AA) confirms "$3/$15 per 1M input/output, 90% discount for cached tokens" |
| API identity / contract | model id `kimi-k3`; 1M context; always thinking, returns `reasoning_content`; `reasoning_effort` low/high/max (default **max**); multi-turn **requires** full preserved thinking history (must pass back `reasoning_content` + `tool_calls` as-is) | P2 §"Chat Template": "Kimi K3 always has thinking enabled, and will return `reasoning_content`. Thinking effort is configured with the top-level `reasoning_effort` request field, which supports `"low"`, `"high"`, and `"max"` (default `"max"`)." and "Kimi K3 requires the complete assistant message returned by the API to be passed back to `messages` as-is — including `reasoning_content` and `tool_calls`" |

> **Identity-check note for the gateway test:** these API-contract details (thinking always on + `reasoning_content`, `reasoning_effort` field, 1M context, high cache-hit pricing) are the cheapest observable fingerprints that distinguish a real `kimi-k3` endpoint from a cheaper model behind a proxy.

---

## 2. Official evaluation configuration (verbatim)

- **Q1 — P1 §6.1.3:** "All Kimi K3 evaluations use reasoning effort max and temperature = 1.0. For single-step tasks, such as GPQA Diamond, HLE-Full, and vision benchmarks without tools, we set top-p = 0.95. For agentic tasks, we set top-p = 1.0."
- **Q2 — P1 Table 2 caption:** "Unless otherwise noted, Kimi K3 results are obtained with reasoning effort set to max and temperature equal to 1.0. For HLE-Full, MMMU-Pro, CharXiv (RQ), Math-Vision, and ZeroBench, each cell reports the scores without and with tool augmentation (general tools for HLE-Full, Python for the vision benchmarks), in that order."
- **Q3 — P1 §6.1.2:** "All models are evaluated at maximum reasoning effort, except GPT-5.5, which uses the 'xhigh' setting."
- **Q4 — P1 §6.1.3 (coding):** "Each model is evaluated under one of three agentic harnesses: Kimi Code, Claude Code, or Codex." … "On Terminal-Bench 2.1, we report the best score across harnesses for all models." … "On DeepSWE, we report results on the v1.1 tasks … (Kimi K3 attains 67.3 with the mini-SWE-agent harness)."
- **Q5 — P1 §6.1.3 (agentic):** "MCP-Atlas is evaluated on the 500-task public subset with a 100-turn limit, using Gemini 3.1 Pro as the judge. AutomationBench is evaluated on the 600-task public subset."; BrowseComp: "context-compaction strategy triggered at 300K tokens … with the full 1M-token context window and no context management, Kimi K3 achieves 90.4%."
- **Q6 — P1 §6.1.3 (vision):** "Scores are averaged over three runs, except ZeroBench-main, which we run five times following the official setting."
- **Q7 — P3 (blog footnote, printed wording):** "All Kimi K3 results reported below are obtained with the reasoning effort set to 'max', setting temperature = 1.0 and top-p = 1.0." → **contradicts Q1** on top-p for single-step tasks; treat top-p as 0.95 for non-agentic (report is more specific).
- **Q8 — Metric types:** mostly % correct / pass@1-style accuracy; **Elo** for GDPval-AA v2, AA-Briefcase, WebDev/Text Arena; **F1** for DeepSearchQA; **pass@5** for ZeroBench-main; index points for Artificial Analysis Intelligence Index / Vals Index; Agent Arena is a score.

---

## 3. Official main table — Kimi K3 column of Table 2 (P1), identical in P2

All K3 cells: **reasoning effort = max, temp = 1.0**; harness per Q4/Q5; eval/report date **2026-07-27** (v1; table unchanged in v2 2026-08-07). Evidence = literal Table 2 row (Kimi K3 max column) unless stated otherwise.

### 3.1 Reasoning & Knowledge

| Benchmark | K3 score | Metric | Setting / tools | Evidence (Table 2 row) |
|---|---|---|---|---|
| GPQA Diamond | **93.5** | % acc | thinking max, temp 1.0, top-p 0.95, no tools | `GPQA Diamond 93.5` |
| CritPt | **23.4** | % | thinking max; score cited from Artificial Analysis as of 2026-07-23 | `CritPt 23.4` (+ §6.1.3 "CritPt and AA-LCR. Scores are cited from Artificial Analysis as of July 23, 2026.") |
| AA-LCR | **74.7** | % | thinking max; cited from Artificial Analysis as of 2026-07-23 | `AA-LCR 74.7` |
| HLE-Full (no tools) | **43.5** | % | thinking max, temp 1.0, top-p 0.95, no tools | `HLE-Full 43.5 / 56.0` (first value) |
| HLE-Full (with general tools) | **56.0** | % | thinking max, general tools | `HLE-Full 43.5 / 56.0` (second value) |

### 3.2 Coding (agentic harnesses — not single-turn code generation)

| Benchmark | K3 score | Metric | Setting / harness | Evidence (Table 2 row) |
|---|---|---|---|---|
| DeepSWE (v1.1) | **67.5** | % resolved | Kimi Code harness; 67.3 with mini-SWE-agent | `DeepSWE 67.5`; Q4 |
| ProgramBench | **77.8** | % | Kimi Code harness | `ProgramBench 77.8` |
| Terminal-Bench 2.1 | **88.3** | % | K3 with Kimi Code; for other models Moonshot reports each one's best harness | `Terminal-Bench 2.1 88.3`; Q4 |
| FrontierSWE | **81.2** | dominance score | Kimi Code; dominance recomputed with official script as of 2026-07-16 | `FrontierSWE 81.2` |
| SWE-Marathon | **42.0** | % | Claude Code harness; H20-calibrated branch of official tasks as of 2026-07-09 | `SWE-Marathon 42.0` |
| PostTrainBench | **36.6** | % | Claude Code + Harbor, avg of 3 runs on H20 (not H100) | `PostTrainBench 36.6` |
| MLS-Bench-Lite | **48.3** | % | Kimi Code harness | `MLS-Bench-Lite 48.3` |
| SciCode | **58.7** | % | cited from Artificial Analysis as of 2026-07-23 | `SciCode 58.7` |

### 3.3 Agentic

| Benchmark | K3 score | Metric | Setting / harness | Evidence (Table 2 row) |
|---|---|---|---|---|
| BrowseComp | **91.2** | % | agent scaffold, 300K-token context compaction; 90.4 without management | `BrowseComp 91.2`; Q5 |
| DeepSearchQA | **95.0** | F1 | agent scaffold | `DeepSearchQA (F1) 95.0` |
| ResearchRubrics | **76.2** | % | agent scaffold | `ResearchRubrics 76.2` |
| GDPval-AA v2 | **1686** | Elo | agentic knowledge work; cited from Artificial Analysis as of 2026-07-23 | `GDPval-AA v2 (Elo) 1686` |
| Toolathlon-Verified | **76.5** | % | cited from official leaderboard as of 2026-07-24 | `Toolathlon-Verified 76.5` |
| MCPMark-Verified | **94.5** | % | agent scaffold | `MCPMark-Verified 94.5` |
| MCP-Atlas | **84.2** | % | 500-task public subset, 100-turn limit, Gemini 3.1 Pro judge | `MCP-Atlas 84.2`; Q5 |
| AutomationBench | **30.8** | % | 600-task public subset | `AutomationBench 30.8`; Q5 |
| JobBench | **54.3** | % | cited from official leaderboard as of 2026-07-24 (blog chart from 07-17 shows 52.9 — see §7) | `JobBench 54.3` |
| AA-Briefcase | **1548** | Elo | agentic knowledge work; cited from Artificial Analysis as of 2026-07-23 | `AA-Briefcase (Elo) 1548` |
| Agents' Last Exam | **28.3** | pass rate | Kimi Code harness; official leaderboard as of 2026-07-23 | `Agents' Last Exam 28.3` |
| APEX-Agents | **41.0** | % | cited from APEX-Agents leaderboard as of 2026-07-23 | `APEX-Agents 41.0` |
| OfficeQA Pro | **63.3** | % | Claude Code; PDF corpus rendered as images (no machine-readable text) | `OfficeQA Pro 63.3` |
| SpreadsheetBench 2 | **34.8** | % | Claude Code harness | `SpreadsheetBench 2 34.8` |
| OSWorld-Verified | **84.8** | % | computer-use agent scaffold | `OSWorld-Verified 84.8` |
| OSWorld 2.0 | **58.3** | % | computer-use agent scaffold | `OSWorld 2.0 58.3` |
| SaaS-Bench | **60.1** | % | agent scaffold | `SaaS-Bench 60.1` |
| τ³-Banking | **33.4** | % | agent scaffold; cited from Artificial Analysis as of 2026-07-23 | `τ³-Banking 33.4` |
| Harvey Lab-AA | **94.6** | criterion pass rate | cited from Artificial Analysis as of 2026-07-23 | `Harvey Lab-AA 94.6` |
| CorpFin v2 | **71.6** | % | cited from Vals AI | `CorpFin v2 71.6` |
| Finance Agent v2 | **54.4** | % | cited from Vals AI | `Finance Agent v2 54.4` |
| Legal Research Bench | **44.2** | % | cited from Vals AI | `Legal Research Bench 44.2` |

### 3.4 Vision

| Benchmark | K3 score | Metric | Setting / tools | Evidence (Table 2 row) |
|---|---|---|---|---|
| WorldVQA ForceAnswer | **51.0** | % | vision, answer enforced by prompt | `WorldVQA ForceAnswer 51.0` |
| OmniDocBench | **91.1** | % | vision, avg 3 runs | `OmniDocBench 91.1`; Q6 |
| PerceptionBench | **58.5** | % | in-house vision benchmark | `PerceptionBench 58.5` |
| Video-MME (w/ subtitles) | **90.0** | % | video + subtitles | `Video-MME (w/ sub) 90.0` |
| MMVU | **82.1** | % | video understanding | `MMVU 82.1` |
| BabyVision w/ Python | **85.7** | % | with Python tool | `BabyVision w/ Python 85.7` |
| MMMU-Pro (no tools) | **81.6** | % | official protocol; no tools | `MMMU-Pro 81.6 / 83.4` (first) |
| MMMU-Pro (with Python) | **83.4** | % | with Python tool | `MMMU-Pro 81.6 / 83.4` (second) |
| CharXiv (RQ, no tools) | **84.8** | % | reasoning questions, no tools | `CharXiv (RQ) 84.8 / 91.3` (first) |
| CharXiv (RQ, with Python) | **91.3** | % | with Python tool | `CharXiv (RQ) 84.8 / 91.3` (second) |
| Math-Vision (no tools) | **94.3** | % | no tools | `Math-Vision 94.3 / 97.8` (first) |
| Math-Vision (with Python) | **97.8** | % | with Python tool | `Math-Vision 94.3 / 97.8` (second) |
| ZeroBench-main (no tools) | **23.0** | **pass@5** | 5 runs, official setting | `ZeroBench-main (pass@5) 23.0 / 41.0` (first) |
| ZeroBench-main (with Python) | **41.0** | **pass@5** | 5 runs, with Python tool | `ZeroBench-main (pass@5) 23.0 / 41.0` (second) |

---

## 4. Official headline third-party numbers (report Table 5, "as of July 23, 2026")

These are **cited by Moonshot** but produced by third parties; settings are each third party's own. Source P1 Table 5 / §6.3, same numbers in P2.

| Benchmark | K3 | Rank | Metric | Evidence |
|---|---|---|---|---|
| Artificial Analysis Intelligence Index **v4.1** | **57.1** | #4/580 | index points | `Intelligence Index v4.1 (#4/580) 57.1` |
| Vals AI Vals Index | **74.7** | #2/39 | % | `Vals Index (#2/39) 74.7` |
| Arena WebDev Arena | **1678** | #1/99 | Elo | `WebDev Arena (Elo, #1/99) 1,678` |
| Arena Text Arena | **1486** | #8/200 | Elo | `Text Arena (Elo, #8/200) 1,486` |
| Arena Agent Arena | **9.1** | #4/37 | score | `Agent Arena (#4/37) 9.1` |

> Note: the AA article (P8) reports the index simply as "57"; the divergence between v4.1 (cited, 57.1) and AA's **current** v5.0.1 index (K3 = N/A / deprecated, P10) means the "57.1" anchor is a July-2026 historical value.

## 5. In-house benchmarks (report Table 3) — not public benchmarks, listed only to avoid confusion

Kimi Code Bench 2.0: **72.9** with Kimi Code harness, **73.7** with Claude Code harness (Kimi Code is the primary row; P1 Table 3). Other in-house rows (Coding Experience 59.9/56.6, MIRA Bench 64.1, KAET 83.5, CLIF Bench 52.4, 24/7 ClawBench 2.0 48.3, Agentic Vision Bench 78.3, Swarm Bench 76.3, Online Experience 77.9, Deep Research Bench 90.0, Finance Bench 62.6, KWV Bench 64.7, DECK Bench 73.5, Agent Behavior Bench 65.0, Faithfulness 85.5 ("1 − hallucination rate"), Chat All-in-One 85.2) are internal, non-reproducible and not usable as external anchors.

## 6. Independent third-party evaluations (not Moonshot-produced)

### 6.1 Artificial Analysis (independent vendor)

Source P8, *"Kimi K3: second only to Fable 5 on AA-Briefcase"*, **2026-07-21**; model page P10 (retrieved 2026-11-17).

| Benchmark | K3 | Detail | Date | Evidence |
|---|---|---|---|---|
| AA-Briefcase | **Elo 1543** | +727 vs Kimi K2.6 (816); 2nd overall, behind Claude Fable 5 (1574); ahead of GPT-5.6 Sol (1501) and Opus 4.8 (1347) | 2026-07-21 | "Kimi K3 scores an Elo of 1543" |
| AA-Briefcase rubric pass rate | **51%** | 2nd behind Fable 5 (56%); ahead of Sonnet 5 (42.3%), GPT-5.6 Sol (41.8%) | 2026-07-21 | "a rubric pass rate of 51%" |
| AA-Briefcase analytical quality | **Elo 1754** | comparable to Fable 5 (1744) | 2026-07-21 | "an analytical quality Elo of 1754" |
| AA-Briefcase presentation quality | **Elo 1471** | below GPT-5.6 Sol (1660) and Opus 4.8 (1492) | 2026-07-21 | "a Presentation Elo of 1471" |
| Cost / latency on AA-Briefcase | **$10.57 per task**, 83 turns, 120k output tokens, **56.4 min/task** | "~10x increase in Cost per Task"; pricing $3/$15 per 1M with 90% cache discount | 2026-07-21 | article bullets |
| AA model page specs | 2.8T total / **104B active**, 1M context, Kimi K3 License, priced **$3 in / $15 out, 90% cache discount**, *deprecated* (superseded by K3.1 Pro); Intelligence Index now **N/A** (v5.0.1) | 2026-11 (retrieved) | P10 |

> Minor contradiction: AA's own page gives AA-Briefcase **1543** (07-21) while Moonshot's Table 5 cites **1548** "as of July 23" (and the 07-17 blog chart also shows 1548). Elo-style scores drift as matches accumulate — report both, don't treat 5 Elo as a real gap.

### 6.2 HuggingFace community GGUF repo — independent L40s evaluation (third-party quant, not full K3)

Source P9 = <https://huggingface.co/vcruz305/Kimi-K3-GGUF>, evaluation folder dated **2026-08-11**.
Artifact = **IQ1_S 1.75-bpw quant (330 GB)**, llama.cpp on **8× NVIDIA L40S** — i.e. this is *not* the official MXFP4 checkpoint; it is a heavily compressed derivative.

| Benchmark | Score | n | Protocol | Evidence |
|---|---|---|---|---|
| GSM8K | **95.00%** (Wilson 95% CI 91.9–96.9%) | 300 (subset of 1,319) | temp 0.0 greedy, reasoning effort max, 31k-token cap | `GSM8K 95.00%` (EVAL_SUMMARY.md) |
| AIME 2025 | **≥ 83.33%** (25/30; declared a *floor*, not a final score) | 30 (census) | temp 0.0 greedy, 31k cap; 3 infra timeouts counted wrong; 92.59% excluding those | `25/30 = 83.33%` |
| HumanEval | **88.41% pass@1 = 145/164** | 164 (full official set) | temp 0.2, top-p 0.95, reasoning max, 6000-token cap; 8 cap-hits → optimistic ceiling 93.29% | `145/164 = 88.414634% pass@1` (evaluation/HumanEval/EVALUATION.md) |
| GPQA-Diamond | not run | — | — | table in EVAL_SUMMARY.md |

> **Important:** the repo's own top-level README claims **HumanEval 94.5% (155/164)** and a "Full K3" column (MMLU 85%, AIME 92.5%, GSM8K 95%). That **contradicts its own evaluation folder** (145/164 = 88.41%) and no 94.5%/85%/92.5% figure can be traced to a Moonshot artifact. The L40s doc explicitly states "**not published by Moonshot**" for GSM8K, and its AIME row cites "Kimi-K3 published (temp 1.0) 96.1%" whose provenance I could **not** find in any official Moonshot source (see §7.10). Treat the card's "Full K3" column as unverified.

### 6.3 model-personality.danieltenner.com — capability ladder (mostly *fitted*, not measured)

Source P12. Page states: "measured 11 of 22 rungs · effort row: low". Rows for **HumanEval 9.94/10, MMLU 9.75/10, MATH-500 9.90/10, MMLU-Pro 9.45/10** are marked **"fitted"** = an item-response *estimate*, explicitly not a published score. Only AA-derived rows are "measured" (GPQA Diamond 2026-09-05, AA-LCR, Terminal-Bench 2.1, SciCode, AutomationBench, AA-Briefcase, HLE, τ³, CritPt, GDP.pdf). **Do not cite the fitted HumanEval/MMLU/MATH-500 numbers as K3 results** — they are a model-based guess, and the site itself says per-benchmark results are Artificial Analysis's.

### 6.4 Other secondary / aggregator sources (low reliability)

- **HF community article** "Kimi K3 Model Overview" (P13, 2026-07-17): repeats some official rows, but says active params "~50B equivalent" (**wrong; official 104B**), release "July 16, 2026" (official blog 07-17), GDPval-AA v2 1,687 (official 1,686). Use only for context, never for numbers.
- **BenchGecko** (P11, data as of 2026-11-16): aggregator, wrong on license ("Proprietary"; official = open weights under Kimi K3 License), wrong model price ($0.19 in / $16.00 out vs official $3/$15), GPQA 94.6 (likely an independent AA re-run, not the official 93.5). Its "31 tested" benchmark list mixes AA numbers and its own runs; do not use as official.
- **digit.in** (P14, 17-Jul-2026): useful for launch date/pricing confirmation, but **misreports HLE-Full**: it says K3 "scores below … (HLE-Full: 53.3 vs 43.5)" — 53.3 is **Claude Fable 5** (with fallback), not Opus 4.8; the correct K3-vs-Opus comparison is 43.5 vs 49.8 (no tools) / 56.0 vs 57.9 (tools). Do not copy its numbers.

---

## 7. Contradictions and traps (flagged)

1. **Official blog chart (07-17) vs official report (07-27, unchanged in v2):** blog bar chart shows JobBench **52.9**, GDPval-AA v2 **1688**, GPT-5.6 Sol GDPval **1748**, Fable 5 **1760**, Opus 4.8 **1600**; Table 2 shows JobBench **54.3**, GDPval K3 **1686**, GPT-5.6 Sol **1736**, Fable 5 **1747**, Opus **1593**. The report footnotes say JobBench is "cited from the official leaderboard as of July 24, 2026" — the report supersedes the blog chart. **Use Table 2.**
2. **AA-Briefcase Elo 1543 vs 1548** (AA article 07-21 vs report/blog "as of 07-23"). Elo drift, not a real methodological difference.
3. **Top-p inconsistency inside official docs:** report §6.1.3 → top-p 0.95 for single-step / 1.0 for agentic; blog footnote → top-p 1.0 for everything (Q7). Minor for our comparison (we run temp 0 anyway) but worth noting if quoting settings.
4. **GGUF repo self-contradiction:** README 94.5% (155/164) HumanEval vs its own evaluation record 145/164 = 88.41% (both in P9). Also "Full K3: MMLU 85%, AIME 92.5%, GSM8K 95%" is untraceable. Highest-risk numbers in circulation.
5. **Fabricated "translation" of the tech report:** a Chinese Markdown translation (P15, `oneRede/ai_model_research`, translated by an LLM, 2026-07-29) contains a whole invented §6 with **SWE-bench 43.2%, HumanEval 92.7%, MMLU 88.7%, GPQA 83.4%, MATH 85.2%, WebArena 78.3%, Terminal-Bench 2 91.2%, τ³ 94.5%, MMMU 72.1%** — **none of these exist in the official report** (official GPQA is 93.5 and the report has no HumanEval/MMLU/SWE-bench/WebArena rows at all). The file is indexed by search engines; **must not be cited.**
6. **digit.in HLE mislabel** (53.3 attributed to the wrong model) — see §6.4.
7. **BenchGecko license/price errors** — see §6.4.
8. **AA status change:** AA marks K3 *deprecated* and no longer shows a current Intelligence Index (v5.0.1 "N/A"); the citable 57.1 is the **v4.1** value used in the July report. Do not compare our numbers to AA's current v5.0.1 leaderboard.
9. **K3.1 Pro supersession:** platform banner (P5) + AA (P10) confirm a newer flagship. Any gateway still advertising `kimi-k3` is serving the older checkpoint; don't compare it to K3.1 Pro numbers.
10. **Unverified "AIME 96.1%" claim:** the L40s doc's "Kimi-K3 published (temp 1.0) 96.1%" could not be located in P1/P2/P3/P4 (report has zero `AIME` hits; blog has zero `AIME`/`MMLU` hits). Its provenance is unknown; **do not treat it as an official score**.

## 8. What does not exist / could not be verified

- **No official K3 score for: MATH-500, GSM8K, HumanEval, MBPP, IFEval, MMLU, MMLU-Pro, LongBench, BFCL, TruthfulQA, HarmBench.** Grep of the complete arXiv v1 and v2 HTML: 0 hits for every one of those strings. This is a statement about the official artifacts, not an inference.
- The **AIME/MMLU/HumanEval/GSM8K "K3" numbers** that circulate on model cards/aggregators are not in any Moonshot artifact (see §6.2, §7.5, §7.10).
- **Not reachable/not extractable:** the "Full Benchmark Table" image block on <https://www.kimi.com/blog/kimi-k3> is client-side hydrated (placeholder only in HTML); I recovered the numbers it encodes from the technical report HTML + HF model card instead (identical Table 2). No fetch errors otherwise; `arxiv.org/abs` and HF `raw` endpoints all returned 200.
- **Safety:** the report's only safety-adjacent numbers are its in-house **cyber-security** evaluation (Tier 1 vulnerability discovery: ~70% of reviewed findings genuine, 16 unknown vulns across 6 projects; Tier 2 exploit suite: **14/36 = 38.9%** vs GLM-5.2 8/36 = 22.2%; UK AISI + NIST CAISI joint assessment: ExploitBench **32%** vs 24%, 17 vs 11 steps on a 32-step network, arbitrary code execution on 0/41 tasks). **There is no HarmBench / TruthfulQA / refusal-rate evaluation in the report.**

---

## 9. Source URLs

- [P1] Kimi Team, *Kimi K3: Open Frontier Intelligence*, arXiv:2607.24653 — HTML <https://arxiv.org/html/2607.24653v2> , v1 <https://arxiv.org/html/2607.24653v1> , abs (submission history) <https://arxiv.org/abs/2607.24653>
- [P2] <https://huggingface.co/moonshotai/Kimi-K3> (raw card: <https://huggingface.co/moonshotai/Kimi-K3/raw/main/README.md>)
- [P3] <https://www.kimi.com/blog/kimi-k3>
- [P4] <https://www.kimi.com/news/kimi-k3-open-source>
- [P5] <https://platform.kimi.ai/docs/pricing>
- [P6] <https://github.com/MoonshotAI/Kimi-K3>
- [P7] <https://huggingface.co/moonshotai/Kimi-K3/blob/main/LICENSE>
- [P8] AI2 article 2026-07-21 <https://artificialanalysis.ai/articles/kimi-k3-agentic-knowledge-benchmark>
- [P9] GGUF + independent eval <https://huggingface.co/vcruz305/Kimi-K3-GGUF> ; <https://huggingface.co/vcruz305/Kimi-K3-GGUF/blob/main/evaluation/2026-08-11-l40s-independent/EVAL_SUMMARY.md> ; <https://huggingface.co/vcruz305/Kimi-K3-GGUF/blob/main/evaluation/HumanEval/EVALUATION.md>
- [P10] <https://artificialanalysis.ai/models/kimi-k3>
- [P11] <https://benchgecko.ai/model/kimi-k3>
- [P12] <https://model-personality.danieltenner.com/models/kimi-k3/capability/>
- [P13] <https://huggingface.co/blog/ResterChed/kimi-k3-model-overview-mxfp4-quantization-open-wei>
- [P14] <https://www.digit.in/features/general/what-is-kimi-k3-moonshots-frontier-ai-model-that-matches-claude-opus-4-8-and-gpt-5-5.html>
- [P15] fabricated translation <https://raw.githubusercontent.com/oneRede/ai_model_research/968542ec094e88d84d2580573641c786754866d1/works/kimi-k3-open-frontier-intelligence.md>
- [P16] (context) Kimi K3 quickstart docs <https://platform.kimi.ai/docs/guide/kimi-k3-quickstart>
