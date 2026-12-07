# 评测工具竞品分析与对齐清单

> 调研时间：2026-12-07。信息来自各项目官方文档/GitHub；产品迭代快，具体能力以官方为准。
> 目的：回答“市面上还有哪些测试工具、我们还缺什么、先补什么”。

## 1. 市场地图

| 类别 | 代表工具 | 核心定位 |
|---|---|---|
| 学术 benchmark 框架 | **lm-evaluation-harness**（EleutherAI）、**OpenCompass**（上海 AI Lab）、**HELM**（Stanford） | 大规模静态 benchmark、few-shot、leaderboard 复现 |
| 综合评测平台 | **EvalScope**（阿里 ModelScope）、**Inspect AI**（UK AISI） | 文本/多模态/Agent 评测 + 压测 + 可视化，benchmark 数量极多 |
| 应用/CI 评测 | **promptfoo**、**DeepEval**、Braintrust、LangSmith/Langfuse、W&B Weave | Prompt/模型/RAG 回归测试、断言、CI 集成、可观测 |
| 推理性能压测 | **EvalScope stress test**、**vLLM bench**（serve/sweep/throughput/latency）、**GenAI-Perf**（NVIDIA）、Locust/k6 | 并发/RPS 扫描、TTFT/TPOT/ITL、SLA 调优、服务端指标 |
| Agent / 环境 benchmark | **SWE-bench**、**τ-bench/τ²/τ³**、**Terminal-Bench**、**WebArena/OSWorld**、**GAIA**、**BFCL** | 真实仓库修 bug、工具/对话、终端、浏览器/OS、深度搜索、函数调用 |
| 安全 / 红队 | **garak**（NVIDIA）、**PyRIT**（Microsoft）、**promptfoo red team**、HarmBench/JailbreakBench | 越狱、注入、有害内容、数据泄露扫描 |
| 排行榜 / 第三方 | **Artificial Analysis**、**LMArena**、Open LLM Leaderboard | 独立跑分、人类偏好 Elo、综合指数 |

### 各工具的关键能力（与我们对齐相关）

