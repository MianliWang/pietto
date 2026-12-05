//! `tomllib` of CPython 3.13.13 (TOML 1.0), function for function.
//!
//! Positions are code-point indexes, as in Python, so every message's line
//! and column are Python's. `RecursionError` is mirrored too: each Python
//! function call the parser makes is a frame here, so a parse fails exactly
//! when CPython's would with the same frames left. Two pieces of CPython 3.13
//! state are process-wide here as they are there: the `lru_cache` of
//! `_re.cached_tz` (a hit pushes no frame) and the specialization of the
//! four `NestedDict()`/`Flags()` call sites (a site's first call costs one
//! frame, later calls two, because `CALL_ALLOC_AND_ENTER_INIT` pushes a shim
//! frame). Not mirrored: CPython de-specializing such a call when the
//! thread's current data-stack chunk lacks room, which costs one frame
//! fewer at that call.

mod _parser;
mod _re;
pub mod _types;

pub use _parser::{Error, loads};
pub use _re::cached_tz_cache_clear;
