use anyhow::{Context, Result};
use eval_core::dataset::DatasetLoader;
use eval_core::model::{create_client, ApiProtocol, ChatMessage, ModelClient, ModelConfig};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde_json::json;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

struct Target {
    base_url: String,
    model: String,
    api_key: String,
    max_tokens: u32,
    timeout: Duration,
    use_sse: bool,
    /// Number of conversation turns (1 = single-turn).
    turns: usize,
    /// Reuse a fixed prefix and vary only a suffix (cache hit test).
    cache_test: bool,
}

/// One measured request.
struct Sample {
    ok: bool,
    e2e_ms: f64,
    ttft_ms: Option<f64>,
    output_tokens: u32,
    prompt_tokens: u32,
    cached_tokens: u32,
    /// Inter-token latencies (ms) between consecutive streamed deltas.
    itl_ms: Vec<f64>,
    error: Option<String>,
}

struct LevelReport {
    concurrency: usize,
    target_rps: Option<f64>,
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
    itl_p50_ms: f64,
    itl_p95_ms: f64,
    itl_mean_ms: f64,
    tps_per_request: f64,
    output_tok_per_s: f64,
    requests_per_s: f64,
    total_output_tokens: u64,
    total_prompt_tokens: u64,
    cached_prompt_tokens: u64,
    cache_hit_rate: f64,
    cold_ttft_ms: f64,
    warm_ttft_p50_ms: f64,
    latency_ci95_ms: f64,
    ttft_ci95_ms: f64,
    errors: Vec<String>,
}

