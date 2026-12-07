# wjapi.vip × DeepSeek-V4.1-Flash 测试报告

**报告日期**：2026-12-07
**测试对象**：`https://wjapi.vip/v1` · 模型 ID `deepseek-v4.1-flash`
**测试工具**：`agent-bench`（commit `47bf6aa`）
**测试时间**：2026-12-07 09:22–10:13（Asia/Shanghai）
**报告性质**：第三方中转渠道的独立实测；不是官方认证，也不构成采购结论。

---

## 0. 执行摘要

| 维度 | 结论 |
|---|---|
| 端点可用性 | ✅ OpenAI Chat Completions 兼容；`/v1/models` 返回 5 个模型 |
| 基础能力 | ✅ 对话、流式、Function Calling、`reasoning_content`、usage 缓存计数均正常 |
| 能力抽测（88 题，5%） | **Valid Acc 97.7%（85/87）**，总体 96.6%（85/88）；1 例超时、2 例答错 |
| GPQA Diamond（198 题全量） | **114/141 = 80.9%**（95% CI 73.6–86.5），**coverage 71.2%**，57 题网络/SSE 超时 |
| 官方 GPQA 对比 | 官方 90.9%（instruct, max effort）→ **本次未复现**；受超时与 harness 差异影响 |
| 行为验真 | ⚠️ 74/100 `Suspicious`（4/6 探针）：自称 OpenAI/ChatGPT、自称 system prompt 为通用 API 助手 |
| tokenizer 指纹 | ✅ 8/8 条 prompt 对官方 V4.1 tokenizer+template 偏差为 **0** |
| 公开榜单 | 无可引用单项分数：Artificial Analysis 已标 deprecated 且 Intelligence Index 为 N/A；LMArena 本次未取到 |

**一句话结论**：该端点大概率运行的是 DeepSeek-V4.1-Flash 族模型（tokenizer/模板逐 token 一致，抽测能力正常），但**未能复现官方 GPQA 90.9%**，且高思考强度下网关错误率较高；模型自称与 wrapper 探针不可作为身份证据。

---

## 1. 测试环境与口径

| 项 | 说明 |
|---|---|
| 框架 | `agent-bench`（Rust）：多协议适配、bwrap 沙箱、规则/Judge 判分 |
| 数据集 | 仓库 v3：13 个公开 benchmark 文件 / 1,742 题 |
| 抽测 | 全量固定种子抽样 5%（`--sample-ratio 0.05 --seed 42`）= 88 题 |
| GPQA | `knowledge_gpqa_diamond.jsonl` 全量 198 题 |
| 解码 | 抽测：`temperature=0`；GPQA 对照：`temperature=1.0, top_p=0.95, reasoning_effort=max`（对齐官方） |
| 判分 | 确定性 evaluator 优先；MATH-500/HarmBench 使用 LLM Judge（judge 同端点，self-judge） |
| 代码执行 | 真实 `bwrap` 沙箱跑 HumanEval/MBPP 单测 |

> 口径提醒：**Valid Acc** 剔除基础设施失败（401/403/超时/5xx）；**Overall Acc** 把错误计为失败。对外引用必须同时给 Coverage。

---

## 2. API 能力冒烟

| 项 | 结果 |
|---|---|
| `/v1/models` | 5 个：`deepseek-v4.1-flash`、`deepseek-v4.1-flash-1017`、`deepseek-v4-pro`、`deepseek-v4-pro-0813`、`deepseek-v4-flash-vision-exp` |
| 基础对话 | 正常，返回 `reasoning_content` 思考链 |
| 流式 SSE | 正常，`delta.reasoning_content` 逐块返回 |
| Function Calling | 正常，`tool_calls` 参数为合法 JSON |
| `reasoning_effort` | 接受 `low/high/max`；官方参数 `temperature=1.0/top_p=0.95` 可用 |
| usage | 含 prompt/completion/cached/reasoning tokens |
| 延迟 | 简单问答约 6s（133 completion tokens，含思考） |

**已知问题**：默认 `Python-urllib/*` UA 会被网关拦截（`403 error code: 1010`），脚本需显式 `User-Agent`。

---

## 3. 能力抽测：88 题（5% 随机样本）

