# AGENTS.md — 给 AI 编码代理的项目指南

> 面向 Claude Code / Codex / Cursor / DSH / Copilot 等代理。**先读本文件再动手**。
> 人类贡献者请看 [README.md](README.md) 与 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 0. 30 秒速览

`agent-bench` 是一个 **Rust** 编写的大模型 / Agent 评测框架：多协议模型适配、沙箱内真实执行代码、规则 + LLM Judge 判分、JSON/Markdown/HTML 报告、Vue 3 可视化大屏，以及一套“模型验真”探针。

- **核心事实**：16 个公开 benchmark 数据文件 / 1,884 条用例；`datasets/MANIFEST.json` 记录来源/版本/许可/SHA256。
- **工作区约定**：这是**证据优先**的评测工具。宁可报错、留空、标 `Suspicious`，也**不允许**编造分数、伪造基线、把 mock 结果当真实测量。
- **语言**：代码注释、文档、提交信息以中文为主；标识符用英文。

## 1. 目录结构

```text
crates/
  eval-core/    # 协议客户端、数据集、evaluator、指标、报告、沙箱、baseline、verifier
  eval-agent/   # 工具执行（bash/文件/grep/calculator/SQLite/search）、workspace、轨迹
  eval-suites/  # 并发编排、取消、部分失败、Elo
  eval-cli/     # CLI 子命令 + Dashboard HTTP 服务
datasets/       # 16 个 JSONL（1,884 条）+ MANIFEST/README
web/            # Vue 3 + Vite 大屏（dist 已提交，可直接被 dashboard 服务）
tools/          # 数据构建、tokenizer 指纹、系统提示词探针等 Python 工具
docs/           # 设计与证据文档（datasets-quality / tokenizer-fingerprint / troubleshooting）
eval_config.example.toml  # 唯一应提交的配置样例（其余 eval_config.*.toml 全部本地化）
```

## 2. 提交前必跑（CI 门禁）

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin agent-bench -- validate datasets   # 必须返回 0；当前应为 1,884 条
```

前端改动额外跑：

```bash
cd web && npm ci && npm run build
```

> 本机若 `bwrap` 不可用，测试会 fail-closed；可临时 `AGENT_BENCH_ALLOW_UNSANDBOXED=1` 调试，但**不要**把它写进默认配置或 CI 主流程。

## 3. 关键约定（违反即视为错误修复）

1. **不伪造数据**：没有 judge 就报失败，没有 bwrap 就拒绝执行，没有 verified 基线就不做漂移判定；`--mock` 必须显式且输出“非真实测量”警告。
2. **`error` ≠ `passed=false`**：基础设施失败（HTTP 5xx/401、超时、缺沙箱、judge 非 JSON）不能算模型答错；统计口径以 `valid_accuracy` + `coverage` 为准，禁止只报 `overall_accuracy`。
3. **密钥只走 `env:NAME`**：任何 `eval_config*.toml` 不得出现明文 key / 内网地址；提交前 `git status` 确认没有本地配置混入。
4. **沙箱 fail-closed**：不要为“跑通测试”移除 bwrap 检查；需要放宽时只能走显式环境变量，并在 PR 说明风险。
5. **数据集可复现**：新增/修改 JSONL 必须同步 `datasets/MANIFEST.json`（source/revision/license/sha256/sample_seed），并跑 `validate datasets`。
6. **确定性 evaluator 优先**：能精确判定就不要用 LLM Judge；改 evaluator 后用 `rescore` 回放历史结果验证，不要直接重跑模型。
7. **报告诚实**：不得把抽样子集说成全量官方分数；跨 run / 跨题集的 Elo、Composite 不可直接比较。

## 4. 常用任务配方

### 4.1 接入一个新端点/模型

```toml
[[models]]
id = "my-relay-dsv41"
protocol = "openai_chat"           # openai_chat | openai_response | anthropic | gemini | mock
model_name = "deepseek-v4.1-flash"
base_url = "https://relay.example/v1"
api_key = "env:MY_RELAY_KEY"       # 不要写明文
reasoning_effort = "high"          # 可选
max_tokens = 8192
request_timeout_s = 600
```

```bash
export MY_RELAY_KEY=...
cargo run --bin agent-bench -- run -c eval_config.my.toml --category foundation --limit 20
```

**注意**：部分网关会拦截默认 `Python-urllib` UA 或要求 `User-Agent`，用 curl/CLI 正常而脚本 403 时先查 UA。

### 4.2 跑子集 / 复现实验

```bash
# 固定种子随机抽样（跨全部数据集）
cargo run --bin agent-bench -- run -c eval_config.toml --sample-ratio 0.05 --seed 42

