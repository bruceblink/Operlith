use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use operlith_domain::entities::DockerLogStream;

use super::*;

fn line(message: impl Into<String>) -> DockerContainerLogLine {
    DockerContainerLogLine {
        stream: DockerLogStream::Stdout,
        message: message.into(),
    }
}

#[test]
fn line_limit_counts_empty_lines_and_retry_preserves_the_next_line() {
    let (queue, _wake) = FollowQueue::new();
    let sink = queue.sink();
    for _ in 0..CAPACITY {
        assert_eq!(sink(line("")), ContainerLogSinkResult::Accepted);
    }
    let next = line("next");
    assert_eq!(sink(next.clone()), ContainerLogSinkResult::Backpressured);
    assert_eq!(queue.peak(), (CAPACITY, 0));
    assert_eq!(queue.drain().len(), CAPACITY);
    assert_eq!(sink(next), ContainerLogSinkResult::Accepted);
    assert_eq!(queue.drain()[0].message, "next");
}

#[test]
fn byte_limit_is_independent_of_line_count() {
    let (queue, _wake) = FollowQueue::new();
    let sink = queue.sink();
    assert_eq!(
        sink(line("x".repeat(MAX_CONTAINER_LOG_BYTES - 2))),
        ContainerLogSinkResult::Accepted
    );
    let next = line("字");
    assert_eq!(sink(next.clone()), ContainerLogSinkResult::Backpressured);
    assert_eq!(sink(line("ab")), ContainerLogSinkResult::Accepted);
    assert_eq!(sink(line("")), ContainerLogSinkResult::Accepted);
    assert_eq!(queue.peak(), (3, MAX_CONTAINER_LOG_BYTES));
    assert_eq!(queue.drain().len(), 3);
    assert_eq!(sink(next), ContainerLogSinkResult::Accepted);
    assert_eq!(queue.drain()[0].message, "字");
}

#[test]
fn notifications_are_coalesced_and_batch_threshold_wakes_the_consumer() {
    let (queue, wake) = FollowQueue::new();
    let sink = queue.sink();
    assert_eq!(sink(line("first")), ContainerLogSinkResult::Accepted);
    assert!(wake.try_recv().is_ok());
    for _ in 1..BATCH_LINES - 1 {
        assert_eq!(sink(line("x")), ContainerLogSinkResult::Accepted);
    }
    assert!(!queue.ready());
    assert!(wake.try_recv().is_err());
    assert_eq!(sink(line("threshold")), ContainerLogSinkResult::Accepted);
    assert!(queue.ready());
    assert!(wake.try_recv().is_ok());
    for _ in 0..10 {
        assert_eq!(sink(line("x")), ContainerLogSinkResult::Accepted);
    }
    assert!(wake.try_recv().is_err());
    assert_eq!(queue.drain().len(), BATCH_LINES + 10);
    assert!(!queue.ready());
}

#[test]
fn byte_threshold_wakes_without_waiting_for_more_lines() {
    let (queue, wake) = FollowQueue::new();
    let sink = queue.sink();
    assert_eq!(sink(line("x")), ContainerLogSinkResult::Accepted);
    assert!(wake.try_recv().is_ok());
    assert!(!queue.ready());
    assert_eq!(
        sink(line("x".repeat(BATCH_BYTES))),
        ContainerLogSinkResult::Accepted
    );
    assert!(queue.ready());
    assert!(wake.try_recv().is_ok());
    assert_eq!(queue.drain().len(), 2);
    assert!(!queue.ready());
}

#[test]
fn oversized_lines_are_counted_without_blocking_later_lines() {
    let (queue, wake) = FollowQueue::new();
    let sink = queue.sink();
    assert_eq!(
        sink(line("x".repeat(MAX_CONTAINER_LOG_BYTES + 1))),
        ContainerLogSinkResult::Accepted
    );
    assert!(wake.try_recv().is_ok());
    assert!(queue.ready());
    assert_eq!(queue.take_dropped(), 1);
    assert_eq!(queue.take_dropped(), 0);
    assert!(!queue.ready());
    assert_eq!(sink(line("safe")), ContainerLogSinkResult::Accepted);
    assert_eq!(queue.drain()[0].message, "safe");
}