fn mean_ci95(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
    1.96 * (var / n).sqrt()
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p / 100.0) * (sorted.len() as f64 - 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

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

/// Streaming request with per-chunk timestamps (OpenAI Chat Completions SSE).
async fn measure_sse(target: Arc<Target>, prompt: String) -> Sample {
    let started = Instant::now();
    let mut messages = Vec::new();
    for i in 1..target.turns.max(1) {
        messages.push(
            json!({"role": "user", "content": format!("Context turn {i}: keep this in mind.")}),
        );
        messages.push(json!({"role": "assistant", "content": "Acknowledged."}));
    }
    messages.push(json!({"role": "user", "content": prompt}));
    let body = json!({
        "model": target.model,
        "messages": messages,
        "temperature": 0.0,
        "max_tokens": target.max_tokens,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    let client = match reqwest::Client::builder().timeout(target.timeout).build() {
        Ok(c) => c,
        Err(e) => {
            return Sample {
                ok: false,
                e2e_ms: 0.0,
                ttft_ms: None,
                output_tokens: 0,
                prompt_tokens: 0,
                cached_tokens: 0,
                itl_ms: Vec::new(),
                error: Some(e.to_string()),
            }
        }
    };
    let req = client
        .post(format!(
            "{}/chat/completions",
            target.base_url.trim_end_matches('/')
        ))
        .header("Authorization", format!("Bearer {}", target.api_key))
        .header("Content-Type", "application/json")
        .header("User-Agent", "agent-bench-perf/0.1")
        .json(&body);
    let resp = match tokio::time::timeout(target.timeout, req.send()).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return failed(started, e.to_string()),
        Err(_) => return failed(started, "request timeout".to_string()),
    };
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return failed(
            started,
            format!("HTTP {status}: {}", &text[..text.len().min(200)]),
        );
    }

    let mut stream = resp.bytes_stream().eventsource();
    let mut first_at: Option<Instant> = None;
    let mut last_at: Option<Instant> = None;
    let mut itl = Vec::new();
    let mut output_tokens = 0u32;
    let mut prompt_tokens = 0u32;
    let mut cached_tokens = 0u32;
    let mut seen_usage = false;

    loop {
        let next = tokio::time::timeout(target.timeout, stream.next()).await;
        let event = match next {
            Ok(Some(Ok(ev))) => ev,
            Ok(Some(Err(e))) => return failed(started, format!("SSE error: {e}")),
            Ok(None) => break,
            Err(_) => {
                if first_at.is_some() {
                    break;
                }
                return failed(started, "SSE timeout before first token".to_string());
            }
        };
        let data = event.data.trim();
        if data.is_empty() || data == "[DONE]" {
            if data == "[DONE]" {
                break;
            }
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
            continue;
        };
        if let Some(usage) = value.get("usage") {
            if let Some(n) = usage.get("completion_tokens").and_then(|v| v.as_u64()) {
                output_tokens = n as u32;
                seen_usage = true;
            }
            if let Some(n) = usage.get("prompt_tokens").and_then(|v| v.as_u64()) {
                prompt_tokens = n as u32;
            }
            for key in ["prompt_tokens_details", "input_tokens_details"] {
                if let Some(n) = usage
                    .get(key)
                    .and_then(|d| d.get("cached_tokens"))
                    .and_then(|v| v.as_u64())
                {
                    cached_tokens = n as u32;
                }
            }
        }
        let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
            continue;
        };
        let delta = choice.get("delta");
        let content = delta
            .and_then(|d| d.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or("");
        let reasoning = delta
            .and_then(|d| d.get("reasoning_content"))
            .and_then(|c| c.as_str())
            .unwrap_or("");
        if content.is_empty() && reasoning.is_empty() {
            continue;
        }
        let now = Instant::now();
        match first_at {
            None => first_at = Some(now),
            Some(_) => {
                if let Some(prev) = last_at {
                    itl.push((now - prev).as_secs_f64() * 1000.0);
                }
            }
        }
        last_at = Some(now);
    }

    let e2e_ms = started.elapsed().as_secs_f64() * 1000.0;
    if !seen_usage && output_tokens == 0 {
        // Fall back to chunk count as a lower bound when the server omits usage.
        output_tokens = itl.len() as u32 + 1;
    }
    Sample {
        ok: true,
        e2e_ms,
        ttft_ms: first_at.map(|t| (t - started).as_secs_f64() * 1000.0),
        output_tokens,
        prompt_tokens,
        cached_tokens,
        itl_ms: itl,
        error: None,
    }
}

fn failed(started: Instant, error: String) -> Sample {
    Sample {
        ok: false,
        e2e_ms: started.elapsed().as_secs_f64() * 1000.0,
        ttft_ms: None,
        output_tokens: 0,
        prompt_tokens: 0,
        cached_tokens: 0,
        itl_ms: Vec::new(),
        error: Some(error),
    }
}

async fn measure_client(client: Arc<dyn ModelClient>, prompt: String, timeout: Duration) -> Sample {
    let started = Instant::now();
    let messages = vec![ChatMessage::user(prompt.as_str())];
    let fut = client.chat_complete(&messages, None);
    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(resp)) => Sample {
            ok: true,
            e2e_ms: started.elapsed().as_secs_f64() * 1000.0,
            ttft_ms: resp.ttft.map(|d| d.as_secs_f64() * 1000.0),
            output_tokens: resp.usage.completion_tokens,
            prompt_tokens: resp.usage.prompt_tokens,
            cached_tokens: 0,
            itl_ms: Vec::new(),
            error: None,
        },
        Ok(Err(e)) => failed(started, e.to_string()),
        Err(_) => failed(started, format!("timed out after {}s", timeout.as_secs())),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_level(
    client: Arc<dyn ModelClient>,
    target: Arc<Target>,
    level: usize,
    requests: usize,
    prompts: Arc<Vec<String>>,
    rate: Option<f64>,
) -> LevelReport {
    let semaphore = Arc::new(Semaphore::new(level));
    let mut set = JoinSet::new();
    let wall_start = Instant::now();
    for i in 0..requests {
        if let Some(rps) = rate {
            let target_at = wall_start + Duration::from_secs_f64(i as f64 / rps);
            let now = Instant::now();
            if target_at > now {
                tokio::time::sleep(target_at - now).await;
            }
        }
        let client = Arc::clone(&client);
        let target = Arc::clone(&target);
        let sem = Arc::clone(&semaphore);
        let base_prompt = prompts[i % prompts.len().max(1)].clone();
        let prompt = if target.cache_test {
            // Same prefix, different suffix -> exercises prefix cache.
            format!("{base_prompt}\n\nUnique request id: {i}")
        } else {
            base_prompt
        };
        set.spawn(async move {
            let _permit = sem.acquire().await.ok();
            if target.use_sse {
                measure_sse(target, prompt).await
            } else {
                measure_client(client, prompt, target.timeout).await
            }
        });
    }
    let mut samples = Vec::with_capacity(requests);
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(s) => samples.push(s),
            Err(e) => samples.push(failed(Instant::now(), format!("task panicked: {e}"))),
        }
    }
    let wall_s = wall_start.elapsed().as_secs_f64().max(0.001);

    let ok: Vec<&Sample> = samples.iter().filter(|s| s.ok).collect();
    let mut latencies: Vec<f64> = ok.iter().map(|s| s.e2e_ms).collect();
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut ttfts: Vec<f64> = ok.iter().filter_map(|s| s.ttft_ms).collect();
    ttfts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut itls: Vec<f64> = ok.iter().flat_map(|s| s.itl_ms.clone()).collect();
    itls.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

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

    let total_cached: u64 = ok.iter().map(|s| s.cached_tokens as u64).sum();
    let cache_hit_rate = if total_in == 0 {
        0.0
    } else {
        total_cached as f64 / total_in as f64
    };
    let ttft_values: Vec<f64> = ok.iter().filter_map(|s| s.ttft_ms).collect();
    let (cold_ttft, warm_ttft) = if ttft_values.len() >= 2 {
        let mut rest = ttft_values[1..].to_vec();
        rest.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        (ttft_values[0], percentile(&rest, 50.0))
    } else {
        (ttft_values.first().copied().unwrap_or(0.0), 0.0)
    };
    let lat_values: Vec<f64> = ok.iter().map(|s| s.e2e_ms).collect();

    LevelReport {
        concurrency: level,
        target_rps: rate,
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
        itl_p50_ms: percentile(&itls, 50.0),
        itl_p95_ms: percentile(&itls, 95.0),
        itl_mean_ms: if itls.is_empty() {
            0.0
        } else {
            itls.iter().sum::<f64>() / itls.len() as f64
        },
        tps_per_request: tps,
        output_tok_per_s: total_out as f64 / wall_s,
        requests_per_s: ok.len() as f64 / wall_s,
        total_output_tokens: total_out,
        total_prompt_tokens: total_in,
        cached_prompt_tokens: total_cached,
        cache_hit_rate,
        cold_ttft_ms: cold_ttft,
        warm_ttft_p50_ms: warm_ttft,
        latency_ci95_ms: mean_ci95(&lat_values),
        ttft_ci95_ms: mean_ci95(&ttft_values),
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
    out.push_str("| 并发 | 目标RPS | 请求 | 成功 | 墙钟 | P50 | P95 | P99 | TTFT P50 | TTFT P95 | TPOT | ITL P50 | ITL P95 | TPS/请求 | 聚合 tok/s | RPS | 缓存命中 | 冷 TTFT | 热 TTFT |\n");
    out.push_str(
        "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for r in reports {
        let rps_label = r
            .target_rps
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "-".to_string());
        let cache = format!("{:.1}%", r.cache_hit_rate * 100.0);
        let cold = format!("{:.0}ms", r.cold_ttft_ms);
        let warm = format!("{:.0}ms", r.warm_ttft_p50_ms);
        out.push_str(&format!(
            "| {} | {} | {} | {} | {:.2}s | {:.0}ms | {:.0}ms | {:.0}ms | {:.0}ms | {:.0}ms | {:.1}ms | {:.1}ms | {:.1}ms | {:.1} | {:.1} | {:.2} | {} | {} | {} |\n",
            r.concurrency, rps_label,
            r.requests, r.success, r.wall_s,
            r.latency_p50_ms, r.latency_p95_ms, r.latency_p99_ms,
            r.ttft_p50_ms, r.ttft_p95_ms, r.tpot_ms,
            r.itl_p50_ms, r.itl_p95_ms,
            r.tps_per_request, r.output_tok_per_s, r.requests_per_s,
            cache, cold, warm
        ));
    }
    out
}

