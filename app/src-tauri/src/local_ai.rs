//! Recognizing and starting the user's LOCAL AI backend. Status detection itself is
//! backend-agnostic (see `suggest::endpoint_reachable`); only *starting* a server is
//! backend-specific, so this module is a small registry. LM Studio is the only backend
//! wired up today; the shape leaves room for Ollama/others without rework.

use std::path::{Path, PathBuf};
use std::process::Command;

pub enum Backend {
    LmStudio,
    Other,
}

/// Parse `host` and `port` out of a base_url like `http://localhost:1234/v1`. Tolerates a
/// missing scheme, a trailing path, and userinfo. Returns None when there's no explicit port.
fn host_port(base_url: &str) -> Option<(String, u16)> {
    let after = base_url.split_once("://").map(|(_, r)| r).unwrap_or(base_url);
    let authority = after.split('/').next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority); // strip userinfo
    let (host, port) = authority.rsplit_once(':')?;
    Some((host.to_string(), port.parse().ok()?))
}

fn is_localhost(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

/// Classify the configured endpoint. localhost + port 1234 -> LM Studio; everything else
/// (Ollama's 11434, remote URLs, unknown) -> Other. Pure -> unit-tested.
pub fn detect_backend(base_url: &str) -> Backend {
    match host_port(base_url) {
        Some((host, 1234)) if is_localhost(&host) => Backend::LmStudio,
        _ => Backend::Other,
    }
}

/// Locate the `lms` CLI: the known installer path first, then PATH. No subprocess (cheap
/// enough to call on every poll).
fn lms_path() -> Option<PathBuf> {
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let p = Path::new(&up).join(".lmstudio").join("bin").join("lms.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join("lms.exe")).find(|p| p.is_file())
}

pub fn lms_available() -> bool {
    lms_path().is_some()
}

/// Start LM Studio's local server (`lms server start`, quick & blocking), then preload the
/// configured model in the background so the first suggestion isn't a slow cold JIT load.
/// CREATE_NO_WINDOW avoids a console flash. Best-effort: the model preload is fire-and-forget.
pub fn start_lm_studio(model: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let lms = lms_path().ok_or_else(|| "lms CLI not found".to_string())?;
    let status = Command::new(&lms)
        .args(["server", "start"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("failed to run lms server start: {e}"))?;
    if !status.success() {
        return Err(format!("lms server start exited with {status}"));
    }
    if !model.is_empty() {
        let (lms, model) = (lms.clone(), model.to_string());
        std::thread::spawn(move || {
            let _ = Command::new(&lms)
                .args(["load", &model, "-y"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_lm_studio_on_localhost_1234() {
        assert!(matches!(detect_backend("http://localhost:1234/v1"), Backend::LmStudio));
        assert!(matches!(detect_backend("http://127.0.0.1:1234/v1"), Backend::LmStudio));
        assert!(matches!(detect_backend("http://localhost:1234"), Backend::LmStudio));
    }

    #[test]
    fn other_for_ollama_remote_and_odd_ports() {
        assert!(matches!(detect_backend("http://localhost:11434/v1"), Backend::Other));
        assert!(matches!(detect_backend("https://api.example.com/v1"), Backend::Other));
        assert!(matches!(detect_backend("http://192.168.1.5:1234/v1"), Backend::Other));
        assert!(matches!(detect_backend("not a url"), Backend::Other));
    }
}
