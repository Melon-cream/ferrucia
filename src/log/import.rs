use std::path::{Component, Path};
use std::str::FromStr;

use laravel::time::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    TheLounge,
    Custom,
}

impl FromStr for LogFormat {
    type Err = ImportError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "thelounge" => Ok(Self::TheLounge),
            "custom" => Ok(Self::Custom),
            other => Err(ImportError::UnknownFormat(other.to_owned())),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Privmsg,
    Notice,
    Action,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportedLine {
    pub timestamp: Timestamp,
    pub kind: LineKind,
    pub nick: String,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    #[error("unknown log format `{0}` (expected thelounge or custom)")]
    UnknownFormat(String),
    #[error("the custom log format is not implemented yet")]
    CustomNotImplemented,
}

/// Why a line of an imported file was not turned into a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// A `***` line: join, part, quit, kick, mode, nick, topic or chghost.
    Event,
    /// A `| ` continuation with no message before it.
    OrphanContinuation,
    /// No readable timestamp or body.
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedLine {
    pub line_number: usize,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedFile {
    pub messages: Vec<ImportedLine>,
    pub skipped: Vec<SkippedLine>,
}

/// `Ok(None)` means the line is not a chat message (join, part, topic, continuation, ...) or is not
/// recognised. Multi-line messages need [`parse_file`].
pub fn parse_line(format: LogFormat, line: &str) -> Result<Option<ImportedLine>, ImportError> {
    match format {
        LogFormat::TheLounge => Ok(match classify_thelounge(line) {
            TheLoungeLine::Message(message) => Some(message),
            _ => None,
        }),
        LogFormat::Custom => Err(ImportError::CustomNotImplemented),
    }
}

/// Parses a whole log file. Continuation lines are joined to the message before them with `\n`.
/// Blank lines are ignored; every other line that is not a message is reported in `skipped`.
pub fn parse_file(format: LogFormat, text: &str) -> Result<ParsedFile, ImportError> {
    if format == LogFormat::Custom {
        return Err(ImportError::CustomNotImplemented);
    }

    let mut parsed = ParsedFile::default();
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        let reason = match classify_thelounge(line) {
            TheLoungeLine::Message(message) => {
                parsed.messages.push(message);
                continue;
            }
            TheLoungeLine::Continuation(rest) => match parsed.messages.last_mut() {
                Some(previous) => {
                    previous.text.push('\n');
                    previous.text.push_str(rest);
                    continue;
                }
                None => SkipReason::OrphanContinuation,
            },
            TheLoungeLine::Event => SkipReason::Event,
            TheLoungeLine::Blank => continue,
            TheLoungeLine::Unreadable => SkipReason::Unreadable,
        };
        parsed.skipped.push(SkippedLine { line_number, reason });
    }

    Ok(parsed)
}

enum TheLoungeLine<'a> {
    Message(ImportedLine),
    Continuation(&'a str),
    Event,
    Blank,
    Unreadable,
}

// The Lounge text logs: `[<stamp>] <@nick> text`, `* nick text`, `-nick- text`, `*** event` and
// `| continuation`. The stamp is ISO 8601 UTC, or `YYYY-MM-DD HH:mm:ss` (UTC) in older logs.
fn classify_thelounge(line: &str) -> TheLoungeLine<'_> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.trim().is_empty() {
        return TheLoungeLine::Blank;
    }
    let Some((stamp, body)) = line.strip_prefix('[').and_then(|rest| rest.split_once("] ")) else {
        return TheLoungeLine::Unreadable;
    };
    let Some(timestamp) = parse_stamp(stamp) else {
        return TheLoungeLine::Unreadable;
    };

    if body.starts_with("***") {
        return TheLoungeLine::Event;
    }
    if let Some(rest) = body.strip_prefix('|') {
        return TheLoungeLine::Continuation(rest.strip_prefix(' ').unwrap_or(rest));
    }

    match parse_body(body) {
        Some((kind, nick, text)) => TheLoungeLine::Message(ImportedLine {
            timestamp,
            kind,
            nick: nick.to_owned(),
            text: text.to_owned(),
        }),
        None => TheLoungeLine::Unreadable,
    }
}

fn parse_body(body: &str) -> Option<(LineKind, &str, &str)> {
    let (kind, nick, text) = if let Some(rest) = body.strip_prefix('<') {
        let (nick, text) = rest.split_once('>')?;
        (LineKind::Privmsg, nick, text.strip_prefix(' ').unwrap_or(text))
    } else if let Some(rest) = body.strip_prefix("* ") {
        let (nick, text) = rest.split_once(' ').unwrap_or((rest, ""));
        (LineKind::Action, nick, text)
    } else if let Some(rest) = body.strip_prefix('-') {
        let (nick, text) = rest
            .split_once("- ")
            .or_else(|| rest.strip_suffix('-').map(|nick| (nick, "")))?;
        (LineKind::Notice, nick, text)
    } else {
        return None;
    };

    let nick = nick.trim_start_matches(['~', '&', '@', '%', '+']);
    if nick.is_empty() || nick.contains(' ') {
        return None;
    }

    Some((kind, nick, text))
}

fn parse_stamp(stamp: &str) -> Option<Timestamp> {
    if let Ok(timestamp) = stamp.parse::<Timestamp>() {
        return Some(timestamp);
    }

    let bytes = stamp.as_bytes();
    let legacy = bytes.len() == 19
        && bytes[10] == b' '
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes.iter().enumerate().all(|(index, byte)| {
            matches!(index, 4 | 7 | 10 | 13 | 16) || byte.is_ascii_digit()
        })
        && bytes[4] == b'-'
        && bytes[7] == b'-';
    if !legacy {
        return None;
    }

    format!("{}T{}Z", &stamp[..10], &stamp[11..]).parse().ok()
}

/// Which channel a log file found under an import directory belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChannel {
    Channel(String),
    /// Inside a `#channel` directory, or named like a month, but not `<#channel>/<YYYY>/<YYYY-MM>.log`.
    LayoutMismatch,
    /// The path is not UTF-8 or the file has no name before `.log`.
    Unnamed,
}

/// Resolves the channel of a `.log` file from its path relative to the import directory:
/// `<#channel>/<YYYY>/<YYYY-MM>.log` (monthly files, any directories above the channel) or
/// `<channel>.log` (one file per channel). Directory names above the channel are never read.
pub fn channel_for_log_file(relative: &Path) -> FileChannel {
    let parts: Option<Vec<&str>> = relative
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    let Some(parts) = parts else {
        return FileChannel::Unnamed;
    };
    let Some((file, dirs)) = parts.split_last() else {
        return FileChannel::Unnamed;
    };
    let Some(stem) = file.strip_suffix(".log").filter(|stem| !stem.is_empty()) else {
        return FileChannel::Unnamed;
    };

    if let [.., channel, year] = dirs
        && channel.starts_with('#')
        && is_month_of(stem, year)
    {
        return FileChannel::Channel((*channel).to_owned());
    }
    if dirs.iter().any(|dir| dir.starts_with('#')) || is_month(stem) {
        return FileChannel::LayoutMismatch;
    }

    FileChannel::Channel(stem.to_owned())
}

fn is_month(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().chain(&bytes[5..]).all(u8::is_ascii_digit)
        && matches!(&stem[5..], "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12")
}

fn is_month_of(stem: &str, year: &str) -> bool {
    is_month(stem) && year.len() == 4 && stem.starts_with(year) && year.bytes().all(|byte| byte.is_ascii_digit())
}
