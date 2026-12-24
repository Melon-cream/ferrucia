use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MAX_FLOOD_DELAY_MS: u64 = 10_000;
const FLOOD_RECOVERY_SECS: u64 = 30;

/// Flood-control settings for one network (defaults: burst 4, delay 1000 ms, limit 100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FloodConfig {
    pub burst: usize,
    pub delay_ms: u64,
    pub queue_limit: usize,
}

impl Default for FloodConfig {
    fn default() -> Self {
        Self {
            burst: 4,
            delay_ms: 1000,
            queue_limit: 100,
        }
    }
}

impl FloodConfig {
    pub fn normalized(self) -> Self {
        Self {
            burst: self.burst.max(1),
            delay_ms: self.delay_ms.max(1),
            queue_limit: self.queue_limit.max(1),
        }
    }

    pub fn delay(&self) -> Duration {
        Duration::from_millis(self.delay_ms)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueStatus {
    Pending,
    Sent,
    Failed,
}

impl QueueStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Sent => "sent",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct QueuedMessage {
    pub id: String,
    pub network_id: i64,
    pub channel_id: i64,
    pub channel_name: String,
    pub message_type: String,
    pub content: String,
    pub queued_at: Instant,
    pub status: QueueStatus,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum FloodError {
    #[error("the send queue is full (limit {0})")]
    QueueFull(usize),
    #[error("the message exceeds the IRC 512-byte line limit after encoding")]
    MessageTooLong,
}

impl FloodError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::QueueFull(_) => "QUEUE_FULL",
            Self::MessageTooLong => "VALIDATION_ERROR",
        }
    }
}

/// Returns whether a server line is a flood warning (`ERROR :Flooding` and similar).
pub fn is_flood_warning(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("flood") || lower.contains("throttl")
}

/// The per-network outgoing queue. Pure state, no I/O, so it is tested directly.
#[derive(Debug)]
pub struct FloodQueue {
    config: FloodConfig,
    pending: VecDeque<QueuedMessage>,
    last_send: Option<Instant>,
    burst_count: usize,
    effective_delay_ms: u64,
    next_recovery: Option<Instant>,
}

impl FloodQueue {
    pub fn new(config: FloodConfig) -> Self {
        let config = config.normalized();
        Self {
            effective_delay_ms: config.delay_ms,
            config,
            pending: VecDeque::new(),
            last_send: None,
            burst_count: 0,
            next_recovery: None,
        }
    }

    pub fn config(&self) -> FloodConfig {
        self.config
    }

    /// The delay currently applied between sends (base delay, or higher after a flood warning).
    pub fn effective_delay_ms(&self) -> u64 {
        self.effective_delay_ms
    }

    /// Doubles the send delay (capped at 10 s) and schedules recovery 30 s from `now`.
    pub fn on_flood_warning(&mut self, now: Instant) {
        let doubled = self.effective_delay_ms.saturating_mul(2);
        self.effective_delay_ms = doubled.min(MAX_FLOOD_DELAY_MS).max(self.config.delay_ms);
        self.next_recovery = Some(now + Duration::from_secs(FLOOD_RECOVERY_SECS));
    }

    /// Halves the send delay once per 30 s without a flood warning, back to the base delay.
    pub fn recover(&mut self, now: Instant) {
        while let Some(at) = self.next_recovery {
            if now < at {
                break;
            }
            if self.effective_delay_ms <= self.config.delay_ms {
                self.next_recovery = None;
                break;
            }
            self.effective_delay_ms = (self.effective_delay_ms / 2).max(self.config.delay_ms);
            if self.effective_delay_ms <= self.config.delay_ms {
                self.next_recovery = None;
            } else {
                self.next_recovery = Some(at + Duration::from_secs(FLOOD_RECOVERY_SECS));
            }
        }
    }

    /// The next instant at which `recover` changes the delay.
    pub fn next_recovery_at(&self) -> Option<Instant> {
        self.next_recovery
    }

