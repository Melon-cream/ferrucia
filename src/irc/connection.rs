use std::sync::{Arc, Mutex};
use std::time::Duration;

use laravel::model::create;
use laravel::time::Timestamp;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, mpsc, oneshot, watch};

use crate::irc::codec::{self, EncodingName};
use crate::irc::flood::{self, FloodConfig, FloodQueue, QueuedMessage};
use crate::irc::members::{self, ChannelMember, MemberStore};
use crate::irc::protocol::{self, Command, IrcMessage, strip_line_breaks};
use crate::irc::sasl::{self, PlainCredentials, SaslHandshake};
use crate::log::storage;
use crate::models::{Channel, Message};
use crate::services::ws_hub::WsHub;

const BASE_BACKOFF_MS: u64 = 500;
const MAX_BACKOFF_MS: u64 = 30_000;

pub trait IoStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IoStream for T {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
}

impl ConnectionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Reconnecting => "reconnecting",
        }
    }
}

pub struct NetworkSettings {
    pub network_id: i64,
    pub network_name: String,
    pub host: String,
    pub port: u16,
    pub use_tls: bool,
    pub encoding: EncodingName,
    pub nickname: String,
    pub username: String,
    pub realname: String,
    pub password: Option<String>,
    pub sasl: Option<PlainCredentials>,
    pub log: storage::LogSettings,
    pub flood: FloodConfig,
}

pub struct OutboundLine {
    pub bytes: Vec<u8>,
    pub reply: Option<oneshot::Sender<bool>>,
}

pub struct NetworkRuntime {
    pub network_id: i64,
    pub settings: Arc<NetworkSettings>,
    status: Arc<Mutex<ConnectionStatus>>,
    status_tx: watch::Sender<ConnectionStatus>,
    outbound: mpsc::UnboundedSender<OutboundLine>,
    flood: Arc<Mutex<FloodQueue>>,
    wake: Arc<Notify>,
    shutdown: watch::Sender<bool>,
    hub: Arc<WsHub>,
    members: Arc<MemberStore>,
}

