use laravel::axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use laravel::container::Inject;
use laravel::http::Response;
use serde_json::json;

use crate::irc::connection::ConnectionStatus;
use crate::models::{Channel, Network};
use crate::services::irc_manager::IrcManager;

const AUTH_TIMEOUT_SECS: u64 = 15;
const MAX_INBOUND_PER_MINUTE: usize = 100;

/// Upgrade entry point at `/ws` (ADR-006: plain Axum WebSocket in the same process).
pub async fn upgrade(manager: Inject<IrcManager>, ws: WebSocketUpgrade) -> Response {
    let hub = manager.hub().clone();
    let context = laravel::context::Context::current();

    let response = ws.on_upgrade(move |socket| async move {
        let work = session(socket, hub);
        match context {
            Some(context) => context.scope(work).await,
            None => work.await,
        }
    });

    Response::from_http(response)
}

async fn session(
    socket: WebSocket,
    hub: std::sync::Arc<crate::services::ws_hub::WsHub>,
) {
    let mut socket = socket;
    let mut broadcast = hub.subscribe();

    if !authenticate(&mut socket).await {
        let _ = socket
            .send(text(json!({
                "type": "error",
                "code": "UNAUTHORIZED",
                "message": "Invalid or missing auth token.",
                "context": {}
            })))
            .await;
        let _ = socket.send(WsMessage::Close(None)).await;
        return;
    }

    let _ = socket
        .send(text(json!({
            "type": "event",
            "event": "auth_ok",
            "timestamp": laravel::now().timestamp().to_string(),
        })))
        .await;

    let mut window_start = std::time::Instant::now();
    let mut window_count = 0usize;

    loop {
        tokio::select! {
            outgoing = broadcast.recv() => {
                match outgoing {
                    Ok(payload) => {
                        if socket.send(WsMessage::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            inbound = socket.recv() => {
                let Some(Ok(message)) = inbound else { break };

                match message {
                    WsMessage::Text(payload) => {
                        if window_start.elapsed() >= std::time::Duration::from_secs(60) {
                            window_start = std::time::Instant::now();
                            window_count = 0;
                        }
                        window_count += 1;
                        if window_count > MAX_INBOUND_PER_MINUTE {
                            let _ = socket.send(text(json!({
                                "type": "error",
                                "code": "RATE_LIMITED",
                                "message": "Too many messages on this connection.",
                                "context": {}
                            }))).await;
                            let _ = socket.send(WsMessage::Close(None)).await;
                            break;
                        }

                        if let Some(reply) = handle_client_message(payload.as_str()).await {
                            if socket.send(text(reply)).await.is_err() {
                                break;
                            }
                        }
                    }
                    WsMessage::Close(_) => break,
                    WsMessage::Ping(ping) => {
                        if socket.send(WsMessage::Pong(ping)).await.is_err() {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn authenticate(socket: &mut WebSocket) -> bool {
    let Ok(manager) = laravel::resolve::<IrcManager>().await else {
        return false;
    };
    let Some(expected) = manager.token_hash().await else {
        return false;
    };

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(AUTH_TIMEOUT_SECS);

    loop {
        let received = tokio::time::timeout_at(deadline, socket.recv()).await;
        let Ok(Some(Ok(message))) = received else {
            return false;
        };

        let WsMessage::Text(payload) = message else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(payload.as_str()) else {
            continue;
        };

        if value.get("type").and_then(|kind| kind.as_str()) != Some("auth") {
            let _ = socket
                .send(text(json!({
                    "type": "error",
                    "code": "UNAUTHORIZED",
                    "message": "The first message must be an auth message.",
                    "context": {}
                })))
                .await;
            return false;
        }

        let Some(token) = value.get("token").and_then(|token| token.as_str()) else {
            return false;
        };

        return crate::auth::matches_hash(&expected, token);
    }
}

async fn handle_client_message(raw: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let kind = value.get("type").and_then(|kind| kind.as_str())?;

    match kind {
        "send_message" => Some(handle_send_message(&value).await),
        "mark_read" => Some(handle_mark_read(&value).await),
        "connect_network" => Some(handle_connect_network(&value).await),
        "command" => Some(handle_command(&value).await),
        "shortcut" => Some(handle_shortcut(&value).await),
        other => Some(json!({
            "type": "error",
            "code": "UNKNOWN_MESSAGE",
            "message": format!("Unknown message type `{other}`."),
            "context": {}
        })),
    }
}

async fn handle_send_message(value: &serde_json::Value) -> serde_json::Value {
    let Some(channel_id) = value.get("channel_id").and_then(|id| id.as_i64()) else {
        return error_message("VALIDATION_ERROR", "channel_id is required.");
    };
    let Some(content) = value.get("content").and_then(|content| content.as_str()) else {
        return error_message("VALIDATION_ERROR", "content is required.");
    };
    let message_type = value
        .get("message_type")
        .and_then(|kind| kind.as_str())
        .unwrap_or("privmsg");

    if !crate::irc::protocol::is_sendable_content(content) {
        return error_message("VALIDATION_ERROR", "content must not be empty.");
    }

    let manager = match laravel::resolve::<IrcManager>().await {
        Ok(manager) => manager,
        Err(error) => return error_message("SERVER_ERROR", &error.to_string()),
    };

    let Ok(Some(channel)) = Channel::find(channel_id).await else {
        return error_message("NOT_FOUND", "The channel does not exist.");
    };

    if let Ok(Some(network)) = Network::find(channel.network_id).await
        && let Ok(encoding) = crate::irc::codec::EncodingName::parse(&network.encoding)
        && !crate::irc::protocol::is_sendable_message(encoding, &channel.name, content)
    {
        return error_message(
            "VALIDATION_ERROR",
            &crate::irc::flood::FloodError::MessageTooLong.to_string(),
        );
    }

    if manager.status(channel.network_id) != ConnectionStatus::Connected {
        return error_message("NOT_CONNECTED", "Not connected to the IRC network (reconnecting…) — your message was not sent.");
    }

    match manager.enqueue_message(&channel, message_type, content) {
        Ok(id) => json!({ "type": "event", "event": "queued", "id": id }),
        Err(error) => error_message(error.code(), &error.to_string()),
    }
}

async fn handle_command(value: &serde_json::Value) -> serde_json::Value {
    let Some(text) = value.get("text").and_then(|text| text.as_str()) else {
        return error_message("VALIDATION_ERROR", "text is required.");
    };
    let Some((name, args)) = parse_command(text) else {
        return error_message("VALIDATION_ERROR", "text must look like `/command args`.");
    };
    let args = args.as_str();
    let channel_id = value.get("channel_id").and_then(|id| id.as_i64());

    let Ok(registry) = laravel::resolve::<crate::plugin::PluginRegistry>().await else {
        return error_message("SERVER_ERROR", "plugin registry is unavailable.");
    };
    let Ok(manager) = laravel::resolve::<IrcManager>().await else {
        return error_message("SERVER_ERROR", "IRC manager is unavailable.");
    };

    let snippets = crate::services::plugin_service::load_snippet_summaries().await;
    match registry.invoke_command(&name, args, channel_id, snippets) {
        Ok(outcome) => {
            crate::services::plugin_service::drain_outbox(&manager, &registry).await;
            json!({
                "type": "event",
                "event": "command_result",
                "command": name,
                "output": outcome.output,
                "error": outcome.error,
                "actions": outcome.actions,
            })
        }
        Err(failure) => error_message(&failure.code, &failure.message),
    }
}

async fn handle_shortcut(value: &serde_json::Value) -> serde_json::Value {
    let Some(id) = value.get("id").and_then(|id| id.as_str()) else {
        return error_message("VALIDATION_ERROR", "id is required.");
    };
    let channel_id = value.get("channel_id").and_then(|id| id.as_i64());

    let Ok(registry) = laravel::resolve::<crate::plugin::PluginRegistry>().await else {
        return error_message("SERVER_ERROR", "plugin registry is unavailable.");
    };
    let Ok(manager) = laravel::resolve::<IrcManager>().await else {
        return error_message("SERVER_ERROR", "IRC manager is unavailable.");
    };

    let snippets = crate::services::plugin_service::load_snippet_summaries().await;
    match registry.invoke_shortcut(id, channel_id, snippets) {
        Ok(outcome) => {
            crate::services::plugin_service::drain_outbox(&manager, &registry).await;
            json!({
                "type": "event",
                "event": "shortcut_result",
                "id": id,
                "output": outcome.output,
                "error": outcome.error,
                "actions": outcome.actions,
            })
        }
        Err(failure) => error_message(&failure.code, &failure.message),
    }
}

fn parse_command(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let (name, args) = match rest.split_once(char::is_whitespace) {
        Some((name, args)) => (name, args.trim()),
        None => (rest, ""),
    };
    if name.is_empty() {
        return None;
    }
    Some((name.to_ascii_lowercase(), args.to_owned()))
}

async fn handle_mark_read(value: &serde_json::Value) -> serde_json::Value {
    let Some(channel_id) = value.get("channel_id").and_then(|id| id.as_i64()) else {
        return error_message("VALIDATION_ERROR", "channel_id is required.");
    };
    let last_message_id = value
        .get("last_message_id")
        .and_then(|id| id.as_i64())
        .unwrap_or(0);

    let manager = match laravel::resolve::<IrcManager>().await {
        Ok(manager) => manager,
        Err(error) => return error_message("SERVER_ERROR", &error.to_string()),
    };

    let last_read = manager.mark_read(channel_id, last_message_id);

    json!({
        "type": "event",
        "event": "marked_read",
        "channel_id": channel_id,
        "last_message_id": last_read,
    })
}

async fn handle_connect_network(value: &serde_json::Value) -> serde_json::Value {
    let Some(network_id) = value.get("network_id").and_then(|id| id.as_i64()) else {
        return error_message("VALIDATION_ERROR", "network_id is required.");
    };

    let manager = match laravel::resolve::<IrcManager>().await {
        Ok(manager) => manager,
        Err(error) => return error_message("SERVER_ERROR", &error.to_string()),
    };

    let Ok(Some(network)) = Network::find(network_id).await else {
        return error_message("NOT_FOUND", "The network does not exist.");
    };

    match manager.connect(&network).await {
        Ok(status) => json!({
            "type": "connection",
            "network_id": network.id,
            "status": status.as_str(),
        }),
        Err(message) => error_message("CONNECTION_ERROR", &message),
    }
}

fn error_message(code: &str, message: &str) -> serde_json::Value {
    json!({
        "type": "error",
        "code": code,
        "message": message,
        "context": {}
    })
}

fn text(value: serde_json::Value) -> WsMessage {
    WsMessage::Text(value.to_string().into())
}
