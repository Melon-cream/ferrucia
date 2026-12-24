use crate::log::storage;
use crate::models::{Channel, Message};
use crate::services::irc_manager::IrcManager;

pub struct RecentMessage {
    pub id: Option<i64>,
    pub sender: String,
    pub content: String,
    pub message_type: String,
    pub timestamp: String,
    pub is_outgoing: bool,
}

pub const DEFAULT_HISTORY_LIMIT: u64 = 200;
pub const MAX_HISTORY_LIMIT: u64 = 500;

/// The newest `limit` messages of the channel, oldest first. With `before`, only messages older
/// than that one in the `(timestamp, id)` order the history is sorted by.
pub async fn recent_messages(
    manager: &IrcManager,
    channel: &Channel,
    limit: u64,
    before: Option<&Message>,
) -> laravel::Result<Vec<RecentMessage>> {
    let mut query = Message::query().filter(Message::channel_id.eq(channel.id));
    if let Some(cursor) = before {
        query = query.filter(
            Message::timestamp.lt(cursor.timestamp)
                | (Message::timestamp.eq(cursor.timestamp) & Message::id.lt(cursor.id)),
        );
    }
    let rows = query
        .order_by(Message::timestamp.desc())
        .order_by(Message::id.desc())
        .limit(limit)
        .get()
        .await?;

    let log_root = manager.log_root();
    let mut cache: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut messages = Vec::with_capacity(rows.len());

    for row in rows.into_iter().rev() {
        let lines = match cache.get(&row.log_file_path) {
            Some(lines) => lines.clone(),
            None => {
                let loaded = storage::read_log_lines(&log_root, &row.log_file_path).unwrap_or_default();
                cache.insert(row.log_file_path.clone(), loaded.clone());
                loaded
            }
        };

        let content = usize::try_from(row.log_file_line.saturating_sub(1))
            .ok()
            .and_then(|index| lines.get(index))
            .map(|line| storage::extract_content(line))
            .unwrap_or_default();

        messages.push(RecentMessage {
            id: Some(row.id),
            sender: row.sender_nick,
            content,
            message_type: row.message_type,
            timestamp: row.timestamp.to_string(),
            is_outgoing: row.is_outgoing,
        });
    }

    Ok(messages)
}