impl NetworkRuntime {
    pub fn status(&self) -> ConnectionStatus {
        *self.status.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn is_connected(&self) -> bool {
        self.status() == ConnectionStatus::Connected
    }

    fn set_status(&self, status: ConnectionStatus) {
        *self.status.lock().unwrap_or_else(|poison| poison.into_inner()) = status;
        self.status_tx.send_replace(status);
    }

    pub fn status_receiver(&self) -> watch::Receiver<ConnectionStatus> {
        self.status_tx.subscribe()
    }

    /// Waits up to `timeout` for the connection task to leave `Connecting` and returns the
    /// status observed. Falls back to `Connecting` when the task is still working.
    pub async fn wait_for_connect_result(&self, timeout: Duration) -> ConnectionStatus {
        let mut receiver = self.status_receiver();
        let deadline = tokio::time::Instant::now() + timeout;

        loop {
            let current = *receiver.borrow();
            if current != ConnectionStatus::Connecting {
                return current;
            }

            tokio::select! {
                changed = receiver.changed() => {
                    if changed.is_err() {
                        return self.status();
                    }
                }
                _ = tokio::time::sleep_until(deadline) => {
                    return self.status();
                }
            }
        }
    }

    pub fn flood_summary(&self) -> (usize, FloodConfig, Option<String>) {
        let queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
        let config = queue.config();
        let now = std::time::Instant::now();
        let estimate = queue.estimated_last_send_at(now).map(|at| {
            let remaining = at.saturating_duration_since(now);
            let delta = laravel::time::SignedDuration::new(
                i64::try_from(remaining.as_secs()).unwrap_or(i64::MAX),
                i32::try_from(remaining.subsec_nanos()).unwrap_or(0),
            );
            (laravel::now().timestamp() + delta).to_string()
        });

        (queue.len(), config, estimate)
    }

    pub fn effective_flood_delay_ms(&self) -> u64 {
        self.flood
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .effective_delay_ms()
    }

    pub fn note_flood_warning(&self) {
        let mut queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
        queue.on_flood_warning(std::time::Instant::now());
    }

    pub fn cancel_queued(&self, id: &str) -> bool {
        let removed = {
            let mut queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
            queue.cancel(id).is_some()
        };

        if removed {
            self.wake.notify_waiters();
            publish_flood_queue(self);
        }

        removed
    }

    pub fn queued_messages(&self) -> Vec<QueuedMessage> {
        let queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
        queue.items().cloned().collect()
    }

    pub fn take_pending(&self) -> Vec<QueuedMessage> {
        let mut queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
        queue.drain_pending()
    }

    pub fn restore_pending(&self, items: Vec<QueuedMessage>) {
        if items.is_empty() {
            return;
        }
        let mut queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
        queue.restore(items);
        self.wake.notify_waiters();
        publish_flood_queue(self);
    }

    pub fn enqueue(
        &self,
        channel_id: i64,
        channel_name: &str,
        message_type: &str,
        content: &str,
    ) -> Result<String, crate::irc::flood::FloodError> {
        let now = std::time::Instant::now();
        let id = {
            let mut queue = self.flood.lock().unwrap_or_else(|poison| poison.into_inner());
            queue.enqueue(
                self.network_id,
                channel_id,
                channel_name,
                message_type,
                content,
                now,
            )?
        };

        self.wake.notify_waiters();
        publish_flood_queue(self);

        Ok(id)
    }

    pub fn send_line(&self, line: &str) -> Result<(), String> {
        let bytes = codec::encode_line(self.settings.encoding, line).map_err(|error| error.to_string())?;
        self.outbound
            .send(OutboundLine { bytes, reply: None })
            .map_err(|_| "the IRC connection task is not running".to_owned())
    }

    pub fn close(&self) {
        let _ = self.shutdown.send(true);
        self.members.clear_network(self.network_id);
        self.wake.notify_waiters();
    }

    pub fn members(&self) -> &Arc<MemberStore> {
        &self.members
    }

    pub fn channel_members(&self, channel_name: &str) -> Vec<ChannelMember> {
        self.members.list(self.network_id, channel_name)
    }
}

enum SessionOutcome {
    Registered,
    Dropped,
}

pub fn spawn_network(settings: NetworkSettings, hub: Arc<WsHub>, members: Arc<MemberStore>) -> Arc<NetworkRuntime> {
    let flood = FloodQueue::new(settings.flood);
    let (outbound, outbound_rx) = mpsc::unbounded_channel();
    let (shutdown, _) = watch::channel(false);
    let (status_tx, _) = watch::channel(ConnectionStatus::Connecting);

    let runtime = Arc::new(NetworkRuntime {
        network_id: settings.network_id,
        settings: Arc::new(settings),
        status: Arc::new(Mutex::new(ConnectionStatus::Connecting)),
        status_tx,
        outbound,
        flood: Arc::new(Mutex::new(flood)),
        wake: Arc::new(Notify::new()),
        shutdown,
        hub,
        members,
    });

    let connection_runtime = Arc::clone(&runtime);
    laravel::task::spawn(async move {
        connection_loop(connection_runtime, outbound_rx).await;
    });

    let scheduler_runtime = Arc::clone(&runtime);
    laravel::task::spawn(async move {
        flood_loop(scheduler_runtime).await;
    });

    runtime
}

async fn connection_loop(runtime: Arc<NetworkRuntime>, mut outbound_rx: mpsc::UnboundedReceiver<OutboundLine>) {
    let mut shutdown = runtime.shutdown.subscribe();
    let mut failures: usize = 0;

    loop {
        if *shutdown.borrow() {
            break;
        }

        runtime.set_status(ConnectionStatus::Connecting);
        publish_connection(&runtime, ConnectionStatus::Connecting);

        let registered = match connect_stream(&runtime.settings).await {
            Ok(stream) => {
                runtime.set_status(ConnectionStatus::Connected);
                publish_connection(&runtime, ConnectionStatus::Connected);
                runtime.wake.notify_waiters();

                let handshake = send_registration(&runtime);

                let outcome = run_session(&runtime, stream, handshake, &mut outbound_rx, &mut shutdown).await;
                match outcome {
                    Some(SessionOutcome::Registered) => true,
                    _ => false,
                }
            }
            Err(error) => {
                publish_connection_error(&runtime, &error);
                false
            }
        };

        if registered {
            runtime
                .flood
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .reset_burst();
        }

        if *shutdown.borrow() {
            break;
        }

        if registered {
            failures = 0;
        } else {
            failures += 1;
        }
        runtime.wake.notify_waiters();

        runtime.set_status(ConnectionStatus::Reconnecting);
        publish_connection(&runtime, ConnectionStatus::Reconnecting);

        let backoff = Duration::from_millis(
            BASE_BACKOFF_MS
                .saturating_mul(1u64 << (failures.saturating_sub(1)).min(10))
                .min(MAX_BACKOFF_MS),
        );

        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = shutdown.changed() => break,
        }
    }

