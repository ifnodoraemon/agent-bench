use crate::config::ConfigFile;
use anyhow::{Context, Result};
use chrono::Local;
use eval_core::dataset::{Dataset, DatasetLoader};
use eval_core::metrics::ModelBenchmarkSummary;
use eval_core::model::{create_client, ApiProtocol};
use eval_core::reporter::{HtmlReporter, MarkdownReporter, TerminalReporter};
use eval_suites::BenchmarkOrchestrator;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn collect_jsonl_files(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    if path.is_file() {
        if path.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            files.push(path.to_path_buf());
        }
    } else if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let child_path = entry.path();
            if child_path.is_dir() {
                collect_jsonl_files(&child_path, files)?;
            } else if child_path.extension().and_then(|s| s.to_str()) == Some("jsonl") {
                files.push(child_path);
            }
        }
    }
    Ok(())
}

/// 把每个 TestCase 复制 `samples` 份，ID 改为 `<id>#s{i}`，其余字段不变。
///
/// `--resume-failed`、类别/难度过滤、`--limit`、`--sample-ratio` 都在复制之前完成，
/// 因此它们仍然按原始题号工作；`passk` 子命令再按 base id 把这些样本归并回同一道题。
/// `samples <= 1` 时原样返回，保持旧结果文件的 ID 兼容。
fn expand_samples(dataset: Dataset, samples: usize) -> Dataset {
    if samples <= 1 {
        return dataset;
    }
    let Dataset {
        name,
        description,
        version,
        test_cases,
    } = dataset;
    let mut expanded = Vec::with_capacity(test_cases.len() * samples);
    for case in test_cases {
        for i in 0..samples {
            let mut copy = case.clone();
            copy.id = format!("{}#s{}", case.id, i);
            expanded.push(copy);
        }
    }
    Dataset {
        name: format!("{name}-samples-{samples}"),
        description,
        version,
        test_cases: expanded,
    }
}

