//! `observee mcp`, `observee doctor`, and running one tool from the shell.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::geometry::{Screen, max_edge};
use crate::mcp::{self, VERSION};
use crate::platform::{self, Platform};
use crate::policy::{AuditLog, Policy};
use crate::tools::{Content, Toolbox};
use crate::util::{number, temp_dir, timestamp};

pub fn main(arguments: Vec<String>) -> i32 {
    let Some(command) = arguments.first().map(String::as_str) else {
        println!("{}", usage());
        return 0;
    };
    match command {
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            0
        }
        "-V" | "--version" | "version" => {
            println!("observee {VERSION}");
            0
        }
        "mcp" => {
            let mut toolbox =
                Toolbox::new(platform::current(), arguments.iter().any(|argument| argument == "--read-only"));
            mcp::serve(&mut toolbox);
            0
        }
        "doctor" => doctor(),
        // Not in the usage: observee starts it itself to draw the activity sign.
        "overlay" => platform::run_overlay(),
        tool => call(tool, &arguments[1..]),
    }
}

/// `observee click x=10 y=20` or `observee click '{"x": 10, "y": 20}'`.
pub fn parse(arguments: &[String]) -> Result<Value, String> {
    if let [only] = arguments {
        if only.trim_start().starts_with('{') {
            return serde_json::from_str(only).map_err(|error| format!("Invalid JSON arguments: {error}"));
        }
    }
    let mut object = Map::new();
    for argument in arguments {
        let Some((key, value)) = argument.split_once('=').filter(|(key, _)| !key.is_empty()) else {
            return Err(format!("Expected key=value, got \"{argument}\"."));
        };
        object.insert(key.to_string(), parse_value(value));
    }
    Ok(Value::Object(object))
}

fn parse_value(value: &str) -> Value {
    if value.starts_with('[') {
        if let Ok(json) = serde_json::from_str(value) {
            return json;
        }
    }
    match value {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => value
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| value.parse::<f64>().map(Value::from))
            .unwrap_or_else(|_| Value::String(value.to_string())),
    }
}

fn call(name: &str, raw: &[String]) -> i32 {
    let mut toolbox = Toolbox::new(platform::current(), false);
    if !toolbox.definitions().iter().any(|tool| tool.name == name) {
        eprintln!("Unknown command \"{name}\".\n\n{}", usage());
        return 2;
    }
    let arguments = match parse(raw) {
        Ok(arguments) => arguments,
        Err(error) => {
            eprintln!("{error}");
            return 2;
        }
    };
    let result = <platform::Current as Platform>::scope(|| toolbox.call(name, &arguments));
    for content in &result.content {
        match content {
            Content::Text(text) if result.is_error => eprintln!("{text}"),
            Content::Text(text) => println!("{text}"),
            Content::Image(shot) => match save(&shot.data, name) {
                Ok(path) => println!("Image: {}", path.display()),
                Err(error) => {
                    eprintln!("Couldn't save the image: {error}");
                    return 1;
                }
            },
        }
    }
    if result.is_error { 1 } else { 0 }
}

fn save(data: &[u8], tool: &str) -> std::io::Result<PathBuf> {
    let folder = temp_dir();
    std::fs::create_dir_all(&folder)?;
    let stamp = timestamp().replace([':', '-'], "");
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_millis()).unwrap_or(0);
    let path = folder.join(format!("{tool}-{stamp}-{nanos:03}.jpg"));
    std::fs::write(&path, data)?;
    Ok(path)
}

/// Checks permissions, asks the OS to show its prompts for missing ones, and says what to do.
fn doctor() -> i32 {
    let platform = platform::current();
    println!("observee {VERSION} on {}", platform.name());
    println!("Permissions go to the app that runs it: {}\n", platform.host_app());
    let checks = platform.checks(true);
    for check in &checks {
        if check.ok {
            println!("✓ {}", check.name);
        } else {
            println!("✗ {}\n  {}", check.name, check.fix);
        }
    }

    println!();
    let screen = Screen::new(platform.display_bounds(), max_edge());
    for display in &screen.displays {
        println!(
            "Display {}{}: {}×{} points, screenshots {}×{}",
            display.number,
            if display.is_main() { " (main)" } else { "" },
            number(display.bounds.width),
            number(display.bounds.height),
            display.image_width(),
            display.image_height()
        );
    }

    println!();
    let file = Policy::config_file();
    match Policy::write_default(&file) {
        Ok(()) => {
            let policy = Policy::load(&file);
            println!("Config: {}", file.display());
            println!(
                "Blocked apps: {}",
                if policy.blocked_apps.is_empty() { "none".into() } else { policy.blocked_apps.join(", ") }
            );
            println!(
                "Action log: {}",
                if policy.audit_log { AuditLog::file().display().to_string() } else { "off".into() }
            );
        }
        Err(error) => println!("Couldn't create the config file: {error}"),
    }
    if checks.iter().all(|check| check.ok) { 0 } else { 1 }
}

pub fn usage() -> String {
    let toolbox = Toolbox::new(platform::current(), false);
    let tools: Vec<String> = toolbox
        .definitions()
        .iter()
        .map(|tool| {
            let mut keys: Vec<&String> =
                tool.properties.as_object().map(|object| object.keys().collect()).unwrap_or_default();
            keys.sort();
            let parameters: Vec<String> = keys
                .into_iter()
                .map(|key| if tool.required.contains(&key.as_str()) { key.clone() } else { format!("[{key}]") })
                .collect();
            format!("  {:<13} {}", tool.name, parameters.join(" "))
        })
        .collect();
    let exe = std::env::current_exe().map(|path| path.display().to_string()).unwrap_or_else(|_| "observee".into());
    format!(
        "observee {VERSION}: eyes and hands for AI agents on any computer.

Usage:
  observee mcp [--read-only]   Run as an MCP server over stdio (for any MCP client)
  observee doctor              Check permissions and displays
  observee <tool> key=value…   Run one tool; images are saved and their path printed

Tools:
{}

Examples:
  observee screenshot
  observee read_ui app=Safari
  observee click ref=e12
  observee type_text text=\"hello\" app=TextEdit submit=true
  observee press_key keys=\"mod+l\" app=Safari

Add to your agent:
  Claude Code   claude mcp add observee --scope user -- {exe} mcp
  Codex         codex mcp add observee -- {exe} mcp
  Others        command \"{exe}\", args [\"mcp\"] in the MCP config",
        tools.join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_key_value_arguments() {
        let arguments = parse(&[
            "x=10".into(),
            "y=2.5".into(),
            "text=hello world".into(),
            "submit=true".into(),
            "region=[1,2,3,4]".into(),
        ])
        .unwrap();
        assert_eq!(
            arguments,
            json!({"x": 10, "y": 2.5, "text": "hello world", "submit": true, "region": [1, 2, 3, 4]})
        );
    }

    #[test]
    fn parses_a_json_object() {
        assert_eq!(parse(&["{\"ref\": \"e3\"}".into()]).unwrap(), json!({"ref": "e3"}));
    }

    #[test]
    fn rejects_bare_words() {
        assert!(parse(&["hello".into()]).is_err());
    }
}