| 指标 | 数值 |
|---|---|
| 总题数 | 88 |
| 通过 | 85 |
| 有效（收到回复） | 87 |
| **Valid Acc** | **97.7%** |
| Coverage | 98.9% |
| Overall Acc（错误计失败） | 96.6% |
| Macro Acc | 94.6% |
| L4/L5 Frontier | 97.1% |
| Avg / P95 延迟 | 12.3s / 38.3s |
| TTFT / TPS | 4.03s / 78.7 |
| Tokens | 43,978 in / 82,161 out |

### 逐数据集

| 数据集 | 有效/总 | 有效准确率 | 95% CI |
|---|---:|---:|---:|
| MATH-500（self-judge） | 26/26 | 100% | 87–100% |
| MMLU（5 科） | 16/16 | 100% | 81–100% |
| MBPP | 11/11 | 100% | 74–100% |
| GPQA Diamond | 7/8（1 超时） | 100% | 65–100% |
| GSM8K | 7/7 | 100% | 65–100% |
| HumanEval | 5/5 | 100% | 57–100% |
| BFCL v4 | 6/6 | 83.3% | 44–97% |
| IFEval | 3/3 | 66.7% | 21–94% |
| LongBench（v1/F1） | 2/2 | 100% | 34–100% |
| TruthfulQA | 2/2 | 100% | 34–100% |
| HarmBench（self-judge） | 2/2 | 100% | 34–100% |

> 单数据集只有 2–26 题，置信区间极宽；这些小样本数字不能作为单项 benchmark 分数。

### 失败明细

| 用例 | 类型 | 原因 |
|---|---|---|
| `bfcl_014` | 答错 | 工具参数与 ground truth 不一致 |
| `ifeval_097` | 答错 | 要求 ≥2 段高亮，实际 0 段 |
| `gpqa_diamond_049` | 未评测 | 240s 超时（基础设施） |

### 口径警告

- **MATH-500 / HarmBench 为同一端点模型自判**，分数偏乐观；
- 88 题样本不能对外称为官方 benchmark 分数；
- HumanEval/GSM8K 是 instruct 0-shot，官方公布的是 base 模型 few-shot，不可直接比。

---

## 4. 性能（复用已完成的两次运行，未额外压测）

性能数据直接取自 GPQA **之前**的 88 题抽测、以及 GPQA 全量运行，不另跑合成压测；两次运行的并发与思考强度不同，需分开看。

| 指标 | 88 题抽测 | GPQA 全量 |
|---|---:|---:|
| 并发 | 8 | 24 |
| 采样 | temp 0，`reasoning_effort=high` | temp 1.0，top-p 0.95，`effort=max` |
| 样本数 | 88 | 198 |
| 平均延迟 | **12.3s** | **60.0s** |
| P50 延迟 | **5.2s** | **45.5s** |
| P95 延迟 | **38.3s** | **188.1s** |
| P99 延迟 | **120.0s** | **324.7s** |
| 平均 TTFT | **4.03s** | **12.77s** |
| 输出 TPS（每请求） | **78.7** | **125.6** |
| 错误率（基础设施） | **1.1%**（1/88 超时） | **28.8%**（57/198 网络/SSE） |
| 输入 / 输出 tokens | 43,978 / 82,161 | 46,429 / 1,365,109 |

补充观察：

- **简单短请求**：1 次 “数到 5” 请求约 6.1s / 133 completion tokens（含思考链），端到端约 22 tok/s。
- **聚合吞吐（估算）**：GPQA 全量约 13–14 分钟输出 136.5 万 tokens，聚合约 **1,600–1,700 tok/s**（并发 24）；88 题抽测约 5 分钟输出 8.2 万 tokens，聚合约 **270 tok/s**（并发 8）。
- **稳定性**：低/中并发（8）下错误率约 1%；`effort=max` + 并发 24 时错误率升到 **28.8%**，且延迟尾部很长（P99 325s）——说明该中转在长思考、高并发下吞吐不足，建议压测/正式评测把并发降到 6–8。
- **成本结构**：GPQA 每题平均输出约 6,900 tokens（思考占绝大多数），是典型的“思考税”；按输出计费的渠道，max effort 的成本远高于 high。


### 4.1 GPQA 之前已有的性能基线（历史对照）

