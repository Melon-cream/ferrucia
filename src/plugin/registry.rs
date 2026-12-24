use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::api::{
    Capabilities, ClientAction, MenuLocation, MessageEvent, Modifier, Plugin, PluginApi, PluginError,
    PluginFailure, PluginInvocation, SnippetSummary, PLUGIN_API_VERSION,
};

type ShortcutFn = Arc<dyn Fn(&PluginInvocation) + Send + Sync>;
type CommandFn = Arc<dyn Fn(&PluginInvocation) + Send + Sync>;
type MenuFn = Arc<dyn Fn(&PluginInvocation) + Send + Sync>;
type MessageFn = Arc<dyn Fn(&MessageEvent) + Send + Sync>;

pub struct ShortcutDef {
    pub id: String,
    pub plugin: String,
    pub key: String,
    pub modifiers: Vec<Modifier>,
    pub description: String,
    pub handler: ShortcutFn,
}

pub struct CommandDef {
    pub name: String,
    pub plugin: String,
    pub description: String,
    pub handler: CommandFn,
}

pub struct MenuItemDef {
    pub id: String,
    pub plugin: String,
    pub menu: MenuLocation,
    pub label: String,
    pub handler: MenuFn,
}

pub struct HookDef {
    pub plugin: String,
    pub handler: MessageFn,
}

#[derive(Debug, Clone)]
pub struct OutboxItem {
    pub id: String,
    pub plugin: String,
    pub channel_id: i64,
    pub message_type: String,
    pub content: String,
}

pub struct LoadedPlugin {
    pub name: String,
    pub version: String,
    pub api_version: String,
    pub capabilities: Capabilities,
    pub plugin: Arc<Mutex<Box<dyn Plugin>>>,
}

