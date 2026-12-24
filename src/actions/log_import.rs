use std::collections::HashMap;

use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;

use crate::log::import::{ImportedLine, LineKind};
use crate::log::storage::LogSettings;
use crate::models::{Channel, Message, Network};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub imported: usize,
    pub duplicates: usize,
    pub excluded: usize,
}

/// Writes imported lines through the same text log and `messages` / `message_search` rows as live
/// traffic. A line already stored for the channel with the same time, type, sender and body is
/// not written again; identical lines are counted, so a rerun of the same file adds nothing.
pub async fn import_lines(
    settings: &LogSettings,
    network: &Network,
    channel: &Channel,
    lines: &[ImportedLine],
) -> laravel::Result<ImportSummary> {
    let mut summary = ImportSummary::default();
    let mut seen: HashMap<(Timestamp, &'static str, &str, String), i64> = HashMap::new();

    for line in lines {
        if settings.is_excluded(&line.nick) {
            summary.excluded += 1;
            continue;
        }

        let content = stored_content(line);
        let message_type = message_type(line.kind);
        let occurrence = seen
            .entry((line.timestamp, message_type, line.nick.as_str(), content.clone()))
            .or_insert(0);
        *occurrence += 1;
        let stored = count_stored(channel.id, line.timestamp, message_type, &line.nick, &content).await?;
        if stored >= *occurrence {
            summary.duplicates += 1;
            continue;
        }

        let written = settings.write(&network.name, &channel.name, line.timestamp, &line.nick, &content)?;
        let message = create!(Message {
            network_id: network.id,
            channel_id: Some(channel.id),
            message_type: message_type.to_owned(),
            sender_nick: line.nick.clone(),
            sender_ident: None,
            timestamp: line.timestamp,
            log_file_path: written.relative,
            log_file_line: written.line,
            is_outgoing: false,
        })
        .await?;
        crate::actions::search::index_message(message.id, &line.nick, &content).await?;
        summary.imported += 1;
    }

    Ok(summary)
}

/// The body as live traffic stores it: one log line per message, so continuation line breaks
/// become spaces, and an ACTION keeps its CTCP framing inside a PRIVMSG.
fn stored_content(line: &ImportedLine) -> String {
    let text = line.text.replace(['\r', '\n'], " ");
    match line.kind {
        LineKind::Action => format!("\u{1}ACTION {text}\u{1}"),
        LineKind::Privmsg | LineKind::Notice => text,
    }
}

fn message_type(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Notice => "notice",
        LineKind::Privmsg | LineKind::Action => "privmsg",
    }
}

async fn count_stored(
    channel_id: i64,
    timestamp: Timestamp,
    message_type: &str,
    sender_nick: &str,
    content: &str,
) -> laravel::Result<i64> {
    let rows = db::query!(
        "SELECT COUNT(*) AS stored
         FROM messages m
         JOIN message_search s ON s.rowid = m.id
         WHERE m.channel_id = {channel_id}
           AND m.timestamp = {timestamp}
           AND m.message_type = {message_type}
           AND m.sender_nick = {sender_nick}
           AND s.content = {content}"
    )
    .select()
    .await?;

    match rows.first() {
        Some(row) => Ok(row.try_get("stored")?),
        None => Ok(0),
    }
}