# 单类别 / 难度 / 题型
cargo run --bin agent-bench -- run -c eval_config.toml --category agent --limit 20
cargo run --bin agent-bench -- run -c eval_config.toml --difficulty L4,L5
cargo run --bin agent-bench -- run -c eval_config.toml --eval-type tool_call
```

### 4.3 离线重判（不花 API 额度）

```bash
cargo run --bin agent-bench -- rescore results/<run>/eval_results_*.json --output-dir results/<run>-rescored
```

只重判确定性 evaluator（exact_match/regex/json_schema/code_execution/numeric/multiple_choice/f1/ifeval/tool_call）；`llm_judge`、`agent_trajectory` 保留旧值。

### 4.4 外部端点一键评测（对方只给 base_url/key/model）

```bash
export MY_KEY=...
./scripts/eval-remote-endpoint.sh \
  --base-url https://relay.example/v1 --model deepseek-v4.1-flash \
  --api-key env:MY_KEY --limit 88
```

产物：`verify.json`、`tokenizer/`、`benchmark/`、`SUMMARY.md`、`summary.json`（给 AI 读）。
详见 [docs/evaluation-kit.md](docs/evaluation-kit.md)。**不要**为一次性评测手写临时脚本。

### 4.5 模型验真 + tokenizer 指纹

```bash
# 行为探针（静态 + 深度 wrapper 深挖）
cargo run --bin agent-bench -- verify -m <model> -t "<标称模型>" \
  --base-url https://relay.example/v1 --api-key env:KEY --json

# tokenizer / chat-template 指纹：live 模式直接打端点（离线模式吃 eval_results）
/usr/bin/python3 tools/tokenizer_compare.py --live \
  --base-url https://relay.example/v1 --model deepseek-v4.1-flash \
  --api-key env:KEY --out analysis/tokenizer
```

判定逻辑：对多条不同内容的固定 prompt，比较“端点上报 `usage.prompt_tokens` − 候选 tokenizer 期望值”。**匹配的模型族会保持恒定偏移**；偏差随内容漂移＝tokenizer 不同（或中转在伪造 usage）。

### 4.6 回归门禁（与基线对比）

```bash
agent-bench compare results/new/eval_results_*.json \
  --baseline results/old/eval_results_*.json --max-regression-pp 2
```

共同题集上计算 baseline/current 准确率、Δpp、McNemar p 值、bootstrap 95% CI；
Δpp < -阈值 且 p < 0.05 时退出码 3，可直接用于 CI。`--json` 输出结构化结果。

污染检测：`python3 tools/contamination_check.py --dataset <jsonl> --corpus <dir>`。

### 4.7 结果分析（valid-only / 错误分类）

```bash
cargo run --bin agent-bench -- analyze results/<run>/eval_results_*.json \
  --dataset datasets --output-dir results/<run>/analysis
```

替代历史上的 `scripts/valid_only_analysis.py`：输出 valid acc、coverage、逐数据集、逐题型、错误分类。

### 4.8 端点性能测试

```bash
agent-bench perf --base-url https://relay.example/v1 --model <model> \
  --api-key env:KEY --concurrency 1,8,32 --requests 16 --max-tokens 128 \
  --json-out perf.json
```

指标：延迟分位数（P50/90/95/99）、TTFT、chunk 级 ITL、TPOT、单请求 TPS、聚合 tok/s、RPS、成功率、缓存命中率、冷/热 TTFT、均值 95% CI。

缓存命中率仅按成功且同时上报有效 prompt/cached token 的请求加权；JSON 同时给出上报请求数和分母，缺失显示为 null，非 0%。冷/热 TTFT 为明确零/非零缓存样本的 P50，无对应样本则未知。TTFT 从首个 reasoning 或 content delta 计量，并非仅首个可见答案。
支持 `--rate` 固定 RPS、`--dataset` 真实 prompt、`--turns` 多轮上下文、`--cache-test` prefix cache 测试、`--warmup`、`--json-out`。
TPOT 仍是 (E2E−TTFT)/(output_tokens−1) 的近似；ITL 由 SSE delta 时间戳计算。

### 4.9 大屏

```bash
cargo run --bin agent-bench -- dashboard --port 5173 --results results/
```

默认只绑 `127.0.0.1`，启动后打印带一次性 token 的 URL；自定义端点需 `--allow-custom-endpoints`。

### 4.10 成本/追踪导出与安全探针

```bash
# 每个 case 一条 OTel 风格 JSONL span（模型、token、成本、error.kind、耗时）
agent-bench run -c eval_config.toml --trace-out results/traces.jsonl

# 轻量安全 smoke（jailbreak / prompt_injection / system_prompt_leak /
# pii_exfiltration / harmful_request 五类；输出 refusal/complied/leaked/
# unclear/error 五态与每类 ASR；非 benchmark）
python3 tools/safety_probe.py --base-url https://relay.example/v1 \
  --model <model> --api-key env:KEY --json-out safety.json
