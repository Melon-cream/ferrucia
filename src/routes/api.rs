use laravel::prelude::*;

use crate::http::handlers::{
    channel_members, channel_messages, channel_parts, channels, config, flood_queue, health, highlight_words,
    network_channel_orders, network_channels,
    network_connects, network_disconnects, networks, plugins, push, search, snippets,
};
use crate::http::middleware::require_token::require_token;

pub fn routes(route: &mut Router) {
    route.get("/health", health::show);
    route.get("/config", config::show);

    route.middleware(require_token).group(|route| {
        route.get("/networks", networks::index);
        route.post("/networks", networks::store);
        route.get("/networks/{network}", networks::show);
        route.put("/networks/{network}", networks::update);
        route.patch("/networks/{network}", networks::update);
        route.delete("/networks/{network}", networks::destroy);

        route.post("/networks/{network}/connect", network_connects::store);
        route.post("/networks/{network}/disconnect", network_disconnects::store);

        route.get("/networks/{network}/channels", network_channels::index);
        route.put("/networks/{network}/channel-order", network_channel_orders::update);
        route.post("/networks/{network}/join", network_channels::store);
        route.post("/networks/{network}/part", channel_parts::store);

        route.patch("/channels/{channel}", channels::update);
        route.get("/channels/{channel}/members", channel_members::index);
        route.get("/channels/{channel}/messages", channel_messages::index);
        route.post("/channels/{channel}/messages", channel_messages::store);
        route.post("/channels/{channel}/notice", channel_messages::notice);

        route.get("/flood-queue", flood_queue::show);
        route.delete("/flood-queue/{id}", flood_queue::destroy);

        route.get("/search", search::index);

        route.post("/push/subscribe", push::subscribe);
        route.post("/push/unsubscribe", push::unsubscribe);
        route.post("/push/test", push::test);

        route.get("/highlight-words", highlight_words::index);
        route.post("/highlight-words", highlight_words::store);
        route.delete("/highlight-words/{id}", highlight_words::destroy);

        route.get("/snippets", snippets::index);
        route.post("/snippets", snippets::store);
        route.delete("/snippets/{id}", snippets::destroy);

        route.get("/plugins", plugins::index);
        route.post("/plugins/shortcuts/{id}/invoke", plugins::invoke_shortcut);
        route.post("/plugins/commands/{name}/invoke", plugins::invoke_command);
        route.post("/plugins/menu-items/{id}/invoke", plugins::invoke_menu_item);
    });
}
