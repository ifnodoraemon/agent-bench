# Tokenizer / chat-template 指纹对比（官方 Kimi K3 vs 网关）

**对象**：`https://api-token.linkhyperion.cn/v1` · model `kimi-k3`
**对比基准**：官方 `moonshotai/Kimi-K3` 权重仓库（revision `f831ab66814297da540d832a5235f8e904f29d06`，2026-09-02）中的
`tiktoken.model` + `tokenizer_config.json` + `encoding_k3.py`（XTML chat template）+ `tokenization_kimi.py`
**时间**：2026-11-17 17:55–18:10（离线分析 + 少量 live 微探针）
**工具**：`tools/tokenizer_compare.py`（离线、可复现，零 API 额度）

## 0. 结论

1. **网关上报的 `usage.prompt_tokens` 与官方 K3 tokenizer + XTML 模板高度一致**：826 个可重建样本里 **中位数偏差 −3 tokens**，**82.8% 落在 ±5 tokens**，7 个确定性数据集（MMLU、MMLU-Pro、GSM8K、HumanEval、MBPP、IFEval、LongBench）的**逐数据集中位数全部是 −3**。live 微探针（4 组固定文本）同样稳定 −3。
2. 对照模型（DeepSeek-V4.1-flash 的历史 1,514 题运行）在同一「官方 K3 期望」下 **仅 7.7% 落在 ±5、p95 偏差 70 tokens、中位数 +9** —— 完全不同的 tokenizer/模板。**这就是“tokenizer 指纹”能区分模型族的直接证据。**
3. 因此：网关后端**确实运行 K3 系模型（或精确复刻其 tokenizer + chat template）** —— 这是比 benchmark 分数更强的一致性证据。
4. **修正上一轮的一个结论**：`Now the system is invoked with \`thinking_effort=...\`` **不是中转 wrapper**，而是官方 K3 模板（`encoding_k3.py` 的 `_internal_system_message("thinking-effort", ...)`）在 `thinking_effort` 参数存在时自动生成的 system message；token 计数证明它确实被渲染（+67 tokens）。
5. 而探针里模型自述的 `You are an AI assistant accessed via an API` **没有对应的 token 开销**（若存在应 +20 tokens 左右；实测是 −3 而非 +17）→ 更可能是**模型编造/自我描述**，而非网关注入的 system prompt。
6. **异常（需要后续验证）**：52 例匹配「无 effort 消息」模板（缺那 67 tokens），90 例两种模板都不匹配；其中 13 例 LongBench 长上下文 prompt_tokens 虚高（最多 +8,339）。提示网关可能**多上游通道/多模板版本混用**，或对部分请求的计费/usage 统计异常。

## 1. 方法

- 官方 tokenizer 用 `tiktoken`（`tiktoken.load.load_tiktoken_bpe` 读 `tiktoken.model`）+ 官方 `pat_str` 正则构造；特殊 token 用 `tokenizer_config.json` 的 `added_tokens_decoder`。
- chat template 直接调用官方 `encoding_k3.build_chat_segments()`（纯 Python，无 transformers 依赖），逐 segment 按 `tokenization_kimi.py` 的 `_encode_text_piece` 规则编码。
- 对每个记录样本：`expected = tokenize(official_template(user_prompt))`，`delta = recorded.prompt_tokens − expected`。
- 比较 4 种假设：
  | 假设 | system 前缀 | thinking_effort |
  |---|---|---|
  | `official_bare_effort_max` | 无（客户端只发 user） | `max`（K3 默认，模板自动加内部 system 消息） |
  | `official_bare_no_effort` | 无 | 不加（模板不渲染 effort 消息） |
  | `relay_wrapper_plus_effort_max` | `You are an AI assistant accessed via an API` | `max` |
  | `relay_wrapper_no_effort` | 同上 | 无 |
- **排除**：带 `tools` 的 BFCL 100 题（工具声明渲染复杂）；`llm_judge`/`agent_trajectory` 题（`CaseResult.prompt_tokens` 会把 judge 用量加进来，MATH-500/HarmBench 因此被排除）。

## 2. 结果（826 个确定性样本）

| 假设 | median Δ | p95 \|Δ\| | within ±5 |
|---|---:|---:|---:|
| **official_bare_effort_max** | **−3** | 72 | **82.8%** |
| official_bare_no_effort | +64 | 64 | 6.3% |
| relay_wrapper_plus_effort_max | −23 | 92 | 0.0% |
| relay_wrapper_no_effort | +44 | 44 | 1.0% |

逐数据集中位数（best hypothesis）：MMLU −3、MMLU-Pro −3、GSM8K −3、HumanEval −3、MBPP −3、IFEval −3、LongBench −3；TruthfulQA 仅 2 个有效样本（−69.5），不具统计意义。

样本分类（826 例）：
- **684 例（82.8%）** 精确匹配「官方模板 + effort=max」，偏差恒为 −3；
- **52 例（6.3%）** 匹配「官方模板但不含 effort 消息」（偏差也恒为 −3，只是少了 67 tokens 的内部消息）；
- **90 例（10.9%）** 两者都不匹配（见 §3）。

**对照模型**（DeepSeek-V4.1-flash，同一批 826 题、同一「官方 K3 期望」）：
最好的假设是 `official_bare_no_effort`，median +9、within ±5 仅 7.7%、p95 \|Δ\| 70 —— 与 K3 的 −3/82.8% 形成清晰区分。

## 3. 异常分析（诚实记录）

