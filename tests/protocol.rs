use app::irc::protocol::{
    Command, Prefix, format_command, is_sendable_content, parse_line, strip_line_breaks,
    trim_ascii_whitespace,
};

#[test]
fn parses_prefix_command_params_and_trailing() {
    let message = parse_line(":nick!user@host PRIVMSG #rust :hello there").expect("parsed");

    assert_eq!(
        message.prefix,
        Some(Prefix {
            nick: Some("nick".into()),
            user: Some("user".into()),
            host: Some("host".into()),
        })
    );
    assert_eq!(message.command, Command::PrivMsg);
    assert_eq!(message.params, vec!["#rust"]);
    assert_eq!(message.trailing.as_deref(), Some("hello there"));
}

#[test]
fn parses_server_numeric_and_ping() {
    let welcome = parse_line(":irc.example 004 nick irc.example irc").expect("parsed");
    assert_eq!(welcome.command, Command::Numeric(4));

    let ping = parse_line("PING :token123").expect("parsed");
    assert_eq!(ping.command, Command::Ping);
    assert_eq!(ping.trailing.as_deref(), Some("token123"));
}

#[test]
fn rejects_blank_lines() {
    assert!(parse_line("").is_none());
    assert!(parse_line("   ").is_none());
}

#[test]
fn formats_outgoing_commands() {
    assert_eq!(
        format_command("PRIVMSG", &["#rust"], Some("hi")),
        "PRIVMSG #rust :hi"
    );
    assert_eq!(format_command("JOIN", &["#rust"], None), "JOIN #rust");
}

#[test]
fn ideographic_space_only_content_is_accepted() {
    assert!(is_sendable_content("\u{3000}"));
    assert!(!is_sendable_content(""));
}

#[test]
fn whitespace_only_content_is_sendable() {
    assert!(is_sendable_content(" "));
    assert!(is_sendable_content("   "));
    assert!(is_sendable_content("\t"));
    assert!(is_sendable_content(" \u{3000} "));
    assert!(is_sendable_content("\u{00a0}"));
    assert!(is_sendable_content("\u{2003}"));
    assert!(!is_sendable_content(""));
}

#[test]
fn ideographic_space_survives_whitespace_trimming() {
    assert_eq!(trim_ascii_whitespace("\u{3000}"), "\u{3000}");
    assert_eq!(trim_ascii_whitespace("  \u{3000}  "), "\u{3000}");
}

#[test]
fn line_breaks_are_replaced_in_outgoing_text() {
    assert_eq!(strip_line_breaks("one\r\ntwo"), "one  two");
}
