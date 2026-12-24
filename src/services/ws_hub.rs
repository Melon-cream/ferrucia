use tokio::sync::broadcast;

const CHANNEL_CAPACITY: usize = 1024;

/// Fans server-pushed JSON messages out to every connected WebSocket client.
pub struct WsHub {
    sender: broadcast::Sender<String>,
}

impl WsHub {
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(CHANNEL_CAPACITY);
        Self { sender }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.sender.subscribe()
    }

    pub fn publish(&self, value: &serde_json::Value) {
        let _ = self.sender.send(value.to_string());
    }

    pub fn publish_raw(&self, text: String) {
        let _ = self.sender.send(text);
    }
}

impl Default for WsHub {
    fn default() -> Self {
        Self::new()
    }
}
