use anyhow::{Context, Result};
use eval_core::dataset::{DatasetLoader, TestCase};
use eval_core::metrics::{CaseResult, ModelBenchmarkSummary};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// Metadata needed to slice a result by dataset / evaluation type.
#[derive(Clone)]
struct CaseMeta {
    source: String,
    eval_type: String,
    category: String,
}

#[derive(Default)]
struct Stats {
    total: usize,
    passed: usize,
    errored: usize,
    score_sum: f64,
    latency_sum: u64,
}

impl Stats {
    fn add(&mut self, case: &CaseResult) {
        self.total += 1;
        if case.passed {
            self.passed += 1;
        }
        if case.error.is_some() {
            self.errored += 1;
        }
        self.score_sum += case.score;
        self.latency_sum += case.latency_ms;
    }

    fn valid(&self) -> usize {
        self.total - self.errored
    }

    fn valid_accuracy(&self) -> f64 {
        if self.valid() == 0 {
            0.0
        } else {
            self.passed as f64 / self.valid() as f64
        }
    }

    fn coverage(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.valid() as f64 / self.total as f64
        }
    }

    fn overall_accuracy(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.passed as f64 / self.total as f64
        }
    }

    fn avg_latency_ms(&self) -> u64 {
        if self.total == 0 {
            0
        } else {
            self.latency_sum / self.total as u64
        }
    }
}

fn collect_jsonl(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    if path.is_file() {
        if path.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            files.push(path.to_path_buf());
        }
    } else if path.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.path());
        for entry in entries {
            collect_jsonl(&entry.path(), files)?;
        }
    }
    Ok(())
}

fn load_case_meta(paths: &[String]) -> Result<HashMap<String, CaseMeta>> {
    let mut files = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.exists() {
            collect_jsonl(path, &mut files)?;
        }
    }
    let mut map = HashMap::new();
    for file in files {
        let ds = DatasetLoader::load_from_jsonl(&file)
            .with_context(|| format!("failed to load dataset {}", file.display()))?;
        for tc in &ds.test_cases {
            map.insert(tc.id.clone(), meta_of(tc));
        }
    }
    Ok(map)
}

fn meta_of(tc: &TestCase) -> CaseMeta {
    let source = tc
        .metadata
        .get("source_dataset")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let category = serde_json::to_value(&tc.category)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    CaseMeta {
        source,
        eval_type: serde_json::to_value(&tc.eval_type)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string()),
        category,
    }
}

fn render_markdown(
    model: &str,
    summary: &ModelBenchmarkSummary,
    meta: &HashMap<String, CaseMeta>,
) -> String {
    let cases = &summary.case_results;
    let mut overall = Stats::default();
    let mut by_source: BTreeMap<String, Stats> = BTreeMap::new();
    let mut by_eval: BTreeMap<String, Stats> = BTreeMap::new();
    let mut by_category: BTreeMap<String, Stats> = BTreeMap::new();
    let mut errors: BTreeMap<&'static str, usize> = BTreeMap::new();

    for case in cases {
        overall.add(case);
        let m = meta.get(&case.test_case_id);
        let source = m
            .map(|x| x.source.clone())
            .unwrap_or_else(|| "unknown".into());
        let eval_type = m
            .map(|x| x.eval_type.clone())
            .unwrap_or_else(|| "unknown".into());
        let category = m.map(|x| x.category.clone()).unwrap_or_else(|| {
            serde_json::to_value(&case.category)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "unknown".into())
        });
        by_source.entry(source).or_default().add(case);
        by_eval.entry(eval_type).or_default().add(case);
        by_category.entry(category).or_default().add(case);
        if case.error.is_some() {
            *errors
                .entry(case.error_kind().map(|k| k.as_str()).unwrap_or("other"))
                .or_default() += 1;
        }
    }

    let pct = |x: f64| format!("{:.1}%", x * 100.0);
    let mut out = String::new();
    out.push_str(&format!("# Result analysis: `{model}`\n\n"));
    out.push_str(&format!(
        "**Valid Acc {:.1}%** · Coverage {:.1}% · Overall {:.1}% · {}/{} passed · {} errored · avg latency {} ms\n\n",
        overall.valid_accuracy() * 100.0,
        overall.coverage() * 100.0,
        overall.overall_accuracy() * 100.0,
        overall.passed,
        overall.total,
        overall.errored,
        overall.avg_latency_ms(),
    ));

    let mut table = |title: &str, map: &BTreeMap<String, Stats>| {
        out.push_str(&format!("## {title}\n\n| group | total | valid | passed | errored | valid acc | coverage | avg ms |\n|---|---:|---:|---:|---:|---:|---:|---:|\n"));
        for (name, s) in map {
            out.push_str(&format!(
                "| {name} | {} | {} | {} | {} | {} | {} | {} |\n",
                s.total,
                s.valid(),
                s.passed,
                s.errored,
                pct(s.valid_accuracy()),
                pct(s.coverage()),
                s.avg_latency_ms()
            ));
        }
        out.push('\n');
    };
    table("By dataset", &by_source);
    table("By eval type", &by_eval);
    table("By category", &by_category);

    out.push_str("## Error taxonomy\n\n");
    if errors.is_empty() {
        out.push_str("No infrastructure errors.\n");
    } else {
        out.push_str("| kind | count |\n|---|---:|\n");
        for (kind, count) in &errors {
            out.push_str(&format!("| {kind} | {count} |\n"));
        }
    }
    out
}

