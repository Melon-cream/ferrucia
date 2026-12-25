# Contributing

## Layout

- `src/app.rs`: application configuration, routing, middleware and migrations
- `src/routes/`, `src/http/handlers/`, `src/http/middleware/`: HTTP and WebSocket entry points
- `src/irc/`: protocol parsing, encodings, flood control, the per-network connection task
- `src/log/`: text log storage and log import
- `src/actions/`, `src/services/`, `src/models/`, `src/config/`: domain logic, shared services, models, settings
- `src/plugin/`, `src/push/`: the plugin API and Web Push
- `resources/views/index.html`, `public/`: the single page, its vanilla JS, CSS and service worker
- `database/migrations/`: forward-only migrations
- `tests/`: feature tests and direct tests of components
- `docs/`: user and contributor documentation

## Run locally

No `.env` is required: `APP_KEY` is generated on first start into `storage/app/app.key`
(and every other key has a default; see [docs/configuration.md](docs/configuration.md)).
`.env*` files are not tracked.

```sh
cargo run -- migrate
cargo run -- token:generate        # prints the login token once and stores its hash
cargo run
```

The server listens on `127.0.0.1:8000`. Set `SERVER_HOST=0.0.0.0` and `SERVER_PORT=3000` to serve
on another address. Every setting is listed in [docs/configuration.md](docs/configuration.md).

There is no Node.js toolchain: the browser code in `public/` is served as is. Static assets are
cache-busted by a content hash computed at boot (`?v=<8 hex>` on every asset URL), so a new
build reaches open tabs without a manual cache clear.

For IRC tests, run a local IRC server instead of joining a public
network.

## Build and test

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests run against a per-process SQLite copy under the temp directory; nothing touches
`storage/app/database.sqlite`. Write HTTP feature tests (`app.get`, `app.post`) with the
framework's subsystem fakes, and test jobs, listeners and pure components directly in their own
test files. Test app behaviour, not the framework.

## Code conventions

- Read the installed Laravel for Rust docs before using a framework API; do not infer it from
  Laravel PHP or other Rust frameworks.
- Match the patterns of sibling files. Keep a model's factory and policy in the model's file.
- Keep handlers resource-oriented (`index`, `show`, `store`, `update`, `destroy`). An operation
  that does not fit gets its own sub-resource handler module.
- Prefer clear domain names, short functions and shallow structure. No speculative layers.
- Comments only for a non-obvious why or a constraint imposed from outside the code.
- UI changes follow [docs/DESIGN.md](docs/DESIGN.md), including the mobile
  checks at 768px and below.

## Upgrading Laravel for Rust

The crate is pinned in `Cargo.toml` (`laravel-rust = { version = "0.4", ... }`). Releases are beta
and may break APIs, so before raising the version:

1. Read `docs/upgrade.md` of the new version (it ships inside the crate).
2. Check the areas that change most: `src/app.rs` (routing, middleware, auth, error
   registration), `src/http/handlers/`, `src/models/`, `src/config/` (macros), and `src/testing.rs`.
3. Raise the version and get `cargo build` and `cargo test` green before merging.

## Plugin API (v1)

Plugins are statically linked Rust types that implement `app::plugin::Plugin`. The built-in
examples live in `src/plugin/builtin.rs`.

### Adding a plugin

1. Add a module under `src/plugin/` (or anywhere the crate compiles) with a struct implementing
   `Plugin`:

```rust
use app::plugin::api::{Capabilities, Plugin, PluginApi, PluginInvocation};
use app::plugin::api::{MessageType, PLUGIN_API_VERSION};

pub struct Greeter;

impl Plugin for Greeter {
    fn name(&self) -> &str {
        "greeter"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn api_version(&self) -> &str {
        PLUGIN_API_VERSION
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::none().with_commands().with_send()
    }

    fn on_load(&mut self, api: &PluginApi) {
        let _ = api.register_command("greet", "Say hello", |invocation: &PluginInvocation| {
            if let Some(channel_id) = invocation.channel_id {
                match invocation
                    .api()
                    .send_message(channel_id, "hello", MessageType::Privmsg)
                {
                    Ok(id) => invocation.set_output(id),
                    Err(error) => invocation.fail(error.to_string()),
                }
            }
        });
    }
}
```

2. Add it to `builtin_plugins()` in `src/plugin/builtin.rs`:

```rust
pub fn builtin_plugins() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(ShortcutPlugin), Box::new(SnippetPlugin), Box::new(Greeter)]
}
```

### Rules the core enforces

- `api_version()` must equal `PLUGIN_API_VERSION`; anything else fails the load with
  `INCOMPATIBLE_API`.
- Request each capability you use via `capabilities()`. Registrations outside the granted set fail
  with `CAPABILITY_DENIED` and are not stored.
- `send_message` / `send_notice` only enqueue into the registry outbox, which the core drains
  through the network's flood queue (`IrcManager::enqueue_message`). There is no other send path.
  Encoding conversion and log writes happen in the core after the queue, so a plugin cannot
  bypass flood control, ISO-2022-JP handling, or log rules.
- Every `on_load`, `on_unload`, command, shortcut, menu item and message hook runs under
  `catch_unwind`. A panicking plugin is isolated and reported as `PLUGIN_PANIC`; the connection
  and other plugins keep working.
- `register_command` names allow `[a-z0-9_-]` (1..=32 chars) and must be unique across plugins;
  duplicate registrations fail with `DUPLICATE_REGISTRATION`.

### Hooks available to a plugin

| API | Capability |
| --- | --- |
| `register_shortcut(key, modifiers, description, handler)` | `shortcuts` |
| `register_command(name, description, handler)` | `commands` |
| `register_menu_item(menu, label, handler)` | `menu_items` |
| `send_message` / `send_notice` | `send_message` |
| `on_message(handler)` | `messages` |

Handlers receive a `PluginInvocation` with `channel_id`, `args`, `snippets`, plus
`set_output`, `fail`, and client actions (`open_snippet_palette`, `focus_search`) that the browser
executes when the invocation returns.

### HTTP / WebSocket surface

- `GET /api/plugins` lists the API version, loaded plugins, shortcuts, commands and menu items.
- `POST /api/plugins/commands/{name}/invoke` and `POST /api/plugins/shortcuts/{id}/invoke` (and
  `menu-items/{id}`) run a handler with `{ channel_id, args }`.
- Over the WebSocket, `{type: "command", text: "/snippet greet", channel_id}` and
  `{type: "shortcut", id, channel_id}` do the same.
