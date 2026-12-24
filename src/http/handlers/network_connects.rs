use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::{error_body, ok_body};
use crate::models::Network;
use crate::services::irc_manager::IrcManager;

pub async fn store(
    manager: Inject<IrcManager>,
    network: Network,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    match manager.connect(&network).await {
        Ok(status) => Ok((
            StatusCode::OK,
            Json(ok_body(json!({
                "network_id": network.id,
                "status": status.as_str(),
            }))),
        )),
        Err(message) => Ok((
            StatusCode::BAD_REQUEST,
            Json(error_body("CONNECTION_ERROR", &message, json!({}))),
        )),
    }
}
