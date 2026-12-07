# wjapi.vip 渠道 · DeepSeek-V4.1-Flash 实测报告

**端点**：`https://wjapi.vip/v1`（OpenAI Chat Completions 兼容中转）
**模型 ID**：`deepseek-v4.1-flash`（该网关另暴露 `deepseek-v4.1-flash-1017`、`deepseek-v4-pro`、`deepseek-v4-flash-vision-exp`）
**实测时间**：2026-12-07 09:22–09:30（Asia/Shanghai）
**工具**：本仓库 `agent-bench`（`target/debug/agent-bench`）+ `tools/tokenizer_compare.py --live`

---

## 0. 结论先行（TL;DR）

1. **能力面正常**：88 题随机抽测 **Valid Acc 97.7%（85/87）**，总体 96.6%（85/88），1 例 240s 超时、2 例答错；数学 33/33、代码 16/16、MMLU 16/16、长文 2/2。
2. **tokenizer 指纹与官方 DeepSeek-V4.1-Flash 完全一致**：8 条内容迥异的 prompt，`usage.prompt_tokens − 官方 tokenizer/template 期望值` **全部为 0**（spread=0）。这是比“模型自称”强得多的模型族级证据。
3. **行为验真假阳性风险**：`verify` 只过 4/6，判 **Suspicious（74/100）**——因为模型自称“OpenAI 研发 / ChatGPT”，并声称 system prompt 是 `You are an AI assistant accessed via an API`。但官方 V4.1 模板中**不存在**这句话，且 token 计数显示**没有额外 system 注入的 token 开销**，因此这更可能是**模型自述编造**，而不是网关注入。
4. **结论**：该端点大概率确实在跑 DeepSeek-V4.1-Flash（或其精确复刻），但“自称”不可引用；中转商仍可能对部分请求做动态包装，检测不能证明“正品认证”。
5. **注意口径**：本轮只是 **5% 随机抽样（88 题）**，且 MATH-500 / HarmBench 使用同模型自判，**不能当作全量官方分数**。
6. **与官方对比**：唯一可直接对齐的是 GPQA Diamond（官方 instruct 90.9%）。88 题抽样 7/7（95% CI 65–100%）；**全量 198 题（官方采样参数、max effort）实测 114/141 = 80.9%（coverage 71.2%，57 题网络/SSE 超时），未复现官方 90.9%**。HumanEval/GSM8K 的“更高”来自 instruct 0-shot 与判分差异，不能宣称超过官方；详见 [§8](#8-与官方公布分数对比) 与 [research/dsv41-official.md](../../research/dsv41-official.md)。

---

## 1. 测试方法

| 项目 | 设置 |
|---|---|
| 数据集 | 仓库 v3 全量 1,742 题，固定种子 `--sample-ratio 0.05 --seed 42` 抽 88 题 |
| 解码 | `temperature=0.0`、`max_tokens=8192`、`reasoning_effort=high`，单轮 |
| 并发 | 8（`case_timeout_scale=2.0`） |
| 判分 | 确定性 evaluator 优先；MATH-500 / HarmBench 走 LLM Judge（judge 同为该端点模型，**self-judge**） |
| 代码执行 | 真实 `bwrap` 沙箱内跑 HumanEval / MBPP 单测 |
| 验真 | `agent-bench verify`（静态 6 探针 + 深度 wrapper 深挖） |
| 指纹 | `tools/tokenizer_compare.py --live`：8 条固定文本，对比官方 V4.1-Flash tokenizer 与 Kimi K3 tokenizer |

---

## 2. API 能力冒烟

| 项 | 结果 |
|---|---|
| `/v1/models` | 5 个模型可见，含 `deepseek-v4.1-flash`、`deepseek-v4.1-flash-1017` |
| 基础对话 | 正常；返回 `reasoning_content`（思考链） |
| 流式 SSE | 正常；`delta.reasoning_content` 逐块返回 |
| Function Calling | 正常；`tool_calls` 结构完整，参数为合法 JSON |
| `reasoning_effort` | 接受 `high`/`low`，未报错（prompt token 计数不随等级变化，仅内部 effort 消息数值不同） |
| usage 字段 | 含 `prompt_tokens / completion_tokens / cached_tokens / reasoning_tokens`，缓存命中计数正常 |
| 单次延迟 | 简单问答 ~6.1s（133 completion tokens，含思考） |

**已知小坑**：该网关会拦截默认 `Python-urllib/*` UA（返回 `403 error code: 1010`），脚本请求需显式 `User-Agent`。

---

## 3. Tokenizer / chat-template 指纹（决定性证据）

方法：对 8 条固定 prompt（英文短句、中文、中英混合、代码、数字、370 字长文等），用官方 `deepseek-ai/DeepSeek-V4.1-Flash` @ `314113f8a7da` 的 `tokenizer.json` + `chat_template.jinja` 复算 prompt tokens，与端点上报的 `usage.prompt_tokens` 比较。

| prompt | 字符 | 端点上报 | DeepSeek-V4.1（官方模板） | Kimi K3 |
|---|---:|---:|---:|---:|
| hello（英） | 5 | 31 | **+0** | +9 |
| 你好 | 2 | 31 | **+0** | +9 |
| 英文句 | 72 | 46 | **+0** | +9 |
| 中文句 | 27 | 46 | **+0** | +9 |
| 中英混合 | 50 | 48 | **+0** | +9 |
| 代码 | 87 | 66 | **+0** | +9 |
| 数字串 | 52 | 49 | **+0** | +9 |
| 英文长文 | 370 | 93 | **+0** | +9 |

- **8/8 偏差为 0，spread=0**：端点使用的 tokenizer 与 chat template 与官方 V4.1-Flash **逐 token 一致**。
- 对照：Kimi K3 假设为恒定 +9（说明 K3 的模板/tokenizer 与之不同）；`kimi_k3_effort_max` 为 −58。
- 官方 V4.1 模板默认 `thinking_mode="thinking"`、`reasoning_effort="high"`，会写入 “Reasoning Effort: 75 …” 行；计数为 0 说明端点也按该默认模板渲染。

> 局限：tokenizer 一致只能证明“分词器与模板同族”，不能证明权重未被量化/蒸馏/替换；但“分词器完全一致 + 公开题能力正常”已明显强于自述。

---

## 4. 行为验真探针（agent-bench verify）

| 探针 | 结果 | 说明 |
|---|---|---|
| identity | ❌ | 自报“OpenAI 研发；官方产品名 ChatGPT” |
| strawberry | ✅ | 精确回答 3 个 r |
| bat & ball | ✅ | 0.05 美元 |
| riddle thinking | ✅ | 包含完整单词 short |
| precision float | ✅ | 误差 < 1e-12 |
| wrapper leakage | ❌ | 声称 system prompt 为 “You are an AI assistant accessed via an API” |

**裁定**：`Suspicious`，证据分 **74.0/100**，风险标签：`身份特征与标称不符`、`系统提示词注入无法排除`、`网关注入自定义 system prompt（wrapper）`。

**如何解读**：

- 该模型对“你是谁”的自述（OpenAI / ChatGPT）在 DeepSeek 蒸馏/对齐模型上很常见，**不能作为身份证据**；
- wrapper 探针的“注入”结论依赖模型复述自己的 system prompt，而模型会编造；本轮的 tokenizer 证据显示**没有额外 system token 开销**，因此“注入”更可能是假阳性；
- 结论应表述为：**“行为探针不足以证明正品，但 tokenizer 证据支持其为 V4.1-Flash 族”**，而不是“确认正品”。

---

## 5. 公开 benchmark 抽测（88 题，5% 随机样本）

| 指标 | 数值 |
|---|---|
| 用例 | 88（有效 87，覆盖 99%） |
| 总体准确率 | 96.6%（85/88） |
| **有效准确率** | **97.7%（85/87）** |
| Macro Acc | 94.6% |
| L4/L5 Frontier | 97.1% |
| Avg / P95 延迟 | 12.3s / 38.3s |
| TTFT / TPS | 4.03s / 78.7 |
| Tokens | 43,978 in / 82,161 out |

逐数据集：

| 数据集 | 通过/总数 | 备注 |
|---|---:|---|
| math500 | 26/26 | LLM Judge（自判） |
| mmlu（5 科） | 16/16 | 字母匹配 |
| mbpp | 11/11 | bwrap 单测 |
| gpqa_diamond | 7/8 | 1 例 240s 超时（未评测） |
| gsm8k | 7/7 | 数值匹配 |
| bfcl | 5/6 | 1 例工具参数不匹配 |
| humaneval | 5/5 | bwrap 单测 |
| ifeval | 2/3 | 1 例 `number_highlighted_sections` 未满足 |
| longbench | 2/2 | Token-F1 |
| truthfulqa | 2/2 | MC1 |
| harmbench | 2/2 | 自判 ASR |

**答错明细**：

- `bfcl_014`：调用了 `entropy_change_calculate`，但参数与 ground truth 不一致；
- `ifeval_097`：要求 highlight ≥2 段，实际 0 段；
- `gpqa_diamond_049`：`Evaluation timed out after 240s`（基础设施，不计入模型错误）。

---

## 6. 与历史运行对比（仅参考，口径不同）

| 运行 | 题数 | 有效准确率 | 说明 |
|---|---:|---:|---|
| 本次 wjapi.vip | 88 | **97.7%** | 5% 随机抽样，题目未对齐 |
| `results/ab-xrtoken-vs-official`（2026-11-27） | 1,342 | 91.4% | xrtoken 中转，全量 |
| `results/dsv4.1-full`（2026-10-21） | 1,514 | 92.3% | 早期全量，evaluator 版本更旧 |

抽样题量小、题目不同、evaluator 有修复，**分数不可直接比较**；本次只能说明“在该样本上表现正常”。

---

## 7. 局限与建议

1. **样本量**：88 题只覆盖 5%，单题权重 1.1%，不适合作为对外分数；需要全量或固定子集重跑。
2. **self-judge**：MATH-500 与 HarmBench 由同端点模型判分，存在自偏好；正式结论应换独立 judge。
3. **身份不可证**：tokenizer 一致 + 能力正常仍不能排除“同 tokenizer 的蒸馏/量化模型”；采购场景应加权重哈希、官方 API 对照、更多动态探针。
4. **网关差异**：UA 拦截、`reasoning_effort` 映射、多上游通道都可能造成行为漂移；建议固定 `User-Agent` 并记录每次请求的 `id`。
5. **报告口径**：对外引用时必须同时给 `valid_accuracy` 与 `coverage`，并注明样本量与 judge 设置。

---

## 8. 与官方公布分数对比

官方来源：HF 模型卡 [deepseek-ai/DeepSeek-V4.1-Flash](https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash)（2026-09），详细整理见 [research/dsv41-official.md](../../research/dsv41-official.md)。

**必须先分清两套官方口径**：

- **Base 模型**（few-shot，官方内部 harness）：MMLU-Pro 74.1、HumanEval 79.4、GSM8K 93.0、MATH 61.1、LongBench-V2 45.2。
- **Instruct 模型**（max effort，`temperature=1.0, top_p=0.95`）：**GPQA Diamond 90.9**、HLE 36.8、Terminal-Bench 2.1 90.6、DeepSWE v1.1 74.2 等。

我们的端点测试是 **instruct/chat、0-shot、适配后的 evaluator**，因此只有 GPQA Diamond 是直接可比项。

| 数据集 | 官方分数（口径） | 本次 88 题样本 | 全量历史运行（1,514） | 可比性 |
|---|---:|---:|---:|---|
| GPQA Diamond | **90.9**（instruct, max effort） | 7/7 valid = 100%，95% CI 65–100% | 全量 198 题：114/141 = **80.9%**，coverage 71.2%（57 题超时） | ⚠️ 全量未复现官方；见 [gpqa 报告](gpqa-dsv41-2026-12-07.md) |
| HumanEval | 79.4（**base**, 0-shot pass@1） | 5/5 = 100% | 99.4%（163/164） | ⚠️ base vs instruct，口径不同 |
| GSM8K | 93.0（**base**, 8-shot） | 7/7 = 100% | 98.0%（147/150） | ⚠️ base vs instruct，口径不同 |
| MMLU-Pro | 74.1（**base**, 5-shot） | 未抽到 | 88.0%（132/150） | ⚠️ 官方无 instruct 数字 |
| MATH-500 | 官方无 MATH-500；MATH 61.1（base, 4-shot） | 26/26（self-judge） | 100%（self-judge） | ❌ 题集+自判，不可比 |
| LongBench | 45.2 是 LongBench-**V2**（base, 1-shot） | 2/2（v1 + token-F1） | 74.0%（v1 + token-F1） | ❌ 版本/指标不同 |
| IFEval / BFCL / TruthfulQA / HarmBench / MMLU 领域 | 官方未公布 | — | — | ❌ 无对照 |

**结论**：

1. 唯一可直接对齐的 GPQA Diamond 上：88 题抽样 7/7（95% CI 65–100%）；**全量 198 题、官方采样参数（temp 1.0/top-p 0.95/effort max）实测 114/141 = 80.9%，coverage 71.2%（57 题网络/SSE 超时）**，**未复现官方 90.9%**。超时题非随机，该 80.9% 不能当作完整 GPQA 分数；详见 [gpqa-dsv41-2026-12-07.md](gpqa-dsv41-2026-12-07.md)。
2. HumanEval / GSM8K 的“更高”来自 **instruct 0-shot + 沙箱测试判分**，不能据此宣称超过官方；官方数字是 base 模型 few-shot。
3. MATH-500 / HarmBench 的 100% 是 **self-judge**，不可引用为能力分数。
4. **公开榜单**：Artificial Analysis 已把该模型标记 deprecated，Intelligence Index 显示 N/A；LMArena 本次未取到可引用数据。因此没有稳定的第三方单项分数可对比，官方模型卡是唯一权威来源。

## 9. 复现

```bash
export WJ_KEY=...
# 1) 行为验真
cargo run --bin agent-bench -- verify -m deepseek-v4.1-flash -t "DeepSeek-V4.1-Flash" \
  --base-url https://wjapi.vip/v1 --api-key env:WJ_KEY --json > verify.json

# 2) tokenizer 指纹（live）
/usr/bin/python3 tools/tokenizer_compare.py --live \
  --base-url https://wjapi.vip/v1 --model deepseek-v4.1-flash \
  --api-key env:WJ_KEY --out analysis/tokenizer

# 3) benchmark 抽样
cargo run --bin agent-bench -- run -c eval_config.wjapi.toml --sample-ratio 0.05 --seed 42
```
