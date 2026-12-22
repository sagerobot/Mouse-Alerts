//! Keeps what the app has to know after a restart.

use std::io;
use std::path::Path;
use std::sync::Mutex;

/// Write `file` so that it is always whole: a crash halfway leaves the old one.
pub fn replace(file: &Path, content: impl AsRef<[u8]>) -> io::Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let new = file.with_extension("new");
    std::fs::write(&new, content)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_version_takes_the_place_of_the_old_one() {
        let dir = std::env::temp_dir().join(format!("ma-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("agents.json");
        super::replace(&file, "old and longer").unwrap();
        super::replace(&file, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::create_dir(dir.join("agents.new")).unwrap(); // now it can't be written
        assert!(super::replace(&file, "lost").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
