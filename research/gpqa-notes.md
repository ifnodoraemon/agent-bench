# GPQA Diamond anchor run — acquisition, verification, protocol

> **STATUS: NOT MEASURED — blocked by gateway quota exhaustion at 2026-11-17 ~12:57 (Asia/Shanghai).**
> The 198-case dataset is built, validated and ready. A 3-case smoke test was started at 12:57:54;
> 2 of 3 completed, then the gateway returned `403 pre_consume_token_quota_failed` with
> `token remain quota: ¥0.78452, need quota: ¥0.82248`. The Lead's 1,514-case run had already
> exhausted the key (575/1514 cases recorded `401 Unauthorized` / "该令牌额度已用尽" / negative
> RemainQuota). **No further API calls were made.** The official K3 comparison (GPQA Diamond 93.5%)
> therefore remains **unrun**, not "measured and low".

Companion to [`kimi-k3-official.md`](kimi-k3-official.md). Purpose: obtain **one directly comparable**
number between our harness and an officially published Kimi K3 score.
Official anchor: **GPQA Diamond = 93.5** for Kimi K3 (max thinking, temp 1.0, top-p 0.95, no tools) —
[arXiv:2607.24653v2 Table 2](https://arxiv.org/html/2607.24653v2#S6.T2), identical in the
[HF model card](https://huggingface.co/moonshotai/Kimi-K3).

Run date: **2026-11-17** (Asia/Shanghai).

## 1. Data acquisition

| Item | Value |
|---|---|
| Upstream dataset | `Idavidrein/gpqa` — GPQA Diamond split (198 questions, 4 options), **CC-BY-4.0**, gated on HF (rev `83022cefff930aea54f654c0b282e74b9eeda5c6`, lastModified 2026-09-21) |
| Public mirror used as source of truth | **`Wanfq/gpqa`**, config `gpqa_diamond`, split `train` — **198 rows**, `license: cc-by-4.0`, rev **`03ff68d77f7a4103ae2bf72fb099d358f6308b65`** (lastModified 2025-01-15) |
| How fetched | HF datasets-server `rows` API (100/page), 2026-11-17; raw snapshot saved as `datasets_extra/gpqa_canonical_raw.json` (1.8 MB, all original columns incl. canary string) |
| Fields used | `Question`, `Correct Answer`, `Incorrect Answer 1..3`, `Record ID`, `High-level domain` |
| Cross-check mirror A | `fingertap/GPQA-Diamond` rev `68be7564497676e07a77a042fdb587deb88c51c3` (snapshot `datasets_extra/gpqa_mirror_fingertap_raw.json`) |
| Cross-check mirror B | `hendrydong/gpqa_diamond_mc` rev `284143babc24a94fbac45d143333b2307e64ff80` (snapshot `datasets_extra/gpqa_mirror_hendry_raw.json`) |
| License note | Both the canonical snapshot and the mirrors are redistributed here only for this internal evaluation; upstream is CC-BY-4.0 (attribution: Idavidrein et al., GPQA) |

## 2. Answer-key verification (3-way, option-text level)

Letter positions differ between mirrors (each mirror shuffles options), so the check was done on
**option text**, not letters:

1. Canonical: `[Correct Answer] + [Incorrect Answer 1..3]` (198 rows; one legacy row has the options
   inline as `a)…d)` and a lowercase letter answer — resolved to text, see below).
2. Mirror A/B: derive the letter actually marked correct from the mirror's own option ordering and
   compare its text to the canonical correct text.
3. Result: **193/198 rows exact stem match with 0 answer mismatches**; the remaining 5 rows were
   resolved individually (their question strings are formatted differently). Global check: **every one
   of the 198 canonical correct-answer texts appears verbatim in ≥1 mirror's option pool**
   (195/198 exact string match; the 3 exceptions differ only by whitespace/LaTeX rendering —
   rows for record ids `recO3hvCWRGiG0odN`, `recWPMm91mGDLXONm`, `recWxGU8Q4YReJ1tb`).
4. Known upstream quirks (kept as published, flagged in metadata):
   - `recZSGUkn56v9kEp1` has a **duplicated distractor** (options B and D are the same text in every
     mirror); the correct option remains unique, so scoring is unaffected.
   - Record `recoiTJPGUmzAkief` has options differing only by `L^2` vs `l^2`; the raw strings are
     distinct (metadata flag `duplicate_distractor` is false), so it is a genuine 4-option item.
   - One legacy-format row (exoplanet density, `rec4JrWy7Il8ho5vk`) has its 4 options inline in
     `Question` and answer `c`; the build script extracts them and strips the inline block from the prompt.

Build script: [`datasets_extra/build_gpqa.py`](../datasets_extra/build_gpqa.py) (deterministic, no network needed given the snapshots).

## 3. Dataset conversion

- Output: `datasets_extra/gpqa_diamond.jsonl` — **198 cases**, repo `TestCase` schema,
  `category=science`, `difficulty=L4`, `eval_type=multiple_choice`,
  `reference_answer` = single letter A–D.
- Prompt: question + 4 options labelled `A.`–`D.`, instruction:
  "…end your response with exactly one final line in the form `Final answer: X`…".
- **Deterministic per-question shuffle**: seed `20260727 + index`; permutation recorded in
  `metadata.option_permutation`. Correct-letter distribution: A 46 / B 39 / C 55 / D 58.
- Metadata carries: source dataset/revision/split/license, original record id, official metric,
  `official_k3_score: 93.5`, `official_setting`, and the permutation audit trail.
- Validation: `./target/debug/agent-bench validate datasets_extra` →
  `198 total test cases, 0 errors`.

## 4. Run protocol

- Endpoint: third-party gateway `https://api-token.linkhyperion.cn/v1`, model id `kimi-k3`
  (the gateway exposed by the user for this evaluation; no Moonshot API involved).
- Command (after the 1,514-case run released the gateway; low concurrency):
  `KIMI_K3_API_KEY=… ./target/debug/agent-bench run -c eval_config.kimi-k3.toml -d datasets_extra/gpqa_diamond.jsonl -o results/kimi-k3-gpqa -j 4`
- Harness settings: **temperature = 0.0 (greedy), max_tokens = 8192**, single turn, no tools,
  no system prompt in the dataset (`system_prompt` unset; the gateway may add its own).
- Official settings: K3 max reasoning effort, **temperature = 1.0**, top-p = 0.95, no tools, single run
  per the report's protocol. Same 198-question set, same metric (letter accuracy).

## 5. Results — NOT MEASURED (blocked by quota exhaustion)

### 5.1 What was actually executed (smoke only, n=3, no statistical meaning)

| Item | Value |
|---|---|
| When | 2026-11-17 12:57:54–12:58:0x Asia/Shanghai |
| Command | `KIMI_K3_API_KEY=… ./target/debug/agent-bench run -c eval_config.kimi-k3.toml -d datasets_extra/gpqa_diamond.jsonl -o results/kimi-k3-gpqa/smoke -l 3 -j 1` |
| Outcome | **2/3 runnable cases correct** (`gpqa_diamond_001` → C ✓, `gpqa_diamond_003` → A ✓); `gpqa_diamond_002` **never ran** — gateway `403 pre_consume_token_quota_failed`, request id `202611170457551583654168268d9d6UAftWowQ` |
| Latency observed | avg 9.4 s, p95 16.3 s, TTFT 3.2 s, 39.3 tok/s, 488 prompt / 992 completion tokens total |
| Evidence file | `results/kimi-k3-gpqa/smoke/eval_results_20261117_125754.json` |
| Quota state | remaining **¥0.78452**, one more request needs **¥0.82248** (pre-consume reservation ≈ `max_tokens=8192` × output price + prompt) |

### 5.2 Why it stopped (context for the Lead's report)

The concurrent 1,514-case run (finished 12:57:15, `results/kimi-k3-full/eval_results_20261117_125715.json`)
recorded **575 model-invocation errors**, almost all hard quota errors:
`401 Unauthorized … 该令牌额度已用尽 … token.RemainQuota = -193990` (and -606090, -119090, -1379160, …),
plus `403 … token quota is not enough`. Only **851/1514** cases produced a model response
(`overall_accuracy = 0.5621` on the raw matrix). The key is unusable for new calls until top-up.

### 5.3 Exact command for the re-run (after top-up)

```bash
cd /home/ifnodoraemon/myagent/agent-bench
KIMI_K3_API_KEY=… ./target/debug/agent-bench run \
  -c eval_config.kimi-k3.toml \
  -d datasets_extra/gpqa_diamond.jsonl \
  -o results/kimi-k3-gpqa -j 4
python3 results/kimi-k3-gpqa/analyze_gpqa.py   # accuracy, Wilson CI, wrong ids, extraction failures
```

If the run is interrupted mid-way, resume only the failed/errored cases with
`--resume-failed results/kimi-k3-gpqa/eval_results_*.json` (note: quota errors are counted as failures,
so a resume after top-up will re-run exactly the blocked cases).

Recommendation for the re-run: the harness config caps output at `max_tokens = 8192`. The Lead verified
this gateway accepts `max_tokens = 32768`; since K3 is a max-effort reasoning model, a temporary config
with 32768 would remove a truncation confound. The analyzer already counts `completion_tokens ≥ 7900`
as near-cap and reports it.

### 5.4 Cost / time estimate for the 198-case run (no calls made)

**Time** (extrapolated from the smoke latency): ~9.4 s average request, p95 16.3 s, TTFT 3.2 s.
At `-j 4`: `198 × ~12 s / 4 ≈ 10 min`; realistic range **10–30 min** at `-j 4` (hard GPQA items
reason longer; worst case if many hit the 8192 cap is ~1.5–3 h).

**Quota/cost** — two estimates, because the gateway's billing basis is not fully observable:

| Basis | Derivation | 198-case estimate |
|---|---|---|
| K3 list price ($3 in / $15 out per MTok), GPQA-typical ~1.2k prompt + ~500 completion tokens/case | 198 × (0.0012×3 + 0.0005×15) | **≈ $1.2–2.5** |
| Observed burn reported by Lead on the 1,514-case run (~$98 for ~939 completed cases ≈ $0.104/case) | 198 × $0.104 | **≈ $20.6** |
| Gateway pre-consume reservation (per request: `need quota ¥0.82248` ≈ $0.115 at `max_tokens=8192`) | in-flight floor at `-j 4` ≈ 4 × ¥0.82 ≈ ¥3.3; not the cumulative estimate | — |

Bottom line: budget **~$3 (list-price) to ~$25 (observed gateway burn)** of quota; the account must hold
at least ~¥1 per in-flight request at `-j 4`. The ¥ vs $ discrepancy between the two bases is unresolved —
treat the higher figure as the safe budget.

## 6. Caveats (to carry into the final report)

1. **Decoding differs**: ours is greedy (temp 0.0) vs official temp 1.0; single run either way, so no
   run-to-run variance estimate. A few-pp gap is expected and not by itself evidence of a different model.
2. **Token cap**: harness `max_tokens=8192`; GPQA hard questions can need long reasoning. Any
   `completion_tokens ≥ 7900` / empty output / "No option letter found" cases are **harness truncation
   artifacts**, reported explicitly rather than counted as model failures silently.
3. **Gateway surface**: the gateway may inject a system prompt (the repo's `verify` probe observed one),
   may strip or re-order `reasoning_content`, and may serve a quantized checkpoint. The official number
   was produced against Moonshot's first-party MXFP4 API.
4. **Contamination**: GPQA is public since 2023; both the official number and ours are exposed to the
   same contamination risk. This run measures "behaviour of the gateway's kimi-k3 on GPQA", not
   contamination-free capability.
5. **Not a proof of identity**: matching 93.5% is evidence of K3-class capability/consistency, not proof
   that the served weights are Moonshot's checkpoint. Identity claims must stay at "Consistent /
   Inconclusive" per the repo's own verifier semantics.
