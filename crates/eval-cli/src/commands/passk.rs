use anyhow::{bail, Context, Result};
use eval_core::metrics::{maj_at_k, pass_at_k, CaseResult, ModelBenchmarkSummary};
use std::collections::BTreeMap;
use std::fs;

/// 去掉 `run --samples` 生成的 `#s<i>` 后缀，得到原始题号。
///
/// 只识别 `<id>#s<数字>` 这一种形状；`abc`、`abc#s`、`abc#sx`、`#s0` 均原样返回，
/// 避免误伤本来就带 `#` 的用例 ID。
pub fn base_id(id: &str) -> &str {
    let Some(pos) = id.rfind("#s") else {
        return id;
    };
    if pos == 0 {
        return id;
    }
    let suffix = &id[pos + 2..];
    if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
        &id[..pos]
    } else {
        id
    }
}

/// 解析样本序号（`<base>#s12` → 12）；没有该后缀时返回 `None`。
fn sample_index(id: &str) -> Option<u64> {
    let pos = id.rfind("#s")?;
    if pos == 0 {
        return None;
    }
    let suffix = &id[pos + 2..];
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}

/// 解析 `--k 1,2,4`：去重、升序；非法值直接报错（不静默忽略）。
fn parse_k_values(raw: &str) -> Result<Vec<usize>> {
    let mut ks = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let k: usize = part.parse().with_context(|| {
            format!("invalid --k value '{part}' (expected positive integers, e.g. --k 1,2,4)")
        })?;
        if k == 0 {
            bail!("--k values must be >= 1, got 0");
        }
        if !ks.contains(&k) {
            ks.push(k);
        }
    }
    if ks.is_empty() {
        bail!("--k must contain at least one positive integer, e.g. --k 1,2,4");
    }
    ks.sort_unstable();
    Ok(ks)
}

/// 一道题（同一个 base id）下的有效样本：`(样本序号, 用例 id, 是否通过)`。
type TaskSamples = Vec<(u64, String, bool)>;

/// 单个 k 的汇总。
#[derive(Debug, Clone)]
struct KReport {
    k: usize,
    tasks_evaluated: usize,
    tasks_skipped: usize,
    pass_at_k: Option<f64>,
    maj_at_k: Option<f64>,
}

/// 单个模型的汇总。
#[derive(Debug, Clone)]
struct ModelReport {
    model_id: String,
    model_name: String,
    tasks: usize,
    valid_samples: usize,
    errored_samples: usize,
    ks: Vec<KReport>,
}

/// 按 base id 分组，只保留 `error.is_none()` 的样本，并按样本序号排序。
fn group_tasks(cases: &[CaseResult]) -> (BTreeMap<String, TaskSamples>, usize) {
    let mut grouped: BTreeMap<String, TaskSamples> = BTreeMap::new();
    let mut errored = 0usize;
    for case in cases {
        if case.error.is_some() {
            errored += 1;
            continue;
        }
        let base = base_id(&case.test_case_id).to_string();
        let index = sample_index(&case.test_case_id).unwrap_or(0);
        grouped
            .entry(base)
            .or_default()
            .push((index, case.test_case_id.clone(), case.passed));
    }
    for samples in grouped.values_mut() {
        samples.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    }
    (grouped, errored)
}

/// 对单个 k 计算逐题 pass@k / maj@k 后再取题目平均。
fn compute_k(tasks: &BTreeMap<String, TaskSamples>, k: usize) -> KReport {
    let mut evaluated = 0usize;
    let mut skipped = 0usize;
    let mut pass_sum = 0.0_f64;
    let mut maj_sum = 0.0_f64;

    for samples in tasks.values() {
        let n = samples.len();
        // n == 0（全部样本都是基础设施错误）也走这里，计入跳过。
        if n < k {
            skipped += 1;
            continue;
        }
        let c = samples.iter().filter(|(_, _, passed)| *passed).count();
        // n >= k 已检查，公式不会返回 None。
        let p = pass_at_k(n, c, k).expect("pass_at_k: n >= k");
        let votes: Vec<bool> = samples.iter().take(k).map(|(_, _, p)| *p).collect();
        let maj = maj_at_k(&votes, k).expect("maj_at_k: votes.len() == k");
        pass_sum += p;
        maj_sum += f64::from(u8::from(maj));
        evaluated += 1;
    }

    let mean = |sum: f64| {
        if evaluated == 0 {
            None
        } else {
            Some(sum / evaluated as f64)
        }
    };
    KReport {
        k,
        tasks_evaluated: evaluated,
        tasks_skipped: skipped,
        pass_at_k: mean(pass_sum),
        maj_at_k: mean(maj_sum),
    }
}