#[derive(Default)]
pub struct RegistryState {
    pub plugins: Vec<LoadedPlugin>,
    pub shortcuts: Vec<ShortcutDef>,
    pub commands: Vec<CommandDef>,
    pub menu_items: Vec<MenuItemDef>,
    pub message_hooks: Vec<HookDef>,
    pub outbox: Vec<OutboxItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    pub api_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShortcutInfo {
    pub id: String,
    pub key: String,
    pub modifiers: Vec<&'static str>,
    pub description: String,
    pub plugin: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandInfo {
    pub name: String,
    pub description: String,
    pub plugin: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MenuItemInfo {
    pub id: String,
    pub menu: &'static str,
    pub label: String,
    pub plugin: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginDirectory {
    pub api_version: &'static str,
    pub plugins: Vec<PluginInfo>,
    pub shortcuts: Vec<ShortcutInfo>,
    pub commands: Vec<CommandInfo>,
    pub menu_items: Vec<MenuItemInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InvocationOutcome {
    pub output: Option<String>,
    pub error: Option<String>,
    pub actions: Vec<ClientAction>,
}

/// Holds every loaded plugin's registrations and the outbound message outbox.
///
/// Handlers run under `catch_unwind`, so a panicking plugin never takes down the core. Sends
/// land in `outbox` and are delivered by the core through the flood queue.
pub struct PluginRegistry {
    state: Arc<Mutex<RegistryState>>,
    load_failures: Mutex<Vec<PluginFailure>>,
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::with_plugins(super::builtin::builtin_plugins())
    }

    /// An empty registry, for tests that bring their own plugins.
    pub fn without_builtins() -> Self {
        Self::empty()
    }

    pub fn with_plugins(plugins: Vec<Box<dyn Plugin>>) -> Self {
        let registry = Self::empty();

        for plugin in plugins {
            if let Err(error) = registry.register(plugin) {
                registry
                    .load_failures
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .push(error.failure());
            }
        }

        registry
    }

    fn empty() -> Self {
        Self {
            state: Arc::new(Mutex::new(RegistryState::default())),
            load_failures: Mutex::new(Vec::new()),
        }
    }

    /// Builds a `PluginApi` bound to a plugin name and capability set, for tests that exercise
    /// API guards outside `on_load`.
    pub fn api_for(&self, plugin: &str, capabilities: Capabilities) -> PluginApi {
        PluginApi {
            state: Arc::clone(&self.state),
            plugin: plugin.to_owned(),
            capabilities,
            load_denial: Arc::new(Mutex::new(None)),
        }
    }

    pub fn load_failures(&self) -> Vec<PluginFailure> {
        self.load_failures
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    pub fn register(&self, mut plugin: Box<dyn Plugin>) -> Result<(), PluginError> {
        let name = plugin.name().trim().to_owned();
        if name.is_empty() {
            return Err(PluginError::EmptyName);
        }
        let version = plugin.version().to_owned();
        let api_version = plugin.api_version().to_owned();
        if api_version != PLUGIN_API_VERSION {
            return Err(PluginError::IncompatibleApi {
                expected: PLUGIN_API_VERSION.to_owned(),
                found: api_version,
            });
        }

        {
            let state = self.lock();
            if state.plugins.iter().any(|loaded| loaded.name == name) {
                return Err(PluginError::DuplicatePlugin(name));
            }
        }

        let capabilities = plugin.capabilities();
        let load_denial = Arc::new(Mutex::new(None));
        let api = PluginApi {
            state: Arc::clone(&self.state),
            plugin: name.clone(),
            capabilities,
            load_denial: Arc::clone(&load_denial),
        };

        let outcome = catch_unwind(AssertUnwindSafe(|| plugin.on_load(&api)));
        if let Some(capability) = *load_denial.lock().unwrap_or_else(|poison| poison.into_inner()) {
            remove_owned(&mut self.lock(), &name);
            return Err(PluginError::CapabilityDenied {
                plugin: name,
                capability,
            });
        }

        match outcome {
            Ok(()) => {
                let mut state = self.lock();
                if state.plugins.iter().any(|loaded| loaded.name == name) {
                    remove_owned(&mut state, &name);
                    return Err(PluginError::DuplicatePlugin(name));
                }
                state.plugins.push(LoadedPlugin {
                    name,
                    version,
                    api_version,
                    capabilities,
                    plugin: Arc::new(Mutex::new(plugin)),
                });
                Ok(())
            }
            Err(payload) => {
                remove_owned(&mut self.lock(), &name);
                Err(PluginError::Panicked {
                    plugin: name,
                    message: panic_message(&payload),
                })
            }
        }
    }

    /// Removes a plugin's registrations and runs its `on_unload` under `catch_unwind`.
    pub fn unload(&self, name: &str) -> Result<(), PluginError> {
        let plugin = {
            let mut state = self.lock();
            let Some(index) = state.plugins.iter().position(|loaded| loaded.name == name) else {
                return Err(PluginError::NotFound(name.to_owned()));
            };
            remove_owned(&mut state, name);
            state.plugins.remove(index).plugin
        };

        let mut plugin = plugin.lock().unwrap_or_else(|poison| poison.into_inner());
        let _ = catch_unwind(AssertUnwindSafe(|| plugin.on_unload()));
        Ok(())
    }

    pub fn describe(&self) -> PluginDirectory {
        let state = self.lock();
        PluginDirectory {
            api_version: PLUGIN_API_VERSION,
            plugins: state
                .plugins
                .iter()
                .map(|loaded| PluginInfo {
                    name: loaded.name.clone(),
                    version: loaded.version.clone(),
                    api_version: loaded.api_version.clone(),
                })
                .collect(),
            shortcuts: state
                .shortcuts
                .iter()
                .map(|def| ShortcutInfo {
                    id: def.id.clone(),
                    key: def.key.clone(),
                    modifiers: def.modifiers.iter().map(Modifier::as_str).collect(),
                    description: def.description.clone(),
                    plugin: def.plugin.clone(),
                })
                .collect(),
            commands: state
                .commands
                .iter()
                .map(|def| CommandInfo {
                    name: def.name.clone(),
                    description: def.description.clone(),
                    plugin: def.plugin.clone(),
                })
                .collect(),
            menu_items: state
                .menu_items
                .iter()
                .map(|def| MenuItemInfo {
                    id: def.id.clone(),
                    menu: def.menu.as_str(),
                    label: def.label.clone(),
                    plugin: def.plugin.clone(),
                })
                .collect(),
        }
    }

    pub fn invoke_shortcut(
        &self,
        id: &str,
        channel_id: Option<i64>,
        snippets: Vec<SnippetSummary>,
    ) -> Result<InvocationOutcome, PluginFailure> {
        let (plugin, handler) = {
            let state = self.lock();
            let Some(def) = state.shortcuts.iter().find(|def| def.id == id) else {
                return Err(PluginFailure::new("NOT_FOUND", format!("no shortcut `{id}`")));
            };
            (def.plugin.clone(), Arc::clone(&def.handler))
        };

        self.invoke_handler(&plugin, handler, channel_id, String::new(), snippets)
    }

    pub fn invoke_command(
        &self,
        name: &str,
        args: &str,
        channel_id: Option<i64>,
        snippets: Vec<SnippetSummary>,
    ) -> Result<InvocationOutcome, PluginFailure> {
        let (plugin, handler) = {
            let state = self.lock();
            let Some(def) = state.commands.iter().find(|def| def.name == name) else {
                return Err(PluginFailure::new("NOT_FOUND", format!("no command `{name}`")));
            };
            (def.plugin.clone(), Arc::clone(&def.handler))
        };

        self.invoke_handler(
            &plugin,
            handler,
            channel_id,
            args.to_owned(),
            snippets,
        )
    }

    pub fn invoke_menu_item(
        &self,
        id: &str,
        channel_id: Option<i64>,
        snippets: Vec<SnippetSummary>,
    ) -> Result<InvocationOutcome, PluginFailure> {
        let (plugin, handler) = {
            let state = self.lock();
            let Some(def) = state.menu_items.iter().find(|def| def.id == id) else {
                return Err(PluginFailure::new("NOT_FOUND", format!("no menu item `{id}`")));
            };
            (def.plugin.clone(), Arc::clone(&def.handler))
        };

        self.invoke_handler(&plugin, handler, channel_id, String::new(), snippets)
    }

    /// Calls every `on_message` hook under `catch_unwind` and returns how many panicked.
    pub fn dispatch_message(&self, event: &MessageEvent) -> usize {
        let hooks: Vec<MessageFn> = {
            let state = self.lock();
            state.message_hooks.iter().map(|hook| Arc::clone(&hook.handler)).collect()
        };

        let mut panics = 0;
        for handler in hooks {
            if catch_unwind(AssertUnwindSafe(|| handler(event))).is_err() {
                panics += 1;
            }
        }
        panics
    }

    pub fn take_outbox(&self) -> Vec<OutboxItem> {
        std::mem::take(&mut self.lock().outbox)
    }

    pub fn outbox_len(&self) -> usize {
        self.lock().outbox.len()
    }

    fn invoke_handler(
        &self,
        plugin: &str,
        handler: Arc<dyn Fn(&PluginInvocation) + Send + Sync>,
        channel_id: Option<i64>,
        args: String,
        snippets: Vec<SnippetSummary>,
    ) -> Result<InvocationOutcome, PluginFailure> {
        let capabilities = {
            let state = self.lock();
            state
                .plugins
                .iter()
                .find(|loaded| loaded.name == plugin)
                .map(|loaded| loaded.capabilities)
                .unwrap_or(Capabilities::none())
        };
        let api = PluginApi {
            state: Arc::clone(&self.state),
            plugin: plugin.to_owned(),
            capabilities,
            load_denial: Arc::new(Mutex::new(None)),
        };
        let invocation = PluginInvocation::new(api, channel_id, args, snippets);

        match catch_unwind(AssertUnwindSafe(|| handler(&invocation))) {
            Ok(()) => Ok(InvocationOutcome {
                output: invocation.output(),
                error: invocation.error(),
                actions: invocation.client_actions(),
            }),
            Err(payload) => Err(PluginFailure::new(
                "PLUGIN_PANIC",
                format!("plugin `{plugin}` panicked: {}", panic_message(&payload)),
            )),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RegistryState> {
        self.state.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

fn remove_owned(state: &mut RegistryState, plugin: &str) {
    state.shortcuts.retain(|def| def.plugin != plugin);
    state.commands.retain(|def| def.plugin != plugin);
    state.menu_items.retain(|def| def.plugin != plugin);
    state.message_hooks.retain(|hook| hook.plugin != plugin);
    state.outbox.retain(|item| item.plugin != plugin);
}

fn panic_message(payload: &Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_owned()
    }
}
