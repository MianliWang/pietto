//! CPython 3.13 runs a call site unspecialized the first time, so the
//! process's first `NestedDict()` costs one frame and later ones two (oracle:
//! `load_toml_text("")` needs 3 frames on a process's first call, 4 after).
//! Its own test binary, so no other call ran first.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use pietto_toml::_project::toml_text::{Error, load_toml_text};

#[test]
fn first_call_is_unspecialized() {
    assert!(load_toml_text("", 3).is_ok());
    assert!(matches!(load_toml_text("", 3), Err(Error::Recursion)));
    assert!(load_toml_text("", 4).is_ok());
}
