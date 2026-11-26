//! The user's rules from `config.json`, and the log of every action.

use std::io::Write;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::geometry::Point;
use crate::platform::{AppRef, Platform, WindowInfo};
use crate::util::{Result, fail, home_dir, log, timestamp};

pub const DEFAULT_BLOCKED_APPS: &[&str] = &[
    "1Password",
    "1Password 7",
    "Bitwarden",
    "Dashlane",
    "LastPass",
    "Keeper Password Manager",
    "Enpass",
    "Proton Pass",
    "KeePassXC",
    "Passwords",
    "Keychain Access",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Policy {
    /// App names or bundle/package IDs. observee won't read, act in, or open these apps, and their
    /// windows are blacked out in screenshots.
    pub blocked_apps: Vec<String>,
    /// Write every action to `actions.jsonl` in the log folder.
    pub audit_log: bool,
    /// Act in apps without bringing them forward or moving the user's pointer, so the user can
    /// keep working. A call with `foreground: true` still uses the real mouse and keyboard.
    pub background: bool,
    /// Outline the window observee is working in.
    pub show_activity: bool,
    /// Apps that take clicks only while in front (names or bundle IDs). Each click, scroll or drag
    /// brings them forward for a moment and then puts the user's app back. Keys still go to them
    /// in the background.
    pub front_apps: Vec<String>,
}

/// iPhone Mirroring ignores clicks on its window unless it's the front app; keys reach it anyway.
pub const DEFAULT_FRONT_APPS: &[&str] = &["iPhone Mirroring", "com.apple.ScreenContinuity"];

impl Default for Policy {
    fn default() -> Self {
        Self {
            blocked_apps: DEFAULT_BLOCKED_APPS.iter().map(|app| app.to_string()).collect(),
            audit_log: true,
            background: true,
            show_activity: true,
            front_apps: DEFAULT_FRONT_APPS.iter().map(|app| app.to_string()).collect(),
        }
    }
}

impl Policy {
    /// `~/.config/observee/config.json`, or `%APPDATA%\observee\config.json` on Windows.
    pub fn config_file() -> PathBuf {
        if cfg!(windows) {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                return PathBuf::from(appdata).join("observee").join("config.json");
            }
        }
        let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home_dir().join(".config"));
        base.join("observee").join("config.json")
    }

    /// The defaults when there's no file. A file with a mistake is reported and the defaults are
    /// used, so a typo never unblocks everything.
    pub fn load(file: &PathBuf) -> Policy {
        let Ok(text) = std::fs::read_to_string(file) else { return Policy::default() };
        Self::parse(&text).unwrap_or_else(|error| {
            log(&format!("Ignoring {} because it isn't valid: {error}", file.display()));
            Policy::default()
        })
    }

    pub fn parse(text: &str) -> std::result::Result<Policy, serde_json::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct File {
            blocked_apps: Option<Vec<String>>,
            audit_log: Option<bool>,
            background: Option<bool>,
            show_activity: Option<bool>,
            front_apps: Option<Vec<String>>,
        }
        let file: File = serde_json::from_str(&strip_comments(text))?;
        let defaults = Policy::default();
        Ok(Policy {
            blocked_apps: file.blocked_apps.unwrap_or(defaults.blocked_apps),
            audit_log: file.audit_log.unwrap_or(defaults.audit_log),
            background: file.background.unwrap_or(defaults.background),
            show_activity: file.show_activity.unwrap_or(defaults.show_activity),
            front_apps: file.front_apps.unwrap_or(defaults.front_apps),
        })
    }

    /// Writes a commented config with the defaults, if there's none yet.
    pub fn write_default(file: &PathBuf) -> std::io::Result<()> {
        if file.exists() {
            return Ok(());
        }
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let apps = DEFAULT_BLOCKED_APPS.iter().map(|app| format!("\"{app}\"")).collect::<Vec<_>>().join(", ");
        let front = DEFAULT_FRONT_APPS.iter().map(|app| format!("\"{app}\"")).collect::<Vec<_>>().join(", ");
        let log = AuditLog::file();
        std::fs::write(
            file,
            format!(
                "// observee settings. JSON with comments; changes apply on the next tool call.\n\
                 {{\n  \
                 // Apps observee never reads, acts in, or opens; their windows are blacked out in screenshots.\n  \
                 // Use the app's name as the OS shows it, or its bundle or package ID.\n  \
                 \"blockedApps\": [{apps}],\n\n  \
                 // Log every action to {}. Typed text is logged as a length only.\n  \
                 \"auditLog\": true,\n\n  \
                 // Work in apps without bringing them forward or moving your mouse, so you can keep\n  \
                 // using the computer. false: always use the real mouse and keyboard.\n  \
                 \"background\": true,\n\n  \
                 // Outline the window observee is working in, with a small label.\n  \
                 \"showActivity\": true,\n\n  \
                 // Apps that take clicks only in front. observee brings them forward for a moment for\n  \
                 // each click, holds your typing meanwhile, then puts your app back.\n  \
                 \"frontApps\": [{front}]\n\
                 }}\n",
                log.display()
            ),
        )
    }

    pub fn is_blocked(&self, names: &[&str], bundle_id: Option<&str>) -> bool {
        self.blocked_apps.iter().any(|blocked| {
            names.iter().any(|name| blocked.eq_ignore_ascii_case(name))
                || bundle_id.is_some_and(|id| blocked.eq_ignore_ascii_case(id))
        })
    }

    /// Checks the window-owner name, the app's own name and its bundle ID.
    pub fn is_blocked_app<P: Platform>(&self, platform: &P, pid: i32, name: &str) -> bool {
        matches_app(&self.blocked_apps, platform, pid, name)
    }

    /// Whether the app takes input only in front, so actions bring it forward for a moment.
    pub fn is_front_app<P: Platform>(&self, platform: &P, pid: i32, name: &str) -> bool {
        matches_app(&self.front_apps, platform, pid, name)
    }

    pub fn check<P: Platform>(&self, platform: &P, app: Option<&AppRef>) -> Result<()> {
        match app {
            Some(app) if self.is_blocked_app(platform, app.pid, &app.name) => fail(format!(
                "observee won't touch {}: it's in blockedApps in {}.",
                app.name,
                Self::config_file().display()
            )),
            _ => Ok(()),
        }
    }

    /// Checks the app whose window is on top at a screen point.
    pub fn check_point<P: Platform>(&self, platform: &P, point: Point) -> Result<()> {
        let windows = platform.windows();
        let Some(window) = windows.iter().find(|window| window.bounds.contains(point)) else { return Ok(()) };
        self.check(platform, Some(&AppRef { pid: window.pid, name: window.app.clone() }))
    }

    pub fn blocked_windows<P: Platform>(&self, platform: &P) -> Vec<WindowInfo> {
        platform.windows().into_iter().filter(|window| self.is_blocked_app(platform, window.pid, &window.app)).collect()
    }
}

