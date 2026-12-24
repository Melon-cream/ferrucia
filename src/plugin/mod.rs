pub mod api;
pub mod builtin;
pub mod registry;

pub use api::{
    Capabilities, ClientAction, MenuLocation, MessageEvent, MessageType, Modifier, Plugin, PluginApi,
    PluginError, PluginFailure, PluginInvocation, SendError, SnippetSummary, PLUGIN_API_VERSION,
};
pub use registry::{InvocationOutcome, PluginDirectory, PluginRegistry};

/// Dispatches a message event to plugin hooks, drains any sends they queue into the flood
/// queue, and isolates panics so a bad plugin never stops IRC processing.
pub async fn dispatch_message_event(event: crate::plugin::api::MessageEvent) {
    let Ok(registry) = laravel::resolve::<PluginRegistry>().await else {
        return;
    };
    let Ok(manager) = laravel::resolve::<crate::services::irc_manager::IrcManager>().await else {
        return;
    };

    crate::services::plugin_service::dispatch_message_hooks(&manager, &registry, &event).await;
}
