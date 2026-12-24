use std::time::{Duration, Instant};

use app::actions::search::{self, SearchQuery};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

#[test]
fn fts_expression_quotes_and_rejects_short_queries() {
    assert_eq!(search::fts_expression("needle"), Some("\"needle\"".to_owned()));
    assert_eq!(search::fts_expression("need le"), Some("\"need le\"".to_owned()));
    assert_eq!(
        search::fts_expression("say \"hi\""),
        Some("\"say \"\"hi\"\"\"".to_owned())
    );
    assert_eq!(search::fts_expression("ne"), None);
    assert_eq!(search::fts_expression("  "), None);

    assert!(search::is_short_query("ne"));
    assert!(!search::is_short_query("needle"));
    assert!(!search::is_short_query("  "));
}

struct FixtureRow {
    id: i64,
    network_id: i64,
    channel_id: i64,
    message_type: String,
    sender_nick: String,
    timestamp: Timestamp,
    log_file_path: String,
    log_file_line: i64,
    is_outgoing: bool,
    content: String,
}

fn timestamp_at(offset_seconds: i64) -> Timestamp {
    Timestamp::from_second(1_766_000_000 + offset_seconds).expect("timestamp")
}

async fn seed_network_and_channel() -> laravel::Result<(i64, i64)> {
    let network_id: i64 = db::query!(
        "INSERT INTO networks (name, server_host, server_port, use_tls, encoding, nickname)
         VALUES ('localtest', 'ergo', 6667, 0, 'utf-8', 'webtest') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("network id");

    let channel_id: i64 = db::query!(
        "INSERT INTO channels (network_id, name, joined) VALUES ({network_id}, '#search', 1) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("channel id");

    Ok((network_id, channel_id))
}

async fn seed_message(
    id: i64,
    network_id: i64,
    channel_id: i64,
    sender: &str,
    content: &str,
) -> laravel::Result<()> {
    let timestamp = timestamp_at(0);
    db::query!(
        "INSERT INTO messages (id, network_id, channel_id, message_type, sender_nick, timestamp, log_file_path, log_file_line, is_outgoing)
         VALUES ({id}, {network_id}, {channel_id}, 'privmsg', {sender}, {timestamp}, 'localtest/_search/2026-12-19.log', 1, 0)"
    )
    .insert()
    .await?;

    search::index_message(id, sender, content).await?;

    Ok(())
}

#[laravel::test]
async fn search_finds_messages_and_returns_log_positions(_app: Application) -> laravel::Result<()> {
    let (network_id, channel_id) = seed_network_and_channel().await?;
    let timestamp = timestamp_at(0);
    db::query!(
        "INSERT INTO messages (id, network_id, channel_id, message_type, sender_nick, timestamp, log_file_path, log_file_line, is_outgoing)
         VALUES (101, {network_id}, {channel_id}, 'privmsg', 'alice', {timestamp}, 'localtest/_search/2026-12-19.log', 7, 0)"
    )
    .insert()
    .await?;
    search::index_message(101, "alice", "hello needle world").await?;

    let hits = search::search(&SearchQuery {
        q: "needle".into(),
        network_id: None,
        channel_id: None,
        limit: 100,
    })
    .await?;

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].message_id, 101);
    assert_eq!(hits[0].sender, "alice");
    assert_eq!(hits[0].channel_name.as_deref(), Some("#search"));
    assert_eq!(hits[0].log_file_path.as_deref(), Some("localtest/_search/2026-12-19.log"));
    assert_eq!(hits[0].log_file_line, Some(7));

    Ok(())
}