    /// Allows the first `burst` messages to go immediately again, e.g. after a reconnect.
    pub fn reset_burst(&mut self) {
        self.last_send = None;
        self.burst_count = 0;
    }

    /// Removes a pending message by id. Returns the removed message, or `None` when it is not queued.
    pub fn cancel(&mut self, id: &str) -> Option<QueuedMessage> {
        let index = self.pending.iter().position(|message| message.id == id)?;
        self.pending.remove(index)
    }

    /// Takes every pending message out of the queue, in order, e.g. when the network disconnects.
    pub fn drain_pending(&mut self) -> Vec<QueuedMessage> {
        let items: Vec<QueuedMessage> = self.pending.drain(..).collect();
        self.last_send = None;
        self.burst_count = 0;
        items
    }

    /// Puts previously drained pending messages back at the front of the queue for resend.
    pub fn restore(&mut self, items: Vec<QueuedMessage>) {
        for mut message in items.into_iter().rev() {
            if self.pending.len() >= self.config.queue_limit {
                break;
            }
            message.status = QueueStatus::Pending;
            self.pending.push_front(message);
        }
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn items(&self) -> impl Iterator<Item = &QueuedMessage> {
        self.pending.iter()
    }

    pub fn enqueue(
        &mut self,
        network_id: i64,
        channel_id: i64,
        channel_name: &str,
        message_type: &str,
        content: &str,
        now: Instant,
    ) -> Result<String, FloodError> {
        if self.pending.len() >= self.config.queue_limit {
            return Err(FloodError::QueueFull(self.config.queue_limit));
        }

        let id = laravel::str::uuid().to_string();
        self.pending.push_back(QueuedMessage {
            id: id.clone(),
            network_id,
            channel_id,
            channel_name: channel_name.to_owned(),
            message_type: message_type.to_owned(),
            content: content.to_owned(),
            queued_at: now,
            status: QueueStatus::Pending,
        });

        Ok(id)
    }

    /// The instant the front message may be sent. `Some(now)` when it can go immediately.
    pub fn next_send_time(&self, now: Instant) -> Option<Instant> {
        if self.pending.is_empty() {
            return None;
        }

        let allowed = self.allowed_at(now);
        Some(allowed.max(now))
    }

    /// Pops the front message when the flood settings allow sending now.
    pub fn pop_due(&mut self, now: Instant) -> Option<QueuedMessage> {
        let allowed = self.next_send_time(now)?;
        if now < allowed {
            return None;
        }

        let mut message = self.pending.pop_front()?;
        message.status = QueueStatus::Sent;
        self.last_send = Some(now);
        if self.burst_count < self.config.burst {
            self.burst_count += 1;
        }
        Some(message)
    }

    /// Puts a message back at the front after a failed attempt; it stays pending and is not
    /// counted against the burst.
    pub fn requeue_front(&mut self, mut message: QueuedMessage) {
        message.status = QueueStatus::Pending;
        self.pending.push_front(message);
    }

    /// The estimated send time of the last queued message, simulated from `now`.
    pub fn estimated_last_send_at(&self, now: Instant) -> Option<Instant> {
        if self.pending.is_empty() {
            return None;
        }

        let mut cursor = now;
        let mut last_send = self.last_send;
        let mut burst_count = self.burst_count;

        for _ in 0..self.pending.len() {
            let allowed = match last_send {
                Some(last) if burst_count >= self.config.burst => last + Duration::from_millis(self.effective_delay_ms),
                _ => cursor,
            };
            cursor = allowed.max(cursor);
            last_send = Some(cursor);
            if burst_count < self.config.burst {
                burst_count += 1;
            }
        }

        Some(cursor)
    }

    fn allowed_at(&self, now: Instant) -> Instant {
        match self.last_send {
            Some(last) if self.burst_count >= self.config.burst => {
                last + Duration::from_millis(self.effective_delay_ms)
            }
            _ => now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> FloodConfig {
        FloodConfig {
            burst: 3,
            delay_ms: 2000,
            queue_limit: 4,
        }
    }

    #[test]
    fn three_messages_go_immediately_then_delay_applies() {
        let mut queue = FloodQueue::new(FloodConfig {
            burst: 3,
            delay_ms: 2000,
            queue_limit: 8,
        });
        let start = Instant::now();

        for _ in 0..5 {
            queue
                .enqueue(1, 2, "#rust", "privmsg", "hi", start)
                .unwrap();
        }

        assert!(queue.pop_due(start).is_some());
        assert!(queue.pop_due(start).is_some());
        assert!(queue.pop_due(start).is_some());
        assert!(queue.pop_due(start).is_none());

        let later = start + Duration::from_millis(2000);
        let fourth = queue.pop_due(later).expect("fourth after delay");
        assert_eq!(fourth.status, QueueStatus::Sent);
        assert!(queue.pop_due(later).is_none());
        assert!(queue.pop_due(later + Duration::from_millis(1999)).is_none());
        assert!(queue.pop_due(later + Duration::from_millis(2000)).is_some());
    }

    #[test]
    fn queue_limit_is_enforced() {
        let mut queue = FloodQueue::new(cfg());
        let now = Instant::now();
        for _ in 0..4 {
            queue.enqueue(1, 2, "#rust", "privmsg", "hi", now).unwrap();
        }

        assert!(matches!(
            queue.enqueue(1, 2, "#rust", "privmsg", "hi", now),
            Err(FloodError::QueueFull(4))
        ));
    }

    #[test]
    fn sent_messages_free_queue_capacity() {
        let mut queue = FloodQueue::new(cfg());
        let start = Instant::now();

        for _ in 0..4 {
            queue
                .enqueue(1, 2, "#rust", "privmsg", "hi", start)
                .unwrap();
        }
        assert!(matches!(
            queue.enqueue(1, 2, "#rust", "privmsg", "hi", start),
            Err(FloodError::QueueFull(4))
        ));

        let sent = queue.pop_due(start).expect("burst send");
        assert_eq!(sent.status, QueueStatus::Sent);
        assert_eq!(queue.len(), 3);

        queue
            .enqueue(1, 2, "#rust", "privmsg", "replacement", start)
            .expect("the sent message frees its slot");
        assert_eq!(queue.len(), 4);
    }

    #[test]
    fn requeued_message_keeps_order_at_front() {
        let mut queue = FloodQueue::new(cfg());
        let now = Instant::now();
        queue.enqueue(1, 2, "#rust", "privmsg", "first", now).unwrap();
        queue.enqueue(1, 2, "#rust", "privmsg", "second", now).unwrap();

        let message = queue.pop_due(now).unwrap();
        queue.requeue_front(message);

        assert_eq!(queue.items().next().unwrap().content, "first");
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn estimated_last_send_accounts_for_delay() {
        let mut queue = FloodQueue::new(cfg());
        let now = Instant::now();
        for _ in 0..4 {
            queue.enqueue(1, 2, "#rust", "privmsg", "hi", now).unwrap();
        }

        let estimate = queue.estimated_last_send_at(now).unwrap();
        assert_eq!(estimate, now + Duration::from_millis(2000));
    }

    #[test]
    fn empty_queue_has_no_send_time() {
        let queue = FloodQueue::new(cfg());
        assert!(queue.next_send_time(Instant::now()).is_none());
        assert!(queue.estimated_last_send_at(Instant::now()).is_none());
    }

    #[test]
    fn flood_warning_doubles_delay_up_to_ten_seconds() {
        let mut queue = FloodQueue::new(FloodConfig {
            burst: 3,
            delay_ms: 2000,
            queue_limit: 10,
        });
        let now = Instant::now();

        queue.on_flood_warning(now);
        assert_eq!(queue.effective_delay_ms(), 4000);

        queue.on_flood_warning(now);
        assert_eq!(queue.effective_delay_ms(), 8000);

        queue.on_flood_warning(now);
        assert_eq!(queue.effective_delay_ms(), 10000);

        queue.on_flood_warning(now);
        assert_eq!(queue.effective_delay_ms(), 10000);
    }

    #[test]
    fn flood_delay_recovers_after_thirty_seconds_without_warning() {
        let mut queue = FloodQueue::new(FloodConfig {
            burst: 3,
            delay_ms: 2000,
            queue_limit: 10,
        });
        let now = Instant::now();

        queue.on_flood_warning(now);
        queue.on_flood_warning(now);
        assert_eq!(queue.effective_delay_ms(), 8000);

        queue.recover(now + Duration::from_secs(29));
        assert_eq!(queue.effective_delay_ms(), 8000);

        queue.recover(now + Duration::from_secs(30));
        assert_eq!(queue.effective_delay_ms(), 4000);

        queue.recover(now + Duration::from_secs(60));
        assert_eq!(queue.effective_delay_ms(), 2000);

        queue.recover(now + Duration::from_secs(90));
        assert_eq!(queue.effective_delay_ms(), 2000);
        assert!(queue.next_recovery_at().is_none());
    }

    #[test]
    fn flood_warning_extends_delay_between_sends() {
        let mut queue = FloodQueue::new(FloodConfig {
            burst: 1,
            delay_ms: 2000,
            queue_limit: 10,
        });
        let start = Instant::now();
        queue.enqueue(1, 2, "#rust", "privmsg", "a", start).unwrap();
        queue.enqueue(1, 2, "#rust", "privmsg", "b", start).unwrap();

        queue.pop_due(start).expect("first");
        queue.on_flood_warning(start);
        assert!(queue.pop_due(start + Duration::from_millis(2000)).is_none());
        assert!(queue.pop_due(start + Duration::from_millis(4000)).is_some());
    }

    #[test]
    fn cancel_removes_only_the_named_pending_message() {
        let mut queue = FloodQueue::new(cfg());
        let now = Instant::now();
        let first_id = queue.enqueue(1, 2, "#rust", "privmsg", "a", now).unwrap();
        let second_id = queue.enqueue(1, 2, "#rust", "privmsg", "b", now).unwrap();

        let removed = queue.cancel(&first_id).expect("removed");
        assert_eq!(removed.id, first_id);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.items().next().unwrap().id, second_id);
        assert!(queue.cancel(&first_id).is_none());
        assert!(queue.cancel("missing").is_none());
    }

    #[test]
    fn reset_burst_allows_immediate_sends_again() {
        let mut queue = FloodQueue::new(cfg());
        let start = Instant::now();
        for _ in 0..4 {
            queue.enqueue(1, 2, "#rust", "privmsg", "hi", start).unwrap();
        }
        for _ in 0..3 {
            queue.pop_due(start).expect("burst");
        }
        assert!(queue.pop_due(start).is_none());

        queue.reset_burst();
        assert!(queue.pop_due(start).is_some());
    }

    #[test]
    fn drain_and_restore_keep_pending_messages_in_order() {
        let mut queue = FloodQueue::new(cfg());
        let now = Instant::now();
        for index in 0..3 {
            queue
                .enqueue(1, 2, "#rust", "privmsg", &format!("m{index}"), now)
                .unwrap();
        }

        let drained = queue.drain_pending();
        assert_eq!(drained.len(), 3);
        assert!(queue.is_empty());
        assert_eq!(drained[0].content, "m0");

        queue.restore(drained);
        let contents: Vec<String> = queue.items().map(|message| message.content.clone()).collect();
        assert_eq!(contents, vec!["m0", "m1", "m2"]);
        assert!(queue.items().all(|message| message.status == QueueStatus::Pending));
    }

    #[test]
    fn flood_warning_text_detection() {
        assert!(is_flood_warning("Flooding"));
        assert!(is_flood_warning("ERROR :Closing link: flooding detected"));
        assert!(is_flood_warning("throttled by server"));
        assert!(!is_flood_warning("Unknown command"));
    }
}
