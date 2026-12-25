use std::sync::Arc;

use laravel::http::client;
use laravel::time::ToSpan;

use crate::config::push::PushConfig;
use crate::models::{HighlightWord, Network, PushSubscription};
use crate::push::vapid::{self, VapidKeys};
use crate::push::webpush;

/// A notification candidate produced by message ingestion.
#[derive(Debug, Clone)]
pub struct NotificationCandidate {
    pub network_id: i64,
    pub channel_id: i64,
    pub channel_name: String,
    pub sender: String,
    pub content: String,
    pub is_outgoing: bool,
    pub timestamp: String,
}

pub struct PushService {
    config: PushConfig,
    keys: Option<Arc<VapidKeys>>,
    vapid_error: Option<String>,
    base_path: String,
}

impl PushService {
    pub fn new(config: PushConfig) -> Self {
        let (keys, vapid_error) = match VapidKeys::from_config(&config) {
            Ok(keys) => (Some(Arc::new(keys)), None),
            Err(error) => (None, Some(error.to_string())),
        };

        Self {
            config,
            keys,
            vapid_error,
            base_path: String::new(),
        }
    }

    /// Prefixes notification URLs, so the service worker opens the page under the proxy path.
    pub fn with_base_path(mut self, base_path: String) -> Self {
        self.base_path = base_path;
        self
    }

    pub fn enabled(&self) -> bool {
        self.keys.is_some()
    }

    pub fn config(&self) -> &PushConfig {
        &self.config
    }

    pub fn public_key(&self) -> Option<&str> {
        self.keys.as_ref().map(|keys| keys.public_key_b64())
    }

    pub fn vapid_error(&self) -> Option<&str> {
        self.vapid_error.as_deref()
    }

    /// Whether a message should notify according to FR-058: own nick mention, a highlight word,
    /// or a private message. Outgoing messages never notify.
    pub fn should_notify(
        &self,
        candidate: &NotificationCandidate,
        own_nick: Option<&str>,
        words: &[HighlightWord],
    ) -> Option<String> {
        if candidate.is_outgoing {
            return None;
        }

        if candidate.channel_name.starts_with('#') {
            if let Some(nick) = own_nick
                && !nick.is_empty()
                && contains_word(&candidate.content, nick)
            {
                return Some(format!("{nick} mentioned in {}", candidate.channel_name));
            }

            for word in words.iter().filter(|word| word.is_enabled) {
                if highlight_matches(word, &candidate.content) {
                    return Some(format!("Highlight `{}` in {}", word.word, candidate.channel_name));
                }
            }

            None
        } else {
            Some(format!("Private message from {}", candidate.sender))
        }
    }

    /// `url` is an app path such as `/channels/3`; the payload carries it under the base path.
    pub fn notification_payload(&self, title: &str, body: &str, url: &str) -> serde_json::Value {
        serde_json::json!({
            "title": title,
            "body": body,
            "data": { "url": format!("{}{url}", self.base_path) },
            "tag": format!("irc-{url}"),
            "requireInteraction": false,
        })
    }

    /// Sends the payload to every subscription. Returns (sent, removed) counts.
    pub async fn send_to_all(&self, title: &str, body: &str, url: &str) -> (usize, usize) {
        let Some(keys) = &self.keys else {
            return (0, 0);
        };

        let subscriptions = match PushSubscription::all().await {
            Ok(subscriptions) => subscriptions,
            Err(_) => return (0, 0),
        };

        let payload_text = self.notification_payload(title, body, url).to_string();

        let mut sent = 0usize;
        let mut removed = 0usize;
        for subscription in subscriptions {
            match send_to_subscription(keys, &subscription, &payload_text).await {
                SendOutcome::Sent => sent += 1,
                SendOutcome::Gone => {
                    let _ = subscription.delete().await;
                    removed += 1;
                }
                SendOutcome::Failed => {}
            }
        }

        (sent, removed)
    }
}

/// Resolves the application's PushService and sends a notification if the candidate matches a
/// condition (own nick mention, highlight word, or private message). Failures are ignored so the
/// IRC connection never breaks because of push delivery.
pub async fn dispatch_notification(candidate: NotificationCandidate) {
    let Ok(push) = laravel::resolve::<PushService>().await else {
        return;
    };
    if !push.enabled() || candidate.is_outgoing {
        return;
    }

    let words = HighlightWord::query()
        .filter(HighlightWord::is_enabled.eq(true))
        .get()
        .await
        .unwrap_or_default();

    let own_nick = if candidate.channel_id > 0 {
        Network::find(candidate.network_id)
            .await
            .ok()
            .flatten()
            .map(|network| network.nickname)
    } else {
        None
    };

    let Some(reason) = push.should_notify(&candidate, own_nick.as_deref(), &words) else {
        return;
    };

    let title = format!("{} @ {}", candidate.channel_name, candidate.sender);
    let body = format!("{}: {}", candidate.sender, truncate(&candidate.content, 140));
    let url = if candidate.channel_id > 0 {
        format!("/channels/{}", candidate.channel_id)
    } else {
        "/".to_owned()
    };
    let _ = reason;

    push.send_to_all(&title, &body, &url).await;
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

enum SendOutcome {
    Sent,
    Gone,
    Failed,
}

async fn send_to_subscription(keys: &VapidKeys, subscription: &PushSubscription, payload: &str) -> SendOutcome {
    let Some(audience) = vapid::audience_of(&subscription.endpoint) else {
        return SendOutcome::Failed;
    };

    let now = laravel::now().timestamp().as_second();
    let Ok(jwt) = keys.jwt(&audience, now, now + 12 * 3600) else {
        return SendOutcome::Failed;
    };

    let body = match webpush::encrypt_payload(&subscription.p256dh, &subscription.auth, payload.as_bytes()) {
        Ok(body) => body,
        Err(_) => return SendOutcome::Failed,
    };

    let authorization = format!("vapid t={jwt}, k={}", keys.public_key_b64());

    let result = client::post(subscription.endpoint.as_str())
        .header("Authorization", &authorization)
        .header("TTL", "60")
        .header("Content-Encoding", "aes128gcm")
        .body(body, "application/octet-stream")
        .timeout(10.seconds())
        .send()
        .await;

    match result {
        Ok(response) => {
            let status = response.status();
            if response.successful() {
                SendOutcome::Sent
            } else if status == 404 || status == 410 {
                SendOutcome::Gone
            } else {
                SendOutcome::Failed
            }
        }
        Err(_) => SendOutcome::Failed,
    }
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    let lower_haystack = haystack.to_lowercase();
    let lower_needle = needle.to_lowercase();
    let mut start = 0;
    while let Some(index) = lower_haystack[start..].find(&lower_needle) {
        let absolute = start + index;
        let before_ok = lower_haystack[..absolute]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let after_ok = lower_haystack[absolute + lower_needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_');
        if before_ok && after_ok {
            return true;
        }
        start = absolute + lower_needle.len().max(1);
    }
    false
}

fn highlight_matches(word: &HighlightWord, content: &str) -> bool {
    if word.is_regex {
        regex::RegexBuilder::new(&word.word)
            .case_insensitive(true)
            .size_limit(64 * 1024)
            .build()
            .map(|regex| regex.is_match(content))
            .unwrap_or(false)
    } else {
        content.to_lowercase().contains(&word.word.to_lowercase())
    }
}
