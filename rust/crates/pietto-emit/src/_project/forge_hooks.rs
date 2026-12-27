//! Test seam (feature `forge-hooks`, L5 rulings 2026-12-07 09:18Z and 10:37Z): Python's forge
//! tests replace one builder function (`monkeypatch.setattr(module, "name", replacement)`) and
//! assert that an independent check downstream still refuses. Here a test installs a function
//! pointer under the Python name for its own thread; the named Rust function answers through it.
//! A spy (Python's recording `lambda *args: calls.append(args) or law(*args)`) is a `fn` that
//! the named function hands its arguments (or, for `rows._operands`, its result) before it
//! answers as before.
//! Only dev-dependencies enable the feature, so no release build contains this module.

use std::any::Any;
use std::cell::RefCell;

thread_local! {
    static PATCHES: RefCell<Vec<(&'static str, Box<dyn Any>)>> = const { RefCell::new(Vec::new()) };
}

/// One installed replacement; dropping it restores the function (`monkeypatch.undo()`).
#[must_use = "the patch is undone when dropped"]
pub struct Patch(&'static str);

/// Install `replacement` (a `fn` pointer of the patched function's exact type) under `name`.
pub fn patch<F: Copy + 'static>(name: &'static str, replacement: F) -> Patch {
    PATCHES.with(|patches| patches.borrow_mut().push((name, Box::new(replacement))));
    Patch(name)
}

impl Drop for Patch {
    fn drop(&mut self) {
        PATCHES.with(|patches| {
            let mut patches = patches.borrow_mut();
            let position = patches.iter().rposition(|(name, _)| *name == self.0);
            patches.remove(position.expect("an installed patch"));
        });
    }
}

/// Whether any function answers through a replacement.
#[must_use]
pub fn patched() -> bool {
    PATCHES.with(|patches| !patches.borrow().is_empty())
}

/// A forbidden stage's entry (Python's `monkeypatch.setattr(module, name, forbidden)`): runs
/// the `fn()` installed under `name`, a test's panic.
pub fn called(name: &str) {
    if let Some(forbidden) = hook::<fn()>(name) {
        forbidden();
    }
}

/// The replacement installed under `name` on this thread, if any (the latest one).
pub fn hook<F: Copy + 'static>(name: &str) -> Option<F> {
    PATCHES.with(|patches| {
        let patches = patches.borrow();
        let (_, found) = patches.iter().rev().find(|(patched, _)| *patched == name)?;
        if found.is::<Original>() {
            return None;
        }
        Some(
            *found
                .downcast_ref::<F>()
                .unwrap_or_else(|| panic!("{name}: wrong replacement type")),
        )
    })
}

/// Runs `call` with `name`'s replacement set aside: a replacement that calls the function it
/// replaced (Python's `law = module.name` captured before the patch).
pub fn original<R>(name: &'static str, call: impl FnOnce() -> R) -> R {
    let _aside = patch(name, Original);
    call()
}

#[derive(Clone, Copy)]
struct Original;
