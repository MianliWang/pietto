//! `pietto-plan`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

/// Test-only call counts of named functions, per thread (lead 2026-12-07T07:56Z, L5-FORGE-INDEX
/// Q2 (b)): Python's forbid tests monkeypatch a function to fail when called; the ports count
/// the calls instead. Only dependents' dev-dependencies enable the feature, so release builds
/// and the wheel never contain it.
#[cfg(feature = "forge-counters")]
pub mod forge_counters {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    thread_local! {
        static CALLS: RefCell<BTreeMap<&'static str, usize>> = const { RefCell::new(BTreeMap::new()) };
    }
    /// Counts one call of `name` (Python's `module.function`).
    pub fn hit(name: &'static str) {
        CALLS.with(|calls| *calls.borrow_mut().entry(name).or_default() += 1);
    }
    /// This thread's counts so far.
    #[must_use]
    pub fn calls() -> BTreeMap<&'static str, usize> {
        CALLS.with(|calls| calls.borrow().clone())
    }
}
pub mod _project;
pub mod ports;
pub mod py;
