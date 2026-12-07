# Live tokenizer / chat-template fingerprint

- endpoint: `https://wjapi.vip/v1`
- model id: `deepseek-v4.1-flash`
- verdict: **`consistent_with_deepseek_v4.1_thinking_high (all 8 probes within +/-2, spread 0)`**

`delta = upstream-reported usage.prompt_tokens − candidate-tokenizer expected`

| prompt | chars | observed | deepseek_v4.1_thinking_high | deepseek_v4.1_thinking_low | kimi_k3_bare | kimi_k3_effort_max |
|---|---:|---:|---:|---:|---:|---:|
| hello_en | 5 | 31 | +0 | +0 | +9 | -58 |
| hello_zh | 2 | 31 | +0 | +0 | +9 | -58 |
| en_sentence | 72 | 46 | +0 | +0 | +9 | -58 |
| zh_sentence | 27 | 46 | +0 | +0 | +9 | -58 |
| mixed | 50 | 48 | +0 | +0 | +9 | -58 |
| code | 87 | 66 | +0 | +0 | +9 | -58 |
| numbers | 52 | 49 | +0 | +0 | +9 | -58 |
| long_en | 370 | 93 | +0 | +0 | +9 | -58 |

## Summary

| candidate | median | spread | exact ±2 |
|---|---:|---:|---:|
| deepseek_v4.1_thinking_high | 0.0 | 0 | 8/8 |
| deepseek_v4.1_thinking_low | 0.0 | 0 | 8/8 |
| kimi_k3_bare | 9.0 | 0 | 0/8 |
| kimi_k3_effort_max | -58.0 | 0 | 0/8 |

A matching family keeps a **constant** offset across all prompts; content-dependent deltas mean a different tokenizer.
