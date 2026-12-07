# 贡献指南（Contributing）

感谢参与 `agent-bench`。本仓库是**证据优先**的评测框架：任何改动都不能以“跑出好看的分数”为目标。

## 1. 环境

```bash
# Linux + Rust 1.80+ + bubblewrap + Python 3
sudo apt-get install -y bubblewrap python3
cargo build --release
```

前端（仅重建大屏时需要）：Node ≥20.19 或 ≥22.12。

## 2. 提交前门禁

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin agent-bench -- validate datasets   # 必须 0，当前 1,742 条
```

改了 `web/` 再加：`cd web && npm ci && npm run build`。

## 3. 依赖方向

```text
eval-core  ←  eval-agent  ←  eval-suites  ←  eval-cli
```

- 不要把 CLI/HTTP 逻辑塞进 `eval-core`；
- `eval-core` 不依赖 `tokio` 之外的运行时假设；
- 新增协议实现放 `crates/eval-core/src/model/`，并补 mock 单测。

## 4. 新增/修改 evaluator

1. 实现 `Evaluator` trait；
2. 至少 1 个正向 + 1 个负向单测（边界、格式错误、部分输出）；
3. 确定性判定优先；必须用 LLM 时，明确标注 `llm_judge` 并支持无 judge 时失败；
4. 用 `agent-bench rescore` 回放历史结果验证改动，不要直接重跑模型。

## 5. 新增数据集

1. 放 `datasets/<category>/*.jsonl`，每行一条用例；
2. 更新 `datasets/MANIFEST.json`：source URL、revision、license、sha256、sample_seed；
3. 跑 `validate datasets`；
4. 在 `datasets/README.md` 说明来源与抽样规则；
5. 许可不明（如 AIME）必须标 `unconfirmed`，并在 README 限制声明中注明。

## 6. 敏感信息

- 配置只用 `api_key = "env:VAR"`；
- `eval_config*.toml`、`申报材料/`、`.env*` 已在 `.gitignore`；
- 提交前：`git status --short`，确认没有本地端点/密钥/内部材料；
- 报告中不得包含 API key、内网地址、个人路径。

## 7. PR 检查清单

- [ ] 四条门禁全绿（fmt / clippy / test / validate）
- [ ] 新增行为有测试；修 bug 有回归用例
- [ ] 报告字段向后兼容（`#[serde(default)]`）
- [ ] 没有伪造分数/mock 冒充真实测量
- [ ] 文档同步（README / AGENTS.md / docs/）
