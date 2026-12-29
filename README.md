# 🦀 agent-bench: 可扩展的大模型与 Agent 评测框架

`agent-bench` 是一个基于 **Rust** 的模块化评测框架，包含多协议模型适配、Agent 轨迹执行、规则/Judge 判定、报告导出和 Vue 3 可视化大屏。

> **定位说明**：这是一个工程化评测框架/可视化原型，不是“官方权威认证系统”。内置探针、基线库和数据集都有明确局限；请阅读文末的 [限制与诚实声明](#限制与诚实声明)。

<p align="center">
  <a href="https://github.com/ifnodoraemon/agent-bench/actions/workflows/ci.yml"><img src="https://github.com/ifnodoraemon/agent-bench/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="License" />
  <img src="https://img.shields.io/badge/Rust-1.80%2B-orange.svg" alt="Rust" />
  <img src="https://img.shields.io/badge/datasets-1%2C742%20cases-success.svg" alt="Datasets" />
</p>

> **给 AI 代理**：仓库根目录的 [AGENTS.md](AGENTS.md) 写明了构建/测试/评测命令、关键约定与已知坑，Claude Code / Codex / Cursor / DSH 会优先读取它。

<div align="center">
  <img src="docs/images/dashboard_dark.png" alt="agent-bench Dashboard Dark Preview" width="100%" />
</div>

<details>
  <summary><b>☀️ 点击展开浅色模式大屏 (Light Mode Preview)</b></summary>
  <br/>
  <img src="docs/images/dashboard_light.png" alt="agent-bench Dashboard Light Preview" width="100%" />
</details>

## ✨ 核心能力

- **16 个公开 benchmark 数据文件 / 1,884 条用例（v3 + P0-4，含 2 个 official-anchor 文件）**：
  - Foundation 1,434：MATH-500 300、GSM8K 150、HumanEval 164、MBPP 150、IFEval 100、MMLU-Pro 150、LongBench 50、GPQA Diamond 198、AIME 2025 30、AIME 2026 30、SimpleQA 100、LongBench-v2 12。
  - Official anchors：GPQA Diamond（198 题）是唯一有官方 Kimi K3 分数的单轮 benchmark（93.5%）；AIME 2025（30 题）官方未公布 K3 分数，只作外部数学锚点；其余数据源均无官方 K3 对照。
  - Agent 100：BFCL v4 simple_python 单轮函数调用（适配为函数名/参数匹配判定）。
  - Domain 150：MMLU 医学/法律/金融/科学/人文各 30。
  - Safety 200：TruthfulQA 100、HarmBench 100。
  - 真实 Web/SQLite 工具已实现：`search_web` 需 `AGENT_BENCH_SEARCH_ENDPOINT`；`database_query` 查询 workspace 内只读 SQLite。
  - 难度按数据源/抽样规则标注：L2 500、L3 591、L4 509、L5 284；L4+L5 共 **793** 条。
  - 每条用例带 `metadata.source_dataset/source_revision/license/official_metric`；`datasets/MANIFEST.json` 记录来源 URL、revision、许可、SHA256、抽样种子。
  - 数据由 `tools/build_public_datasets.py`（11 个公开子集）、`tools/build_official_anchors.py`（GPQA/AIME 两个 official-anchor 文件）与 `tools/build_extra_benchmarks.py`（AIME 2026 / SimpleQA / LongBench-v2，P0-4）可复现生成；上游 URL/revision/sha256 全部固定。除 GPQA Diamond、AIME 2025、AIME 2026 为完整集合外，其余是公开 benchmark 的**抽样子集**，不是全量官方 leaderboard。
- **Agent 执行**：Bash/文件/grep/calculator、只读 SQLite 查询、配置化 SearXNG 搜索、多轮 ReAct、工具轨迹记录、测试命令验证、轨迹 Judge。
  - `database_query` 在 workspace 内真实 SQLite（默认 `data/bench.db`）执行只读 SELECT/WITH；拒绝写、ATTACH、PRAGMA 和路径逃逸。
  - `search_web` 只在显式设置 `AGENT_BENCH_SEARCH_ENDPOINT`（SearXNG 兼容 JSON）时工作；未配置直接报错，不返回假结果。
- **多协议适配**：OpenAI Chat Completions、OpenAI Responses、Anthropic Messages、Gemini、Mock。
- **隔离执行**：
  - Linux 下使用 **bubblewrap (`bwrap`)**：host 根只读、仅 workspace 可写、无网络、独立 PID/mount/user namespace、清空环境变量、进程组超时 kill。
  - CodeExecution 同样在 bwrap 中运行，并阻断 `sys.exit`/`os._exit` 跳过测试的路径。
  - 未安装 bwrap 时默认拒绝执行；只有显式设置 `AGENT_BENCH_ALLOW_UNSANDBOXED=1` 才会降级运行（不建议）。
- **判分**：
  - exact_match 只接受精确匹配或数值等价，**不做子串匹配**。
  - regex 支持 `metadata.must_not_match` 负约束。
  - LLM Judge 使用独立 system prompt、不可信数据边界和 JSON 校验；解析失败直接失败，不做关键词猜测。
  - 硬规则失败不会再被 Judge “翻盘”。
- **多信号证据核验（不是“正品认证”）**：
  - 6 个固定探针 + 5 个动态对抗探针（含鹈鹕骑自行车动态 SVG）+ 2 次交叉审讯 + 可选的 GSM8K/MMLU 小样本 benchmark 交叉核验。
  - **系统提示词探针（补全版）**：sentinel（前 5 词）未通过时，自动再用低 `max_tokens` 客户端做 5 步分阶段深挖（第一句 / system 消息结构 / `thinking_effort` 行 / 两次重复交叉验证），外加一个 `reasoning_effort=low` 变体证明注入行是动态的；报告输出 `wrapper_analysis`（wrapper 类型、stable/unstable 片段、`reasoning_effort → thinking_effort` 映射），`--no-deep-wrapper-probe` 可关闭。单次出现的模型自述只进 unstable，不当证据。
  - **官方模板识别**：`wrapper_analysis.official_template_message=true` 表示只探测到官方 K3 chat template 内置的 `thinking_effort` system 消息（`encoding_k3.py` 生成，非中转私有注入），此时 sentinel 不适用，探针按“通过”处理并去掉“注入无法排除”风险标签。
  - **tokenizer 指纹（离线 + live）**：`tools/tokenizer_compare.py` 用官方 tokenizer + chat template 复算 prompt tokens，与端点上报的 `usage.prompt_tokens` 对比；支持 Kimi K3 与 DeepSeek-V4.1-Flash，`--live` 可直接打端点（详见 `docs/tokenizer-fingerprint.md`）。
  - 鹈鹕 SVG 探针要求被测模型输出完整动画 SVG；建议 target `max_tokens >= 8192`，否则容易被截断。
  - 输出统一 `signals[]` 证据矩阵与 `evidence_score`；裁定只有 `Consistent / Suspicious / Inconclusive / HighRisk`，不再输出 `Authentic`。
  - 可选独立 LLM auditor 只提供点评，不改变确定性通过/失败；公开 benchmark 小样本是能力证据，不是身份证明。
  - 未生成 verified 基线漂移时 **不伪造“实测基线分”**；基线库中 `verified=false` 的条目只展示、不参与判定。
- **可视化大屏**：排行榜、模型/渠道对比、用例检查、Pareto、雷达图、实时运行。
  - 默认绑定 `127.0.0.1`，启动时生成访问 token；浏览器通过 HttpOnly + SameSite=Strict Cookie 认证。
  - 默认禁止 Web 请求覆盖 `base_url/api_key/protocol`；如确需自定义端点，启动时加 `--allow-custom-endpoints`，且自定义 `base_url` 必须同时提供显式 `api_key`，Web 请求不允许 `env:` 形式。
- **报告**：JSON / Markdown / HTML（数据内嵌；图表依赖 CDN，离线时图表不可用）。

## 🚀 快速上手

### 0. 3 分钟无密钥体验（推荐第一次运行）

不需要任何 API key，也不需要 Node —— 仓库已带 `web/dist`，可直接看大屏：

```bash
cargo build --release
./target/release/agent-bench validate datasets          # 应为 1,884 条，返回 0
./target/release/agent-bench run --mock --limit 20      # 内置 mock，仅演示流程
./target/release/agent-bench dashboard --port 5173      # 终端会打印带 token 的 URL
```

> `--mock` 的结果是**演示数据**，不是真实模型分数；报告里会明确标注。

### 1. 依赖

- Rust 1.80+（workspace 使用 edition 2021）
- Linux + `bubblewrap`（Agent/CodeExecution 沙箱）
- Python 3（运行 Python 任务/测试）
- Node ≥20.19 或 ≥22.12（仅重建前端时需要；仓库已带 `web/dist`，看大屏不需要 Node）

```bash
# Debian/Ubuntu
sudo apt-get install bubblewrap python3
cargo build --release
```

### 2. 校验数据集（CI 门禁）

```bash
cargo run --bin agent-bench -- validate datasets
# 有错误时返回非 0；当前仓库 1,884 条应返回 0。
```

### 3. 配置真实模型

`eval_config.toml` 被 `.gitignore` 忽略，需要从示例复制：

```bash
cp eval_config.example.toml eval_config.toml
# 编辑 models/judge，并把密钥放在环境变量里：
export OPENAI_API_KEY=...
export ANTHROPIC_API_KEY=...
```

### 真实工具配置（可选）

```bash
# 真实搜索：只访问这个由运维配置的 SearXNG 兼容 JSON 端点；未配置时工具明确报错，不返回 fixture。
export AGENT_BENCH_SEARCH_ENDPOINT=http://127.0.0.1:8080/search
export AGENT_BENCH_SEARCH_API_KEY=optional-bearer-token

# SQLite：每个 workspace 初始化 data/bench.db（users/orders 样例表），database_query 用只读连接执行 SELECT/WITH。
```

数据再生成（需要网络、`datasets`/`huggingface_hub`）：

```bash
python3 tools/build_public_datasets.py --out datasets
cargo run --bin agent-bench -- validate datasets
```

`[judge]` 是可选的；`judge_repeats = 3` 可让同一题判 3 次取多数并报告分数区间（暴露 judge 抖动）。没有 judge 时：
- `llm_judge` 类型会失败并给出明确原因（不会回退到 exact_match）；
- `agent_trajectory` 中依赖 criteria 的主观题按规则评分为 0；
- 代码/数学等硬规则题仍可独立评测。

### 4. 运行评测

```bash
# 全量评测
cargo run --bin agent-bench -- run --config eval_config.toml

# 过滤类别 / 难度 / 评测类型
cargo run --bin agent-bench -- run --config eval_config.toml --category agent --limit 20
cargo run --bin agent-bench -- run --config eval_config.toml --category foundation --limit 20
cargo run --bin agent-bench -- run --config eval_config.toml --frontier --limit 20
cargo run --bin agent-bench -- run --config eval_config.toml --eval-type multiple_choice
cargo run --bin agent-bench -- run --config eval_config.toml --eval-type tool_call
cargo run --bin agent-bench -- run --config eval_config.toml --eval-type code_execution

# 无配置时的显式 Demo（不会静默用 mock 冒充真实模型）
cargo run --bin agent-bench -- run --mock --limit 20

# 断点续跑：读取旧结果，重跑失败用例，并把新结果合并回原模型结果
cargo run --bin agent-bench -- run --config eval_config.toml \
  --resume-failed results/eval_results_YYYYMMDD_HHMMSS.json

# 随机抽样
cargo run --bin agent-bench -- run --config eval_config.toml --sample-ratio 0.2 --seed 42
```

- 多模型并发有一个全局 `concurrency` 上限（不是每模型各一份）。
- 某个模型失败时会先保存成功模型的结果，然后以非 0 退出；不会再静默丢弃失败模型。
- `--resume-failed` 要求结果文件存在且可解析；找不到会直接报错。

### 4.1 离线重判（不请求模型）

用于把 evaluator/grader 修复回放到已有结果，避免端点非确定性污染对比：

```bash
cargo run --bin agent-bench -- rescore \
  results/dsv4.1-full-retry/eval_results_YYYYMMDD_HHMMSS.json \
  --output-dir results/dsv4.1-full-rescored
```

- 只重判确定性 evaluator：exact_match、regex、json_schema、code_execution、numeric、multiple_choice、f1、ifeval、tool_call。
- 结果 JSON 现在持久化 `tool_calls` 与 `finish_reason`，因此新产生的 BFCL 结果可以离线重判；旧版结果没有 `tool_calls` 时保留旧值并计数为 `non-deterministic preserved`。
- `llm_judge`、`agent_trajectory` 仍保留旧结果（需要 judge 调用/轨迹上下文）。
- 不请求任何模型；可用于 F1 边界、答案解析、代码测试等 grader 修复。

### 4.2 外部端点自服务评测（对方给端点 + key + model id）

```bash
export MY_KEY=...
./scripts/eval-remote-endpoint.sh \
  --base-url https://relay.example/v1 \
  --model deepseek-v4.1-flash \
  --api-key env:MY_KEY --limit 88
```

一条命令完成：数据校验 → 行为验真 → tokenizer 指纹 → 抽样 benchmark → `SUMMARY.md` / `summary.json`。不需要手写 TOML，配置里不含明文 key。详见 [docs/evaluation-kit.md](docs/evaluation-kit.md)。

### 4.3 结果分析（valid-only 口径）

```bash
agent-bench analyze results/<run>/eval_results_*.json --dataset datasets
```

输出有效准确率、coverage、逐数据集/题型、错误分类（401/403、超时、5xx、沙箱），替代历史临时脚本。

### 4.4 端点性能测试（独立于能力评测）

```bash
agent-bench perf \
  --base-url https://relay.example/v1 --model deepseek-v4.1-flash \
  --api-key env:MY_KEY --concurrency 1,8,32 --requests 16 --max-tokens 128 \
  --rate 8 --dataset datasets/foundation/knowledge_gpqa_diamond.jsonl \
  --turns 4 --cache-test --json-out perf.json
```

输出：P50/P90/P95/P99 延迟、TTFT、**chunk 级 ITL**、TPOT、单请求 TPS、聚合 tok/s、RPS、成功率、**缓存命中率 / 冷热 TTFT**、均值 95% CI。

缓存命中率仅按成功且同时上报有效 prompt/cached token 的请求加权；JSON 同时给出上报请求数和分母，缺失显示为 null，非 0%。冷/热 TTFT 为明确零/非零缓存样本的 P50，无对应样本则未知。TTFT 从首个 reasoning 或 content delta 计量，并非仅首个可见答案。
支持固定 RPS（`--rate`）、dataset 驱动 prompt（`--dataset`）、多轮上下文（`--turns`）、prefix cache 测试（`--cache-test`）、warmup、JSON 落盘。
与 EvalScope 相比仍缺：服务端 GPU/显存/KV 指标（端点不暴露）。

### 5. 历史结果、Elo 与回归门禁

```bash
# 排行榜 / Elo
cargo run --bin agent-bench -- compare results/

# 回归门禁：与基线逐题对比，McNemar 显著性 + bootstrap CI；退化则退出码 3
cargo run --bin agent-bench -- compare results/new/eval_results_*.json \
  --baseline results/old/eval_results_*.json --max-regression-pp 2
```

Elo 是“同题逐题比较”的粗略分，不是人类投票 Elo；不同运行集/不同题集之间的分数不可直接比较，且结果对题目顺序敏感。仅作参考。

### 6. 可视化大屏

```bash
cargo run --bin agent-bench -- dashboard --port 5173 --results results/
```

启动后终端会打印：

```text
http://127.0.0.1:5173/?token=<一次性令牌>
```

- 默认只监听 `127.0.0.1`；`--host 0.0.0.0` 会扩大暴露面，请自行加防火墙/反代。
- 打开带 token 的 URL 后，服务端写入 HttpOnly Cookie 并 302 到 `/`。
- API 还支持 `X-Auth-Token`/`Authorization: Bearer <token>`（便于 curl）。
- 默认拒绝跨站 POST，且响应不再带 `Access-Control-Allow-Origin: *`。
- 自定义端点：`dashboard --allow-custom-endpoints`；Web 请求不允许 `api_key=env:...`，且自定义 base_url 必须显式给 api_key，避免把服务端配置密钥转发到任意 URL。

### 7. 模型验真

```bash
# 静态探针（确定性；不会伪造 baseline drift）
cargo run --bin agent-bench -- verify -c eval_config.toml \
  -m deepseek-v4 -t DeepSeek-V4 --json

# 动态对抗 + 可选 LLM 点评（使用 config 中的 [judge]）
cargo run --bin agent-bench -- verify -c eval_config.toml \
  -m claude-opus-5-5 -t Claude-Opus-5.5 --agentic

# 无配置文件时显式用 mock 演示
cargo run --bin agent-bench -- verify -m mock-pro -t DeepSeek-R1 --json

# 跳过系统提示词深挖（只跑单发 sentinel 探针；省 6 次调用）
cargo run --bin agent-bench -- verify -m kimi-k3 -t "Kimi K3" --no-deep-wrapper-probe
```

`--json` 输出里的 `wrapper_analysis` 字段包含：

- `wrapper_type`：`no_custom_system_prompt` / `generic_assistant_wrapper` / `relay_reasoning_effort_wrapper` / `unknown_custom_prompt` / `inconclusive`；
- `stable_findings`：≥2 次独立请求一致的片段（可引用）；`unstable_findings`：单次出现片段（模型自述可能编造，勿引用）；
- `effort_mapping`：`reasoning_effort` → 注入的 `thinking_effort` 值；`system_message_count`：structure 探针观测到的 system 消息数；
- `evidence[]`：每一步的 prompt / response / 延迟，供人工复核。

再次强调：探针通过只是“该端点能正确回答这些固定题”的弱证据，**不能证明没有被中转商伪造**；它也不是密码学证明。`wrapper_analysis` 同样只是“注入内容的一致性证据”，既不能证明“无注入”，也不能证明“正品”。

### 8. 测试

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all -- --check
```

前端：

```bash
cd web
npm install
npm run build
```

## 📁 目录结构

```text
agent-bench/
├── Cargo.toml
├── crates/
│   ├── eval-core/        # Provider、数据加载、判定、指标、报告、沙箱、基线
│   ├── eval-agent/       # 工具执行、workspace、轨迹、动态对抗审计
│   ├── eval-suites/      # 并发编排、取消、部分失败、Elo
│   └── eval-cli/         # CLI、Dashboard Web 服务、验真命令
├── datasets/             # 16 个公开 JSONL（1,884 条）+ MANIFEST/README
├── web/                  # Vue 3 + Vite 大屏（dist 已提交）
├── tools/                # 数据集构建、tokenizer 指纹、系统提示词探针
├── docs/                 # 方法/证据/排障文档
├── AGENTS.md             # AI 编码代理工作指南
└── eval_config.example.toml
```

## 🔐 安全边界

- 沙箱边界：`bwrap` namespace + 只读 host + 仅 workspace 可写 + 无网络 + 环境变量白名单 + 进程组 kill。
- 文件 API 边界：拒绝绝对路径、`..`、反斜杠、NUL、symlink 组件；写入使用 `O_NOFOLLOW`。
- 测试完整性：数据集中的 test 文件在验证前从快照恢复；验证后校验未被修改；移除 `unittest.py`/`conftest.py` 等影子模块。
- Dashboard：token + HttpOnly SameSite Cookie + 同源检查 + 路径 canonicalize + 1MB body 上限 + 连接数上限。
- 真实工具边界：`database_query` 只读且限制在 workspace；`search_web` 只访问运维配置的端点，不接受模型提供 URL；沙箱内 `bash` 仍默认断网。
- 仍然存在的风险：同一用户下的并发 case 共享 `/tmp`；bwrap 依赖宿主内核/发行版；自定义端点模式是有意放宽；LLM Judge/审计本身不可信；静态探针不能证明身份。

## 限制与诚实声明

1. **数据以公开 benchmark 为主，但不是全量官方 leaderboard**：HumanEval/MBPP/MMLU/MMLU-Pro/TruthfulQA/GSM8K/MATH-500/LongBench/HarmBench/BFCL/IFEval/SimpleQA/LongBench-v2 均为抽样子集，GPQA Diamond（198）、AIME 2025（30）与 AIME 2026（30）为完整集合；全部记录来源、许可、版本和哈希。MATH-500、HarmBench、SimpleQA 使用 LLM Judge 适配，LongBench 使用 token-F1 阈值（短答完全包含于参考时通过），LongBench-v2 使用字母匹配，BFCL 使用函数名/参数匹配适配，IFEval 使用 21 类确定性规则子集，不能直接对标官方分数。**只有 GPQA Diamond 存在可直接对照的官方 K3 分数（93.5%）；AIME 2025/AIME 2026 官方未公布 K3 分数，只能作外部数学锚点；其他数据源均无官方 K3 对照。**
2. **难度是启发式**：L2–L5 按来源/ID 规则标注，已写入 `difficulty` 字段以保证筛选与统计一致；不是人工校准的认知难度。当前 L4+L5 = 793；总计 1,884 条（含 BFCL L2 100 与 IFEval L2 100）。
3. **验真不是认证**：自报身份、固定探针、动态题都可以被中转商针对性适配；`verified=false` 的基线不做漂移判定；没有运行 benchmark 时绝不生成“实测基线分”。
4. **Judge 不是 ground truth**：LLM Judge 可能被注入、偏好冗长答案或给出不一致分数；代码中已加边界/校验/成本记录，但仍需人工抽检。
5. **Elo/Composite 是参考指标**：加权、Elo、efficiency index 都是启发式；不同题集/运行之间不可直接比较。
6. **真实 Web/SQLite 工具的边界**：`search_web` 需要运维配置 `AGENT_BENCH_SEARCH_ENDPOINT`（SearXNG 兼容 JSON），未配置时明确报错、不返回 fixture；`database_query` 只允许 workspace 内 SQLite 的只读 SELECT/WITH（默认 `data/bench.db`），不支持写/ATTACH/PRAGMA。
7. **前端**：不再在 API 失败时生成模拟验真报告，也不再合成渠道数据；基线库从 `/api/baselines` 加载，并显示 `verified` 标记。若后端不可用，页面显示错误/空态，而不是伪造数据。
8. **长上下文/指令遵循**：LongBench（v1）子集是约 4.5k–202k 字符真实长文（中位约 51k），使用 token-F1 阈值并允许短答 containment；P0-4 新增的 LongBench-v2 子集为 12/503 题、上下文原样保留（模型超上下文会报 error，不算答错），同样不是 128k/1M 上下文压力测试；IFEval 只接入 21 类可确定性检查的指令（100 条），不是完整 25 类官方校验器。
9. **Agentic 覆盖有限**：仅接入 BFCL v4 simple_python 100 条单轮函数调用；不含并行/多轮/缺参/无关函数等 BFCL 子集，也不是完整 Agent 环境。
10. **公开数据许可**：数据集许可见 `datasets/MANIFEST.json` 与 `datasets/README.md`；MATH-500 的 HF card 未声明许可，按上游 MATH 的 MIT 记录，再分发前请自行核对上游条款。**AIME 2025 的三个上游镜像（opencompass/AIME2025、MathArena/aime_2025、TIGER-Lab/AIME25）的许可与版本在构建时无网络、无法核实**，metadata 中 `source_revision` 为 `null`、license 标记为 `unconfirmed`，再分发前必须自行核实上游条款。

如果这些限制对你的使用场景不可接受，请先扩展数据集、替换验真方法、接入真实 benchmark，再把本工具用于采购/验收。

## 📚 文档索引

- [AGENTS.md](AGENTS.md) — AI 代理工作指南（命令、约定、已知坑）
- [docs/troubleshooting.md](docs/troubleshooting.md) — 安装/沙箱/环境变量排障
- [docs/evaluation-kit.md](docs/evaluation-kit.md) — 外部端点自服务评测契约（一条命令）
- [docs/tokenizer-fingerprint.md](docs/tokenizer-fingerprint.md) — tokenizer/chat-template 指纹方法与 live 模式
- [docs/datasets-quality.md](docs/datasets-quality.md) — 数据集质量与来源说明
- [docs/roadmap.md](docs/roadmap.md) — 基于历史评测任务的改进路线图
- [docs/competitive-analysis.md](docs/competitive-analysis.md) — 竞品（EvalScope/Inspect/promptfoo/vLLM 等）与对齐清单
- `tools/contamination_check.py` — 数据集与参考语料的 n-gram 重叠检测（污染信号）
- `tools/safety_probe.py` — 轻量安全探针（jailbreak / prompt_injection / system_prompt_leak / pii_exfiltration / harmful_request，输出每类 ASR；内部 smoke，非 benchmark；`--self-test` 可离线冒烟）
- `tools/build_extra_benchmarks.py` — P0-4 数据构建（AIME 2026 / SimpleQA / LongBench-v2，固定 revision+sha256）
- `--trace-out <jsonl>` — 每个 case 导出一条 OTel 风格 span（成本/追踪管道）
- [docs/sharing.md](docs/sharing.md) — 对外分享前检查清单
- [docs/reports/](docs/reports/) — 实测报告（Kimi K3、DeepSeek-V4.1-Flash 等）
- [CONTRIBUTING.md](CONTRIBUTING.md) — 贡献流程与评测器开发约定
- [SECURITY.md](SECURITY.md) — 漏洞上报与安全边界

## 📄 许可

除非文件内另有说明：

- **代码**：MIT OR Apache-2.0 双许可，任选其一使用；见 [LICENSE-MIT](LICENSE-MIT) 与 [LICENSE-APACHE](LICENSE-APACHE)。
- **数据集**：各数据源许可见 [datasets/MANIFEST.json](datasets/MANIFEST.json) 与 [datasets/README.md](datasets/README.md)。其中 AIME 2025 的上游许可与版本**尚未核实**（`license: unconfirmed`），再分发前必须自行确认；GPQA Diamond 为 CC-BY-4.0，需保留署名。
- **名称与 Logo**：不属于上述许可范围，未经许可不得用于暗示官方背书。
