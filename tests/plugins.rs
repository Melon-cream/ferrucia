use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use app::models::{Channel, Network};
use app::plugin::PluginRegistry;
use app::plugin::api::{
    Capabilities, MenuLocation, MessageEvent, MessageType, Modifier, Plugin, PluginApi, PluginInvocation,
    SendError, PLUGIN_API_VERSION,
};
use laravel::container::Inject;
use app::services::irc_manager::IrcManager;
use app::services::plugin_service;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::AsyncReadExt as _;

struct CommandPlugin {
    ran: Arc<AtomicUsize>,
}

impl Plugin for CommandPlugin {
    fn name(&self) -> &str {
        "command-plugin"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::none().with_commands().with_shortcuts().with_menu_items().with_send()
    }

    fn on_load(&mut self, api: &PluginApi) {
        let ran = Arc::clone(&self.ran);
        api.register_command("pingme", "test command", move |invocation: &PluginInvocation| {
            ran.fetch_add(1, Ordering::SeqCst);
            if let Some(channel_id) = invocation.channel_id {
                match invocation
                    .api()
                    .send_message(channel_id, "hello from plugin", MessageType::Privmsg)
                {
                    Ok(id) => invocation.set_output(format!("queued {id}")),
                    Err(error) => invocation.fail(error.to_string()),
                }
            }
        })
        .expect("command");
        api.register_shortcut("k", &[Modifier::Ctrl], "open snippet palette", |invocation| {
            invocation.open_snippet_palette();
        })
        .expect("shortcut");
        api.register_menu_item(MenuLocation::MainMenu, "Do it", |invocation| {
            invocation.focus_search();
        })
        .expect("menu item");
    }
}

struct PanicPlugin;

impl Plugin for PanicPlugin {
    fn name(&self) -> &str {
        "panic-plugin"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::none().with_commands().with_messages()
    }

    fn on_load(&mut self, api: &PluginApi) {
        api.register_command("boom", "panics", |_| panic!("boom")).expect("command");
        api.on_message(|_| panic!("hook boom")).expect("hook");
    }
}

struct OldApiPlugin;

impl Plugin for OldApiPlugin {
    fn name(&self) -> &str {
        "old-api"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn api_version(&self) -> &str {
        "0.1"
    }

    fn on_load(&mut self, _api: &PluginApi) {}
}

struct RestrictedPlugin;

impl Plugin for RestrictedPlugin {
    fn name(&self) -> &str {
        "restricted"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::none()
    }

    fn on_load(&mut self, api: &PluginApi) {
        let _ = api.register_command("denied", "denied", |_| {});
    }
}

fn command_plugin() -> (PluginRegistry, Arc<AtomicUsize>) {
    let ran = Arc::new(AtomicUsize::new(0));
    let registry = PluginRegistry::with_plugins(vec![Box::new(CommandPlugin { ran: Arc::clone(&ran) })]);
    (registry, ran)
}

#[test]
fn plugin_registers_commands_shortcuts_and_menu_items() {
    let (registry, _) = command_plugin();
    let directory = registry.describe();

    assert_eq!(directory.api_version, PLUGIN_API_VERSION);
    assert_eq!(directory.plugins.len(), 1);
    assert_eq!(directory.plugins[0].name, "command-plugin");
    assert_eq!(directory.commands[0].name, "pingme");
    assert_eq!(directory.shortcuts[0].id, "command-plugin.ctrl-k");
    assert_eq!(directory.shortcuts[0].modifiers, vec!["ctrl"]);
    assert_eq!(directory.menu_items[0].label, "Do it");
    assert!(registry.load_failures().is_empty());
}

#[test]
fn plugin_send_is_queued_in_the_outbox_not_sent_directly() {
    let (registry, ran) = command_plugin();

    let outcome = registry
        .invoke_command("pingme", "", Some(42), Vec::new())
        .expect("invoked");
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert!(outcome.output.as_deref().unwrap().starts_with("queued "));
    assert_eq!(registry.outbox_len(), 1);

    let items = registry.take_outbox();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].channel_id, 42);
    assert_eq!(items[0].content, "hello from plugin");
    assert_eq!(items[0].message_type, "privmsg");
    assert_eq!(items[0].plugin, "command-plugin");
}

#[test]
fn plugin_shortcut_and_menu_invocation_return_client_actions() {
    let (registry, _) = command_plugin();

    let outcome = registry
        .invoke_shortcut("command-plugin.ctrl-k", None, Vec::new())
        .expect("shortcut");
    let actions = serde_json::to_value(&outcome.actions).expect("json");
    assert_eq!(actions[0]["type"], "open_snippet_palette");

    let outcome = registry
        .invoke_menu_item("command-plugin.menu.0", None, Vec::new())
        .expect("menu");
    let actions = serde_json::to_value(&outcome.actions).expect("json");
    assert_eq!(actions[0]["type"], "focus_search");
}

#[test]
fn plugin_panic_is_isolated_and_core_keeps_working() {
    let registry = PluginRegistry::with_plugins(vec![
        Box::new(PanicPlugin),
        Box::new(CommandPlugin { ran: Arc::new(AtomicUsize::new(0)) }),
    ]);

    let failure = registry
        .invoke_command("boom", "", None, Vec::new())
        .expect_err("panic surfaces as failure");
    assert_eq!(failure.code, "PLUGIN_PANIC");
    assert!(failure.message.contains("boom"));

    let ok = registry
        .invoke_command("pingme", "", None, Vec::new())
        .expect("other plugin works");
    assert!(ok.error.is_none());

    let panics = registry.dispatch_message(&MessageEvent {
        network_id: 1,
        channel_id: Some(2),
        sender: "nick".to_owned(),
        content: "hi".to_owned(),
        message_type: MessageType::Privmsg,
        timestamp: "2026-12-19T00:00:00Z".to_owned(),
        is_outgoing: false,
    });
    assert_eq!(panics, 1);
}

