//! What an agent is doing and what was said, read from the agent's own files (`transcript`): the glimpse
//! in the dock.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use server::transcript::{Homes, Transcript};
use tauri::{AppHandle, Manager};

/// The dock only needs the gist of what an agent said.
const SAID_CHARS: usize = 600;

/// The sessions that were looked at.
#[derive(Default)]
pub struct Chats(Mutex<HashMap<String, Arc<Mutex<Transcript>>>>);

fn homes() -> Option<Homes> {
    let home = dirs::home_dir()?;
    let at = |variable: &str, usual: &str| std::env::var_os(variable).map_or_else(|| home.join(usual), PathBuf::from);
    Some(Homes { omp: at("PI_CODING_AGENT_DIR", ".omp/agent"), claude: at("CLAUDE_CONFIG_DIR", ".claude") })
}

/// Look at what `session` has done up to now.
async fn read<T: Send + 'static>(
    app: &AppHandle, session: String, look: impl FnOnce(&mut Transcript, &Homes) -> T + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    let work = move || {
        let homes = homes().ok_or("no home folder")?;
        let chats = app.state::<Chats>();
        let known = chats.0.lock().unwrap().get(&session).cloned();
        let transcript = match known {
            Some(transcript) => transcript,
            None => {
                let (agent, file) = homes.find(&session).ok_or("This session keeps no history.")?;
                let mut all = chats.0.lock().unwrap();
                all.retain(|other, _| crate::dock::is_listed(&app, other));
                all.entry(session).or_insert_with(|| Arc::new(Mutex::new(Transcript::new(agent, file)))).clone()
            }
        };
        let mut transcript = transcript.lock().unwrap();
        transcript.update().map_err(|e| e.to_string())?;
        Ok(look(&mut transcript, &homes))
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// What `session` is up to: `Glimpse` in `dock-ui.ts`.
#[tauri::command]
pub async fn glimpse(app: AppHandle, session: String) -> Result<Value, String> {
    let started = crate::dock::started(&app, &session);
    let mut glimpse = read(&app, session, move |t, _| t.glimpse(started)).await?;
    if let Some(said) = &mut glimpse.said {
        *said = said.chars().take(SAID_CHARS).collect();
    }
    Ok(json!(glimpse))
}
