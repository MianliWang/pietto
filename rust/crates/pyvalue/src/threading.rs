//! `threading.Thread` under `threading.stack_size(n)`: a thread with a stack of a chosen size.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::sync::{Mutex, PoisonError};

/// The memory that must still be free on a new thread: glibc takes 64 MiB for the thread's first
/// heap, and twice as much for a moment.
const HEAP: usize = 192 << 20;

thread_local! {
    /// The stack that [`on_stack`] started this thread for, in bytes; 0 on every other thread.
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

/// The size for the stack of a thread that asks for `stack` bytes, or `None` where the thread must
/// not start.
///
/// The size is `stack` itself, except under a limit of the address space or of the data
/// (`ulimit -v`, `ulimit -d`). Such a limit counts a whole stack. A stack that takes nearly all the
/// room that is left does start, but its thread then has no heap, and Rust ends the process at the
/// first allocation that fails. So there a stack takes at most a sixth of the room: input that goes
/// deep needs several times as much memory. With less room than `stack` bytes there is no size.
///
/// ```
/// assert_eq!(pyvalue::threading::stack_in_room(1 << 20), Some(1 << 20));
/// ```
#[must_use]
pub fn stack_in_room(stack: usize) -> Option<usize> {
    if !limited() {
        return Some(stack);
    }
    let sizes = [stack, stack / 2, stack / 4, stack / 8];
    sizes.into_iter().find(|size| fits(stack.max(6 * size)))
}

/// Whether the process has a limit of its address space or of its data. Without one a trial would
/// only cost time: it takes the lock under which all threads of the process map memory.
fn limited() -> bool {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, getrlimit};
        [Resource::As, Resource::Data].into_iter().any(|resource| getrlimit(resource).current.is_some())
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Whether the process can map `bytes` more.
fn fits(bytes: usize) -> bool {
    let mut trial = Vec::<u8>::new();
    let fits = trial.try_reserve_exact(bytes).is_ok();
    // The compiler may leave out an allocation that nothing reads.
    std::hint::black_box(&trial);
    fits
}

/// Runs `run` on a stack for which `stack` bytes were asked, so the depth it reaches does not depend
/// on the caller's: on this thread if `on_stack` started it for as much, else on a fresh one with the
/// size that [`stack_in_room`] gives. Where no thread can be had it runs on the caller's own stack.
///
/// # Panics
/// With the panic of `run`.
///
/// ```
/// use pyvalue::threading::on_stack;
/// let id = || std::thread::current().id();
/// assert!(on_stack(1 << 20, || id() != on_stack(1 << 21, id) && id() == on_stack(1 << 20, id)));
/// assert_eq!(on_stack(1 << 60, id), id());
/// ```
pub fn on_stack<T: Send>(stack: usize, run: impl FnOnce() -> T + Send) -> T {
    if ASKED.get() >= stack {
        return run();
    }
    let run = Mutex::new(Some(run));
    let once = || run.lock().unwrap_or_else(PoisonError::into_inner).take().map(|run| run());
    let there = || {
        ASKED.set(stack);
        // Asked again on the thread: another one may have taken the room since.
        if limited() && !fits(HEAP) { None } else { once() }
    };
    let done = stack_in_room(stack).and_then(|size| {
        std::thread::scope(|scope| {
            let thread = std::thread::Builder::new().stack_size(size).spawn_scoped(scope, there).ok()?;
            thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    });
    done.or_else(once).unwrap_or_else(|| unreachable!("the thread leaves `run` to the caller, or runs it"))
}
