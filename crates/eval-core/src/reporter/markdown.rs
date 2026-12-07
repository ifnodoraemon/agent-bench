use crate::metrics::ModelBenchmarkSummary;
use chrono::Local;

pub struct MarkdownReporter;

impl MarkdownReporter {
    pub fn generate_report(summaries: &[ModelBenchmarkSummary]) -> String {
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut md = String::new();

        md.push_str("# 🏆 LLM & Agent Benchmark Report\n\n");
        md.push_str(&format!("*Generated at: {}*\n\n", now));

        md.push_str("## 1. Overall Leaderboard\n\n");
        md.push_str("| Rank | Model | Elo Rating | Micro Acc | Valid Acc (Coverage) | Macro Acc | L4/L5 Frontier | Composite Index | Avg Latency | P95 Latency | TTFT | TPS | In/Out Tokens |\n");
        md.push_str("| :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n");

        let mut sorted_summaries = summaries.to_vec();
        sorted_summaries.sort_by(|a, b| {
            b.overall_accuracy
                .partial_cmp(&a.overall_accuracy)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    b.elo_rating
                        .partial_cmp(&a.elo_rating)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });

        for (i, s) in sorted_summaries.iter().enumerate() {
            let ttft_str = s
                .avg_ttft_ms
                .map(|t| format!("{:.0}ms", t))
                .unwrap_or_else(|| "-".to_string());

            let rank_emoji = match i {
                0 => "🥇",
                1 => "🥈",
                2 => "🥉",
                _ => "▫️",
            };

            md.push_str(&format!(
                "| {} {} | **{}** | **{:.0}** | {:.1}% ({}/{}) | **{:.1}%** ({:.0}% cov) | **{:.1}%** | **{:.1}%** | **{:.1}** | {:.0}ms | {:.0}ms | {} | {:.1} | {}/{} |\n",
                rank_emoji,
                i + 1,
                s.model_name,
                s.elo_rating,
                s.overall_accuracy * 100.0,
                s.passed_cases,
                s.total_cases,
                s.valid_accuracy * 100.0,
                s.coverage * 100.0,
                s.macro_accuracy * 100.0,
                s.l4_l5_frontier_accuracy * 100.0,
                s.weighted_composite_index,
                s.avg_latency_ms,
                s.p95_latency_ms,
                ttft_str,
                s.avg_tps,
                s.total_prompt_tokens,
                s.total_completion_tokens
            ));
        }

        md.push_str(
            "\n> ⚠️ **Accuracy semantics**: **Micro Acc**/**Macro Acc** keep the legacy denominator (all cases) — cases where the model call itself failed with an infrastructure/API error (HTTP 401/403 quota, 5xx, network) are counted as **failures** there. **Valid Acc** excludes those not-evaluated cases, and its parenthesized **Coverage** is the share of cases that were actually evaluated (`valid/total`). Always read Micro Acc together with coverage: a high errored count makes Micro Acc a fake score.\n\n",
        );

        // Surface how many cases were not evaluated at all, so an infra outage
        // can never be mistaken for a model quality drop.
        let total_errored: usize = summaries.iter().map(|s| s.errored_cases).sum();
        if total_errored > 0 {
            md.push_str(&format!(
                "> 🚨 **{} case(s) were not evaluated** due to infra/API errors: {}.\n\n",
                total_errored,
                summaries
                    .iter()
                    .filter(|s| s.errored_cases > 0)
                    .map(|s| format!(
                        "`{}` ({}/{} cases)",
                        s.model_name, s.errored_cases, s.total_cases
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }

        md.push_str("## 2. Category Performance\n\n");
        md.push_str("| Model | Category | Passed / Total | Errored (not evaluated) | Accuracy | Valid Acc | Coverage | Avg Score | Avg Latency |\n");
        md.push_str("| :--- | :--- | :--- | :---: | :--- | :--- | :--- | :--- | :--- |\n");

        for s in summaries {
            let mut sorted_cats: Vec<_> = s.category_summaries.iter().collect();
            sorted_cats.sort_by_key(|(k, _)| (*k).clone());
            for (cat, stats) in sorted_cats {
                let cat_coverage = if stats.total_cases > 0 {
                    stats.valid_cases as f64 / stats.total_cases as f64
                } else {
                    0.0
                };
                md.push_str(&format!(
                    "| {} | **{}** | {}/{} | {} | {:.1}% | {:.1}% | {:.0}% | {:.2} | {:.0}ms |\n",
                    s.model_name,
                    cat,
                    stats.passed_cases,
                    stats.total_cases,
                    stats.errored_cases,
                    stats.accuracy * 100.0,
                    stats.valid_accuracy * 100.0,
                    cat_coverage * 100.0,
                    stats.avg_score,
                    stats.avg_latency_ms
                ));
            }
        }

        md.push_str("\n## 3. Failed (Wrong Answer) & Errored (Not Evaluated) Cases\n\n");
        md.push_str(
            "> **Failed (wrong answer)** = the model answered, but the answer was wrong (`!passed && error.is_none()`).\n>\n> **Errored (not evaluated)** = the model call itself failed (API quota/HTTP 401/403, 5xx, network, timeout). These are **infrastructure** issues, NOT model failures — they are excluded from Valid Acc and listed separately.\n\n",
        );

        for s in summaries {
            let failed_cases: Vec<_> = s
                .case_results
                .iter()
                .filter(|c| !c.passed && c.error.is_none())
                .collect();
            let errored_cases: Vec<_> = s
                .case_results
                .iter()
                .filter(|c| c.error.is_some())
                .collect();

            if failed_cases.is_empty() && errored_cases.is_empty() {
                md.push_str(&format!(
                    "### Model: `{}` (All test cases passed! 🎉)\n\n",
                    s.model_name
                ));
                continue;
            }

            md.push_str(&format!(
                "### Model: `{}` (Failed/wrong: {} · Errored/not evaluated: {})\n\n",
                s.model_name,
                failed_cases.len(),
                errored_cases.len()
            ));

            md.push_str(&format!(
                "#### ❌ Failed (wrong answer) — {} case(s)\n\n",
                failed_cases.len()
            ));
            if failed_cases.is_empty() {
                md.push_str("_None._\n\n");
            }
            for fc in failed_cases {
                md.push_str(&format!(
                    "- **Case ID:** `{}` (Category: `{}`)\n",
                    fc.test_case_id,
                    fc.category.as_str()
                ));
                md.push_str(&format!("  - **Failure Reason:** {}\n", fc.reason));
                let flat_output = fc.model_output.replace('\n', " ");
                let char_count = flat_output.chars().count();
                let snippet = if char_count > 150 {
                    format!("{}...", flat_output.chars().take(150).collect::<String>())
                } else {
                    flat_output
                };
                md.push_str(&format!("  - **Model Output Snippet:** `{}`\n\n", snippet));
            }

            md.push_str(&format!(
                "#### ⚠️ Errored (not evaluated) — {} case(s)\n\n",
                errored_cases.len()
            ));
            if errored_cases.is_empty() {
                md.push_str("_None._\n\n");
            }
            for ec in errored_cases {
                let err_text = ec.error.as_deref().unwrap_or("unknown error");
                md.push_str(&format!(
                    "- **Case ID:** `{}` (Category: `{}`)\n",
                    ec.test_case_id,
                    ec.category.as_str()
                ));
                md.push_str(&format!(
                    "  - **Error (infra, not a model failure):** `{}`\n\n",
                    err_text.replace('`', "'").replace('\n', " ")
                ));
            }
        }

        md
    }
}
