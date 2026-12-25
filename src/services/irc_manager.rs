use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::config::irc::IrcConfig;
use crate::irc::codec::EncodingName;
use crate::irc::connection::{self, ConnectionStatus, NetworkRuntime, NetworkSettings};
use crate::irc::flood::FloodConfig;
use crate::irc::members::{ChannelMember, MemberStore};
use crate::irc::sasl::{self, PlainCredentials};
use crate::log::storage::LogSettings;
use crate::models::{Channel, Network};
use crate::services::ws_hub::WsHub;

const CONNECT_SETTLE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);

pub struct IrcManager {
    hub: Arc<WsHub>,
    config: IrcConfig,
    log_root: PathBuf,
    runtimes: Mutex<HashMap<i64, Arc<NetworkRuntime>>>,
    last_read: Mutex<HashMap<i64, i64>>,
    pending_carry: Mutex<HashMap<i64, Vec<crate::irc::flood::QueuedMessage>>>,
    members: Arc<MemberStore>,
}

impl IrcManager {
    pub fn new(hub: Arc<WsHub>, config: IrcConfig, log_root: PathBuf) -> Self {
        Self {
            hub,
            config,
            log_root,
            runtimes: Mutex::new(HashMap::new()),
            last_read: Mutex::new(HashMap::new()),
            pending_carry: Mutex::new(HashMap::new()),
            members: Arc::new(MemberStore::new()),
        }
    }

    pub fn hub(&self) -> &Arc<WsHub> {
        &self.hub
    }

    pub fn log_root(&self) -> PathBuf {
        self.log_root.clone()
    }

    pub fn log_settings(&self) -> LogSettings {
        LogSettings::new(self.log_root.clone(), &self.config)
    }

    pub fn flood_config(&self) -> FloodConfig {
        FloodConfig {
            burst: self.config.flood_burst,
            delay_ms: self.config.flood_delay_ms,
            queue_limit: self.config.flood_limit,
        }
        .normalized()
    }

    /// Channel members known from NAMES and JOIN/PART/QUIT/NICK, keyed by the channel row.
    pub fn channel_members(&self, channel: &Channel) -> Vec<ChannelMember> {
        self.members.list(channel.network_id, &channel.name)
    }

    pub fn member_store(&self) -> &Arc<MemberStore> {
        &self.members
    }

    pub fn status(&self, network_id: i64) -> ConnectionStatus {
        self.runtime(network_id)
            .map(|runtime| runtime.status())
            .unwrap_or(ConnectionStatus::Disconnected)
    }

    pub fn runtime(&self, network_id: i64) -> Option<Arc<NetworkRuntime>> {
        self.runtimes
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(&network_id)
            .cloned()
    }

    pub async fn connect(&self, network: &Network) -> Result<ConnectionStatus, String> {
        if let Some(runtime) = self.runtime(network.id) {
            match runtime.status() {
                ConnectionStatus::Connected | ConnectionStatus::Connecting | ConnectionStatus::Reconnecting => {
                    return Ok(runtime.wait_for_connect_result(CONNECT_SETTLE_TIMEOUT).await);
                }
                ConnectionStatus::Disconnected => {
                    runtime.close();
                    let pending = runtime.take_pending();
                    if !pending.is_empty() {
                        self.pending_carry
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner())
                            .insert(network.id, pending);
                    }
                    self.runtimes
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .remove(&network.id);
                }
            }
        }

        let encoding = EncodingName::parse(&network.encoding).map_err(|error| error.to_string())?;
        let port = u16::try_from(network.server_port).map_err(|_| format!("invalid IRC port {}", network.server_port))?;

        let settings = NetworkSettings {
            network_id: network.id,
            network_name: network.name.clone(),
            host: network.server_host.clone(),
            port,
            use_tls: network.use_tls,
            encoding,
            nickname: network.nickname.clone(),
            username: network.username.clone().unwrap_or_else(|| network.nickname.clone()),
            realname: network.realname.clone().unwrap_or_else(|| network.nickname.clone()),
            password: network.password.as_ref().map(|password| password.as_str().to_owned()),
            sasl: network
                .sasl_mechanism
                .as_deref()
                .filter(|mechanism| *mechanism == sasl::PLAIN)
                .and(network.sasl_credentials.as_ref())
                .and_then(|stored| PlainCredentials::from_stored(stored.as_str())),
            log: self.log_settings(),
            flood: self.flood_config(),
        };

