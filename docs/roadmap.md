# 改进路线图（基于历史评测任务）

> 依据：`results/` 下 21 个 run 目录、52 份 `eval_results_*.json`（合计 177MB），以及 `scripts/` 里当时临时写的分析脚本。
> 原则：只列**历史上真实发生过**的问题；每条给出证据、影响、最小改法与验收标准。

## 1. 历史任务盘点

| Run | 模型/渠道 | 题数 | 结果 | 暴露的问题 |
|---|---|---:|---|---|
| `kimi-k3-full` | Kimi K3 中转 | 1,514 | 851 pass / 575 error，27m03s | 配额耗尽，38% 用例被记成“答错” |
| `ab-xrtoken-vs-official` | xrtoken vs 官方 | 1,342 | 91.4% valid；官方侧 607 error | 基础设施失败污染总体准确率 |
| `xrtoken-v41flash-261017` | xrtoken dsv4.1 | 1,342 | 89.3% valid；10 timeout | 180–195s 超时 |
| `dsv4.1-full` → `retry` → `rescored` ×3 | 本地 dsv4.1 | 1,514 | 1398 → 1424 → 1425 → 1431 → 1431 | rescore 版本链无血缘，靠目录名区分 |
| `glm-5.2` 系列 | GPUStack | 306 / 735 / 1,009 | 单次 67 timeout（306 题） | 超时策略与部分输出回收 |
| `mock-report-check` 等 | Mock | 25–100 | 20–100 例 401 | `--mock` 历史 bug 曾发真实请求 |
| `wjapi`（本次） | wjapi.vip dsv4.1 | 88（5% 抽样） | 97.7% valid，1 timeout | 抽样口径、self-judge |

**临时脚本揭示的缺口**：`scripts/analyze_results.py`（逐数据集/题型拆分）、`valid_only_analysis.py`（valid-only 口径）、`monitor_run.sh`（RSS/连接数监控）、`req_rate.sh`（请求速率）——这些本应是 CLI 内置能力。

## 2. 历史上的 7 类真实问题

### 2.1 配额/鉴权失败污染分数（最严重）
- 证据：`kimi-k3-full` 575/1514（HTTP 403=378、401=197）；`ab-xrtoken` 官方侧 607/1342；mock run 100/100 全 401。
- 影响：harness 原样输出 56.21%，真实有效口径 90.63%——**同一份结果差 34 个百分点**。
- 现状：统计层已加 `valid_accuracy/coverage`，但历史文件没有这些字段，且运行不会因连续 401 自动停止。

### 2.2 超时与部分输出丢弃
- 证据：glm-5.2 306 题一轮 67 timeout；1,009 题一轮 26 timeout；xrtoken 10 例 180/195s；本次 wjapi 1 例 240s。
- 影响：超时题的已生成 token、已花费成本全部丢失；同一模型多次跑分数波动。
- 现状：`tokio::time::timeout` 直接 drop future，SSE salvage 逻辑用不上。

### 2.3 “错误”与“答错”混算（语义债）
- 证据：`CaseResult.error: Option<String>` 单通道；judge 非 JSON、缺 bwrap、超时、取消都靠字符串猜。
- 影响：同一份报告里 `overall_accuracy` 与 `valid_accuracy` 互相打架；采购/验收场景容易被误导。

### 2.4 rescore 版本爆炸、无血缘
- 证据：`dsv4.1-full` → `-retry` → `-rescored` → `-rescored2` → `-rescored3`；`bfcl` 三代；目录名承载语义。
- 影响：无法回答“这份 94.52% 是哪版 evaluator、哪版数据集、哪个配置算出来的”。
- 现状：结果 JSON 没有 config hash / dataset fingerprint / evaluator version / git commit。

### 2.5 judge 脆弱与 self-judge
- 证据：kimi 报告 MATH-500 300 题只有 13 题有效且为同模型自判；HarmBench 0 有效；`prompts/judge.rs` 要求 `reason` 而解析读 `reasoning`。
- 影响：23% 的题（llm_judge）判分稳定性取决于 judge 的 JSON 自律；自判有系统性偏好。