    runtime.set_status(ConnectionStatus::Disconnected);
    publish_connection(&runtime, ConnectionStatus::Disconnected);
}

async fn connect_stream(settings: &NetworkSettings) -> Result<Box<dyn IoStream>, String> {
    let address = format!("{}:{}", settings.host, settings.port);
    let tcp = tokio::net::TcpStream::connect(&address)
        .await
        .map_err(|error| format!("could not connect to {address}: {error}"))?;

    if !settings.use_tls {
        return Ok(Box::new(tcp) as Box<dyn IoStream>);
    }

    {
        use tokio_rustls::rustls::crypto::CryptoProvider;
        if CryptoProvider::get_default().is_none() {
            let _ = tokio_rustls::rustls::crypto::aws_lc_rs::default_provider().install_default();
        }
    }

    let roots = tokio_rustls::rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };

    let provider = tokio_rustls::rustls::crypto::CryptoProvider::get_default()
        .cloned()
        .ok_or_else(|| "no TLS crypto provider is installed".to_owned())?;

    let config = tokio_rustls::rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("could not configure TLS protocol versions: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();

    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let server_name = tokio_rustls::rustls::pki_types::ServerName::try_from(settings.host.clone())
        .map_err(|error| format!("invalid TLS server name `{}`: {error}", settings.host))?;

    let tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|error| format!("TLS handshake with {} failed: {error}", settings.host))?;

    Ok(Box::new(tls) as Box<dyn IoStream>)
}

/// Sends PASS, then either NICK/USER or, with SASL, `CAP REQ :sasl`; NICK/USER then wait for the
/// handshake to end.
fn send_registration(runtime: &NetworkRuntime) -> Option<SaslHandshake> {
    let settings = &runtime.settings;
    let mut lines = Vec::new();

    if let Some(password) = &settings.password
        && !password.is_empty()
    {
        lines.push(protocol::format_command("PASS", &[], Some(password)));
    }

    let handshake = settings.sasl.clone().map(SaslHandshake::new);
    match &handshake {
        Some(handshake) => lines.extend(handshake.start()),
        None => lines.extend(nick_and_user(settings)),
    }
    send_lines(runtime, lines);

    handshake
}

fn nick_and_user(settings: &NetworkSettings) -> Vec<String> {
    let username = if settings.username.is_empty() {
        "irc"
    } else {
        settings.username.as_str()
    };
    let realname = if settings.realname.is_empty() {
        settings.nickname.as_str()
    } else {
        settings.realname.as_str()
    };
    vec![
        protocol::format_command("NICK", &[], Some(&settings.nickname)),
        format!("USER {username} 0 * :{realname}"),
    ]
}

fn send_lines(runtime: &NetworkRuntime, lines: Vec<String>) {
    for line in lines {
        let Ok(bytes) = codec::encode_line(runtime.settings.encoding, &line) else {
            continue;
        };
        let _ = runtime.outbound.send(OutboundLine { bytes, reply: None });
    }
}

fn advance_sasl(runtime: &NetworkRuntime, handshake: &mut SaslHandshake, message: &IrcMessage) {
    let step = handshake.on_message(message);
    let mut lines = step.lines;
    if let Some(outcome) = step.finished {
        lines.extend(nick_and_user(&runtime.settings));
        match outcome {
            sasl::Outcome::LoggedIn => {}
            sasl::Outcome::Unsupported => {
                publish_error(runtime, "SASL_UNSUPPORTED", "The server does not support SASL; continuing without it");
            }
            sasl::Outcome::Failed => {
                publish_error(runtime, "SASL_FAILED", "SASL authentication failed; continuing without it");
            }
        }
    }
    send_lines(runtime, lines);
}

