//! Sequential model benchmark for the settings drawer: run the REAL suggestion pipeline over
//! the compiled-in scenarios (+ the latest real exchange when cached), time cold vs warm,
//! optionally score with the judge endpoint, and stream one `ma://benchmark` event per model.
//! Errors ARE surfaced here (the benchmark is one of the two designated visible-error places).

use crate::settings_window::{endpoint_from, judge_endpoint_from, AppState};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// The FIRST scenario call also JIT-loads the model on the inference server (LM Studio et al.) —
/// for 24-35B models that can take minutes, so this budget is generous.
const COLD_TIMEOUT: Duration = Duration::from_secs(360);
/// Subsequent scenario calls hit an already-loaded model — still generous (local inference on
/// a big model can be slow), but far less than the cold/JIT-load call.
const WARM_TIMEOUT: Duration = Duration::from_secs(120);

/// %APPDATA%\mouse-alerts\benchmark.json — benchmark DATA, deliberately not config.toml.
pub fn bench_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("mouse-alerts").join("benchmark.json"))
}

/// Start a new run: replace the file with an empty result set stamped `saved_at`.
pub fn reset_results_file(path: &Path, saved_at: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        path,
        json!({ "savedAt": saved_at, "results": [] }).to_string(),
    );
}

/// Parsed file contents; absence or garbage reads as the empty shape.
pub fn read_results_file(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(|v| v["results"].is_array())
        .unwrap_or_else(|| json!({ "savedAt": null, "results": [] }))
}

/// Replace-or-append `result` by its "model" key, preserving savedAt. Best-effort.
pub fn upsert_result(path: &Path, result: &Value) {
    let mut v = read_results_file(path);
    let results = v["results"].as_array_mut().expect("shape guaranteed by read_results_file");
    match results.iter_mut().find(|r| r["model"] == result["model"]) {
        Some(slot) => *slot = result.clone(),
        None => results.push(result.clone()),
    }
    let _ = std::fs::write(path, v.to_string());
}

/// The last benchmark run (possibly from a previous daemon session).
#[tauri::command]
pub fn get_benchmark_results() -> Value {
    match bench_file_path() {
        Some(p) => read_results_file(&p),
        None => json!({ "savedAt": null, "results": [] }),
    }
}

/// Open benchmark.json in the user's default JSON/text viewer (mirrors settings_window's
/// open_config). Creates the file with the empty shape first if it doesn't exist yet, so there's
/// always something to open.
#[tauri::command]
pub fn open_benchmark_file() {
    if let Some(path) = bench_file_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if !path.exists() {
            let _ = std::fs::write(&path, json!({ "savedAt": null, "results": [] }).to_string());
        }
        let _ = open::that(path);
    }
}

/// Patch a "done" result payload's score/verdict in place from a fresh judge verdict —
/// everything else (model, timings, suggestions) is left untouched. Pure, unit-tested.
fn apply_judge(result: &mut Value, avg: f64, verdict: &str) {
    result["score"] = json!(avg);
    result["verdict"] = json!(verdict);
}

/// Pure payload builder for a finished model (unit-tested).
fn benchmark_payload_done(
    model: &str,
    cold_ms: u128,
    warm_ms_runs: Vec<u128>,
    suggestions: &[(String, Vec<String>)],
    verdict: Option<suggest::JudgeVerdict>,
) -> Value {
    let warm_avg = if warm_ms_runs.is_empty() { 0 } else {
        warm_ms_runs.iter().sum::<u128>() / warm_ms_runs.len() as u128
    };
    json!({
        "model": model,
        "status": "done",
        "coldMs": cold_ms,
        "warmMs": warm_avg,
        "score": verdict.as_ref().map(|v| v.avg),
        "verdict": verdict.as_ref().map(|v| v.verdict.clone()),
        "suggestions": suggestions.iter().map(|(s, r)| json!({ "scenario": s, "replies": r })).collect::<Vec<_>>(),
    })
}

fn emit(app: &AppHandle, payload: Value) {
    // The benchmark UI lives in the dedicated AI window (a run can only be started from it).
    if let Some(win) = app.get_webview_window("ai") {
        let _ = win.emit("ma://benchmark", payload);
    }
}

