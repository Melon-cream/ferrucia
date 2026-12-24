use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use laravel::time::{Dates, Timestamp};

use crate::config::irc::IrcConfig;

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("the path component `{0}` is not allowed")]
    InvalidComponent(String),
    #[error("the relative log path `{0}` is not allowed")]
    InvalidPath(String),
    #[error("the log timezone `{0}` is invalid: {1}")]
    InvalidTimezone(String, String),
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error(transparent)]
    Log(#[from] LogError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Where and how chat lines are written, independent of any IRC connection.
#[derive(Clone, Debug)]
pub struct LogSettings {
    pub root: PathBuf,
    pub timezone: String,
    pub path_template: String,
    pub excluded_nicks: Vec<String>,
}

pub struct WrittenLine {
    pub relative: String,
    pub line: i64,
}

/// The text log directory: `LOG_DIR`, relative to the application's base path unless absolute.
pub fn log_root(app: &laravel::config::app::App, irc: &IrcConfig) -> PathBuf {
    let path = irc
        .log_dir
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("storage/app/logs");

    let candidate = PathBuf::from(path);
    if candidate.is_absolute() {
        candidate
    } else {
        app.base_path.join(candidate)
    }
}

impl LogSettings {
    pub fn new(root: PathBuf, irc: &IrcConfig) -> Self {
        Self {
            root,
            timezone: irc.log_timezone.clone(),
            path_template: irc.log_path_template.clone(),
            excluded_nicks: parse_excluded_nicks(irc.log_exclude_nicks.as_deref().unwrap_or_default()),
        }
    }

    /// Resolved from configuration alone, without an IRC connection or the IRC manager.
    pub fn from_config(config: &laravel::config::Config) -> Self {
        let irc = config.section::<IrcConfig>();
        Self::new(log_root(&config.app, irc), irc)
    }

    pub fn is_excluded(&self, nick: &str) -> bool {
        is_excluded_nick(&self.excluded_nicks, nick)
    }

    /// Appends one chat line to the day's log of `network`/`channel` and returns its position.
    pub fn write(
        &self,
        network: &str,
        channel: &str,
        timestamp: Timestamp,
        nick: &str,
        content: &str,
    ) -> Result<WrittenLine, WriteError> {
        let date = date_for(timestamp, &self.timezone)?;
        let relative = render_log_path(&self.path_template, network, channel, &date)?;
        let line = format_log_line(timestamp, &self.timezone, nick, content)?;
        let line = append_log_line(&self.root, &relative, &line)?;

        Ok(WrittenLine { relative, line })
    }
}

pub fn sanitize_component(raw: &str) -> Result<String, LogError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(LogError::InvalidComponent(raw.to_owned()));
    }

    let mut sanitized = String::with_capacity(trimmed.len());
    for ch in trimmed.chars().take(120) {
        let mapped = match ch {
            '/' | '\\' | '?' | '%' | '*' | ':' | '|' | '"' | '<' | '>' | '#' | '.' | '{' | '}' => '_',
            c if c.is_control() || c.is_whitespace() => '_',
            c => c,
        };
        sanitized.push(mapped);
    }

    if sanitized.is_empty() {
        return Err(LogError::InvalidComponent(raw.to_owned()));
    }

    Ok(sanitized)
}

pub fn validate_date(date: &str) -> Result<(), LogError> {
    let bytes = date.as_bytes();
    let valid = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..].iter().all(u8::is_ascii_digit);

    if valid {
        Ok(())
    } else {
        Err(LogError::InvalidComponent(date.to_owned()))
    }
}

/// Default relative log path template: one file per channel and month,
/// `{network}/{channel}/{year}/{year}-{month}.log`.
pub const DEFAULT_LOG_PATH_TEMPLATE: &str = "{network}/{channel}/{year}/{year}-{month}.log";

pub fn log_file_path(network: &str, channel: &str, date: &str) -> Result<String, LogError> {
    render_log_path(DEFAULT_LOG_PATH_TEMPLATE, network, channel, date)
}