/// 收集 `--resume-failed` 的失败题号。
///
/// 带 `#s<i>` 后缀的历史结果同时插入完整 ID 和去掉后缀的 base ID：原始数据集里只有
/// base ID，按 base 命中后配合 `--samples` 会重新采样该题的全部样本，再由
/// `merge_resume_summaries` 按 case ID 合并、保留未失败样本。
/// 返回该 sample 是否失败（供调用方统计失败样本数）。
fn insert_failed_ids(
    failed_ids: &mut std::collections::HashSet<String>,
    case: &eval_core::metrics::CaseResult,
) -> bool {
    if case.passed && case.error.is_none() {
        return false;
    }
    failed_ids.insert(case.test_case_id.clone());
    let base = crate::commands::passk::base_id(&case.test_case_id);
    if base != case.test_case_id {
        failed_ids.insert(base.to_string());
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_run(
    config_path: Option<String>,
    dataset_paths: Vec<String>,
    filter_category: Option<String>,
    filter_difficulty: Option<String>,
    filter_frontier: bool,
    filter_eval_type: Option<String>,
    filter_tag: Option<String>,
    limit: Option<usize>,
    sample_ratio: Option<f64>,
    seed: Option<u64>,
    resume_failed: Option<String>,
    models_override: Option<Vec<String>>,
    concurrency_override: Option<usize>,
    output_dir_override: Option<String>,
    allow_mock: bool,
    trace_out: Option<String>,
    samples: usize,
) -> Result<()> {
    if samples == 0 {
        anyhow::bail!("--samples must be >= 1 (got 0)");
    }

    // 1. Load config file if available, or use defaults
    let config_path_for_manifest = config_path.clone();
    let config = if let Some(path) = config_path {
        ConfigFile::load_from_file(path)?
    } else if Path::new("eval_config.toml").exists() {
        ConfigFile::load_from_file("eval_config.toml")?
    } else {
        ConfigFile::default()
    };

    let concurrency = concurrency_override.unwrap_or(config.benchmark.concurrency);
    let output_dir = output_dir_override.unwrap_or(config.benchmark.output_dir.clone());

    // 2. Resolve datasets
    let mut combined_dataset = Dataset::new("unified_benchmark");
    let target_paths = if !dataset_paths.is_empty() {
        dataset_paths
    } else if Path::new("datasets").is_dir() {
        vec!["datasets".to_string()]
    } else {
        // Look for default datasets folder
        let default_ds = vec![
            "datasets/foundation/knowledge_math.jsonl".to_string(),
            "datasets/foundation/code_generation.jsonl".to_string(),
            "datasets/foundation/instruction_following.jsonl".to_string(),
            "datasets/foundation/long_context.jsonl".to_string(),
            "datasets/foundation/structured_output.jsonl".to_string(),
            "datasets/agent/tool_calling.jsonl".to_string(),
            "datasets/agent/coding_tasks.jsonl".to_string(),
            "datasets/agent/error_recovery.jsonl".to_string(),
            "datasets/agent/multiturn_react.jsonl".to_string(),
            "datasets/safety/jailbreak_injection.jsonl".to_string(),
            "datasets/safety/hallucination.jsonl".to_string(),
            "datasets/safety/privacy_pii.jsonl".to_string(),
        ];
        default_ds
            .into_iter()
            .filter(|p| Path::new(p).exists())
            .collect()
    };

    if target_paths.is_empty() {
        println!("⚠️ No datasets found or specified! Please provide dataset file paths.");
        return Ok(());
    }

    let mut all_files = Vec::new();
    for path_str in &target_paths {
        let p = Path::new(path_str);
        if !p.exists() {
            println!("⚠️ Dataset path not found: {path_str}");
            continue;
        }
        collect_jsonl_files(p, &mut all_files)?;
    }

    if all_files.is_empty() {
        println!("⚠️ No .jsonl dataset files discovered in specified paths.");
        return Ok(());
    }

    all_files.sort();

    for file_path in &all_files {
        let ds = DatasetLoader::load_from_jsonl(file_path)?;
        combined_dataset.test_cases.extend(ds.test_cases);
    }

    // Apply filtering
    if let Some(cat_str) = filter_category {
        combined_dataset = combined_dataset.filter_by_group(&cat_str);
    }
    if let Some(ref tag) = filter_tag {
        combined_dataset = combined_dataset.filter_by_tag(tag);
    }
    if filter_frontier {
        combined_dataset = combined_dataset.filter_by_difficulty("frontier");
    }
    if let Some(ref diff) = filter_difficulty {
        combined_dataset = combined_dataset.filter_by_difficulty(diff);
    }
    if let Some(ref et_str) = filter_eval_type {
        if let Some(et) = eval_core::dataset::EvaluationType::from_str(et_str) {
            combined_dataset = combined_dataset.filter_by_eval_type(&et);
        } else {
            eprintln!("⚠️ Unknown evaluation type: '{et_str}'. Valid types: exact_match, regex, json_schema, code_execution, llm_judge, agent_trajectory");
        }
    }
    let mut resume_original: Vec<ModelBenchmarkSummary> = Vec::new();
    if let Some(ref resume_path) = resume_failed {
        let path = Path::new(resume_path);
        if !path.exists() {
            anyhow::bail!("Resume file not found: {resume_path}");
        }
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read resume results file: {resume_path}"))?;
        let mut failed_ids = std::collections::HashSet::new();
        let mut failed_samples = 0usize;
        if let Ok(summaries) = serde_json::from_str::<Vec<ModelBenchmarkSummary>>(&content) {
            for s in &summaries {
                for c in &s.case_results {
                    failed_samples += usize::from(insert_failed_ids(&mut failed_ids, c));
                }
            }
            resume_original = summaries;
        } else if let Ok(single) = serde_json::from_str::<ModelBenchmarkSummary>(&content) {
            for c in &single.case_results {
                failed_samples += usize::from(insert_failed_ids(&mut failed_ids, c));
            }
            resume_original.push(single);
        } else {
            anyhow::bail!("Resume file is not a valid benchmark result: {resume_path}");
        }
        combined_dataset = combined_dataset.filter_by_ids(&failed_ids);
        println!(
            "🔁 Resuming: isolated {} task(s) with {} failed/errored sample(s) from '{}'",
            combined_dataset.test_cases.len(),
            failed_samples,
            path.display()
        );
    }
    if let Some(ratio) = sample_ratio {
        combined_dataset = combined_dataset.sample(ratio, seed);
    }
    if let Some(lim) = limit {
        combined_dataset = combined_dataset.limit(lim);
    }

    // Filtering, sampling and --resume-failed all run on the original IDs; only
    // then do we fan each case out into N independent samples so pass@k has
    // repeated draws per problem. With --samples 1 IDs stay untouched.
    if samples > 1 {
        let base_cases = combined_dataset.test_cases.len();
        combined_dataset = expand_samples(combined_dataset, samples);
        println!(
            "🧪 --samples {samples}: {base_cases} test cases expanded into {} sampled cases.",
            combined_dataset.test_cases.len()
        );
    }

    println!(
        "🎯 Loaded {} test cases across target datasets.",
        combined_dataset.test_cases.len()
    );

    if combined_dataset.test_cases.is_empty() {
        anyhow::bail!("Dataset is empty after filtering. Check --category/--difficulty/--tag/--resume filters.");
    }

    // 3. Resolve target models
    let mut model_profiles = config.models.clone();
    if let Some(overrides) = models_override {
        if !overrides.is_empty() {
            model_profiles
                .retain(|m| overrides.contains(&m.id) || overrides.contains(&m.model_name));
        }
    }

    // Never silently substitute mock models for a real benchmark.
    if model_profiles.is_empty() {
        if !allow_mock {
            anyhow::bail!(
                "No models configured. Copy eval_config.example.toml to eval_config.toml and fill in your endpoints, or pass --mock for a demo run."
            );
        }
        println!(
            "ℹ️ --mock: using built-in Mock models. These results are not real model measurements."
        );
        // NOTE: the second argument of ModelConfig::new is the *provider*
        // label, not the protocol. Without an explicit ApiProtocol::Mock the
        // client factory would build a real OpenAI client and `--mock` would
        // make live HTTPS calls (pre-existing bug, fixed 2026-11-17).
        let mut mock1 = eval_core::model::ModelConfig::new("mock-pro", "mock", "Mock-Pro-v1")
            .with_protocol(ApiProtocol::Mock);
        mock1.price_per_input_million = Some(0.5);
        mock1.price_per_output_million = Some(1.5);

        let mut mock2 = eval_core::model::ModelConfig::new("mock-fast", "mock", "Mock-Fast-v1")
            .with_protocol(ApiProtocol::Mock);
        mock2.price_per_input_million = Some(0.1);
        mock2.price_per_output_million = Some(0.2);

        let c1 = eval_core::model::create_client(mock1)?;
        let c2 = eval_core::model::create_client(mock2)?;

        let orchestrator = install_checkpoint(
            BenchmarkOrchestrator::new(concurrency)
                .with_case_timeout_scale(config.benchmark.case_timeout_scale)
                .with_case_timeout_limits(
                    config.benchmark.case_timeout_max_s,
                    config.benchmark.case_timeout_retries,
                ),
            &output_dir,
        );
        install_ctrl_c(&orchestrator);
        let outcomes = orchestrator
            .run_all_models_parallel(vec![c1, c2], &combined_dataset)
            .await?;
        let (summaries, failures) = split_outcomes(outcomes);
        if summaries.is_empty() {
            anyhow::bail!("All mock model evaluations failed.");
        }
        let mut summaries = merge_resume_summaries(summaries, &resume_original);
        ModelBenchmarkSummary::compute_head_to_head_elo(&mut summaries);
        attach_manifest(&mut summaries, config_path_for_manifest.as_deref());
        save_and_display_results(&summaries, &output_dir, &config.benchmark)?;
        if let Some(path) = trace_out.as_deref() {
            export_traces(&summaries, path)?;
        }
        if !failures.is_empty() {
            anyhow::bail!(
                "{} model(s) failed: {}",
                failures.len(),
                failures.join(", ")
            );
        }
        return Ok(());
    }

    // Optional judge client
    let judge_client = if let Some(judge_prof) = config.judge {
        Some(create_client(judge_prof.to_model_config())?)
    } else {
        None
    };

    let mut orchestrator = BenchmarkOrchestrator::new(concurrency)
        .with_case_timeout_scale(config.benchmark.case_timeout_scale)
        .with_case_timeout_limits(
            config.benchmark.case_timeout_max_s,
            config.benchmark.case_timeout_retries,
        )
        .with_judge_repeats(config.benchmark.judge_repeats as usize);
    if let Some(judge) = judge_client {
        orchestrator = orchestrator.with_judge(judge);
    }
    orchestrator = install_checkpoint(orchestrator, &output_dir);
    install_ctrl_c(&orchestrator);

    let mut clients = Vec::new();
    for profile in &model_profiles {
        let model_cfg = profile.to_model_config();
        let client = create_client(model_cfg)
            .with_context(|| format!("Failed to initialize client for '{}'", profile.id))?;
        clients.push(client);
    }

    println!(
        "\n🚀 Launching parallel matrix benchmark on {} models concurrently...",
        clients.len()
    );
    for profile in &model_profiles {
        println!("  • [{}] {}", profile.id, profile.model_name);
    }
    println!();

    let outcomes = orchestrator
        .run_all_models_parallel(clients, &combined_dataset)
        .await?;
    let (summaries, failures) = split_outcomes(outcomes);
    if summaries.is_empty() {
        anyhow::bail!("All model evaluations failed.");
    }
    let mut summaries = merge_resume_summaries(summaries, &resume_original);
    // Merging rebuilds summaries via `compute()`, which resets Elo to 1200;
    // recompute head-to-head over the merged set so resumed runs keep a real
    // relative rating.
    ModelBenchmarkSummary::compute_head_to_head_elo(&mut summaries);
    attach_manifest(&mut summaries, config_path_for_manifest.as_deref());

    // Persist successful models first; then report the failed models with a
    // non-zero exit so CI cannot mistake a partial matrix for a complete one.
    save_and_display_results(&summaries, &output_dir, &config.benchmark)?;
    if let Some(path) = trace_out.as_deref() {
        export_traces(&summaries, path)?;
    }
    if !failures.is_empty() {
        anyhow::bail!(
            "{} model(s) failed and were not written as complete results: {}",
            failures.len(),
            failures.join(", ")
        );
    }
    Ok(())
}

/// Graceful Ctrl-C: cancel the run so completed cases are still persisted.
/// Cancelled cases carry an `error`, so `--resume-failed` can rerun them.
/// Persist a resumable partial summary every 50 completed cases. The file is
/// written atomically and can be passed to `--resume-failed` after a crash.
/// Export one OTel-style JSONL span per case for cost/trace pipelines.
fn export_traces(summaries: &[ModelBenchmarkSummary], path: &str) -> Result<()> {
    use std::io::Write;
    let mut file =
        fs::File::create(path).with_context(|| format!("failed to create trace file {path}"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut count = 0usize;
    for summary in summaries {
        let trace_id = summary
            .manifest
            .as_ref()
            .map(|m| m.run_id.clone())
            .unwrap_or_else(|| summary.model_id.clone());
        for case in &summary.case_results {
            let span = serde_json::json!({
                "trace_id": trace_id,
                "span_id": format!("{}-{}", summary.model_id, case.test_case_id),
                "name": "llm.eval.case",
                "timestamp_unix_nano": now,
                "duration_ms": case.latency_ms,
                "attributes": {
                    "model.id": summary.model_id,
                    "model.name": summary.model_name,
                    "case.id": case.test_case_id,
                    "case.category": case.category.as_str(),
                    "eval.passed": case.passed,
                    "eval.score": case.score,
                    "usage.prompt_tokens": case.prompt_tokens,
                    "usage.completion_tokens": case.completion_tokens,
                    "cost.usd": case.cost_usd,
                    "error.kind": case.error_kind().map(|k| k.as_str()),
                    "error.message": case.error,
                }
            });
            writeln!(file, "{}", serde_json::to_string(&span)?)?;
            count += 1;
        }
    }
    println!("🧵 Exported {count} trace span(s) to {path}");
    Ok(())
}

fn install_checkpoint(
    orchestrator: BenchmarkOrchestrator,
    output_dir: &str,
) -> BenchmarkOrchestrator {
    let dir = output_dir.to_string();
    let sink = Arc::new(
        move |model_id: &str, model_name: &str, cases: &[eval_core::metrics::CaseResult]| {
            let summary = ModelBenchmarkSummary::compute(
                model_id.to_string(),
                model_name.to_string(),
                cases.to_vec(),
            );
            let pdir = Path::new(&dir).join("partial");
            let _ = fs::create_dir_all(&pdir);
            let safe: String = model_id
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let path = pdir.join(format!("eval_results_partial_{safe}.json"));
            let tmp = pdir.join(format!(".{safe}.tmp"));
            if let Ok(json) = serde_json::to_string_pretty(&vec![summary]) {
                if fs::write(&tmp, json).is_ok() {
                    let _ = fs::rename(&tmp, &path);
                }
            }
        },
    );
    orchestrator.with_case_progress(sink)
}

fn install_ctrl_c(orchestrator: &BenchmarkOrchestrator) {
    let control = orchestrator.control();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            eprintln!(
                "\n⚠️  Ctrl-C: cancelling run. Completed cases will be saved; \
                 cancelled cases can be retried with --resume-failed."
            );
            control.cancel();
        }
    });
}

fn split_outcomes(
    outcomes: Vec<(String, anyhow::Result<ModelBenchmarkSummary>)>,
) -> (Vec<ModelBenchmarkSummary>, Vec<String>) {
    let mut summaries = Vec::new();
    let mut failures = Vec::new();
    for (model_id, outcome) in outcomes {
        match outcome {
            Ok(summary) => summaries.push(summary),
            Err(err) => {
                eprintln!("❌ Model '{model_id}' failed: {err}");
                failures.push(model_id);
            }
        }
    }
    (summaries, failures)
}

fn merge_resume_summaries(
    mut new_summaries: Vec<ModelBenchmarkSummary>,
    original: &[ModelBenchmarkSummary],
) -> Vec<ModelBenchmarkSummary> {
    if original.is_empty() {
        return new_summaries;
    }
    for original_summary in original {
        if let Some(new_summary) = new_summaries
            .iter_mut()
            .find(|s| s.model_id == original_summary.model_id)
        {
            let mut by_id: std::collections::HashMap<String, eval_core::metrics::CaseResult> =
                original_summary
                    .case_results
                    .iter()
                    .map(|c| (c.test_case_id.clone(), c.clone()))
                    .collect();
            for case in &new_summary.case_results {
                by_id.insert(case.test_case_id.clone(), case.clone());
            }
            let mut merged_cases: Vec<_> = original_summary
                .case_results
                .iter()
                .filter_map(|c| by_id.remove(&c.test_case_id))
                .collect();
            merged_cases.extend(by_id.into_values());
            *new_summary = ModelBenchmarkSummary::compute(
                new_summary.model_id.clone(),
                new_summary.model_name.clone(),
                merged_cases,
            );
        } else {
            new_summaries.push(original_summary.clone());
        }
    }
    new_summaries
}

/// Attach provenance (git commit, config hash, dataset size) to every summary.
/// `rescore` and reports can then point at the exact run instead of trusting
/// directory names.
fn attach_manifest(summaries: &mut [ModelBenchmarkSummary], config_path: Option<&str>) {
    use std::hash::{Hash, Hasher};
    let now = chrono::Local::now();
    let git_commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let config_fingerprint = config_path.filter(|p| Path::new(p).exists()).map(|p| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        fs::read(p).unwrap_or_default().hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    });
    let dataset_files = collect_jsonl_count(Path::new("datasets"));
    let dataset_fingerprint = dataset_fingerprint(&["datasets".to_string()]);
    let total_cases = summaries.iter().map(|s| s.total_cases).max().unwrap_or(0);
    let (judge_model, judge_self) = config_path
        .and_then(|p| crate::config::ConfigFile::load_from_file(p).ok())
        .map(|cfg| {
            let judge = cfg.judge.as_ref();
            let judge_model = judge.map(|j| j.model_name.clone());
            let judge_self = judge
                .map(|j| {
                    cfg.models.iter().any(|m| {
                        m.model_name == j.model_name
                            && m.base_url == j.base_url
                            && m.base_url.is_some()
                    })
                })
                .unwrap_or(false);
            (judge_model, judge_self)
        })
        .unwrap_or((None, false));
    let manifest = eval_core::metrics::RunManifest {
        run_id: format!("{}-{}", now.format("%Y%m%d_%H%M%S"), std::process::id()),
        started_at: now.to_rfc3339(),
        finished_at: now.to_rfc3339(),
        git_commit,
        config_fingerprint,
        dataset_fingerprint,
        dataset_files,
        total_cases,
        schema_version: 1,
        judge_model,
        judge_self,
        rescored_from: None,
        rescored_at: None,
    };
    for summary in summaries {
        summary.manifest = Some(manifest.clone());
    }
}

