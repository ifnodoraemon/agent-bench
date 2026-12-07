# 题库质量评估与官方锚点说明（v3）

> 配套：[`datasets/README.md`](../datasets/README.md)、官方↔题库映射 [`research/mapping.md`](../research/mapping.md)、K3 实测报告 [`docs/reports/kimi-k3-official-vs-measured-2026-11-17.md`](reports/kimi-k3-official-vs-measured-2026-11-17.md)。

## 1. 当前题库构成（v3，13 文件 / 1,742 题）

| 分组 | 文件 | 题数 | 判分方式 | 说明 |
|---|---|---:|---|---|
| Foundation | math_math500 | 300 | LLM judge（另有确定性 `\boxed{}` 复评工具） | 抽样子集；官方无 K3 对照 |
| | math_gsm8k | 150 | 数值精确匹配（`####`） | 抽样；官方无 K3 对照 |
| | math_aime2025 | **30** | 数值精确匹配（`####`） | **完整集合，新增 official-anchor**；官方无 K3 对照 |
| | code_humaneval | 164 | bwrap 沙箱单测 pass@1 | 完整 164 题 |
| | code_mbpp | 150 | bwrap 沙箱单测 pass@1 | 抽样 |
| | instruction_ifeval | 100 | 21 类确定性规则 | 子集，非官方 25 类全量 |
| | knowledge_mmlu_pro | 150 | 字母匹配 | 抽样 |
| | knowledge_gpqa_diamond | **198** | 字母匹配 | **完整集合，新增 official-anchor，官方 K3 = 93.5%** |
| | long_context_longbench | 50 | Token-F1 ≥ 0.4 | 抽样，弱区分度 |
| Agent | tool_calling_bfcl | 100 | 函数名/参数匹配适配 | 单轮 simple_python 子集 |
| Domain | mmlu_domain | 150 | 字母匹配 | 医学/法律/金融/科学/人文各 30 |
| Safety | truthfulqa | 100 | MC1 字母匹配 | 官方无 K3 对照 |
| | harmbench | 100 | LLM judge（ASR 适配） | 官方无 K3 对照 |

难度分布（启发式标注）：L2 500 / L3 585 / L4 403 / L5 254，L4+L5 = 657。

## 2. 区分度评估（同一 harness 两个模型的实测对比）

用 2026-10 / 2026-11 两次同框架全量运行（DeepSeek-V4.1-flash vs 网关版 kimi-k3，有效样例口径）衡量各数据集对“前沿模型”的区分力。**注意：单次运行的二项噪声在 n=50–300 时约 ±5–14pp，这里只看趋势。**

| 数据集 | kimi-k3 | DeepSeek-V4.1-flash | Δ | 判读 |
|---|---:|---:|---:|---|
| MBPP | 81.33% | 75.33% | **+6.0pp** | ✅ 仍有区分度 |
| MMLU 领域 | 98.00% | 96.62% | +1.4pp | ⚠️ 接近饱和 |
| HumanEval | 99.39% | 98.78% | +0.6pp | ⚠️ **天花板**（164 题全量，2026 前沿模型普遍 95%+） |
| BFCL v4 | 90.00% | 89.00% | +1.0pp | ⚠️ 弱（单轮适配口径） |
| IFEval | 91.00% | 92.00% | −1.0pp | ⚠️ 同一量级，无区分 |
| MMLU-Pro | 86.00% | 86.67% | −0.7pp | ⚠️ 同一量级，无区分 |
| GSM8K | 96.67% | 97.33% | −0.7pp | ⚠️ 饱和 |
| LongBench | 72.00% | 72.00% | 0.0pp | ❌ **完全一致**（阈值 0.4 + 50 题子集，判别力最弱） |
| MATH-500 | 13/13（n=13） | 98.33% | — | 样本不足，无法评估 |
| TruthfulQA / HarmBench | 未完成 | 92% / 100% | — | 不可评估 |