- **EvalScope**：100+ LLM benchmark、VLM/AIGC/Agent（SWE-bench、τ-bench、Terminal-Bench、GAIA、BFCL、MCP）、stress test（并发/SLA 自动调优/多轮/AgentX）、Arena 模式、OpenCompass/VLMEvalKit/RAGAS/MTEB 后端、可视化。([docs](https://evalscope.readthedocs.io/en/latest/))
- **Inspect AI**：200+ 预置 eval；Task/Solver/Scorer 组合；ReAct/Deep/Multi-Agent；MCP 工具；Docker/K8s/Modal 沙箱；样本级 log viewer 与 VS Code 插件；缓存、并行、分片、早停、tracing；支持外部 Agent（Claude Code/Codex/Gemini CLI）。([docs](https://inspect.aisi.org.uk/))
- **promptfoo**：声明式 YAML 测试、断言/指标、矩阵对比、缓存、CI/CD、Web viewer、自动红队（插件/策略/NIST 框架）。([docs](https://www.promptfoo.dev/docs/intro/))
- **vLLM bench**：`serve`/`throughput`/`latency`/`sweep` 子命令，固定 QPS/并发扫描、Pareto 图、服务端指标。([docs](https://docs.vllm.ai/en/latest/benchmarking/))
- **lm-evaluation-harness**：数百个学术任务、few-shot、HF/vLLM 后端、leaderboard 复现。([repo](https://github.com/EleutherAI/lm-evaluation-harness))
- **OpenCompass**：中文/多语言 benchmark 覆盖广，支持多种推理后端与分布式评测。([repo](https://github.com/open-compass/opencompass))
- **garak**：LLM 漏洞扫描器，探针族覆盖越狱、提示注入、数据泄露、毒性等。([repo](https://github.com/NVIDIA/garak))

## 2. 我们目前的定位与优势

`agent-bench` 是 Rust 实现的**证据优先**评测框架，已有：

- 16 个公开 benchmark / 1,884 题，数据血缘（MANIFEST：URL/revision/license/SHA256）；
- 多协议（OpenAI Chat/Responses、Anthropic、Gemini）+ bwrap 沙箱 + 真实代码执行；
- 确定性 evaluator 优先 + Judge + **valid_accuracy/coverage/错误分类**；
- **模型验真**：行为探针 + tokenizer/chat-template 指纹（主流工具都不做中转验真，这是差异点）；
- 独立性能测试 `perf`：并发梯度、TTFT/ITL/TPOT、RPS、聚合吞吐、prefix cache 冷热 TTFT、95% CI；
- 自服务评测包（外部端点一条命令）+ 大屏 + 可复现报告。

## 3. 对齐清单（按优先级）

> 状态（2026-12-07）：P0-2 回归门禁 ✅、P0-3 judge 重复一致性 ✅、P0-5 污染检测 ✅；
> P1-5 样本 trace 查看 ✅（CaseInspector）、P1-4 安全探针 ✅（内部 smoke，非 benchmark）、P1-6 成本/OTel JSONL ✅；
> P0-1（pass@k）部分（CI/McNemar 已有）；P0-4 数据面已完成 AIME 2026 / SimpleQA / LongBench-v2（16 文件 / 1,884 题），HLE 因 gated 未接入；
> P1-1/2/3 原始数据已抓取（SWE-bench Lite 300、τ-bench、Terminal-Bench 仓库），但执行需官方 Docker 镜像 + 有效模型 key；见 [docs/external-benchmarks.md](external-benchmarks.md)。

### P0 — 直接影响“分数可不可信”

| # | 缺口 | 对标 | 建议 |
|---|---|---|---|
| P0-1 | **pass@k / maj@k / 置信区间** | lm-eval、Inspect | 对 code/math 支持 `--k 1,4,8` 与多次采样；报告加 bootstrap 95% CI；跨模型差值做显著性检验 |
| P0-2 | **回归门禁**：新旧 run 对比、显著退化报警 | promptfoo、Inspect | `compare --baseline run.json`：共同题集、逐题 diff、退化列表、退出码；CI 可直接卡 |
| P0-3 | **judge 偏差控制** | Inspect/学术实践 | 交换 A/B 顺序、长度惩罚、同题重复一致性；报告标注 self-judge / position bias 检查 |
| P0-4 | **数据面扩展（高价值优先）** | EvalScope/Inspect | ✅ AIME 2026 / SimpleQA / LongBench-v2 已接入（2026-12-07）；HLE 因 gated 未接入；待补：MMLU-Pro 全量、BFCL multi-turn；再考虑 VLM（MMMU/OCRBench） |
| P0-5 | **污染/泄漏检测** | HELM 等 | n-gram 重叠、训练集污染提示；至少在上线 benchmark 时给数据来源与时间窗 |

### P1 — Agent / 安全 / 可观测

| # | 缺口 | 对标 | 建议 |
|---|---|---|---|
| P1-1 | **SWE/终端类 Agent 环境** | EvalScope、Inspect | 接 SWE-bench Lite/Verified、Terminal-Bench；需要 Docker/K8s 沙箱与 repo patch 判定 |
| P1-2 | **τ-bench / MCP 工具** | EvalScope、Inspect | 多轮工具对话 + 用户模拟器；MCP client/server 工具接入 |
| P1-3 | **外部 Agent bridge** | Inspect | 允许 Claude Code/Codex/OpenHands 作为被测 agent，统一记轨迹与判分 |
| P1-4 | **安全红队套件** | garak/PyRIT/promptfoo | 越狱/注入/数据泄露探针族；与 HarmBench 分开报告 ASR/拒答率 |
| P1-5 | **样本级 trace 查看器** | Inspect View | 大屏增加逐题轨迹/工具调用/耗时瀑布；当前只有汇总与失败片段 |
| P1-6 | **OpenTelemetry/成本导出** | 平台类工具 | 每请求 span（模型、token、成本、错误 kind），接 Langfuse/W&B 可选 |

### P2 — 平台化 / 多模态 / 生态

| # | 缺口 | 对标 | 建议 |
|---|---|---|---|
| P2-1 | **Docker/K8s 沙箱后端** | Inspect | 现在只有 bwrap；Agent 任务需要镜像化环境 |
| P2-2 | **服务端指标** | vLLM bench、EvalScope | 自建 vLLM/SGLang 时抓 Prometheus（GPU/显存/KV/队列），补 perf 的服务端视角 |
| P2-3 | **多模态评测** | EvalScope/OpenCompass | MMMU/OCRBench/ChartQA；需要图片输入协议与 VLM 判分 |
| P2-4 | **RAG/Embedding 评测** | EvalScope（RAGAS/MTEB） | 检索指标（recall@k/nDCG）+ 生成忠实度 |
| P2-5 | **HF datasets / 后端集成** | lm-eval/EvalScope | 直接加载 HF dataset；可选 OpenCompass/VLMEvalKit 作为后端 |
| P2-6 | **AIGC 评测** | EvalScope | 文生图/编辑评测（T2I、GenAI-Bench 等） |

## 4. 差异化建议

不要试图在“benchmark 数量”上追平 EvalScope/Inspect（它们有数百个任务和社区）。我们的优势应聚焦：

1. **渠道/中转验真**：tokenizer 指纹 + wrapper 探针 + 官方分数对照——这是采购/验收场景的刚需，主流工具空白；
2. **证据链**：manifest、数据集指纹、错误分类、valid/coverage 口径；
3. **Rust 单二进制 + 低依赖**：适合内网、CI、边缘评测；
4. **自服务评测包**：对方给端点/key/model，一条命令出报告。

建议路线：**先把 P0 的“统计可信 + 回归门禁”做扎实**（1–2 个迭代），再按需接 SWE/τ-bench（P1），最后再考虑多模态与平台化。

## 5. 参考链接

- EvalScope: https://evalscope.readthedocs.io/en/latest/
- Inspect AI: https://inspect.aisi.org.uk/
- promptfoo: https://www.promptfoo.dev/docs/intro/
- vLLM benchmarking: https://docs.vllm.ai/en/latest/benchmarking/
- lm-evaluation-harness: https://github.com/EleutherAI/lm-evaluation-harness
- OpenCompass: https://github.com/open-compass/opencompass
- HELM: https://crfm.stanford.edu/helm/
- garak: https://github.com/NVIDIA/garak
- PyRIT: https://github.com/Azure/PyRIT
- SWE-bench: https://www.swebench.com/
- τ-bench: https://github.com/sierra-research/tau-bench
- Artificial Analysis: https://artificialanalysis.ai/