### 2.6 结果体积与扫描成本
- 证据：单文件 8.4MB（1,009 题）/ 15.3MB（1,342 题）；`results/` 177MB；Dashboard `/api/runs` 全量反序列化。
- 影响：打开大屏慢、内存尖峰；分享/归档困难。

### 2.7 临时脚本承担正式能力
- 证据：valid-only 分析、按数据集拆分、监控、限速都由 `scripts/*.py|sh` 完成，未进 CLI/CI。
- 影响：结论不可复现、口径靠人记。

## 3. 改进项（按优先级）

### P0 — 不做会得出错误结论

| # | 改进 | 最小改法 | 验收标准 |
|---|---|---|---|
| P0-1 | **预算/配额守卫 + fail-fast** | 连续 N 次 401/403/429 或 `RemainQuota` 低于阈值时：停止发新请求、把剩余题标 `NotEvaluated(Quota)`、立即落盘 partial | 用 `kimi-k3-full` 回放，能复现“575 题不计入有效分母”，且 30s 内停止 |
| P0-2 | **错误分类上类型** | `CaseResult.error` → `CaseError { kind, message }`，`kind ∈ {Transport, Auth, Timeout, Cancelled, JudgeInvalid, SandboxUnavailable, Truncated}`；统计层按 kind 决定是否进 valid 分母 | 旧结果 `#[serde(default)]` 可读；新报告不再把 timeout 算答错 |
| P0-3 | **断点续跑** | Ctrl-C → cancel + 每 50 题落 `*.partial.json`；`--resume-failed` 自动识别 partial 并跳过已完成 | 1,000 题跑到一半中断，重启后不重复请求已完成题 |
| P0-4 | **run manifest + 血缘** | 结果 JSON 增加 `manifest`：git commit、config hash、dataset SHA256 列表、evaluator 版本、模型参数、开始/结束时间 | 任意两份结果可回答“差异来自哪一层”；rescore 输出指向源 run |
| P0-5 | **code_execution 防作弊**（代码审查发现） | 跑 solution 前快照 `tests.py` 到内存，测试结束后校验 sentinel + 退出码 | 覆写 tests / `ctypes._exit(0)` 的 PoC 必须 fail |
| P0-6 | **沙箱最小根**（代码审查发现） | `--ro-bind / /` 改为白名单目录 + `--tmpfs /home` 等 | 沙箱内读不到宿主 `~/.aws`、`.env` 等 |

### P1 — 显著提升可信度与效率

| # | 改进 | 说明 |
|---|---|---|
| P1-1 | **超时策略按题型** | `code_execution/agent` 给更长预算；超时取回 partial 文本与 usage，标 `Truncated` 并计成本 |
| P1-2 | **valid-only 内置** | `agent-bench analyze <results>`：逐数据集 valid/coverage/error 分类、judge vs deterministic 拆分；替代 `scripts/valid_only_analysis.py` |
| P1-3 | **self-judge 检测** | judge 与 target 同 model id / 同 base_url 时在报告顶部打 `self_judge=true` 警告（kimi、本次 wjapi 都命中） |
| P1-4 | **judge 加固** | 显式 `temperature=0` + `response_format=json_object`（不支持则降级）；解析模板统一 `reason`/`reasoning`；失败重试 1 次后标 `JudgeInvalid` |
| P1-5 | **成本核算完整** | 累加每次重试/截断重跑的 usage；报告区分 `billed_tokens` 与 `last_attempt_tokens` |
| P1-6 | **rescore 校验 fingerprint** | 数据集 SHA 或 `(path,size,mtime,题数)` 不一致直接 bail，`--force` 覆盖；保留原 error |
| P1-7 | **结果瘦身** | `--max-output-chars`（默认 2,000）+ 完整输出另存 `*.outputs.jsonl`；HTML 只内嵌裁剪数据 |
| P1-8 | **数据集许可门禁** | `validate datasets` 对 `license: unconfirmed` 的 AIME 给出显式警告；分享前必须人工确认 |

### P2 — 体验与规模化

