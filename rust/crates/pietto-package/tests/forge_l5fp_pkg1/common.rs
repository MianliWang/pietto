//! Helpers of lane l5fp-pkg1 beyond the pkg group's `forge/mod.rs`, shared by its test binaries
//! (`#[path = "../../pietto-package/tests/forge_l5fp_pkg1/common.rs"] mod common;` above
//! pietto-package).
#![allow(dead_code, unused_imports, unused_macros)]

/// `tuple((member.name, member.value) for member in Enum)`: a Rust variant's Python member name
/// is its `CamelCase` name in `UPPER_SNAKE` (`PostgresBuiltin` -> `POSTGRES_BUILTIN`).
pub fn vocab<E: std::fmt::Debug + Copy>(
    all: &[E],
    value: impl Fn(E) -> &'static str,
) -> Vec<(String, &'static str)> {
    all.iter()
        .map(|&member| (upper_snake(&format!("{member:?}")), value(member)))
        .collect()
}

/// `CamelCase` -> `UPPER_SNAKE`.
pub fn upper_snake(name: &str) -> String {
    let mut out = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

/// `tuple(field.name for field in fields(Carrier)) == (...)`: an exhaustive destructuring
/// pattern per carrier, so a renamed, added or removed field fails to compile (field order and
/// keyword-only construction are type-enforced: Rust builds structs by field name).
macro_rules! exact_fields {
    ($($carrier:ident { $($field:ident),* $(,)? }),+ $(,)?) => {{
        $(let _ = |value: &$carrier| {
            let $carrier { $($field: _),* } = value;
        };)+
    }};
}
pub(crate) use exact_fields;

/// `vocab` as `(&str, &str)` pairs for comparison with a literal list.
pub fn pairs<'a>(items: &'a [(String, &'static str)]) -> Vec<(&'a str, &'static str)> {
    items
        .iter()
        .map(|(name, value)| (name.as_str(), *value))
        .collect()
}

/// Python's `hash(value)` for the equality-and-hash properties: the derived `Hash`.
pub fn hash_of<T: std::hash::Hash>(value: &T) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(value)
}