/// One timed suggestion run. Returns (elapsed ms, parsed replies) or the error string.
/// `timeout` should be `COLD_TIMEOUT` for the first scenario (JIT model load) and
/// `WARM_TIMEOUT` for the rest.
async fn timed_run(
    ep: &suggest::Endpoint,
    model: &str,
    msgs: &[protocol::RecentMessage],
    timeout: Duration,
) -> Result<(u128, Vec<String>), String> {
    let started = std::time::Instant::now();
    let raw = suggest::chat_with_timeout(ep, model, suggest::SYSTEM_PROMPT, &suggest::build_user_prompt(msgs, &[]), timeout).await?;
    Ok((started.elapsed().as_millis(), suggest::parse_suggestions(&raw, &[])))
}

/// Monotonic id source for `bench_abort` entries — lets a finishing task recognize (and only
/// then clear) its own slot entry, since `AbortHandle` itself has no identity comparison.
static NEXT_BENCH_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Abort whatever run/judge task currently owns the slot (if any). Called by the commands
/// BEFORE spawning their replacement, shrinking the window where two tasks are both live.
fn abort_current(app: &AppHandle) {
    if let Some((_, h)) = app.state::<AppState>().bench_abort.lock().unwrap().take() {
        h.abort();
    }
}

/// Store `task`'s abort handle (tagged with its id) as the current run/judge.
fn store_abort<T>(app: &AppHandle, id: u64, task: &tokio::task::JoinHandle<T>) {
    *app.state::<AppState>().bench_abort.lock().unwrap() = Some((id, task.abort_handle()));
}

/// Clear the slot only if this task still owns it — a newer run/judge that took over keeps its
/// own handle. Called at each inner's natural completion.
fn clear_abort_if_mine(app: &AppHandle, my_id: u64) {
    let state = app.state::<AppState>();
    let mut slot = state.bench_abort.lock().unwrap();
    if slot.as_ref().map(|(id, _)| *id) == Some(my_id) {
        *slot = None;
    }
}

/// Start a new run: abort any in-flight run/judge FIRST (shared `bench_abort` slot), then spawn
/// `run_benchmark_inner` on plain `tokio::spawn` (needed for its `AbortHandle` — Tauri's spawn
/// wrapper doesn't expose one, same reasoning as `presenter.rs`'s generation task) and store its
/// id-tagged handle. No lock is held across an await: each helper takes and releases the lock
/// synchronously, and there is no await after the spawn.
#[tauri::command]
pub async fn run_benchmark(app: AppHandle, models: Vec<String>, use_judge: bool, saved_at: String) {
    abort_current(&app);
    let id = NEXT_BENCH_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let task = tokio::spawn(run_benchmark_inner(app.clone(), models, use_judge, saved_at, id));
    store_abort(&app, id, &task);
}

/// Cancel whatever benchmark/judge run is in flight (best-effort no-op if none). Emits a
/// `cancelled` control event so the UI can restore the Run button without waiting for the
/// aborted task to notice (it won't — abort is immediate cooperative-cancellation at the next
/// await point, but the UI shouldn't wait on that).
#[tauri::command]
pub fn stop_benchmark(app: AppHandle) {
    abort_current(&app);
    emit(&app, json!({ "model": "", "status": "cancelled" }));
}

