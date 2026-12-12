//! Mirror of `pietto._project.project_verification_scope` (`src/pietto/_project/project_verification_scope.py`, 85 lines; Pietto 191f0eed).
//!
//! Call-scoped verification marks. Inside one top-level call on one thread, a memoized structural
//! verifier runs its complete check at most once for the same exact argument objects; every new
//! top-level call verifies again. A mark is the check and the identity of every argument, recorded
//! only after the complete check returned normally; the scope keeps those arguments alive until it
//! ends, so no identity is reused inside it. Marks are never results, never keyed by content,
//! equality or pin, never persisted, and never shared across calls or threads. An execution
//! owner's attempt (`boundary`) always starts a fresh scope. A batch item (`item`) starts from a
//! copy of its batch's marks and drops the marks it adds, so no item's subjects outlive it.
//!
//! Python's `_plain` (refusing generator and coroutine functions) has no Rust counterpart: a Rust
//! closure runs to completion inside the scope.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// A check's identity (`check` in the mark): its Python qualified name.
pub type Check = &'static str;

/// One argument object: its identity is the `Arc` allocation, kept alive by the mark. Marks live
/// in a thread-local scope, so a subject need not be `Send` or `Sync`.
pub type Subject = Arc<dyn Any>;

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
    #[cfg(feature = "forge-counters")]
    audit::record(|a| a.entries.push(std::any::type_name_of_val(&function)));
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

/// A batch item: a scope that starts with a copy of the caller's marks, so the item relies on the
/// checks its batch already passed, and whose own marks end with it; the caller's scope is
/// restored. Without a caller's scope it is a fresh one.
pub fn item<R>(function: impl FnOnce() -> R) -> R {
    #[cfg(feature = "forge-counters")]
    audit::record(|a| a.entries.push(std::any::type_name_of_val(&function)));
    let seeded = SCOPE
        .with(|scope| scope.borrow().clone())
        .unwrap_or_default();
    let _restore = replace_scope(Some(seeded));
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
        #[cfg(feature = "forge-counters")]
        audit::record(|a| a.calls.push((check, false)));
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
        #[cfg(feature = "forge-counters")]
        audit::shadow(check, run);
        return Ok(());
    }
    #[cfg(feature = "forge-counters")]
    audit::record(|a| a.calls.push((check, false)));
    run()?;
    SCOPE.with(|scope| {
        if let Some(marks) = scope.borrow_mut().as_mut() {
            marks.insert(key, subjects.to_vec());
        }
    });
    Ok(())
}

/// Test seam (feature `forge-counters`; dependents' dev-dependencies only): what one audited call
/// did on this thread. While an audit is on, every mark hit also re-runs the complete check it
/// skips (py: `test_project_verification_scope.py`'s `_ShadowScope`), so a hit that hides a
/// failure shows as a divergence.
#[cfg(feature = "forge-counters")]
pub mod audit {
    use super::Check;
    use std::cell::RefCell;

    /// One audited call's observations, in call order.
    #[derive(Debug, Default)]
    pub struct Audit {
        /// The check of every `once` call, inside a scope or not, and whether it hit a mark.
        pub calls: Vec<(Check, bool)>,
        /// The hits whose re-run check failed.
        pub divergences: Vec<Check>,
        /// The closure type of every `entry` call: `<module path>::<function>::{{closure}}`.
        pub entries: Vec<&'static str>,
    }

    impl Audit {
        /// The checks of the mark hits.
        pub fn hits(&self) -> Vec<Check> {
            (self.calls.iter())
                .filter(|(_, hit)| *hit)
                .map(|(check, _)| *check)
                .collect()
        }
    }

    thread_local! {
        static AUDIT: RefCell<Option<Audit>> = const { RefCell::new(None) };
    }

    pub(super) fn record(f: impl FnOnce(&mut Audit)) {
        AUDIT.with(|audit| audit.borrow_mut().as_mut().map(f));
    }

    /// A hit: re-run the skipped check (no borrow is held while it runs).
    pub(super) fn shadow<E>(check: Check, run: impl FnOnce() -> Result<(), E>) {
        if AUDIT.with(|audit| audit.borrow().is_none()) {
            return;
        }
        record(|a| a.calls.push((check, true)));
        if run().is_err() {
            record(|a| a.divergences.push(check));
        }
    }

    /// Run `call` with this thread's audit on; the outer audit (if any) is restored after.
    pub fn audited<R>(call: impl FnOnce() -> R) -> (R, Audit) {
        let outer = AUDIT.with(|audit| audit.replace(Some(Audit::default())));
        let result = call();
        let audit = AUDIT.with(|audit| audit.replace(outer)).unwrap_or_default();
        (result, audit)
    }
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
    fn an_item_keeps_its_batchs_marks_and_drops_its_own() {
        let runs = Cell::new(0);
        let subject: Subject = Arc::new(1u8);
        let check = || {
            runs.set(runs.get() + 1);
            Ok::<(), ()>(())
        };
        entry(|| {
            once("batch", std::slice::from_ref(&subject), check).unwrap();
            for _ in 0..2 {
                item(|| {
                    once("batch", std::slice::from_ref(&subject), check).unwrap();
                    once("item", std::slice::from_ref(&subject), check).unwrap();
                    once("item", std::slice::from_ref(&subject), check).unwrap();
                });
            }
            assert_eq!(runs.get(), 3);
            once("batch", std::slice::from_ref(&subject), check).unwrap();
            once("item", std::slice::from_ref(&subject), check).unwrap();
        });
        assert_eq!(runs.get(), 4);
        item(|| once("batch", std::slice::from_ref(&subject), check).unwrap());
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
