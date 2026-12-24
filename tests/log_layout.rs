use std::path::PathBuf;

use app::config::irc::IrcConfig;
use app::log::storage::{DEFAULT_LOG_PATH_TEMPLATE, LogSettings};
use app::models::{Channel, Message, Network};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

const TOKEN: &str = "test-token";

fn log_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ferrucia-log-layout-{}-{name}", std::process::id()))
}

/// Each test writes under its own network directory, so it can start from an empty one.
fn fresh(settings: &LogSettings, network: &str) -> LogSettings {
    let _ = std::fs::remove_dir_all(settings.root.join(network));
    settings.clone()
}

fn default_layout() -> Application {
    app::testing::configure()
        .with_env("LOG_DIR", log_dir("default").display().to_string())
        .with_env("LOG_PATH_TEMPLATE", "")
        .with_env("LOG_TIMEZONE", "UTC")
        .with_env("LOG_EXCLUDE_NICKS", "")
        .create()
}

fn daily_layout() -> Application {
    app::testing::configure()
        .with_env("LOG_DIR", log_dir("daily").display().to_string())
        .with_env("LOG_PATH_TEMPLATE", "{network}/{channel}/{date}.log")
        .with_env("LOG_TIMEZONE", "UTC")
        .with_env("LOG_EXCLUDE_NICKS", "")
        .create()
}

fn at(stamp: &str) -> Timestamp {
    stamp.parse().expect("timestamp")
}

#[laravel::test(app = default_layout)]
async fn the_default_layout_is_one_file_per_channel_and_month(app: Application) -> laravel::Result<()> {
    let config = app.config().section::<IrcConfig>();
    assert_eq!(config.log_path_template, DEFAULT_LOG_PATH_TEMPLATE);
    assert_eq!(DEFAULT_LOG_PATH_TEMPLATE, "{network}/{channel}/{year}/{year}-{month}.log");

    let settings = fresh(&LogSettings::from_config(app.config()), "libera");
    let first = settings.write("libera", "#rust", at("2026-12-01T00:00:00Z"), "alice", "first")?;
    let second = settings.write("libera", "#rust", at("2026-12-31T12:00:00Z"), "bob", "second")?;
    let next = settings.write("libera", "#rust", at("2027-01-15T12:00:00Z"), "carol", "next")?;

    assert_eq!(first.relative, "libera/_rust/2026/2026-12.log");
    assert_eq!((second.relative.as_str(), second.line), ("libera/_rust/2026/2026-12.log", 2));
    assert_eq!((next.relative.as_str(), next.line), ("libera/_rust/2027/2027-01.log", 1));

    Ok(())
}

#[laravel::test(app = daily_layout)]
async fn an_explicit_template_wins_over_the_default(app: Application) -> laravel::Result<()> {
    assert_eq!(app.config().section::<IrcConfig>().log_path_template, "{network}/{channel}/{date}.log");

    let written = fresh(&LogSettings::from_config(app.config()), "libera").write(
        "libera",
        "#rust",
        at("2026-12-01T12:00:00Z"),
        "alice",
        "daily",
    )?;
    assert_eq!(written.relative, "libera/_rust/2026-12-01.log");

    Ok(())
}

#[laravel::test(app = default_layout)]
async fn rows_written_under_the_daily_layout_still_read_back(app: Application) -> laravel::Result<()> {
    let network = create!(Network {
        name: "layoutnet",
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await?;
    let channel = create!(Channel { network_id: network.id, name: "#layout", joined: true }).await?;
    let settings = fresh(&LogSettings::from_config(app.config()), "layoutnet");

    let old_relative = "layoutnet/_layout/2026-11-30.log";
    let old_path = settings.root.join(old_relative);
    std::fs::create_dir_all(old_path.parent().expect("parent"))?;
    std::fs::write(&old_path, "[2026-11-30 09:00:00] <alice> from the daily file\n")?;
    create!(Message {
        network_id: network.id,
        channel_id: Some(channel.id),
        message_type: "privmsg",
        sender_nick: "alice",
        timestamp: at("2026-11-30T00:00:00Z"),
        log_file_path: old_relative,
        log_file_line: 1,
    })
    .await?;

    let new_stamp = at("2026-12-01T00:00:00Z");
    let written = settings.write(&network.name, &channel.name, new_stamp, "bob", "from the monthly file")?;
    assert_eq!(written.relative, "layoutnet/_layout/2026/2026-12.log");
    create!(Message {
        network_id: network.id,
        channel_id: Some(channel.id),
        message_type: "privmsg",
        sender_nick: "bob",
        timestamp: new_stamp,
        log_file_path: written.relative,
        log_file_line: written.line,
    })
    .await?;

    let response = app.get(&format!("/api/channels/{}/messages", channel.id)).token(TOKEN).await;
    response.assert_ok();
    let body = response.json();
    let contents: Vec<&str> = body["data"]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| message["content"].as_str().expect("content"))
        .collect();
    assert_eq!(contents, ["from the daily file", "from the monthly file"]);
    assert!(old_path.exists(), "the daily file is left in place");

    Ok(())
}
