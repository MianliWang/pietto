//! How a deadline and a cancel end an attempt on a server whatever it is doing: connecting, reading
//! the catalogs, checking the premises or running its statement.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_execution::ExecutionError;

/// How often a waiting thread looks for a cancel, and how often the timer sends one again.
const STEP: Duration = Duration::from_millis(200);
/// How long it sends one again: past it the attempt runs no statement that began after the cancel,
/// and a handle that nobody closes must not hold the interpreter's exit.
const REPEAT: Duration = Duration::from_secs(3);

/// The deadline timer's thread, until `ended` says that the attempt is over: at the deadline it
/// calls `expire`, and after any cancel it calls `again` with the moment of it. A server ignores a
/// cancel that comes between two statements, and the next would run to its own limit.
pub(crate) fn watch(
    ended: &Receiver<()>,
    seconds: f64,
    cancelled: impl Fn() -> bool,
    expire: impl Fn(),
    again: impl Fn(Instant),
) {
    let started = Instant::now();
    let limit = Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::MAX);
    let mut since: Option<Instant> = None;
    loop {
        let left = limit.saturating_sub(started.elapsed());
        let step = since.map_or(left.min(STEP), |_| STEP);
        if ended.recv_timeout(step) != Err(RecvTimeoutError::Timeout) {
            return;
        }
        match since {
            Some(since) => {
                // `again` can wait for the caller's own cancel: the thread ends only after a call
                // that began past REPEAT.
                let last = since.elapsed() > REPEAT;
                again(since);
                if last {
                    return;
                }
            }
            None if cancelled() => since = Some(Instant::now()),
            None if started.elapsed() >= limit => {
                let expired = Instant::now();
                expire();
                // Another end came first: nothing is left to cancel.
                if !cancelled() {
                    return;
                }
                since = Some(expired);
            }
            None => {}
        }
    }
}

/// `connect` on a thread of its own, as no driver lets a connection attempt be interrupted: after a
/// cancel the attempt goes on without it. The thread ends by the attempt's own limit of at most 10
/// seconds, and a connection that comes too late is closed there.
///
/// # Errors
/// `EXECUTION_CANCELED`; `RuntimeError` when no thread can start.
pub(crate) fn connecting<T: Send + 'static>(
    cancelled: impl Fn() -> bool,
    connect: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Raised> {
    let (connected, wait) = channel();
    std::thread::Builder::new()
        .name("pietto-connect".to_owned())
        .spawn(move || {
            let _ = connected.send(connect());
        })
        .map_err(|_| Raised::new("RuntimeError", "can't start new thread"))?;
    loop {
        match wait.recv_timeout(STEP) {
            Ok(connected) => return Ok(connected),
            Err(RecvTimeoutError::Timeout) if cancelled() => {
                return Err(ExecutionError::new("EXECUTION_CANCELED").into());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Raised::new(
                    "RuntimeError",
                    "the connection attempt broke off",
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn the_timer_repeats_a_cancel_until_the_attempt_ends() {
        for by_caller in [false, true] {
            let (end, ended) = channel::<()>();
            let (end, cancel) = (Cell::new(Some(end)), Cell::new(by_caller));
            let events = RefCell::new(Vec::new());
            watch(
                &ended,
                if by_caller { 3600.0 } else { 0.0 },
                || cancel.get(),
                || {
                    events.borrow_mut().push("expire");
                    cancel.set(true);
                },
                |_| {
                    events.borrow_mut().push("again");
                    if events.borrow().len() >= 3 {
                        end.take();
                    }
                },
            );
            let first = if by_caller { "again" } else { "expire" };
            assert_eq!(events.into_inner(), [first, "again", "again"]);
        }
    }

    #[test]
    fn the_timer_ends_though_nobody_ends_the_attempt() {
        let (_end, ended) = channel::<()>();
        let (canceled, repeated) = (Cell::new(None), Cell::new(false));
        watch(
            &ended,
            0.0,
            || canceled.get().is_some(),
            || canceled.set(Some(Instant::now())),
            |since| {
                // The time counts from the deadline, not from the end of the cancel that it sent.
                assert!(Some(since) <= canceled.get());
                repeated.set(true);
            },
        );
        assert!(repeated.get());
    }

    /// The first call takes longer than the thread repeats a cancel, as one does that waits for the
    /// caller's: another comes after it, which can close the connection.
    #[test]
    fn the_timer_calls_again_after_a_slow_cancel() {
        let (_end, ended) = channel::<()>();
        let waited = RefCell::new(Vec::new());
        watch(
            &ended,
            3600.0,
            || true,
            || {},
            |since| {
                if waited.borrow().is_empty() {
                    std::thread::sleep(REPEAT);
                }
                waited.borrow_mut().push(since.elapsed());
            },
        );
        assert_eq!(waited.borrow().len(), 2);
        assert!(waited.borrow()[1] > REPEAT);
    }

    #[test]
    fn the_timer_sends_nothing_after_another_end() {
        let (_end, ended) = channel::<()>();
        watch(&ended, 0.0, || false, || {}, |_| panic!("a cancel"));
    }

    #[test]
    fn a_cancel_leaves_a_connection_attempt_that_gets_no_answer() {
        let (answer, wait) = channel::<()>();
        let closed = Arc::new(AtomicBool::new(false));
        struct Connection(Arc<AtomicBool>);
        impl Drop for Connection {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let late = Connection(closed.clone());
        let left = connecting(
            || true,
            move || {
                let _ = wait.recv();
                late
            },
        );
        assert_eq!(
            left.err().map(|e| e.message),
            Some("EXECUTION_CANCELED".to_owned())
        );
        assert!(!closed.load(Ordering::SeqCst));
        drop(answer);
        while !closed.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        assert_eq!(connecting(|| false, || 7).ok(), Some(7));
    }
}