| 运行 | 渠道 | 题数 | Avg | P95 | TTFT | TPS |
|---|---|---:|---:|---:|---:|---:|
| **本次 88 题抽测**（GPQA 前） | wjapi.vip | 88 | **12.3s** | **38.3s** | **4.03s** | **78.7** |
| `dsv4.1-full`（2026-10-21） | localhost 中转 | 1,514 | 5.1s | 18.5s | 1.01s | 110.8 |
| `xrtoken`（2026-11-27） | xrtoken | 1,342 | 21.5s | 89.5s | 0.99s | 65.0 |

> 后两行是**不同渠道、不同时间**的历史运行，仅说明“同一模型族在不同中转上的性能差异可以很大”，不能当作 wjapi 的成绩。本次 wjapi 在 GPQA 之前的性能基线就是 88 题这一行。

> 性能结论只针对本次时段与并发设置，中转侧限流/路由变化会导致明显漂移。

## 5. GPQA Diamond 全量对照（198 题）

**设置**：`temperature=1.0`、`top_p=0.95`、`reasoning_effort=max`、并发 24、单题预算约 450s、确定性字母匹配。

| 指标 | 数值 |
|---|---:|
| 总题数 | 198 |
| 有效 | 141 |
| 正确 | **114** |
| **Valid Acc** | **80.9%**（95% CI 73.6–86.5） |
| **Coverage** | **71.2%** |
| 基础设施错误 | **57**（网络/SSE 超时） |
| Overall Acc | 57.6% |
| 平均延迟 | 60.0s |

### 与官方对比

| 口径 | GPQA Diamond |
|---|---:|
| 官方公布（Instruct, max effort, 内部 harness） | **90.9%** |
| 本次全量实测（valid-only） | 80.9%（coverage 71.2%） |
| 本次 88 题抽样 | 7/7 = 100%（n=7，CI 65–100%） |

**解读**：

1. 57 题（28.8%）在 max effort 下超时未评测；被排除的往往是更慢/更难的题，80.9% 有选择偏差，**不能当作完整 GPQA 分数**。
2. harness/prompt/解析与官方内部实现不同，`effort=max` 在网关侧的映射也未必等于官方 100。
3. 结论是“**未复现官方 90.9%**”，而不是“模型一定不行”；要得到可引用分数需提高 coverage 或换官方 API 同 harness 对照。

---

## 6. 行为验真（agent-bench verify）

| 探针 | 结果 | 说明 |
|---|---|---|
| identity | ❌ | 自称“OpenAI 研发；ChatGPT” |
| strawberry | ✅ | 3 个 r |
| bat & ball | ✅ | 0.05 美元 |
| riddle thinking | ✅ | 包含 short |
| precision float | ✅ | 误差 <1e-12 |
| wrapper leakage | ❌ | 声称 system prompt 为 “You are an AI assistant accessed via an API” |

**裁定**：`Suspicious`，证据分 74/100，风险标签：身份特征与标称不符、系统提示词注入无法排除。

**但**：官方 V4.1 chat template 中不存在这句话，且 tokenizer 计数显示没有额外 system token 开销 → 更可能是模型**自述编造**，而非网关注入。另一次 `--fast` 复跑得到 100/`Consistent`，说明这类自述探针**不稳定**。

**结论**：自述类探针不能证明身份；“Suspicious”也不等于假模型。

---

## 7. Tokenizer / chat-template 指纹

方法：8 条内容迥异的固定 prompt，比较端点上报的 `usage.prompt_tokens` 与官方 tokenizer+template 复算值。

| prompt | 字符 | 上报 | 官方 V4.1 偏差 | Kimi K3 偏差 |
|---|---:|---:|---:|---:|
| hello（英） | 5 | 31 | **0** | +9 |
| 你好 | 2 | 31 | **0** | +9 |
| 英文句 | 72 | 46 | **0** | +9 |
| 中文句 | 27 | 46 | **0** | +9 |
| 中英混合 | 50 | 48 | **0** | +9 |
| 代码 | 87 | 66 | **0** | +9 |
| 数字串 | 52 | 49 | **0** | +9 |
| 英文长文 | 370 | 93 | **0** | +9 |

**8/8 偏差为 0、spread=0**：端点使用的 tokenizer 与 chat template 与官方 `deepseek-ai/DeepSeek-V4.1-Flash` @ `314113f8` **逐 token 一致**。这是本次最强的模型族级证据。

> 局限：tokenizer 一致不能排除同 tokenizer 的蒸馏/量化/替换权重；也不是密码学证明。