fn to_json(summary: &ModelBenchmarkSummary, meta: &HashMap<String, CaseMeta>) -> serde_json::Value {
    let cases = &summary.case_results;
    let mut overall = Stats::default();
    let mut by_source: BTreeMap<String, Stats> = BTreeMap::new();
    let mut by_eval: BTreeMap<String, Stats> = BTreeMap::new();
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    for case in cases {
        overall.add(case);
        let m = meta.get(&case.test_case_id);
        by_source
            .entry(
                m.map(|x| x.source.clone())
                    .unwrap_or_else(|| "unknown".into()),
            )
            .or_default()
            .add(case);
        by_eval
            .entry(
                m.map(|x| x.eval_type.clone())
                    .unwrap_or_else(|| "unknown".into()),
            )
            .or_default()
            .add(case);
        if case.error.is_some() {
            *errors
                .entry(
                    case.error_kind()
                        .map(|k| k.as_str())
                        .unwrap_or("other")
                        .to_string(),
                )
                .or_default() += 1;
        }
    }
    let dump = |map: &BTreeMap<String, Stats>| {
        map.iter()
            .map(|(k, s)| {
                serde_json::json!({
                    "group": k, "total": s.total, "valid": s.valid(), "passed": s.passed,
                    "errored": s.errored, "valid_accuracy": s.valid_accuracy(),
                    "coverage": s.coverage(), "overall_accuracy": s.overall_accuracy(),
                    "avg_latency_ms": s.avg_latency_ms(),
                })
            })
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "model_id": summary.model_id,
        "model_name": summary.model_name,
        "overall": {
            "total": overall.total, "valid": overall.valid(), "passed": overall.passed,
            "errored": overall.errored, "valid_accuracy": overall.valid_accuracy(),
            "coverage": overall.coverage(), "overall_accuracy": overall.overall_accuracy(),
            "avg_latency_ms": overall.avg_latency_ms(),
        },
        "by_source": dump(&by_source),
        "by_eval_type": dump(&by_eval),
        "error_taxonomy": errors,
    })
}

pub async fn execute_analyze(
    result_file: String,
    dataset_paths: Vec<String>,
    as_json: bool,
    out_dir: Option<String>,
) -> Result<()> {
    let raw = fs::read_to_string(&result_file)
        .with_context(|| format!("cannot read results file: {result_file}"))?;
    let value: serde_json::Value = serde_json::from_str(&raw).context("invalid results JSON")?;
    let summaries: Vec<ModelBenchmarkSummary> = if value.is_array() {
        serde_json::from_value(value).context("invalid results array")?
    } else {
        vec![serde_json::from_value(value).context("invalid results object")?]
    };

    let meta = if dataset_paths.is_empty() {
        HashMap::new()
    } else {
        load_case_meta(&dataset_paths)?
    };

    let mut markdown = String::new();
    let mut json_models = Vec::new();
    for summary in &summaries {
        markdown.push_str(&render_markdown(&summary.model_name, summary, &meta));
        markdown.push_str("\n---\n\n");
        json_models.push(to_json(summary, &meta));
    }

    if as_json {
        println!("{}", serde_json::to_string_pretty(&json_models)?);
    } else {
        print!("{markdown}");
    }

    if let Some(dir) = out_dir {
        fs::create_dir_all(&dir)?;
        fs::write(Path::new(&dir).join("analysis.md"), &markdown)?;
        fs::write(
            Path::new(&dir).join("analysis.json"),
            serde_json::to_string_pretty(&json_models)?,
        )?;
        eprintln!("written: {dir}/analysis.md, {dir}/analysis.json");
    }
    Ok(())
}