fn model_report(summary: &ModelBenchmarkSummary, ks: &[usize]) -> ModelReport {
    let (tasks, errored_samples) = group_tasks(&summary.case_results);
    let valid_samples = tasks.values().map(Vec::len).sum();
    ModelReport {
        model_id: summary.model_id.clone(),
        model_name: summary.model_name.clone(),
        tasks: tasks.len(),
        valid_samples,
        errored_samples,
        ks: ks.iter().map(|&k| compute_k(&tasks, k)).collect(),
    }
}

fn fmt_pct(value: Option<f64>) -> String {
    match value {
        Some(v) => format!("{:.2}%", v * 100.0),
        None => "n/a".to_string(),
    }
}

fn render_markdown(result_file: &str, ks: &[usize], reports: &[ModelReport]) -> String {
    let mut out = String::new();
    out.push_str("# pass@k / maj@k\n\n");
    out.push_str(&format!("- results: `{result_file}`\n"));
    let k_list = ks
        .iter()
        .map(|k| k.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str(&format!("- k: {k_list}\n"));
    out.push_str(
        "- 口径: 仅统计 `error = null` 的样本（n = 有效样本数）；按 base id（去掉 `#s<i>` 后缀）分组；\
         `n < k` 的题跳过并计数。pass@k 为无偏估计 `1 - C(n-c,k)/C(n,k)`；maj@k 取按 \
         `#s<i>` 排序后的前 k 个样本多数通过（`>= k/2+1`）；两者均对题目取平均。\n\n",
    );

    out.push_str("## Model summary\n\n");
    out.push_str("| model | tasks | valid samples | errored samples |\n");
    out.push_str("|---|---:|---:|---:|\n");
    for report in reports {
        out.push_str(&format!(
            "| {} (`{}`) | {} | {} | {} |\n",
            report.model_name,
            report.model_id,
            report.tasks,
            report.valid_samples,
            report.errored_samples
        ));
    }
    out.push('\n');

    out.push_str("## Metrics\n\n");
    out.push_str("| model | k | tasks evaluated | skipped (n<k) | pass@k | maj@k |\n");
    out.push_str("|---|---:|---:|---:|---:|---:|\n");
    for report in reports {
        for k in &report.ks {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                report.model_name,
                k.k,
                k.tasks_evaluated,
                k.tasks_skipped,
                fmt_pct(k.pass_at_k),
                fmt_pct(k.maj_at_k)
            ));
        }
    }
    out
}