        let runtime = connection::spawn_network(settings, Arc::clone(&self.hub), Arc::clone(&self.members));
        let carry = self
            .pending_carry
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&network.id);
        if let Some(items) = carry {
            runtime.restore_pending(items);
        }
        self.runtimes
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(network.id, Arc::clone(&runtime));

        Ok(runtime.wait_for_connect_result(CONNECT_SETTLE_TIMEOUT).await)
    }

    pub fn disconnect(&self, network_id: i64) {
        let runtime = self
            .runtimes
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&network_id);

        if let Some(runtime) = runtime {
            runtime.close();
            let pending = runtime.take_pending();
            if !pending.is_empty() {
                self.pending_carry
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .insert(network_id, pending);
            }
        }
    }

    pub fn join(&self, network_id: i64, channel_name: &str) -> Result<(), String> {
        let runtime = self
            .runtime(network_id)
            .ok_or_else(|| "the network is not connected".to_owned())?;

        runtime.send_line(&format!("JOIN {channel_name}"))
    }

    pub fn part(&self, network_id: i64, channel_name: &str) -> Result<(), String> {
        let runtime = self
            .runtime(network_id)
            .ok_or_else(|| "the network is not connected".to_owned())?;

        runtime.send_line(&format!("PART {channel_name}"))
    }

    pub fn enqueue_message(
        &self,
        channel: &Channel,
        message_type: &str,
        content: &str,
    ) -> Result<String, crate::irc::flood::FloodError> {
        let runtime = self
            .runtime(channel.network_id)
            .ok_or_else(|| crate::irc::flood::FloodError::QueueFull(0))?;

        if !crate::irc::protocol::is_sendable_message(runtime.settings.encoding, &channel.name, content) {
            return Err(crate::irc::flood::FloodError::MessageTooLong);
        }

        runtime.enqueue(channel.id, &channel.name, message_type, content)
    }

    pub fn effective_flood_delay_ms(&self, network_id: i64) -> u64 {
        match self.runtime(network_id) {
            Some(runtime) => runtime.effective_flood_delay_ms(),
            None => self.flood_config().delay_ms,
        }
    }

    pub fn queued_messages(&self, network_id: i64) -> Vec<crate::irc::flood::QueuedMessage> {
        match self.runtime(network_id) {
            Some(runtime) => runtime.queued_messages(),
            None => Vec::new(),
        }
    }

    pub fn cancel_queued(&self, id: &str) -> bool {
        let network_ids = self.connected_network_ids();
        for network_id in network_ids {
            if let Some(runtime) = self.runtime(network_id)
                && runtime.cancel_queued(id)
            {
                return true;
            }
        }
        false
    }

    pub fn flood_summary(&self, network_id: i64) -> (usize, FloodConfig, Option<String>) {
        match self.runtime(network_id) {
            Some(runtime) => runtime.flood_summary(),
            None => (0, self.flood_config(), None),
        }
    }

    pub fn connected_network_ids(&self) -> Vec<i64> {
        self.runtimes
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .keys()
            .copied()
            .collect()
    }

    pub fn mark_read(&self, channel_id: i64, last_message_id: i64) -> i64 {
        let mut map = self.last_read.lock().unwrap_or_else(|poison| poison.into_inner());
        let entry = map.entry(channel_id).or_insert(0);
        if last_message_id > *entry {
            *entry = last_message_id;
        }
        *entry
    }

    pub fn last_read(&self, channel_id: i64) -> i64 {
        self.last_read
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(&channel_id)
            .copied()
            .unwrap_or(0)
    }

    /// The legacy plaintext `IRC_TOKEN`, read only until a hash is stored in the database.
    pub fn env_token(&self) -> Option<&str> {
        self.config.token.as_deref().filter(|token| !token.is_empty())
    }

    pub async fn token_hash(&self) -> Option<String> {
        crate::auth::expected_hash(self.env_token()).await
    }
}