| # | 改进 | 说明 |
|---|---|---|
| P2-1 | Dashboard 元数据 sidecar | 写 `*.meta.json`（models/total/timestamp/size），`/api/runs` 不再全量解析 |
| P2-2 | 实时进度 | `run_benchmark_with_progress` + 每完成一题更新 `live_state`（现在只在开始/结束更新） |
| P2-3 | 内置 AB/多 run 对比 | `compare` 输出逐题 diff、共同题集、口径统一后的 delta；替代手工对报告 |
| P2-4 | 限速与并发按 provider | 每 provider `qps`/`concurrency` 配置，避免 429/配额瞬间打满 |
| P2-5 | 监控内置 | 运行中输出 RPM、token/s、错误率、ETA（替代 `monitor_run.sh`/`req_rate.sh`） |
| P2-6 | 结果归档 | `results/` 按 `model/date/config-hash` 归一化；提供 `--prune`/导出 |
| P2-7 | 离线资源 | 内联 chart.js；前端字体本地化 |
| P2-8 | 任务模板 | `smoke`（20 题）、`verify`、`full`、`frontier` 预设，减少手写命令 |

## 4. 建议迭代顺序

1. **Sprint 1（可信度）**：P0-1、P0-2、P0-4 + P1-2；用 `kimi-k3-full` 与 `dsv4.1-full` 做回归。
2. **Sprint 2（长跑可用）**：P0-3、P1-1、P1-5、P1-6；用 1,000 题中断/续跑演练。
3. **Sprint 3（安全与分享）**：P0-5、P0-6、P1-7、P2-1/2；再做对外发布。

## 5. 验收基线（用历史数据）

| 回放对象 | 期望 |
|---|---|
| `results/kimi-k3-full` | valid-only 90.63%（851/939）可被 `analyze` 复算；575 例归类为 Auth/Quota |
| `results/dsv4.1-full` 链 | 4 代结果能画出 lineage；rescore 不再靠目录名 |
| `results/xrtoken-v41flash-261017` | 10 例 timeout 计入 `Truncated`，成本非 0 |
| `results/ab-xrtoken-vs-official` | 官方侧 607 error 不再拉低 valid_accuracy |


## 6. 完成进度（2026-12-07）

| 项 | 状态 |
|---|---|
| P0-1 code_execution 防作弊（tests 快照 + sentinel） | ✅ 已实现 + 2 个回归测试 |
| P0-2 沙箱最小根（不再绑定宿主 `/`） | ✅ 已实现 + `/etc/hostname` 不可见测试 |
| P0-3 错误分类 | ✅ `ErrorKind` + `error_breakdown` + 逐题 `case_error_kinds` 持久化 + 回归测试 |
| P0-6 沙箱 RLIMIT | ✅ 已实现 |
| P1-1 超时退避 + partial 回收 | ✅ 翻倍退避（上限 900s）+ task-local deadline 让流式请求在超时前返回已生成文本；partial 标记 `timeout_partial`、保留输出/token、不计分 |
| P1-2 `agent-bench analyze` | ✅ Kimi K3 回放 90.6%/62.0% 与历史一致 |
| P1-3 self-judge 标记 | ✅ manifest + 终端警告 + SUMMARY |
| P1-4 judge JSON 加固 | ✅ 3 个单测 |
| P1-5 max_tokens/成本 | ✅ 尊重配置 + 重试 usage 累计 |
| P1-6 rescore 数据集指纹 | ✅ 内容指纹（path+bytes）校验 + `--force` |
| P1-7 Ctrl-C + 周期 checkpoint | ✅ 每 50 题落 partial 汇总（原子写），`--resume-failed <partial>` 实测通过 |
| P1-8 Elo | ✅ merge 后重算 |
| P2-1 Dashboard 元数据/实时 | ✅ `.meta.json` sidecar + 每 50 题更新 live 面板 |
| P2-12 报告体积 | ✅ HTML 内嵌输出截断（`max_output_chars=2000`）；JSON 保留全量输出作为证据 |
| 临时脚本清理 | ✅ 已内化/清理 |
| 自服务评测包 | ✅ `scripts/eval-remote-endpoint.sh` + `docs/evaluation-kit.md` 实测通过 |

### 说明

- **JSON 结果文件仍保留全量 `model_output`**：这是评测证据，截断会破坏可复核性；体积问题通过 HTML 截断 + dashboard meta + 报告摘要解决。