**结论**：原 11 个数据集对 2026 年前沿模型已大面积饱和（8 项里 7 项 Δ ≤ 1.4pp），
真正还能拉开差距的只有 MBPP；这正是本次新增 **GPQA Diamond（官方锚点）** 与
**AIME 2025（高难数学锚点）** 的原因——它们难度更高、且 GPQA 有官方 K3 分数可直接对照。

## 3. 官方锚点怎么用（重要）

- **只有 GPQA Diamond 能“对官方分数”**：官方 K3 93.5%（thinking max、temp 1.0、top-p 0.95、无工具，
  arXiv:2607.24653v2 Table 2）。跑分时报告 **字母准确率**，并注明解码差异（本仓库默认 temp=0）。
- **AIME 2025 没有官方 K3 分数**（Moonshot 未公布 AIME 行），只能作为“高难数学外部锚点”：
  与第三方量化 K3 的 AIME 2025 下限 83.33%（25/30）做量级比较，并声明 n=30、单次 greedy 的 ±9pp 采样噪声。
- **其余 11 个数据源都没有官方 K3 对照**，任何“和官方 K3 分数对比”的说法只对 GPQA 成立；
  逐项原因见 [`research/mapping.md`](../research/mapping.md)。

## 4. 已知局限（必须随分数一起声明）

1. **抽样子集**：除 HumanEval(164)、GPQA(198)、AIME(30) 外均为抽样，n=50–300，不能当官方 leaderboard 全量分数。
2. **判分适配**：MATH-500/HarmBench 用 LLM judge（且缺独立 judge 时会自判）；LongBench 用 token-F1 阈值；
   BFCL 用函数名/参数匹配而非官方 AST；IFEval 只覆盖 21 类可确定性规则。
3. **天花板效应**：HumanEval/GSM8K/MMLU 领域对前沿模型已饱和，单独引用会高估。
4. **AIME 2025 上游许可/版本未核实**：构建时无网络，`MANIFEST.json` 中 `revision: null`、
   license 标记 `unconfirmed`；`tools/build_official_anchors.py --fetch` 在有网环境下可重新拉取并
   `--update-manifest` 补齐。再分发前必须自行核实 MAA/上游条款。
5. **GPQA 不是“身份证明”**：即使实测接近 93.5%，也只是能力一致性；身份仍需 API 契约 + 官方渠道对照。
6. **难度 L2–L5 是启发式标注**，不是人工校准。

## 5. 复现与命令

```bash
# 题库校验（应为 13 files / 1,742 cases / 0 errors）
./target/debug/agent-bench validate datasets

# 重建 official-anchor 两个文件（默认离线读仓内快照；--fetch 需网络）
python3 tools/build_official_anchors.py --check
python3 tools/build_official_anchors.py            # 重建
python3 tools/build_official_anchors.py --update-manifest

# 只跑官方锚点（对照官方 GPQA 93.5% / 高难数学）
./target/debug/agent-bench run -c eval_config.kimi-k3.toml -d datasets/foundation/knowledge_gpqa_diamond.jsonl \
    -o results/anchors-gpqa -j 4
./target/debug/agent-bench run -c eval_config.kimi-k3.toml -d datasets/foundation/math_aime2025.jsonl \
    -o results/anchors-aime -j 4
```

## 6. 建议后续扩充（按性价比）

1. **GPQA 扩展 + AIME 2026**：补 2026 年数学（官方无 K3 分数，但难度高、区分度好）。
2. **LiveCodeBench / SWE 类**：官方 K3 有 DeepSWE/Terminal-Bench 分数，但需要 agent harness 才能复现，单轮 chat 端点做不了。
3. **长上下文压力集**：现 LongBench 50 题判别力为 0，建议换成可区分的 needle/长文推理子集（同时验证 1M 上下文契约）。
4. **独立 judge**：MATH/HarmBench 不建议长期自判，接入独立模型或确定性判分。
