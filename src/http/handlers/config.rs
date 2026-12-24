use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::plugin::PluginRegistry;
use crate::services::irc_manager::IrcManager;
use crate::services::push_service::PushService;

pub async fn show(
    manager: Inject<IrcManager>,
    push: Inject<PushService>,
    registry: Inject<PluginRegistry>,
) -> Json<serde_json::Value> {
    let flood = manager.flood_config();
    let push_enabled = push.enabled();

    Json(json!({
        "success": true,
        "data": {
            "ws_path": "/ws",
            "auth_required": true,
            "flood_defaults": {
                "burst": flood.burst,
                "delay_ms": flood.delay_ms,
                "queue_limit": flood.queue_limit,
            },
            "push": {
                "enabled": push_enabled,
                "public_key": push.public_key(),
            },
            "ui": {
                "show_timestamps": true,
                "timestamp_format": "%H:%M:%S",
                "copy_include_timestamp": true,
                "default_theme": "dark",
                "themes": ["dark", "light"],
            },
            "plugin_api_version": registry.describe().api_version,
        },
        "meta": { "timestamp": laravel::now().timestamp().to_string() }
    }))
}
