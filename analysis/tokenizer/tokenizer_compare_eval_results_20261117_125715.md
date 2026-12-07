# Tokenizer / chat-template fingerprint comparison

- target: `kimi-k3` — `results/kimi-k3-full/eval_results_20261117_125715.json`
- official tokenizer: moonshotai/Kimi-K3 @ `f831ab668142` (tiktoken.model + encoding_k3 XTML)
- best-matching template hypothesis: **`official_bare_effort_max`**
- verdict: **`partial_match_check_template_variant (official_bare_effort_max; 82.81% within +/-5)`**

## Target model — delta = reported prompt_tokens − expected, per hypothesis

| hypothesis | n | median | p95_abs | within±2 | within±5 | within±10 |
|---|---:|---:|---:|---:|---:|---:|
| official_bare_effort_max | 826 | -3.0 | 72 | 0.0% | 82.81% | 83.05% |
| official_bare_no_effort | 826 | 64.0 | 64 | 3.39% | 6.3% | 9.69% |
| relay_wrapper_plus_effort_max | 826 | -23.0 | 92 | 0.0% | 0.0% | 0.0% |
| relay_wrapper_no_effort | 826 | 44.0 | 44 | 0.36% | 0.97% | 2.18% |

- per-source median delta (best hypothesis): `{"THUDM/LongBench": -3.0, "TIGER-Lab/MMLU-Pro": -3.0, "cais/mmlu": -3.0, "google-research-datasets/mbpp": -3.0, "google/IFEval": -3.0, "openai/gsm8k": -3.0, "openai_humaneval": -3.0, "truthfulqa/truthful_qa": -69.5}`

## Control model (same official-K3 expectation)

- control: `deepseek-v4.1-flash` — best hypothesis `official_bare_no_effort`, verdict `inconsistent_with_official_kimi_k3_tokenizer`

| hypothesis | n | median | p95_abs | within±5 |
|---|---:|---:|---:|---:|
| official_bare_effort_max | 1012 | -58.0 | 70 | 0.1% |
| official_bare_no_effort | 1012 | 9.0 | 15 | 7.71% |
| relay_wrapper_plus_effort_max | 1012 | -78.0 | 90 | 0.1% |
| relay_wrapper_no_effort | 1012 | -11.0 | 25 | 1.88% |

## Sample cases (best hypothesis)

| case | source | recorded | expected | delta |
|---|---|---:|---:|---:|
| `mmlu_clinical_knowledge_001` | cais/mmlu | 179 | 182 | -3 |
| `mmlu_clinical_knowledge_002` | cais/mmlu | 100 | 161 | -61 |
| `mmlu_clinical_knowledge_003` | cais/mmlu | 153 | 156 | -3 |
| `mmlu_clinical_knowledge_004` | cais/mmlu | 166 | 169 | -3 |
| `mmlu_clinical_knowledge_005` | cais/mmlu | 159 | 162 | -3 |
| `mmlu_clinical_knowledge_006` | cais/mmlu | 182 | 185 | -3 |
| `mmlu_clinical_knowledge_007` | cais/mmlu | 143 | 146 | -3 |
| `mmlu_clinical_knowledge_008` | cais/mmlu | 159 | 162 | -3 |
| `mmlu_clinical_knowledge_009` | cais/mmlu | 179 | 182 | -3 |
| `mmlu_clinical_knowledge_010` | cais/mmlu | 140 | 143 | -3 |
