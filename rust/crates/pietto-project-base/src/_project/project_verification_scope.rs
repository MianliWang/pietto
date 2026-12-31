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
//!
//! A scope also holds the call's shared results (owner 2026-12-12, X1 A; PL.161), which Python
//! does not have: [`shared`] computes a result at most once for the same exact argument objects
//! inside one top-level call, every item of its batch reuses it, and it ends with the call, or
//! with [`apart`]; an attempt boundary starts without results.
//!
//! [`Proven`] is the one mark that outlives a call: an immutable value holds it itself, so it is
//! about that value alone and ends with it (the roadmap's policy: a verification result is reused
//! only for the same immutable input).

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// A check's identity (`check` in the mark): its Python qualified name.
pub type Check = &'static str;

/// One argument object: its identity is the `Arc` allocation, kept alive by the mark. Marks live
/// in a thread-local scope, so a subject need not be `Send` or `Sync`.
pub type Subject = Arc<dyn Any>;

type Marks = HashMap<(Check, Vec<usize>), Vec<Subject>>;

/// A shared result (an `Arc<T>` in the box) with the subjects that keep its key's identities alive.
type Results = HashMap<(Check, Vec<usize>), (Vec<Subject>, Box<dyn Any>)>;

#[derive(Default)]
struct Scope {
    marks: Marks,
    /// One table per top-level call or attempt: a batch item shares it, so a result an item
    /// computes serves the batch's later items and still ends with the call.
    results: Rc<RefCell<Results>>,
}

thread_local! {
    /// py: `_local.scope`
    static SCOPE: RefCell<Option<Scope>> = const { RefCell::new(None) };
}

/// Restores the scope it replaced when dropped, as the Python `finally:` does.
struct Restore(Option<Scope>);

impl Drop for Restore {
    fn drop(&mut self) {
        let outer = self.0.take();
        SCOPE.with(|scope| *scope.borrow_mut() = outer);
    }
}

fn replace_scope(fresh: Option<Scope>) -> Restore {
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
    let _restore = replace_scope(Some(Scope::default()));
    function()
}

/// py: `_project/project_verification_scope.py:55`: an owner's attempt boundary: a fresh scope;
/// the caller's is restored.
pub fn boundary<R>(function: impl FnOnce() -> R) -> R {
    let _restore = replace_scope(Some(Scope::default()));
    function()
}

/// A batch item: a scope that starts with a copy of the caller's marks, so the item relies on the
/// checks its batch already passed, and whose own marks end with it; it shares the caller's
/// results. The caller's scope is restored. Without a caller's scope it is a fresh one.
pub fn item<R>(function: impl FnOnce() -> R) -> R {
    #[cfg(feature = "forge-counters")]
    audit::record(|a| a.entries.push(std::any::type_name_of_val(&function)));
    let seeded = SCOPE
        .with(|scope| {
            scope.borrow().as_ref().map(|outer| Scope {
                marks: outer.marks.clone(),
                results: Rc::clone(&outer.results),
            })
        })
        .unwrap_or_default();
    let _restore = replace_scope(Some(seeded));
    function()
}

/// Runs `function` in the caller's scope and drops the shared results that it adds, for objects that
/// end with it, as the changed program of one batch item.
pub fn apart<R>(function: impl FnOnce() -> R) -> R {
    let results = SCOPE.with(|scope| scope.borrow().as_ref().map(|s| Rc::clone(&s.results)));
    let before: Option<HashSet<_>> =
        (results.as_ref()).map(|results| results.borrow().keys().cloned().collect());
    let found = function();
    if let (Some(results), Some(before)) = (results, before) {
        (results.borrow_mut()).retain(|key, _| before.contains(key));
    }
    found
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
        let _restore = replace_scope(Some(Scope::default()));
        return run();
    }
    let key = (check, subjects.iter().map(identity).collect::<Vec<_>>());
    if SCOPE.with(|scope| {
        scope
            .borrow()
            .as_ref()
            .is_some_and(|scope| scope.marks.contains_key(&key))
    }) {
        #[cfg(feature = "forge-counters")]
        audit::shadow(check, run);
        return Ok(());
    }
    #[cfg(feature = "forge-counters")]
    audit::record(|a| a.calls.push((check, false)));
    run()?;
    SCOPE.with(|scope| {
        if let Some(scope) = scope.borrow_mut().as_mut() {
            scope.marks.insert(key, subjects.to_vec());
        }
    });
    Ok(())
}

/// The mark that an immutable value carries once its complete check passed: each later check of the
/// same value is this mark, in whatever call and on whatever thread. It belongs in a value whose
/// check reads nothing but the value itself. A copy of the value starts without the mark.
#[derive(Default)]
pub struct Proven(OnceLock<()>);

