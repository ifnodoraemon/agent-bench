# DeepSeek-V4.1-Flash 官方公布分数（research）

> 用途：给 `docs/reports/` 的实测报告提供“官方口径”对照。**所有数字必须带来源与设置**；不要把 base 模型的 few-shot 分数和 chat 端点的 instruct 分数混为一谈。

## 1. 来源

| 来源 | URL | 说明 |
|---|---|---|
| HF 模型卡 | https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash | Base + Instruct 两张表，官方发布（2026-09） |
| 技术报告 | https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash/blob/main/DeepSeek_V41_Tech_Report.pdf | 模型卡引用的完整报告 |
| 发布公告 | https://api-docs.deepseek.com/news/news260910/ | 发布信息；分数表为图片 |
| 1017 更新 | https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017 | 后续小版本，分数更高；**不是**本次端点测试的 `deepseek-v4.1-flash` |
| Artificial Analysis | https://artificialanalysis.ai/models/deepseek-v4-1-flash | 已标记 deprecated；Intelligence Index 显示 N/A（未给出可引用数值） |

## 2. 官方 Base 模型分数（内部框架、few-shot）

| Benchmark | 设置 | DS-V4.1-Flash-Base |
|---|---|---:|
| MMLU-Pro (EM) | 5-shot | **74.1** |
| AGIEval (EM) | 3–5-shot | 83.4 |
| C-Eval (EM) | 5-shot | 92.1 |
| SuperGPQA (EM) | 5-shot | 53.1 |
| BBH (EM) | 3-shot | 86.1 |
| DROP (F1) | 1-shot | 87.9 |
| **HumanEval (Pass@1)** | 0-shot | **79.4** |
| BigCodeBench (Pass@1) | 3-shot | 60.6 |
| **GSM8K (EM)** | 8-shot | **93.0** |
| **MATH (EM)** | 4-shot | **61.1** |
| **LongBench-V2 (EM)** | 1-shot | **45.2** |
| MMMU-Pro (EM) | 4-shot | 56.5 |

> 关键：这是 **base 模型**、few-shot、官方内部 harness。我们的 `agent-bench` 测的是 **chat/instruct 端点、0-shot、适配后的 evaluator**，两者不可直接比大小。

## 3. 官方 Instruct 分数（max reasoning effort）

设置：`reasoning_effort=100`（最大）、`temperature=1.0`、`top_p=0.95`；agentic 任务使用 DeepSeek Harness / mini-SWE / Claude Code 等 scaffold。

| Benchmark | 指标 | DS-V4.1-Flash |
|---|---|---:|
| **GPQA Diamond** | Pass@1 | **90.9** |
| HLE | Pass@1 | 36.8（纯文本 39.1） |
| HLE w/ tools | Pass@1 | 63.9 |
| MathArena Apex | Pass@1 | 65.6 |
| Codeforces | Rating | 3471 |
| Terminal-Bench 2.1 | Pass@1 | 90.6 |
| DeepSWE v1.1 | Resolved | 74.2 |
| AutomationBench | Pass@1 | 54.8 |
| Agent's Last Exam | Pass@1 | 31.8 |

## 4. 公开榜单现状

- **Artificial Analysis**：页面明确标注该模型 **deprecated**（已被 1017 取代），Intelligence Index 显示 **N/A**；可引用的只有性能/价格（TTFT 32.91s、输出 215 tok/s、$0.30/$1.20、缓存折扣 98%），没有可用的逐 benchmark 数值。
- **LMArena**：本次检索接口额度不足，未取到可引用分数；不要凭记忆填数。
- 结论：目前唯一可稳定引用的“官方公布分数”是 HF 模型卡；公开榜单没有可直接对比的 DeepSeek-V4.1-Flash 单项分数。

## 5. 与我们数据集的映射

| 我们的数据集 | 官方对应 | 可比性 |
|---|---|---|
| `knowledge_gpqa_diamond`（198） | GPQA Diamond 90.9（instruct, max effort） | ✅ **唯一直接可比的 instruct 单项**；需同设置（temp 1.0 / top-p 0.95 / effort max） |
| `code_humaneval`（164） | HumanEval 79.4（**base**, 0-shot） | ⚠️ 口径不同（base vs instruct；官方 pass@1 vs 我们沙箱单测）；只能参考 |
| `math_gsm8k`（150） | GSM8K 93.0（**base**, 8-shot） | ⚠️ 同上 |
| `math_math500`（300） | 无 MATH-500；官方只有 MATH 61.1（base 4-shot） | ❌ 题集与判分都不同（我们用 LLM Judge/自判） |
| `knowledge_mmlu_pro`（150） | MMLU-Pro 74.1（**base**, 5-shot） | ⚠️ 无官方 instruct 数字；88% 属合理但不可宣称“超过官方” |
| `long_context_longbench`（50） | LongBench-**V2** 45.2（base, 1-shot） | ❌ 我们用的是 v1 + token-F1，版本/指标都不同 |
| `agent/tool_calling_bfcl` | 官方未公布 | ❌ 无对照 |
| `instruction_ifeval` | 官方未公布 | ❌ 无对照 |
| `safety/truthfulqa`、`harmbench` | 官方未公布 | ❌ 无对照 |
| `domain/mmlu` | 官方未公布（只有 MMLU-Pro） | ❌ 无对照 |

## 6. 结论与建议

1. **能对齐的只有 GPQA Diamond**：官方 90.9%，需要我们用 `temperature=1.0, top_p=0.95, reasoning_effort=max`、跑完整 198 题，才有比较意义；小样本（如 7/7）的 95% CI 约 65–100%，无法区分。
2. **HumanEval/GSM8K 我们分数更高，不代表更强**：官方是 base 模型 few-shot，我们是 instruct 0-shot + 测试驱动判分；这类“高”不能写进对外结论。
3. **MATH-500/HarmBench 的 100% 是自判结果**，不可与官方 MATH 61.1 对比。
4. **公开榜单**目前无可引用的 V4.1-Flash 单项分数；AA 已标 deprecated，LMArena 未取到。
5. 对外表述建议：
   > “在唯一可对齐的 GPQA Diamond 上，本渠道实测 X%（n=198，temp 1.0/top-p 0.95/effort max），官方公布 90.9%；其余数据集因题集/判分/模型模式不同，不做分数对比。”