fn to_json(result_file: &str, ks: &[usize], reports: &[ModelReport]) -> serde_json::Value {
    let models = reports
        .iter()
        .map(|report| {
            let metrics = report
                .ks
                .iter()
                .map(|k| {
                    serde_json::json!({
                        "k": k.k,
                        "tasks_evaluated": k.tasks_evaluated,
                        "tasks_skipped": k.tasks_skipped,
                        "pass_at_k": k.pass_at_k,
                        "maj_at_k": k.maj_at_k,
                    })
                })
                .collect::<Vec<_>>();
            serde_json::json!({
                "model_id": report.model_id,
                "model_name": report.model_name,
                "tasks": report.tasks,
                "valid_samples": report.valid_samples,
                "errored_samples": report.errored_samples,
                "metrics": metrics,
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "result_file": result_file,
        "k_values": ks,
        "models": models,
    })
}

/// 读取结果文件：支持 `[ModelBenchmarkSummary]` 数组和单个 summary 对象。
fn load_summaries(result_file: &str) -> Result<Vec<ModelBenchmarkSummary>> {
    let raw = fs::read_to_string(result_file)
        .with_context(|| format!("cannot read results file: {result_file}"))?;
    let value: serde_json::Value = serde_json::from_str(&raw)
        .with_context(|| format!("invalid results JSON: {result_file}"))?;
    let summaries = if value.is_array() {
        serde_json::from_value(value).context("invalid results array")?
    } else {
        vec![serde_json::from_value(value).context("invalid results object")?]
    };
    Ok(summaries)
}

pub fn execute_passk(result_file: String, k_values: String, as_json: bool) -> Result<()> {
    let ks = parse_k_values(&k_values)?;
    let summaries = load_summaries(&result_file)?;
    if summaries.is_empty() {
        bail!("results file contains no model summaries: {result_file}");
    }

    let reports: Vec<ModelReport> = summaries
        .iter()
        .map(|summary| model_report(summary, &ks))
        .collect();

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&to_json(&result_file, &ks, &reports))?
        );
    } else {
        print!("{}", render_markdown(&result_file, &ks, &reports));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eval_core::dataset::Category;

    fn case(id: &str, passed: bool, error: Option<&str>) -> CaseResult {
        CaseResult {
            test_case_id: id.to_string(),
            test_case_name: None,
            category: Category::Foundation,
            difficulty: None,
            passed,
            score: if passed { 1.0 } else { 0.0 },
            dimensions: None,
            reason: if passed { "ok" } else { "wrong" }.to_string(),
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
        }
    }

    fn report(cases: Vec<CaseResult>, ks: &[usize]) -> ModelReport {
        let summary = ModelBenchmarkSummary::compute("m".into(), "M".into(), cases);
        model_report(&summary, ks)
    }

    #[test]
    fn base_id_only_strips_sample_suffix() {
        assert_eq!(base_id("code_1#s12"), "code_1");
        assert_eq!(base_id("code_1#s0"), "code_1");
        assert_eq!(base_id("code_1"), "code_1");
        assert_eq!(base_id("code_1#s"), "code_1#s");
        assert_eq!(base_id("code_1#sx"), "code_1#sx");
        assert_eq!(base_id("#s0"), "#s0");
        assert_eq!(base_id("a#b#s3"), "a#b");
    }

    #[test]
    fn parse_k_values_rejects_invalid_entries() {
        assert_eq!(parse_k_values("1,2,4").unwrap(), vec![1, 2, 4]);
        assert_eq!(parse_k_values(" 4, 2,4,1 ").unwrap(), vec![1, 2, 4]);
        assert!(parse_k_values("1,abc").is_err());
        assert!(parse_k_values("1,0").is_err());
        assert!(parse_k_values(" , ").is_err());
    }

    #[test]
    fn errored_samples_are_ignored_and_short_tasks_skipped() {
        // q1: 3 个样本，其中 s2 是基础设施错误 → n=2, c=1。
        // q2: 2 个样本全部通过。
        // q3: 只有 1 个失败样本 → k=2 时跳过。
        let report = report(
            vec![
                case("q1#s0", true, None),
                case("q1#s1", false, None),
                case("q1#s2", true, Some("HTTP 500")),
                case("q2#s0", true, None),
                case("q2#s1", true, None),
                case("q3#s0", false, None),
            ],
            &[1, 2, 4],
        );

        assert_eq!(report.tasks, 3);
        assert_eq!(report.valid_samples, 5);
        assert_eq!(report.errored_samples, 1);

        let k1 = &report.ks[0];
        assert_eq!((k1.tasks_evaluated, k1.tasks_skipped), (3, 0));
        // q1 pass@1 = 0.5；q2 = 1.0；q3 = 0.0 → 平均 0.5
        assert!((k1.pass_at_k.unwrap() - 0.5).abs() < 1e-12);
        // q1 maj@1 = s0 passed；q2 = 1.0；q3 = 0.0 → 2/3
        assert!((k1.maj_at_k.unwrap() - 2.0 / 3.0).abs() < 1e-12);

        let k2 = &report.ks[1];
        assert_eq!((k2.tasks_evaluated, k2.tasks_skipped), (2, 1));
        // q1: 1 - C(1,2)/C(2,2) = 1.0；q2: 1.0 → 平均 1.0
        assert!((k2.pass_at_k.unwrap() - 1.0).abs() < 1e-12);
        // q1 maj@2 = 1 票 < 2 → false；q2 = true → 平均 0.5
        assert!((k2.maj_at_k.unwrap() - 0.5).abs() < 1e-12);

        let k4 = &report.ks[2];
        assert_eq!((k4.tasks_evaluated, k4.tasks_skipped), (0, 3));
        assert_eq!(k4.pass_at_k, None);
        assert_eq!(k4.maj_at_k, None);
    }

    #[test]
    fn markdown_and_json_agree() {
        let report = report(
            vec![
                case("q1#s0", true, None),
                case("q1#s1", true, None),
                case("q1#s2", false, None),
                case("q1#s3", false, None),
            ],
            &[1, 2, 4],
        );
        let json = to_json("r.json", &[1, 2, 4], std::slice::from_ref(&report));
        let metrics = json["models"][0]["metrics"].as_array().unwrap();
        assert_eq!(metrics.len(), 3);
        assert_eq!(metrics[0]["k"], 1);
        assert_eq!(metrics[2]["k"], 4);

        let md = render_markdown("r.json", &[1, 2, 4], std::slice::from_ref(&report));
        assert!(md.contains("| model | k | tasks evaluated | skipped (n<k) | pass@k | maj@k |"));
        assert!(md.contains("| 4 | 1 | 0 |"));
        // 2 通过 2 失败：maj@4 需要 3 票 → false
        assert!(md.contains("| 0.00% |"));
    }
}
