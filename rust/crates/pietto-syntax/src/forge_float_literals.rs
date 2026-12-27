//! Test-only (`forge-float-literals`): a dotted number read as the `Float` it was before it was an
//! exact decimal, as `Float(1.5)` is one now. The recorded answers of the Python implementation
//! stand for that reading; a test that replays them parses under [`read`].

use std::cell::Cell;

thread_local! {
    static READS: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread reads a dotted number as a `Float`.
#[must_use]
pub fn reads() -> bool {
    READS.get()
}

/// Read each dotted number of this thread's parses as a `Float` until the guard is dropped.
#[must_use]
pub fn read() -> FloatLiterals {
    FloatLiterals(READS.replace(true))
}

/// See [`read`].
pub struct FloatLiterals(bool);

impl Drop for FloatLiterals {
    fn drop(&mut self) {
        READS.set(self.0);
    }
}
