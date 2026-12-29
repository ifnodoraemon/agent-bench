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
    prompt_tokens: Option<u32>,
    cached_tokens: Option<u32>,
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
    cached_prompt_tokens: Option<u64>,
    cache_observed_prompt_tokens: u64,
    cache_observed_requests: usize,
    cache_hit_rate: Option<f64>,
    cold_ttft_ms: Option<f64>,
    warm_ttft_p50_ms: Option<f64>,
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
                prompt_tokens: None,
                cached_tokens: None,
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
            format!(
                "HTTP {status}: {}",
                text.chars().take(200).collect::<String>()
            ),
        );
    }

    let mut stream = resp.bytes_stream().eventsource();
    let mut first_at: Option<Instant> = None;
    let mut last_at: Option<Instant> = None;
    let mut itl = Vec::new();
    let mut output_tokens = 0u32;
    let mut prompt_tokens = None;
    let mut cached_tokens = None;
    let mut seen_usage = false;
    let mut finished = false;

    loop {
        let next = tokio::time::timeout(target.timeout, stream.next()).await;
        let event = match next {
            Ok(Some(Ok(ev))) => ev,
            Ok(Some(Err(e))) => return failed(started, format!("SSE error: {e}")),
            Ok(None) if finished => break,
            Ok(None) => return failed(started, "SSE ended before completion".to_string()),
            Err(_) => return failed(started, "SSE timeout before completion".to_string()),
        };
        let data = event.data.trim();
        if data.is_empty() || data == "[DONE]" {
            if data == "[DONE]" {
                break;
            }
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
            return failed(started, "Invalid SSE JSON event".to_string());
        };
        if value.get("error").is_some_and(|e| !e.is_null()) {
            return failed(started, "Upstream SSE error event".to_string());
        }
        if let Some(usage) = value.get("usage") {
            if let Some(n) = usage
                .get("completion_tokens")
                .and_then(|v| v.as_u64())
                .and_then(|n| u32::try_from(n).ok())
            {
                output_tokens = n;
                seen_usage = true;
            }
            if let Some(n) = usage.get("prompt_tokens").and_then(|v| v.as_u64()) {
                prompt_tokens = u32::try_from(n).ok();
            }
            for key in ["prompt_tokens_details", "input_tokens_details"] {
                if let Some(n) = usage
                    .get(key)
                    .and_then(|d| d.get("cached_tokens"))
                    .and_then(|v| v.as_u64())
                {
                    cached_tokens = u32::try_from(n).ok();
                }
            }
        }
        let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
            continue;
        };
        if choice
            .get("finish_reason")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty())
        {
            finished = true;
        }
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
        // Approximate token count using non-empty streamed chunks when usage is absent.
        output_tokens = if first_at.is_some() {
            itl.len() as u32 + 1
        } else {
            0
        };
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
        prompt_tokens: None,
        cached_tokens: None,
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
            prompt_tokens: Some(resp.usage.prompt_tokens),
            cached_tokens: None,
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

    summarize_level(&samples, level, requests, wall_s, rate)
}

