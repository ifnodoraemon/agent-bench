use crate::dataset::Category;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DimensionScores {
    pub goal_score: Option<f64>,
    pub tool_score: Option<f64>,
    pub reasoning_score: Option<f64>,
    pub recovery_score: Option<f64>,
    pub efficiency_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResult {
    pub test_case_id: String,
    pub test_case_name: Option<String>,
    pub category: Category,
    #[serde(default)]
    pub difficulty: Option<String>,
    pub passed: bool,
    pub score: f64,
    #[serde(default)]
    pub dimensions: Option<DimensionScores>,
    pub reason: String,
    pub latency_ms: u64,
    pub ttft_ms: Option<u64>,
    pub tps: f64,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub cost_usd: f64,
    pub model_output: String,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    /// Persisted tool calls (BFCL/tool-calling) so offline rescore does not
    /// need to call the model again.
    #[serde(default)]
    pub tool_calls: Option<Vec<crate::model::ToolCall>>,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub trajectory_steps: Option<Vec<serde_json::Value>>,
    pub error: Option<String>,
}

/// Typed classification of a failed case. Infrastructure failures must not be
/// reported as "the model answered wrong"; this method centralizes the mapping
/// from the stored error message to a stable kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Timeout,
    Cancelled,
    Auth,
    Quota,
    Server5xx,
    Network,
    Sandbox,
    JudgeInvalid,
    Other,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Timeout => "timeout",
            ErrorKind::Cancelled => "cancelled",
            ErrorKind::Auth => "auth",
            ErrorKind::Quota => "quota",
            ErrorKind::Server5xx => "server_5xx",
            ErrorKind::Network => "network",
            ErrorKind::Sandbox => "sandbox",
            ErrorKind::JudgeInvalid => "judge_invalid",
            ErrorKind::Other => "other",
        }
    }
}

