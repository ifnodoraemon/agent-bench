# 对外分享清单（Sharing Checklist）

目标：让别人 `git clone` 后能在 10 分钟内跑通，且**不泄露**任何密钥/内部材料。
本文件同时记录本次整改已完成的项与仍需仓库所有者执行的项。

## 0. 一句话判断

- **可演示**：`README` 的 3 分钟无密钥路径已可跑通（mock + 看大屏）。
- **可对外**：还差 **提交工作区** 与 **更新截图/确认远端归属** 两步（见 §2）。

## 1. 必须做（阻断分享）

| # | 项 | 状态 | 说明 |
|---|---|---|---|
| M1 | 补 `LICENSE-MIT` / `LICENSE-APACHE`，统一 `web/package.json` 许可 | ✅ 已完成 | 与 `Cargo.toml` 的 `MIT OR Apache-2.0` 一致 |
| M2 | 扩展 `.gitignore`：`eval_config.*.toml`、`申报材料/`、`*.docx`、`datasets_extra/` | ✅ 已完成 | 防止 `git add -A` 误带内部材料 |
| M3 | 明文密钥改 `env:`（`eval_gpustack.toml` 的内网 IP + 4 个 key） | ✅ 已完成 | **仍建议到 GPUStack 后台轮换这 4 个 key**（曾以明文落盘） |
| M4 | 新增 `AGENTS.md`（AI 代理指南） | ✅ 已完成 | 告诉 Claude Code/Codex/Cursor 怎么构建、评测、避坑 |
| M5 | 提交工作区，让 clone 与 README/1,742 条一致 | ⬜ **待执行** | 见 §2 命令 |
| M6 | 把复现所需但未跟踪的文件纳入版本库 | ⬜ **待执行** | `tools/*.py`、`research/`、`docs/reports/`、`analysis/tokenizer/`、GPQA/AIME JSONL |
| M7 | 确认 GitHub 远端归属（个人账号 vs 组织） | ⬜ 待确认 | 当前 `origin = github.com/ifnodoraemon/agent-bench` |
| M8 | **不要 `zip -r` 整个工作区** | ⚠️ 注意 | 用 `git archive -o share.zip HEAD`；工作区含 `results/`(177MB)、`target/`、`申报材料/` |

## 2. 待执行命令（由仓库所有者运行）

```bash
cd /path/to/agent-bench

# 1) 先看一遍将要提交的内容
git status --short

# 2) 加入整改与复现证据（按需删减）
git add LICENSE-MIT LICENSE-APACHE .gitignore README.md AGENTS.md CONTRIBUTING.md SECURITY.md
git add docs/ tools/ research/ analysis/ datasets/ scripts/ crates/ web/package.json web/package-lock.json

# 3) 确认没有敏感文件被加入
git status --short | grep -E '申报材料|eval_config\.(ab|xrtoken|kimi|gpustack)|\.docx' && echo "STOP: 敏感文件"
git grep -nE 'sk-[A-Za-z0-9]{20,}|gpu[A-Za-z0-9]{20,}' || echo "no plaintext keys in tracked files"

# 4) 提交并推送（自行确认远端）
git commit -m "docs+chore: make repo shareable (license, gitignore, AGENTS.md, live tokenizer probe)"
git push origin main

# 5) 分享包（如需要）
git archive -o /tmp/agent-bench-share.zip HEAD
```

## 3. 应该做（第一印象）

| # | 项 | 状态 | 说明 |
|---|---|---|---|
| S1 | README 增加“3 分钟无密钥体验” | ✅ 已完成 | `--mock` + 看大屏，不需要 API key/Node |
| S2 | 修正 Node 版本声明 | ✅ 已完成 | Node ≥20.19 / ≥22.12；`web/package.json` 同步 `engines` |
| S3 | 新增排障文档 | ✅ 已完成 | `docs/troubleshooting.md`（bwrap userns、`env:`、UA 403、CDN） |
| S4 | 新增 `CONTRIBUTING.md` / `SECURITY.md` | ✅ 已完成 | 门禁、评测器约定、漏洞上报、已知边界 |
| S5 | 更新大屏截图 | ⬜ 待做 | 现有截图是 2026-08，题目数与 UI 均过时；用真实 1,742 条重截 |
| S6 | AIME 许可风险 | ⚠️ 注意 | 上游 revision/license 未核实，对外版建议移除或显式标注 |
| S7 | 截图/README 去内部化 | ⬜ 待做 | 把内部模型名（`glm-5.2-fp8` 等）替换为公开/mock 名称 |
| S8 | 离线资源 | ⬜ 可选 | HTML 图表依赖 CDN、字体依赖 Google Fonts |

## 4. 可选（加分）

- `scripts/demo.sh`：一条命令完成 build + validate + mock + dashboard；
- `examples/demo-results/`：20 条 mock 结果，避免“需要自己跑才能看大屏”；
- `Dockerfile` / devcontainer：把新机器 25–40 分钟压到 3 分钟；
- `.github/ISSUE_TEMPLATE/`、`pull_request_template.md`、`dependabot.yml`；
- `README.en.md`；
- `git tag -a v0.1.0` + Release notes（附数据 SHA256）。

## 5. 本次整改产生的文件

| 文件 | 作用 |
|---|---|
| `LICENSE-MIT`、`LICENSE-APACHE` | 双许可全文 |
| `AGENTS.md` | AI 代理工作指南 |
| `CONTRIBUTING.md`、`SECURITY.md` | 社区/安全入口 |
| `docs/troubleshooting.md` | 安装与运行排障 |
| `docs/roadmap.md` | 基于历史任务的改进路线图 |
| `docs/reports/wjapi-dsv41-flash-2026-12-07.md` | wjapi.vip 实测报告（验真 + 指纹 + 88 题） |
| `analysis/tokenizer/tokenizer_live_*.{json,md}` | live tokenizer 指纹证据 |
| `tools/tokenizer_compare.py` | 新增 `--live` 多家族指纹模式 |
| `scripts/eval-remote-endpoint.sh`、`docs/evaluation-kit.md` | 外部端点一条命令自服务评测 |
| `crates/eval-cli/src/commands/analyze.rs` | 内置 valid-only / 错误分类分析（替代临时脚本） |
| `README.md` | 徽章、3 分钟上手、文档索引、许可 |
| `.gitignore` | 本地配置/内部材料/大目录 |
| `eval_gpustack.toml` | 明文 key/内网 IP → `env:` |
| `web/package.json` | 许可、`engines` |
| `crates/eval-core/src/verifier/mod.rs` | 修 2 处 clippy（`field_reassign_with_default`、`for_kv_map`） |

## 6. 分享前 60 秒自检

```bash
git status --short                       # 不应有 申报材料/eval_config.*（除 example）
git ls-files | wc -l                     # 记录文件数
git grep -nE 'sk-[A-Za-z0-9]{20,}' || echo OK
cargo run --bin agent-bench -- validate datasets && echo DATASETS_OK
git archive -o /tmp/share.zip HEAD && unzip -l /tmp/share.zip | tail -3
```
