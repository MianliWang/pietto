//! The races of lane l5fp-pkg1's trusted-read ports (L5 ruling 2026-12-07T10:37Z): each test
//! sets `path_trust::seam` hooks (feature `forge-hooks`, from this crate's dev-dependencies)
//! and drives the race through the consumer's own re-checks to its public error. A hook that
//! forges a state stands where Python's test patches the consumer's `_fstat_state` or
//! `_lstat_state`; it counts only the calls that wrapper would see. Mounted by the
//! pietto-project and pietto-project-core test binaries too.

#![allow(dead_code)] // each binary that mounts this module uses a subset

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use pietto_project_base::_project::path_trust::{
    PathTrustError, ProjectFilesystemState as State, S_IFREG, seam,
};

/// One race's directory (`tmp_path`) and hooks: dropping it resets every hook and removes the
/// directory.
pub struct Race(pub PathBuf);

impl Race {
    pub fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        seam::reset();
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "l5fp-pkg1-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Race {
    fn drop(&mut self) {
        seam::reset();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `chmod 000`: the real counterpart of the Python tests' `PermissionError` on open.
pub fn deny(path: &Path) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
}

/// `path` replaced by a symbolic link to a copy named `real_name` beside it.
pub fn replace_by_symlink(path: &Path, real_name: &str) {
    let real = path.with_file_name(real_name);
    std::fs::copy(path, &real).unwrap();
    std::fs::remove_file(path).unwrap();
    std::os::unix::fs::symlink(real_name, path).unwrap();
}

/// The consumer's `_fstat_state` patched to change its `nth` result: the consumers' own
/// descriptors are the only regular files `path_trust` fstats on the directory-relative route.
pub fn nth_regular_fstat(nth: usize, change: impl Fn(&mut State) + 'static) {
    let mut calls = 0;
    seam::FSTAT.set(Some(Box::new(move |mut state| {
        if state.file_type == S_IFREG {
            calls += 1;
            if calls == nth {
                change(&mut state);
            }
        }
        Ok(state)
    })));
}

/// `_lstat_state` patched for the paths named `name`: its `nth` such call returns `forge`'s
/// result.
pub fn nth_lstat_named(
    name: &'static str,
    nth: usize,
    forge: impl Fn(State) -> Result<State, PathTrustError> + 'static,
) {
    let mut calls = 0;
    seam::LSTAT.set(Some(Box::new(move |path: &Path, state| {
        if path.file_name().is_some_and(|leaf| leaf == name) {
            calls += 1;
            if calls == nth {
                return forge(state);
            }
        }
        Ok(state)
    })));
}

/// `race(target)` once, right after the consumer's first `_lstat_state(target)` (its
/// inspection) and so before its `_open_pinned_file` (Python's `racing_open_pinned_file`).
pub fn after_inspection(target: PathBuf, race: impl Fn(&Path) + 'static) {
    let mut fired = false;
    seam::LSTAT.set(Some(Box::new(move |path: &Path, state| {
        if !fired && path == target {
            fired = true;
            race(path);
        }
        Ok(state)
    })));
}

/// `race()` once, just before the directory-relative open of the leaf `name`.
pub fn before_relative_open(name: &'static str, race: impl Fn() + 'static) {
    let mut fired = false;
    seam::OPEN.set(Some(Box::new(move |path: &Path, opened| {
        if !opened && !fired && path == Path::new(name) {
            fired = true;
            race();
        }
    })));
}
