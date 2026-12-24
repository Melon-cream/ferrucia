use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::ok_body;
use crate::models::Channel;
use crate::services::irc_manager::IrcManager;

/// `GET /api/channels/{channel}/members`: the channel's known members with status prefixes.
pub async fn index(
    manager: Inject<IrcManager>,
    channel: Channel,
) -> Json<serde_json::Value> {
    let members = manager.channel_members(&channel);
    Json(ok_body(json!({
        "channel_id": channel.id,
        "channel": channel.name,
        "members": members,
    })))
}
