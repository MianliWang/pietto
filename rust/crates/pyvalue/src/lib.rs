//! CPython 3.13 value-layer behaviours that Pietto's output bytes rely on.
//!
//! This crate is the contract-free part of the Pietto parity kit (r19 8.3):
//! it reproduces, byte for byte, the Python primitives that Pietto's CLI,
//! JSON documents, SQL text and diagnostics are built from, without porting
//! any Pietto module. Every behaviour is checked against the oracle
//! interpreter by `tests/differential.rs`.
//!
//! | Python | Rust |
//! |---|---|
//! | `str` (lone surrogates included) | [`PyStr`] |
//! | `repr(float)`, `float.hex`, `float.fromhex` | [`float`] |
//! | `str(int)` / `repr(int)` with the 4300-digit limit | [`PyInt`] |
//! | `Decimal(str)`, `format(Decimal, "f")`, `str(Decimal)`, `normalize()`, `quantize()`, `==`/`<`, `as_tuple()`, `float(Decimal)` | [`decimal`] |
//! | `json.dumps` with every argument set Pietto passes | [`json`] |
//! | `json.loads` of a `str` or UTF-8 `bytes`, its hooks and its `JSONDecodeError` texts | [`json_read`] |
//! | `str.encode` / `bytes.decode` for UTF-8 and UTF-16 | [`codec`] |
//! | `repr(str)`, `ascii(str)`, `repr` of tuple/list/dict/dataclass/enum | [`repr`] |
//! | `int(str)` | [`PyInt::parse`] |
//! | `format(int, "06d")` and the other int specs Pietto writes | [`format`] |
//! | `hashlib.sha256(data).hexdigest()` | [`hashlib`] |
//! | `str(PurePosixPath(p))`, `p.parts`, path order | [`path`] |
//! | `OSError.errno` from an OS error (Windows `winerror_to_errno`), `errno.E*` | [`oserror`] |
//! | `str(UUID)`, `UUID(text)` | [`uuid`] |
//! | `date`/`datetime` `isoformat`, `fromisoformat` | [`datetime`] |
//! | `str.title()` (ASCII) | [`unicode::title_ascii`] |
//! | `unicodedata.category`, `str.is*`, case maps, `split`, `strip`, `splitlines` | [`unicode`] |
//!
//! ```
//! use pyvalue::{float, json, PyStr};
//! assert_eq!(float::repr(1e16), "1e+16");
//! assert_eq!(float::repr(1e-5), "1e-05");
//! assert_eq!(float::hex(0.1), "0x1.999999999999ap-4");
//! let doc = json::Value::Array(vec![json::Value::Float(f64::NAN), json::Value::Str(PyStr::from("é"))]);
//! let text = json::dumps(&doc, &json::DumpsOptions::default()).unwrap();
//! assert_eq!(text.as_str(), Some("[NaN, \"\\u00e9\"]"));
//! ```

#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![warn(missing_docs)]

pub mod codec;
pub mod datetime;
pub mod decimal;
mod error;
pub mod float;
pub mod format;
pub mod hashlib;
mod int;
pub mod json;
pub mod json_read;
pub mod os;
pub mod oserror;
pub mod path;
mod pystr;
pub mod repr;
pub mod unicode;
mod unicode_tables;
pub mod uuid;

pub use error::{PyError, PyErrorKind, catch_type_or_value_error};
pub use int::PyInt;
pub use pystr::{CodePoints, PyPiece, PyStr};
pub use unicode_tables::{CPYTHON_VERSION, UNIDATA_VERSION};