async fn run_benchmark_inner(app: AppHandle, models: Vec<String>, use_judge: bool, saved_at: String, my_id: u64) {
    let file = bench_file_path();
    if let Some(p) = &file { reset_results_file(p, &saved_at); }

    // Snapshot config + the latest real exchange up front (locks dropped before any await).
    let (ep, judge_ep, real_exchange) = {
        let st = app.state::<AppState>();
        let cfg = st.config.lock().unwrap();
        let ep = endpoint_from(&cfg.quick_reply.ai);
        let judge_ep = judge_endpoint_from(&cfg.quick_reply.judge);
        drop(cfg);
        let turns = st.turns.lock().unwrap();
        let real = turns.resolve_project(None)
            .and_then(|p| turns.get(&p).map(|e| e.recent_messages.clone()))
            .filter(|m| !m.is_empty());
        (ep, judge_ep, real)
    };
    let judge_available = use_judge && !judge_ep.base_url.is_empty();

    let mut scenarios: Vec<(String, Vec<protocol::RecentMessage>)> = suggest::benchmark_scenarios()
        .into_iter().map(|(n, m)| (n.to_string(), m)).collect();
    if let Some(real) = real_exchange {
        scenarios.push(("your-latest-turn".to_string(), real));
    }

    for model in models {
        emit(&app, json!({ "model": model, "status": "running" }));
        // Cold run = scenario 0 (includes any JIT model load on the server side).
        let (cold_ms, first_replies) = match timed_run(&ep, &model, &scenarios[0].1, COLD_TIMEOUT).await {
            Ok(r) => r,
            Err(e) => {
                let payload = json!({ "model": model, "status": "error", "error": e });
                if let Some(p) = &file { upsert_result(p, &payload); }
                emit(&app, payload);
                continue;
            }
        };
        let mut results: Vec<(String, Vec<String>)> = vec![(scenarios[0].0.clone(), first_replies)];
        let mut warm: Vec<u128> = Vec::new();
        let mut failed: Option<String> = None;
        for (name, msgs) in &scenarios[1..] {
            match timed_run(&ep, &model, msgs, WARM_TIMEOUT).await {
                Ok((ms, replies)) => { warm.push(ms); results.push((name.clone(), replies)); }
                Err(e) => { failed = Some(e); break; }
            }
        }
        if let Some(e) = failed {
            let payload = json!({ "model": model, "status": "error", "error": e });
            if let Some(p) = &file { upsert_result(p, &payload); }
            emit(&app, payload);
            continue;
        }
        let verdict = if judge_available {
            suggest::judge(&judge_ep, &results).await.ok() // judge failure -> unscored card, not an error
        } else { None };
        let payload = benchmark_payload_done(&model, cold_ms, warm, &results, verdict);
        if let Some(p) = &file { upsert_result(p, &payload); }
        emit(&app, payload);
    }
    // Natural completion: clear the abort slot, but only if this task still owns it — the id
    // check guarantees a newer run/judge's handle is never clobbered.
    clear_abort_if_mine(&app, my_id);
}