#[test]
fn close_releases_pending_lines_and_stops_senders() {
    let (queue, wake) = FollowQueue::new();
    let sink = queue.sink();
    for _ in 0..CAPACITY {
        assert_eq!(sink(line("x")), ContainerLogSinkResult::Accepted);
    }
    assert_eq!(queue.close(), CAPACITY);
    assert_eq!(queue.close(), 0);
    assert!(queue.drain().is_empty());
    assert_eq!(sink(line("later")), ContainerLogSinkResult::Closed);
    while wake.try_recv().is_ok() {}
    assert!(wake.is_closed());

    let (queue, wake) = FollowQueue::new();
    let sink = queue.sink();
    drop(wake);
    assert_eq!(sink(line("no consumer")), ContainerLogSinkResult::Closed);
    assert_eq!(queue.close(), 0);
}

#[test]
fn a_slow_consumer_receives_twenty_thousand_lines_in_order() {
    const TOTAL: usize = 20_000;
    let (queue, wake) = FollowQueue::new();
    let sink = queue.sink();
    let (full_sender, full_receiver) = mpsc::channel();
    let (done_sender, done_receiver) = mpsc::channel();
    let producer = thread::spawn(move || {
        let completed = (|| {
            let mut full_sender = Some(full_sender);
            for index in 0..TOTAL {
                let item = line(format!("{index:05}"));
                loop {
                    match sink(item.clone()) {
                        ContainerLogSinkResult::Accepted => break,
                        ContainerLogSinkResult::Closed => return false,
                        ContainerLogSinkResult::Backpressured => {
                            if let Some(sender) = full_sender.take() {
                                let _ = sender.send(());
                            }
                            thread::yield_now();
                        }
                    }
                }
            }
            true
        })();
        let _ = done_sender.send(completed);
    });
    let saturated = full_receiver.recv_timeout(Duration::from_secs(5)).is_ok();
    if !saturated {
        queue.close();
    }
    assert!(saturated, "生产者应先遇到背压");
    let peak = queue.peak();
    assert_eq!(peak.0, CAPACITY);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut received = Vec::with_capacity(TOTAL);
    while received.len() < TOTAL && Instant::now() < deadline {
        if wake.try_recv().is_ok() {
            received.extend(queue.drain());
        } else {
            thread::yield_now();
        }
    }
    if received.len() != TOTAL {
        queue.close();
    }
    let completed = done_receiver
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or(false);
    if completed {
        assert!(producer.join().is_ok());
    }
    assert!(completed);
    assert_eq!(received.len(), TOTAL);
    for (index, item) in received.iter().enumerate() {
        assert_eq!(item.message, format!("{index:05}"));
    }
    let (lines, bytes) = queue.peak();
    assert!(lines <= CAPACITY);
    assert!(bytes <= MAX_CONTAINER_LOG_BYTES);
    eprintln!("queue peak: {lines} lines, {bytes} bytes");
    assert!(queue.drain().is_empty());
    assert_eq!(queue.close(), 0);
}

#[test]
fn closing_unblocks_a_producer_retrying_under_backpressure() {
    let (queue, _wake) = FollowQueue::new();
    let sink = queue.sink();
    for _ in 0..CAPACITY {
        assert_eq!(sink(line("x")), ContainerLogSinkResult::Accepted);
    }
    let (sender, receiver) = mpsc::channel();
    let producer = thread::spawn(move || {
        let mut sender = Some(sender);
        loop {
            match sink(line("retry")) {
                ContainerLogSinkResult::Backpressured => {
                    if let Some(sender) = sender.take() {
                        let _ = sender.send(());
                    }
                    thread::yield_now();
                }
                result => return result,
            }
        }
    });
    let blocked = receiver.recv_timeout(Duration::from_secs(5)).is_ok();
    assert_eq!(queue.close(), CAPACITY);
    assert!(blocked);
    assert_eq!(producer.join().ok(), Some(ContainerLogSinkResult::Closed));
}
