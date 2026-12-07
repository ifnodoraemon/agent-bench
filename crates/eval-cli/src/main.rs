mod commands;
mod config;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "agent-bench")]
#[command(about = "A high-performance LLM & Agent Benchmark evaluation engine in Rust", long_about = None)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new benchmark configuration file interactively
    Init {
        /// Output configuration file path
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Run benchmark evaluations on specified models
    Run {
        /// Path to configuration file (TOML)
        #[arg(short = 'c', long = "config")]
        config: Option<String>,

        /// Path to dataset files or directories (can specify multiple)
        #[arg(short, long, num_args = 1..)]
        dataset: Option<Vec<String>>,

        /// Filter test cases by category (foundation, agent, safety, etc.)
        #[arg(long)]
        category: Option<String>,

        /// Filter test cases by difficulty (L1, L2, L3, L4, L5, or comma-separated e.g. L4,L5)
        #[arg(short = 'D', long = "difficulty")]
        difficulty: Option<String>,

        /// Filter only extreme/frontier test cases (L4 & L5 Olympiad, PhD, SWE-Hard)
        #[arg(long = "frontier", default_value_t = false)]
        frontier: bool,

        /// Filter test cases by evaluation type (exact_match, regex, json_schema, code_execution, llm_judge, agent_trajectory)
        #[arg(long = "eval-type")]
        eval_type: Option<String>,

        /// Filter test cases by tag
        #[arg(long)]
        tag: Option<String>,

        /// Limit the maximum number of test cases to run
        #[arg(short = 'l', long = "limit")]
        limit: Option<usize>,

        /// Randomly sample a ratio of test cases (0.0 to 1.0)
        #[arg(long = "sample-ratio")]
        sample_ratio: Option<f64>,

        /// Random seed for deterministic test case sampling
        #[arg(long = "seed")]
        seed: Option<u64>,

        /// Resume and only run test cases that failed or errored in a previous results JSON
        #[arg(long = "resume-failed")]
        resume_failed: Option<String>,

        /// Override models to run (comma-separated or multiple flags)
        #[arg(short = 'm', long = "models", num_args = 1..)]
        models: Option<Vec<String>>,

        /// Max concurrency (override config)
        #[arg(short = 'j', long = "concurrency")]
        concurrency: Option<usize>,

        /// Output directory for results (JSON, Markdown, HTML)
        #[arg(short, long)]
        output_dir: Option<String>,

        /// Run built-in mock models when no real model is configured (demo only)
        #[arg(long = "mock", default_value_t = false)]
        mock: bool,

        /// Export one OTel-style JSONL span per case (cost/trace pipeline)
        #[arg(long)]
        trace_out: Option<String>,

        /// Number of independent samples per test case (IDs become `<id>#s0` … `<id>#sN-1`)
        #[arg(long = "samples", default_value_t = 1)]
        samples: usize,
    },

    /// Re-score saved model outputs with current deterministic evaluators (no model calls)
    Rescore {
        /// Existing eval_results_*.json file
        result_file: String,

        /// Dataset file(s) or directory containing the original TestCases
        #[arg(short, long, num_args = 1..)]
        dataset: Option<Vec<String>>,

        /// Output directory for rescored JSON/Markdown/HTML
        #[arg(short, long)]
        output_dir: Option<String>,

        /// Rescore even if the dataset size does not match the run manifest
        #[arg(long)]
        force: bool,
    },

    /// Validate dataset JSON/JSONL format and schema integrity
    Validate {
        /// Paths to dataset files to validate
        #[arg(required = true, num_args = 1..)]
        files: Vec<String>,
    },

    /// Standalone endpoint performance test: latency/TTFT/TPOT/TPS/RPS across concurrency levels
    Perf {
        /// OpenAI-compatible base URL, e.g. https://host/v1
        #[arg(long)]
        base_url: String,

        /// Model id to send
        #[arg(long)]
        model: String,

        /// API key, or env:NAME
        #[arg(long)]
        api_key: String,

        /// Protocol: openai_chat | openai_response | anthropic | gemini
        #[arg(long, default_value = "openai_chat")]
        protocol: String,

        /// Comma-separated concurrency levels
        #[arg(long, default_value = "1,8,32")]
        concurrency: String,

        /// Requests per level
        #[arg(long, default_value_t = 16)]
        requests: usize,

        /// max_tokens per request
        #[arg(long, default_value_t = 128)]
        max_tokens: u32,

        /// Approximate input tokens (synthetic prompt)
        #[arg(long, default_value_t = 128)]
        input_tokens: usize,

        /// Warmup requests before measuring
        #[arg(long, default_value_t = 1)]
        warmup: usize,

        /// Per-request timeout in seconds
        #[arg(long, default_value_t = 300)]
        timeout: u64,

        /// Fixed request rate (req/s); omit for concurrency-limited mode
        #[arg(long)]
        rate: Option<f64>,

        /// Use prompts from a JSONL dataset instead of synthetic text
        #[arg(long)]
        dataset: Option<String>,

        /// Shuffle seed for --dataset
        #[arg(long, default_value_t = 42)]
        seed: u64,

        /// Number of conversation turns (>=2 enables multi-turn context)
        #[arg(long, default_value_t = 1)]
        turns: usize,

        /// Reuse a fixed prefix and vary only a suffix (prefix-cache test)
        #[arg(long, default_value_t = false)]
        cache_test: bool,

        /// Write JSON metrics to this path
        #[arg(long)]
        json_out: Option<String>,
    },

    /// Compute pass@k / maj@k from a results JSON containing repeated samples per test case
    Passk {
        /// Existing eval_results_*.json file
        result_file: String,

        /// Comma-separated k values, e.g. 1,2,4
        #[arg(long = "k", default_value = "1,2,4")]
        k: String,

        /// Output structured JSON instead of Markdown
        #[arg(long)]
        json: bool,
    },

    /// Analyze saved results: valid-only accuracy, coverage, error taxonomy, per-dataset breakdown
    Analyze {
        /// Existing eval_results_*.json file
        result_file: String,

        /// Dataset path(s) used to resolve source_dataset/eval_type (default: datasets)
        #[arg(short, long, num_args = 1..)]
        dataset: Option<Vec<String>>,

        /// Output JSON instead of Markdown
        #[arg(long)]
        json: bool,

        /// Write analysis.md / analysis.json into this directory
        #[arg(short, long)]
        output_dir: Option<String>,
    },

    /// Compare multiple benchmark run result JSONs and compute Elo ratings
    Compare {
        /// Paths to result JSON files to compare
        #[arg(required = true, num_args = 1..)]
        result_files: Vec<String>,

        /// Baseline result file: enables the regression gate
        #[arg(long)]
        baseline: Option<String>,

        /// Fail when accuracy drops by more than this many percentage points
        #[arg(long, default_value_t = 0.0)]
        max_regression_pp: f64,

        /// Emit the regression comparison as JSON
        #[arg(long)]
        json: bool,
    },

    /// Launch the interactive Vue 3 visualization dashboard server
    Dashboard {
        /// Port to bind the dashboard web server (default: 5173)
        #[arg(short = 'p', long = "port", default_value_t = 5173)]
        port: u16,

        /// Bind address. Defaults to loopback only.
        #[arg(long = "host", default_value = "127.0.0.1")]
        host: String,

        /// Access token. If omitted, a random token is generated and printed.
        #[arg(long = "token")]
        token: Option<String>,

        /// Path to a results JSON file or results/ directory to display
        #[arg(short = 'r', long = "results")]
        results: Option<String>,

        /// Path to custom web/dist directory
        #[arg(long = "web-dist")]
        web_dist: Option<String>,

        /// Permit web requests to override base_url/api_key/protocol. Disabled by default.
        #[arg(long = "allow-custom-endpoints", default_value_t = false)]
        allow_custom_endpoints: bool,
    },

    /// One-click model authenticity verification and anti-spoofing fingerprinting
    Verify {
        /// Target model identifier in config or ad-hoc (e.g. mock-pro, deepseek-r1, gpt-4o)
        #[arg(short = 'm', long = "model")]
        model: Option<String>,

        /// Expected authentic model claim to verify against (e.g. DeepSeek-R1, GPT-4o, Claude-3.5-Sonnet)
        #[arg(short = 't', long = "target")]
        target: Option<String>,

        /// Path to configuration file (TOML)
        #[arg(short = 'c', long = "config")]
        config: Option<String>,

        /// Custom API Base URL override
        #[arg(long = "base-url")]
        base_url: Option<String>,

        /// Custom API Key override
        #[arg(long = "api-key")]
        api_key: Option<String>,

        /// Protocol override (openai, anthropic, gemini, mock)
        #[arg(long = "protocol")]
        protocol: Option<String>,

        /// Output verification report as raw JSON (useful for CI/CD gates)
        #[arg(long = "json", default_value_t = false)]
        json: bool,

        /// Run autonomous LLM-driven adversarial audit with dynamic probes and cross-examination
        #[arg(long = "agentic", default_value_t = false)]
        agentic: bool,

        /// Skip the staged system-prompt (wrapper) extraction follow-up probe
        /// (the single-shot sentinel probe still runs; only the 5 extra probes are skipped)
        #[arg(long = "no-deep-wrapper-probe", default_value_t = false)]
        no_deep_wrapper_probe: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Init { output } => {
            commands::init::execute_init(output)?;
        }
        Commands::Run {
            config,
            dataset,
            category,
            difficulty,
            frontier,
            eval_type,
            tag,
            limit,
            sample_ratio,
            seed,
            resume_failed,
            models,
            concurrency,
            output_dir,
            mock,
            trace_out,
            samples,
        } => {
            commands::run::execute_run(
                config,
                dataset.unwrap_or_default(),
                category,
                difficulty,
                frontier,
                eval_type,
                tag,
                limit,
                sample_ratio,
                seed,
                resume_failed,
                models,
                concurrency,
                output_dir,
                mock,
                trace_out,
                samples,
            )
            .await?;
        }
        Commands::Passk {
            result_file,
            k,
            json,
        } => {
            commands::passk::execute_passk(result_file, k, json)?;
        }
        Commands::Rescore {
            result_file,
            dataset,
            output_dir,
            force,
        } => {
            commands::rescore::execute_rescore(
                result_file,
                dataset.unwrap_or_default(),
                output_dir,
                force,
            )
            .await?;
        }
        Commands::Validate { files } => {
            commands::validate::execute_validate(files)?;
        }
        Commands::Perf {
            base_url,
            model,
            api_key,
            protocol,
            concurrency,
            requests,
            max_tokens,
            input_tokens,
            warmup,
            timeout,
            rate,
            dataset,
            seed,
            turns,
            cache_test,
            json_out,
        } => {
            commands::perf::execute_perf(
                base_url,
                model,
                api_key,
                protocol,
                concurrency,
                requests,
                max_tokens,
                input_tokens,
                warmup,
                timeout,
                rate,
                dataset,
                seed,
                turns,
                cache_test,
                json_out,
            )
            .await?;
        }
        Commands::Analyze {
            result_file,
            dataset,
            json,
            output_dir,
        } => {
            let paths = dataset.unwrap_or_else(|| {
                if std::path::Path::new("datasets").is_dir() {
                    vec!["datasets".to_string()]
                } else {
                    Vec::new()
                }
            });
            commands::analyze::execute_analyze(result_file, paths, json, output_dir).await?;
        }
        Commands::Compare {
            result_files,
            baseline,
            max_regression_pp,
            json,
        } => {
            commands::compare::execute_compare(result_files, baseline, max_regression_pp, json)?;
        }
        Commands::Dashboard {
            port,
            host,
            token,
            results,
            web_dist,
            allow_custom_endpoints,
        } => {
            commands::dashboard::execute(
                port,
                host,
                token,
                results,
                web_dist,
                allow_custom_endpoints,
            )
            .await?;
        }
        Commands::Verify {
            model,
            target,
            config,
            base_url,
            api_key,
            protocol,
            json,
            agentic,
            no_deep_wrapper_probe,
        } => {
            commands::verify::execute_verify(
                model,
                target,
                config,
                base_url,
                api_key,
                protocol,
                json,
                agentic,
                no_deep_wrapper_probe,
            )
            .await?;
        }
    }

    Ok(())
}
