//! How much is left on the accounts the user is logged in to, for the meter in the chat. OMP knows about every
//! service it is logged in to (`omp usage`), Antigravity about itself (`agy usage`); both ask with their own login.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::omp::{program, CREATE_NO_WINDOW};

/// How old the numbers may be, and when the user looks at them closely.
const KEEP: Duration = Duration::from_secs(5 * 60);
const KEEP_CLOSE: Duration = Duration::from_secs(45);
const ASK: Duration = Duration::from_secs(45);

/// `Limit` in `usage.ts`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Limit {
    /// `Claude`, `Antigravity`, or whatever OMP adds.
    service: String,
    /// Which account, or which models of it.
    account: String,
    label: String,
    /// In percent; `None` when the service doesn't say.
    used: Option<f64>,
    /// When it starts over: ISO 8601, or ms since 1970.
    resets: Value,
}

#[derive(Default)]
pub struct Usage {
    /// What each program said last.
    said: Mutex<[Vec<Limit>; 2]>,
    asked: tokio::sync::Mutex<Option<Instant>>,
}

#[tauri::command]
pub async fn usage(app: AppHandle, close: bool) -> Vec<Limit> {
    let state = app.state::<Usage>();
    let mut asked = state.asked.lock().await;
    if asked.is_none_or(|at| at.elapsed() > if close { KEEP_CLOSE } else { KEEP }) {
        let (omp, agy) = tokio::join!(ask("omp", &["usage", "--json"]), ask("agy", &["usage", "--json"]));
        let mut said = state.said.lock().unwrap();
        // One that fails now and then keeps its last numbers.
        for (kept, new) in said.iter_mut().zip([omp.map(|v| from_omp(&v)), agy.map(|v| from_agy(&v))]) {
            if let Some(new) = new.filter(|n| !n.is_empty()) {
                *kept = new;
            }
        }
        *asked = Some(Instant::now());
    }
    let said = state.said.lock().unwrap();
    said.iter().flatten().cloned().collect()
}

async fn ask(name: &str, args: &[&str]) -> Option<Value> {
    let mut command = tokio::process::Command::new(program(name)?);
    command.args(args).stdin(std::process::Stdio::null()).creation_flags(CREATE_NO_WINDOW).kill_on_drop(true);
    if let Some(home) = dirs::home_dir() {
        command.current_dir(home);
    }
    let out = tokio::time::timeout(ASK, command.output()).await.ok()?.ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// What to call a service of OMP: `github-copilot` is `Github Copilot`.
fn service(v: &Value) -> String {
    match v["provider"].as_str().unwrap_or_default() {
        "anthropic" => "Claude".into(),
        "openai-codex" => "Codex".into(),
        other => other.split('-').map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect::<String>())
        }).collect::<Vec<_>>().join(" "),
    }
}

/// In percent. Not every service gives it the same way.
fn used(amount: &Value) -> Option<f64> {
    let number = |key: &str| amount[key].as_f64();
    let part = number("usedFraction").or_else(|| number("remainingFraction").map(|left| 1.0 - left))
        .or_else(|| number("used").zip(number("limit").filter(|l| *l > 0.0)).map(|(used, limit)| used / limit));
    part.map(|p| p * 100.0)
}

fn from_omp(said: &Value) -> Vec<Limit> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let known = said["reports"].as_array().into_iter().flatten().flat_map(|report| {
        report["limits"].as_array().into_iter().flatten().map(move |limit| Limit {
            service: service(report), account: text(&report["metadata"]["email"]),
            label: text(&limit["label"]).trim_start_matches("Claude ").to_string(),
            used: used(&limit["amount"]),
            resets: limit["window"]["resetsAt"].clone(),
        })
    });
    let unknown = said["accountsWithoutUsage"].as_array().into_iter().flatten().filter(|a| a["type"] == "oauth").map(|a| Limit {
        service: service(a), account: text(&a["email"]), label: String::new(), used: None, resets: Value::Null,
    });
    known.chain(unknown).collect()
}

/// It answers in lines: `Gemini Models`, `Weekly Limit Remaining`, `27%` and when that starts over, with tabs between.
fn from_agy(said: &Value) -> Vec<Limit> {
    said["response"].as_str().unwrap_or_default().lines().filter_map(|line| {
        let mut parts = line.split('\t');
        let (models, label, left) = (parts.next()?, parts.next()?, parts.next()?);
        let left: f64 = left.trim().strip_suffix('%')?.parse().ok()?;
        Some(Limit {
            service: "Antigravity".into(), account: models.into(), label: label.replace(" Limit Remaining", ""), used: Some(100.0 - left),
            resets: parts.next().filter(|at| !at.is_empty()).map_or(Value::Null, Value::from),
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_both_programs_say() {
        let omp = json!({ "reports": [{ "provider": "anthropic", "metadata": { "email": "a@b" }, "limits": [
            { "label": "Claude 5 Hour", "amount": { "usedFraction": 0.37 }, "window": { "resetsAt": 5 } }] }],
            "accountsWithoutUsage": [{ "provider": "anthropic", "type": "oauth", "email": "c@d" }] });
        let all = from_omp(&omp);
        assert_eq!(all[0], Limit { service: "Claude".into(), account: "a@b".into(), label: "5 Hour".into(), used: Some(37.0), resets: json!(5) });
        assert_eq!((all[1].account.as_str(), all[1].used), ("c@d", None));
        let new = json!({ "reports": [{ "provider": "some-new-ai", "limits": [
            { "label": "Month", "amount": { "remainingFraction": 0.75 } }, { "label": "Requests", "amount": { "used": 30, "limit": 40 } }, { "label": "Odd", "amount": {} }] }] });
        let all = from_omp(&new);
        assert_eq!((all[0].service.as_str(), all[0].used, all[1].used, all[2].used), ("Some New Ai", Some(25.0), Some(75.0), None));
        let agy = json!({ "response": "Gemini Models\tWeekly Limit Remaining\t27%\t2026-12-28T02:50:17Z\nClaude and GPT models\tFive Hour Limit Remaining\t100%\t\nnonsense\n" });
        let all = from_agy(&agy);
        assert_eq!((all.len(), all[0].label.as_str(), all[0].used, all[1].used), (2, "Weekly", Some(73.0), Some(0.0)));
        assert_eq!((&all[0].resets, &all[1].resets), (&json!("2026-12-28T02:50:17Z"), &Value::Null));
    }
}
