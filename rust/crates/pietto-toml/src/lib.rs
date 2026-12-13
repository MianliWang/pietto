//! `pietto-toml`: CPython 3.13.13's `tomllib` (TOML 1.0) and Pietto's
//! `_project/toml_text.py`, with Python's values, messages and
//! `RecursionError` boundary.
//!
//! | Python | Rust |
//! |---|---|
//! | `tomllib.loads` (`tomllib/_parser.py`, `_re.py`, `_types.py`) | [`tomllib`] |
//! | `pietto._project.toml_text.load_toml_text` | [`_project::toml_text`] |
//! | the `dict`/`list`/`str`/`int`/`float`/`bool`/`datetime`/`date`/`time` it returns | [`value`] |

#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

pub mod _project;
pub mod tomllib;
pub mod value;

/// CPython's default `sys.getrecursionlimit()`: the most Python frames a
/// thread may hold. A caller at Python stack depth `d` passes
/// `RECURSION_LIMIT - d` as the `frames` of [`tomllib::loads`] or
/// [`_project::toml_text::load_toml_text`].
pub const RECURSION_LIMIT: u32 = 1000;
