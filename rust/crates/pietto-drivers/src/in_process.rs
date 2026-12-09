//! One SQLite copy per database file in a process (lead ruling R-W9-39, owner decision U12).
//!
//! The native build links its own SQLite; CPython's `sqlite3` links another. SQLite's unix VFS
//! locks with POSIX advisory locks, which belong to the process, and works around their
//! per-process semantics with a list of open files that each copy keeps for itself. When two
//! copies open one file in one process, neither sees the other's locks, and a close in either
//! drops the locks of both (SQLite's "multiple copies of SQLite linked into the same
//! application", a documented way to corrupt a database). Before this copy opens a database file
//! that none of its connections holds, [`admit`] refuses when a descriptor of this process
//! already has the file open: each entry of `/proc/self/fd` is compared by device and inode
//! through its link.
//!
//! What it cannot see: a copy that opens the file after the check, and which library opened a
//! descriptor (a plain `open()` of the file counts too; its close drops the locks just the same).
//! While a connection of this copy holds the file, a later open of this copy is not checked again.
//! Only Linux is checked: every route that opens a database file (`sqlite_file`, the job store,
//! the reference sink) runs only there. macOS would list descriptors in `/dev/fd`; Windows locks
//! belong to the handle, so the hazard does not arise there.
//!
//! The scan takes a reference to each open file description it reads, so a description another
//! thread closes meanwhile is released, with its `flock`, only when the scan's system call
//! returns. A `flock` claim first waits for scans in flight ([`quiet`]), so a lock this process
//! released is free again at once, as in 0.2.3, which had no scan.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// (device, inode) of a database file -> the live connections of this copy on it.
static OPEN: Mutex<BTreeMap<(u64, u64), usize>> = Mutex::new(BTreeMap::new());

/// This copy's claim on a database file; it must outlive the connection's close.
#[derive(Debug)]
pub struct Held(Option<(u64, u64)>);

impl Drop for Held {
    fn drop(&mut self) {
        let Some(key) = self.0 else { return };
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&key) {
            *count -= 1;
            if *count == 0 {
                open.remove(&key);
            }
        }
    }
}

/// Another descriptor of this process has the database file open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shared;

/// Admit an open of the database file `path` by this copy of SQLite. A path that does not
/// resolve to a file is admitted unclaimed: the open itself then reports it.
///
/// # Errors
/// [`Shared`] when no connection of this copy holds the file and a descriptor of this process
/// has it open.
pub fn admit(path: &Path) -> Result<Held, Shared> {
    let Some(key) = identity(path) else {
        return Ok(Held(None));
    };
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let count = open.entry(key).or_insert(0);
    if *count == 0 && held_here(key) {
        open.remove(&key);
        return Err(Shared);
    }
    *count += 1;
    Ok(Held(Some(key)))
}

/// Wait until no admission's scan is in flight. A scan runs under `OPEN` and drops each reference
/// it took before its system call returns. `OPEN` is a leaf lock (nothing else is taken or called
/// while it is held), so a caller may wait here whatever it holds.
pub fn quiet() {
    drop(OPEN.lock().unwrap_or_else(PoisonError::into_inner));
}

#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn identity(_path: &Path) -> Option<(u64, u64)> {
    None
}

/// Whether a descriptor of this process is open on the file `key`.
#[cfg(target_os = "linux")]
fn held_here(key: (u64, u64)) -> bool {
    use std::os::unix::fs::MetadataExt;
    // shortcut: an unreadable /proc admits (fail open: Python has no such check), upgrade if the
    // owner wants refusal there.
    let Ok(entries) = std::fs::read_dir("/proc/self/fd") else {
        return false;
    };
    entries
        .flatten()
        .any(|entry| std::fs::metadata(entry.path()).is_ok_and(|m| (m.dev(), m.ino()) == key))
}

#[cfg(not(target_os = "linux"))]
fn held_here(_key: (u64, u64)) -> bool {
    false
}

/// A connection with its claim, released only after the connection drops (fields drop in order).
#[derive(Debug)]
pub struct Admitted<C> {
    connection: C,
    held: Held,
}

impl<C> Admitted<C> {
    pub fn new(connection: C, held: Held) -> Self {
        Self { connection, held }
    }

    /// Close the connection with `close`, then release the claim.
    pub fn close_with<R>(self, close: impl FnOnce(C) -> R) -> R {
        let result = close(self.connection);
        drop(self.held);
        result
    }
}

impl<C> Deref for Admitted<C> {
    type Target = C;
    fn deref(&self) -> &C {
        &self.connection
    }
}

impl<C> DerefMut for Admitted<C> {
    fn deref_mut(&mut self) -> &mut C {
        &mut self.connection
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("in-process-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db");
        std::fs::write(&path, b"x").unwrap();
        path
    }

    #[test]
    fn a_descriptor_of_this_process_refuses_the_first_open() {
        let path = scratch("foreign");
        let other = std::fs::File::open(&path).unwrap();
        assert_eq!(admit(&path).unwrap_err(), Shared);
        drop(other);
        let held = admit(&path).unwrap();
        // This copy's own descriptor does not refuse its next connection to the file.
        let own = std::fs::File::open(&path).unwrap();
        let again = admit(&path).unwrap();
        drop((again, held));
        // Once this copy's last claim is gone, the descriptor left open counts as another's.
        assert_eq!(admit(&path).unwrap_err(), Shared);
        drop(own);
        assert!(admit(&path).is_ok());
    }

    #[test]
    fn another_name_of_the_file_is_the_same_file() {
        let path = scratch("link");
        let link = path.with_file_name("link");
        std::fs::hard_link(&path, &link).unwrap();
        let other = std::fs::File::open(&link).unwrap();
        assert_eq!(admit(&path).unwrap_err(), Shared);
        drop(other);
    }

    #[test]
    fn a_missing_file_is_admitted_unclaimed() {
        let path = scratch("missing").with_file_name("absent");
        let held = admit(&path).unwrap();
        assert!(held.0.is_none());
    }

    #[test]
    fn the_claim_outlives_the_connection() {
        let path = scratch("admitted");
        let held = admit(&path).unwrap();
        let admitted = Admitted::new(std::fs::File::open(&path).unwrap(), held);
        // Opened while this copy holds the file: not checked.
        let other = std::fs::File::open(&path).unwrap();
        admitted.close_with(|file| {
            drop(file);
            assert!(
                admit(&path).is_ok(),
                "the claim stays until the close returns"
            );
        });
        assert_eq!(admit(&path).unwrap_err(), Shared);
        drop(other);
    }
}
