use std::time::{Duration, Instant};

use app::irc::flood::{FloodConfig, FloodError, FloodQueue, QueueStatus};

fn config() -> FloodConfig {
    FloodConfig {
        burst: 3,
        delay_ms: 2000,
        queue_limit: 100,
    }
}

#[test]
fn burst_allows_three_immediate_sends() {
    let mut queue = FloodQueue::new(config());
    let start = Instant::now();

    for index in 0..4 {
        queue
            .enqueue(1, 2, "#rust", "privmsg", &format!("msg {index}"), start)
            .expect("enqueued");
    }

    for _ in 0..3 {
        assert_eq!(queue.pop_due(start).expect("due").status, QueueStatus::Sent);
    }
    assert!(queue.pop_due(start).is_none());
    assert!(queue.pop_due(start + Duration::from_millis(1999)).is_none());
}

#[test]
fn messages_after_burst_wait_for_delay() {
    let mut queue = FloodQueue::new(config());
    let start = Instant::now();

    for _ in 0..6 {
        queue.enqueue(1, 2, "#rust", "privmsg", "hi", start).expect("ok");
    }

    for _ in 0..3 {
        queue.pop_due(start).expect("burst");
    }

    let mut cursor = start;
    for _ in 0..3 {
        cursor += Duration::from_millis(2000);
        let message = queue.pop_due(cursor).expect("delayed send");
        assert_eq!(message.status, QueueStatus::Sent);
    }

    assert!(queue.is_empty());
}

#[test]
fn queue_limit_rejects_overflow() {
    let mut queue = FloodQueue::new(FloodConfig {
        burst: 3,
        delay_ms: 2000,
        queue_limit: 2,
    });
    let now = Instant::now();

    queue.enqueue(1, 2, "#rust", "privmsg", "a", now).expect("ok");
    queue.enqueue(1, 2, "#rust", "privmsg", "b", now).expect("ok");
    let error = queue.enqueue(1, 2, "#rust", "privmsg", "c", now).expect_err("full");

    assert!(matches!(error, FloodError::QueueFull(2)));
}

#[test]
fn failed_sends_stay_at_the_front() {
    let mut queue = FloodQueue::new(config());
    let now = Instant::now();
    queue.enqueue(1, 2, "#rust", "privmsg", "first", now).expect("ok");
    queue.enqueue(1, 2, "#rust", "privmsg", "second", now).expect("ok");

    let popped = queue.pop_due(now).expect("due");
    queue.requeue_front(popped);

    assert_eq!(queue.len(), 2);
    assert_eq!(queue.items().next().expect("front").content, "first");
}

#[test]
fn notice_and_privmsg_share_the_same_queue() {
    let mut queue = FloodQueue::new(config());
    let now = Instant::now();
    queue.enqueue(1, 2, "#rust", "notice", "n", now).expect("ok");
    queue.enqueue(1, 2, "#rust", "privmsg", "p", now).expect("ok");

    assert_eq!(queue.pop_due(now).expect("first").message_type, "notice");
    assert_eq!(queue.pop_due(now).expect("second").message_type, "privmsg");
}

#[test]
fn fullwidth_space_only_content_is_queued_unchanged() {
    let mut queue = FloodQueue::new(config());
    let now = Instant::now();
    queue.enqueue(1, 2, "#rust", "privmsg", "\u{3000}", now).expect("ok");

    let message = queue.pop_due(now).expect("due");
    assert_eq!(message.content, "\u{3000}");
}

#[test]
fn estimated_send_time_for_empty_queue_is_none() {
    let queue = FloodQueue::new(config());
    assert!(queue.estimated_last_send_at(Instant::now()).is_none());
}
