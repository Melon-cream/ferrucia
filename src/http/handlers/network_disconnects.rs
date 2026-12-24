use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::ok_body;
use crate::models::Network;
use crate::services::irc_manager::IrcManager;

pub async fn store(manager: Inject<IrcManager>, network: Network) -> Json<serde_json::Value> {
    manager.disconnect(network.id);

    Json(ok_body(json!({
        "network_id": network.id,
        "status": "disconnected",
    })))
}
