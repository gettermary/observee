use std::fmt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// An error the agent reads. It should say what went wrong and what to do about it.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolError(pub String);

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

impl From<std::io::Error> for ToolError {
    fn from(error: std::io::Error) -> Self {
        ToolError(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, ToolError>;

pub fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(ToolError(message.into()))
}

pub fn sleep_ms(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

/// `"text"`, cut to `limit` characters.
pub fn quoted(text: &str, limit: usize) -> String {
    if text.chars().count() > limit {
        format!("\"{}…\"", text.chars().take(limit).collect::<String>())
    } else {
        format!("\"{text}\"")
    }
}

/// Whole numbers without a decimal point, others with one.
pub fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 { format!("{}", value as i64) } else { format!("{value:.1}") }
}

/// Runs a program and returns its exit status and combined output. Its stdin is closed, so it
/// can't read the MCP messages on ours.
pub fn run(program: &str, arguments: &[&str]) -> Result<(i32, String)> {
    let output = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| ToolError(format!("Couldn't run {program}: {error}")))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok((output.status.code().unwrap_or(-1), text.trim().to_string()))
}

/// Diagnostics go to stderr, because stdout carries MCP messages.
pub fn log(message: &str) {
    eprintln!("observee: {message}");
}

pub fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("observee")
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The current UTC time as RFC 3339, e.g. 2026-10-02T09:15:00Z.
pub fn timestamp() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_cuts() {
        assert_eq!(quoted("hi", 10), "\"hi\"");
        assert_eq!(quoted("abcdef", 3), "\"abc…\"");
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(number(12.0), "12");
        assert_eq!(number(-3.25), "-3.2");
    }

    #[test]
    fn timestamps_look_right() {
        let stamp = timestamp();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.starts_with("20"));
        assert!(stamp.ends_with('Z'));
    }
}
