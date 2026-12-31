use laravel::db;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::handlers::network_channels;
use crate::models::{Channel, Network};

#[laravel::input]
#[validate(anyone)]
pub struct UpdateChannelOrder {
    #[validate(required, max_items(500), distinct)]
    pub channel_ids: Vec<i64>,
}

pub async fn update(
    network: Network,
    Valid(form): Valid<UpdateChannelOrder>,
) -> laravel::Result<Json<serde_json::Value>> {
    db::transaction(async |_| {
        let channels = Channel::query()
            .filter(Channel::network_id.eq(network.id))
            .order_by(Channel::id)
            .get()
            .await?;
        for mut channel in channels {
            let position = form
                .channel_ids
                .iter()
                .position(|id| *id == channel.id)
                .and_then(|index| i64::try_from(index + 1).ok());
            if channel.position != position {
                update!(channel { position }).await?;
            }
        }
        Ok(())
    })
    .await?;

    network_channels::index(network).await
}