/// Whether a list of app names and bundle IDs names this app, ignoring case.
fn matches_app<P: Platform>(list: &[String], platform: &P, pid: i32, name: &str) -> bool {
    let (app_name, bundle_id) = platform.app_identity(pid);
    list.iter().any(|entry| {
        entry.eq_ignore_ascii_case(name)
            || app_name.as_deref().is_some_and(|app_name| entry.eq_ignore_ascii_case(app_name))
            || bundle_id.as_deref().is_some_and(|id| entry.eq_ignore_ascii_case(id))
    })
}

/// Removes `//` and `/* */` comments outside strings, and commas before `}` or `]`.
pub fn strip_comments(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    let mut in_string = false;
    while index < chars.len() {
        let c = chars[index];
        if in_string {
            out.push(c);
            if c == '\\' && index + 1 < chars.len() {
                out.push(chars[index + 1]);
                index += 1;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.get(index + 1) == Some(&'/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        } else if c == '/' && chars.get(index + 1) == Some(&'*') {
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            index += 2;
            continue;
        } else if c == ',' {
            let next = chars[index + 1..].iter().find(|c| !c.is_whitespace());
            if !matches!(next, Some('}') | Some(']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        index += 1;
    }
    out
}

/// One JSON line per action, so you can see afterwards what an agent did.
pub struct AuditLog;

impl AuditLog {
    pub fn file() -> PathBuf {
        let folder = if cfg!(target_os = "macos") {
            home_dir().join("Library/Logs/observee")
        } else if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home_dir).join("observee").join("logs")
        } else {
            std::env::var_os("XDG_STATE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home_dir().join(".local/state"))
                .join("observee")
        };
        folder.join("actions.jsonl")
    }

    pub fn record(file: &PathBuf, tool: &str, arguments: &Value, ok: bool, result: &str) {
        let mut arguments = arguments.clone();
        if tool == "type_text" {
            if let Some(text) = arguments.get("text").and_then(Value::as_str).map(|text| text.chars().count()) {
                arguments["text"] = json!(format!("<{text} characters>"));
            }
        }
        let entry = json!({
            "time": timestamp(),
            "tool": tool,
            "arguments": arguments,
            "ok": ok,
            "result": result.chars().take(300).collect::<String>(),
        });
        let written = (|| -> std::io::Result<()> {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if std::fs::metadata(file).is_ok_and(|meta| meta.len() > 5_000_000) {
                std::fs::rename(file, file.with_extension("1.jsonl"))?;
            }
            let mut handle = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
            writeln!(handle, "{entry}")
        })();
        if let Err(error) = written {
            log(&format!("Couldn't write the action log: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::{BLOCKED_PID, fixture};
    use crate::util::temp_dir;

    #[test]
    fn blocks_by_name_or_bundle_id_ignoring_case() {
        let policy =
            Policy { blocked_apps: vec!["1password".into(), "com.apple.keychainaccess".into()], ..Policy::default() };
        assert!(policy.is_blocked(&["1Password"], Some("com.1password.1password")));
        assert!(policy.is_blocked(&["Keychain Access"], Some("com.apple.keychainaccess")));
        assert!(!policy.is_blocked(&["Safari"], Some("com.apple.Safari")));
        assert!(!policy.is_blocked(&["1Password Helper Thing"], None));
    }

    #[test]
    fn parses_config_with_comments_and_trailing_commas() {
        let policy = Policy::parse(
            "// comment\n{ \"blockedApps\": [\"Slack\",], /* inline */ \"auditLog\": false, \"background\": false, }",
        )
        .unwrap();
        assert_eq!(policy.blocked_apps, vec!["Slack"]);
        assert!(!policy.audit_log && !policy.background && policy.show_activity);
    }

    #[test]
    fn keeps_comment_markers_inside_strings() {
        assert_eq!(strip_comments("{\"a\": \"http://x/*y*/\"}"), "{\"a\": \"http://x/*y*/\"}");
    }

    #[test]
    fn missing_settings_use_defaults() {
        assert_eq!(Policy::parse("{}").unwrap(), Policy::default());
    }

    #[test]
    fn a_broken_config_still_blocks_the_defaults() {
        let file = temp_dir().join(format!("test-bad-config-{}.json", std::process::id()));
        std::fs::create_dir_all(temp_dir()).unwrap();
        std::fs::write(&file, "{ blockedApps: [").unwrap();
        assert_eq!(Policy::load(&file), Policy::default());
    }

    #[test]
    fn the_written_default_config_parses() {
        let file = temp_dir().join(format!("test-config-{}/config.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        Policy::write_default(&file).unwrap();
        assert_eq!(Policy::load(&file), Policy::default());
    }

    #[test]
    fn finds_blocked_windows_and_points() {
        let fake = fixture();
        let policy = Policy::default();
        let blocked = policy.blocked_windows(&fake);
        assert_eq!(blocked.iter().map(|window| window.pid).collect::<Vec<_>>(), vec![BLOCKED_PID]);
        assert!(policy.check_point(&fake, Point::new(800.0, 200.0)).is_err());
        assert!(policy.check_point(&fake, Point::new(150.0, 170.0)).is_ok());
    }

    #[test]
    fn logs_actions_without_typed_text() {
        let file = temp_dir().join(format!("test-actions-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&file);
        AuditLog::record(&file, "type_text", &json!({"text": "hunter2", "submit": true}), true, "Typed 7 characters.");
        AuditLog::record(&file, "click", &json!({"x": 1, "y": 2}), false, "nope");
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(!lines[0].contains("hunter2"));
        assert!(lines[0].contains("<7 characters>"));
        let second: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(second["tool"], "click");
        assert_eq!(second["ok"], false);
    }
}