#[laravel::test]
async fn search_filters_by_network_and_channel(_app: Application) -> laravel::Result<()> {
    let (network_id, channel_id) = seed_network_and_channel().await?;
    seed_message(102, network_id, channel_id, "alice", "shared phrase here").await?;

    let other_network: i64 = db::query!(
        "INSERT INTO networks (name, server_host, server_port, use_tls, encoding, nickname)
         VALUES ('other', 'ergo', 6667, 0, 'utf-8', 'webtest') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("network id");
    let other_channel: i64 = db::query!(
        "INSERT INTO channels (network_id, name, joined) VALUES ({other_network}, '#other', 1) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("channel id");
    seed_message(103, other_network, other_channel, "bob", "shared phrase here").await?;

    let all = search::search(&SearchQuery {
        q: "shared phrase".into(),
        network_id: None,
        channel_id: None,
        limit: 100,
    })
    .await?;
    assert_eq!(all.len(), 2);

    let by_network = search::search(&SearchQuery {
        q: "shared phrase".into(),
        network_id: Some(network_id),
        channel_id: None,
        limit: 100,
    })
    .await?;
    assert_eq!(by_network.len(), 1);
    assert_eq!(by_network[0].message_id, 102);

    let by_channel = search::search(&SearchQuery {
        q: "shared phrase".into(),
        network_id: None,
        channel_id: Some(other_channel),
        limit: 100,
    })
    .await?;
    assert_eq!(by_channel.len(), 1);
    assert_eq!(by_channel[0].message_id, 103);

    Ok(())
}

#[laravel::test]
async fn search_endpoint_requires_token_and_query(app: Application) -> laravel::Result<()> {
    app.get("/api/search?q=needle")
        .await
        .assert_unauthorized()
        .assert_json_path("success", false);

    app.get("/api/search")
        .token("test-token")
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "VALIDATION_ERROR");

    app.get("/api/search?q=needle")
        .token("test-token")
        .await
        .assert_ok()
        .assert_json_path("success", true)
        .assert_json_path("data.results", json!([]));

    Ok(())
}

#[laravel::test]
async fn search_endpoint_short_query_uses_substring_scan(app: Application) -> laravel::Result<()> {
    let (network_id, channel_id) = seed_network_and_channel().await?;
    seed_message(201, network_id, channel_id, "alice", "hello needle world").await?;

    app.get("/api/search?q=ne")
        .token("test-token")
        .await
        .assert_ok()
        .assert_json_path("data.fuzzy", false)
        .assert_json_path("data.count", 1);

    app.get("/api/search?q=needle")
        .token("test-token")
        .await
        .assert_ok()
        .assert_json_path("data.fuzzy", true)
        .assert_json_path("data.count", 1)
        .assert_json_path("data.results.0.channel", "#search")
        .assert_json_path("data.results.0.log_file_line", 1);

    Ok(())
}

#[laravel::test]
async fn search_scales_to_hundred_thousand_messages_under_one_second(_app: Application) -> laravel::Result<()> {
    let (network_id, channel_id) = seed_network_and_channel().await?;

    let total = 100_000usize;
    let timestamp = timestamp_at(0);
    let mut rows = Vec::with_capacity(total);
    for index in 0..total {
        let content = if index == total - 1 {
            "the append needle marker is here".to_owned()
        } else {
            format!("message number {index} common filler text")
        };
        rows.push(FixtureRow {
            id: index as i64 + 1,
            network_id,
            channel_id,
            message_type: "privmsg".to_owned(),
            sender_nick: format!("user{}", index % 50),
            timestamp,
            log_file_path: "localtest/_search/2026-12-19.log".to_owned(),
            log_file_line: index as i64 + 1,
            is_outgoing: false,
            content,
        });
    }

    db::transaction(async |tx| {
        for chunk in rows.chunks(500) {
            db::query!(
                tx,
                "INSERT INTO messages (id, network_id, channel_id, message_type, sender_nick, timestamp, log_file_path, log_file_line, is_outgoing)
                 VALUES {...chunk(id, network_id, channel_id, message_type, sender_nick, timestamp, log_file_path, log_file_line, is_outgoing)}"
            )
            .insert()
            .await?;

            db::query!(
                tx,
                "INSERT INTO message_search (rowid, sender_nick, content)
                 VALUES {...chunk(id, sender_nick, content)}"
            )
            .insert()
            .await?;
        }

        Ok::<(), laravel::Error>(())
    })
    .await?;

    let started = Instant::now();
    let hits = search::search(&SearchQuery {
        q: "needle marker".into(),
        network_id: None,
        channel_id: None,
        limit: 100,
    })
    .await?;
    let elapsed = started.elapsed();

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].message_id, total as i64);
    assert!(elapsed < Duration::from_secs(1), "FTS search took {elapsed:?}");

    Ok(())
}