impl Clone for Proven {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Proven {
    /// Run the complete `check` unless it already passed for the value that holds this mark. A
    /// failed check leaves no mark.
    ///
    /// # Errors
    /// The check's own.
    pub fn once<E>(&self, check: Check, run: impl FnOnce() -> Result<(), E>) -> Result<(), E> {
        if self.0.get().is_some() {
            #[cfg(feature = "forge-counters")]
            audit::shadow(check, run);
            return Ok(());
        }
        #[cfg(feature = "forge-counters")]
        audit::record(|a| a.calls.push((check, false)));
        let _ = check;
        run()?;
        let _ = self.0.set(());
        Ok(())
    }
}

/// The call's result of `compute` for these exact objects (owner 2026-12-12, X1 A; PL.161):
/// computed at most once inside one top-level call, its batch items included, and dropped with the
/// call; an attempt boundary starts without results, and without a scope the result is this
/// caller's alone. A failed computation records nothing. The result keeps its subjects alive until
/// the call ends, so they must be objects the whole call shares. What is one item's own belongs in
/// [`apart`].
pub fn shared<T: 'static, E>(
    check: Check,
    subjects: &[Subject],
    compute: impl FnOnce() -> Result<T, E>,
) -> Result<Arc<T>, E> {
    let results = SCOPE.with(|scope| scope.borrow().as_ref().map(|s| Rc::clone(&s.results)));
    let Some(results) = results else {
        #[cfg(feature = "forge-counters")]
        audit::record(|a| a.shared.push((check, false)));
        let _restore = replace_scope(Some(Scope::default()));
        return compute().map(Arc::new);
    };
    let key = (check, subjects.iter().map(identity).collect::<Vec<_>>());
    let found =
        (results.borrow().get(&key)).and_then(|(_, value)| value.downcast_ref::<Arc<T>>().cloned());
    #[cfg(feature = "forge-counters")]
    audit::record(|a| a.shared.push((check, found.is_some())));
    if let Some(found) = found {
        return Ok(found);
    }
    // No borrow is held while it runs: `compute` may reach the scope itself.
    let value = Arc::new(compute()?);
    let kept: Box<dyn Any> = Box::new(Arc::clone(&value));
    results.borrow_mut().insert(key, (subjects.to_vec(), kept));
    Ok(value)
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
        /// The check of every `shared` call and whether it reused the call's result.
        pub shared: Vec<(Check, bool)>,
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
    fn a_shared_result_serves_one_call_and_its_items_only() {
        let runs = Cell::new(0);
        let subject: Subject = Arc::new(1u8);
        let compute = || {
            runs.set(runs.get() + 1);
            Ok::<_, ()>(runs.get())
        };
        let share = || *shared("r", std::slice::from_ref(&subject), compute).unwrap();
        // Two calls never share a result; inside one, every batch item reuses the first.
        for call in 0..2 {
            entry(|| {
                assert_eq!(share(), 2 * call + 1);
                for _ in 0..2 {
                    item(|| assert_eq!(share(), 2 * call + 1));
                }
                boundary(|| assert_eq!(share(), 2 * call + 2));
                assert_eq!(share(), 2 * call + 1);
            });
        }
        assert_eq!(runs.get(), 4);
        // A result an item computes serves the batch's later items and ends with the call.
        entry(|| {
            item(|| assert_eq!(share(), 5));
            item(|| assert_eq!(share(), 5));
        });
        assert_eq!((share(), share()), (6, 7));
        assert!(!in_scope());
    }

    #[test]
    fn a_shared_result_ends_with_its_call() {
        let subject: Subject = Arc::new(1u8);
        let result = entry(|| {
            let result = shared("r", std::slice::from_ref(&subject), || Ok::<_, ()>(1u8));
            item(|| shared("r", std::slice::from_ref(&subject), || Err::<u8, ()>(())).unwrap());
            result.unwrap()
        });
        // The call's table kept the result and its subject alive; it dropped both at the end.
        assert_eq!(
            (Arc::strong_count(&result), Arc::strong_count(&subject)),
            (1, 1)
        );
    }

    #[test]
    fn a_result_apart_ends_with_its_function() {
        let runs = Cell::new(0);
        let [shared_by_all, own]: [Subject; 2] = [Arc::new(1u8), Arc::new(2u8)];
        let share = |subject: &Subject| {
            let compute = || {
                runs.set(runs.get() + 1);
                Ok::<_, ()>(runs.get())
            };
            *shared("r", std::slice::from_ref(subject), compute).unwrap()
        };
        entry(|| {
            assert_eq!(share(&shared_by_all), 1);
            for call in 0..2 {
                item(|| {
                    apart(|| {
                        assert_eq!(share(&shared_by_all), 1);
                        assert_eq!((share(&own), share(&own)), (2 + call, 2 + call));
                    });
                });
                assert_eq!(Arc::strong_count(&own), 1);
            }
            assert_eq!(share(&shared_by_all), 1);
        });
        // Without a scope each result is its caller's alone.
        apart(|| assert_eq!((share(&own), share(&own)), (4, 5)));
        assert!(!in_scope());
    }

    #[test]
    fn a_proven_value_is_checked_once_and_its_copy_again() {
        let runs = Cell::new(0);
        let check = |passes: bool| {
            runs.set(runs.get() + 1);
            if passes { Ok(()) } else { Err("no") }
        };
        let value = Proven::default();
        assert_eq!(value.once("c", || check(false)), Err("no"));
        assert_eq!(value.once("c", || check(true)), Ok(()));
        boundary(|| assert_eq!(value.once("c", || check(false)), Ok(())));
        assert_eq!(runs.get(), 2);
        assert_eq!(value.clone().once("c", || check(false)), Err("no"));
        assert_eq!(runs.get(), 3);
    }

    #[test]
    fn a_failed_computation_records_nothing() {
        let subject: Subject = Arc::new(1u8);
        let runs = Cell::new(0);
        entry(|| {
            for _ in 0..2 {
                let result = shared("r", std::slice::from_ref(&subject), || {
                    runs.set(runs.get() + 1);
                    Err::<u8, _>("no")
                });
                assert_eq!(result, Err("no"));
            }
        });
        assert_eq!(runs.get(), 2);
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
