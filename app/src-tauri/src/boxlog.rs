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
    let _ = writeln!(f, "[{}] {}", utc(now), line);
}

/// Unix seconds → "YYYY-MM-DD HH:MM:SSZ" (UTC; no chrono dependency for a debug log).
pub fn utc(secs: u64) -> String {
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

/// The other way round, for that and for ISO 8601 in UTC. A fraction of a second doesn't count.
pub fn secs(utc: &str) -> Option<u64> {
    let part = |from: usize, to: usize| utc.get(from..to)?.parse::<i64>().ok();
    let (y, mo, d) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    let (h, m, s) = (part(11, 13)?, part(14, 16)?, part(17, 19)?);
    let y = if mo <= 2 { y - 1 } else { y };
    let (era, yoe) = (y / 400, y % 400);
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + m * 60 + s).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_can_be_read_back() {
        for at in [0, 951_782_399, 951_868_800, 1_797_982_378, 4_102_444_799] {
            assert_eq!(secs(&utc(at)), Some(at));
        }
        assert_eq!(secs("2026-12-22T23:08:43.866Z"), secs("2026-12-22 23:08:43Z"));
        assert_eq!((secs(""), secs("yesterday, at about noon")), (None, None));
    }

    #[test]
    fn timestamps_render_as_utc_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00:00Z");
        assert_eq!(utc(1_782_864_000), "2026-07-01 00:00:00Z");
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
