use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::irc::protocol::{Command, IrcMessage};

pub const PLAIN: &str = "PLAIN";

/// IRCv3 SASL: a base64 payload is sent in chunks of at most 400 bytes.
const CHUNK: usize = 400;

const SEPARATOR: char = '\0';

/// The account name and password of SASL PLAIN. Stored in `networks.sasl_credentials` as
/// `<account>\0<password>`, which is the PLAIN message without its empty authorization identity.
#[derive(Clone, PartialEq, Eq)]
pub struct PlainCredentials {
    account: String,
    password: String,
}

impl std::fmt::Debug for PlainCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlainCredentials")
            .field("account", &self.account)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl PlainCredentials {
    pub fn new(account: &str, password: &str) -> Option<Self> {
        if account.is_empty() || password.is_empty() || account.contains(SEPARATOR) || password.contains(SEPARATOR) {
            return None;
        }
        Some(Self { account: account.to_owned(), password: password.to_owned() })
    }

    pub fn from_stored(stored: &str) -> Option<Self> {
        let (account, password) = stored.split_once(SEPARATOR)?;
        Self::new(account, password)
    }

    pub fn to_stored(&self) -> String {
        format!("{}{SEPARATOR}{}", self.account, self.password)
    }

    pub fn account(&self) -> &str {
        &self.account
    }

    /// `base64(authzid \0 authcid \0 passwd)` with an empty authzid (RFC 4616).
    pub fn payload(&self) -> String {
        STANDARD.encode(format!("{SEPARATOR}{}{SEPARATOR}{}", self.account, self.password))
    }
}

/// `AUTHENTICATE` lines for a base64 payload: 400-byte chunks, and a closing `+` when the last
/// chunk is exactly 400 bytes (or the payload is empty).
pub fn authenticate_lines(payload: &str) -> Vec<String> {
    let mut lines: Vec<String> = payload
        .as_bytes()
        .chunks(CHUNK)
        .map(|chunk| format!("AUTHENTICATE {}", String::from_utf8_lossy(chunk)))
        .collect();
    if payload.len() % CHUNK == 0 {
        lines.push("AUTHENTICATE +".to_owned());
    }
    lines
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    LoggedIn,
    Unsupported,
    Failed,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub lines: Vec<String>,
    /// Negotiation is over: the caller sends NICK and USER now. `CAP END` is already in `lines`
    /// when the server took part in it.
    pub finished: Option<Outcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Requested,
    Mechanism,
    Authenticating,
    Done,
}

/// The client side of `CAP REQ :sasl` → `AUTHENTICATE PLAIN` → payload → 903/904. A failure does
/// not drop the connection: negotiation ends and registration continues unauthenticated.
#[derive(Debug)]
pub struct SaslHandshake {
    credentials: PlainCredentials,
    state: State,
}

impl SaslHandshake {
    pub fn new(credentials: PlainCredentials) -> Self {
        Self { credentials, state: State::Requested }
    }

    pub fn start(&self) -> Vec<String> {
        vec!["CAP REQ :sasl".to_owned()]
    }

    pub fn is_done(&self) -> bool {
        self.state == State::Done
    }

    pub fn on_message(&mut self, message: &IrcMessage) -> Step {
        if self.state == State::Done {
            return Step::default();
        }

        match &message.command {
            Command::Unknown(command) if command == "CAP" => self.on_cap(message),
            Command::Unknown(command) if command == "AUTHENTICATE" && self.state == State::Mechanism => {
                if last_argument(message) == Some("+") {
                    self.state = State::Authenticating;
                    return Step { lines: authenticate_lines(&self.credentials.payload()), finished: None };
                }
                Step::default()
            }
            Command::Numeric(903) => self.finish(Outcome::LoggedIn, true),
            Command::Numeric(902 | 904 | 905 | 906 | 907) => self.finish(Outcome::Failed, true),
            Command::Numeric(421) if message.params.get(1).is_some_and(|command| command.eq_ignore_ascii_case("CAP")) => {
                self.finish(Outcome::Unsupported, false)
            }
            _ => Step::default(),
        }
    }

    fn on_cap(&mut self, message: &IrcMessage) -> Step {
        let Some(subcommand) = message.params.get(1) else {
            return Step::default();
        };
        let acknowledges_sasl = || {
            last_argument(message)
                .is_some_and(|caps| caps.split(' ').any(|cap| cap.trim_start_matches(['-', '=', '~']) == "sasl"))
        };

        match subcommand.to_ascii_uppercase().as_str() {
            "ACK" if self.state == State::Requested && acknowledges_sasl() => {
                self.state = State::Mechanism;
                Step { lines: vec![format!("AUTHENTICATE {PLAIN}")], finished: None }
            }
            "NAK" if self.state == State::Requested => self.finish(Outcome::Unsupported, true),
            _ => Step::default(),
        }
    }

    fn finish(&mut self, outcome: Outcome, cap_end: bool) -> Step {
        self.state = State::Done;
        let lines = if cap_end { vec!["CAP END".to_owned()] } else { Vec::new() };
        Step { lines, finished: Some(outcome) }
    }
}

fn last_argument(message: &IrcMessage) -> Option<&str> {
    message.trailing.as_deref().or_else(|| message.params.last().map(String::as_str))
}
