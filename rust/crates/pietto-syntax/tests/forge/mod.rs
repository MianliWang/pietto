//! Forge fixtures of the front group (L5-FORGE-INDEX §3, lane l5fx-front) for the crates below
//! the CLI (syntax, ast, lsp, observe, diag, cli-text): parse results from source text, a
//! unique `tmp_path`, the forging helpers (`replace!`, the list mutators) and `assert_py_err!`.
//! A port lane copies this file into the crate it ports to (`tests/forge/mod.rs`) and declares
//! `mod forge;` in its `tests/forge_<lane>.rs`. The CLI's own kit, with the stage seam the
//! inject rows need, is `pietto-cli-core/src/forge_tests/mod.rs`.
#![allow(dead_code, unused_macros, unused_imports)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use pyvalue::{PyError, PyErrorKind};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A fresh `tmp_path` under `CARGO_TARGET_TMPDIR`, unique per call and per process.
pub fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-front-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    dir
}

/// `_write(tmp_path, name, text)`.
pub fn write(dir: &Path, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("parent dirs");
    std::fs::write(&path, text).expect("a fixture file");
    path
}

/// `str(path)` as the parser's path argument.
pub fn s(path: &Path) -> pyvalue::PyStr {
    pyvalue::PyStr::from(path.to_str().expect("a UTF-8 path"))
}

/// `parse_source(source)`, which must parse without a diagnostic.
pub fn parse(source: &str) -> pietto_syntax::parser_api::ParseResult {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    assert!(parsed.ast.is_some());
    parsed
}

/// `dataclasses.replace(base, field=value, ...)`: a copy with the fields set, then the type's
/// `__post_init__` (Python's `replace` re-runs it): `replace!(base, f = v)` is the
/// `Result<T, PyError>`. `set!(base, f = v)` is `object.__setattr__`: no check runs.
macro_rules! replace {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ($base).clone();
        $(forged.$field = $value;)+
        forged.__post_init__().map(|()| forged)
    }};
}
macro_rules! set {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let mut forged = ($base).clone();
        $(forged.$field = $value;)+
        forged
    }};
}

/// The list forgeries of every Python op (`remove`, `add`, `empty`, `reorder`, `graft`).
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    out.insert(0, items[0].clone());
    out
}
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}
pub fn emptied<T>(_: &[T]) -> Vec<T> {
    Vec::new()
}
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut out = items.to_vec();
    out.swap(i, j);
    out
}
pub fn with_entry<T: Clone>(items: &[T], i: usize, f: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut out = items.to_vec();
    out[i] = f(&items[i]);
    out
}
pub fn graft_from<T: Clone>(items: &[T], other: &[T], i: usize) -> Vec<T> {
    with_entry(items, i, |_| other[i].clone())
}

/// The `PyError` of `result`, which must have failed.
pub fn raised<T: std::fmt::Debug>(result: Result<T, PyError>) -> PyError {
    result.expect_err("no exception raised")
}

/// `pytest.raises(Kind, match=pattern)`: the kind and `re.search(pattern, str(exc))`.
macro_rules! assert_py_err {
    ($result:expr, $kind:ident) => {
        assert_py_err!($result, $kind, "")
    };
    ($result:expr, $kind:ident, $pattern:expr) => {{
        let raised = crate::forge::raised($result);
        assert_eq!(raised.kind, pyvalue::PyErrorKind::$kind, "{raised:?}");
        assert!(
            regex::Regex::new($pattern)
                .expect("a pattern")
                .is_match(&raised.message),
            "{raised:?} does not match {:?}",
            $pattern
        );
        raised
    }};
}
