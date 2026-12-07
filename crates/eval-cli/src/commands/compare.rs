use anyhow::{Context, Result};
use eval_core::metrics::{CaseResult, ModelBenchmarkSummary};
use eval_core::reporter::TerminalReporter;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

/// Normal CDF via Abramowitz & Stegun 7.1.26 (max error ~1.5e-7).
fn norm_cdf(x: f64) -> f64 {
    fn erf(x: f64) -> f64 {
        let sign = if x < 0.0 { -1.0 } else { 1.0 };
        let x = x.abs();
        let t = 1.0 / (1.0 + 0.327_591_1 * x);
        let y = 1.0
            - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736)
                * t
                + 0.254_829_592)
                * t
                * (-x * x).exp();
        sign * y
    }
    0.5 * (1.0 + erf(x / std::f64::consts::SQRT_2))
}

/// Two-sided McNemar test p-value for paired pass/fail outcomes.
fn mcnemar_p(b: u64, c: u64) -> f64 {
    let n = b + c;
    if n == 0 {
        return 1.0;
    }
    if n <= 500 {
        // Exact binomial: p = 2 * P(X <= min(b,c)) for X ~ Bin(n, 0.5).
        let k = b.min(c);
        let mut term = 1.0f64; // C(n,0)/2^n
        let mut sum = term;
        for i in 1..=k {
            term *= (n - i + 1) as f64 / i as f64;
            sum += term;
        }
        (2.0 * sum / 2f64.powi(n as i32)).min(1.0)
    } else {
        // Normal approximation with continuity correction.
        let z = ((b as f64 - c as f64).abs() - 1.0) / (n as f64).sqrt();
        2.0 * (1.0 - norm_cdf(z.max(0.0)))
    }
}

fn bootstrap_ci(passed: &[bool], iters: usize, seed: u64) -> (f64, f64) {
    if passed.is_empty() {
        return (0.0, 0.0);
    }
    let mut rng = StdRng::seed_from_u64(seed);
    let n = passed.len();
    let mut accs: Vec<f64> = Vec::with_capacity(iters);
    for _ in 0..iters {
        let mut hits = 0usize;
        for _ in 0..n {
            let idx = rng.gen_range(0..n);
            if passed[idx] {
                hits += 1;
            }
        }
        accs.push(hits as f64 / n as f64);
    }
    accs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let lo = accs[(0.025 * iters as f64) as usize];
    let hi = accs[((0.975 * iters as f64) as usize).min(iters - 1)];
    (lo, hi)
}

struct Comparison {
    model_id: String,
    model_name: String,
    common: usize,
    baseline_acc: f64,
    current_acc: f64,
    delta_pp: f64,
    p_value: f64,
    ci_low: f64,
    ci_high: f64,
    regressed_cases: u64,
    improved_cases: u64,
    significant: bool,
    regression: bool,
}

fn compare_against(
    current: &ModelBenchmarkSummary,
    baseline: &ModelBenchmarkSummary,
    max_regression_pp: f64,
) -> Option<Comparison> {
    let base_map: HashMap<&str, &CaseResult> = baseline
        .case_results
        .iter()
        .map(|c| (c.test_case_id.as_str(), c))
        .collect();
    let mut common = 0usize;
    let mut base_pass = 0usize;
    let mut cur_pass = 0usize;
    let mut b = 0u64; // baseline pass, current fail
    let mut c = 0u64; // baseline fail, current pass
    let mut passed_flags = Vec::new();
    for case in &current.case_results {
        let Some(base) = base_map.get(case.test_case_id.as_str()) else {
            continue;
        };
        // Skip pairs where either side was not actually evaluated.
        if case.error.is_some() || base.error.is_some() {
            continue;
        }
        common += 1;
        if base.passed {
            base_pass += 1;
        }
        if case.passed {
            cur_pass += 1;
        }
        match (base.passed, case.passed) {
            (true, false) => b += 1,
            (false, true) => c += 1,
            _ => {}
        }
        passed_flags.push(case.passed);
    }
    if common == 0 {
        return None;
    }
    let baseline_acc = base_pass as f64 / common as f64;
    let current_acc = cur_pass as f64 / common as f64;
    let delta_pp = (current_acc - baseline_acc) * 100.0;
    let p_value = mcnemar_p(b, c);
    let (ci_low, ci_high) = bootstrap_ci(&passed_flags, 2000, 42);
    let regression = delta_pp < -max_regression_pp.abs();
    Some(Comparison {
        model_id: current.model_id.clone(),
        model_name: current.model_name.clone(),
        common,
        baseline_acc,
        current_acc,
        delta_pp,
        p_value,
        ci_low,
        ci_high,
        regressed_cases: b,
        improved_cases: c,
        significant: p_value < 0.05,
        regression: regression && p_value < 0.05,
    })
}

