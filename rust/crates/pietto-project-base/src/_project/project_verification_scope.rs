//! Mirror of `pietto._project.project_verification_scope` (`src/pietto/_project/project_verification_scope.py`, 85 lines; Pietto 191f0eed).
//!
//! Call-scoped verification marks. Inside one top-level call on one thread, a memoized structural
//! verifier runs its complete check at most once for the same exact argument objects; every new
//! top-level call verifies again. A mark is the check and the identity of every argument, recorded
//! only after the complete check returned normally; the scope keeps those arguments alive until it
//! ends, so no identity is reused inside it. Marks are never results, never keyed by content,
//! equality or pin, never persisted, and never shared across calls or threads. An execution
//! owner's attempt (`boundary`) always starts a fresh scope.
//!
//! Python's `_plain` (refusing generator and coroutine functions) has no Rust counterpart: a Rust
//! closure runs to completion inside the scope.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// A check's identity (`check` in the mark): its Python qualified name.
pub type Check = &'static str;

/// One argument object: its identity is the `Arc` allocation, kept alive by the mark.
pub type Subject = Arc<dyn Any + Send + Sync>;

type Marks = HashMap<(Check, Vec<usize>), Vec<Subject>>;

thread_local! {
    /// py: `_local.scope`
    static SCOPE: RefCell<Option<Marks>> = const { RefCell::new(None) };
}

/// Restores the scope it replaced when dropped, as the Python `finally:` does.
struct Restore(Option<Marks>);

impl Drop for Restore {
    fn drop(&mut self) {
        let outer = self.0.take();
        SCOPE.with(|scope| *scope.borrow_mut() = outer);
    }
}

fn replace_scope(fresh: Option<Marks>) -> Restore {
    Restore(SCOPE.with(|scope| scope.replace(fresh)))
}

fn in_scope() -> bool {
    SCOPE.with(|scope| scope.borrow().is_some())
}

/// py: `_project/project_verification_scope.py:38`: join the caller's scope, or open one for
/// this call's duration.
pub fn entry<R>(function: impl FnOnce() -> R) -> R {
    if in_scope() {
        return function();
    }
    let _restore = replace_scope(Some(Marks::new()));
    function()
}

/// py: `_project/project_verification_scope.py:55`: an owner's attempt boundary: a fresh scope;
/// the caller's is restored.
pub fn boundary<R>(function: impl FnOnce() -> R) -> R {
    let _restore = replace_scope(Some(Marks::new()));
    function()
}

fn identity(subject: &Subject) -> usize {
    Arc::as_ptr(subject).cast::<()>() as usize
}

/// py: `_project/project_verification_scope.py:71`: run the complete `check(*subjects)` unless
/// these exact objects already passed it in the current scope; without a scope, open one for its
/// duration. A failed check records no mark.
pub fn once<E>(
    check: Check,
    subjects: &[Subject],
    run: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    if !in_scope() {
        let _restore = replace_scope(Some(Marks::new()));
        return run();
    }
    let key = (check, subjects.iter().map(identity).collect::<Vec<_>>());
    if SCOPE.with(|scope| {
        scope
            .borrow()
            .as_ref()
            .is_some_and(|marks| marks.contains_key(&key))
    }) {
        return Ok(());
    }
    run()?;
    SCOPE.with(|scope| {
        if let Some(marks) = scope.borrow_mut().as_mut() {
            marks.insert(key, subjects.to_vec());
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn marks_live_only_inside_one_scope() {
        let runs = Cell::new(0);
        let subject: Subject = Arc::new(1u8);
        let check = || {
            runs.set(runs.get() + 1);
            Ok::<(), ()>(())
        };
        entry(|| {
            once("c", std::slice::from_ref(&subject), check).unwrap();
            once("c", std::slice::from_ref(&subject), check).unwrap();
            once("d", std::slice::from_ref(&subject), check).unwrap();
            boundary(|| once("c", std::slice::from_ref(&subject), check).unwrap());
            once("c", std::slice::from_ref(&subject), check).unwrap();
        });
        assert_eq!(runs.get(), 3);
        once("c", std::slice::from_ref(&subject), check).unwrap();
        once("c", std::slice::from_ref(&subject), check).unwrap();
        assert_eq!(runs.get(), 5);
        assert!(!in_scope());
    }

    #[test]
    fn failed_check_records_no_mark() {
        let subject: Subject = Arc::new(1u8);
        let runs = Cell::new(0);
        entry(|| {
            for _ in 0..2 {
                let result = once("c", std::slice::from_ref(&subject), || {
                    runs.set(runs.get() + 1);
                    Err::<(), _>("no")
                });
                assert_eq!(result, Err("no"));
            }
        });
        assert_eq!(runs.get(), 2);
    }
}
