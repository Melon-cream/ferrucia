use app::irc::protocol::parse_line;
use app::irc::sasl::{Outcome, PlainCredentials, SaslHandshake, authenticate_lines};

fn credentials() -> PlainCredentials {
    PlainCredentials::new("jilles", "sesame").expect("credentials")
}

fn handshake_reply(handshake: &mut SaslHandshake, line: &str) -> app::irc::sasl::Step {
    handshake.on_message(&parse_line(line).expect("line"))
}

#[test]
fn plain_payload_is_base64_of_an_empty_authzid_account_and_password() {
    assert_eq!(credentials().payload(), "AGppbGxlcwBzZXNhbWU=");
}

#[test]
fn stored_credentials_round_trip_and_reject_malformed_values() {
    let stored = credentials().to_stored();
    assert_eq!(stored, "jilles\0sesame");
    assert_eq!(PlainCredentials::from_stored(&stored), Some(credentials()));

    assert_eq!(PlainCredentials::from_stored("no-separator"), None);
    assert_eq!(PlainCredentials::from_stored("\0password"), None);
    assert_eq!(PlainCredentials::from_stored("account\0"), None);
    assert_eq!(PlainCredentials::new("acc\0ount", "password"), None);
    assert_eq!(PlainCredentials::new("account", "pass\0word"), None);
}

#[test]
fn debug_output_hides_the_password() {
    let printed = format!("{:?}", credentials());
    assert!(printed.contains("jilles"));
    assert!(!printed.contains("sesame"));
}

#[test]
fn long_payloads_are_split_into_400_byte_chunks() {
    assert_eq!(authenticate_lines("abc"), vec!["AUTHENTICATE abc"]);

    let exact = "a".repeat(400);
    assert_eq!(authenticate_lines(&exact), vec![format!("AUTHENTICATE {exact}"), "AUTHENTICATE +".to_owned()]);

    let longer = "b".repeat(401);
    let lines = authenticate_lines(&longer);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], format!("AUTHENTICATE {}", "b".repeat(400)));
    assert_eq!(lines[1], "AUTHENTICATE b");
}

#[test]
fn a_successful_exchange_ends_negotiation_once() {
    let mut handshake = SaslHandshake::new(credentials());
    assert_eq!(handshake.start(), vec!["CAP REQ :sasl"]);

    let ack = handshake_reply(&mut handshake, ":irc.example CAP * ACK :sasl");
    assert_eq!(ack.lines, vec!["AUTHENTICATE PLAIN"]);
    assert_eq!(ack.finished, None);

    let challenge = handshake_reply(&mut handshake, "AUTHENTICATE +");
    assert_eq!(challenge.lines, vec!["AUTHENTICATE AGppbGxlcwBzZXNhbWU="]);

    assert_eq!(
        handshake_reply(&mut handshake, ":irc.example 900 * nick!u@h jilles :You are now logged in").finished,
        None
    );
    let done = handshake_reply(&mut handshake, ":irc.example 903 * :SASL authentication successful");
    assert_eq!(done.lines, vec!["CAP END"]);
    assert_eq!(done.finished, Some(Outcome::LoggedIn));
    assert!(handshake.is_done());

    assert_eq!(handshake_reply(&mut handshake, ":irc.example 903 * :again").finished, None);
}

#[test]
fn a_rejected_login_ends_negotiation_and_registration_continues() {
    for numeric in ["904", "905"] {
        let mut handshake = SaslHandshake::new(credentials());
        handshake_reply(&mut handshake, ":irc.example CAP * ACK :sasl");
        handshake_reply(&mut handshake, "AUTHENTICATE +");
        let failed = handshake_reply(&mut handshake, &format!(":irc.example {numeric} * :SASL authentication failed"));
        assert_eq!(failed.lines, vec!["CAP END"]);
        assert_eq!(failed.finished, Some(Outcome::Failed));
    }
}

#[test]
fn a_server_without_sasl_or_cap_ends_negotiation() {
    let mut nak = SaslHandshake::new(credentials());
    let step = handshake_reply(&mut nak, ":irc.example CAP * NAK :sasl");
    assert_eq!(step.lines, vec!["CAP END"]);
    assert_eq!(step.finished, Some(Outcome::Unsupported));

    let mut no_cap = SaslHandshake::new(credentials());
    let step = handshake_reply(&mut no_cap, ":irc.example 421 * CAP :Unknown command");
    assert!(step.lines.is_empty());
    assert_eq!(step.finished, Some(Outcome::Unsupported));
}

#[test]
fn the_payload_waits_for_the_server_challenge() {
    let mut handshake = SaslHandshake::new(credentials());
    assert!(handshake_reply(&mut handshake, "AUTHENTICATE +").lines.is_empty());
    handshake_reply(&mut handshake, ":irc.example CAP nick ACK sasl");
    assert_eq!(handshake_reply(&mut handshake, "AUTHENTICATE +").lines.len(), 1);
}
