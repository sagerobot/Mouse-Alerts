//! What the user calls a chat, and the color they gave its bubble. By session, so it is there again after a restart, and when
//! the chat is continued later.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub struct Looks(Mutex<Option<HashMap<String, Look>>>);

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
struct Look {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    /// A hue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tint: Option<u16>,
    /// What is at the bottom left of its bubble: an emoji, or one of ours (`badges.ts`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    badge: String,
    /// When it was set, in ms since 1970.
    at: u64,
}

const MOST: usize = 500;
const NAME_CHARS: usize = 40;
pub const BADGE_CHARS: usize = 12;

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("looks.json"))
}

fn with<T>(app: &AppHandle, act: impl FnOnce(&mut HashMap<String, Look>) -> T) -> T {
    let looks = app.state::<Looks>();
    let mut looks = looks.0.lock().unwrap();
    act(looks.get_or_insert_with(|| file().and_then(|f| std::fs::read(f).ok()).and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()))
}

/// The agent for the whole PC, and the lasting ones, keep their look when they start a new chat.
fn key(app: &AppHandle, session: &str) -> String {
    if let Some(m) = crate::crew::of(app, session) {
        return format!("crew:{}", m.id);
    }
    if crate::pc::current(app).as_deref() == Some(session) { crate::pc::RESTING.into() } else { session.into() }
}

/// Add `name`, `tint` and `badge` to `agents`, as `Agent` in `dock-ui.ts` has them.
pub fn add_to(app: &AppHandle, agents: &mut [Value]) {
    for agent in agents {
        let key = key(app, agent["session"].as_str().unwrap_or_default());
        if let Some(look) = with(app, |all| all.get(&key).cloned()) {
            if agent["crew"].is_null() {
                agent["name"] = json!(look.name); // the others have one of their own
                agent["badge"] = json!(look.badge);
            }
            agent["tint"] = json!(look.tint);
        }
    }
}

pub fn name_of(app: &AppHandle, session: &str) -> Option<String> {
    with(app, |all| all.get(session).map(|l| l.name.clone())).filter(|n| !n.is_empty())
}

fn put(all: &mut HashMap<String, Look>, key: String, look: Look) {
    let look = Look { name: look.name.trim().chars().take(NAME_CHARS).collect(), tint: look.tint.map(|t| t % 360), ..look };
    if look.name.is_empty() && look.tint.is_none() && look.badge.is_empty() {
        all.remove(&key);
        return;
    }
    all.insert(key, look);
    while all.len() > MOST {
        let Some(oldest) = all.iter().min_by_key(|(_, l)| l.at).map(|(k, _)| k.clone()) else { return };
        all.remove(&oldest);
    }
}

/// An empty name and no color bring back what the agent and the app choose.
#[tauri::command]
pub fn set_chat_look(app: AppHandle, session: String, mut name: String, tint: Option<u16>) -> Result<(), String> {
    let key = key(&app, &session);
    if let Some(m) = crate::crew::of(&app, &session) {
        crate::crew::rename(&app, &m, &name)?;
        name.clear();
    }
    change(&app, key, |look| (look.name, look.tint) = (name, tint))
}

/// An empty one brings back the letters. A lasting agent has an icon of its own: `crew_icon`.
#[tauri::command]
pub fn set_chat_badge(app: AppHandle, session: String, badge: String) -> Result<(), String> {
    let badge = badge.trim().to_string();
    if badge.chars().count() > BADGE_CHARS {
        return Err("One emoji, or a letter or two.".into());
    }
    let key = key(&app, &session);
    change(&app, key, |look| look.badge = badge)
}

fn change(app: &AppHandle, key: String, act: impl FnOnce(&mut Look)) -> Result<(), String> {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    with(app, |all| {
        let mut look = Look { at, ..all.get(&key).cloned().unwrap_or_default() };
        act(&mut look);
        put(all, key, look);
        let file = file().ok_or("no settings folder")?;
        crate::store::replace(&file, serde_json::to_vec(all).map_err(|e| e.to_string())?).map_err(|e| format!("It couldn't be saved: {e}"))
    })?;
    crate::dock::changed(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_and_forgets_what_is_reset() {
        let mut all = HashMap::new();
        let look = |name: &str, tint, at| Look { name: name.into(), tint, at, ..Default::default() };
        for i in 0..=MOST as u64 {
            put(&mut all, i.to_string(), look("x", None, i));
        }
        assert_eq!((all.len(), all.contains_key("0")), (MOST, false));
        put(&mut all, "5".into(), look(&format!("  {}  ", "é".repeat(60)), Some(400), 900));
        assert_eq!((all["5"].name.chars().count(), all["5"].tint), (NAME_CHARS, Some(40)));
        put(&mut all, "5".into(), Look { badge: "🔧".into(), ..look("", None, 901) });
        assert_eq!(all["5"].badge, "🔧");
        put(&mut all, "5".into(), look(" ", None, 902));
        assert!(!all.contains_key("5"));
    }
}