impl CaseResult {
    /// Classify an infra/transport failure. Returns `None` when the case was
    /// actually evaluated (whether it passed or answered wrong).
    pub fn error_kind(&self) -> Option<ErrorKind> {
        let message = self.error.as_deref()?;
        let m = message.to_ascii_lowercase();
        if m.contains("timed out") || m.contains("timeout") {
            Some(ErrorKind::Timeout)
        } else if m.contains("cancel") {
            Some(ErrorKind::Cancelled)
        } else if m.contains("quota") || m.contains("balance") || m.contains("insufficient") {
            Some(ErrorKind::Quota)
        } else if m.contains("401")
            || m.contains("403")
            || m.contains("unauthorized")
            || m.contains("forbidden")
        {
            Some(ErrorKind::Auth)
        } else if m.contains("sandbox") || m.contains("bwrap") {
            Some(ErrorKind::Sandbox)
        } else if m.contains("judge") && (m.contains("json") || m.contains("invalid")) {
            Some(ErrorKind::JudgeInvalid)
        } else if m.contains("500") || m.contains("502") || m.contains("503") || m.contains("504") {
            Some(ErrorKind::Server5xx)
        } else if m.contains("network") || m.contains("connect") || m.contains("dns") {
            Some(ErrorKind::Network)
        } else {
            Some(ErrorKind::Other)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CategorySummary {
    pub total_cases: usize,
    pub passed_cases: usize,
    /// Cases in this category whose model call failed (infra/transport error),
    /// i.e. they were never actually evaluated.
    #[serde(default)]
    pub errored_cases: usize,
    /// `total_cases - errored_cases`; the cases that were actually evaluated.
    #[serde(default)]
    pub valid_cases: usize,
    /// Passed among valid cases / valid_cases (0.0 when no valid case).
    #[serde(default)]
    pub valid_accuracy: f64,
    /// Accuracy over all cases — includes infra errors as failures.
    pub accuracy: f64,
    pub avg_score: f64,
    pub avg_latency_ms: f64,
    pub avg_tps: f64,
}

/// Provenance for one run: lets `rescore` and reports answer "which git
/// commit / config / dataset produced this number?" instead of relying on
/// directory names like ``-rescored3``.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RunManifest {
    pub run_id: String,
    pub started_at: String,
    pub finished_at: String,
    #[serde(default)]
    pub git_commit: Option<String>,
    #[serde(default)]
    pub config_fingerprint: Option<String>,
    #[serde(default)]
    pub dataset_fingerprint: Option<String>,
    #[serde(default)]
    pub dataset_files: usize,
    #[serde(default)]
    pub total_cases: usize,
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub judge_model: Option<String>,
    #[serde(default)]
    pub judge_self: bool,
    #[serde(default)]
    pub rescored_from: Option<String>,
    #[serde(default)]
    pub rescored_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelBenchmarkSummary {
    pub model_id: String,
    pub model_name: String,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub canonical_name: Option<String>,
    pub total_cases: usize,
    pub passed_cases: usize,
    /// Cases where the model call itself failed (HTTP 401/403 quota, 5xx,
    /// transport/network errors). These are stored in `CaseResult.error` and
    /// were NOT actually answered by the model, so they must not be reported
    /// as "wrong answers".
    #[serde(default)]
    pub errored_cases: usize,
    /// `total_cases - errored_cases`: cases the model actually answered.
    #[serde(default)]
    pub valid_cases: usize,
    /// Passed among valid cases / valid_cases. 0.0 when `valid_cases == 0`.
    #[serde(default)]
    pub valid_accuracy: f64,
    /// `valid_cases / total_cases` — how much of the suite was actually
    /// evaluated (0.0 when `total_cases == 0`).
    #[serde(default)]
    pub coverage: f64,
    /// Micro-Average Accuracy. NOTE: keeps the legacy denominator
    /// (`total_cases`), i.e. it INCLUDES infra errors as failures — use
    /// `valid_accuracy` to judge model quality and `coverage` to judge how
    /// trustworthy this number is.
    pub overall_accuracy: f64, // Micro-Average Accuracy (includes infra errors as failures)
    pub overall_score: f64, // Micro-Average Soft Score
    /// Macro-Average (Equal-weight per category). Also treats infra errors as
    /// failures for backward compatibility.
    pub macro_accuracy: f64, // Macro-Average (Equal-weight per category; includes infra errors as failures)
    pub macro_score: f64,              // Macro-Average Soft Score
    pub weighted_composite_index: f64, // Calibrated Difficulty Weighted Index (0-100)
    #[serde(default = "default_elo")]
    pub elo_rating: f64, // Dynamic ELO Battle Rating
    #[serde(default)]
    pub efficiency_index: f64, // Throughput & Latency Efficiency Score
    #[serde(default)]
    pub tier_accuracy: HashMap<String, f64>, // L1 ~ L5 Tier Accuracy Breakdown
    #[serde(default)]
    pub l4_l5_frontier_accuracy: f64, // Extreme/Frontier Difficulty Accuracy (L4 + L5)
    pub avg_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub avg_ttft_ms: Option<f64>,
    pub avg_tps: f64,
    pub total_prompt_tokens: u32,
    pub total_completion_tokens: u32,
    pub total_cost_usd: f64,
    pub category_summaries: HashMap<String, CategorySummary>,
    pub case_results: Vec<CaseResult>,
    /// Typed infra/transport error counts (timeout, auth, quota, ...).
    #[serde(default)]
    pub error_breakdown: HashMap<String, usize>,
    /// Per-case typed classification, keyed by test case id (persisted so
    /// downstream tools do not have to re-parse error strings).
    #[serde(default)]
    pub case_error_kinds: HashMap<String, ErrorKind>,
    /// Run provenance (git commit, config hash, dataset size). Older result
    /// files simply omit it (`serde(default)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<RunManifest>,
}

fn default_elo() -> f64 {
    1200.0
}

struct ChannelRule {
    channel: &'static str,
    keywords: &'static [&'static str],
}

static CHANNEL_RULES: &[ChannelRule] = &[
    ChannelRule {
        channel: "硅基流动 (SiliconFlow)",
        keywords: &["silicon"],
    },
    ChannelRule {
        channel: "火山方舟 (Volcengine)",
        keywords: &["volc", "ep-"],
    },
    ChannelRule {
        channel: "OpenRouter",
        keywords: &["openrouter"],
    },
    ChannelRule {
        channel: "阿里云百炼 (DashScope)",
        keywords: &["dashscope", "bailian", "aliyun"],
    },
    ChannelRule {
        channel: "Together AI",
        keywords: &["together"],
    },
    ChannelRule {
        channel: "Groq (LPU)",
        keywords: &["groq"],
    },
    ChannelRule {
        channel: "AWS Bedrock",
        keywords: &["bedrock"],
    },
    ChannelRule {
        channel: "GCP Vertex AI",
        keywords: &["vertex"],
    },
    ChannelRule {
        channel: "Azure AI Foundry",
        keywords: &["azure"],
    },
    ChannelRule {
        channel: "GPUStack 企业算力",
        keywords: &["gpustack", "10.232."],
    },
    ChannelRule {
        channel: "私有集群 (Self-Hosted/vLLM)",
        keywords: &["vllm", "sglang", "local", "ollama"],
    },
    ChannelRule {
        channel: "模拟环境 (Mock Sandbox)",
        keywords: &["mock"],
    },
];

struct CanonicalDisplayRule {
    display_name: &'static str,
    keywords: &'static [&'static str],
    exclusions: &'static [&'static str],
}

