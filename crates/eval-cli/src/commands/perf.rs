use anyhow::{Context, Result};
use eval_core::model::{create_client, ApiProtocol, ChatMessage, ModelClient, ModelConfig};
use serde_json::json;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// One measured request.
struct Sample {
    ok: bool,
    e2e_ms: f64,
    ttft_ms: Option<f64>,
    output_tokens: u32,
    prompt_tokens: u32,
    error: Option<String>,
}

/// Aggregated metrics for one concurrency level.
struct LevelReport {
    concurrency: usize,
    requests: usize,
    success: usize,
    wall_s: f64,
    latency_p50_ms: f64,
    latency_p90_ms: f64,
    latency_p95_ms: f64,
    latency_p99_ms: f64,
    ttft_p50_ms: f64,
    ttft_p95_ms: f64,
    tpot_ms: f64,
    tps_per_request: f64,
    output_tok_per_s: f64,
    requests_per_s: f64,
    total_output_tokens: u64,
    total_prompt_tokens: u64,
    errors: Vec<String>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p / 100.0) * (sorted.len() as f64 - 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Synthetic prompt of approximately `tokens` tokens (4 chars/token heuristic).
fn make_prompt(tokens: usize) -> String {
    let target = tokens.max(16) * 4;
    let unit =
        "The quick brown fox jumps over the lazy dog while measuring inference performance. ";
    let mut prompt = String::with_capacity(target + 64);
    prompt.push_str("Write a detailed technical paragraph about distributed systems. Continue until the token limit. ");
    while prompt.len() < target {
        prompt.push_str(unit);
    }
    prompt
}

async fn measure_one(client: Arc<dyn ModelClient>, prompt: String, timeout: Duration) -> Sample {
    let started = Instant::now();
    let messages = vec![ChatMessage::user(prompt.as_str())];
    let fut = client.chat_complete(&messages, None);
    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(resp)) => {
            let e2e = started.elapsed().as_secs_f64() * 1000.0;
            Sample {
                ok: true,
                e2e_ms: e2e,
                ttft_ms: resp.ttft.map(|d| d.as_secs_f64() * 1000.0),
                output_tokens: resp.usage.completion_tokens,
                prompt_tokens: resp.usage.prompt_tokens,
                error: None,
            }
        }
        Ok(Err(e)) => Sample {
            ok: false,
            e2e_ms: started.elapsed().as_secs_f64() * 1000.0,
            ttft_ms: None,
            output_tokens: 0,
            prompt_tokens: 0,
            error: Some(e.to_string()),
        },
        Err(_) => Sample {
            ok: false,
            e2e_ms: started.elapsed().as_secs_f64() * 1000.0,
            ttft_ms: None,
            output_tokens: 0,
            prompt_tokens: 0,
            error: Some(format!("timed out after {}s", timeout.as_secs())),
        },
    }
}

async fn run_level(
    client: Arc<dyn ModelClient>,
    level: usize,
    requests: usize,
    prompt_tokens: usize,
    timeout: Duration,
) -> LevelReport {
    let prompt = make_prompt(prompt_tokens);
    let semaphore = Arc::new(Semaphore::new(level));
    let mut set = JoinSet::new();
    let wall_start = Instant::now();
    for _ in 0..requests {
        let client = Arc::clone(&client);
        let sem = Arc::clone(&semaphore);
        let prompt = prompt.clone();
        set.spawn(async move {
            let _permit = sem.acquire().await.ok();
            measure_one(client, prompt, timeout).await
        });
    }
    let mut samples = Vec::with_capacity(requests);
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(s) => samples.push(s),
            Err(e) => samples.push(Sample {
                ok: false,
                e2e_ms: 0.0,
                ttft_ms: None,
                output_tokens: 0,
                prompt_tokens: 0,
                error: Some(format!("task panicked: {e}")),
            }),
        }
    }
    let wall_s = wall_start.elapsed().as_secs_f64().max(0.001);

    let ok: Vec<&Sample> = samples.iter().filter(|s| s.ok).collect();
    let mut latencies: Vec<f64> = ok.iter().map(|s| s.e2e_ms).collect();
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut ttfts: Vec<f64> = ok.iter().filter_map(|s| s.ttft_ms).collect();
    ttfts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let total_out: u64 = ok.iter().map(|s| s.output_tokens as u64).sum();
    let total_in: u64 = ok.iter().map(|s| s.prompt_tokens as u64).sum();
    let tpot = {
        let values: Vec<f64> = ok
            .iter()
            .filter(|s| s.output_tokens > 1)
            .map(|s| {
                let ttft = s.ttft_ms.unwrap_or(0.0);
                (s.e2e_ms - ttft).max(0.0) / (s.output_tokens as f64 - 1.0)
            })
            .collect();
        if values.is_empty() {
            0.0
        } else {
            values.iter().sum::<f64>() / values.len() as f64
        }
    };
    let tps = if ok.is_empty() {
        0.0
    } else {
        ok.iter()
            .map(|s| {
                if s.e2e_ms > 0.0 {
                    s.output_tokens as f64 / (s.e2e_ms / 1000.0)
                } else {
                    0.0
                }
            })
            .sum::<f64>()
            / ok.len() as f64
    };

    LevelReport {
        concurrency: level,
        requests,
        success: ok.len(),
        wall_s,
        latency_p50_ms: percentile(&latencies, 50.0),
        latency_p90_ms: percentile(&latencies, 90.0),
        latency_p95_ms: percentile(&latencies, 95.0),
        latency_p99_ms: percentile(&latencies, 99.0),
        ttft_p50_ms: percentile(&ttfts, 50.0),
        ttft_p95_ms: percentile(&ttfts, 95.0),
        tpot_ms: tpot,
        tps_per_request: tps,
        output_tok_per_s: total_out as f64 / wall_s,
        requests_per_s: ok.len() as f64 / wall_s,
        total_output_tokens: total_out,
        total_prompt_tokens: total_in,
        errors: samples
            .iter()
            .filter(|s| !s.ok)
            .filter_map(|s| s.error.clone())
            .take(3)
            .collect(),
    }
}