async fn run_session(
    runtime: &Arc<NetworkRuntime>,
    stream: Box<dyn IoStream>,
    mut handshake: Option<SaslHandshake>,
    outbound_rx: &mut mpsc::UnboundedReceiver<OutboundLine>,
    shutdown: &mut watch::Receiver<bool>,
) -> Option<SessionOutcome> {
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    let mut buffer: Vec<u8> = Vec::new();
    let mut registered = false;

    loop {
        buffer.clear();

        tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            line = reader.read_until(b'\n', &mut buffer) => {
                match line {
                    Ok(0) => break,
                    Ok(_) => {
                        let bytes = strip_line_end(&buffer);
                        match codec::decode(runtime.settings.encoding, bytes) {
                            Ok(text) => {
                                if let Some(message) = protocol::parse_line(&text) {
                                    if let Some(handshake) = handshake.as_mut().filter(|handshake| !handshake.is_done()) {
                                        advance_sasl(runtime, handshake, &message);
                                    }
                                    if matches!(message.command, Command::Numeric(1)) {
                                        if !registered {
                                            registered = true;
                                            join_stored_channels(runtime).await;
                                        }
                                    } else {
                                        if !handle_inbound(runtime, &mut write_half, &message).await {
                                            break;
                                        }
                                    }
                                }
                            }
                            Err(error) => {
                                publish_error(runtime, "ENCODING_ERROR", &error.to_string());
                            }
                        }
                    }
                    Err(error) => {
                        publish_error(runtime, "CONNECTION_ERROR", &error.to_string());
                        break;
                    }
                }
            }
            outbound = outbound_rx.recv() => {
                match outbound {
                    Some(line) => {
                        let ok = write_half.write_all(&line.bytes).await.is_ok();
                        if let Some(reply) = line.reply {
                            let _ = reply.send(ok);
                        }
                        if !ok {
                            break;
                        }
                    }
                    None => break,
                }
            }
        }
    }

    Some(if registered {
        SessionOutcome::Registered
    } else {
        SessionOutcome::Dropped
    })
}

fn strip_line_end(buffer: &[u8]) -> &[u8] {
    let mut end = buffer.len();
    while end > 0 && matches!(buffer[end - 1], b'\r' | b'\n') {
        end -= 1;
    }
    &buffer[..end]
}

async fn handle_inbound(
    runtime: &Arc<NetworkRuntime>,
    write_half: &mut tokio::io::WriteHalf<Box<dyn IoStream>>,
    message: &IrcMessage,
) -> bool {
    match &message.command {
        Command::Ping => {
            let token = message
                .trailing
                .clone()
                .or_else(|| message.params.first().cloned())
                .unwrap_or_default();
            let line = protocol::format_command("PONG", &[], Some(&token));
            if let Ok(bytes) = codec::encode_line(runtime.settings.encoding, &line) {
                let _ = write_half.write_all(&bytes).await;
            }
        }
        Command::PrivMsg | Command::Notice => {
            let message_type = if matches!(message.command, Command::Notice) {
                "notice"
            } else {
                "privmsg"
            };
            handle_chat_message(runtime, message, message_type).await;
        }
        Command::Join | Command::Part | Command::Quit | Command::Nick | Command::Topic | Command::Mode => {
            publish_state_event(runtime, message).await;
        }
        Command::Numeric(353) => {
            if let Some((channel, names)) = members::parse_names_reply(&message.params, message.trailing.as_deref())
                && let Some(channel_row) = find_channel(runtime.network_id, &channel).await
            {
                runtime.members().push_names(runtime.network_id, &channel, &names);
                publish_members(runtime, &channel_row).await;
            }
        }
        Command::Numeric(366) => {
            if let Some(channel) = members::parse_end_of_names(&message.params)
                && let Some(channel_row) = find_channel(runtime.network_id, &channel).await
            {
                runtime.members().end_names(runtime.network_id, &channel);
                publish_members(runtime, &channel_row).await;
            }
        }
        Command::Error => {
            if let Some(text) = &message.trailing {
                if flood::is_flood_warning(text) {
                    runtime.note_flood_warning();
                    publish_flood_queue(runtime);
                }
                publish_error(runtime, "IRC_ERROR", text);
            }
        }
        Command::Numeric(_) | Command::Pong | Command::Unknown(_) => {}
    }

    true
}

async fn join_stored_channels(runtime: &Arc<NetworkRuntime>) {
    let network_id = runtime.network_id;
    let channels = match Channel::query()
        .filter(Channel::network_id.eq(network_id) & Channel::joined.eq(true))
        .get()
        .await
    {
        Ok(channels) => channels,
        Err(_) => return,
    };

    for channel in channels {
        let line = protocol::format_command("JOIN", &[&channel.name], None);
        if let Ok(bytes) = codec::encode_line(runtime.settings.encoding, &line) {
            let _ = runtime.outbound.send(OutboundLine { bytes, reply: None });
        }
    }
}

