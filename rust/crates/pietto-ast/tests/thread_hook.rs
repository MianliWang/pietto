//! A panic hook for the calling thread only. A crate's former test files now run in one process
//! (its `integration` binary), so a test that silences or records its expected panics must
//! neither silence a concurrent test's failure nor see its panics. One dispatching hook is
//! installed once and a guard only pushes onto its thread's stack, so a test may take one per
//! corpus case (`pietto-emit`'s aggregation oracle takes 83,837) without stacking hooks. Mounted
//! with `#[path = "../../pietto-ast/tests/thread_hook.rs"] mod thread_hook;` by the integration
//! binaries that silence or record panics.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::panic::PanicHookInfo;
use std::rc::Rc;
use std::sync::Once;

type Hook = Rc<dyn Fn(&PanicHookInfo<'_>)>;

thread_local! {
    /// The calling thread's hooks, innermost last.
    static OWN: RefCell<Vec<Hook>> = const { RefCell::new(Vec::new()) };
}

/// The calling thread's hook while it lives; not `Send`, so it drops on that thread.
#[must_use = "the hook is the thread's only while this guard lives"]
pub struct ThreadPanicHook(PhantomData<*const ()>);

impl Drop for ThreadPanicHook {
    fn drop(&mut self) {
        OWN.with(|own| own.borrow_mut().pop());
    }
}

/// Runs `own` for the calling thread's panics until the guard drops (guards nest), and the
/// process's previous hook for every other panic.
pub fn thread_panic_hook(own: impl Fn(&PanicHookInfo<'_>) + 'static) -> ThreadPanicHook {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let rest = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Cloned out of the stack, so a hook that panics or takes a guard cannot re-borrow it.
            let own = OWN
                .try_with(|own| own.try_borrow().ok().and_then(|own| own.last().cloned()))
                .ok()
                .flatten();
            match own {
                Some(own) => own(info),
                None => rest(info),
            }
        }));
    });
    OWN.with(|stack| stack.borrow_mut().push(Rc::new(own)));
    ThreadPanicHook(PhantomData)
}

#[test]
fn a_thread_hook_sees_only_its_own_thread_while_it_lives() {
    use std::panic::catch_unwind;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEEN: AtomicUsize = AtomicUsize::new(0);
    for _ in 0..100_000 {
        drop(thread_panic_hook(|_| {}));
    }
    let guard = thread_panic_hook(|_| {
        SEEN.fetch_add(1, Ordering::SeqCst);
    });
    let inner = thread_panic_hook(|_| {});
    assert!(catch_unwind(|| panic!("inner")).is_err());
    drop(inner);
    assert!(catch_unwind(|| panic!("own")).is_err());
    assert!(std::thread::spawn(|| panic!("other")).join().is_err());
    assert_eq!(SEEN.load(Ordering::SeqCst), 1);
    drop(guard);
    assert!(catch_unwind(|| panic!("after")).is_err());
    assert_eq!(SEEN.load(Ordering::SeqCst), 1);
    assert_eq!(OWN.with(|own| own.borrow().len()), 0);
}
