use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::registry::{OutboxItem, RegistryState};

/// Version of the plugin API. Plugins must report the same value from `Plugin::api_version`.
pub const PLUGIN_API_VERSION: &str = "1.0";

pub const MAX_COMMAND_NAME: usize = 32;
pub const MAX_SHORTCUT_KEY: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

impl Modifier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::Alt => "alt",
            Self::Shift => "shift",
            Self::Meta => "meta",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuLocation {
    ChannelContext,
    MessageContext,
    MainMenu,
}

impl MenuLocation {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ChannelContext => "channel_context",
            Self::MessageContext => "message_context",
            Self::MainMenu => "main_menu",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageType {
    Privmsg,
    Notice,
}

impl MessageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Privmsg => "privmsg",
            Self::Notice => "notice",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("notice") {
            Self::Notice
        } else {
            Self::Privmsg
        }
    }
}

/// A message the core observed (received or sent), handed to plugins that subscribed with
/// `PluginApi::on_message`.
#[derive(Debug, Clone, Serialize)]
pub struct MessageEvent {
    pub network_id: i64,
    pub channel_id: Option<i64>,
    pub sender: String,
    pub content: String,
    pub message_type: MessageType,
    pub timestamp: String,
    pub is_outgoing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientAction {
    OpenSnippetPalette,
    FocusSearch,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnippetSummary {
    pub name: String,
    pub content: String,
}

/// Declarative permissions a plugin is granted at registration. A plugin that asks for fewer
/// capabilities gets its registrations rejected with `PluginError::CapabilityDenied`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    pub shortcuts: bool,
    pub commands: bool,
    pub send_message: bool,
    pub messages: bool,
    pub menu_items: bool,
}

impl Capabilities {
    pub const fn all() -> Self {
        Self {
            shortcuts: true,
            commands: true,
            send_message: true,
            messages: true,
            menu_items: true,
        }
    }

    pub const fn none() -> Self {
        Self {
            shortcuts: false,
            commands: false,
            send_message: false,
            messages: false,
            menu_items: false,
        }
    }

    pub const fn with_commands(mut self) -> Self {
        self.commands = true;
        self
    }

    pub const fn with_send(mut self) -> Self {
        self.send_message = true;
        self
    }

    pub const fn with_shortcuts(mut self) -> Self {
        self.shortcuts = true;
        self
    }

    pub const fn with_messages(mut self) -> Self {
        self.messages = true;
        self
    }

