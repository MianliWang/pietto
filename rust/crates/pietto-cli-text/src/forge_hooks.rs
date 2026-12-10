//! Test seam (feature `forge-hooks`, L5 rulings 2026-12-07 09:18Z, 10:37Z and 11:03Z): what
//! Python's forge tests monkeypatch in `_output_file`, `_batch_output` and `os`, set per thread by
//! dependents' forge ports, which drive the whole emission CLI through it to its public result.
//! Only `[dev-dependencies]` enable the feature, so no release build contains this module.

use std::cell::{Cell, RefCell};
use std::path::Path;

thread_local! {
    /// `os.geteuid` patched (`lambda: uid`).
    pub static GETEUID: Cell<Option<u32>> = const { Cell::new(None) };
    /// `_batch_output.supported` patched to `_descriptors_supported` with `os.supports_dir_fd`
    /// emptied: neither publication route (as on macOS).
    pub static UNSUPPORTED: Cell<bool> = const { Cell::new(false) };
    /// Wrapped `os.mkdir`, `os.link`, `_write_new` and `_installed_file` of batch publication:
    /// called as `("mkdir", name)` after each directory is made, `("link", name)` before each
    /// file is linked in, `("write_new", name)` before and `("wrote_new", name)` after each file
    /// is written, and `("installed_file", path)` before each path writer's file check; an error
    /// it returns is the call's (Python's wrapper raised it).
    pub static POINT: RefCell<Option<Box<Point>>> = const { RefCell::new(None) };
    /// `_file_identity` patched to report `st_ctime_ns` as 0 (a coarse filesystem clock).
    pub static COARSE_IDENTITY: Cell<bool> = const { Cell::new(false) };
}

/// The [`POINT`] hook's type.
pub type Point = dyn FnMut(&str, &Path) -> std::io::Result<()>;

/// Every hook back to the real module.
pub fn reset() {
    GETEUID.set(None);
    UNSUPPORTED.set(false);
    POINT.set(None);
    COARSE_IDENTITY.set(false);
}

/// Runs the [`POINT`] hook, if any, at `point` for `name` (taken out while it runs).
///
/// # Errors
/// What the hook returns.
pub fn point(point: &str, name: &Path) -> std::io::Result<()> {
    let mut hook = POINT.take();
    let result = hook.as_mut().map_or(Ok(()), |hook| hook(point, name));
    if POINT.with_borrow(Option::is_none) {
        POINT.set(hook);
    }
    result
}
