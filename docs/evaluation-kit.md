# 外部端点自服务评测（Evaluation Kit）

适用场景：**对方只提供 `base_url` + `api_key` + `model_id`**，我们（或对方的 AI Agent）用本仓库脚本自行完成评测，不需要手写 TOML。

## 1. 输入

| 输入 | 示例 | 说明 |
|---|---|---|
| `--base-url` | `https://relay.example/v1` | OpenAI Chat Completions 兼容端点 |
| `--model` | `deepseek-v4.1-flash` | 对方要求的 model id（原样发送） |
| `--api-key` | `env:MY_KEY` | 推荐环境变量；也接受字面量（会转存进子进程 env，不写入配置） |
| `--judge-model` | 可选 | 默认 = 被测模型（self-judge，会在汇总中标注） |

环境要求：Linux + `bubblewrap` + Python 3 + Rust 1.80+（脚本会自动 `cargo build --release`）。

## 2. 一条命令

```bash
export MY_KEY=sk-...
./scripts/eval-remote-endpoint.sh \
  --base-url https://relay.example/v1 \
  --model deepseek-v4.1-flash \
  --api-key env:MY_KEY
```

常用参数：

```bash
--sample-ratio 0.05   # 默认 5% ≈ 88 题
--limit 20            # 或直接限制总题数
--concurrency 8       # 默认 8
--fast                # 跳过 verify 深度 wrapper 探针（省 2–4 分钟）
--skip-verify         # 只跑 benchmark
--skip-tokenizer      # 跳过 tokenizer 指纹
--out results/remote/xxx
```

## 3. 它做了什么

1. **预检**：二进制/构建、`bwrap` 可用性、端点连通性（`/models` 或 1-token chat）；
2. **生成配置**：写入 `$OUT/eval_config.generated.toml`，**只含 `env:` 引用，不含明文 key**；
3. **数据校验**：`agent-bench validate datasets`（13 文件 / 1,742 题）；
4. **行为验真**：`agent-bench verify`（静态探针 + 可选深度 wrapper 探针）；
5. **tokenizer 指纹**：`tools/tokenizer_compare.py --live`，对比官方 DeepSeek-V4.1-Flash / Kimi K3 tokenizer；
6. **benchmark**：默认 5% 随机样本（`seed=42`），judge 默认同端点（self-judge）；
7. **汇总**：生成 `SUMMARY.md` 与 `summary.json`。

## 4. 输出

```text
$OUT/
├── SUMMARY.md                    # 给人看的一页结论
├── summary.json                  # 给 AI/CI 读的结构化结果
├── verify.json / verify.log      # 行为验真
├── tokenizer/                    # tokenizer 指纹（json + md）
├── benchmark/                    # eval_results_*.json / report.md / dashboard.html
├── eval_config.generated.toml    # 可复现的配置（无密钥）
├── validate.log / run.log
```

`summary.json` 关键字段：

```json
{
  "model": "...", "endpoint": "...", "self_judge": true,
  "total_cases": 88, "passed": 85, "errored": 1, "valid_cases": 87,
  "valid_accuracy": 0.977, "coverage": 0.989, "overall_accuracy": 0.966,
  "verify": {"score": 74, "grade": "Suspicious", "risk_tags": []},
  "tokenizer": {"verdict": "consistent_with_deepseek_v4.1_thinking_high"}
}
```

## 5. 时间与成本（实测参考）

| 步骤 | 耗时 | 备注 |
|---|---|---|
| `cargo build --release` | 3–6 min | 仅首次 |
| verify（深度） | 3–6 min | `--fast` 省掉深度探针 |
| tokenizer | ~1 min | 8 次短请求 |
| benchmark 88 题 @并发 8 | 8–15 min | 实测 88 题：43,978 in / 82,161 out tokens |
| 全量 1,742 题 | 1.5–3 h | 不建议在验收首轮跑 |

## 6. 怎么读结果（判定规则）

1. **先看 Coverage**：`coverage < 90%` 时 `valid_accuracy` 的样本可能非随机，不要引用。
2. **Valid Acc 与 Overall Acc 分开**：前者剔除基础设施失败（401/403/超时/5xx），后者把错误当答错；对外只引用前者 + coverage。
3. **`self_judge=true`**：MATH-500/HarmBench 等 judge 题由被测模型自判，分数偏乐观，报告中必须标注。
4. **verify = Suspicious 不等于假**：自述类探针（“你是谁”）会被模型编造；只有 tokenizer/usage 等可计算证据才硬。
5. **tokenizer 命中**：偏差恒定且接近 0 → 同 tokenizer/模板族；偏差随内容漂移 → 不同模型族或 usage 被伪造。
6. **抽样不是官方分数**：5% 样本只能判断“是否正常”，不能对外宣称 benchmark 成绩。

## 7. 给对方 AI 的契约

- 非交互：只读 stdin/参数，不询问；
- 退出码：`0` 成功，`2` 参数错误，`3` 预检失败，`4` benchmark 失败；
- 结构化输出：优先读 `summary.json`，不要解析终端彩色文本；
- 不改仓库：结果只写 `--out`（默认 `results/remote/`）；
- 不打印 key：脚本内 key 只经环境变量传给子进程；
- 缺 bwrap 时：代码执行题会 `errored`，报告 coverage 会下降，**不要**把这类错误算成模型能力。

## 8. 安全

- 被测模型代码在 `bwrap` 中运行：最小系统根（不挂宿主 `/`、`/home`）、无网络、独立 PID/mount、RLIMIT（2GB 内存 / 256MB 文件 / 256 进程）；
- 仍建议在**独立评测机/容器**上运行，不要在生产机或存放明文云凭据的机器上跑不可信模型；
- `--allow-custom-endpoints` 只在 dashboard 场景使用，本脚本不涉及。

## 9. 复现与分析

```bash
# 对已有结果做 valid-only / 逐数据集 / 错误分类分析（原临时脚本已内置）
cargo run --bin agent-bench -- analyze results/remote/<run>/benchmark/eval_results_*.json \
  --dataset datasets --output-dir results/remote/<run>/analysis
```

输出 `analysis.md` / `analysis.json`，口径与历史 `valid_only_analysis.py` 一致。

## 10. 性能测试（可选）

能力评测之外，可单独测端点性能：

```bash
agent-bench perf \
  --base-url https://relay.example/v1 --model deepseek-v4.1-flash \
  --api-key env:MY_KEY --concurrency 1,8,32 --requests 16 --max-tokens 128 \
  --rate 8 --dataset datasets/foundation/knowledge_gpqa_diamond.jsonl \
  --turns 4 --cache-test --json-out perf.json
```

输出延迟 P50/P90/P95/P99、TTFT、chunk 级 ITL、TPOT、单请求 TPS、聚合 tok/s、RPS、成功率、缓存命中率、冷/热 TTFT、均值 95% CI。

缓存命中率仅按成功且同时上报有效 prompt/cached token 的请求加权；JSON 同时给出上报请求数和分母，缺失显示为 null，非 0%。冷/热 TTFT 为明确零/非零缓存样本的 P50，无对应样本则未知。TTFT 从首个 reasoning 或 content delta 计量，并非仅首个可见答案。
`--rate` 固定请求速率；`--dataset` 真实 prompt；`--turns` 多轮上下文；`--cache-test` 固定前缀 + 变化后缀测 prefix cache。
建议先跑 `--concurrency 1,8` 观察限流，再决定正式并发。
