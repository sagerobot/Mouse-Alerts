//! Tiny persistent diagnostic log for the alert-box show path.
//!
//! The daemon runs headless (stderr goes nowhere once autostarted), so intermittent
//! "the box didn't appear" reports were undiagnosable after the fact. Every show/position/
//! recovery decision appends one timestamped line to `%APPDATA%\mouse-alerts\box.log`;
//! the file is rotated to `box.log.old` when it exceeds `MAX_LOG_BYTES`. Best-effort:
//! logging must never break the alert path, so all IO errors are swallowed.

use std::io::Write;
use std::path::PathBuf;

const MAX_LOG_BYTES: u64 = 256 * 1024;

fn log_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("box.log"))
}

/// Append `line` (with a local timestamp) to the box log, rotating first if needed.
pub fn log(line: &str) {
    if let Some(path) = log_path() {
        log_to(&path, line);
    }
}

fn log_to(path: &std::path::Path, line: &str) {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = std::fs::rename(path, path.with_extension("log.old"));
        }
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(f, "[{}] {}", format_ts(now), line);
}

/// Unix seconds → "YYYY-MM-DD HH:MM:SSZ" (UTC; no chrono dependency for a debug log).
fn format_ts(secs: u64) -> String {
    let days = secs / 86_400;
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    // Civil-from-days (Howard Hinnant's algorithm), valid for the unix era.
    let z = days as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_render_as_utc_dates() {
        assert_eq!(format_ts(0), "1970-01-01 00:00:00Z");
        assert_eq!(format_ts(1_782_864_000), "2026-07-01 00:00:00Z");
    }

    #[test]
    fn appends_and_rotates() {
        let dir = std::env::temp_dir().join(format!("ma-boxlog-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("box.log");

        log_to(&path, "first");
        log_to(&path, "second");
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content.lines().count(), 2);
        assert!(content.lines().last().unwrap().ends_with("second"));

        // Grow past the cap → next write rotates to .old and starts fresh.
        std::fs::write(&path, vec![b'x'; (MAX_LOG_BYTES + 1) as usize]).unwrap();
        log_to(&path, "after-rotate");
        assert!(path.with_extension("log.old").exists());
        let fresh = std::fs::read_to_string(&path).unwrap();
        assert_eq!(fresh.lines().count(), 1);
        assert!(fresh.contains("after-rotate"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
