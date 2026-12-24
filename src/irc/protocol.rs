/// A parsed IRC message (RFC 1459 / RFC 2812).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrcMessage {
    pub prefix: Option<Prefix>,
    pub command: Command,
    pub params: Vec<String>,
    pub trailing: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefix {
    pub nick: Option<String>,
    pub user: Option<String>,
    pub host: Option<String>,
}

impl Prefix {
    pub fn parse(raw: &str) -> Self {
        if let Some((nick_user, host)) = raw.split_once('@') {
            let (nick, user) = match nick_user.split_once('!') {
                Some((nick, user)) => (Some(nick.to_owned()), Some(user.to_owned())),
                None => (Some(nick_user.to_owned()), None),
            };
            Self {
                nick,
                user,
                host: Some(host.to_owned()),
            }
        } else if let Some((nick, user)) = raw.split_once('!') {
            Self {
                nick: Some(nick.to_owned()),
                user: Some(user.to_owned()),
                host: None,
            }
        } else {
            Self {
                nick: None,
                user: None,
                host: Some(raw.to_owned()),
            }
        }
    }

    pub fn ident(&self) -> Option<String> {
        match (&self.user, &self.host) {
            (Some(user), Some(host)) => Some(format!("{user}@{host}")),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    PrivMsg,
    Notice,
    Join,
    Part,
    Quit,
    Nick,
    Mode,
    Topic,
    Ping,
    Pong,
    Error,
    Numeric(u16),
    Unknown(String),
}

impl Command {
    pub fn parse(raw: &str) -> Self {
        match raw.to_ascii_uppercase().as_str() {
            "PRIVMSG" => Self::PrivMsg,
            "NOTICE" => Self::Notice,
            "JOIN" => Self::Join,
            "PART" => Self::Part,
            "QUIT" => Self::Quit,
            "NICK" => Self::Nick,
            "MODE" => Self::Mode,
            "TOPIC" => Self::Topic,
            "PING" => Self::Ping,
            "PONG" => Self::Pong,
            "ERROR" => Self::Error,
            other if other.len() == 3 && other.bytes().all(|byte| byte.is_ascii_digit()) => {
                Self::Numeric(other.parse::<u16>().unwrap_or(0))
            }
            other => Self::Unknown(other.to_owned()),
        }
    }
}

/// Parses one raw IRC line (without the closing CRLF) into a message.
pub fn parse_line(line: &str) -> Option<IrcMessage> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut rest = line.trim_start_matches(' ');

    if rest.is_empty() {
        return None;
    }

    let prefix = if let Some(after) = rest.strip_prefix(':') {
        let (raw_prefix, after) = after.split_once(' ')?;
        rest = after.trim_start_matches(' ');
        Some(Prefix::parse(raw_prefix))
    } else {
        None
    };

    if rest.is_empty() {
        return None;
    }

    let (raw_command, mut rest) = match rest.split_once(' ') {
        Some((command, after)) => (command, after),
        None => (rest, ""),
    };

    let mut params = Vec::new();
    let mut trailing = None;

    loop {
        rest = rest.trim_start_matches(' ');
        if rest.is_empty() {
            break;
        }

        if let Some(text) = rest.strip_prefix(':') {
            trailing = Some(text.to_owned());
            break;
        }

        match rest.split_once(' ') {
            Some((param, after)) => {
                params.push(param.to_owned());
                rest = after;
            }
            None => {
                params.push(rest.to_owned());
                break;
            }
        }
    }

    Some(IrcMessage {
        prefix,
        command: Command::parse(raw_command),
        params,
        trailing,
    })
}

/// Builds an outgoing IRC line (without the CRLF terminator).
pub fn format_command(command: &str, params: &[&str], trailing: Option<&str>) -> String {
    let mut out = String::from(command);

    for param in params {
        out.push(' ');
        out.push_str(param);
    }

    if let Some(text) = trailing {
        out.push_str(" :");
        out.push_str(text);
    }

    out
}

/// Keeps the raw bytes sendable: IRC lines may not contain CR or LF.
pub fn strip_line_breaks(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// Checks whether a message body is acceptable: only a zero-length string is rejected. Any
/// whitespace-only body — ASCII spaces, U+3000 IDEOGRAPHIC SPACE, tabs, and other whitespace —
/// is sendable (FR-047, FR-048).
pub fn is_sendable_content(content: &str) -> bool {
    !content.is_empty()
}

/// Maximum size of one IRC protocol line, including the trailing CRLF (spec §16.2).
pub const MAX_IRC_LINE_BYTES: usize = 512;

/// Checks that an encoded IRC command line, without its CRLF, fits the 512-byte protocol limit.
pub fn fits_irc_line(encoded_command: &[u8]) -> bool {
    encoded_command.len() + 2 <= MAX_IRC_LINE_BYTES
}

/// Checks a message body against the 512-byte IRC line limit (RFC 2812, including the trailing
/// CRLF) by encoding the full outgoing line for the network's charset.
pub fn is_sendable_message(encoding: crate::irc::codec::EncodingName, channel: &str, content: &str) -> bool {
    let line = format_command("PRIVMSG", &[channel], Some(content));
    match crate::irc::codec::encode(encoding, &line) {
        Ok(bytes) => fits_irc_line(&bytes),
        Err(_) => false,
    }
}

/// Trims only ASCII whitespace; U+3000 and other Unicode spaces are preserved (FR-048).
pub fn trim_ascii_whitespace(content: &str) -> &str {
    content.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c' | '\0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_privmsg_with_prefix() {
        let message = parse_line(":alice!a@host.example PRIVMSG #rust :hello world").unwrap();

        assert_eq!(
            message.prefix,
            Some(Prefix {
                nick: Some("alice".into()),
                user: Some("a".into()),
                host: Some("host.example".into()),
            })
        );
        assert_eq!(message.command, Command::PrivMsg);
        assert_eq!(message.params, vec!["#rust"]);
        assert_eq!(message.trailing.as_deref(), Some("hello world"));
    }

    #[test]
    fn parses_numeric_response() {
        let message = parse_line(":irc.example 001 nick :Welcome to the network").unwrap();

        assert_eq!(message.command, Command::Numeric(1));
        assert_eq!(message.params, vec!["nick"]);
        assert_eq!(message.trailing.as_deref(), Some("Welcome to the network"));
    }

    #[test]
    fn parses_ping_with_trailing_token() {
        let message = parse_line("PING :irc.example").unwrap();

        assert_eq!(message.prefix, None);
        assert_eq!(message.command, Command::Ping);
        assert_eq!(message.trailing.as_deref(), Some("irc.example"));
    }

    #[test]
    fn parses_multiple_params() {
        let message = parse_line(":nick MODE #rust +o bob").unwrap();

        assert_eq!(message.command, Command::Mode);
        assert_eq!(message.params, vec!["#rust", "+o", "bob"]);
        assert_eq!(message.trailing, None);
    }

    #[test]
    fn formats_command_with_trailing() {
        assert_eq!(
            format_command("PRIVMSG", &["#rust"], Some("hello")),
            "PRIVMSG #rust :hello"
        );
        assert_eq!(
            format_command("JOIN", &["#rust"], None),
            "JOIN #rust"
        );
    }

    #[test]
    fn ideographic_space_is_sendable_and_preserved() {
        let content = "\u{3000}";
        assert!(is_sendable_content(content));
        assert_eq!(trim_ascii_whitespace(content), "\u{3000}");
        assert!(!is_sendable_content(""));
    }

    #[test]
    fn strips_crlf_from_outgoing_text() {
        assert_eq!(strip_line_breaks("a\r\nb"), "a  b");
    }
}