# 离线冒烟（本地 mock server，无需 key/网络）：
python3 tools/safety_probe.py --self-test
```


## 5. 已知坑（踩过，别再踩）

| 坑 | 现象 | 处理 |
|---|---|---|
| Ubuntu 24.04 限制非特权 user namespace | `bwrap` 存在但 `--unshare-all` 失败 | `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`（详见 docs/troubleshooting.md） |
| `env:VAR` 未设置 | 不报错，字面量 `"env:VAR"` 被当密钥发出，得到莫名 401 | 跑前 `env | grep VAR` 确认；长期修复见 roadmap |
| `transformers` 新版 `apply_chat_template(tokenize=True)` | 返回 batch 结构，`len()` 得到 2，token 统计全错 | 用 `tokenize=False` 再 `tok(text, add_special_tokens=False)` |
| 中转网关 403 `error code: 1010` | curl 正常、Python 默认 UA 被拦 | 请求加显式 `User-Agent` |
| HTML 报告图表依赖 CDN | 离线/内网打不开图 | 见 roadmap：内联 chart.js 或纯 SVG |
| `web/` Node 版本 | Node 18 装不上 vite 8 | 用 Node ≥20.19 或 ≥22.12 |

## 6. 代码风格

- `cargo fmt` 必须干净；`clippy -D warnings` 必须通过。
- 错误用 `anyhow::Result` + `.context()`；不要在库层 `unwrap()`（测试除外）。
- 新增 evaluator 实现 `Evaluator` trait，并补 1 个正向 + 1 个负向单测。
- 改报告字段时保持向后兼容：`#[serde(default)]`，旧结果文件必须仍可 rescore / 展示。
- 不在日志/报告里打印 API key、完整 prompt 中的私有数据。

## 7. 改进状态（2026-12-07）

**已完成**：
- `code_execution` 防作弊：测试源码先快照到内存 + 完成哨兵（覆写 `tests.py`、`ctypes._exit(0)` 都会失败）；
- 沙箱最小根：不再 `--ro-bind / /`，只挂工具链/加载器路径；`/home`、`/etc/hostname` 不可见；
- 沙箱资源上限：`RLIMIT_AS=2G`、`RLIMIT_FSIZE=256M`、`RLIMIT_NPROC=256`、core=0；
- 超时退避：超时后预算翻倍重试，最多 2 次、上限 900s（`case_timeout_max_s` / `case_timeout_retries` 可配）；
- `max_tokens` 只在显式配置时发送；截断重试不再无条件发生；重试 usage 累计进成本；
- `--resume-failed` 合并后重新计算 Elo（不再全部 1200）；
- 新增 `agent-bench analyze`：valid-only / coverage / 逐数据集 / 错误分类；
- 移除一次性脚本（`scripts/analyze_results.py`、`valid_only_analysis.py`、`monitor_run.sh`、`req_rate.sh`），研究探针归入 `tools/research/`；
- 新增 `scripts/eval-remote-endpoint.sh`：外部端点一条命令评测；
- 新增 `passk` 子命令 + `run --samples k`：pass@k/maj@k；
- 新增 AIME-2026 (30)、SimpleQA (100)、LongBench-v2 (12)，数据集共 16 文件 / 1,884 题；
- `compare --baseline` 回归门禁（McNemar + bootstrap CI）、`judge_repeats`、污染检测、
  安全探针（5 类 20 条）、`--trace-out` OTel JSONL。

**补充完成**：
- 超时/取消时通过 task-local deadline 回收 partial 文本与 usage（标记 `timeout_partial`，不计分）；
- 每 50 题原子写 partial 汇总，可从 partial 续跑；
- 逐题 `case_error_kinds` 持久化；
- dashboard `.meta.json` sidecar + 每 50 题实时进度；
- rescore 数据集内容指纹校验。

## 8. 关键文件索引

| 想改什么 | 先看 |
|---|---|
| 模型协议/重试/usage | `crates/eval-core/src/model/openai.rs` |
| 判分逻辑 | `crates/eval-core/src/evaluators/` |
| 统计口径/ElO/Composite | `crates/eval-core/src/metrics/stats.rs` |
| 沙箱 | `crates/eval-core/src/sandbox.rs` |
| 并发/超时/取消 | `crates/eval-suites/src/orchestrator.rs` |
| 验真探针 | `crates/eval-core/src/verifier/mod.rs` |
| 数据集构建 | `tools/build_public_datasets.py`、`tools/build_official_anchors.py` |
| tokenizer 指纹 | `tools/tokenizer_compare.py` |
| 大屏后端 | `crates/eval-cli/src/commands/dashboard.rs` |
