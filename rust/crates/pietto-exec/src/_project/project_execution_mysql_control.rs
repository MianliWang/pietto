//! Mirror of `pietto._project.project_execution_mysql_control` (`src/pietto/_project/project_execution_mysql_control.py`, 103 lines; Pietto 191f0eed).
//!
//! One bounded supervisor for one exclusively owned MySQL attempt. The thread holds the owner's
//! shared half (`MySQLShared`: the gate with the control connection, the state Python guards
//! with `_gate`, the cancel event, the wake/stop events), never the owner itself.

use std::net::Shutdown;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pietto_drivers::Value as Native;
use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_execution_mysql::MySQLShared;
use crate::_project::project_execution_mysql_context::EPOCH_SQL;
use crate::_project::project_execution_mysql_native::{Channel, MySQLError, failure, text};

/// py: `_project/project_execution_mysql_control.py:12`
#[derive(Debug)]
pub struct MySQLControl {
    pub owner: Arc<MySQLShared>,
    pub name: String,
    pub thread: Option<JoinHandle<()>>,
    /// Disconnects when the thread ends (`MySQLExecution::take_timer`).
    pub ended: Option<mpsc::Receiver<()>>,
}
impl PartialEq for MySQLControl {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for MySQLControl {}
impl std::hash::Hash for MySQLControl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl MySQLControl {
    /// py: line 13
    #[must_use]
    pub fn new(owner: Arc<MySQLShared>, attempt: &str) -> Self {
        let name = "pietto-mysql-control-".to_owned() + attempt;
        owner.event("thread_registered", vec![text(&name)]);
        Self {
            owner,
            name,
            thread: None,
            ended: None,
        }
    }

    /// py: line 22
    ///
    /// # Errors
    /// `RuntimeError` when the thread cannot start.
    pub fn start(&mut self) -> Result<(), Raised> {
        let owner = self.owner.clone();
        let (end, ended) = mpsc::channel::<()>();
        let handle = std::thread::Builder::new()
            .name(self.name.clone())
            .spawn(move || {
                let _end = end;
                Self::_run(&owner);
                owner.flags().2 = true;
                owner.signal.notify_all();
            })
            .map_err(|_| Raised::new("RuntimeError", "can't start new thread"))?;
        self.thread = Some(handle);
        self.ended = Some(ended);
        Ok(())
    }

    /// py: line 25
    pub fn _run(owner: &MySQLShared) {
        loop {
            if owner.flags().1 {
                return;
            }
            let remaining = match owner.started.get() {
                Some(started) => owner.seconds - started.elapsed().as_secs_f64(),
                None => owner.seconds,
            };
            if remaining <= 0.0 {
                owner.cancel(true);
            }
            if owner.is_set() {
                Self::_interrupt(owner);
                return;
            }
            let wait = Duration::from_secs_f64(remaining.clamp(0.001, 0.05));
            let flags = owner.flags();
            let (mut flags, _) = (owner.signal)
                .wait_timeout_while(flags, wait, |f| !f.0)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            flags.0 = false;
        }
    }

    /// py: line 37
    /// Pin transition/release, not the blocked data call. Cancellation closes this attempt to
    /// every subsequent submission before inspecting its id.
    pub fn _interrupt(owner: &MySQLShared) {
        let mut gate = owner.gate();
        let (session_id, epoch, active, socket, registered, transports) = {
            let s = owner.state();
            if s.closed
                || s.finalizing
                || !matches!(s.terminal, Some("CANCELLED" | "DEADLINE"))
                || s.transaction == "COMMIT_ACK"
            {
                return;
            }
            (
                s.session_id,
                s.epoch.clone(),
                s.active.is_some(),
                (s.data_socket.as_ref()).and_then(|t| t.try_clone().ok()),
                s.data_registered,
                s.transports,
            )
        };
        if !registered {
            return;
        }
        if let (Some(control), Some(epoch), true) = (gate.as_mut(), epoch, transports) {
            let id = session_id.map_or(Native::None, |id| Native::Int(id.into()));
            match control.cursor(Some(2), Some(2)) {
                Err(error) => owner.cleanup_error(failure(&error.into(), "cancel")),
                Ok(mut cursor) => {
                    let sent = (|| {
                        let arguments = [id.clone(), text(&owner.user)];
                        cursor.execute(control, EPOCH_SQL, &arguments)?;
                        let rows = cursor.fetchall(control)?;
                        if rows == [epoch] && active {
                            let kill = "KILL QUERY ".to_owned()
                                + &session_id.map_or("None".to_owned(), |id| id.to_string());
                            cursor.execute(control, &kill, &[])?;
                            owner.state().cancel_sent = true;
                            owner.event("kill_query_send_returned", vec![id.clone()]);
                        }
                        Ok::<_, MySQLError>(())
                    })();
                    if let Err(error) = sent {
                        owner.cleanup_error(failure(&error, "cancel"));
                    }
                    if let Err(error) = cursor.close(control) {
                        owner.cleanup_error(failure(&error.into(), "cancel_cursor_close"));
                        owner.state().controls.push((Channel::Control, cursor));
                    }
                }
            }
        }
        // Socket shutdown does not issue another driver command over a busy rowset. It bounds
        // idle/backpressured attempts and uncertain kills. It raises nothing.
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
        owner.state().discarded = true;
        let id = session_id.map_or(Native::None, |id| Native::Int(id.into()));
        owner.event("owned_socket_shutdown", vec![id]);
    }

    /// py: line 94
    ///
    /// # Errors
    /// `TimeoutError` `MYSQL_CONTROL_JOIN` when the thread is still alive after 10 seconds.
    pub fn join(&mut self) -> Result<(), Raised> {
        {
            let mut flags = self.owner.flags();
            flags.1 = true;
            flags.0 = true;
        }
        self.owner.signal.notify_all();
        let Some(handle) = &self.thread else {
            return Ok(());
        };
        if std::thread::current().id() == handle.thread().id() {
            return Ok(());
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut flags = self.owner.flags();
        while !flags.2 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Raised::new("TimeoutError", "MYSQL_CONTROL_JOIN"));
            }
            flags = (self.owner.signal)
                .wait_timeout(flags, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        drop(flags);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        Ok(())
    }

    /// `not self.thread.is_alive()`.
    #[must_use]
    pub fn joined(&self) -> bool {
        self.thread.is_none() || self.owner.flags().2
    }
}