| 类别 | 数量 | 现象 | 可能解释 |
|---|---:|---|---|
| 缺 effort 消息 | 52 | 比 official_bare_effort_max 少 ~67 tokens（= 内部 thinking_effort 消息大小），但比 no_effort 假设仍差 ~-3 | 网关/上游对部分请求未传入 `thinking_effort`（多模板版本或转发路径不同） |
| MMLU/IFEval/MBPP/HumanEval 小偏移 | ~70 | Δ 在 −40 ~ −110 之间，接近「缺 effort 消息 + 若干 token 差」 | 同上，模板变体之间的 token 数差异 |
| LongBench 长文虚高 | 13 | `prompt_tokens` 比官方期望**多 1,696 ~ 8,339**；而同一题在 dsv4.1 运行中的计数与官方期望接近（差 ~1%） | 不是 K3 tokenizer 的计数：可能是 relay 自己的计费/统计（例如对长 prompt 的 fallback 估算），或请求被路由到不同上游通道；需要重复请求/分通道实验验证 |

这些异常**不改变主结论**（多数请求精确匹配官方模板），但说明该网关并非“单一官方通道的干净透传”，值得在采购/合规审计中追问。

## 4. Live 微探针（低额度消耗）

用 `max_tokens=8` 的极短请求读取 `usage.prompt_tokens`，与官方模板期望值对比（结果文件 `analysis/tokenizer/live_probe.json`）：

| 探针 | live prompt_tokens | 官方期望 | Δ |
|---|---:|---:|---:|
| ASCII+中文+代码混合（仅 user） | 108 | 111 | **−3** |
| 纯中文（仅 user） | 92 | 95 | **−3** |
| 纯代码（仅 user） | 117 | 120 | **−3** |
| `hello` + 显式 system 消息 | 106 | 109 | **−3** |
| ASCII 混合 + `reasoning_effort=low` | 109 | 112 | **−3** |
| `hello`（仅 user） | 网络读超时 | 89 | 未取到 |

**5/5 成功的 live 探针偏差都是 −3**，包括 `reasoning_effort=low`（官方模板会把 low 写进 effort 内部消息，期望值从 111→112，实测 109，Δ 仍为 −3），进一步确认：
网关确实走官方 K3 模板并渲染 effort 消息；客户端显式 system 消息会被透传并计入 tokens。

## 5. 复现

```bash
# 需要 tiktoken（默认 python 可能没有）
pip3 install --user tiktoken

# 离线：kimi-k3 实测运行 + dsv4.1 对照，输出 analysis/tokenizer/
/usr/bin/python3 tools/tokenizer_compare.py \
    --results results/kimi-k3-full/eval_results_20261117_125715.json \
    --control results/dsv4.1-full/eval_results_20261021_174621.json \
    --datasets datasets --out analysis/tokenizer
```

输出：`analysis/tokenizer/tokenizer_compare_*.{json,md}`（含每种假设的统计、逐数据集偏差、样本 case）。
tokenizer 官方文件缓存在 `~/.cache/agent-bench/kimi-k3-tokenizer/f831ab668142/`（tiktoken.model / tokenizer_config.json / encoding_k3.py / tokenization_kimi.py，revision 固定）。

## 6. 边界

1. `usage.prompt_tokens` 由网关/上游返回；tokenizer 一致只能证明**模型族/模板层一致**，不能排除“中转用官方 tokenizer 计费、实际模型不同”（但模板内部 effort 消息的存在让这种伪造成本很高）。
2. 只对比了 prompt tokens；completion tokens 与输出逐 token 行为未纳入。
3. judge-based 数据集（MATH-500、HarmBench）因 case token 含 judge 用量被排除；`tools` 类用例（BFCL）未纳入。
4. 异常样本（10.9%）说明网关存在多模板/多通道或统计异常，不能当成“单一官方 API 透传”。
5. tokenizer 指纹是**族级证据**，和 benchmark 分数、API 契约一样，都是证据链的一环，不是身份证明。

---

## 6. 通用化：live 模式与 DeepSeek-V4.1-Flash 基线（2026-12-07）

`tools/tokenizer_compare.py` 新增 `--live` 模式：不依赖 `eval_results_*.json`，直接向端点发送固定 prompt（`max_tokens=8`），读取 `usage.prompt_tokens`，与多个候选模型族的官方 tokenizer/chat-template 复算值对比。候选包括：

- `deepseek_v4.1_thinking_high` / `deepseek_v4.1_thinking_low`：官方 `deepseek-ai/DeepSeek-V4.1-Flash` @ `314113f8a7da` 的 `tokenizer.json` + `chat_template.jinja`；
- `kimi_k3_bare` / `kimi_k3_effort_max`：官方 `moonshotai/Kimi-K3` @ `f831ab66814` 的 `tiktoken.model` + XTML 模板。

判定原则：**匹配的模型族在全部 prompt 上保持恒定偏移；偏移随内容漂移 = tokenizer 不同**（或中转伪造 usage）。

```bash
/usr/bin/python3 tools/tokenizer_compare.py --live \
  --base-url https://wjapi.vip/v1 --model deepseek-v4.1-flash \
  --api-key env:WJ_KEY --out analysis/tokenizer
```

首次实测（`wjapi.vip`，2026-12-07）：8 条 prompt 对 DeepSeek-V4.1 官方模板的偏差**全部为 0**（spread=0），对 Kimi K3 为恒定 +9。详见 [reports/wjapi-dsv41-flash-2026-12-07.md](reports/wjapi-dsv41-flash-2026-12-07.md)。

**注意**：`deepseek_v4.1_thinking_high` 与 `_low` 的 prompt token 数相同（effort 只改数值 token），因此该指纹能区分模型族，**不能**区分思考强度档位；同族蒸馏/量化模型仍可能共享 tokenizer，需结合权重哈希与更多探针。