async fn handle_chat_message(runtime: &Arc<NetworkRuntime>, message: &IrcMessage, message_type: &str) {
    let Some(target) = message.params.first() else {
        return;
    };
    let Some(text) = &message.trailing else {
        return;
    };
    if !is_channel_name(target) {
        if target.eq_ignore_ascii_case(&runtime.settings.nickname) {
            let nick = message
                .prefix
                .as_ref()
                .and_then(|prefix| prefix.nick.clone())
                .unwrap_or_default();
            let candidate = crate::services::push_service::NotificationCandidate {
                network_id: runtime.network_id,
                channel_id: 0,
                channel_name: runtime.settings.nickname.clone(),
                sender: nick,
                content: text.clone(),
                is_outgoing: false,
                timestamp: laravel::now().timestamp().to_string(),
            };
            crate::services::push_service::dispatch_notification(candidate).await;
        }
        return;
    }

    let Some(channel) = find_channel(runtime.network_id, target).await else {
        return;
    };

    let nick = message
        .prefix
        .as_ref()
        .and_then(|prefix| prefix.nick.clone())
        .unwrap_or_default();
    let ident = message.prefix.as_ref().and_then(|prefix| prefix.ident());
    let timestamp = laravel::now().timestamp();

    let _ = record_message(
        runtime,
        &channel,
        message_type,
        &nick,
        ident.as_deref(),
        text,
        false,
        timestamp,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn record_message(
    runtime: &Arc<NetworkRuntime>,
    channel: &Channel,
    message_type: &str,
    nick: &str,
    ident: Option<&str>,
    content: &str,
    is_outgoing: bool,
    timestamp: Timestamp,
) -> Result<(), String> {
    let log_excluded = !is_outgoing && runtime.settings.log.is_excluded(nick);
    let mut message_id = None;
    if !log_excluded {
        let written = match runtime.settings.log.write(
            &runtime.settings.network_name,
            &channel.name,
            timestamp,
            nick,
            content,
        ) {
            Ok(written) => written,
            Err(storage::WriteError::Io(error)) => {
                publish_error(runtime, "LOG_WRITE_ERROR", &error.to_string());
                return Err(error.to_string());
            }
            Err(error) => return Err(error.to_string()),
        };

        match create!(Message {
            network_id: channel.network_id,
            channel_id: Some(channel.id),
            message_type: message_type.to_owned(),
            sender_nick: nick.to_owned(),
            sender_ident: ident.map(str::to_owned),
            timestamp,
            log_file_path: written.relative,
            log_file_line: written.line,
            is_outgoing,
        })
        .await
        {
            Ok(message) => {
                message_id = Some(message.id);
                if let Err(error) = crate::actions::search::index_message(message.id, nick, content).await {
                    publish_error(runtime, "DATABASE_ERROR", &error.to_string());
                }
            }
            Err(error) => publish_error(runtime, "DATABASE_ERROR", &error.to_string()),
        }
    }

    runtime.hub.publish(&serde_json::json!({
        "type": "message",
        "id": message_id,
        "network_id": channel.network_id,
        "channel_id": channel.id,
        "sender": nick,
        "content": content,
        "message_type": message_type,
        "is_outgoing": is_outgoing,
        "timestamp": timestamp.to_string(),
    }));

    if !is_outgoing {
        let candidate = crate::services::push_service::NotificationCandidate {
            network_id: channel.network_id,
            channel_id: channel.id,
            channel_name: channel.name.clone(),
            sender: nick.to_owned(),
            content: content.to_owned(),
            is_outgoing: false,
            timestamp: timestamp.to_string(),
        };
        crate::services::push_service::dispatch_notification(candidate).await;
    }

    crate::plugin::dispatch_message_event(
        crate::plugin::MessageEvent {
            network_id: channel.network_id,
            channel_id: Some(channel.id),
            sender: nick.to_owned(),
            content: content.to_owned(),
            message_type: crate::plugin::MessageType::parse(message_type),
            timestamp: timestamp.to_string(),
            is_outgoing,
        },
    )
    .await;

    Ok(())
}

async fn publish_state_event(runtime: &Arc<NetworkRuntime>, message: &IrcMessage) {
    let event = match message.command {
        Command::Join => "join",
        Command::Part => "part",
        Command::Quit => "quit",
        Command::Nick => "nick",
        Command::Topic => "topic",
        Command::Mode => "mode",
        _ => return,
    };

    let nick = message
        .prefix
        .as_ref()
        .and_then(|prefix| prefix.nick.clone())
        .unwrap_or_default();

    let channel_name = message
        .params
        .first()
        .cloned()
        .or_else(|| message.trailing.clone());
    let channel_row = match &channel_name {
        Some(name) if is_channel_name(name) => find_channel(runtime.network_id, name).await,
        _ => None,
    };
    let channel_id = channel_row.as_ref().map(|channel| channel.id);

    runtime.hub.publish(&serde_json::json!({
        "type": "event",
        "network_id": runtime.network_id,
        "channel_id": channel_id,
        "event": event,
        "nick": nick,
        "channel": channel_name,
        "timestamp": laravel::now().timestamp().to_string(),
    }));

    update_members_for_event(runtime, message, event, &nick, channel_row.as_ref()).await;
}

async fn update_members_for_event(
    runtime: &Arc<NetworkRuntime>,
    message: &IrcMessage,
    event: &str,
    nick: &str,
    channel_row: Option<&Channel>,
) {
    let store = runtime.members();
    match event {
        "join" => {
            if let Some(channel) = channel_row {
                store.add(runtime.network_id, &channel.name, nick);
                publish_members(runtime, channel).await;
            }
        }
        "part" => {
            if let Some(channel) = channel_row {
                store.remove(runtime.network_id, &channel.name, nick);
                publish_members(runtime, channel).await;
            }
        }
        "quit" => {
            for channel_name in store.remove_everywhere(runtime.network_id, nick) {
                if let Some(channel) = find_channel(runtime.network_id, &channel_name).await {
                    publish_members(runtime, &channel).await;
                }
            }
        }
        "nick" => {
            let new_nick = message
                .trailing
                .clone()
                .or_else(|| message.params.first().cloned())
                .unwrap_or_default();
            if new_nick.is_empty() {
                return;
            }
            for channel_name in store.rename_everywhere(runtime.network_id, nick, &new_nick) {
                if let Some(channel) = find_channel(runtime.network_id, &channel_name).await {
                    publish_members(runtime, &channel).await;
                }
            }
        }
        _ => {}
    }
}

async fn publish_members(runtime: &Arc<NetworkRuntime>, channel: &Channel) {
    let members = runtime.members().list(runtime.network_id, &channel.name);
    runtime.hub.publish(&serde_json::json!({
        "type": "members",
        "network_id": runtime.network_id,
        "channel_id": channel.id,
        "members": members,
    }));
}

async fn find_channel(network_id: i64, name: &str) -> Option<Channel> {
    Channel::query()
        .filter(Channel::network_id.eq(network_id) & Channel::name.eq(name))
        .first()
        .await
        .ok()
        .flatten()
}

fn is_channel_name(target: &str) -> bool {
    matches!(target.chars().next(), Some('#' | '&' | '+' | '!'))
}

async fn flood_loop(runtime: Arc<NetworkRuntime>) {
    let mut shutdown = runtime.shutdown.subscribe();

    loop {
        if *shutdown.borrow() {
            break;
        }

        let recovered = {
            let mut queue = runtime.flood.lock().unwrap_or_else(|poison| poison.into_inner());
            let before = queue.effective_delay_ms();
            queue.recover(std::time::Instant::now());
            queue.effective_delay_ms() != before
        };
        if recovered {
            publish_flood_queue(&runtime);
        }

        if !runtime.is_connected() {
            tokio::select! {
                _ = runtime.wake.notified() => {}
                _ = shutdown.changed() => break,
                _ = tokio::time::sleep(Duration::from_millis(500)) => {}
            }
            continue;
        }

        let due = {
            let mut queue = runtime.flood.lock().unwrap_or_else(|poison| poison.into_inner());
            queue.pop_due(std::time::Instant::now())
        };

        if let Some(message) = due {
            if let Err(message) = send_queued(&runtime, &message).await {
                let mut queue = runtime.flood.lock().unwrap_or_else(|poison| poison.into_inner());
                queue.requeue_front(message);
            }
            publish_flood_queue(&runtime);
            continue;
        }

        let wait = {
            let queue = runtime.flood.lock().unwrap_or_else(|poison| poison.into_inner());
            let next_send = queue
                .next_send_time(std::time::Instant::now())
                .map(|at| at.saturating_duration_since(std::time::Instant::now()));
            let next_recovery = queue
                .next_recovery_at()
                .map(|at| at.saturating_duration_since(std::time::Instant::now()));

            match (next_send, next_recovery) {
                (Some(send), Some(recovery)) => send.min(recovery),
                (Some(send), None) => send,
                (None, Some(recovery)) => recovery,
                (None, None) => Duration::from_secs(5),
            }
        }
        .max(Duration::from_millis(50));

        tokio::select! {
            _ = runtime.wake.notified() => {}
            _ = shutdown.changed() => break,
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

async fn send_queued(runtime: &Arc<NetworkRuntime>, message: &QueuedMessage) -> Result<(), QueuedMessage> {
    let command = if message.message_type == "notice" {
        "NOTICE"
    } else {
        "PRIVMSG"
    };
    let content = strip_line_breaks(&message.content);
    let line = protocol::format_command(command, &[&message.channel_name], Some(&content));

    let bytes = match codec::encode_line(runtime.settings.encoding, &line) {
        Ok(bytes) => bytes,
        Err(error) => {
            publish_error(runtime, "ENCODING_ERROR", &error.to_string());
            return Err(message.clone());
        }
    };

    let (reply_tx, reply_rx) = oneshot::channel();
    if runtime
        .outbound
        .send(OutboundLine {
            bytes,
            reply: Some(reply_tx),
        })
        .is_err()
    {
        return Err(message.clone());
    }

    match reply_rx.await {
        Ok(true) => {
            log_outgoing(runtime, message).await;
            Ok(())
        }
        _ => Err(message.clone()),
    }
}

async fn log_outgoing(runtime: &Arc<NetworkRuntime>, message: &QueuedMessage) {
    let Some(channel) = find_channel(runtime.network_id, &message.channel_name).await else {
        return;
    };
    let _ = record_message(
        runtime,
        &channel,
        &message.message_type,
        &runtime.settings.nickname,
        None,
        &message.content,
        true,
        laravel::now().timestamp(),
    )
    .await;
}

fn publish_connection(runtime: &NetworkRuntime, status: ConnectionStatus) {
    runtime.hub.publish(&serde_json::json!({
        "type": "connection",
        "network_id": runtime.network_id,
        "status": status.as_str(),
    }));
}

/// Publishes a connect failure as a short user-facing message; the raw OS/TLS detail is kept in
/// the log line only so it never shows up in the browser toast.
fn publish_connection_error(runtime: &NetworkRuntime, detail: &str) {
    tracing::warn!(
        network_id = runtime.network_id,
        host = %runtime.settings.host,
        port = runtime.settings.port,
        error = %detail,
        "IRC connect attempt failed; retrying"
    );
    let message = format!(
        "Could not reach {}:{} — reconnecting",
        runtime.settings.host, runtime.settings.port
    );
    publish_error(runtime, "CONNECTION_ERROR", &message);
}

fn publish_error(runtime: &NetworkRuntime, code: &str, message: &str) {
    runtime.hub.publish(&serde_json::json!({
        "type": "error",
        "code": code,
        "message": message,
        "context": { "network_id": runtime.network_id },
    }));
}

pub fn publish_flood_queue(runtime: &NetworkRuntime) {
    let (queue_length, config, estimated_send_time) = runtime.flood_summary();
    let items: Vec<serde_json::Value> = runtime
        .queued_messages()
        .iter()
        .map(|message| {
            serde_json::json!({
                "id": message.id,
                "channel_id": message.channel_id,
                "channel": message.channel_name,
                "message_type": message.message_type,
                "status": message.status.as_str(),
            })
        })
        .collect();

    runtime.hub.publish(&serde_json::json!({
        "type": "flood_queue",
        "network_id": runtime.network_id,
        "queue_length": queue_length,
        "max_burst": config.burst,
        "send_delay_ms": runtime.effective_flood_delay_ms(),
        "base_send_delay_ms": config.delay_ms,
        "queue_limit": config.queue_limit,
        "estimated_send_time": estimated_send_time,
        "items": items,
    }));
}

