//! The forge kit shared by the qbir group's home crates (`pietto-qbir/tests/forge/`,
//! `pietto-ir/tests/forge/` includes this file): Python's shallow `copy` ([`Forge`],
//! [`forge_copy!`], [`replace!`]), list mutators, [`py_err`] and [`assert_py_err!`]. Its macros
//! name `$crate::forge::...`: the including test crate declares `mod forge` re-exporting this.
#![allow(dead_code, unused_macros, unused_imports)]

use std::sync::Arc;

pub use pyvalue::{PyError, PyErrorKind};

/// Python's shallow `copy(value)`: a new struct whose fields are the same objects.
pub trait Forge: Sized {
    fn forge_copy(&self) -> Self;
}

/// `forge_copy!(Type { field, ... }, ...)`: implement [`Forge`] by cloning every field (the
/// struct literal fails to compile when a field is missing).
#[macro_export]
macro_rules! forge_copy {
    ($($ty:path { $($field:ident),* $(,)? }),* $(,)?) => {
        $(impl $crate::forge::Forge for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        })*
    };
}

/// `replace!(base, field = value, ...)`: a [`Forge::forge_copy`] of `base` (any `&T`, `Arc<T>`)
/// with the fields set (`copy` + `object.__setattr__`).
#[macro_export]
macro_rules! replace {
    ($base:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        #[allow(unused_imports)]
        use $crate::forge::Forge as _;
        // Method syntax: auto-deref through `&` and `Arc` to the struct.
        let mut forged = ($base).forge_copy();
        $(forged.$field = $value;)+
        forged
    }};
}

/// `with_entry(items, i, f)`: item `i` replaced by `f(item)`.
pub fn with_entry<T: Clone>(items: &[T], index: usize, f: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut items = items.to_vec();
    items[index] = f(&items[index]);
    items
}
/// Without the first item.
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}
/// Without the last item.
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}
/// The first item twice.
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut items = items.to_vec();
    items.insert(0, items[0].clone());
    items
}
/// Reversed.
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}
/// Empty.
pub fn emptied<T>(_: &[T]) -> Vec<T> {
    Vec::new()
}
/// Items `i` and `j` swapped.
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut items = items.to_vec();
    items.swap(i, j);
    items
}
/// Item `i` replaced by `other` (a graft from a foreign or equal-looking structure).
pub fn graft_from<T: Clone>(items: &[T], index: usize, other: T) -> Vec<T> {
    with_entry(items, index, |_| other)
}
/// `items` with every item that is `old` (by `Arc` identity) replaced by `new`.
pub fn substituted<T>(items: &[Arc<T>], old: &Arc<T>, new: &Arc<T>) -> Vec<Arc<T>> {
    (items.iter())
        .map(|item| {
            if Arc::ptr_eq(item, old) {
                new.clone()
            } else {
                item.clone()
            }
        })
        .collect()
}

fn kind_of(name: &str) -> Option<PyErrorKind> {
    Some(match name {
        "ValueError" => PyErrorKind::ValueError,
        "TypeError" => PyErrorKind::TypeError,
        "OverflowError" => PyErrorKind::OverflowError,
        "RecursionError" => PyErrorKind::RecursionError,
        _ => return None,
    })
}

/// Run `f`; a `PyError` result or a `panic!("ValueError: message")` (the project-core
/// validators' form) both come back as `Err(PyError)`. Any other panic propagates.
pub fn py_err<T>(f: impl FnOnce() -> Result<T, PyError>) -> Result<T, PyError> {
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    drop(quiet);
    match caught {
        Ok(result) => result,
        Err(payload) => {
            let text = (payload.downcast_ref::<String>().cloned())
                .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            match text
                .split_once(": ")
                .and_then(|(kind, message)| Some((kind_of(kind)?, message)))
            {
                Some((kind, message)) => Err(PyError {
                    kind,
                    message: message.to_owned(),
                }),
                None => std::panic::resume_unwind(payload),
            }
        }
    }
}

/// `py_err` of a check that signals only by panicking (`fn validate(&self)`).
pub fn py_check(f: impl FnOnce()) -> Result<(), PyError> {
    py_err(|| {
        f();
        Ok(())
    })
}

/// `re.search(pattern, message)` (a function, so a loop of assertions compiles no regex inline).
pub fn py_search(pattern: &str, message: &str) -> bool {
    regex::Regex::new(pattern)
        .expect("pattern")
        .is_match(message)
}

/// `assert_py_err!(result, ValueError, r"regex")`: `result` is `Err` of that kind and its
/// message matches the test's `match=` pattern (`re.search`).
#[macro_export]
macro_rules! assert_py_err {
    ($result:expr, $kind:ident $(| $more:ident)*, $pattern:expr) => {{
        match $result {
            Ok(_) => panic!("expected {} matching {:?}, got Ok", stringify!($kind), $pattern),
            Err(error) => {
                let error: $crate::forge::PyError = error;
                assert!(
                    [$crate::forge::PyErrorKind::$kind $(, $crate::forge::PyErrorKind::$more)*]
                        .contains(&error.kind),
                    "kind {:?}: {}",
                    error.kind,
                    error.message
                );
                assert!(
                    $crate::forge::py_search($pattern, &error.message),
                    "{:?} does not match {:?}",
                    error.message,
                    $pattern
                );
            }
        }
    }};
    ($result:expr, $kind:ident $(| $more:ident)*) => {
        $crate::assert_py_err!($result, $kind $(| $more)*, "")
    };
}
