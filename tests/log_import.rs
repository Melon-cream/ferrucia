use app::actions::search::{self, SearchQuery};
use app::log::import::{
    FileChannel, ImportError, LineKind, LogFormat, SkipReason, SkippedLine, channel_for_log_file, parse_file,
    parse_line,
};
use app::log::storage;
use app::models::{Channel, Message, Network};
use app::services::irc_manager::IrcManager;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

fn at(stamp: &str) -> Timestamp {
    stamp.parse().expect("timestamp")
}

#[test]
fn formats_are_selected_by_name() {
    assert_eq!("thelounge".parse::<LogFormat>(), Ok(LogFormat::TheLounge));
    assert_eq!("custom".parse::<LogFormat>(), Ok(LogFormat::Custom));
    assert_eq!("csv".parse::<LogFormat>(), Err(ImportError::UnknownFormat("csv".to_owned())));
}

#[test]
fn the_lounge_messages_notices_and_actions_are_parsed() {
    let message = parse_line(LogFormat::TheLounge, "[2021-01-24T19:51:26.123Z] <@alice> hello > world")
        .expect("supported")
        .expect("message");
    assert_eq!(message.timestamp, at("2021-01-24T19:51:26.123Z"));
    assert_eq!(message.kind, LineKind::Privmsg);
    assert_eq!(message.nick, "alice");
    assert_eq!(message.text, "hello > world");

    let notice = parse_line(LogFormat::TheLounge, "[2021-01-24T19:52:00.000Z] -Nick-Serv- please identify")
        .expect("supported")
        .expect("notice");
    assert_eq!(notice.kind, LineKind::Notice);
    assert_eq!(notice.nick, "Nick-Serv");
    assert_eq!(notice.text, "please identify");

    let action = parse_line(LogFormat::TheLounge, "[2021-01-24T19:53:00.000Z] * bob waves")
        .expect("supported")
        .expect("action");
    assert_eq!(action.kind, LineKind::Action);
    assert_eq!(action.nick, "bob");
    assert_eq!(action.text, "waves");

    let empty = parse_line(LogFormat::TheLounge, "[2021-01-24T19:54:00.000Z] <carol>")
        .expect("supported")
        .expect("empty message");
    assert_eq!(empty.text, "");
}

#[test]
fn the_lounge_events_and_malformed_lines_are_skipped() {
    for line in [
        "[2021-01-24T19:51:26.123Z] *** alice (~a@host) joined",
        "[2021-01-24T19:51:26.123Z] *** bob changed nick to bobby",
        "[not-a-time] <alice> hi",
        "<alice> no timestamp",
        "",
    ] {
        assert_eq!(parse_line(LogFormat::TheLounge, line), Ok(None), "{line}");
    }
}

#[test]
fn the_custom_format_reports_that_it_is_not_implemented() {
    assert_eq!(
        parse_line(LogFormat::Custom, "anything"),
        Err(ImportError::CustomNotImplemented)
    );
}

#[test]
fn the_lounge_old_style_stamps_are_read_as_utc() {
    let message = parse_line(LogFormat::TheLounge, "[2015-06-01 08:09:10] <+dave> old style")
        .expect("supported")
        .expect("message");
    assert_eq!(message.timestamp, at("2015-06-01T08:09:10Z"));
    assert_eq!(message.nick, "dave");
    assert_eq!(message.text, "old style");

    for line in ["[2015-06-01 8:09:10] <dave> hi", "[2015-06-01T08:09:10] <dave> no offset"] {
        assert_eq!(parse_line(LogFormat::TheLounge, line), Ok(None), "{line}");
    }
}

