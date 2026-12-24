use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::ok_body;
use crate::models::Network;
use crate::services::irc_manager::IrcManager;

#[laravel::input]
#[validate(anyone)]
pub struct PartChannel {
    #[validate(required, max_length(120))]
    pub channel: String,
}

/// Leaves a channel: sends PART on the live connection and marks the stored channel not joined.
pub async fn store(
    manager: Inject<IrcManager>,
    network: Network,
    Valid(form): Valid<PartChannel>,
) -> laravel::Result<Json<serde_json::Value>> {
    let _ = manager.part(network.id, &form.channel);

    if let Some(channel) = crate::models::Channel::query()
        .filter(
            crate::models::Channel::network_id
                .eq(network.id)
                & crate::models::Channel::name.eq(form.channel.as_str()),
        )
        .first()
        .await?
    {
        crate::actions::channels::mark_parted(channel.id).await?;
    }

    Ok(Json(ok_body(json!({ "parted": form.channel }))))
}