static CANONICAL_DISPLAY_RULES: &[CanonicalDisplayRule] = &[
    // Variant-specific rules must come before family rules.
    CanonicalDisplayRule {
        display_name: "DeepSeek-V4-Flash",
        keywords: &["deepseek-v4-flash", "deepseek-v4_flash"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Qwen-3.8-27B",
        keywords: &["qwen3.8-27b", "qwen-3.8-27b", "qwen3.8_27b"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "GLM-5.2-FP8",
        keywords: &["glm-5.2-fp8", "glm-5-2-fp8", "glm5.2-fp8"],
        exclusions: &[],
    },
    // 2026 frontier families.
    CanonicalDisplayRule {
        display_name: "Claude-Opus-5.5",
        keywords: &[
            "claude-opus-5.5",
            "claude-opus-5-5",
            "claude-5.5",
            "opus-5.5",
            "opus-5",
        ],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "GPT-6-Astra",
        keywords: &["gpt-6-astra", "gpt-6-sol", "gpt-6-luna", "gpt-6", "gpt6"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Kimi-K3",
        keywords: &["kimi-k3", "kimi_k3", "kimik3", "kimi-3", "kimi3"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "GPT-5",
        keywords: &["gpt-5"],
        exclusions: &["gpt-6"],
    },
    CanonicalDisplayRule {
        display_name: "Qwen-3.8-Max",
        keywords: &["qwen-3.8-max", "qwen-3.8", "qwen3.8"],
        exclusions: &["qwq"],
    },
    CanonicalDisplayRule {
        display_name: "Gemini-3.8-Flash",
        keywords: &["gemini-3.8-flash", "gemini-3.8", "gemini-3.1"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Llama-4-Maverick",
        keywords: &["llama-4-maverick", "llama-4-scout", "llama-4", "llama4"],
        exclusions: &[],
    },
    // Earlier families.
    CanonicalDisplayRule {
        display_name: "DeepSeek-V4",
        keywords: &["deepseek-v4", "deepseek_v4", "deepseekv4"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "DeepSeek-R1",
        keywords: &[
            "deepseek-r1",
            "deepseek_r1",
            "deepseek-reasoner",
            "r1-distill",
        ],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "DeepSeek-V3",
        keywords: &["deepseek-v3", "deepseek-chat"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Grok-3 / Grok-4",
        keywords: &["grok-3", "grok3", "grok-4", "grok4"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Claude-3.7-Sonnet",
        keywords: &["claude-3-7", "claude-3.7", "claude-37"],
        exclusions: &["opus-5", "5.5"],
    },
    CanonicalDisplayRule {
        display_name: "Claude-3.5-Sonnet",
        keywords: &["claude-3-5", "claude-3.5", "claude-35"],
        exclusions: &["opus-5", "5.5"],
    },
    CanonicalDisplayRule {
        display_name: "OpenAI-o3-mini",
        keywords: &["o3-mini", "o3mini", "openai-o3"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "OpenAI-o1",
        keywords: &["o1-preview", "o1-mini", "openai-o1"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "GPT-4o-mini",
        keywords: &["gpt-4o-mini"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "GPT-4o",
        keywords: &["gpt-4o", "gpt4o"],
        exclusions: &["gpt-6", "gpt6"],
    },
    CanonicalDisplayRule {
        display_name: "QwQ-32B",
        keywords: &["qwq-32b", "qwq_32b", "qwq"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Qwen-2.5-72B",
        keywords: &["qwen2.5-72b", "qwen-2.5-72b", "qwen-2.5"],
        exclusions: &["qwq", "qwen-3", "qwen3"],
    },
    CanonicalDisplayRule {
        display_name: "GLM-5 / GLM-4",
        keywords: &["glm-5.2", "glm5.2", "glm-5", "glm5", "glm-4", "glm4"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Llama-3.3-70B",
        keywords: &["llama-3.3", "llama-3-3", "llama3.3"],
        exclusions: &["llama-4", "llama4"],
    },
    CanonicalDisplayRule {
        display_name: "Gemini-2.0-Pro",
        keywords: &["gemini-2.0-pro", "gemini-2-pro"],
        exclusions: &["gemini-3", "gemini3"],
    },
    CanonicalDisplayRule {
        display_name: "Gemini-2.0-Flash",
        keywords: &["gemini-2.0", "gemini-2"],
        exclusions: &["pro", "gemini-3", "gemini3"],
    },
    CanonicalDisplayRule {
        display_name: "Gemini-1.5-Pro",
        keywords: &["gemini-1.5"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Mock-Pro-v1",
        keywords: &["mock-pro"],
        exclusions: &[],
    },
    CanonicalDisplayRule {
        display_name: "Mock-Fast-v1",
        keywords: &["mock-fast"],
        exclusions: &[],
    },
];

struct TierRule {
    tier: &'static str,
    id_keywords: &'static [&'static str],
    categories: &'static [&'static str],
}

static TIER_RULES: &[TierRule] = &[
    TierRule {
        tier: "L5",
        id_keywords: &["_hard_", "putnam", "swe_hard", "jailbreak"],
        categories: &[],
    },
    TierRule {
        tier: "L4",
        id_keywords: &[
            "agent_", "sec_", "devops_", "swe_", "react_", "tool_", "error_",
        ],
        categories: &["swe", "agent", "devops", "security", "data_analyst"],
    },
    TierRule {
        tier: "L3",
        id_keywords: &["med_", "law_", "legal_", "fin_", "math_"],
        categories: &[
            "medical",
            "legal",
            "finance",
            "science",
            "humanities",
            "math_logic",
        ],
    },
    TierRule {
        tier: "L2",
        id_keywords: &[
            "hum_",
            "sci_",
            "multi_",
            "needle_",
            "code_",
            "hallucination_",
        ],
        categories: &[
            "code_generation",
            "multilingual",
            "instruction",
            "structured_output",
            "long_context",
        ],
    },
];

pub fn resolve_tier(test_case_id: &str, category: &str) -> &'static str {
    let lower_id = test_case_id.to_lowercase();
    TIER_RULES
        .iter()
        .find(|rule| {
            rule.id_keywords.iter().any(|&k| lower_id.contains(k))
                || rule.categories.contains(&category)
        })
        .map(|r| r.tier)
        .unwrap_or("L1")
}

fn alias_matches(model: &str, keyword: &str) -> bool {
    model == keyword
        || model.starts_with(&format!("{keyword}-"))
        || model.starts_with(&format!("{keyword}_"))
        || model.starts_with(&format!("{keyword}."))
        || model.contains(&format!("/{keyword}"))
        || model.contains(&format!("/{keyword}-"))
}

pub fn resolve_canonical_and_channel(
    model_id: &str,
    model_name: &str,
    provider: Option<&str>,
) -> (String, String) {
    let lower_id = model_id.to_lowercase();
    let lower_name = model_name.to_lowercase();
    let lower_prov = provider.unwrap_or("").to_lowercase();
    let combined_str = format!("{} {} {}", lower_id, lower_name, lower_prov);

    // 1. Resolve Channel via declarative rules
    let channel = CHANNEL_RULES
        .iter()
        .find(|r| r.keywords.iter().any(|&k| combined_str.contains(k)))
        .map(|r| r.channel.to_string())
        .unwrap_or_else(|| "官方直连 (Official)".to_string());

    // 2. Resolve Canonical Model via declarative rules
    let canonical = CANONICAL_DISPLAY_RULES
        .iter()
        .find(|r| {
            let matched = r
                .keywords
                .iter()
                .any(|&k| alias_matches(&lower_id, k) || alias_matches(&lower_name, k));
            let excluded = r
                .exclusions
                .iter()
                .any(|&k| alias_matches(&lower_id, k) || alias_matches(&lower_name, k));
            matched && !excluded
        })
        .map(|r| r.display_name.to_string())
        .unwrap_or_else(|| model_name.to_string());

    (canonical, channel)
}

/// 无偏 pass@k 估计：`1 - C(n-c, k) / C(n, k)`。
///
/// `n` 为该题的可用样本数（仅 `error.is_none()` 的样本），`c` 为其中通过的样本数。
/// 实现上把组合数比值展开为连乘积 `prod_{i=0}^{k-1} (n-c-i) / (n-i)`，避免
/// `C(n, k)` 在 n 较大时溢出，数值上也更稳定。
///
/// 当 `k == 0`、`n < k`（样本不足，调用方应跳过该题）或 `c > n` 时返回 `None`。
pub fn pass_at_k(n: usize, c: usize, k: usize) -> Option<f64> {
    if k == 0 || n < k || c > n {
        return None;
    }
    if c == 0 {
        return Some(0.0);
    }
    if c == n {
        return Some(1.0);
    }
    let mut ratio = 1.0_f64;
    for i in 0..k {
        // C(n-c, k) / C(n, k) = Π (n-c-i) / (n-i)
        let numerator = (n - c) as f64 - i as f64;
        if numerator <= 0.0 {
            // n - c < k：任何 k 样本子集里至少有一个 pass
            ratio = 0.0;
            break;
        }
        ratio *= numerator / (n as f64 - i as f64);
    }
    Some((1.0 - ratio).clamp(0.0, 1.0))
}

/// maj@k：取前 `k` 个样本做多数投票。
///
/// 通过票数需 `>= k / 2 + 1`：k 为奇数时即严格多数，k 为偶数时要求超过半数
/// （例如 k=4 需要 3 票，避免 2:2 平票算通过）。
/// 当 `k == 0` 或 `votes.len() < k` 时返回 `None`（样本不足，调用方应跳过该题）。
pub fn maj_at_k(votes: &[bool], k: usize) -> Option<bool> {
    if k == 0 || votes.len() < k {
        return None;
    }
    let passed = votes[..k].iter().filter(|pass| **pass).count();
    // 等价于 `passed >= k / 2 + 1`（clippy::int_plus_one）
    Some(passed > k / 2)
}

impl ModelBenchmarkSummary {
    pub fn compute(model_id: String, model_name: String, case_results: Vec<CaseResult>) -> Self {
        let (canonical_name, channel) = resolve_canonical_and_channel(&model_id, &model_name, None);
        let total_cases = case_results.len();
        if total_cases == 0 {
            return Self {
                model_id,
                model_name,
                provider: None,
                channel: Some(channel),
                canonical_name: Some(canonical_name),
                total_cases: 0,
                passed_cases: 0,
                errored_cases: 0,
                valid_cases: 0,
                valid_accuracy: 0.0,
                coverage: 0.0,
                overall_accuracy: 0.0,
                overall_score: 0.0,
                macro_accuracy: 0.0,
                macro_score: 0.0,
                weighted_composite_index: 0.0,
                elo_rating: 1200.0,
                efficiency_index: 0.0,
                tier_accuracy: HashMap::new(),
                l4_l5_frontier_accuracy: 0.0,
                avg_latency_ms: 0.0,
                p95_latency_ms: 0.0,
                avg_ttft_ms: None,
                avg_tps: 0.0,
                total_prompt_tokens: 0,
                total_completion_tokens: 0,
                total_cost_usd: 0.0,
                category_summaries: HashMap::new(),
                case_results,
                error_breakdown: HashMap::new(),
                case_error_kinds: HashMap::new(),
                manifest: None,
            };
        }

        let passed_cases = case_results.iter().filter(|c| c.passed).count();
        // A case is "errored" (not evaluated) when the model call itself failed
        // with an infra/transport error; such a case must not be counted as a
        // wrong answer. Legacy metrics below keep `total_cases` as denominator
        // for backward compatibility, the valid_* metrics exclude these cases.
        let errored_cases = case_results.iter().filter(|c| c.error.is_some()).count();
        let valid_cases = total_cases.saturating_sub(errored_cases);
        let mut error_breakdown: HashMap<String, usize> = HashMap::new();
        let mut case_error_kinds: HashMap<String, ErrorKind> = HashMap::new();
        for case in &case_results {
            if let Some(kind) = case.error_kind() {
                *error_breakdown
                    .entry(kind.as_str().to_string())
                    .or_insert(0) += 1;
                case_error_kinds.insert(case.test_case_id.clone(), kind);
            }
        }
        let valid_passed_cases = case_results
            .iter()
            .filter(|c| c.passed && c.error.is_none())
            .count();
        let valid_accuracy = if valid_cases > 0 {
            valid_passed_cases as f64 / valid_cases as f64
        } else {
            0.0
        };
        let coverage = valid_cases as f64 / total_cases as f64;
        let overall_accuracy = passed_cases as f64 / total_cases as f64;
        let overall_score = case_results.iter().map(|c| c.score).sum::<f64>() / total_cases as f64;

        let total_prompt_tokens = case_results.iter().map(|c| c.prompt_tokens).sum();
        let total_completion_tokens = case_results.iter().map(|c| c.completion_tokens).sum();
        let total_cost_usd = case_results.iter().map(|c| c.cost_usd).sum();

        let avg_latency_ms = case_results
            .iter()
            .map(|c| c.latency_ms as f64)
            .sum::<f64>()
            / total_cases as f64;

        let mut latencies: Vec<u64> = case_results.iter().map(|c| c.latency_ms).collect();
        latencies.sort_unstable();
        let p95_idx = ((latencies.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
        let p95_latency_ms = latencies.get(p95_idx).cloned().unwrap_or(0) as f64;

        let ttft_values: Vec<u64> = case_results.iter().filter_map(|c| c.ttft_ms).collect();
        let avg_ttft_ms = if !ttft_values.is_empty() {
            Some(ttft_values.iter().sum::<u64>() as f64 / ttft_values.len() as f64)
        } else {
            None
        };

        let tps_values: Vec<f64> = case_results
            .iter()
            .map(|c| c.tps)
            .filter(|&t| t > 0.0)
            .collect();
        let avg_tps = if !tps_values.is_empty() {
            tps_values.iter().sum::<f64>() / tps_values.len() as f64
        } else {
            0.0
        };

        // Category breakdown
        let mut cat_map: HashMap<String, Vec<&CaseResult>> = HashMap::new();
        for case in &case_results {
            cat_map
                .entry(case.category.as_str().to_string())
                .or_default()
                .push(case);
        }

        let mut category_summaries = HashMap::new();
        for (cat_name, list) in cat_map {
            let cat_total = list.len();
            let cat_passed = list.iter().filter(|c| c.passed).count();
            let cat_errored = list.iter().filter(|c| c.error.is_some()).count();
            let cat_valid = cat_total.saturating_sub(cat_errored);
            let cat_valid_passed = list
                .iter()
                .filter(|c| c.passed && c.error.is_none())
                .count();
            let cat_valid_accuracy = if cat_valid > 0 {
                cat_valid_passed as f64 / cat_valid as f64
            } else {
                0.0
            };
            let cat_avg_score = list.iter().map(|c| c.score).sum::<f64>() / cat_total as f64;
            let cat_avg_lat =
                list.iter().map(|c| c.latency_ms as f64).sum::<f64>() / cat_total as f64;
            let cat_tps_list: Vec<f64> = list.iter().map(|c| c.tps).filter(|&t| t > 0.0).collect();
            let cat_avg_tps = if !cat_tps_list.is_empty() {
                cat_tps_list.iter().sum::<f64>() / cat_tps_list.len() as f64
            } else {
                0.0
            };

            category_summaries.insert(
                cat_name,
                CategorySummary {
                    total_cases: cat_total,
                    passed_cases: cat_passed,
                    errored_cases: cat_errored,
                    valid_cases: cat_valid,
                    valid_accuracy: cat_valid_accuracy,
                    accuracy: cat_passed as f64 / cat_total as f64,
                    avg_score: cat_avg_score,
                    avg_latency_ms: cat_avg_lat,
                    avg_tps: cat_avg_tps,
                },
            );
        }

        // Compute Macro-Accuracy and Macro-Score (Equal weight across all categories)
        let num_cats = category_summaries.len();
        let (macro_accuracy, macro_score) = if num_cats > 0 {
            let sum_acc: f64 = category_summaries.values().map(|c| c.accuracy).sum();
            let sum_score: f64 = category_summaries.values().map(|c| c.avg_score).sum();
            (sum_acc / num_cats as f64, sum_score / num_cats as f64)
        } else {
            (overall_accuracy, overall_score)
        };

        // Calibrated Domain Weights for Composite Index
        let domain_weights: HashMap<&str, f64> = [
            ("swe", 0.15),
            ("agent", 0.15),
            ("devops", 0.10),
            ("math_logic", 0.10),
            ("security", 0.10),
            ("data_analyst", 0.08),
            ("medical", 0.06),
            ("legal", 0.06),
            ("finance", 0.06),
            ("science", 0.06),
            ("humanities", 0.04),
            ("safety", 0.04),
        ]
        .iter()
        .cloned()
        .collect();

        let mut weighted_sum = 0.0;
        let mut weight_total = 0.0;
        for (cat_name, summary) in &category_summaries {
            let w = domain_weights
                .get(cat_name.as_str())
                .cloned()
                .unwrap_or(0.05);
            weighted_sum += summary.avg_score * w;
            weight_total += w;
        }

        let weighted_composite_index = if weight_total > 0.0 {
            (weighted_sum / weight_total) * 100.0
        } else {
            overall_score * 100.0
        };

        // Efficiency index: Throughput * Accuracy normalized by log(latency)
        let latency_factor = (avg_latency_ms / 1000.0).max(1.0).ln() + 1.0;
        let efficiency_index = (overall_accuracy * avg_tps / latency_factor).max(0.0);

        // Compute Tier Breakdown (L1 ~ L5)
        let mut tier_map: HashMap<String, (usize, usize)> = HashMap::new();
        let mut l4_l5_passed = 0;
        let mut l4_l5_total = 0;

        for case in &case_results {
            let tier = case
                .difficulty
                .as_deref()
                .unwrap_or_else(|| resolve_tier(&case.test_case_id, case.category.as_str()));

            let entry = tier_map.entry(tier.to_string()).or_insert((0, 0));
            entry.0 += 1;
            if case.passed {
                entry.1 += 1;
            }

            if tier == "L4" || tier == "L5" {
                l4_l5_total += 1;
                if case.passed {
                    l4_l5_passed += 1;
                }
            }
        }

        let mut tier_accuracy = HashMap::new();
        for (tier, (total, passed)) in tier_map {
            if total > 0 {
                tier_accuracy.insert(tier, passed as f64 / total as f64);
            }
        }

        let l4_l5_frontier_accuracy = if l4_l5_total > 0 {
            l4_l5_passed as f64 / l4_l5_total as f64
        } else {
            overall_accuracy
        };

        Self {
            model_id,
            model_name,
            provider: None,
            channel: Some(channel),
            canonical_name: Some(canonical_name),
            total_cases,
            passed_cases,
            errored_cases,
            valid_cases,
            valid_accuracy,
            coverage,
            overall_accuracy,
            overall_score,
            macro_accuracy,
            macro_score,
            weighted_composite_index,
            elo_rating: 1200.0,
            efficiency_index,
            tier_accuracy,
            l4_l5_frontier_accuracy,
            avg_latency_ms,
            p95_latency_ms,
            avg_ttft_ms,
            avg_tps,
            total_prompt_tokens,
            total_completion_tokens,
            total_cost_usd,
            category_summaries,
            case_results,
            error_breakdown,
            case_error_kinds,
            manifest: None,
        }
    }

    /// Compute head-to-head Elo ratings from pairwise win rates, then iterate
    /// the rating updates until they converge. This is still a heuristic (not
    /// human-vote Elo), but it is no longer dependent on pair iteration order.
    pub fn compute_head_to_head_elo(summaries: &mut [ModelBenchmarkSummary]) {
        let n = summaries.len();
        if n < 2 {
            return;
        }

        let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
        for i in 0..n {
            for j in (i + 1)..n {
                let map_b: HashMap<&str, &CaseResult> = summaries[j]
                    .case_results
                    .iter()
                    .map(|c| (c.test_case_id.as_str(), c))
                    .collect();
                let mut total = 0usize;
                let mut wins_a = 0.0f64;
                for case_a in &summaries[i].case_results {
                    if let Some(case_b) = map_b.get(case_a.test_case_id.as_str()) {
                        total += 1;
                        if (case_a.score - case_b.score).abs() < 0.05 {
                            wins_a += 0.5;
                        } else if case_a.score > case_b.score {
                            wins_a += 1.0;
                        }
                    }
                }
                // Very small overlaps are too noisy to rate.
                if total >= 5 {
                    pairs.push((i, j, wins_a / total as f64));
                }
            }
        }
        if pairs.is_empty() {
            return;
        }

        let mut ratings = vec![1200.0f64; n];
        for _ in 0..64 {
            let mut delta = vec![0.0f64; n];
            for &(i, j, score_a) in &pairs {
                let expected_a = 1.0 / (1.0 + 10.0f64.powf((ratings[j] - ratings[i]) / 400.0));
                let change = 24.0 * (score_a - expected_a);
                delta[i] += change;
                delta[j] -= change;
            }
            for i in 0..n {
                ratings[i] += delta[i] / (n - 1) as f64;
            }
        }
        for (summary, rating) in summaries.iter_mut().zip(ratings) {
            summary.elo_rating = (rating * 10.0).round() / 10.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canon(id: &str) -> String {
        resolve_canonical_and_channel(id, id, None).0
    }

    fn mk_case(id: &str, category: Category, passed: bool, error: Option<&str>) -> CaseResult {
        CaseResult {
            test_case_id: id.to_string(),
            test_case_name: None,
            category,
            difficulty: None,
            passed,
            score: if passed { 1.0 } else { 0.0 },
            dimensions: None,
            reason: match (passed, error) {
                (true, _) => "ok".to_string(),
                (false, Some(e)) => format!("infra error: {}", e),
                (false, None) => "wrong answer".to_string(),
            },
            latency_ms: 100,
            ttft_ms: None,
            tps: 10.0,
            prompt_tokens: 10,
            completion_tokens: 5,
            cost_usd: 0.0,
            model_output: String::new(),
            reasoning_content: None,
            tool_calls: None,
            finish_reason: None,
            trajectory_steps: None,
            error: error.map(|e| e.to_string()),
        }
    }

    #[test]
    fn valid_metrics_exclude_infra_errors() {
        // 10 cases: 6 passed, 2 wrong answers, 2 infra errors (not evaluated).
        let cases = vec![
            mk_case("foundation_1", Category::Foundation, true, None),
            mk_case("foundation_2", Category::Foundation, true, None),
            mk_case("foundation_3", Category::Foundation, true, None),
            mk_case("foundation_4", Category::Foundation, true, None),
            mk_case("foundation_5", Category::Foundation, true, None),
            mk_case("foundation_6", Category::Foundation, true, None),
            mk_case("foundation_7", Category::Foundation, false, None),
            mk_case("foundation_8", Category::Foundation, false, None),
            mk_case(
                "swe_1",
                Category::Swe,
                false,
                Some("HTTP 401: quota exhausted"),
            ),
            mk_case("swe_2", Category::Swe, false, Some("HTTP 403: forbidden")),
        ];
        let summary =
            ModelBenchmarkSummary::compute("mock-pro".to_string(), "mock-pro".to_string(), cases);

        assert_eq!(summary.total_cases, 10);
        assert_eq!(summary.passed_cases, 6);
        assert_eq!(summary.errored_cases, 2);
        assert_eq!(summary.valid_cases, 8);
        assert!((summary.valid_accuracy - 0.75).abs() < 1e-9);
        assert!((summary.coverage - 0.8).abs() < 1e-9);
        // Legacy metric keeps its old (infra-error-as-failure) denominator.
        assert!((summary.overall_accuracy - 0.6).abs() < 1e-9);

        // Per-category metrics follow the same definition.
        let foundation = summary.category_summaries.get("foundation").unwrap();
        assert_eq!(foundation.total_cases, 8);
        assert_eq!(foundation.passed_cases, 6);
        assert_eq!(foundation.errored_cases, 0);
        assert_eq!(foundation.valid_cases, 8);
        assert!((foundation.valid_accuracy - 0.75).abs() < 1e-9);

        let swe = summary.category_summaries.get("swe").unwrap();
        assert_eq!(swe.total_cases, 2);
        assert_eq!(swe.errored_cases, 2);
        assert_eq!(swe.valid_cases, 0);
        assert_eq!(swe.valid_accuracy, 0.0);
        assert_eq!(swe.accuracy, 0.0);
    }

    #[test]
    fn empty_case_set_has_zero_valid_metrics() {
        let summary = ModelBenchmarkSummary::compute(
            "mock-fast".to_string(),
            "mock-fast".to_string(),
            vec![],
        );
        assert_eq!(summary.total_cases, 0);
        assert_eq!(summary.errored_cases, 0);
        assert_eq!(summary.valid_cases, 0);
        assert_eq!(summary.valid_accuracy, 0.0);
        assert_eq!(summary.coverage, 0.0);
        assert_eq!(summary.overall_accuracy, 0.0);
    }

    #[test]
    fn legacy_summary_json_deserializes_with_valid_metric_defaults() {
        // Persisted reports from before the valid-accuracy fields existed must
        // still deserialize (serde defaults to 0).
        let old_json = r#"{
            "model_id": "m", "model_name": "m",
            "total_cases": 2, "passed_cases": 1,
            "overall_accuracy": 0.5, "overall_score": 0.5,
            "macro_accuracy": 0.5, "macro_score": 0.5,
            "weighted_composite_index": 50.0,
            "avg_latency_ms": 100.0, "p95_latency_ms": 100.0,
            "avg_ttft_ms": null, "avg_tps": 1.0,
            "total_prompt_tokens": 1, "total_completion_tokens": 1,
            "total_cost_usd": 0.0,
            "category_summaries": {
                "foundation": {
                    "total_cases": 2, "passed_cases": 1, "accuracy": 0.5,
                    "avg_score": 0.5, "avg_latency_ms": 100.0, "avg_tps": 1.0
                }
            },
            "case_results": []
        }"#;
        let summary: ModelBenchmarkSummary = serde_json::from_str(old_json).unwrap();
        assert_eq!(summary.errored_cases, 0);
        assert_eq!(summary.valid_cases, 0);
        assert_eq!(summary.valid_accuracy, 0.0);
        assert_eq!(summary.coverage, 0.0);
        assert!((summary.overall_accuracy - 0.5).abs() < 1e-9);

        let old_cat = summary.category_summaries.get("foundation").unwrap();
        assert_eq!(old_cat.errored_cases, 0);
        assert_eq!(old_cat.valid_cases, 0);
        assert_eq!(old_cat.valid_accuracy, 0.0);
    }

    #[test]
    fn variants_are_not_collapsed_into_flagships() {
        assert_eq!(canon("qwen3.8-27b-fp8"), "Qwen-3.8-27B");
        assert_eq!(canon("qwen-3.8-max-2026"), "Qwen-3.8-Max");
        assert_eq!(canon("deepseek-v4-flash"), "DeepSeek-V4-Flash");
        assert_eq!(canon("deepseek-v4-moe"), "DeepSeek-V4");
        assert_eq!(canon("glm-5.2-fp8"), "GLM-5.2-FP8");
        assert_eq!(canon("gpt-5-2026"), "GPT-5");
        assert_eq!(canon("gpt-4o-mini"), "GPT-4o-mini");
        assert_eq!(canon("claude-opus-5.5-20260922"), "Claude-Opus-5.5");
    }

    #[test]
    fn unknown_models_keep_their_name() {
        assert_eq!(canon("my-private-model"), "my-private-model");
        assert_eq!(canon("spark-model"), "spark-model");
    }

    #[test]
    fn channel_does_not_match_spark_as_volcengine() {
        let (_, channel) = resolve_canonical_and_channel("spark-model", "spark-model", None);
        assert_eq!(channel, "官方直连 (Official)");
    }
    #[test]
    fn classifies_infra_error_kinds() {
        let cases = vec![
            mk_case(
                "a",
                Category::Foundation,
                false,
                Some("Evaluation timed out after 120s"),
            ),
            mk_case(
                "b",
                Category::Foundation,
                false,
                Some("OpenAI API error (401 Unauthorized): bad key"),
            ),
            mk_case(
                "c",
                Category::Foundation,
                false,
                Some("HTTP 403: quota exhausted"),
            ),
            mk_case(
                "d",
                Category::Foundation,
                false,
                Some("Sandbox error: bwrap not found"),
            ),
            mk_case(
                "e",
                Category::Foundation,
                false,
                Some("LLM judge returned non-JSON output"),
            ),
            mk_case(
                "f",
                Category::Foundation,
                false,
                Some("Evaluation cancelled by user"),
            ),
            mk_case("g", Category::Foundation, false, None),
        ];
        let kinds: Vec<_> = cases.iter().map(|c| c.error_kind()).collect();
        assert_eq!(kinds[0], Some(ErrorKind::Timeout));
        assert_eq!(kinds[1], Some(ErrorKind::Auth));
        assert_eq!(kinds[2], Some(ErrorKind::Quota));
        assert_eq!(kinds[3], Some(ErrorKind::Sandbox));
        assert_eq!(kinds[4], Some(ErrorKind::JudgeInvalid));
        assert_eq!(kinds[5], Some(ErrorKind::Cancelled));
        assert_eq!(kinds[6], None);

        let summary = ModelBenchmarkSummary::compute("m".into(), "M".into(), cases);
        assert_eq!(summary.error_breakdown.get("timeout"), Some(&1));
        assert_eq!(summary.error_breakdown.get("auth"), Some(&1));
        assert_eq!(summary.error_breakdown.get("quota"), Some(&1));
        assert_eq!(summary.errored_cases, 6);
    }

    /// 精确组合数（u128 参考实现），用于验证连乘积估算与公式一致。
    fn comb(n: usize, k: usize) -> u128 {
        if k > n {
            return 0;
        }
        let k = k.min(n - k);
        let mut acc: u128 = 1;
        for i in 0..k {
            acc = acc * (n - i) as u128 / (i + 1) as u128;
        }
        acc
    }

    #[test]
    fn pass_at_k_matches_combination_estimate() {
        // 覆盖 c=0、c=n、k=1、k=n、n-c<k 等情形，与 1 - C(n-c,k)/C(n,k) 对照。
        for &(n, c, k) in &[
            (10usize, 3usize, 1usize),
            (10, 3, 5),
            (16, 8, 8),
            (8, 2, 4),
            (7, 7, 2),
            (5, 0, 3),
            (12, 5, 6),
        ] {
            let expected = 1.0 - comb(n - c, k) as f64 / comb(n, k) as f64;
            let got = pass_at_k(n, c, k).expect("n >= k");
            assert!(
                (got - expected).abs() < 1e-12,
                "pass_at_k(n={n}, c={c}, k={k}) = {got}, expected {expected}"
            );
        }
    }

    #[test]
    fn pass_at_k_boundaries_and_skips() {
        // 全失败 / 全通过边界
        assert_eq!(pass_at_k(4, 0, 2), Some(0.0));
        assert_eq!(pass_at_k(4, 4, 2), Some(1.0));
        // k = 1 退化为单样本通过率 c / n
        assert!((pass_at_k(3, 2, 1).unwrap() - 2.0 / 3.0).abs() < 1e-12);
        // 样本不足 / 非法输入 → None（调用方跳过该题并计数）
        assert_eq!(pass_at_k(2, 1, 3), None);
        assert_eq!(pass_at_k(3, 1, 0), None);
        assert_eq!(pass_at_k(2, 3, 1), None);
        // n-c < k 时任意 k 子集必含通过样本
        assert_eq!(pass_at_k(5, 4, 3), Some(1.0));
    }

    #[test]
    fn maj_at_k_majority_logic() {
        // 奇数 k：严格多数
        assert_eq!(maj_at_k(&[true, true, false], 3), Some(true));
        assert_eq!(maj_at_k(&[true, false, false], 3), Some(false));
        assert_eq!(maj_at_k(&[true, true, true, false, false], 5), Some(true));
        // 偶数 k：需要 >= k/2+1 票，2:2 平票不算通过
        assert_eq!(maj_at_k(&[true, true, false, false], 4), Some(false));
        assert_eq!(maj_at_k(&[true, true, true, false], 4), Some(true));
        assert_eq!(maj_at_k(&[true, false], 2), Some(false));
        // 只看前 k 个样本
        assert_eq!(maj_at_k(&[true, true, true, false, false], 2), Some(true));
        // 样本不足
        assert_eq!(maj_at_k(&[true], 3), None);
        assert_eq!(maj_at_k(&[true, false], 0), None);
    }
}
