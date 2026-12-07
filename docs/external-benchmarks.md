# 外部 Agent Benchmark：数据获取与执行边界

> 目标：对齐 P1-1（SWE-bench / Terminal-Bench）与 P1-2（τ-bench）。
> 状态：**原始数据已从网上取到**；**跑分仍缺 Docker 镜像/harness 与可用模型 key**。

## 1. 已获取的数据（2026-12-07）

| Benchmark | 来源 | 本地位置 | 规模 |
|---|---|---|---|
| SWE-bench Lite | HF `princeton-nlp/SWE-bench_Lite` @ `6ec7bb8` | `datasets_extra/external/swe_bench_lite.jsonl` | 300 instances |
| τ-bench | GitHub `sierra-research/tau-bench` @ `59a200c` | `datasets_extra/external/tau-bench/` | retail/airline 环境 + 工具/数据 |
| Terminal-Bench | GitHub `harbor-framework/terminal-bench-1` | 未克隆（约 145MB） | 任务定义 + Docker 任务 |

复现抓取：

```bash
python3 tools/fetch_external_benchmarks.py --which swe,tau
# 需要 Terminal-Bench 时：--which all（会 clone 约 145MB）
```

`datasets_extra/` 已被 `.gitignore` 忽略，原始数据不入库；仓库只保留抓取脚本与来源元数据。

## 2. 为什么还不能出分

| 需要 | 现状 |
|---|---|
| **模型端点** | wjapi key 已失效（401 `INVALID_API_KEY`），无法生成 patch/轨迹；需要新 key 或官方 API |
| **SWE-bench 执行** | 需要官方镜像 `swebench/sweb.eval.x86_64.<instance_id>`（或按 base_commit 构建），在容器内应用模型 patch、跑 FAIL_TO_PASS + PASS_TO_PASS |
| **Terminal-Bench 执行** | 每个任务有 Dockerfile/镜像与测试脚本；需要容器编排 |
| **τ-bench 执行** | 需要 LLM 用户模拟器 + retail/airline 工具环境；用户模拟器会额外消耗模型调用 |

**没有这些就写“适配层”只会得到无法验证的假分数**，不符合本仓库“证据优先”的约定，因此没有伪造评测结果。

## 3. 已具备的基础设施

- Docker 29.10 可用、kubectl 可用；
- `bwrap` 沙箱、Agent 工具执行、轨迹记录；
- `agent-bench perf` 可测端点性能；
- 本目录的抓取脚本固定 revision，可复现数据。

## 4. 运行手册

到环境就绪时按 [external-benchmarks-runbook.md](external-benchmarks-runbook.md) 跑（含官方 harness 命令、predictions 格式、Docker 镜像名、τ-bench 命令）。

## 5. 接入步骤（下一步）

1. 新增 `EvaluationType::SweBench`：输入 problem_statement，输出 patch；
2. 容器 runner：`docker run --rm -v <repo>:/testbed swebench/sweb.eval.x86_64.<id> ...`，应用 patch → 跑指定测试 → 解析 resolved；
3. τ-bench：用户模拟器用独立 judge 模型（避免 self-sim），工具环境复用 `eval-agent` 的 workspace；
4. Terminal-Bench：按任务 Dockerfile 构建镜像，复用同一容器 runner；
5. 先在 10 个 SWE-bench Lite 实例上做 smoke，再扩到全量 300。

> 预计工作量：SWE-bench runner 2–3 天；τ-bench 3–5 天；Terminal-Bench 3–5 天（取决于镜像拉取）。