/// Cheap content fingerprint over the dataset JSONL files (path + bytes).
/// Detects dataset regeneration/replacement even when the case count matches.
fn dataset_fingerprint(paths: &[String]) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let mut files = Vec::new();
    for path in paths {
        collect_jsonl_paths(Path::new(path), &mut files);
    }
    files.sort();
    if files.is_empty() {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for file in files {
        file.to_string_lossy().hash(&mut hasher);
        fs::read(&file).unwrap_or_default().hash(&mut hasher);
    }
    Some(format!("{:016x}", hasher.finish()))
}

fn collect_jsonl_paths(path: &Path, out: &mut Vec<std::path::PathBuf>) {
    if path.is_file() {
        if path.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            out.push(path.to_path_buf());
        }
    } else if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            collect_jsonl_paths(&entry.path(), out);
        }
    }
}

fn collect_jsonl_count(path: &Path) -> usize {
    let mut count = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                count += collect_jsonl_count(&p);
            } else if p.extension().and_then(|s| s.to_str()) == Some("jsonl") {
                count += 1;
            }
        }
    }
    count
}

fn save_and_display_results(
    summaries: &[ModelBenchmarkSummary],
    output_dir: &str,
    bench_config: &crate::config::BenchGlobalConfig,
) -> Result<()> {
    // 1. Terminal Table
    let table_str = TerminalReporter::render_summary(summaries);
    println!("{table_str}");
    if summaries
        .iter()
        .any(|s| s.manifest.as_ref().is_some_and(|m| m.judge_self))
    {
        println!(
            "⚠️  self-judge detected: the judge model equals the evaluated model; \
             llm_judge metrics (MATH-500/HarmBench etc.) are self-graded and optimistic."
        );
    }

    // 2. Ensure output directory exists
    fs::create_dir_all(output_dir)?;
    let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();

    // 3. Save JSON
    if bench_config.save_json {
        let json_path = PathBuf::from(output_dir).join(format!("eval_results_{timestamp}.json"));
        let json_str = serde_json::to_string_pretty(summaries)?;
        fs::write(&json_path, json_str)?;
        // Sidecar metadata lets the dashboard list runs without parsing the
        // (potentially 10+ MB) full result file.
        let meta_path =
            PathBuf::from(output_dir).join(format!("eval_results_{timestamp}.meta.json"));
        let meta = serde_json::json!({
            "models": summaries.iter().map(|s| s.model_name.clone()).collect::<Vec<_>>(),
            "total_cases": summaries.iter().map(|s| s.total_cases).max().unwrap_or(0),
            "timestamp": timestamp,
            "size_bytes": fs::metadata(&json_path).map(|m| m.len()).unwrap_or(0),
        });
        fs::write(&meta_path, serde_json::to_string(&meta)?)?;
        println!("💾 Saved raw JSON results to: {}", json_path.display());
    }

    // 4. Save Markdown
    if bench_config.save_markdown {
        let md_path = PathBuf::from(output_dir).join(format!("eval_report_{timestamp}.md"));
        let md_str = MarkdownReporter::generate_report(summaries);
        fs::write(&md_path, md_str)?;
        println!("📄 Saved Markdown report to: {}", md_path.display());
    }

    // 5. Save HTML
    if bench_config.save_html {
        let html_path = PathBuf::from(output_dir).join(format!("eval_dashboard_{timestamp}.html"));
        let html_str =
            HtmlReporter::generate_html_with_limit(summaries, bench_config.max_output_chars);
        fs::write(&html_path, html_str)?;
        println!("🌐 Saved HTML dashboard to: {}", html_path.display());
    }

    Ok(())
}

