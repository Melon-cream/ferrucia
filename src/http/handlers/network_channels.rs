use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::actions;
use crate::http::handlers::networks::{error_body, ok_body};
use crate::models::{Channel, Network};
use crate::services::irc_manager::IrcManager;

#[laravel::input]
#[validate(anyone)]
pub struct JoinChannel {
    #[validate(required, max_length(120))]
    pub channel: String,
}

pub async fn index(network: Network) -> laravel::Result<Json<serde_json::Value>> {
    let mut channels = Channel::query()
        .filter(Channel::network_id.eq(network.id))
        .order_by(Channel::id)
        .get()
        .await?;
    channels.sort_by_key(|channel| (channel.position.is_none(), channel.position));

    Ok(Json(ok_body(json!({ "channels": channels }))))
}

pub async fn store(
    manager: Inject<IrcManager>,
    network: Network,
    Valid(form): Valid<JoinChannel>,
) -> laravel::Result<Json<serde_json::Value>> {
    if let Err(message) = manager.join(network.id, &form.channel) {
        return Ok(Json(error_body("NOT_CONNECTED", &message, json!({}))));
    }

    let channel = actions::channels::ensure_joined(network.id, &form.channel).await?;

    Ok(Json(ok_body(json!({ "channel": channel }))))
}