fn render_table(reports: &[LevelReport]) -> String {
    let mut out = String::new();
    out.push_str("| 并发 | 请求 | 成功 | 墙钟 | P50 | P90 | P95 | P99 | TTFT P50 | TTFT P95 | TPOT | TPS/请求 | 聚合 tok/s | RPS |\n");
    out.push_str("|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for r in reports {
        out.push_str(&format!(
            "| {} | {} | {} | {:.2}s | {:.0}ms | {:.0}ms | {:.0}ms | {:.0}ms | {:.0}ms | {:.0}ms | {:.1}ms | {:.1} | {:.1} | {:.2} |\n",
            r.concurrency, r.requests, r.success, r.wall_s,
            r.latency_p50_ms, r.latency_p90_ms, r.latency_p95_ms, r.latency_p99_ms,
            r.ttft_p50_ms, r.ttft_p95_ms, r.tpot_ms, r.tps_per_request,
            r.output_tok_per_s, r.requests_per_s
        ));
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_perf(
    base_url: String,
    model: String,
    api_key: String,
    protocol: String,
    concurrency: String,
    requests: usize,
    max_tokens: u32,
    input_tokens: usize,
    warmup: usize,
    timeout_s: u64,
    json_out: Option<String>,
) -> Result<()> {
    let key = if let Some(var) = api_key.strip_prefix("env:") {
        std::env::var(var).with_context(|| format!("environment variable {var} is not set"))?
    } else {
        api_key
    };
    let proto = ApiProtocol::from_str(&protocol).unwrap_or(ApiProtocol::OpenAiChat);

    let mut cfg = ModelConfig::new("perf", "perf", &model);
    cfg.protocol = proto;
    cfg.base_url = Some(base_url.clone());
    cfg.api_key = Some(key);
    cfg.temperature = Some(0.0);
    cfg.max_tokens = Some(max_tokens);
    cfg.request_timeout_s = Some(timeout_s);
    let client = create_client(cfg)?;

    let levels: Vec<usize> = concurrency
        .split(',')
        .filter_map(|s| s.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
        .collect();
    if levels.is_empty() {
        anyhow::bail!("no valid concurrency levels");
    }

    println!("== endpoint performance ==");
    println!("  endpoint : {base_url}");
    println!("  model    : {model}");
    println!(
        "  requests : {requests} / level, max_tokens={max_tokens}, input≈{input_tokens} tokens"
    );
    println!("  warmup   : {warmup}");
    println!();

    for _ in 0..warmup {
        let _ = measure_one(
            Arc::clone(&client),
            make_prompt(input_tokens),
            Duration::from_secs(timeout_s + 10),
        )
        .await;
    }

    let mut reports = Vec::new();
    for level in levels {
        eprint!("running concurrency={level} ... ");
        let started = Instant::now();
        let report = run_level(
            Arc::clone(&client),
            level,
            requests,
            input_tokens,
            Duration::from_secs(timeout_s + 10),
        )
        .await;
        eprintln!(
            "done in {:.1}s ({}/{} ok)",
            started.elapsed().as_secs_f64(),
            report.success,
            report.requests
        );
        reports.push(report);
    }

    let table = render_table(&reports);
    println!("\n{table}");

    let payload = json!({
        "endpoint": base_url,
        "model": model,
        "protocol": protocol,
        "requests_per_level": requests,
        "max_tokens": max_tokens,
        "approx_input_tokens": input_tokens,
        "warmup": warmup,
        "levels": reports.iter().map(|r| json!({
            "concurrency": r.concurrency,
            "requests": r.requests,
            "success": r.success,
            "success_rate": if r.requests == 0 { 0.0 } else { r.success as f64 / r.requests as f64 },
            "wall_s": r.wall_s,
            "latency_ms": {"p50": r.latency_p50_ms, "p90": r.latency_p90_ms, "p95": r.latency_p95_ms, "p99": r.latency_p99_ms},
            "ttft_ms": {"p50": r.ttft_p50_ms, "p95": r.ttft_p95_ms},
            "tpot_ms": r.tpot_ms,
            "tps_per_request": r.tps_per_request,
            "output_tok_per_s": r.output_tok_per_s,
            "requests_per_s": r.requests_per_s,
            "total_output_tokens": r.total_output_tokens,
            "total_prompt_tokens": r.total_prompt_tokens,
            "errors": r.errors,
        })).collect::<Vec<_>>(),
        "note": "TPOT is approximated as (E2E-TTFT)/(output_tokens-1); chunk-level ITL requires SSE timestamping.",
    });
    if let Some(path) = json_out {
        std::fs::write(&path, serde_json::to_string_pretty(&payload)?)
            .with_context(|| format!("failed to write {path}"))?;
        println!("\nwritten: {path}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_handles_edges() {
        assert_eq!(percentile(&[], 95.0), 0.0);
        assert_eq!(percentile(&[10.0], 95.0), 10.0);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0], 50.0), 3.0);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0], 100.0), 4.0);
    }

    #[test]
    fn synthetic_prompt_is_long_enough() {
        let p = make_prompt(128);
        assert!(p.len() >= 128 * 4);
        assert!(p.starts_with("Write a detailed technical paragraph"));
    }
}
