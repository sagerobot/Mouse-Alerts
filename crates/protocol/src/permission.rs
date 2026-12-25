//! What Claude Code suggests to allow along with a request (`permission_suggestions`), for a yes that covers the rest of the session.

use serde_json::{json, Value};

/// What `change` means, or `None` for one we don't offer.
fn allows(change: &Value) -> Option<String> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    match change["type"].as_str()? {
        "addRules" if change["behavior"] == "allow" => {
            let rules = change["rules"].as_array()?.iter().map(|r| match r["ruleContent"].as_str() {
                Some(content) => format!("{} {content}", text(&r["toolName"])),
                None => text(&r["toolName"]),
            });
            Some(rules.collect::<Vec<_>>().join(", "))
        }
        "addDirectories" => {
            Some(format!("working in {}", change["directories"].as_array()?.iter().map(text).collect::<Vec<_>>().join(", ")))
        }
        "setMode" if change["mode"] == "acceptEdits" => Some("changing files".into()),
        _ => None,
    }
}

/// The changes to make, and what they mean for the user; both empty when there is nothing to offer.
pub fn for_session(suggestions: &Value) -> (Vec<Value>, String) {
    let offered = suggestions.as_array().into_iter().flatten().filter_map(|s| Some((s, allows(s)?)));
    let (changes, means): (Vec<Value>, Vec<String>) = offered.map(|(s, means)| {
        let mut change = s.clone();
        change["destination"] = json!("session"); // never for good: that would end up in the user's settings
        (change, means)
    }).unzip();
    (changes, means.join("; "))
}
