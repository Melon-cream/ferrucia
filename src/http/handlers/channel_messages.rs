use laravel::container::Inject;
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::json;

use crate::actions;
use crate::http::handlers::networks::{error_body, ok_body};
use crate::irc::connection::ConnectionStatus;
use crate::models::{Channel, Message};
use crate::services::irc_manager::IrcManager;

#[laravel::input]
#[validate(anyone)]
pub struct SendMessage {
    #[validate(max_length(4096))]
    pub content: String,
    #[validate(one_of(["privmsg", "notice"]))]
    pub message_type: Sometimes<String>,
}

#[laravel::query]
pub struct HistoryParams {
    /// Return messages older than this message of the same channel.
    pub before: Option<i64>,
    /// How many messages to return: 200 by default, at most 500.
    pub limit: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct SendNotice {
    #[validate(max_length(4096))]
    pub content: String,
}

pub async fn index(
    manager: Inject<IrcManager>,
    channel: Channel,
    Query(params): Query<HistoryParams>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let limit = params
        .limit
        .and_then(|limit| u64::try_from(limit).ok())
        .filter(|limit| *limit > 0)
        .unwrap_or(actions::messages::DEFAULT_HISTORY_LIMIT)
        .min(actions::messages::MAX_HISTORY_LIMIT);

    let cursor = match params.before {
        Some(id) => match Message::find(id).await? {
            Some(message) if message.channel_id == Some(channel.id) => Some(message),
            _ => {
                return Ok((
                    StatusCode::NOT_FOUND,
                    Json(error_body(
                        "NOT_FOUND",
                        "The before message is not in this channel.",
                        json!({ "before": id }),
                    )),
                ));
            }
        },
        None => None,
    };

    let recent = actions::messages::recent_messages(&manager, &channel, limit, cursor.as_ref()).await?;

    let messages: Vec<serde_json::Value> = recent
        .iter()
        .map(|message| {
            json!({
                "id": message.id,
                "channel_id": channel.id,
                "sender": message.sender,
                "content": message.content,
                "message_type": message.message_type,
                "timestamp": message.timestamp,
                "is_outgoing": message.is_outgoing,
            })
        })
        .collect();

    Ok((StatusCode::OK, Json(ok_body(json!({ "messages": messages })))))
}

pub async fn store(
    manager: Inject<IrcManager>,
    channel: Channel,
    Valid(form): Valid<SendMessage>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let message_type = form
        .message_type
        .present()
        .cloned()
        .unwrap_or_else(|| "privmsg".to_owned());

    enqueue(manager, channel, form.content, message_type).await
}

pub async fn notice(
    manager: Inject<IrcManager>,
    channel: Channel,
    Valid(form): Valid<SendNotice>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    enqueue(manager, channel, form.content, "notice".to_owned()).await
}

async fn enqueue(
    manager: Inject<IrcManager>,
    channel: Channel,
    content: String,
    message_type: String,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    if !crate::irc::protocol::is_sendable_content(&content) {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                "The content field is required.",
                json!({ "field": "content" }),
            )),
        ));
    }

    if let Some(network) = crate::models::Network::find(channel.network_id).await?
        && let Ok(encoding) = crate::irc::codec::EncodingName::parse(&network.encoding)
        && !crate::irc::protocol::is_sendable_message(encoding, &channel.name, &content)
    {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                &crate::irc::flood::FloodError::MessageTooLong.to_string(),
                json!({ "field": "content", "max_bytes": crate::irc::protocol::MAX_IRC_LINE_BYTES }),
            )),
        ));
    }

    if manager.status(channel.network_id) != ConnectionStatus::Connected {
        return Ok((
            StatusCode::CONFLICT,
            Json(error_body(
                "NOT_CONNECTED",
                "Not connected to the IRC network (reconnecting…) — your message was not sent.",
                json!({ "network_id": channel.network_id }),
            )),
        ));
    }

    match manager.enqueue_message(&channel, &message_type, &content) {
        Ok(id) => Ok((
            StatusCode::ACCEPTED,
            Json(ok_body(json!({ "queued": true, "id": id }))),
        )),
        Err(crate::irc::flood::FloodError::MessageTooLong) => Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                &crate::irc::flood::FloodError::MessageTooLong.to_string(),
                json!({ "field": "content", "max_bytes": crate::irc::protocol::MAX_IRC_LINE_BYTES }),
            )),
        )),
        Err(error) => Ok((
            StatusCode::TOO_MANY_REQUESTS,
            Json(error_body(
                error.code(),
                &error.to_string(),
                json!({ "channel_id": channel.id }),
            )),
        )),
    }
}
