use anyhow::{Context, Result};
use eval_core::model::{ApiProtocol, ModelConfig};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::str::FromStr;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchGlobalConfig {
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default = "default_output_dir")]
    pub output_dir: String,
    #[serde(default = "default_true")]
    pub save_json: bool,
    #[serde(default = "default_true")]
    pub save_markdown: bool,
    #[serde(default = "default_true")]
    pub save_html: bool,
    /// Multiplier for per-case timeouts (default 1.0).
    #[serde(default = "default_timeout_scale")]
    pub case_timeout_scale: f64,
    /// Hard ceiling for timeout backoff (default 900s).
    #[serde(default = "default_case_timeout_max_s")]
    pub case_timeout_max_s: u64,
    /// Extra attempts after a timeout; each retry doubles the budget.
    #[serde(default = "default_case_timeout_retries")]
    pub case_timeout_retries: u32,
    /// Truncate per-case outputs embedded in the HTML dashboard (0 = keep all).
    /// The JSON result file always keeps the full text.
    #[serde(default = "default_max_output_chars")]
    pub max_output_chars: usize,
    /// Independent judge calls per llm_judge case (majority vote).
    #[serde(default = "default_judge_repeats")]
    pub judge_repeats: u32,
}

fn default_judge_repeats() -> u32 {
    1
}

fn default_max_output_chars() -> usize {
    2000
}

fn default_case_timeout_max_s() -> u64 {
    900
}
fn default_case_timeout_retries() -> u32 {
    2
}

fn default_timeout_scale() -> f64 {
    1.0
}

fn default_concurrency() -> usize {
    5
}
fn default_output_dir() -> String {
    "./results".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for BenchGlobalConfig {
    fn default() -> Self {
        Self {
            concurrency: 5,
            output_dir: "./results".to_string(),
            save_json: true,
            save_markdown: true,
            save_html: true,
            case_timeout_scale: 1.0,
            case_timeout_max_s: 900,
            case_timeout_retries: 2,
            max_output_chars: 2000,
            judge_repeats: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub protocol: Option<ApiProtocol>, // 显式协议: openai, anthropic, gemini, mock
    pub provider: Option<String>,      // 品牌名称 (可选，用于向前兼容)
    pub model_name: String,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub headers: Option<HashMap<String, String>>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f32>,
    pub reasoning_effort: Option<String>,
    pub extra_body: Option<HashMap<String, serde_json::Value>>,
    pub price_per_input_million: Option<f64>,
    pub price_per_output_million: Option<f64>,
    pub request_timeout_s: Option<u64>,
    pub sse_idle_timeout_s: Option<u64>,
    pub max_tokens_ceiling: Option<u32>,
}

/// Resolve string with optional env: prefix to actual environment variable value
pub fn resolve_env_str(val: &str) -> String {
    load_dotenv_if_exists();
    if let Some(var_name) = val.strip_prefix("env:") {
        std::env::var(var_name).unwrap_or_else(|_| val.to_string())
    } else {
        val.to_string()
    }
}

impl ModelProfile {
    pub fn to_model_config(&self) -> ModelConfig {
        load_dotenv_if_exists();

        let resolved_api_key = self.api_key.as_deref().map(resolve_env_str);
        let resolved_base_url = self.base_url.as_deref().map(resolve_env_str);

        // Determine protocol
        let protocol = if let Some(proto) = self.protocol {
            proto
        } else if let Some(ref prov) = self.provider {
            ApiProtocol::from_str(prov).unwrap_or(ApiProtocol::OpenAiChat)
        } else {
            ApiProtocol::OpenAiChat
        };

        let provider_name = self
            .provider
            .clone()
            .unwrap_or_else(|| protocol.to_string());

        ModelConfig {
            id: self.id.clone(),
            protocol,
            provider: provider_name,
            model_name: self.model_name.clone(),
            base_url: resolved_base_url,
            api_key: resolved_api_key,
            custom_headers: self.headers.clone(),
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            top_p: self.top_p,
            response_format: None,
            reasoning_effort: self.reasoning_effort.clone(),
            extra_body: self.extra_body.clone(),
            price_per_input_million: self.price_per_input_million,
            price_per_output_million: self.price_per_output_million,
            request_timeout_s: self.request_timeout_s,
            sse_idle_timeout_s: self.sse_idle_timeout_s,
            max_tokens_ceiling: self.max_tokens_ceiling,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConfigFile {
    #[serde(default)]
    pub benchmark: BenchGlobalConfig,
    pub judge: Option<ModelProfile>,
    #[serde(default)]
    pub models: Vec<ModelProfile>,
}

impl ConfigFile {
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        load_dotenv_if_exists();
        let content = fs::read_to_string(path.as_ref())
            .with_context(|| format!("Failed to read config file: {}", path.as_ref().display()))?;
        let config: ConfigFile =
            toml::from_str(&content).with_context(|| "Failed to parse TOML configuration")?;
        Ok(config)
    }
}

/// Automatically load environment variables from .env in the current working directory
pub fn load_dotenv_if_exists() {
    let dotenv_paths = [".env", "../.env"];
    for p in dotenv_paths {
        let path = Path::new(p);
        if path.exists() && path.is_file() {
            if let Ok(content) = fs::read_to_string(path) {
                for line in content.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    if let Some((k, v)) = trimmed.split_once('=') {
                        let key = k.trim();
                        let val = v.trim().trim_matches('"').trim_matches('\'');
                        if std::env::var(key).is_err() {
                            std::env::set_var(key, val);
                        }
                    }
                }
            }
            break;
        }
    }
}
