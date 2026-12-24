use crate::models::{Channel, Snippet};
use crate::plugin::api::SnippetSummary;
use crate::plugin::registry::PluginRegistry;
use crate::services::irc_manager::IrcManager;

/// Empties the registry's outbox into the flood queue through `IrcManager`. Every plugin send
/// passes here, so flood limits, encoding and log rules cannot be bypassed.
pub async fn drain_outbox(manager: &IrcManager, registry: &PluginRegistry) {
    for item in registry.take_outbox() {
        let Ok(Some(channel)) = Channel::find(item.channel_id).await else {
            manager.hub().publish(&serde_json::json!({
                "type": "error",
                "code": "UNKNOWN_CHANNEL",
                "message": format!("plugin `{}` sent to unknown channel {}", item.plugin, item.channel_id),
                "context": { "plugin": item.plugin },
            }));
            continue;
        };

        if manager.status(channel.network_id) != crate::irc::connection::ConnectionStatus::Connected {
            manager.hub().publish(&serde_json::json!({
                "type": "error",
                "code": "NOT_CONNECTED",
                "message": format!("plugin `{}` send skipped: the network is not connected", item.plugin),
                "context": { "plugin": item.plugin, "channel_id": channel.id },
            }));
            continue;
        }

        if let Err(error) = manager.enqueue_message(&channel, &item.message_type, &item.content) {
            manager.hub().publish(&serde_json::json!({
                "type": "error",
                "code": error.code(),
                "message": error.to_string(),
                "context": { "plugin": item.plugin, "channel_id": channel.id },
            }));
        }
    }
}

pub async fn load_snippet_summaries() -> Vec<SnippetSummary> {
    match Snippet::all().await {
        Ok(snippets) => snippets
            .into_iter()
            .map(|snippet| SnippetSummary {
                name: snippet.name,
                content: snippet.content,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub async fn dispatch_message_hooks(
    manager: &IrcManager,
    registry: &PluginRegistry,
    event: &crate::plugin::api::MessageEvent,
) {
    if registry.dispatch_message(event) > 0 {
        manager.hub().publish(&serde_json::json!({
            "type": "error",
            "code": "PLUGIN_PANIC",
            "message": "a plugin message hook panicked and was isolated",
            "context": {},
        }));
    }
    drain_outbox(manager, registry).await;
}
