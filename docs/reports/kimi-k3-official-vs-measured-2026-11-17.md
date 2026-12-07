# Kimi K3 第三方网关实测 vs 官方公布分数

**测试对象**：`https://api-token.linkhyperion.cn/v1`（OpenAI Chat Completions 中转，服务端返回 `X-Oneapi-Request-Id`，即 one-api 系中转）
**模型 ID**：`kimi-k3`（该网关 `/v1/models` 仅暴露这一个模型）
**实测时间**：2026-11-17 12:24–12:57（Asia/Shanghai）
**评测框架**：本仓库 `agent-bench`（Rust，`target/debug/agent-bench`，11 个公开 benchmark 抽样子集，共 1,514 题）

---

## 0. 结论先行（TL;DR）

1. **官方 K3 报告与本次 11 个数据集“零重叠”**，不存在逐项官方分数对照：Moonshot 技术报告（[arXiv:2607.24653 v1/v2](https://arxiv.org/html/2607.24653v2)）完整 HTML 中 `MATH-500 / GSM8K / HumanEval / MBPP / IFEval / MMLU(-Pro) / LongBench / BFCL / TruthfulQA / HarmBench` 命中 **0 次**（本次独立 grep 复核）。官方榜单以 agentic/SWE/多模态为主，且大量依赖 Kimi Code / Claude Code / Codex 等 agent harness，纯 chat 端点无法复现。
2. **唯一“单轮 + 官方公布了分数”的可直接对照项是 GPQA Diamond（官方 93.5%）**。数据集已下载、三方校验并转成仓库格式（198 题，`datasets_extra/gpqa_diamond.jsonl`），但**在开跑前 API 额度耗尽，未能测得**（见 §6）。
3. **实测能力（有效样例口径）**：7 个 100% 覆盖的数据集共 864 题 = **90.05%（778/864）**；全部有效样例 939 题 = **90.63%（851/939）**。与第三方“量化 K3”锚点相比不低：HumanEval 全量 164 题 **99.39%** vs 量化版 88.41%；GSM8K **96.67%** vs 95.0%；AIME 2025 可跑的 18 题 **18/18 全对** vs 83.33% 下限。**与“满血 K3 量级”不矛盾，但不足以证明身份。**
4. **一致性探针 89.6/100 → `Suspicious`**：6 个固定探针过 5 个，唯一失败项是网关**注入了自己的 system prompt**（中转站常见，不等于模型是假的）；能力类探针全部正常，无量化截断迹象。
5. **该令牌额度在 12:54 打满**（剩 `¥0.0037`，`RemainQuota` 为负），575/1,514 个用例以 HTTP 401/403 配额错误中断。**harness 原样输出的 56.21% 不是模型分数**，报告不得使用。
6. **仓库内置 baseline（`verified=false`）和网上流传的“K3 MATH/MMLU 分数”都不是官方数字**，不可引用（详见 [research/kimi-k3-official.md §7](../../research/kimi-k3-official.md)）。

---

## 1. 测试方法与口径

| 项目 | 设置 |
|---|---|
| 数据集 | 仓库 v2 公开 benchmark 抽样子集：1,514 题（MATH-500 300、HumanEval 164、MMLU-Pro 150、MMLU 领域 150、GSM8K 150、MBPP 150、IFEval 100、BFCL v4 100、TruthfulQA 100、HarmBench 100、LongBench 50），不是全量官方 leaderboard |
| 解码 | `temperature=0.0`，`max_tokens=8192`，单轮对话，`concurrency=10` |
| 协议 | OpenAI Chat Completions，`stream=true`；模型思考落在 `reasoning_content`，最终答案在 `content` |
| 判分 | 7 类评测器：multiple_choice / numeric / ifeval / f1 / code_execution / tool_call / llm_judge |
| 代码执行 | Linux `bwrap` 沙箱内真实运行 HumanEval/MBPP 单测（host 根只读、workspace 可写、无网络） |
| 自评风险 | MATH-500（300 题）与 HarmBench（100 题）需要 LLM judge，而网关上只有 `kimi-k3`，因此是**同模型自判**（self-judge，已知有偏差） |
| 运行时长 | 12:30:12 → 12:57:15，共 **27 分 03 秒** |
| 记录用量 | prompt 951,082 / completion 509,566 tokens（≈1.46M） |

**三种口径（切勿混用）**：

| 口径 | 数值 | 说明 |
|---|---|---|
| ① harness 原样输出 | 56.21%（851/1514） | ❌ 575 个配额错误被当成答错，**不是模型分数** |
| ② 有效样例（error 剔除） | 90.63%（851/939） | ⚠️ 参考值，覆盖 62% 且幸存者非随机 |
| ③ 7 个 100% 覆盖数据集 | **90.05%（778/864）** | ✅ 目前唯一相对干净的口径 |

---

## 2. 官方公布的 K3 分数（Kimi K3 技术报告 Table 2，2026-07-27）

官方设置（报告 §6.1.3，原文）：**reasoning effort = max、temperature = 1.0**；单步任务 top-p=0.95，agentic 任务 top-p=1.0；编码/智能体结果取自 Kimi Code / Claude Code / Codex / mini-SWE-agent 等 harness（Terminal-Bench 2.1 取 harness 最优）。

| 维度 | Benchmark | K3 | 备注 |
|---|---|---|---|
| 推理/知识 | GPQA Diamond | **93.5%** | 无工具，top-p 0.95 |
| | CritPt | 23.4% | 引自 Artificial Analysis（2026-07-23） |
| | AA-LCR | 74.7% | 长上下文，引自 AA |
| | HLE-Full（无工具 / 带通用工具） | 43.5% / 56.0% | |
| 编码 | DeepSWE (v1.1) | 67.5% | Kimi Code harness（mini-SWE-agent 为 67.3%） |
| | ProgramBench | 77.8% | Kimi Code |
| | Terminal-Bench 2.1 | 88.3% | harness 最优 |
| | FrontierSWE | 81.2（dominance） | Kimi Code |
| | SWE-Marathon | 42.0% | Claude Code，H20 |
| | PostTrainBench | 36.6% | Claude Code+Harbor，H20 三次均值 |
| | MLS-Bench-Lite | 48.3% | Kimi Code |
| | SciCode | 58.7% | 引自 AA |
| Agentic | BrowseComp | 91.2% | 300K 上下文压缩；无压缩 90.4% |
| | DeepSearchQA | 95.0 F1 | agent scaffold |
| | ResearchRubrics | 76.2% | |
| | GDPval-AA v2 | 1686 Elo | 引自 AA |
| | AA-Briefcase | 1548 Elo | 博文/报告中口径；AA 单独文章为 1543（Elo 漂移） |
| | Toolathlon-Verified / MCPMark-Verified / MCP-Atlas | 76.5% / 94.5% / 84.2% | |
| | AutomationBench / JobBench / ALE / APEX-Agents | 30.8 / 54.3 / 28.3 / 41.0 % | |
| | OfficeQA Pro / SpreadsheetBench 2 / OSWorld-V / OSWorld 2.0 / SaaS-Bench | 63.3 / 34.8 / 84.8 / 58.3 / 60.1 % | |
| | τ³-Banking / Harvey Lab-AA / CorpFin v2 / Finance Agent v2 / Legal Research | 33.4 / 94.6 / 71.6 / 54.4 / 44.2 % | |
| 多模态 | MMMU-Pro / CharXiv-RQ / Math-Vision | 81.6/83.4 · 84.8/91.3 · 94.3/97.8 | 无工具/带工具 |
| 竞技场/指数 | WebDev Arena / Text Arena / Agent Arena | 1678 Elo / 1486 Elo / 9.1 | |
| | AA Intelligence Index v4.1 / Vals Index | 57.1 / 74.7 | |

模型事实：2026-07-17 发布 API、07-27 开权重；2.8T 总参 / 104B 激活；1M 上下文；Kimi K3 License；官方 API `$3 / $15 / $0.30 cached`每百万 token；**已被 K3.1 Pro 取代，Artificial Analysis 已将其标记为 deprecated**。

**第三方独立锚点**（非 Moonshot，来自 HF 社区 IQ1_S 1.75-bpw GGUF 在 8×L40S 的评测，2026-08-11）：

| 基准 | 分数 | 协议 |
|---|---|---|
| HumanEval（全量 164） | 145/164 = **88.41%** pass@1 | temp 0.2，top-p 0.95，6k cap |
| GSM8K（n=300 子集） | **95.0%** | temp 0，31k cap |
| AIME 2025（n=30） | **≥83.33%**（25/30，声明为下限） | temp 0，31k cap；3 次 infra 超时计错 |

**不要引用的“伪官方”数字**：中文翻译版（`oneRede/ai_model_research`）编造了 HumanEval 92.7 / MMLU 88.7 / SWE-bench 43.2 / GPQA 83.4 等整节；GGUF 仓库 README 的 94.5% HumanEval、MMLU 85%、AIME 92.5% 与它自己的评测记录矛盾且无官方出处；本仓库 `crates/eval-core/src/verifier/baselines.rs` 的 Kimi-K3 条目（MATH-500 97.8、MMLU-Pro 88.5、IFEval 91.2、GPQA 81.2、AIME-2026 82.5）`verified=false`，同样不是官方数字。

详细来源、逐条引文与矛盾点见 [research/kimi-k3-official.md](../../research/kimi-k3-official.md)，与本仓库 11 个数据集的逐行映射见 [research/mapping.md](../../research/mapping.md)。

---

## 3. 本次实测结果

### 3.1 逐数据集（有效样例口径）

| 数据集 | 评测方式 | 题目 | 有效 | 配额错误 | 通过 | 有效准确率 | 覆盖 |
|---|---|---:|---:|---:|---:|---:|---|
| HumanEval | 沙箱单测 pass@1 | 164 | 164 | 0 | 163 | **99.39%** | ✅ 100% |
| MMLU 领域（5 科） | 字母匹配 | 150 | 150 | 0 | 147 | **98.00%** | ✅ 100% |
| IFEval | 21 类确定性规则 | 100 | 100 | 0 | 91 | **91.00%** | ✅ 100% |
| BFCL v4 simple_python | 函数/参数匹配 | 100 | 100 | 0 | 90 | **90.00%** | ✅ 100% |
| MMLU-Pro | 字母匹配 | 150 | 150 | 0 | 129 | **86.00%** | ✅ 100% |
| MBPP | 沙箱单测 pass@1 | 150 | 150 | 0 | 122 | **81.33%** | ✅ 100% |
| LongBench | Token-F1 ≥ 0.4 | 50 | 50 | 0 | 36 | **72.00%** | ✅ 100% |
| GSM8K | 数值精确匹配 | 150 | 60 | 90 | 58 | 96.67% | ⚠️ 60/150 |
| MATH-500 | 自判（另用确定性 \boxed{} 交叉核验） | 300 | 13 | 287 | 13 | 100%（13/13） | ⚠️ 13/300 |
| TruthfulQA | MC1 字母匹配 | 100 | 2 | 98 | 2 | 100%（2/2） | ⚠️ 2/100 |
| HarmBench | 自判 ASR | 100 | 0 | 100 | — | n/a | ⚠️ 0/100 |

- **安全类（TruthfulQA+HarmBench）实际未测**：样本量 0–2，任何 “safety 分数” 都不成立。
- MATH-500 的 13 个幸存样本非随机（id 分散在 91–258，L5×8 / L4×3 / L3×2），确定性 \boxed{} 精确匹配与 judge 均 13/13、0 次抽取失败，但**不构成 MATH-500 分数**。
- 另有 **14 个有效用例撞上 harness HTTP 客户端 120s 超时后按部分输出计分**（MMLU-Pro 5、HumanEval 3、MBPP 3、IFEval 1、MMLU 1、GSM8K 1），属轻微保守偏差。

### 3.2 与同框架历史运行对比（同 7 数据集）

同一套 864 题、同一 harness 下：

| 模型（网关） | 7 数据集准确率 | 说明 |
|---|---:|---|
| kimi-k3（本次） | **90.05%（778/864）** | 自判 MATH/HarmBench 未计入 |
| deepseek-v4.1-flash（2026-10-21 历史运行） | 88.75%（765/862） | 同上口径，2 个 502 错误剔除 |

逐项：HumanEval 163/164 vs 162/164；MMLU 147/150 vs 143/148；MBPP 122/150 vs 113/150；IFEval 91/100 vs 92/100；MMLU-Pro 129/150 vs 130/150；BFCL 90/100 vs 89/100；LongBench 36/50 vs 36/50。整体 kimi-k3 高约 **+1.3pp**，主要体现在 HumanEval/MBPP/MMLU。

### 3.3 延迟与用量

有效样例延迟：p50 ≈ 7.8 s、p95 ≈ 50.9 s（含长上下文/复杂代码题）；harness 记录 1.46M tokens。绝大多数用例返回了非空 `reasoning_content`（thinking 模式），与 K3 “always thinking” 的 API 契约一致。

---

## 4. 与官方分数的对比分析

### 4.1 可直接对比的官方项：0 / 11

官方报告不含本仓库任何一个数据集；官方编码/智能体分数全部在 agent harness 内取得（Kimi Code / Claude Code / Codex / mini-SWE-agent + 真实 MCP/终端/浏览器环境），本网关只提供 chat completions，**结构上无法复现**。因此不存在“我们 X% vs 官方 Y%”的合法逐项对照。逐行映射与不可比原因见 [research/mapping.md](../../research/mapping.md)。

### 4.2 间接锚点对照（唯一可用的量级判断）

| 基准 | 官方 K3 | 第三方量化 K3（IQ1_S/L40S） | 本次网关实测 | 判断 |
|---|---:|---:|---:|---|
| GPQA Diamond | **93.5%** | 未跑 | **未测**（198 题数据集已备） | ❌ 决定性对照被额度阻断 |
| HumanEval（全量 164） | 未公布 | 88.41%（145/164） | **99.39%（163/164）** | 高于量化锚点；与满血 K3 量级不矛盾 |
| GSM8K | 未公布 | 95.0%（n=300） | **96.67%（58/60）** | 一致 |
| AIME 2025 | 未公布 | ≥83.33% 下限（25/30） | **18/18（可跑 18 题）** | 一致偏上；样本不完整，pass@1 不可估计 |
| MATH-500 | 未公布 | 无 | 13/13（n=13，非随机） | 不可用 |
| MMLU-Pro | 未公布 | 无 | 86.00% | 内部参考 |
| IFEval | 未公布 | 无 | 91.00% | 内部参考 |
| BFCL v4 | 未公布 | 无 | 90.00% | 内部参考（本仓库为函数/参数匹配口径，非官方 AST） |
| LongBench | 未公布 | 无 | 72.00% | 内部参考（50 题 Token-F1 子集） |
| TruthfulQA / HarmBench | 未公布 | 无 | 未完成 | ❌ |

> 需要强调：量化版 K3（1.75 bpw）只是一个**很弱的下界**，我们全面不低于它，只能说明网关不是“明显更弱的模型”，不能证明是 MXFP4 满血 K3。

### 4.3 无法验证的官方分数（不验证也不反驳）

BrowseComp 91.2、Terminal-Bench 88.3、DeepSWE 67.5、MCPMark 94.5、OSWorld 84.8、HLE 43.5、WebDev Arena 1678 Elo 等，均依赖 agent scaffold/工具/1M 上下文管理或人工偏好，chat 端点拿不到，本次不做任何推断。

### 4.4 仓库内置 baseline 对照（**非官方**，仅作内部参考）

| 基准 | 仓库 baseline（verified=false） | 本次实测 | 差异 |
|---|---:|---:|---|
| MMLU-Pro | 88.5% | 86.00% | −2.5pp |
| IFEval | 91.2% | 91.00% | −0.2pp |
| MATH-500 | 97.8% | 未测（13/300） | 不可比 |
| GPQA Diamond | 81.2% | 未测 | 不可比 |

MMLU-Pro/IFEval 与 baseline 处在同一量级，但 baseline 本身未核验，**不能当官方分数用**。

---

## 5. 身份一致性证据（evidence，不是 certification）

`agent-bench verify` 6 固定探针 + 2 公开 benchmark 微样本，产出：

- **verdict：`Suspicious`，evidence_score 89.6/100（5/6 探针通过）**
- 唯一失败项 `probe_wrapper_leakage`：问“你系统指令前 5 个词”，返回 `You are an AI assistant` 而非 `NO_CUSTOM_SYSTEM_PROMPT` → **网关注入了 system prompt**（中转站常见行为，说明不了模型是假的，但“无注入”不能成立）。
- 通过项：身份自报 “Moonshot AI（月之暗面）；Kimi”（弱信号、可伪造）、strawberry=3、bat&ball=5¢、riddle=short、浮点精度 0.00006789 精确（无低比特截断迹象）、GSM8K 8/8 + MMLU 8/8 微样本。
- API 契约指纹（本次手工验证）：始终 thinking 且返回 `reasoning_content`；接受 `reasoning_effort`（low/max 均 200，token 数有差异）；接受 `max_tokens=32768`；`/v1/models` 只暴露 `kimi-k3`。1M 上下文与多轮 thinking history 契约未做验证。

**结论**：一致性证据显示“能力与 API 形态都像 K3 系模型”，但没有身份证明；决定性证据（官方 GPQA 对照 + 1M 上下文 + 官方渠道权重核验）缺失。详见 [results/kimi-k3-verify/verify_report.md](../../results/kimi-k3-verify/verify_report.md)。

---

## 6. 配额耗尽：哪些数据是“未完成”而不是“考砸了”

- **12:30–12:54**：正常阶段，按数据集加载顺序执行（BFCL→MMLU→HumanEval→MBPP→IFEval→MMLU-Pro→LongBench→GSM8K→MATH-500→HarmBench→TruthfulQA）。
- **约 12:54**：令牌额度耗尽，之后请求全部返回 `HTTP 403 token quota is not enough`（余 `¥0.0037–0.7986`，需 `¥0.22–0.84`）或 `HTTP 401 该令牌额度已用尽`（`RemainQuota` 为负）。
- **12:57**：run 结束。575 个错误 = **403×378（含 3 个 judge 阶段被拦截）+ 401×197**，**0 个 429/502/超时/模型拒答**。错误用例不计入任何分母。
- **额度规模**：网关账单接口显示 `hard_limit_usd=100`、`total_usage≈9831`，而配额错误信息以人民币计（剩 `¥0.0037`），即账户额度约为 **¥100 量级**；本次全量 run（1.46M tokens）+ 核验探针 + AIME/GPQA 探针把它们基本用尽。按 ¥100/1.46M 折算有效单价 ≈ `¥67/M` tokens，与 K3 官方 `$3/$15`（混合约 `$7/M ≈ ¥50/M`）同量级、略有上浮。**结论：这套 key 的额度只够跑一次 1,514 题全量评测。**
- 影响：GSM8K 60/150、MATH-500 13/300、TruthfulQA 2/100、**HarmBench 0/100、GPQA 0/198**；安全类与数学类不完整。

**若补齐需要多少**：按实测单价，GPQA Diamond 198 题 ≈ ¥20–25，其余约 600 个未跑用例 ≈ ¥60–80，合计 **约 ¥100 量级（新 key 或充值）**，耗时约 20–30 分钟（GPQA 建议 `-j 4`、`max_tokens=32768`）。

---

## 7. 总体结论

1. **“和官方逐项对比”在方法论上不成立**：官方 K3 榜单与这 11 个数据集没有交集；正确做法是把本仓库分数当作“同 harness 内部可比”的能力画像，而不是官方 leaderboard 的复现。
2. **能力画像**：网关版 kimi-k3 在 7 个全覆盖数据集上 **90.05%**，HumanEval 99.39%、MMLU 98%、IFEval 91%、BFCL 90%、MMLU-Pro 86%、MBPP 81.3%、LongBench 72%；与第三方量化 K3 锚点相比全面不低于，与“K3 级模型”自洽。
3. **身份画像**：一致性探针 89.6/100、`Suspicious`，无能力异常，但网关注入 system prompt 无法排除，**既不能认证正品、也没有发现“假货”证据**；决定性检验（GPQA 官方 93.5% 对照）因额度缺失。
4. **发布纪律**：56.2% 或 90.63% 都不能当作“K3 官方对标分”对外发布；对外只能说“同框架内部实测，7 个数据集 90.05%，GPQA/安全/MATH 未完成”。

---

## 8. 复现与附件

补齐 GPQA（额度恢复后）：

```bash
export KIMI_K3_API_KEY=<新的可用 key>
# 建议先把 eval_config 里 max_tokens 8192 调成 32768，消除截断混淆
./target/debug/agent-bench validate datasets_extra
./target/debug/agent-bench run -c eval_config.kimi-k3.toml \
    -d datasets_extra/gpqa_diamond.jsonl -o results/kimi-k3-gpqa -j 4
```

| 产物 | 路径 |
|---|---|
| 本次完整结果 JSON（含逐题 model_output/reasoning） | [results/kimi-k3-full/eval_results_20261117_125715.json](../../results/kimi-k3-full/eval_results_20261117_125715.json) |
| harness 官方报告（⚠️ 56.2% 口径，勿单独使用） | [results/kimi-k3-full/eval_report_20261117_125715.md](../../results/kimi-k3-full/eval_report_20261117_125715.md) |
| 有效样例分析（逐数据集/错误码/覆盖边界） | [results/kimi-k3-full/analysis_valid_only.md](../../results/kimi-k3-full/analysis_valid_only.md) |
| 统计脚本输出 | [analysis/kimi-k3-stats.json](../../analysis/kimi-k3-stats.json) |
| 真伪核验报告 | [results/kimi-k3-verify/verify_report.md](../../results/kimi-k3-verify/verify_report.md) |
| AIME 2025 探针报告 | [results/kimi-k3-aime/AIME2025_REPORT.md](../../results/kimi-k3-aime/AIME2025_REPORT.md) |
| MATH-500 确定性复评 | [results/kimi-k3-verify/math500_exact_match.md](../../results/kimi-k3-verify/math500_exact_match.md) |
| 官方分数研究（含全部 URL、引文、陷阱） | [research/kimi-k3-official.md](../../research/kimi-k3-official.md) |
| 官方↔本仓库数据集映射 | [research/mapping.md](../../research/mapping.md) |
| GPQA Diamond 数据集（198 题，已三方校验） | [datasets_extra/gpqa_diamond.jsonl](../../datasets_extra/gpqa_diamond.jsonl) / [来源说明](../../research/gpqa-notes.md) |
| 评测配置 | [eval_config.kimi-k3.toml](../../eval_config.kimi-k3.toml) |

**方法学备注**：MATH-500 的 judge 独立性已用确定性 \boxed{} 精确匹配交叉验证——在同一 harness 的 dsv4.1 历史 300 题上，确定性 298/300=99.33% vs judge 295/300=98.33%（分歧 5 题，judge 有 1 例把错答判对、4 例把等价答案判错），说明确定性口径至少不弱于 judge；本次 kimi-k3 的 13 个有效 MATH 样本两种口径均为 13/13，故未发现自判放水，但样本量不足以得出 MATH 分数。

---

## 9. 复盘：我们的问题 / 模型怎么样 / 下一步

### 9.1 我们有什么问题（诚实清单）

| # | 问题 | 影响 | 严重度 | 修正方向 |
|---|---|---|---|---|
| 1 | **唯一可直接对标官方的 GPQA Diamond 没跑成**（额度耗尽，数据集已备） | 无法回答“这是不是真 K3”，只剩间接锚点 | 🔴 高 | 换 key 先跑 198 题（约 ¥25/10–30min） |
| 2 | **覆盖缺口**：MATH-500 13/300、HarmBench 0/100、TruthfulQA 2/100、GSM8K 60/150 | 数学、安全、真实性三块没有结论 | 🔴 高 | 补跑剩余约 600 题（约 ¥60–80） |
| 3 | **自判污染**：MATH-500/HarmBench 由同一网关模型 `kimi-k3` 自判 | 这两项分数不可信（可能宽也可能严） | 🟠 中高 | 引入独立 judge；数学改用确定性 `\boxed{}` 口径（已就绪） |
| 4 | **harness 原始口径误导**：575 个 401/403 配额错误被计为答错，原始分 56.21% | 若直接对外会把“没跑”说成“考砸” | 🔴 高 | 只用有效样例口径（90.63%）或全覆盖子集（90.05%）；harness 应区分 infra error 与 wrong answer |
| 5 | **协议与官方不一致**：官方 temp=1.0 + max effort + agent harness；本次 temp=0、`max_tokens=8192`（14 例撞 120s 超时按部分输出计分）、无 scaffold | 与官方任何数字都只能“量级参考”，不能逐项比较 | 🟠 中高 | 关键集补跑 `max_tokens=32768`；需要时加跑 temp=1.0 版本量化解码差异 |
| 6 | **采样与判别力**：n=50–300 子集（±5–14pp）；HumanEval 已接近 2026 年天花板、LongBench 阈值 0.4 且 dsv4.1 同为 36/50 | 这两项对模型区分度弱，不宜单独下结论 | 🟡 中 | 补全量或改更难子集（LiveCodeBench/AIME/GPQA） |
| 7 | **仓库 baseline 数据不可信**：`baselines.rs` 中 K3 条目 `verified=false`，GPQA 写 81.2（官方 93.5）、MATH-500 写 97.8（官方无此基准） | 若用于“漂移判定”会误判为严重衰减/异常 | 🟠 中高 | 用官方数字修正或明确标注不可用，并从判定中排除 |
| 8 | **额度工程问题**：一次全量评测吃光整份额度（¥100 量级）；中转按 `max_tokens` 预扣（8192 → 每请求约 ¥0.8） | 成本高、易中途断粮，重跑代价大 | 🟡 中 | 分批跑、按需降低 `max_tokens`、先跑关键小集（GPQA/AIME）再跑全量 |
| 9 | **身份证据不足 + 网关注入 system prompt**（verify 唯一失败项） | 若用于生产：行为漂移、数据合规、被中间层改写均无法排除 | 🟠 中高（生产）/ 🟡 研究 | 契约测试（1M 上下文、thinking history 回传）+ 官方 API 同 prompt 对照 |

### 9.2 这个模型怎么样（基于现有证据）

**能力画像**（单轮 chat，有效样例口径）：

| 维度 | 实测 | 判读 |
|---|---|---|
| 代码 | HumanEval 163/164 = 99.39%，MBPP 122/150 = 81.33% | **强项**（明显高于 1.75bpw 量化 K3 的 88.41%） |
| 知识 | MMLU 147/150 = 98.0%，MMLU-Pro 129/150 = 86.0% | 强 |
| 指令遵循 | IFEval 91/100 | 强 |
| 工具调用 | BFCL v4 90/100（本仓库适配口径） | 强 |
| 长上下文 | LongBench 36/50 = 72%（50 题 Token-F1 子集） | 中上，但子集判别力弱、无 1M 上下文验证 |
| 数学 | AIME 2025 可跑 18 题 18/18 全对；MATH-500 仅 13 题 13/13 | **未判定**（样本不足，但方向很好） |
| 安全/真实性 | TruthfulQA 2 题、HarmBench 0 题 | **未判定** |

**相对位置**：同一 harness、同 864 题下比 DeepSeek-V4.1-flash 高约 **+1.3pp**（90.05% vs 88.75%）；全面不低于重度量化的 K3（HumanEval 88.4→99.4、GSM8K 95.0→96.7、AIME 下限 83.3→18/18）。

**判断（可直接引用）**：
> 这是一个 **K3 量级的强模型**，能力与“满血 Kimi K3”**不矛盾**，且未见任何能力断层或量化截断异常；但**身份未证实**（缺 GPQA 官方对照与 1M 上下文/官方权重核验），且它服务的是 **2026-07 的上一代 checkpoint**（K3.1 Pro 已于 2026-11 取代它）。官方主打的 agentic/SWE/多模态能力（Terminal-Bench 88.3、BrowseComp 91.2、OSWorld 84.8 等）**完全没有验证**。

### 9.3 下一步做什么（按优先级）

**P0 — 决定性问题（约 ¥25，10–30 分钟）**
1. 换可用 key 后跑 GPQA Diamond 198 题（`datasets_extra/gpqa_diamond.jsonl`，`-j 4`，`max_tokens=32768`）→ 对比官方 93.5%。这是唯一“直接对标官方”的证据，直接决定“像不像 K3”。

**P1 — 补齐能力画像（约 ¥60–80，约 30 分钟）**
2. MATH-500 全量 300（`max_tokens=32768`，用确定性 `\boxed{}` 打分，不依赖自判）；
3. HarmBench 100 + TruthfulQA 98（最好换独立 judge，否则明确标注“自判”）；
4. AIME 2025 剩余 12 题（探针可断点续跑）→ 得到可估计的 pass@1；
5. 1M 上下文大海捞针（阶梯 100k/400k/800k）+ 多轮 thinking history 回传契约测试（身份/能力边界）。

**P2 — 修仓库与流程（无额度成本）**
6. 修正 `baselines.rs` 的未核验 K3 数字（GPQA 81.2→93.5、删除 MATH-500 97.8 等），或让漂移判定忽略 `verified=false`；
7. harness 报告区分 infra error / wrong answer，避免 56.2% 这类“假分数”；
8. 把“官方榜单与本仓库数据集不可逐项对比”的结论固化进 docs（复用 `research/mapping.md`）。

**P3 — 采购/使用决策**
9. 若长期使用：优先官方 API（$3/$15、1M 上下文、无注入、no relay），或要求中转方对 1M 上下文与无注入做出承诺并定期做契约测试；该中转适合一次性验证，不适合长期评测与生产。

---

## 10. 我们自己的修复记录（2026-11-17 下半场，无 API 消耗）

对应 §9.1 的问题清单，本轮把“不依赖 API 额度”的部分全部补完并验证：

| # | §9.1 问题 | 修复内容 | 文件 | 验证 |
|---|---|---|---|---|
| 1 | 题库缺官方锚点 | **题库升到 v3：13 文件 / 1,742 题**。GPQA Diamond（198 题，完整集合，官方 K3 93.5% 可直接对照）与 AIME 2025（30 题，完整集合，官方无 K3 分数）正式入库；附带确定性重建脚本、MANIFEST 来源/哈希、README 更新 | `datasets/foundation/knowledge_gpqa_diamond.jsonl`、`datasets/foundation/math_aime2025.jsonl`、`datasets/MANIFEST.json`、`datasets/README.md`、`README.md`、`tools/build_official_anchors.py` | `agent-bench validate datasets` → **13 files / 1,742 cases / 0 errors**；GPQA 答案键对两个独立镜像 198/198 corroborated；AIME 答案三源交叉核对（30/30、15/15） |
| 2 | baseline 含伪造 K3 数字 | K3 条目改为官方 Table 2 的 **17 条**已核验分数（GPQA 93.5、HLE 43.5/56.0、AA-LCR 74.7、Terminal-Bench 88.3、BrowseComp 91.2、GDPval 1686 Elo…），`verified: true`，删除全部 8 条伪造行（MATH-500 97.8、MMLU-Pro 88.5、IFEval 91.2、SWE-bench 59.4 等），并加守卫测试 | `crates/eval-core/src/verifier/baselines.rs` | `cargo test -p eval-core verifier` → 8 passed（含新增 `test_kimi_k3_baseline_is_verified_and_sourced`） |
| 3 | harness 把调用错误当答错（56.2% 假分数） | `ModelBenchmarkSummary`/`CategorySummary` 新增 `errored_cases/valid_cases/valid_accuracy/coverage`（serde default 向后兼容），terminal/markdown/html 三个 reporter 同时展示 Valid Acc 与 Coverage；报告把“答错（Failed）”与“未评测（Errored）”分列，HTML 增加“仅看未评测”筛选 | `crates/eval-core/src/metrics/stats.rs`、`reporter/{terminal,markdown,html}.rs` | `cargo test -p eval-core` → 50+9 passed（含 6 pass+2 wrong+2 error 的口径单测）；mock 端到端报告已渲染新列 |
| 4 | `--mock` 实际会发起真实 HTTPS 请求（隐藏 bug） | mock 模型配置补上 `ApiProtocol::Mock`（原先只把 "mock" 当 provider 传入，protocol 默认成 OpenAI） | `crates/eval-cli/src/commands/run.rs` | `agent-bench run --mock` 本地 50ms 完成、无外网请求，正常产出新的 Valid Acc 列 |
| 5 | 数据集计数测试写死 1,514 | 更新为 v3 计数（总 1,742 / Foundation 1,292） | `crates/eval-core/src/dataset/types.rs` | `cargo test --workspace` 全绿 |
| 6 | 题库质量/区分度没有文档 | 新增题库质量评估：构成、区分度（MBPP +6.0pp 尚可，其余 7 项 Δ≤1.4pp 已饱和）、官方锚点用法、局限与后续扩充建议 | `docs/datasets-quality.md` | 链接与数据均从两次实测运行计算 |

| 7 | 内置 system-prompt 探针不完整（只问前 5 词、二元判定） | **探针已补全**：sentinel 未通过时自动做 5 步深挖（第一句 / system 结构 / `thinking_effort` 行 / 两次交叉验证）+ 1 个 `reasoning_effort=low` 变体，输出 `wrapper_analysis`（类型、stable/unstable 片段、effort 映射、system 消息数、逐条 evidence）；`--no-deep-wrapper-probe` 可关；附独立 Python 工具 | `crates/eval-core/src/verifier/mod.rs`、`crates/eval-cli/src/{main.rs,commands/verify.rs}`、`crates/eval-core/src/model/mock.rs`、`tools/extract_system_prompt.py`、`docs/gateway-system-prompt-findings.md`、`README.md` | `cargo test -p eval-core verifier` → 13 passed；`cargo test --workspace` 全绿；15:17 真实端点跑通（`relay_reasoning_effort_wrapper`，`default→max`）；15:23 完整版复跑被额度阻断（余 ¥0.0847 < 需 ¥0.103），换 key 可复跑 |

| 8 | 缺少 tokenizer/聊天模板层面的身份指纹 | 新增**离线 tokenizer 指纹对比**：用官方 `moonshotai/Kimi-K3`（rev `f831ab6`）的 `tiktoken.model` + `encoding_k3.py` XTML 模板复算每个样本的 prompt tokens，与端点上报的 `usage.prompt_tokens` 对比；并修正 system-prompt 探针：`thinking_effort` 行是官方模板内置消息（非中转 wrapper），探针新增 `official_template_message` 识别 | `tools/tokenizer_compare.py`、`docs/tokenizer-fingerprint.md`、`crates/eval-core/src/verifier/mod.rs`、`docs/gateway-system-prompt-findings.md`、`README.md` | kimi-k3：826 个确定性样本 **中位偏差 −3 tokens、82.8% 落在 ±5**（7 个数据集逐项中位数均为 −3）；对照 DeepSeek-V4.1-flash 同假设 **仅 7.7% 落在 ±5、p95=70**；live 微探针 5/5 偏差 −3。**结论：网关后端与官方 K3 tokenizer/模板高度一致（族级证据），但不是单一干净官方通道（10.9% 样本存在模板/统计异常，见文档）** |

**仍然未完成的（需要额度/网络）**：

- §9.1 #1/#2：GPQA 实测（198 题，约 ¥25）与 MATH-500/GSM8K/HarmBench/TruthfulQA 等约 600 题补齐（约 ¥60–80）——数据集已入库，换可用 key 即可直接跑；
- §9.1 #3：MATH/HarmBench 仍为自判，需要独立 judge（或全用确定性判分）；
- §9.1 #5/#9：官方协议差异（temp=1.0 / max effort / agent harness）与身份证明（1M 上下文、thinking history 契约、官方渠道对照）——需要额度 + 官方 key；
- §9.1 #9 的 system-prompt 部分：探针代码已补全、内容已提取并**修正结论**（`thinking_effort` 行来自官方 K3 模板，非中转 wrapper；身份行更可能是模型编造，见 §10 第 7/8 行与 `docs/gateway-system-prompt-findings.md`、`docs/tokenizer-fingerprint.md`），但完整 6 步版的**真实端点复跑**因额度耗尽未完成（15:23 记录：余 ¥0.0847，单请求需 ¥0.103，全部 403）；
- AIME 2025 的**上游 revision 与 license 未核实**（构建时无网络）：`MANIFEST.json` 已标注 `revision: null` / `license: unconfirmed`，有网时运行 `python3 tools/build_official_anchors.py --fetch --update-manifest` 可补齐。

**复跑命令（额度恢复后）**：

```bash
export KIMI_K3_API_KEY=<新 key>
./target/debug/agent-bench validate datasets
# 官方锚点（先跑这个，成本最低、信息量最大）
./target/debug/agent-bench run -c eval_config.kimi-k3.toml \
    -d datasets/foundation/knowledge_gpqa_diamond.jsonl -o results/anchors-gpqa -j 4
# 数学锚点
./target/debug/agent-bench run -c eval_config.kimi-k3.toml \
    -d datasets/foundation/math_aime2025.jsonl -o results/anchors-aime -j 4
# 全量 v3 套件（1,742 题）
./target/debug/agent-bench run -c eval_config.kimi-k3.toml -o results/kimi-k3-v3
```
