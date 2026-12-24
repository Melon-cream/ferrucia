use laravel::prelude::*;

use crate::http::handlers::ws;

/// The WebSocket route runs outside the web/api groups: it has no session or CSRF layer and
/// authenticates on its first JSON message (ADR-006).
pub fn routes(route: &mut Router) {
    route.get("/ws", ws::upgrade);
}