fn load_summaries(paths: &[String]) -> Vec<ModelBenchmarkSummary> {
    let mut out = Vec::new();
    for path_str in paths {
        let path = Path::new(path_str);
        let files: Vec<std::path::PathBuf> = if path.is_dir() {
            fs::read_dir(path)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
                        .collect()
                })
                .unwrap_or_default()
        } else if path.exists() {
            vec![path.to_path_buf()]
        } else {
            Vec::new()
        };
        for file in files {
            let Ok(content) = fs::read_to_string(&file) else {
                continue;
            };
            if let Ok(list) = serde_json::from_str::<Vec<ModelBenchmarkSummary>>(&content) {
                out.extend(list);
            } else if let Ok(single) = serde_json::from_str::<ModelBenchmarkSummary>(&content) {
                out.push(single);
            }
        }
    }
    out
}

pub fn execute_compare(
    result_files: Vec<String>,
    baseline: Option<String>,
    max_regression_pp: f64,
    as_json: bool,
) -> Result<()> {
    if result_files.is_empty() {
        println!("⚠️ Please provide at least one result JSON file to compare.");
        return Ok(());
    }

    let mut unique_summaries: Vec<ModelBenchmarkSummary> = {
        let map: BTreeMap<String, ModelBenchmarkSummary> = load_summaries(&result_files)
            .into_iter()
            .map(|s| (s.model_id.clone(), s))
            .collect();
        map.into_values().collect()
    };
    if unique_summaries.is_empty() {
        println!("⚠️ No valid benchmark summaries found.");
        return Ok(());
    }

    // ---- regression gate (P0-2) -------------------------------------------
    if let Some(baseline_path) = baseline {
        let baseline_map: BTreeMap<String, ModelBenchmarkSummary> =
            load_summaries(&[baseline_path])
                .into_iter()
                .map(|s| (s.model_id.clone(), s))
                .collect();
        let comparisons: Vec<Comparison> = unique_summaries
            .iter()
            .filter_map(|s| {
                baseline_map
                    .get(&s.model_id)
                    .and_then(|b| compare_against(s, b, max_regression_pp))
            })
            .collect();

        if comparisons.is_empty() {
            println!("⚠️ No overlapping model/case found between baseline and current runs.");
            return Ok(());
        }

        if as_json {
            let payload: Vec<_> = comparisons
                .iter()
                .map(|c| {
                    json!({
                        "model_id": c.model_id,
                        "model_name": c.model_name,
                        "common_cases": c.common,
                        "baseline_accuracy": c.baseline_acc,
                        "current_accuracy": c.current_acc,
                        "delta_pp": c.delta_pp,
                        "mcnemar_p": c.p_value,
                        "ci95_low": c.ci_low,
                        "ci95_high": c.ci_high,
                        "regressed_cases": c.regressed_cases,
                        "improved_cases": c.improved_cases,
                        "significant": c.significant,
                        "regression": c.regression,
                    })
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&payload)?);
        } else {
            println!("📊 Regression gate (baseline vs current, common cases only)");
            println!(
                "| model | common | baseline | current | Δpp | 95% CI (current) | McNemar p | regressed/improved | verdict |"
            );
            println!("|---|---:|---:|---:|---:|---|---:|---:|---|");
            for c in &comparisons {
                let verdict = if c.regression {
                    "❌ REGRESSION"
                } else if c.significant && c.delta_pp > 0.0 {
                    "✅ IMPROVED"
                } else {
                    "➖ no significant change"
                };
                println!(
                    "| {} | {} | {:.1}% | {:.1}% | {:+.1} | {:.1}–{:.1}% | {:.4} | {}/{} | {} |",
                    c.model_name,
                    c.common,
                    c.baseline_acc * 100.0,
                    c.current_acc * 100.0,
                    c.delta_pp,
                    c.ci_low * 100.0,
                    c.ci_high * 100.0,
                    c.p_value,
                    c.regressed_cases,
                    c.improved_cases,
                    verdict
                );
            }
            println!("\nGate: fail if Δpp < -{max_regression_pp:.1} and McNemar p < 0.05.");
        }

        let regressions: Vec<&Comparison> = comparisons.iter().filter(|c| c.regression).collect();
        if !regressions.is_empty() {
            eprintln!(
                "❌ Regression gate failed for {} model(s): {}",
                regressions.len(),
                regressions
                    .iter()
                    .map(|c| c.model_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            std::process::exit(3);
        }
        return Ok(());
    }

    // ---- original leaderboard mode ----------------------------------------
    ModelBenchmarkSummary::compute_head_to_head_elo(&mut unique_summaries);
    let table = TerminalReporter::render_summary(&unique_summaries);
    println!("{table}");

    if unique_summaries.len() >= 2 {
        println!("⚔️ === PAIRWISE ELO RATINGS (aggregated win-rate, heuristic) ===");
        let mut sorted: Vec<_> = unique_summaries
            .iter()
            .map(|s| (s.model_name.clone(), s.elo_rating))
            .collect();
        sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for (rank, (model, elo)) in sorted.iter().enumerate() {
            println!("{}. {:<25} -> Elo: {:.0}", rank + 1, model, elo);
        }
        println!();
    }

    let html_content = eval_core::reporter::HtmlReporter::generate_html(&unique_summaries);
    let out_dir = Path::new("./results");
    if !out_dir.exists() {
        let _ = fs::create_dir_all(out_dir);
    }
    let index_path = out_dir.join("index.html");
    fs::write(&index_path, html_content).with_context(|| {
        format!(
            "Failed to write HTML dashboard to: {}",
            index_path.display()
        )
    })?;
    println!("🌐 Visual dashboard updated at: {}", index_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eval_core::dataset::Category;

    fn case(id: &str, passed: bool) -> CaseResult {
        CaseResult {
            test_case_id: id.to_string(),
            test_case_name: None,
            category: Category::Foundation,
            difficulty: None,
            passed,
            score: if passed { 1.0 } else { 0.0 },
            dimensions: None,
            reason: String::new(),
            latency_ms: 1,
            ttft_ms: None,
            tps: 0.0,
            prompt_tokens: 0,
            completion_tokens: 0,
            cost_usd: 0.0,
            model_output: String::new(),
            reasoning_content: None,
            tool_calls: None,
            finish_reason: None,
            trajectory_steps: None,
            error: None,
        }
    }

    fn summary(id: &str, cases: Vec<CaseResult>) -> ModelBenchmarkSummary {
        ModelBenchmarkSummary::compute(id.to_string(), id.to_string(), cases)
    }

    #[test]
    fn mcnemar_is_symmetric_and_zero_when_equal() {
        assert_eq!(mcnemar_p(5, 5), 1.0);
        assert!((mcnemar_p(10, 0) - mcnemar_p(0, 10)).abs() < 1e-12);
        assert!(mcnemar_p(10, 0) < 0.01);
    }

    #[test]
    fn bootstrap_ci_contains_point_estimate() {
        let flags = vec![true, true, false, true, false, true];
        let (lo, hi) = bootstrap_ci(&flags, 500, 1);
        let point = 4.0 / 6.0;
        assert!(lo <= point + 1e-9);
        assert!(hi >= point - 1e-9);
    }

    #[test]
    fn detects_significant_regression() {
        let base = summary(
            "m",
            (0..20)
                .map(|i| case(&format!("c{i}"), i < 18))
                .collect::<Vec<_>>(),
        );
        let current = summary(
            "m",
            (0..20)
                .map(|i| case(&format!("c{i}"), i < 8))
                .collect::<Vec<_>>(),
        );
        let cmp = compare_against(&current, &base, 1.0).expect("comparison");
        assert!(cmp.regression);
        assert!(cmp.significant);
    }

    #[test]
    fn no_regression_when_identical() {
        let cases: Vec<CaseResult> = (0..10).map(|i| case(&format!("c{i}"), i < 7)).collect();
        let base = summary("m", cases.clone());
        let current = summary("m", cases);
        let cmp = compare_against(&current, &base, 1.0).expect("comparison");
        assert!(!cmp.regression);
        assert_eq!(cmp.delta_pp, 0.0);
    }
}