#[test]
fn the_lounge_files_join_continuations_and_report_skipped_lines() {
    let text = "\
[2021-01-24T19:50:00.000Z] | orphan continuation\r
[2021-01-24T19:51:26.123Z] <@alice> first line\r
[2021-01-24T19:51:26.123Z] | second line
[2021-01-24T19:51:26.123Z] |
[2021-01-24T19:51:27.000Z] *** bob (~b@host) joined
[2021-01-24T19:51:28.000Z] * bob
garbage

[2015-06-01 08:09:10] -NickServ- hello
";
    let parsed = parse_file(LogFormat::TheLounge, text).expect("supported");

    assert_eq!(parsed.messages.len(), 3);
    assert_eq!(parsed.messages[0].nick, "alice");
    assert_eq!(parsed.messages[0].text, "first line\nsecond line\n");
    assert_eq!(parsed.messages[1].kind, LineKind::Action);
    assert_eq!(parsed.messages[1].text, "");
    assert_eq!(parsed.messages[2].kind, LineKind::Notice);
    assert_eq!(parsed.messages[2].timestamp, at("2015-06-01T08:09:10Z"));

    assert_eq!(
        parsed.skipped,
        vec![
            SkippedLine { line_number: 1, reason: SkipReason::OrphanContinuation },
            SkippedLine { line_number: 5, reason: SkipReason::Event },
            SkippedLine { line_number: 7, reason: SkipReason::Unreadable },
        ]
    );

    assert_eq!(parse_file(LogFormat::Custom, text), Err(ImportError::CustomNotImplemented));
}

const TOKEN: &str = "test-token";

fn temp_log_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("ferrucia-import-logs-{}", std::process::id()))
}

fn with_temp_logs() -> Application {
    app::testing::configure()
        .with_env("LOG_DIR", temp_log_dir().display().to_string())
        .with_env("LOG_EXCLUDE_NICKS", "")
        .create()
}

