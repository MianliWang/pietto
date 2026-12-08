//! The Python frames the oracle's PostgreSQL realization holds. CPython 3.13 counts every Python
//! frame against its recursion limit (1000) and raises RecursionError past it, which `_emit_owner`
//! reports as PIE-S2006 (`_project/project_sql_emission_cli.py:807`). Each function of this crate
//! that mirrors a Python function on the realization's deep paths enters one frame while it runs
//! (`enter`; a lambda, generator expression or property the Python calls there enters its own);
//! `measure` runs a realization from its caller's depth and answers the deepest frame it reached.
//! Measured against 0.2.3 (CPython 3.13.13) by `stage2/prep/emitdepth2/frames.py`.

use std::cell::{Cell, RefCell};

thread_local! {
    /// (current depth, deepest depth) of the running measurement.
    static FRAMES: Cell<(i64, i64)> = const { Cell::new((0, 0)) };
    /// The argument each Python `functools.lru_cache(maxsize=1)` holds: (function, address).
    static CACHED: RefCell<Vec<(&'static str, usize)>> = const { RefCell::new(Vec::new()) };
}

/// The most frames CPython's default recursion limit admits.
pub const RECURSION_LIMIT: i64 = 1000;

/// One Python frame, held while the mirrored function runs.
#[must_use]
pub struct Frame;

/// Enter the frame of the mirrored Python function `_name` (named for the reader).
pub fn enter(_name: &'static str) -> Frame {
    FRAMES.with(|frames| {
        let (depth, deepest) = frames.get();
        frames.set((depth + 1, deepest.max(depth + 1)));
    });
    Frame
}

/// A generator expression or lambda of the Python around `run`: one frame while it runs.
pub fn genexpr<T>(run: impl FnOnce() -> T) -> T {
    let _frame = enter("<genexpr>");
    run()
}

/// Python calls that return at once (a property, a helper of another crate's module): `names`
/// nested frames above the current one, entered and left.
pub fn peak(names: &[&'static str]) {
    let above = i64::try_from(names.len()).expect("a handful of frames");
    FRAMES.with(|frames| {
        let (depth, deepest) = frames.get();
        frames.set((depth, deepest.max(depth + above)));
    });
}

impl Drop for Frame {
    fn drop(&mut self) {
        FRAMES.with(|frames| {
            let (depth, deepest) = frames.get();
            frames.set((depth - 1, deepest));
        });
    }
}

/// Python's `functools.lru_cache(maxsize=1)` of `function` over one object alive for the whole
/// measurement: whether `key` (its address) is the one that cache holds, so the call enters no
/// frame of `function`; else the cache holds `key` from now on.
pub fn cached(function: &'static str, key: usize) -> bool {
    CACHED.with(|cached| {
        let mut cached = cached.borrow_mut();
        match cached.iter_mut().find(|(name, _)| *name == function) {
            Some((_, held)) => std::mem::replace(held, key) == key,
            None => {
                cached.push((function, key));
                false
            }
        }
    })
}

/// Run `run` without counting its frames (what Python answers from a cache, recomputed here).
pub fn hidden<T>(run: impl FnOnce() -> T) -> T {
    let saved = FRAMES.with(Cell::get);
    let value = run();
    FRAMES.with(|frames| frames.set(saved));
    value
}

/// Run `run` with its caller's Python frame `depth` frames deep; answer its value and the
/// deepest frame it reached. Each measurement starts with an empty cache (`cached`): the
/// objects Python's caches hold are its own.
pub fn measure<T>(depth: i64, run: impl FnOnce() -> T) -> (T, i64) {
    let saved = FRAMES.with(|frames| frames.replace((depth, depth)));
    let held = CACHED.with(|cached| cached.take());
    let value = run();
    CACHED.with(|cached| cached.replace(held));
    let deepest = FRAMES.with(|frames| frames.replace(saved)).1;
    (value, deepest)
}
