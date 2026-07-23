//! Async OpenAI-compatible HTTP client (works with LM Studio, Ollama, Gemini's compat endpoint).
//! Best-effort: every failure is an Err(String); callers on the live path log and move on.

use crate::parse::Generation;
use crate::prompt::{build_judge_prompt, build_user_prompt, JudgeVerdict, JUDGE_SYSTEM_PROMPT, SYSTEM_PROMPT};
use protocol::RecentMessage;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);
/// The judge is a cloud/frontier model scoring a bigger prompt (all scenarios' suggestions at
/// once) — slower than a single local suggestion call, but not JIT-load slow. 60s.
const JUDGE_TIMEOUT: Duration = Duration::from_secs(60);

/// One OpenAI-compatible endpoint. Empty `model` = resolve via /models (first entry).
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

fn client() -> reqwest::Client {
    client_with_timeout(TIMEOUT)
}

fn client_with_timeout(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder().timeout(timeout).build().expect("reqwest client")
}

fn auth(req: reqwest::RequestBuilder, ep: &Endpoint) -> reqwest::RequestBuilder {
    if ep.api_key.is_empty() { req } else { req.bearer_auth(&ep.api_key) }
}

fn url(ep: &Endpoint, tail: &str) -> String {
    format!("{}/{tail}", ep.base_url.trim_end_matches('/'))
}

/// reqwest's Display omits the cause; walk the source chain so callers see
/// "...: operation timed out" / "...: connection refused" instead of a bare URL.
fn err_chain(e: reqwest::Error) -> String {
    use std::error::Error;
    let mut s = e.to_string();
    let mut src = e.source();
    while let Some(c) = src {
        s.push_str(&format!(": {c}"));
        src = c.source();
    }
    s
}

/// GET /models -> model ids, in server order.
pub async fn list_models(ep: &Endpoint) -> Result<Vec<String>, String> {
    let resp = auth(client().get(url(ep, "models")), ep).send().await.map_err(err_chain)?;
    if !resp.status().is_success() {
        return Err(format!("GET /models: HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().await.map_err(err_chain)?;
    Ok(v["data"].as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect())
        .unwrap_or_default())
}

/// Short timeout for the status-pill probe — a liveness check, not a real request.
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Backend-agnostic reachability: true iff `GET {base_url}/models` answers 2xx within a short
/// timeout. Any failure (server down, connection refused, timeout, non-2xx) -> false. Used by
/// the Local AI status pill; never surfaces an error.
pub async fn endpoint_reachable(ep: &Endpoint) -> bool {
    match auth(client_with_timeout(PROBE_TIMEOUT).get(url(ep, "models")), ep).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

async fn resolve_model(ep: &Endpoint) -> Result<String, String> {
    if !ep.model.is_empty() { return Ok(ep.model.clone()); }
    list_models(ep).await?.into_iter().next().ok_or_else(|| "no models available".to_string())
}

/// One chat-completions call; returns the assistant message content verbatim.
/// Uses the live-path 15s timeout — for benchmark-scale calls (cold JIT model loads on LM
/// Studio can take minutes) use `chat_with_timeout` instead.
pub async fn chat(ep: &Endpoint, model: &str, system: &str, user: &str) -> Result<String, String> {
    chat_with_timeout(ep, model, system, user, TIMEOUT).await
}

/// Same as `chat`, but with a caller-supplied request timeout — the benchmark's cold call
/// (first request JIT-loads the model on the inference server, which can take minutes for
/// 24-35B models) and warm calls need a much larger budget than the live 15s path.
pub async fn chat_with_timeout(
    ep: &Endpoint, model: &str, system: &str, user: &str, timeout: Duration,
) -> Result<String, String> {
    let body = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user",   "content": user },
        ],
        "temperature": 0.4,
        "max_tokens": 1200,
    });
    let resp = auth(client_with_timeout(timeout).post(url(ep, "chat/completions")), ep)
        .json(&body).send().await.map_err(err_chain)?;
    if !resp.status().is_success() {
        return Err(format!("POST /chat/completions: HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().await.map_err(err_chain)?;
    v["choices"][0]["message"]["content"].as_str().map(String::from)
        .ok_or_else(|| "no content in response".to_string())
}

/// The live-path entry point: context + canned replies in, a `Generation` (summary for the
/// Notification box + up to 4 palette suggestions) out. Err only when the output contained
/// neither field — a summary-only or replies-only response is still usable.
pub async fn generate(ep: &Endpoint, exchanges: &[RecentMessage], rule_replies: &[String]) -> Result<Generation, String> {
    let model = resolve_model(ep).await?;
    let raw = chat(ep, &model, SYSTEM_PROMPT, &build_user_prompt(exchanges, rule_replies)).await?;
    let out = crate::parse_generation(&raw, rule_replies);
    if out.summary.is_none() && out.replies.is_empty() {
        Err("no usable output in model response".into())
    } else {
        Ok(out)
    }
}

/// Benchmark-only: score one model's scenario outputs with the judge endpoint. Uses a longer
/// timeout than the live `chat` path — this is a cloud judge scoring a bigger prompt (all
/// scenarios' suggestions at once).
pub async fn judge(ep: &Endpoint, results: &[(String, Vec<String>)]) -> Result<JudgeVerdict, String> {
    let model = resolve_model(ep).await?;
    let raw = chat_with_timeout(ep, &model, JUDGE_SYSTEM_PROMPT, &build_judge_prompt(results), JUDGE_TIMEOUT).await?;
    crate::parse_judge(&raw).ok_or_else(|| "unparseable judge output".into())
}

/// Prompt-clarifier entry point: draft + context in, vague points out. Ok(empty) is a
/// legitimate "nothing vague found"; Err only for transport/model failures.
pub async fn find_vague_points(
    ep: &Endpoint, draft: &str, exchanges: &[RecentMessage], max: usize,
) -> Result<Vec<crate::enhance::VaguePoint>, String> {
    let model = resolve_model(ep).await?;
    let raw = chat(ep, &model, crate::enhance::ENHANCE_SYSTEM_PROMPT,
                   &crate::enhance::build_enhance_prompt(draft, exchanges)).await?;
    Ok(crate::enhance::parse_vague_points(&raw, max))
}

#[cfg(test)]
mod reachable_tests {
    use super::*;

    #[tokio::test]
    async fn unreachable_endpoint_is_false() {
        // Nothing listens on port 1 -> connection refused -> false (fast, deterministic).
        let ep = Endpoint { base_url: "http://127.0.0.1:1/v1".into(), model: String::new(), api_key: String::new() };
        assert!(!endpoint_reachable(&ep).await);
    }
}
