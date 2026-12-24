use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::{error_body, ok_body};
use crate::services::irc_manager::IrcManager;

pub async fn show(manager: Inject<IrcManager>) -> Json<serde_json::Value> {
    let network_ids = manager.connected_network_ids();
    let mut queues = Vec::new();

    for network_id in network_ids {
        let (queue_length, config, estimated_send_time) = manager.flood_summary(network_id);
        let effective_delay_ms = manager.effective_flood_delay_ms(network_id);
        let items: Vec<serde_json::Value> = manager
            .queued_messages(network_id)
            .iter()
            .map(|message| {
                json!({
                    "id": message.id,
                    "channel_id": message.channel_id,
                    "channel": message.channel_name,
                    "message_type": message.message_type,
                    "status": message.status.as_str(),
                })
            })
            .collect();

        queues.push(json!({
            "network_id": network_id,
            "queue_length": queue_length,
            "max_burst": config.burst,
            "send_delay_ms": effective_delay_ms,
            "base_send_delay_ms": config.delay_ms,
            "queue_limit": config.queue_limit,
            "estimated_send_time": estimated_send_time,
            "items": items,
        }));
    }

    let defaults = manager.flood_config();

    Json(ok_body(json!({
        "queues": queues,
        "defaults": {
            "max_burst": defaults.burst,
            "send_delay_ms": defaults.delay_ms,
            "queue_limit": defaults.queue_limit,
        }
    })))
}

pub async fn destroy(
    manager: Inject<IrcManager>,
    Params(id): Params<String>,
) -> (StatusCode, Json<serde_json::Value>) {
    if manager.cancel_queued(&id) {
        (
            StatusCode::OK,
            Json(ok_body(json!({ "cancelled": true, "id": id }))),
        )
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(error_body(
                "NOT_FOUND",
                "The queued message does not exist.",
                json!({ "id": id }),
            )),
        )
    }
}
