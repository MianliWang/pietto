//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum BoolOrIntOrFloatOrStr {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrPath {
    Str(String),
    Path(std::path::PathBuf),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// Python `OsStatResult`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OsStatResult;