    pub const fn with_menu_items(mut self) -> Self {
        self.menu_items = true;
        self
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum PluginError {
    #[error("plugin API version mismatch: expected {expected}, plugin reports {found}")]
    IncompatibleApi { expected: String, found: String },
    #[error("plugin name must not be empty")]
    EmptyName,
    #[error("a plugin named `{0}` is already registered")]
    DuplicatePlugin(String),
    #[error("duplicate {kind}: `{name}`")]
    Duplicate { kind: &'static str, name: String },
    #[error("plugin `{plugin}` is not allowed to register {capability}")]
    CapabilityDenied { plugin: String, capability: &'static str },
    #[error("invalid value for {field}: {reason}")]
    Invalid { field: &'static str, reason: String },
    #[error("plugin `{plugin}` panicked: {message}")]
    Panicked { plugin: String, message: String },
    #[error("no such plugin resource: `{0}`")]
    NotFound(String),
    #[error("the plugin registry is unavailable")]
    Unavailable,
}

impl PluginError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::IncompatibleApi { .. } => "INCOMPATIBLE_API",
            Self::EmptyName => "EMPTY_NAME",
            Self::DuplicatePlugin(_) => "DUPLICATE_PLUGIN",
            Self::Duplicate { .. } => "DUPLICATE_REGISTRATION",
            Self::CapabilityDenied { .. } => "CAPABILITY_DENIED",
            Self::Invalid { .. } => "INVALID_REGISTRATION",
            Self::Panicked { .. } => "PLUGIN_PANIC",
            Self::NotFound(_) => "NOT_FOUND",
            Self::Unavailable => "REGISTRY_UNAVAILABLE",
        }
    }

    pub fn failure(&self) -> PluginFailure {
        PluginFailure {
            code: self.code().to_owned(),
            message: self.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginFailure {
    pub code: String,
    pub message: String,
}

impl PluginFailure {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum SendError {
    #[error("plugin `{0}` is not allowed to send messages")]
    CapabilityDenied(String),
    #[error("message content must not be empty")]
    InvalidContent,
    #[error("channel id must be positive")]
    InvalidChannel,
    #[error("no such plugin resource: `{0}`")]
    NotFound(String),
    #[error("the plugin registry is unavailable")]
    Unavailable,
}

impl SendError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::CapabilityDenied(_) => "CAPABILITY_DENIED",
            Self::InvalidContent => "INVALID_CONTENT",
            Self::InvalidChannel => "INVALID_CHANNEL",
            Self::NotFound(_) => "NOT_FOUND",
            Self::Unavailable => "REGISTRY_UNAVAILABLE",
        }
    }
}

pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn version(&self) -> &str;

    fn api_version(&self) -> &str {
        PLUGIN_API_VERSION
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::all()
    }

    fn on_load(&mut self, api: &PluginApi);

    fn on_unload(&mut self) {}
}

/// Everything a plugin handler can see when the core invokes it.
pub struct PluginInvocation {
    pub channel_id: Option<i64>,
    pub args: String,
    pub snippets: Vec<SnippetSummary>,
    api: PluginApi,
    output: Mutex<Option<String>>,
    error: Mutex<Option<String>>,
    client_actions: Mutex<Vec<ClientAction>>,
}

impl PluginInvocation {
    pub fn new(api: PluginApi, channel_id: Option<i64>, args: String, snippets: Vec<SnippetSummary>) -> Self {
        Self {
            channel_id,
            args,
            snippets,
            api,
            output: Mutex::new(None),
            error: Mutex::new(None),
            client_actions: Mutex::new(Vec::new()),
        }
    }

    pub fn api(&self) -> &PluginApi {
        &self.api
    }

    pub fn set_output(&self, text: impl Into<String>) {
        *self.output.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(text.into());
    }

    pub fn output(&self) -> Option<String> {
        self.output.lock().unwrap_or_else(|poison| poison.into_inner()).clone()
    }

    pub fn fail(&self, message: impl Into<String>) {
        *self.error.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(message.into());
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|poison| poison.into_inner()).clone()
    }

    pub fn open_snippet_palette(&self) {
        self.push_action(ClientAction::OpenSnippetPalette);
    }

    pub fn focus_search(&self) {
        self.push_action(ClientAction::FocusSearch);
    }

    fn push_action(&self, action: ClientAction) {
        self.client_actions
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(action);
    }

    pub fn client_actions(&self) -> Vec<ClientAction> {
        self.client_actions
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }
}

/// The API handed to plugins in `Plugin::on_load` and available from `PluginInvocation::api`.
///
/// Every send goes onto the registry's outbox and is drained by the core through `IrcManager`'s
/// flood queue, so a plugin cannot bypass flood control, encoding, or logging rules.
#[derive(Clone)]
pub struct PluginApi {
    pub(super) state: Arc<Mutex<RegistryState>>,
    pub(super) plugin: String,
    pub(super) capabilities: Capabilities,
    pub(super) load_denial: Arc<Mutex<Option<&'static str>>>,
}

impl PluginApi {
    pub fn plugin_name(&self) -> &str {
        &self.plugin
    }

    pub fn api_version(&self) -> &'static str {
        PLUGIN_API_VERSION
    }

    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    pub fn register_shortcut<F>(
        &self,
        key: &str,
        modifiers: &[Modifier],
        description: &str,
        handler: F,
    ) -> Result<String, PluginError>
    where
        F: Fn(&PluginInvocation) + Send + Sync + 'static,
    {
        self.require_capability(self.capabilities.shortcuts, "shortcuts")?;
        let key = key.trim().to_ascii_lowercase();
        if key.is_empty() || key.len() > MAX_SHORTCUT_KEY {
            return Err(PluginError::Invalid {
                field: "key",
                reason: "must be 1..=32 characters".to_owned(),
            });
        }
        let id = shortcut_id(&self.plugin, &key, modifiers);
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        if state.shortcuts.iter().any(|shortcut| shortcut.id == id) {
            return Err(PluginError::Duplicate {
                kind: "shortcut",
                name: id,
            });
        }
        state.shortcuts.push(super::registry::ShortcutDef {
            id: id.clone(),
            plugin: self.plugin.clone(),
            key,
            modifiers: modifiers.to_vec(),
            description: description.trim().to_owned(),
            handler: Arc::new(handler),
        });
        Ok(id)
    }

