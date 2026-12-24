use laravel::db;
use laravel::time::Timestamp;

/// A message discovered through the FTS5 index. `content` is the log body (or a snippet/highlight
/// of it) and `log_file_path` / `log_file_line` point at the authoritative text log.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub message_id: i64,
    pub network_id: i64,
    pub channel_id: Option<i64>,
    pub channel_name: Option<String>,
    pub sender: String,
    pub content: String,
    pub timestamp: Option<Timestamp>,
    pub log_file_path: Option<String>,
    pub log_file_line: Option<i64>,
}

pub struct SearchQuery {
    pub q: String,
    pub network_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub limit: i64,
}

/// Converts the user's query into an FTS5 MATCH expression.
///
/// The trigram tokenizer indexes substrings of 3 or more characters, so shorter terms cannot be
/// served by the FTS5 index; `is_short_query` reports those for the LIKE fallback.
pub fn fts_expression(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.chars().count() < 3 {
        return None;
    }

    let escaped = trimmed.replace('"', "\"\"");
    Some(format!("\"{escaped}\""))
}

pub fn is_short_query(query: &str) -> bool {
    let trimmed = query.trim();
    !trimmed.is_empty() && trimmed.chars().count() < 3
}

/// Indexes one message body into `message_search`, keyed by the `messages.id` rowid.
pub async fn index_message(message_id: i64, sender_nick: &str, content: &str) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO message_search (rowid, sender_nick, content) VALUES ({message_id}, {sender_nick}, {content})"
    )
    .insert()
    .await?;

    Ok(())
}

/// Runs an FTS5 MATCH joined against `messages`, newest first, limited to 100 rows. Falls back to
/// a LIKE scan on `message_search.content` for queries shorter than 3 characters.
pub async fn search(query: &SearchQuery) -> laravel::Result<Vec<SearchHit>> {
    let limit = query.limit.clamp(1, 100);

    if let Some(expression) = fts_expression(&query.q) {
        let rows = db::query!(
            "SELECT m.id AS message_id, m.network_id, m.channel_id, c.name AS channel_name,
                    m.sender_nick, m.timestamp, m.log_file_path, m.log_file_line,
                    snippet(message_search, 1, '<mark>', '</mark>', '...', 16) AS snippet
             FROM message_search
             JOIN messages m ON m.id = message_search.rowid
             LEFT JOIN channels c ON c.id = m.channel_id
             WHERE message_search MATCH {expression}
               AND ({query.network_id} IS NULL OR m.network_id = {query.network_id})
               AND ({query.channel_id} IS NULL OR m.channel_id = {query.channel_id})
             ORDER BY m.timestamp DESC, m.id DESC
             LIMIT {limit}"
        )
        .select()
        .await?;

        let mut hits = Vec::with_capacity(rows.len());
        for row in rows {
            hits.push(SearchHit {
                message_id: row.try_get("message_id")?,
                network_id: row.try_get("network_id")?,
                channel_id: row.try_get("channel_id")?,
                channel_name: row.try_get("channel_name")?,
                sender: row.try_get("sender_nick")?,
                content: row.try_get("snippet")?,
                timestamp: row.try_get("timestamp")?,
                log_file_path: row.try_get("log_file_path")?,
                log_file_line: row.try_get("log_file_line")?,
            });
        }

        return Ok(hits);
    }

    let trimmed = query.q.trim();
    if is_short_query(trimmed) {
        let pattern = format!("%{}%", escape_like(trimmed));
        let rows = db::query!(
            "SELECT m.id AS message_id, m.network_id, m.channel_id, c.name AS channel_name,
                    m.sender_nick, m.timestamp, m.log_file_path, m.log_file_line,
                    substr(message_search.content, 1, 200) AS excerpt
             FROM message_search
             JOIN messages m ON m.id = message_search.rowid
             LEFT JOIN channels c ON c.id = m.channel_id
             WHERE (message_search.content LIKE {pattern} ESCAPE '!'
                 OR message_search.sender_nick LIKE {pattern} ESCAPE '!')
               AND ({query.network_id} IS NULL OR m.network_id = {query.network_id})
               AND ({query.channel_id} IS NULL OR m.channel_id = {query.channel_id})
             ORDER BY m.timestamp DESC, m.id DESC
             LIMIT {limit}"
        )
        .select()
        .await?;

        let mut hits = Vec::with_capacity(rows.len());
        for row in rows {
            hits.push(SearchHit {
                message_id: row.try_get("message_id")?,
                network_id: row.try_get("network_id")?,
                channel_id: row.try_get("channel_id")?,
                channel_name: row.try_get("channel_name")?,
                sender: row.try_get("sender_nick")?,
                content: row.try_get("excerpt")?,
                timestamp: row.try_get("timestamp")?,
                log_file_path: row.try_get("log_file_path")?,
                log_file_line: row.try_get("log_file_line")?,
            });
        }

        return Ok(hits);
    }

    Ok(Vec::new())
}

fn escape_like(value: &str) -> String {
    value
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_")
}
