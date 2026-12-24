use std::path::Path;

use app::log::storage::{
    extract_content, format_log_line, log_file_path, render_log_path, resolve_log_path, sanitize_component,
};

#[test]
fn log_path_uses_network_channel_and_month() {
    assert_eq!(
        log_file_path("libera", "#rust", "2026-12-19").expect("path"),
        "libera/_rust/2026/2026-12.log"
    );
    assert_eq!(
        log_file_path("libera", "#rust", "2027-01-01").expect("path"),
        "libera/_rust/2027/2027-01.log"
    );
}

#[test]
fn the_daily_template_still_renders() {
    assert_eq!(
        render_log_path("{network}/{channel}/{date}.log", "libera", "#rust", "2026-12-19").expect("path"),
        "libera/_rust/2026-12-19.log"
    );
}

#[test]
fn traversal_components_are_sanitized() {
    let sanitized = sanitize_component("../../etc/passwd").expect("sanitized");
    assert!(!sanitized.contains('/'));
    assert!(!sanitized.contains(".."));

    let path = log_file_path("..", "#chan", "2026-12-19").expect("path");
    let resolved = resolve_log_path(Path::new("/tmp/logs"), &path).expect("resolved");
    assert!(resolved.starts_with("/tmp/logs"));
}

#[test]
fn resolve_rejects_escaping_paths() {
    assert!(resolve_log_path(Path::new("/tmp/logs"), "../escape.log").is_err());
    assert!(resolve_log_path(Path::new("/tmp/logs"), "/etc/passwd").is_err());
}

#[test]
fn log_line_format_matches_spec() {
    let timestamp: laravel::time::Timestamp = "2026-12-19T05:32:01Z".parse().expect("timestamp");
    let line = format_log_line(timestamp, "Asia/Tokyo", "alice", "hello").expect("line");

    assert_eq!(line, "[2026-12-19 14:32:01] <alice> hello");
}

#[test]
fn line_breaks_are_removed_from_log_text() {
    let timestamp: laravel::time::Timestamp = "2026-12-19T05:32:01Z".parse().expect("timestamp");
    let line = format_log_line(timestamp, "UTC", "alice", "a\nb").expect("line");

    assert!(!line.contains('\n'));
}

#[test]
fn content_is_extracted_from_log_line() {
    assert_eq!(
        extract_content("[2026-12-19 14:32:01] <alice> hello world"),
        "hello world"
    );
}

#[test]
fn date_rejects_non_date_values() {
    assert!(log_file_path("net", "#chan", "../2026").is_err());
}

#[test]
fn custom_template_renders_year_month_day_placeholders() {

    assert_eq!(
        render_log_path("{network}/{channel}/{year}/{month}/{day}.log", "libera", "#rust", "2026-12-19")
            .expect("path"),
        "libera/_rust/2026/12/19.log"
    );
    assert_eq!(
        render_log_path("logs/{network}-{channel}-{date}.txt", "libera", "#rust", "2026-12-19")
            .expect("path"),
        "logs/libera-_rust-2026-12-19.txt"
    );
}

#[test]
fn template_accepts_display_names() {

    assert_eq!(
        render_log_path("{network}/{channel}-{date}.log", "Libera", "#rust", "2026-12-19")
            .expect("path"),
        "Libera/_rust-2026-12-19.log"
    );
}

#[test]
fn template_rejects_unknown_placeholder_and_escaping_paths() {

    assert!(render_log_path("{network}/{bogus}/{date}.log", "net", "#c", "2026-12-19").is_err());
    assert!(render_log_path("../{network}/{channel}/{date}.log", "net", "#c", "2026-12-19").is_err());
    assert!(render_log_path("/abs/{network}/{channel}/{date}.log", "net", "#c", "2026-12-19").is_err());
    assert!(render_log_path("", "net", "#c", "2026-12-19").is_err());
}

#[test]
fn placeholder_values_cannot_inject_braces_or_slashes() {

    let path = render_log_path("{network}/{channel}/{date}.log", "{year}/..//x", "#chan/../../etc", "2026-12-19")
        .expect("path");
    assert!(!path.contains(".."));
    assert_eq!(path.matches('/').count(), 2);
}

#[test]
fn excluded_bot_nicks_are_parsed_and_matched_case_insensitively() {
    use app::log::storage::{is_excluded_nick, parse_excluded_nicks};

    let excluded = parse_excluded_nicks(" GitHub-Bot , , ircbot ");
    assert_eq!(excluded, vec!["github-bot".to_owned(), "ircbot".to_owned()]);
    assert!(is_excluded_nick(&excluded, "GitHub-Bot"));
    assert!(is_excluded_nick(&excluded, "IRCBOT"));
    assert!(!is_excluded_nick(&excluded, "alice"));
    assert!(parse_excluded_nicks("").is_empty());
}