    pub fn register_command<F>(
        &self,
        name: &str,
        description: &str,
        handler: F,
    ) -> Result<String, PluginError>
    where
        F: Fn(&PluginInvocation) + Send + Sync + 'static,
    {
        self.require_capability(self.capabilities.commands, "commands")?;
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty()
            || name.len() > MAX_COMMAND_NAME
            || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return Err(PluginError::Invalid {
                field: "command name",
                reason: "must be 1..=32 lowercase letters, digits, `-` or `_`".to_owned(),
            });
        }
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        if state.commands.iter().any(|command| command.name == name) {
            return Err(PluginError::Duplicate {
                kind: "command",
                name,
            });
        }
        state.commands.push(super::registry::CommandDef {
            name: name.clone(),
            plugin: self.plugin.clone(),
            description: description.trim().to_owned(),
            handler: Arc::new(handler),
        });
        Ok(name)
    }

    pub fn send_message(
        &self,
        channel_id: i64,
        content: &str,
        message_type: MessageType,
    ) -> Result<String, SendError> {
        if !self.capabilities.send_message {
            return Err(SendError::CapabilityDenied(self.plugin.clone()));
        }
        if channel_id <= 0 {
            return Err(SendError::InvalidChannel);
        }
        if !crate::irc::protocol::is_sendable_content(content) {
            return Err(SendError::InvalidContent);
        }
        let id = laravel::str::uuid().to_string();
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        state.outbox.push(OutboxItem {
            id: id.clone(),
            plugin: self.plugin.clone(),
            channel_id,
            message_type: message_type.as_str().to_owned(),
            content: content.to_owned(),
        });
        Ok(id)
    }

    pub fn send_notice(&self, channel_id: i64, content: &str) -> Result<String, SendError> {
        self.send_message(channel_id, content, MessageType::Notice)
    }

    pub fn on_message<F>(&self, handler: F) -> Result<(), PluginError>
    where
        F: Fn(&MessageEvent) + Send + Sync + 'static,
    {
        self.require_capability(self.capabilities.messages, "message hooks")?;
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        state.message_hooks.push(super::registry::HookDef {
            plugin: self.plugin.clone(),
            handler: Arc::new(handler),
        });
        Ok(())
    }

    pub fn register_menu_item<F>(
        &self,
        menu: MenuLocation,
        label: &str,
        handler: F,
    ) -> Result<String, PluginError>
    where
        F: Fn(&PluginInvocation) + Send + Sync + 'static,
    {
        self.require_capability(self.capabilities.menu_items, "menu items")?;
        let label = label.trim();
        if label.is_empty() || label.chars().count() > 60 {
            return Err(PluginError::Invalid {
                field: "label",
                reason: "must be 1..=60 characters".to_owned(),
            });
        }
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        let index = state.menu_items.len();
        let id = format!("{}.menu.{index}", self.plugin);
        state.menu_items.push(super::registry::MenuItemDef {
            id: id.clone(),
            plugin: self.plugin.clone(),
            menu,
            label: label.to_owned(),
            handler: Arc::new(handler),
        });
        Ok(id)
    }

    fn require_capability(&self, allowed: bool, capability: &'static str) -> Result<(), PluginError> {
        if allowed {
            Ok(())
        } else {
            let mut denial = self
                .load_denial
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if denial.is_none() {
                *denial = Some(capability);
            }
            Err(PluginError::CapabilityDenied {
                plugin: self.plugin.clone(),
                capability,
            })
        }
    }
}

pub fn shortcut_id(plugin: &str, key: &str, modifiers: &[Modifier]) -> String {
    let mut parts: Vec<&str> = modifiers.iter().map(Modifier::as_str).collect();
    parts.push(key);
    format!("{plugin}.{}", parts.join("-"))
}