fn load_dataset_prompts(path: &str, limit: usize, seed: u64) -> Result<Vec<String>> {
    use rand::seq::SliceRandom;
    use rand::SeedableRng;
    let ds = DatasetLoader::load_from_jsonl(Path::new(path))
        .with_context(|| format!("failed to load dataset {path}"))?;
    let mut prompts: Vec<String> = ds.test_cases.into_iter().map(|c| c.prompt).collect();
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    prompts.shuffle(&mut rng);
    prompts.truncate(limit.max(1));
    if prompts.is_empty() {
        anyhow::bail!("dataset has no prompts: {path}");
    }
    Ok(prompts)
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
    rate: Option<f64>,
    dataset: Option<String>,
    seed: u64,
    turns: usize,
    cache_test: bool,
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
    cfg.api_key = Some(key.clone());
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

    let prompts: Vec<String> = match &dataset {
        Some(path) => load_dataset_prompts(path, requests.max(levels.len()), seed)?,
        None => vec![make_prompt(input_tokens)],
    };
    let prompts = Arc::new(prompts);

    let target = Arc::new(Target {
        base_url: base_url.clone(),
        model: model.clone(),
        api_key: key,
        max_tokens,
        timeout: Duration::from_secs(timeout_s),
        use_sse: proto == ApiProtocol::OpenAiChat,
        turns: turns.max(1),
        cache_test,
    });

    println!("== endpoint performance ==");
    println!("  endpoint : {base_url}");
    println!("  model    : {model}");
    println!(
        "  requests : {requests} / level, max_tokens={max_tokens}, input≈{input_tokens} tokens{}",
        dataset
            .as_ref()
            .map(|p| format!(", dataset={p}"))
            .unwrap_or_default()
    );
    println!(
        "  rate     : {}",
        rate.map(|r| format!("{r} req/s (fixed)"))
            .unwrap_or_else(|| "unbounded (concurrency-limited)".to_string())
    );
    println!(
        "  warmup   : {warmup}, turns: {}, cache_test: {}",
        turns.max(1),
        cache_test
    );

    for i in 0..warmup {
        let prompt = prompts[i % prompts.len()].clone();
        let _ = if target.use_sse {
            measure_sse(Arc::clone(&target), prompt).await
        } else {
            measure_client(Arc::clone(&client), prompt, target.timeout).await
        };
    }

    let mut reports = Vec::new();
    for level in levels {
        eprint!("running concurrency={level} ... ");
        let started = Instant::now();
        let report = run_level(
            Arc::clone(&client),
            Arc::clone(&target),
            level,
            requests,
            Arc::clone(&prompts),
            rate,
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
        "target_rps": rate,
        "dataset": dataset,
        "warmup": warmup,
        "levels": reports.iter().map(|r| json!({
            "concurrency": r.concurrency,
            "target_rps": r.target_rps,
            "requests": r.requests,
            "success": r.success,
            "success_rate": if r.requests == 0 { 0.0 } else { r.success as f64 / r.requests as f64 },
            "wall_s": r.wall_s,
            "latency_ms": {"p50": r.latency_p50_ms, "p90": r.latency_p90_ms, "p95": r.latency_p95_ms, "p99": r.latency_p99_ms},
            "ttft_ms": {"p50": r.ttft_p50_ms, "p95": r.ttft_p95_ms},
            "tpot_ms": r.tpot_ms,
            "itl_ms": {"p50": r.itl_p50_ms, "p95": r.itl_p95_ms, "mean": r.itl_mean_ms},
            "tps_per_request": r.tps_per_request,
            "output_tok_per_s": r.output_tok_per_s,
            "requests_per_s": r.requests_per_s,
            "total_output_tokens": r.total_output_tokens,
            "total_prompt_tokens": r.total_prompt_tokens,
            "cached_prompt_tokens": r.cached_prompt_tokens,
            "cache_hit_rate": r.cache_hit_rate,
            "cold_ttft_ms": r.cold_ttft_ms,
            "warm_ttft_p50_ms": r.warm_ttft_p50_ms,
            "latency_ci95_ms": r.latency_ci95_ms,
            "ttft_ci95_ms": r.ttft_ci95_ms,
            "errors": r.errors,
        })).collect::<Vec<_>>(),
        "note": "ITL is measured from SSE delta timestamps; TPOT is (E2E-TTFT)/(output_tokens-1).",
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
    fn ci_is_zero_with_single_sample() {
        assert_eq!(mean_ci95(&[10.0]), 0.0);
        assert!(mean_ci95(&[10.0, 12.0, 11.0]) > 0.0);
    }

    #[test]
    fn synthetic_prompt_is_long_enough() {
        let p = make_prompt(128);
        assert!(p.len() >= 128 * 4);
        assert!(p.starts_with("Write a detailed technical paragraph"));
    }
}
