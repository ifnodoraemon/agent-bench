# 安全策略（Security）

## 报告漏洞

请**不要**开公开 Issue。使用 GitHub 的 [Security Advisory](../../security/advisories/new) 私密报告，或直接联系仓库维护者。

请包含：复现步骤、影响范围、版本/commit、是否可稳定复现。我们会在 7 天内确认。

## 支持范围

当前为原型阶段，仅维护 `main` 分支最新版本。

## 重点关注

- **沙箱逃逸**：`bwrap` 参数、路径校验、符号链接、`/proc` 访问、资源耗尽；
- **凭据泄露**：结果 JSON / Markdown / HTML / 日志中出现密钥、内网地址、宿主文件内容；
- **Dashboard**：鉴权绕过、CSRF、路径穿越、SSRF（`--allow-custom-endpoints`）、大 body DoS；
- **评测完整性**：模型覆盖/删除测试文件、`sys.exit`/`ctypes._exit` 绕过、judge 注入。

## 已知边界（不是漏洞，但使用前必须知道）

1. **沙箱目前把宿主根只读挂入**（`--ro-bind / /`）：被测代码可读取宿主上任意可读文件。**不要在存放明文凭据的机器上评测不可信模型**；修复计划见 [docs/roadmap.md](docs/roadmap.md) P0-6。
2. **中转端点不可信**：模型可能被替换/量化/包装，`verify` 探针只能给弱证据；tokenizer 指纹只能证明分词器同族，不能证明权重未被篡改。
3. **LLM Judge 不可信**：可能被注入、偏好冗长、同模型自判有偏；报告中的 judge 分数需人工抽检。
4. **`--allow-custom-endpoints` 是有意放宽**：开启后允许 Web 请求指定端点，请配合网络出口白名单使用。
5. **报告可能包含模型原始输出**：分享前请检查是否含敏感 prompt/数据。

## 部署建议

- Dashboard 默认只绑 `127.0.0.1`，不要直接暴露公网；
- 评测机使用独立账号/容器，不挂载个人 home 与云凭据；
- API key 只经环境变量注入，定期轮换；
- 分享结果前跑一遍 `git status` 与密钥扫描（见 [docs/sharing.md](docs/sharing.md)）。