fn write_fixture(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("ferrucia-import-fixtures-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    let path = dir.join(name);
    std::fs::write(&path, text).expect("fixture");
    path.display().to_string()
}

async fn seed_network(name: &str) -> laravel::Result<Network> {
    let _ = std::fs::remove_dir_all(temp_log_dir().join(name));
    create!(Network {
        name: name,
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await
}

async fn record_live(
    app: &Application,
    network: &Network,
    channel: &Channel,
    nick: &str,
    content: &str,
    timestamp: Timestamp,
) -> laravel::Result<()> {
    let manager = app.resolve::<IrcManager>().await;
    let written = manager
        .log_settings()
        .write(&network.name, &channel.name, timestamp, nick, content)?;
    let message = create!(Message {
        network_id: network.id,
        channel_id: Some(channel.id),
        message_type: "privmsg",
        sender_nick: nick,
        timestamp: timestamp,
        log_file_path: written.relative,
        log_file_line: written.line,
    })
    .await?;
    search::index_message(message.id, nick, content).await
}

fn import(network: &str, channel: &str, path: &str) -> Vec<String> {
    ["log:import", path, "--network", network, "--channel", channel]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

const LOUNGE_FILE: &str = "\
[2021-01-24T19:51:26.123Z] <@alice> imported needle line
[2021-01-24T19:51:26.123Z] | and its continuation
[2021-01-24T19:52:00.000Z] *** bob (~b@host) joined
[2021-01-24T19:53:00.000Z] <bob> same text
[2021-01-24T19:53:00.000Z] <bob> same text
";

#[laravel::test(app = with_temp_logs)]
async fn imported_lines_come_before_newer_live_messages_and_are_searchable(app: Application) -> laravel::Result<()> {
    let network = seed_network("importorder").await?;
    let channel = create!(Channel { network_id: network.id, name: "#import", joined: true }).await?;
    let live_first = Timestamp::from_second(1_766_000_000).expect("timestamp");
    let live_second = Timestamp::from_second(1_766_000_060).expect("timestamp");
    record_live(&app, &network, &channel, "carol", "live one", live_first).await?;
    record_live(&app, &network, &channel, "dave", "live two", live_second).await?;

    let path = write_fixture("order.log", LOUNGE_FILE);
    app.command_args(import("importorder", "#import", &path))
        .await
        .assert_successful()
        .assert_error_output_contains("imported 3");

    let response = app.get(&format!("/api/channels/{}/messages", channel.id)).token(TOKEN).await;
    response.assert_ok();
    let body = response.json();
    let contents: Vec<&str> = body["data"]["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| message["content"].as_str().expect("content"))
        .collect();
    assert_eq!(
        contents,
        ["imported needle line and its continuation", "same text", "same text", "live one", "live two"]
    );

    let hits = search::search(&SearchQuery {
        q: "needle".into(),
        network_id: Some(network.id),
        channel_id: Some(channel.id),
        limit: 100,
    })
    .await?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].sender, "alice");
    assert_eq!(hits[0].timestamp, Some(at("2021-01-24T19:51:26.123Z")));

    Ok(())
}

#[laravel::test(app = with_temp_logs)]
async fn importing_the_same_file_again_adds_nothing(app: Application) -> laravel::Result<()> {
    let network = seed_network("importrerun").await?;
    let path = write_fixture("rerun.log", LOUNGE_FILE);

    app.command_args(import("importrerun", "#rerun", &path))
        .await
        .assert_successful()
        .assert_error_output_contains("imported 3, already present 0");
    app.command_args(import("importrerun", "#rerun", &path))
        .await
        .assert_successful()
        .assert_error_output_contains("imported 0, already present 3");

    let channel = Channel::query()
        .filter(Channel::network_id.eq(network.id) & Channel::name.eq("#rerun"))
        .first_or_fail()
        .await?;
    assert!(channel.joined);
    let rows = Message::query().filter(Message::channel_id.eq(channel.id)).get().await?;
    assert_eq!(rows.len(), 3);

    let manager = app.resolve::<IrcManager>().await;
    let mut line_numbers: Vec<i64> = rows.iter().map(|row| row.log_file_line).collect();
    line_numbers.sort_unstable();
    assert_eq!(line_numbers, [1, 2, 3]);
    let log = storage::read_log_lines(&manager.log_root(), &rows[0].log_file_path)?;
    assert_eq!(log.len(), 3);

    Ok(())
}

#[laravel::test(app = with_temp_logs)]
async fn importing_into_an_unknown_network_fails(app: Application) {
    let path = write_fixture("unknown.log", LOUNGE_FILE);
    app.command_args(import("nosuchnetwork", "#x", &path))
        .await
        .assert_failed()
        .assert_error_output_contains("nosuchnetwork");
}

fn fixture_tree(name: &str, files: &[(&str, &str)]) -> String {
    let root = std::env::temp_dir().join(format!("ferrucia-import-tree-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (relative, text) in files {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture dir");
        std::fs::write(&path, text).expect("fixture");
    }
    root.display().to_string()
}

async fn channel_rows(channel: &Channel) -> laravel::Result<usize> {
    Ok(Message::query().filter(Message::channel_id.eq(channel.id)).get().await?.len())
}

#[laravel::test(app = with_temp_logs)]
async fn a_directory_imports_every_log_and_creates_missing_channels_joined(app: Application) -> laravel::Result<()> {
    let network = seed_network("importtree").await?;
    let alpha = create!(Channel { network_id: network.id, name: "#alpha", joined: true }).await?;
    let beta = create!(Channel { network_id: network.id, name: "#Beta", joined: false }).await?;
    let root = fixture_tree(
        "missing",
        &[
            ("lounge/importtree/#alpha.log", LOUNGE_FILE),
            ("lounge/importtree/old/#beta.log", "[2015-06-01 08:09:10] <dave> old style\nbroken line\n"),
            ("lounge/importtree/#missing.log", LOUNGE_FILE),
            ("lounge/importtree/notes.txt", LOUNGE_FILE),
        ],
    );

    let result = app.command_args(["log:import", root.as_str(), "--network", "importtree"]).await;
    result
        .assert_successful()
        .assert_error_output_contains("#missing.log: created channel `#missing`")
        .assert_error_output_contains("#beta.log: line 2: skipped (unreadable)")
        .assert_error_output_contains("3 files: imported 7, already present 0")
        .assert_error_output_contains("channels created 1, errors 0");

    assert_eq!(channel_rows(&alpha).await?, 3);
    assert_eq!(channel_rows(&beta).await?, 1);
    let missing = Channel::query()
        .filter(Channel::network_id.eq(network.id) & Channel::name.eq("#missing"))
        .first_or_fail()
        .await?;
    assert!(missing.joined);
    assert_eq!(channel_rows(&missing).await?, 3);
    let beta = Channel::find_or_fail(beta.id).await?;
    assert!(!beta.joined, "an existing channel keeps its joined flag");

    Ok(())
}

#[laravel::test(app = with_temp_logs)]
async fn importing_a_directory_again_adds_nothing(app: Application) -> laravel::Result<()> {
    let network = seed_network("importtreererun").await?;
    let one = create!(Channel { network_id: network.id, name: "#one", joined: true }).await?;
    let two = create!(Channel { network_id: network.id, name: "#two", joined: true }).await?;
    let root = fixture_tree("rerun", &[("#one.log", LOUNGE_FILE), ("nested/#two.log", LOUNGE_FILE)]);
    let args = ["log:import", root.as_str(), "--network", "importtreererun"];

    app.command_args(args)
        .await
        .assert_successful()
        .assert_error_output_contains("2 files: imported 6, already present 0")
        .assert_error_output_contains("errors 0");
    app.command_args(args)
        .await
        .assert_successful()
        .assert_error_output_contains("2 files: imported 0, already present 6");

    assert_eq!(channel_rows(&one).await?, 3);
    assert_eq!(channel_rows(&two).await?, 3);

    Ok(())
}

#[laravel::test(app = with_temp_logs)]
async fn the_channel_option_belongs_to_single_files(app: Application) -> laravel::Result<()> {
    seed_network("importoptions").await?;
    let root = fixture_tree("options", &[("#x.log", LOUNGE_FILE)]);
    let file = format!("{root}/#x.log");

    app.command_args(["log:import", root.as_str(), "--network", "importoptions", "--channel", "#x"])
        .await
        .assert_failed()
        .assert_error_output_contains("--channel is only for a single file");
    app.command_args(["log:import", file.as_str(), "--network", "importoptions"])
        .await
        .assert_failed()
        .assert_error_output_contains("--channel is required");

    Ok(())
}

#[test]
fn log_file_paths_name_their_channel() {
    let channel = |path: &str| channel_for_log_file(std::path::Path::new(path));
    let named = |name: &str| FileChannel::Channel(name.to_owned());

    assert_eq!(channel("irc.example.net/#rust/2026/2026-12.log"), named("#rust"));
    assert_eq!(channel("#rust/2026/2026-01.log"), named("#rust"));
    assert_eq!(channel("a/b/c/#Rust/1999/1999-10.log"), named("#Rust"));
    assert_eq!(channel("#rust.log"), named("#rust"));
    assert_eq!(channel("lounge/irc.example.net/#rust.log"), named("#rust"));

    for mismatch in [
        "irc.example.net/#rust/2026/2025-12.log",
        "irc.example.net/#rust/2026/2026-13.log",
        "irc.example.net/#rust/2026/2026-1.log",
        "irc.example.net/#rust/2026/notes.log",
        "irc.example.net/#rust/2026-12.log",
        "irc.example.net/#rust/26/2026-12.log",
        "irc.example.net/#rust/2026/12/2026-12.log",
        "irc.example.net/rust/2026/2026-12.log",
        "2026-12.log",
    ] {
        assert_eq!(channel(mismatch), FileChannel::LayoutMismatch, "{mismatch}");
    }
    assert_eq!(channel(".log"), FileChannel::Unnamed);
}

fn month_line(stamp: &str, text: &str) -> String {
    format!("[{stamp}] <alice> {text}\n")
}

#[laravel::test(app = with_temp_logs)]
async fn monthly_files_and_channel_files_import_together(app: Application) -> laravel::Result<()> {
    let network = seed_network("importmonthly").await?;
    let rust = create!(Channel { network_id: network.id, name: "#rust", joined: true }).await?;
    let alpha = create!(Channel { network_id: network.id, name: "#alpha", joined: true }).await?;
    let november = month_line("2026-11-30T23:59:00.000Z", "november");
    let december = month_line("2026-12-01T00:00:00.000Z", "december");
    let january = month_line("2027-01-01T00:00:00.000Z", "january");
    let root = fixture_tree(
        "monthly",
        &[
            ("irc.example.net/#rust/2027/2027-01.log", january.as_str()),
            ("irc.example.net/#rust/2026/2026-12.log", december.as_str()),
            ("irc.example.net/#rust/2026/2026-11.log", november.as_str()),
            ("irc.example.net-a1b2/#Go/2026/2026-11.log", november.as_str()),
            ("irc.example.net-a1b2/#Go/2026/2026-12.log", december.as_str()),
            ("irc.example.net/#rust/2026/notes.log", december.as_str()),
            ("irc.example.net/#rust/2026-12.log", december.as_str()),
            ("irc.example.net/query/2026/2026-12.log", december.as_str()),
            ("flat/#alpha.log", LOUNGE_FILE),
        ],
    );
    let args = ["log:import", root.as_str(), "--network", "importmonthly"];
    let manager = app.resolve::<IrcManager>().await;
    let mut published = manager.hub().subscribe();

    app.command_args(args)
        .await
        .assert_successful()
        .assert_error_output_contains("#Go/2026/2026-11.log: created channel `#Go`")
        .assert_error_output_contains("#rust/2026/notes.log: skipped (expected <#channel>/<YYYY>/<YYYY-MM>.log")
        .assert_error_output_contains("#rust/2026-12.log: skipped (expected")
        .assert_error_output_contains("query/2026/2026-12.log: skipped (expected")
        .assert_error_output_contains("9 files: imported 8, already present 0")
        .assert_error_output_contains("channels created 1, errors 0")
        .assert_error_output_contains("files not in a known layout 3");

    let rows = Message::query()
        .filter(Message::channel_id.eq(rust.id))
        .order_by(Message::id)
        .get()
        .await?;
    let stamps: Vec<Timestamp> = rows.iter().map(|row| row.timestamp).collect();
    assert_eq!(
        stamps,
        [at("2026-11-30T23:59:00.000Z"), at("2026-12-01T00:00:00.000Z"), at("2027-01-01T00:00:00.000Z")]
    );
    assert_eq!(channel_rows(&alpha).await?, 3);
    let go = Channel::query()
        .filter(Channel::network_id.eq(network.id) & Channel::name.eq("#Go"))
        .get()
        .await?;
    assert_eq!(go.len(), 1, "both monthly files of #Go land in one created channel");
    assert!(go[0].joined);
    assert_eq!(channel_rows(&go[0]).await?, 2);

    assert!(manager.runtime(network.id).is_none(), "importing must not connect or join");
    assert!(published.try_recv().is_err(), "importing must not publish to WebSocket clients");

    app.command_args(args)
        .await
        .assert_successful()
        .assert_error_output_contains("9 files: imported 0, already present 8")
        .assert_error_output_contains("channels created 0, errors 0");
    assert_eq!(channel_rows(&rust).await?, 3);
    assert_eq!(channel_rows(&alpha).await?, 3);
    assert_eq!(channel_rows(&go[0]).await?, 2);

    Ok(())
}