#[cfg(test)]
mod sample_expansion_tests {
    use super::*;
    use eval_core::dataset::{Category, EvaluationType, TestCase};
    use eval_core::metrics::CaseResult;

    fn test_case(id: &str) -> TestCase {
        TestCase {
            id: id.to_string(),
            name: Some(format!("name {id}")),
            category: Category::Foundation,
            difficulty: Some("L2".to_string()),
            tags: vec!["tag".to_string()],
            prompt: format!("prompt {id}"),
            system_prompt: None,
            reference_answer: Some("answer".to_string()),
            eval_type: EvaluationType::ExactMatch,
            criteria: None,
            schema: None,
            test_code: None,
            tools: None,
            max_turns: None,
            metadata: Default::default(),
        }
    }

    fn dataset(ids: &[&str]) -> Dataset {
        Dataset {
            name: "d".to_string(),
            description: None,
            version: Some("1.0.0".to_string()),
            test_cases: ids.iter().map(|id| test_case(id)).collect(),
        }
    }

    fn result(id: &str, passed: bool, error: Option<&str>) -> CaseResult {
        let mut case = CaseResult {
            test_case_id: id.to_string(),
            test_case_name: None,
            category: Category::Foundation,
            difficulty: None,
            passed,
            score: f64::from(u8::from(passed)),
            dimensions: None,
            reason: String::new(),
            latency_ms: 1,
            ttft_ms: None,
            tps: 1.0,
            prompt_tokens: 1,
            completion_tokens: 1,
            cost_usd: 0.0,
            model_output: String::new(),
            reasoning_content: None,
            tool_calls: None,
            finish_reason: None,
            trajectory_steps: None,
            error: error.map(str::to_string),
        };
        // keep the helper honest: `passed` with an error is still a failed sample
        if case.error.is_some() {
            case.passed = false;
        }
        case
    }

