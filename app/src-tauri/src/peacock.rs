//! Resolve a project's Peacock color (VS Code's per-workspace accent) from its
//! `.vscode/settings.json`, used to tint the alert's project band.

use serde_json::Value;

pub fn parse_peacock_color(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    if let Some(c) = v.get("peacock.color").and_then(Value::as_str) {
        return Some(c.to_string());
    }
    let cc = v.get("workbench.colorCustomizations")?;
    for key in ["titleBar.activeBackground", "activityBar.background"] {
        if let Some(c) = cc.get(key).and_then(Value::as_str) {
            return Some(c.to_string());
        }
    }
    None
}

pub fn resolve(project_dir: &str) -> Option<String> {
    let path = std::path::Path::new(project_dir).join(".vscode").join("settings.json");
    let text = std::fs::read_to_string(path).ok()?;
    parse_peacock_color(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_peacock_color_key() {
        let j = r##"{ "peacock.color": "#42b883", "other": 1 }"##;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#42b883"));
    }

    #[test]
    fn falls_back_to_titlebar_then_activitybar() {
        let j = r##"{ "workbench.colorCustomizations": { "titleBar.activeBackground": "#112233" } }"##;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#112233"));
        let j2 = r##"{ "workbench.colorCustomizations": { "activityBar.background": "#445566" } }"##;
        assert_eq!(parse_peacock_color(j2).as_deref(), Some("#445566"));
    }

    #[test]
    fn none_when_absent_or_garbage() {
        assert_eq!(parse_peacock_color(r##"{ "x": 1 }"##), None);
        assert_eq!(parse_peacock_color("not json"), None);
    }
}