fn summarize_level(
    samples: &[Sample],
    level: usize,
    requests: usize,
    wall_s: f64,
    rate: Option<f64>,
) -> LevelReport {
    let ok: Vec<&Sample> = samples.iter().filter(|s| s.ok).collect();
    let mut latencies: Vec<f64> = ok.iter().map(|s| s.e2e_ms).collect();
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut ttfts: Vec<f64> = ok.iter().filter_map(|s| s.ttft_ms).collect();
    ttfts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut itls: Vec<f64> = ok.iter().flat_map(|s| s.itl_ms.clone()).collect();
    itls.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let total_out: u64 = ok.iter().map(|s| s.output_tokens as u64).sum();
    let total_in: u64 = ok
        .iter()
        .filter_map(|s| s.prompt_tokens.map(u64::from))
        .sum();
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

    // Cache coverage is based only on successful requests which report both
    // counters. Missing or inconsistent usage is not evidence of a cache miss.
    let observed = ok
        .iter()
        .filter_map(|s| {
            let prompt = s.prompt_tokens?;
            let cached = s.cached_tokens?;
            (cached <= prompt).then_some((prompt, cached, s.ttft_ms))
        })
        .collect::<Vec<_>>();
    let cache_observed_prompt_tokens: u64 = observed.iter().map(|(p, _, _)| u64::from(*p)).sum();
    let total_cached: u64 = observed.iter().map(|(_, c, _)| u64::from(*c)).sum();
    let cache_hit_rate = if cache_observed_prompt_tokens > 0 {
        Some(total_cached as f64 / cache_observed_prompt_tokens as f64)
    } else {
        None
    };
    let ttft_values: Vec<f64> = ok.iter().filter_map(|s| s.ttft_ms).collect();
    // Classify by the provider's cache counters, not completion order. Warmup
    // traffic and concurrent requests make the first measured completion an
    // unreliable proxy for a cold request.
    let cache_ttft = |hit: bool| {
        let mut values: Vec<f64> = observed
            .iter()
            .filter_map(|(_, c, t)| ((*c > 0) == hit).then_some(*t).flatten())
            .collect();
        values.sort_by(|a, b| a.total_cmp(b));
        (!values.is_empty()).then(|| percentile(&values, 50.0))
    };
    let cold_ttft = cache_ttft(false);
    let warm_ttft = cache_ttft(true);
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
        cached_prompt_tokens: (!observed.is_empty()).then_some(total_cached),
        cache_observed_prompt_tokens,
        cache_observed_requests: observed.len(),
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
        let cache = r
            .cache_hit_rate
            .map(|v| {
                format!(
                    "{:.1}% ({}/{})",
                    v * 100.0,
                    r.cache_observed_requests,
                    r.success
                )
            })
            .unwrap_or_else(|| "-".to_string());
        let cold = r
            .cold_ttft_ms
            .map(|v| format!("{v:.0}ms"))
            .unwrap_or_else(|| "-".to_string());
        let warm = r
            .warm_ttft_p50_ms
            .map(|v| format!("{v:.0}ms"))
            .unwrap_or_else(|| "-".to_string());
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

/// Do not silently benchmark a different protocol or load level than requested.
fn validate_load(
    protocol: &str,
    concurrency: &str,
    requests: usize,
    rate: Option<f64>,
) -> Result<(ApiProtocol, Vec<usize>)> {
    let proto = ApiProtocol::from_str(protocol)?;
    if proto == ApiProtocol::Mock {
        anyhow::bail!(
            "perf requires a real endpoint; mock results are not performance measurements"
        );
    }
    if requests == 0 {
        anyhow::bail!("requests per level must be positive");
    }
    let levels = concurrency
        .split(',')
        .map(|s| {
            let n = s
                .trim()
                .parse::<usize>()
                .with_context(|| format!("invalid concurrency level {s:?}"))?;
            if n == 0 {
                anyhow::bail!("concurrency levels must be positive");
            }
            // Tokio's semaphore otherwise panics on oversized limits.
            if n > Semaphore::MAX_PERMITS {
                anyhow::bail!("concurrency level too large");
            }
            Ok(n)
        })
        .collect::<Result<Vec<_>>>()?;
    if let Some(rps) = rate {
        if !rps.is_finite() || rps <= 0.0 {
            anyhow::bail!("rate must be finite and positive");
        }
        let span = Duration::try_from_secs_f64((requests - 1) as f64 / rps)
            .context("request schedule is too long")?;
        if Instant::now().checked_add(span).is_none() {
            anyhow::bail!("request schedule is too long");
        }
    }
    Ok((proto, levels))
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
    let (proto, levels) = validate_load(&protocol, &concurrency, requests, rate)?;
    if timeout_s == 0 || max_tokens == 0 || turns == 0 {
        anyhow::bail!("timeout, max_tokens and turns must be positive");
    }
    if turns > 1 && proto != ApiProtocol::OpenAiChat {
        anyhow::bail!("multi-turn perf is supported only with openai_chat");
    }

    let mut cfg = ModelConfig::new("perf", "perf", &model);
    cfg.protocol = proto;
    cfg.base_url = Some(base_url.clone());
    cfg.api_key = Some(key.clone());
    cfg.temperature = Some(0.0);
    cfg.max_tokens = Some(max_tokens);
    cfg.request_timeout_s = Some(timeout_s);
    let client = create_client(cfg)?;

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
            "cache_observed_prompt_tokens": r.cache_observed_prompt_tokens,
            "cache_observed_requests": r.cache_observed_requests,
            "cache_hit_rate": r.cache_hit_rate,
            "cold_ttft_ms": r.cold_ttft_ms,
            "warm_ttft_p50_ms": r.warm_ttft_p50_ms,
            "latency_ci95_ms": r.latency_ci95_ms,
            "ttft_ci95_ms": r.ttft_ci95_ms,
            "errors": r.errors,
        })).collect::<Vec<_>>(),
        "note": "TTFT includes the first reasoning or content delta; ITL is measured from SSE delta timestamps; TPOT is (E2E-TTFT)/(output_tokens-1). The cache rate is weighted on successful requests with valid prompt/cache counters only; absent values are null. Cold/warm TTFT are P50 for explicit zero/nonzero cache counts, not completion order. When completion usage is absent, output tokens approximate the number of content or reasoning chunks.",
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
    fn invalid_load_config_fails_before_benchmarking() {
        assert!(validate_load("typo", "1", 2, None).is_err());
        assert!(validate_load("mock", "1", 2, None).is_err());
        assert!(validate_load("openai_chat", "1,typo", 2, None).is_err());
        assert!(validate_load("openai_chat", "1,0", 2, None).is_err());
        assert!(validate_load("openai_chat", "1", 0, None).is_err());
        for rate in [0.0, f64::NAN, f64::INFINITY, -1.0, 1e-300] {
            assert!(validate_load("openai_chat", "1", 2, Some(rate)).is_err());
        }
        assert_eq!(
            validate_load("openai_chat", "1,8", 2, Some(1.0)).unwrap().1,
            vec![1, 8]
        );
    }

    fn successful_sample(
        prompt_tokens: Option<u32>,
        cached_tokens: Option<u32>,
        ttft_ms: f64,
    ) -> Sample {
        Sample {
            ok: true,
            e2e_ms: 100.0,
            ttft_ms: Some(ttft_ms),
            output_tokens: 2,
            prompt_tokens,
            cached_tokens,
            itl_ms: vec![],
            error: None,
        }
    }

    #[test]
    fn cache_rate_uses_only_reported_counters_and_ttft_groups_by_hits() {
        // Completion order starts with a cache hit, not a cold request.
        let samples = vec![
            successful_sample(Some(100), Some(80), 20.0),
            successful_sample(Some(100), None, 10.0),
            successful_sample(Some(100), Some(0), 80.0),
            failed(Instant::now(), "partial stream".to_string()),
        ];
        let report = summarize_level(&samples, 2, 4, 1.0, None);
        assert_eq!(report.success, 3);
        assert_eq!(report.total_prompt_tokens, 300);
        assert_eq!(report.cached_prompt_tokens, Some(80));
        assert_eq!(report.cache_observed_prompt_tokens, 200);
        assert_eq!(report.cache_observed_requests, 2);
        assert_eq!(report.cache_hit_rate, Some(0.4));
        assert_eq!(report.cold_ttft_ms, Some(80.0));
        assert_eq!(report.warm_ttft_p50_ms, Some(20.0));
    }

    #[test]
    fn absent_or_inconsistent_cache_fields_are_unknown_not_zero() {
        let samples = vec![
            successful_sample(Some(100), None, 10.0),
            successful_sample(None, Some(100), 20.0),
            successful_sample(Some(10), Some(20), 30.0),
        ];
        let report = summarize_level(&samples, 1, 3, 1.0, None);
        assert_eq!(report.cached_prompt_tokens, None);
        assert_eq!(report.cache_observed_requests, 0);
        assert_eq!(report.cache_hit_rate, None);
        assert_eq!(report.cold_ttft_ms, None);
        assert_eq!(report.warm_ttft_p50_ms, None);
        let reported_miss = summarize_level(
            &[successful_sample(Some(100), Some(0), 33.0)],
            1,
            1,
            1.0,
            None,
        );
        assert_eq!(reported_miss.cache_hit_rate, Some(0.0));
        assert_eq!(reported_miss.cold_ttft_ms, Some(33.0));
        assert_eq!(reported_miss.warm_ttft_p50_ms, None);
    }

    async fn test_sse(status: &str, body: &str) -> Sample {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0);
                request.extend_from_slice(&buf[..n]);
                if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let lower = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                    let content_length = lower
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if request.len() >= end + 4 + content_length {
                        break;
                    }
                }
            }
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        });
        let target = Arc::new(Target {
            base_url: format!("http://{addr}/v1"),
            model: "test".into(),
            api_key: "test".into(),
            max_tokens: 4,
            timeout: Duration::from_secs(3),
            use_sse: true,
            turns: 1,
            cache_test: false,
        });
        let sample = measure_sse(target, "prompt".into()).await;
        server.await.unwrap();
        sample
    }

    #[tokio::test]
    async fn sse_partial_stream_does_not_count_as_success() {
        let partial = "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n";
        let sample = test_sse("200 OK", partial).await;
        assert!(!sample.ok);
        assert_eq!(sample.error.as_deref(), Some("SSE ended before completion"));
        let error_event =
            format!("{partial}data: {{\"error\":{{\"message\":\"failed\"}}}}\n\ndata: [DONE]\n\n");
        assert!(!test_sse("200 OK", &error_event).await.ok);
    }

    #[tokio::test]
    async fn sse_completed_stream_retains_usage_and_zero_cache() {
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"thought\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"answer\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":2,\"prompt_tokens_details\":{\"cached_tokens\":0}}}\n\n",
            "data: [DONE]\n\n"
        );
        let sample = test_sse("200 OK", body).await;
        assert!(sample.ok);
        assert_eq!(sample.cached_tokens, Some(0));
        assert_eq!(sample.output_tokens, 2);
        assert_eq!(sample.prompt_tokens, Some(100));
        assert!(sample.ttft_ms.is_some());
        assert_eq!(sample.itl_ms.len(), 1);
        let no_done = body.trim_end_matches("data: [DONE]\n\n");
        assert!(test_sse("200 OK", no_done).await.ok);
        let no_content = test_sse("200 OK", "data: [DONE]\n\n").await;
        assert_eq!(no_content.output_tokens, 0);
        assert_eq!(no_content.cached_tokens, None);
    }

    #[tokio::test]
    async fn non_ascii_http_error_is_safe_to_truncate() {
        let sample = test_sse("400 Bad Request", &"错误".repeat(200)).await;
        assert!(!sample.ok);
        assert!(sample.error.unwrap().starts_with("HTTP 400"));
    }

    #[test]
    fn synthetic_prompt_is_long_enough() {
        let p = make_prompt(128);
        assert!(p.len() >= 128 * 4);
        assert!(p.starts_with("Write a detailed technical paragraph"));
    }
}
