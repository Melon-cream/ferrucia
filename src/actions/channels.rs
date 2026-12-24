use laravel::model::{create, update};

use crate::models::Channel;

/// Finds or creates the channel row for a network and marks it joined.
pub async fn ensure_joined(network_id: i64, name: &str) -> laravel::Result<Channel> {
    if let Some(mut channel) = Channel::query()
        .filter(Channel::network_id.eq(network_id) & Channel::name.eq(name))
        .first()
        .await?
    {
        if !channel.joined {
            update!(channel { joined: true }).await?;
        }
        return Ok(channel);
    }

    create!(Channel {
        network_id,
        name: name.to_owned(),
        joined: true,
    })
    .await
}

pub async fn mark_parted(channel_id: i64) -> laravel::Result<()> {
    if let Some(mut channel) = Channel::find(channel_id).await? {
        update!(channel { joined: false }).await?;
    }

    Ok(())
}

/// Finds the channel row for a network, creating it marked joined when missing, so the next
/// connection joins it. An existing row is left as it is, and nothing is sent to IRC. The flag
/// tells whether it was created.
pub async fn ensure_exists(network_id: i64, name: &str) -> laravel::Result<(Channel, bool)> {
    if let Some(channel) = Channel::query()
        .filter(Channel::network_id.eq(network_id) & Channel::name.eq(name))
        .first()
        .await?
    {
        return Ok((channel, false));
    }

    let channel = create!(Channel {
        network_id,
        name: name.to_owned(),
        joined: true,
    })
    .await?;
    Ok((channel, true))
}