#[test]
fn incompatible_api_version_and_capabilities_are_rejected() {
    let registry = PluginRegistry::with_plugins(vec![Box::new(OldApiPlugin)]);
    let failures = registry.load_failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].code, "INCOMPATIBLE_API");
    assert_eq!(registry.describe().plugins.len(), 0);

    let registry = PluginRegistry::with_plugins(vec![Box::new(RestrictedPlugin)]);
    let failures = registry.load_failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].code, "CAPABILITY_DENIED");
    assert_eq!(registry.describe().commands.len(), 0);
}

#[test]
fn plugin_send_validates_capability_and_content() {
    let registry = PluginRegistry::with_plugins(vec![Box::new(CommandPlugin {
        ran: Arc::new(AtomicUsize::new(0)),
    })]);

    let denied = registry.api_for("restricted", Capabilities::none());
    assert!(matches!(
        denied.send_message(1, "hi", MessageType::Privmsg),
        Err(SendError::CapabilityDenied(_))
    ));

    let api = registry.api_for("command-plugin", Capabilities::none().with_send());
    assert!(matches!(
        api.send_message(0, "hi", MessageType::Privmsg),
        Err(SendError::InvalidChannel)
    ));
    assert!(matches!(
        api.send_message(1, "", MessageType::Privmsg),
        Err(SendError::InvalidContent)
    ));
    assert!(api.send_message(1, "\u{3000}", MessageType::Privmsg).is_ok());
}

#[laravel::test]
async fn plugin_send_reaches_the_irc_peer_through_the_flood_queue(app: Application) -> laravel::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("listener");
    let port = listener.local_addr().expect("addr").port();

    let network = create!(Network {
        name: "plugintest",
        server_host: "127.0.0.1",
        server_port: i64::from(port),
        use_tls: false,
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await?;
    let channel = create!(Channel {
        network_id: network.id,
        name: "#plug",
        joined: true,
    })
    .await?;

    let manager: Inject<IrcManager> = app.resolve::<IrcManager>().await;
    let status = manager.connect(&network).await.expect("connect");
    assert_eq!(status.as_str(), "connected");

    let (mut peer, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("accepted")
        .expect("stream");

    let registry: Inject<PluginRegistry> = app.resolve::<PluginRegistry>().await;
    registry
        .register(Box::new(CommandPlugin {
            ran: Arc::new(AtomicUsize::new(0)),
        }))
        .expect("registered");
    let snippets = plugin_service::load_snippet_summaries().await;
    let outcome = registry
        .invoke_command("pingme", "", Some(channel.id), snippets)
        .expect("invoked");
    assert!(outcome.error.is_none());
    plugin_service::drain_outbox(&manager, &registry).await;
    assert_eq!(registry.outbox_len(), 0);

    let mut buf = vec![0u8; 4096];
    let mut collected = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !collected.contains("PRIVMSG #plug :hello from plugin") {
        let read = tokio::time::timeout_at(deadline, peer.read(&mut buf)).await;
        match read {
            Ok(Ok(0)) | Err(_) => break,
            Ok(Ok(n)) => collected.push_str(&String::from_utf8_lossy(&buf[..n])),
            Ok(Err(_)) => break,
        }
    }
    assert!(
        collected.contains("PRIVMSG #plug :hello from plugin"),
        "peer received: {collected:?}"
    );

    manager.disconnect(network.id);

    Ok(())
}

#[laravel::test]
async fn snippets_and_plugin_endpoints_work(app: Application) -> laravel::Result<()> {
    app.get("/api/plugins")
        .token("test-token")
        .await
        .assert_ok()
        .assert_json_path("data.api_version", PLUGIN_API_VERSION)
        .assert_json_path("data.plugins.0.name", "shortcut-plugin");

    let created = app
        .post("/api/snippets")
        .token("test-token")
        .json(json!({ "name": "greet", "content": "hello there" }))
        .await;
    created.assert_created();
    let id = created.json()["data"]["snippet"]["id"].as_i64().expect("id");

    app.get("/api/snippets")
        .token("test-token")
        .await
        .assert_ok()
        .assert_json_path("data.snippets.0.name", "greet");

    let network = create!(Network {
        name: "localtest",
        server_host: "ergo",
        nickname: "webtest",
        encoding: "utf-8",
    })
    .await?;
    let channel = create!(Channel {
        network_id: network.id,
        name: "#plug",
        joined: true,
    })
    .await?;

    app.post("/api/plugins/commands/snippet/invoke")
        .token("test-token")
        .json(json!({ "channel_id": channel.id, "args": "greet" }))
        .await
        .assert_ok()
        .assert_json_path_where("data.output", |output: String| output.starts_with("queued snippet `greet`"));

    app.delete(&format!("/api/snippets/{id}"))
        .token("test-token")
        .await
        .assert_ok();
    app.delete(&format!("/api/snippets/{id}"))
        .token("test-token")
        .await
        .assert_not_found();

    app.post("/api/snippets")
        .token("test-token")
        .json(json!({ "name": "empty", "content": "" }))
        .await
        .assert_status(422);

    app.post("/api/plugins/commands/nope/invoke")
        .token("test-token")
        .json(json!({ "args": "" }))
        .await
        .assert_not_found();

    app.get("/api/plugins").await.assert_unauthorized();

    Ok(())
}