/// Renders a relative log path from a template with `{network}`, `{channel}`, `{date}`,
/// `{year}`, `{month}` and `{day}` placeholders. Substituted values are sanitized, the template
/// must be relative, and `..` components are rejected (FR-016, FR-018).
pub fn render_log_path(template: &str, network: &str, channel: &str, date: &str) -> Result<String, LogError> {
    validate_date(date)?;
    let template = validate_template(template)?;

    let network = sanitize_component(network)?;
    let channel = sanitize_component(channel)?;
    let year = &date[0..4];
    let month = &date[5..7];
    let day = &date[8..10];

    let mut rendered = String::with_capacity(template.len() + network.len() + channel.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        rendered.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('}') else {
            rendered.push_str(after);
            rest = "";
            break;
        };
        let placeholder = &after[..=end];
        match placeholder {
            "{network}" => rendered.push_str(&network),
            "{channel}" => rendered.push_str(&channel),
            "{date}" => rendered.push_str(date),
            "{year}" => rendered.push_str(year),
            "{month}" => rendered.push_str(month),
            "{day}" => rendered.push_str(day),
            other => {
                return Err(LogError::InvalidPath(format!(
                    "unknown placeholder {other} in template `{template}`"
                )));
            }
        }
        rest = &after[end + 1..];
    }
    rendered.push_str(rest);

    let path = Path::new(&rendered);
    if path.is_absolute() {
        return Err(LogError::InvalidPath(template.to_owned()));
    }
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let Some(text) = part.to_str() else {
                    return Err(LogError::InvalidPath(template.to_owned()));
                };
                if text.is_empty() || text == ".." || text == "." {
                    return Err(LogError::InvalidPath(template.to_owned()));
                }
            }
            _ => return Err(LogError::InvalidPath(template.to_owned())),
        }
    }
    if rendered.ends_with('/') || rendered.is_empty() {
        return Err(LogError::InvalidPath(template.to_owned()));
    }

    Ok(rendered)
}

/// Checks a template without rendering it: non-empty, relative, and no `..` or empty components.
pub fn validate_template(template: &str) -> Result<&str, LogError> {
    let trimmed = template.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains('\\') {
        return Err(LogError::InvalidPath(template.to_owned()));
    }
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => {
                let Some(text) = part.to_str() else {
                    return Err(LogError::InvalidPath(template.to_owned()));
                };
                if text == ".." || text == "." {
                    return Err(LogError::InvalidPath(template.to_owned()));
                }
            }
            _ => return Err(LogError::InvalidPath(template.to_owned())),
        }
    }

    Ok(trimmed)
}

/// Parses the comma-separated `LOG_EXCLUDE_NICKS` value into lowercase nick names whose
/// messages are kept out of the normal log (FR-023).
pub fn parse_excluded_nicks(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|nick| nick.trim().to_ascii_lowercase())
        .filter(|nick| !nick.is_empty())
        .collect()
}

pub fn is_excluded_nick(excluded: &[String], nick: &str) -> bool {
    excluded.iter().any(|candidate| candidate.eq_ignore_ascii_case(nick.trim()))
}

pub fn resolve_log_path(root: &Path, relative: &str) -> Result<PathBuf, LogError> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err(LogError::InvalidPath(relative.to_owned()));
    }

    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let Some(text) = part.to_str() else {
                    return Err(LogError::InvalidPath(relative.to_owned()));
                };
                if text == ".." || text == "." || text.is_empty() {
                    return Err(LogError::InvalidPath(relative.to_owned()));
                }
                safe.push(part);
            }
            _ => return Err(LogError::InvalidPath(relative.to_owned())),
        }
    }

    if safe.as_os_str().is_empty() {
        return Err(LogError::InvalidPath(relative.to_owned()));
    }

    Ok(root.join(safe))
}

pub fn format_log_line(timestamp: Timestamp, timezone: &str, nick: &str, text: &str) -> Result<String, LogError> {
    let zdt = local_time(timestamp, timezone)?;
    let stamp = zdt.format("%Y-%m-%d %H:%M:%S");
    let nick = sanitize_line_text(nick);
    let text = sanitize_line_text(text);

    Ok(format!("[{stamp}] <{nick}> {text}"))
}

pub fn date_for(timestamp: Timestamp, timezone: &str) -> Result<String, LogError> {
    let zdt = local_time(timestamp, timezone)?;

    Ok(zdt.format("%Y-%m-%d"))
}

pub fn append_log_line(root: &Path, relative: &str, line: &str) -> io::Result<i64> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let path = resolve_log_path(root, relative).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let existing = match fs::read(&path) {
        Ok(bytes) => bytes.iter().filter(|byte| **byte == b'\n').count(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };

    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(file, "{line}")?;
    file.flush()?;

    Ok((existing + 1) as i64)
}

pub fn read_log_lines(root: &Path, relative: &str) -> io::Result<Vec<String>> {
    let path = resolve_log_path(root, relative).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    let text = fs::read_to_string(path)?;

    Ok(text.lines().map(str::to_owned).collect())
}

pub fn extract_content(line: &str) -> String {
    let Some((_, after_stamp)) = line.split_once("] <") else {
        return String::new();
    };

    match after_stamp.split_once("> ") {
        Some((_, content)) => content.to_owned(),
        None => String::new(),
    }
}

fn local_time(timestamp: Timestamp, timezone: &str) -> Result<laravel::time::ZonedDateTime, LogError> {
    let tz = laravel::time::tz::TimeZone::get(timezone)
        .map_err(|error| LogError::InvalidTimezone(timezone.to_owned(), error.to_string()))?;

    Ok(timestamp.to_zoned_datetime(tz))
}

fn sanitize_line_text(text: &str) -> String {
    text.replace('\r', " ").replace('\n', " ")
}
