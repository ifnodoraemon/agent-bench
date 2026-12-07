# 加固项验证记录（2026-12-07）

本文件记录本轮 P0/P1/P2 修复的可复现验证。所有命令在仓库根目录执行。

## 自动测试

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin agent-bench -- validate datasets   # 13 files / 1,742 cases / 0 errors
```

专项测试：

- `crates/eval-core/src/evaluators/code.rs`：`blocks_tests_file_overwrite`、`blocks_ctypes_exit_bypass`（防作弊）；
- `crates/eval-core/src/sandbox.rs`：`host_root_is_not_visible`（最小根）、`sandbox_binds_workspace_read_write`；
- `crates/eval-core/src/metrics/stats.rs`：`classifies_infra_error_kinds`（typed error taxonomy）；
- `crates/eval-core/src/evaluators/schema.rs`：3 个 judge JSON 解析测试；
- `crates/eval-cli/src/commands/rescore.rs`：`fingerprint_is_stable_and_content_sensitive`（数据集内容指纹）。

## 手工可复现验证

### 1. 超时 partial 回收

用极小 `case_timeout_scale` 触发软 deadline，验证返回 `timeout_partial` 且保留输出：

```toml
[benchmark]
case_timeout_scale = 0.05
[[models]]
id = "partial-test"
protocol = "openai_chat"
model_name = "deepseek-v4.1-flash"
base_url = "https://wjapi.vip/v1"
api_key = "env:WJ_KEY"
```

```bash
agent-bench run -c /tmp/eval_config.partial.toml \
  --dataset datasets/foundation/knowledge_gpqa_diamond.jsonl --limit 2
```

结果中应出现：`finish_reason=timeout_partial`、`model_output` 非空、`error=Evaluation timed out; partial output recovered`。

### 2. 周期 checkpoint + 续跑

```bash
agent-bench run --mock --limit 120 -o /tmp/ckpt-test
ls /tmp/ckpt-test/partial/          # eval_results_partial_<model>.json
agent-bench run --mock --resume-failed /tmp/ckpt-test/partial/eval_results_partial_*.json \
  --limit 2 -o /tmp/ckpt-resume
```

应打印 `Resuming: isolated N failed/errored test cases`。

### 3. Ctrl-C 取消并落盘

```bash
agent-bench run -c eval_config.toml --limit 20 -j 1 -o /tmp/cancel-test &
sleep 10; kill -INT $!
```

结果 JSON 中应出现 `error_breakdown: {"cancelled": N}`，且文件已保存。

### 4. Dashboard 实时进度

启动 `dashboard` 后发起 run，`/api/live` 的 `completed_cases` 应在评测结束前每 50 题递增（而非只在结束时跳变）。

### 5. 自服务评测包

```bash
./scripts/eval-remote-endpoint.sh \
  --base-url https://wjapi.vip/v1 --model deepseek-v4.1-flash \
  --api-key env:WJ_KEY --limit 3 --fast
```

应生成 `SUMMARY.md`、`summary.json`、`verify.json`、`benchmark/`。
