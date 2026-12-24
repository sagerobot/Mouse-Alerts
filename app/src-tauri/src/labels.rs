//! What each project is called. Everything about a project goes by that: its bubbles, group chat and jobs. So two
//! folders with the same name get different ones: `Website`, and `Website (Work)` for the one that came later.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The folder of each project, by what it is called.
type Labels = BTreeMap<String, String>;

static ALL: Mutex<Option<Labels>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    if cfg!(test) { None } else { Some(dirs::config_dir()?.join("mouse-alerts").join("projects.json")) }
}

fn with<T>(act: impl FnOnce(&mut Labels) -> T) -> T {
    let mut all = ALL.lock().unwrap();
    act(all.get_or_insert_with(|| file().and_then(|f| std::fs::read(f).ok()).and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()))
}

/// The same folder can be written in more than one way.
pub fn key(folder: &str) -> String {
    folder.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn name(folder: &Path) -> String {
    folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned()
}

/// What the project in `folder`, its root, is called.
pub fn of(folder: &Path) -> String {
    with(|all| {
        find(all, folder).unwrap_or_else(|| {
            let label = add(all, folder, |other| Path::new(other).is_dir());
            if let Some((file, json)) = file().zip(serde_json::to_vec_pretty(all).ok()) {
                let _ = crate::store::replace(&file, json);
            }
            label
        })
    })
}

fn find(all: &Labels, folder: &Path) -> Option<String> {
    let folder = key(&folder.to_string_lossy());
    all.iter().find(|(_, other)| key(other) == folder).map(|(label, _)| label.clone())
}

/// A name that no other project has. That of a folder that is gone is free again: it may have been moved here.
fn add(all: &mut Labels, folder: &Path, exists: impl Fn(&str) -> bool) -> String {
    let own = name(folder);
    // These end up in file names, and a drive isn't one.
    let within = folder.parent().map(name).unwrap_or_default().replace([':', '\\', '/'], "");
    let more = (2..).map(|i| if within.is_empty() { format!("{own} ({i})") } else { format!("{own} ({within} {i})") });
    let first = [own.clone()].into_iter().chain((!within.is_empty()).then(|| format!("{own} ({within})")));
    let taken = |label: &String| all.iter().any(|(other, at)| other.to_lowercase() == label.to_lowercase() && exists(at));
    let label = first.chain(more).find(|label| !taken(label)).unwrap_or(own);
    all.retain(|other, _| other.to_lowercase() != label.to_lowercase());
    all.insert(label.clone(), folder.to_string_lossy().into_owned());
    label
}

/// What the folder of the project called `label` is called, as in the title of a window.
pub fn folder_name(label: &str) -> String {
    with(|all| all.get(label).map_or_else(|| label.into(), |folder| name(Path::new(folder))))
}

/// The end of the path that only this project has: its name, with the folder it is in when another has that name.
pub fn end_of_path(label: &str) -> String {
    with(|all| match all.get(label).map(Path::new) {
        Some(folder) if name(folder) != label => format!("{}\\{}", folder.parent().map(name).unwrap_or_default(), name(folder)),
        _ => label.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_with_one_name_stay_apart() {
        let mut all = Labels::new();
        let mut of = |folder: &str, gone: &str| {
            let folder = Path::new(folder);
            find(&all, folder).unwrap_or_else(|| add(&mut all, folder, |other| other != gone))
        };
        assert_eq!(of(r"C:\Git\Website", ""), "Website"); // the first keeps its name, and its group chat
        assert_eq!(of(r"C:\Work\website", ""), "website (Work)");
        assert_eq!(of(r"D:\Old\Work\Website", ""), "Website (Work 2)");
        assert_eq!(of(r"D:\Website", ""), "Website (D)");
        assert_eq!(of("c:/git/website/", ""), "Website");
        assert_eq!(of(r"C:\Work\website", ""), "website (Work)");
        // It was moved.
        assert_eq!(of(r"E:\Git\Website", r"C:\Git\Website"), "Website");
    }
}