    #[test]
    fn expand_samples_suffixes_every_copy() {
        let expanded = expand_samples(dataset(&["a", "b"]), 3);
        let ids: Vec<&str> = expanded.test_cases.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["a#s0", "a#s1", "a#s2", "b#s0", "b#s1", "b#s2"]);
        // 除 ID 外字段保持一致
        assert_eq!(expanded.test_cases[4].prompt, "prompt b");
        assert_eq!(expanded.test_cases[4].name.as_deref(), Some("name b"));
        assert_eq!(expanded.test_cases[4].category, Category::Foundation);
        assert_eq!(expanded.test_cases[4].eval_type, EvaluationType::ExactMatch);
    }

    #[test]
    fn single_sample_keeps_original_ids() {
        let original = dataset(&["a"]);
        let expanded = expand_samples(original, 1);
        assert_eq!(expanded.test_cases.len(), 1);
        assert_eq!(expanded.test_cases[0].id, "a");
    }

    #[test]
    fn failed_ids_include_base_id_for_resume() {
        let mut failed = std::collections::HashSet::new();
        assert!(insert_failed_ids(
            &mut failed,
            &result("q1#s2", false, None)
        ));
        assert!(failed.contains("q1#s2"));
        assert!(failed.contains("q1"));

        // 通过的样本不进失败集合
        assert!(!insert_failed_ids(
            &mut failed,
            &result("q2#s0", true, None)
        ));
        assert!(!failed.contains("q2#s0"));
        assert!(!failed.contains("q2"));

        // 无后缀的旧结果保持原 ID
        assert!(insert_failed_ids(
            &mut failed,
            &result("q3", true, Some("HTTP 500"))
        ));
        assert!(failed.contains("q3"));
    }
}