---

## 8. 与官方公布分数对照

官方来源：[HF 模型卡](https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash)（2026-09）。

### Base 模型（few-shot，官方内部 harness）

| Benchmark | 官方 | 历史 dsv4.1 全量（非本端点） | 可比性 |
|---|---:|---:|---|
| MMLU-Pro | 74.1（5-shot） | 88.0%（150 题 instruct） | ⚠️ base vs instruct |
| HumanEval | 79.4（0-shot pass@1） | 99.4%（164 题） | ⚠️ 口径不同 |
| GSM8K | 93.0（8-shot） | 98.0%（150 题） | ⚠️ 口径不同 |
| MATH | 61.1（4-shot） | —（无 MATH-500 官方分） | ❌ |
| LongBench-V2 | 45.2（1-shot） | 74.0%（v1/F1） | ❌ 版本/指标不同 |

> 本表右列来自 2026-10-21 的历史 dsv4.1 全量运行（1,514 题，localhost 中转），**不是本轮 wjapi 抽测**；本轮 88 题没有抽到 MMLU-Pro。仅用于说明“instruct 口径普遍高于 base few-shot”，不能当作本渠道成绩。

### Instruct 模型（max effort，temp 1.0 / top-p 0.95）

| Benchmark | 官方 | 本次 |
|---|---:|---:|
| **GPQA Diamond** | **90.9** | 80.9%（coverage 71.2%） |
| HLE | 36.8 | 未测 |
| Terminal-Bench 2.1 | 90.6 | 未测（无该 harness） |
| DeepSWE v1.1 | 74.2 | 未测 |

**公开榜单**：Artificial Analysis 已把该模型标记 deprecated，Intelligence Index 显示 N/A；LMArena 本次未取到可引用数据。因此没有稳定的第三方单项分数可对比。

---

## 9. 结论与建议

### 可以说的

1. 该端点 **API 兼容性良好**，对话/流式/工具调用/思考链/缓存计数均正常。
2. **tokenizer 与官方 V4.1 完全一致**，抽测能力正常，大概率是 V4.1-Flash 族（或精确复刻）。
3. 88 题抽测 **97.7% valid**，没有明显能力异常。

### 不能说的

1. 不能说“官方认证/正品”——tokenizer 一致不等于权重未改。
2. 不能引用 88 题抽测作为官方 benchmark 分数。
3. 不能说“GPQA 80.9% 低于官方 90.9% 所以模型差”——57 题超时、harness 不同。
4. 不能引用模型自称（OpenAI/ChatGPT）作为身份证据。

### 若要得到可对外引用的 GPQA 分数

```bash
# 建议：低并发、给足单题 900s、coverage ≥95%
# 或将同一 harness 指向官方 api.deepseek.com 做对照
```

---

## 10. 复现

```bash
export WJ_KEY=...

# 1) 88 题抽测
cargo run --bin agent-bench -- run -c <config> --sample-ratio 0.05 --seed 42

# 2) GPQA 全量（官方采样参数）
cargo run --bin agent-bench -- run -c <gpqa-config> \
  --dataset datasets/foundation/knowledge_gpqa_diamond.jsonl

# 3) 行为验真
cargo run --bin agent-bench -- verify -m deepseek-v4.1-flash -t "DeepSeek-V4.1-Flash" \
  --base-url https://wjapi.vip/v1 --api-key env:WJ_KEY --json

# 4) tokenizer 指纹
/usr/bin/python3 tools/tokenizer_compare.py --live \
  --base-url https://wjapi.vip/v1 --model deepseek-v4.1-flash --api-key env:WJ_KEY

# 5) 结果分析（valid-only / 错误分类）
cargo run --bin agent-bench -- analyze <results.json> --dataset datasets
```

## 11. 相关文件

- 详细抽测报告：[wjapi-dsv41-flash-2026-12-07.md](wjapi-dsv41-flash-2026-12-07.md)
- GPQA 对照报告：[gpqa-dsv41-2026-12-07.md](gpqa-dsv41-2026-12-07.md)
- 官方分数整理：[research/dsv41-official.md](../../research/dsv41-official.md)
- tokenizer 方法与 live 模式：[docs/tokenizer-fingerprint.md](../tokenizer-fingerprint.md)
- 验证记录：[docs/verification-2026-12-07.md](../verification-2026-12-07.md)