/// Pull a stored result's per-scenario suggestions back into the shape `suggest::judge` wants.
fn suggestions_from_result(result: &Value) -> Vec<(String, Vec<String>)> {
    result["suggestions"].as_array().map(|arr| {
        arr.iter().map(|s| {
            let scenario = s["scenario"].as_str().unwrap_or_default().to_string();
            let replies = s["replies"].as_array()
                .map(|r| r.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            (scenario, replies)
        }).collect()
    }).unwrap_or_default()
}

/// Re-score every already-"done" result in benchmark.json against the current judge endpoint,
/// without re-running the (slow) suggestion generation. Shares `bench_abort` with the run
/// command (same abort-before-spawn + id-tagged-store pattern) — starting a judge pass aborts
/// any in-flight run and vice versa.
#[tauri::command]
pub async fn judge_results(app: AppHandle) {
    abort_current(&app);
    let id = NEXT_BENCH_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let task = tokio::spawn(judge_results_inner(app.clone(), id));
    store_abort(&app, id, &task);
}

async fn judge_results_inner(app: AppHandle, my_id: u64) {
    let judge_ep = {
        let st = app.state::<AppState>();
        let cfg = st.config.lock().unwrap();
        judge_endpoint_from(&cfg.quick_reply.judge)
    };
    if judge_ep.base_url.is_empty() {
        emit(&app, json!({
            "model": "", "status": "judge_done",
            "judged": 0, "failed": 0, "error": "no judge endpoint configured",
        }));
        clear_abort_if_mine(&app, my_id);
        return;
    }
    let Some(path) = bench_file_path() else {
        emit(&app, json!({
            "model": "", "status": "judge_done",
            "judged": 0, "failed": 0, "error": "could not resolve benchmark.json path",
        }));
        clear_abort_if_mine(&app, my_id);
        return;
    };

    let file = read_results_file(&path);
    let stored: Vec<Value> = file["results"].as_array().cloned().unwrap_or_default();

    let mut judged = 0u32;
    let mut failed = 0u32;
    let mut first_error: Option<String> = None;

    for mut result in stored {
        if result["status"] != "done" { continue; }
        let suggestions = suggestions_from_result(&result);
        if suggestions.is_empty() { continue; }
        match suggest::judge(&judge_ep, &suggestions).await {
            Ok(v) => {
                apply_judge(&mut result, v.avg, &v.verdict);
                upsert_result(&path, &result);
                emit(&app, result); // status stays "done" — flows through the normal results.set path
                judged += 1;
            }
            Err(e) => {
                failed += 1;
                if first_error.is_none() { first_error = Some(e); }
            }
        }
    }

    emit(&app, json!({
        "model": "", "status": "judge_done",
        "judged": judged, "failed": failed, "error": first_error,
    }));
    // Natural completion: id-guarded clear (see run_benchmark_inner).
    clear_abort_if_mine(&app, my_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_payload_shape() {
        let v = benchmark_payload_done(
            "m1", 9000, vec![1500, 2100],
            &[("s1".into(), vec!["a".into()])],
            Some(suggest::JudgeVerdict { avg: 7.5, verdict: "fine".into() }),
        );
        assert_eq!(v["model"], "m1");
        assert_eq!(v["status"], "done");
        assert_eq!(v["coldMs"], 9000);
        assert_eq!(v["warmMs"], 1800); // average of warm runs
        assert_eq!(v["score"], 7.5);
        assert_eq!(v["verdict"], "fine");
        assert_eq!(v["suggestions"][0]["scenario"], "s1");
        assert_eq!(v["suggestions"][0]["replies"][0], "a");
    }

    #[test]
    fn done_payload_without_judge_has_null_score() {
        let v = benchmark_payload_done("m", 1, vec![2], &[], None);
        assert!(v["score"].is_null());
        assert!(v["verdict"].is_null());
    }

    #[test]
    fn warm_average_of_empty_is_zero() {
        let v = benchmark_payload_done("m", 1, vec![], &[], None);
        assert_eq!(v["warmMs"], 0);
    }

    #[test]
    fn results_file_round_trip_upsert_and_reset() {
        let dir = std::env::temp_dir().join(format!("ma-bench-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("benchmark.json");

        // Missing file -> empty shape.
        let v = read_results_file(&path);
        assert!(v["results"].as_array().unwrap().is_empty());

        reset_results_file(&path, "2026-07-03T10:00:00Z");
        upsert_result(&path, &json!({ "model": "m1", "status": "done", "warmMs": 1500 }));
        upsert_result(&path, &json!({ "model": "m2", "status": "error", "error": "HTTP 500" }));
        // Upsert replaces same-model entries in place.
        upsert_result(&path, &json!({ "model": "m1", "status": "done", "warmMs": 900 }));

        let v = read_results_file(&path);
        assert_eq!(v["savedAt"], "2026-07-03T10:00:00Z");
        let results = v["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["model"], "m1");
        assert_eq!(results[0]["warmMs"], 900); // replaced, not duplicated
        assert_eq!(results[1]["model"], "m2");

        // A new reset replaces results (last run only).
        reset_results_file(&path, "2026-07-03T11:00:00Z");
        let v = read_results_file(&path);
        assert!(v["results"].as_array().unwrap().is_empty());
        assert_eq!(v["savedAt"], "2026-07-03T11:00:00Z");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apply_judge_overwrites_score_and_verdict_only() {
        let mut v = json!({
            "model": "m1", "status": "done", "coldMs": 9000, "warmMs": 1800,
            "score": null, "verdict": null,
            "suggestions": [{ "scenario": "s1", "replies": ["a"] }],
        });
        apply_judge(&mut v, 7.5, "solid");
        assert_eq!(v["score"], 7.5);
        assert_eq!(v["verdict"], "solid");
        // Everything else untouched.
        assert_eq!(v["model"], "m1");
        assert_eq!(v["coldMs"], 9000);
        assert_eq!(v["warmMs"], 1800);
        assert_eq!(v["suggestions"][0]["scenario"], "s1");

        // Re-patching (re-judging) overwrites the previous score/verdict, not appends.
        apply_judge(&mut v, 3.0, "meh");
        assert_eq!(v["score"], 3.0);
        assert_eq!(v["verdict"], "meh");
    }

    #[test]
    fn garbage_results_file_reads_as_empty() {
        let dir = std::env::temp_dir().join(format!("ma-bench-garbage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("benchmark.json");
        std::fs::write(&path, "not json").unwrap();
        let v = read_results_file(&path);
        assert!(v["results"].as_array().unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
