# 排障指南（Troubleshooting）

## 1. `bwrap` 相关

### 现象：`Refusing to execute ... without isolation` 或沙箱测试直接失败

框架默认 **fail-closed**：没有可用的 `bubblewrap` 就拒绝执行 Agent/CodeExecution 用例。

```bash
# 1) 是否安装
bwrap --version
sudo apt-get install -y bubblewrap

# 2) 冒烟：能否创建 user namespace
bwrap --die-with-parent --unshare-all --ro-bind / / -- /bin/true && echo OK

# 3) Ubuntu 24.04 / 部分发行版：AppArmor 限制非特权 userns
sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
# 永久化：
echo 'kernel.apparmor_restrict_unprivileged_userns=0' | sudo tee /etc/sysctl.d/99-bwrap.conf
```

> 仅本地调试可临时 `AGENT_BENCH_ALLOW_UNSANDBOXED=1`；CI 与正式评测不要设置，否则结果不可信。

### 现象：CI 里沙箱测试被跳过

CI runner 可能不允许 userns。`sandbox.rs` 的测试在无隔离时会 `return`（跳过）；需要真实隔离时应在支持 userns 的 runner 或容器里跑。

## 2. 环境变量与密钥

### 现象：明明 `export` 了 key，还是 401

当前实现里 `api_key = "env:OPENAI_API_KEY"` 在变量缺失时**不会报错**，而是把字面量 `"env:OPENAI_API_KEY"` 当密钥发出，服务端返回 401/403，错误信息通常不指向根因。

排查：

```bash
env | grep -E 'OPENAI|ANTHROPIC|DEEPSEEK|YOUR_KEY'
# 或在 config 里先改用明文做一次连通性测试（仅本地，勿提交）
```

建议所有配置统一 `env:NAME`，并在 shell rc / 启动脚本里显式导出。

## 3. Node / 前端

- 需要 **Node ≥20.19 或 ≥22.12**（vite 8 的 `engines` 要求）；Node 18 会直接装不上。
- 只想看大屏：不需要 Node，仓库已带 `web/dist`，直接 `agent-bench dashboard`。
- 重建前端：`cd web && npm ci && npm run build`。

## 4. Dashboard

```bash
agent-bench dashboard --port 5173 --results results/
# 终端打印 http://127.0.0.1:5173/?token=...
```

- 默认只绑 `127.0.0.1`；`--host 0.0.0.0` 会扩大暴露面，需自行加防火墙/反代。
- 打开带 token 的 URL 后会写 HttpOnly Cookie 并 302。
- curl 调试：`curl -H "X-Auth-Token: <token>" http://127.0.0.1:5173/api/runs`。
- 自定义端点需 `--allow-custom-endpoints`，且必须显式给 `api_key`（不允许 `env:`）。

## 5. 报告

- HTML 报告的图表依赖 CDN（`cdn.jsdelivr.net/npm/chart.js`）；离线/内网会没有图，但表格与数据仍在。
- 结果文件很大时（>1 万题）JSON/HTML 会到数十 MB，属已知问题，可先用 `--limit` / `rescore` 验证。

## 6. 评测语义

- **`errored` 不是答错**：HTTP 401/403/5xx、超时、缺沙箱属于基础设施失败，应从 `valid_accuracy` 剔除；对外引用必须同时给 coverage。
- **`--mock`** 只用于演示，报告中会标注“非真实测量”。
- **judge 缺失**：`llm_judge` 题会失败并给出原因，不会偷偷回退到 exact_match。

## 7. 网关/中转

- 部分网关拦截默认 `Python-urllib/*` UA（如返回 `403 error code: 1010`），请求需显式 `User-Agent`。
- `reasoning_effort` 不一定被所有中转支持；可先用 `curl` 验证是否被接受。
- tokenizer 指纹：`tools/tokenizer_compare.py --live` 可判断端点上报的 `prompt_tokens` 是否与某个官方 tokenizer 一致，见 [tokenizer-fingerprint.md](tokenizer-fingerprint.md)。

## 8. 数据集

```bash
cargo run --bin agent-bench -- validate datasets
```

返回非 0 时按错误行修复；新增数据集必须同步 `datasets/MANIFEST.json`（来源、revision、license、sha256、抽样种子）。
