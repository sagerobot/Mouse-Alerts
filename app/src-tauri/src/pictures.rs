//! Pictures the user attaches to a reply (the agent gets them as files, so they are saved here), and
//! the ones an agent's message shows.

use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Long enough for the agent to come back to one later in the same piece of work.
const KEEP_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("pictures"))
}

/// File extension for the formats agents accept, by the bytes themselves.
fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

pub fn save(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    static SAVED: AtomicU32 = AtomicU32::new(0);
    let extension = extension(bytes).ok_or("That is not a picture.")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = dir.join(format!("{now}-{}.{extension}", SAVED.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, bytes)).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Save the picture in the request's body; returns where.
#[tauri::command]
pub fn save_picture(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("no picture".into()) };
    let dir = dir().ok_or("Could not locate your settings folder")?;
    Ok(save(&dir, bytes)?.to_string_lossy().into_owned())
}

/// Larger files aren't screenshots.
const MAX_SHOWN: u64 = 30 * 1024 * 1024;

/// Read the picture `source` names, relative to `project`, or that it is, as a `data:` URL. Agents write `source`, so it must
/// be on a drive: opening `\\\\server\\x.png` would send the user's Windows login to that server.
pub fn load(project: &Path, source: &str) -> Option<Vec<u8>> {
    if let Some((_, data)) = source.strip_prefix("data:image/").and_then(|s| s.split_once(";base64,")) {
        use base64::Engine;
        return base64::engine::general_purpose::STANDARD.decode(data).ok();
    }
    let path = project.join(source.strip_prefix("file:///").unwrap_or(source));
    let on_drive = matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    if !on_drive || !path.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_SHOWN) {
        return None;
    }
    std::fs::read(path).ok().filter(|bytes| extension(bytes).is_some())
}

/// Delete pictures from old replies.
pub fn clean_up() {
    let Some(files) = dir().and_then(|d| std::fs::read_dir(d).ok()) else { return };
    for file in files.flatten() {
        let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP_FOR));
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_pictures_apart_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("ma-pictures-{}", std::process::id()));
        let png = b"\x89PNG\r\n\x1a\nrest";
        let (a, b) = (save(&dir, png).unwrap(), save(&dir, png).unwrap());
        assert_ne!(a, b);
        assert_eq!(a.extension().unwrap(), "png");
        assert_eq!(std::fs::read(&a).unwrap(), png);
        assert_eq!(save(&dir, b"\xFF\xD8\xFF\xE0").unwrap().extension().unwrap(), "jpg");
        assert!(save(&dir, b"MZ\x90\0").is_err());
        assert!(save(&dir, b"").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn loads_only_pictures_on_this_pc() {
        let dir = std::env::temp_dir().join(format!("ma-load-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        std::fs::write(dir.join("shots/a b.png"), b"\x89PNG").unwrap();
        std::fs::write(dir.join("key.txt"), b"secret").unwrap();
        let full = dir.join("shots/a b.png").to_string_lossy().replace('\\', "/");
        for source in ["shots/a b.png", &full, &format!("file:///{full}")] {
            assert_eq!(load(&dir, source).as_deref(), Some(&b"\x89PNG"[..]), "{source}");
        }
        let share = format!(r"\\localhost\{}", full.replace(':', "$").replace('/', "\\"));
        for source in ["key.txt", "missing.png", "shots", "", &share, &share.replace('\\', "/"), r"\\?\C:\x.png"] {
            assert!(load(&dir, source).is_none(), "{source}");
        }
        assert!(load(Path::new(""), "shots/a b.png").is_none());
        assert_eq!(load(&dir, "data:image/svg+xml;base64,PHN2Zz4=").as_deref(), Some(&b"<svg>"[..]));
        assert!(load(&dir, "data:text/x-mermaid;base64,PHN2Zz4=").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
