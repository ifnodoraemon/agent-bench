# 外部 Agent Benchmark 运行手册（到环境就绪时照抄）

> 前置：Docker 可用、磁盘 ≥ 60GB、有可用的 OpenAI 兼容端点（base_url/key/model）。
> 本文只写“怎么跑”，不包含镜像拉取；所有命令按官方仓库/论文口径，版本变动以官方 README 为准。

## 0. 通用准备

```bash
# 端点（示例：官方 DeepSeek；换成你的中转也可）
export OPENAI_BASE_URL=https://api.deepseek.com/v1
export OPENAI_API_KEY=sk-...
export MODEL=deepseek-v4.1-flash

# 镜像与结果目录
export WORK=$PWD/results/external
mkdir -p "$WORK"
```

记录清单（每次跑都记）：数据集 revision、镜像 digest、模型 id、temperature/top_p、并发、开始/结束时间、失败数。

---

## 1. SWE-bench Lite（300 实例）

### 1.1 官方 harness（推荐，自动拉/构建镜像）

```bash
python3 -m venv .venv-swe && source .venv-swe/bin/activate
pip install swebench

# predictions.json 由被测 agent 生成，格式见 1.2
python -m swebench.harness.run_evaluation \
  --dataset_name princeton-nlp/SWE-bench_Lite \
  --split test \
  --predictions_path "$WORK/predictions.json" \
  --max_workers 8 \
  --run_id "dsv41-$(date +%Y%m%d)" \
  --cache_level env
```

- 镜像名：`swebench/sweb.eval.x86_64.<instance_id>`（harness 自动 pull/build）；
- 结果：`<run_id>.<model>/results.json`、`report.json`；官方指标是 **resolved**（FAIL_TO_PASS 全过且 PASS_TO_PASS 不回归）；
- 第一次先只跑 10 条：`--instance_ids astropy__astropy-12907,...`。

### 1.2 predictions.json 格式

```json
[
  {
    "instance_id": "astropy__astropy-12907",
    "model_name_or_path": "deepseek-v4.1-flash",
    "model_patch": "diff --git a/... b/...\n--- a/...\n+++ b/...\n@@ ..."
  }
]
```

生成方式（任选）：
1. **外部 Agent**：在容器/仓库 checkout 里让被测 agent 修 bug，收集 `git diff`；
2. **agent-bench 后续接入**：`EvaluationType::SweBench` 输出 patch（见 §4）。

### 1.3 手动 docker 复核单题

```bash
ID=astropy__astropy-12907
docker run --rm -it \
  -v "$PWD/patch.diff:/tmp/patch.diff:ro" \
  swebench/sweb.eval.x86_64.$ID \
  bash -lc 'cd /testbed && git apply /tmp/patch.diff && \
    python -m pytest -q <FAIL_TO_PASS 中的测试节点>'
```

注意：官方镜像内路径通常是 `/testbed`；测试节点从数据集 `FAIL_TO_PASS` 字段取。

---

## 2. Terminal-Bench

```bash
git clone --depth 1 https://github.com/harbor-framework/terminal-bench-1
cd terminal-bench-1

# 先看 README 的当前 CLI（版本间命令名可能变化）
# 典型跑法（oracle 自测，不需要模型）：
tb run --agent oracle --task-id <task-id>

# 被测 agent（示例：Claude Code / Codex / 自定义）：
tb run --agent <agent-name> --task-id <task-id> --model "$MODEL"

# 全量：
tb run --agent <agent-name> --model "$MODEL" --output-dir "$WORK/tb"
```

- 每个任务有自己的 Dockerfile/镜像与测试脚本；首次会构建，耗时取决于网络；
- 结果：任务级 pass/fail 与日志；对外引用必须注明 harness 版本与任务集 revision。

---

## 3. τ-bench（retail / airline）

```bash
git clone --depth 1 https://github.com/sierra-research/tau-bench
cd tau-bench
pip install -e .

# OpenAI 兼容端点（tau-bench 读取 OPENAI_API_BASE）
export OPENAI_API_BASE="$OPENAI_BASE_URL"
export OPENAI_API_KEY="$OPENAI_API_KEY"

python -m tau_bench.run \
  --model "$MODEL" \
  --env retail \
  --user-model "$MODEL" \
  --num-trials 1 \
  --output-dir "$WORK/tau-retail"
```

- `--user-model` 是 LLM 用户模拟器；**建议用与被测模型不同的模型**，否则自模拟偏差；
- 指标：任务成功率（pass^1），多 trial 可报 pass^k；
- airline 环境把 `--env` 换成 `airline`。

---

## 4. 与 agent-bench 的后续接入点

| 步骤 | 文件 |
|---|---|
| 新增 `EvaluationType::SweBench` | `crates/eval-core/src/dataset/types.rs` |
| patch 生成 + 容器执行 | 新 `crates/eval-agent/src/swe_runner.rs` |
| τ-bench 用户模拟器 | 复用 `eval_core::model::ModelClient` 作为 user model |
| Terminal-Bench 容器编排 | 复用同一 Docker runner |

在 runner 落地前，**不要把外部数据转成 agent-bench 分数**；先按本文用官方 harness 出数，再谈对齐。

## 5. 合规与口径

- SWE-bench 数据 MIT；Terminal-Bench/τ-bench 许可见各自仓库；
- 对外引用必须同时给：数据集 revision、镜像 digest、harness 版本、模型参数、resolved/成功率；
- 不同 harness 的分数不可直接比较（官方 SWE-bench 用 mini-SWE/Claude Code 等 scaffold）。
