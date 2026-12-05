//! psycopg's exception classes, by name: Pietto records `type(error).__name__`
//! and `error.sqlstate`, never the message.

use super::tables::{BASE_EXC, SQLCODES};

/// A raised psycopg exception: its class `__name__`, its `sqlstate` attribute
/// and the message (kept for debugging; Pietto never reads it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PgError {
    /// `type(error).__name__`, e.g. `"QueryCanceled"`, `"OperationalError"`.
    pub class: &'static str,
    /// `error.sqlstate`: the server's code for an error from a result, else `None`.
    pub sqlstate: Option<String>,
    /// `str(error)`, best effort.
    pub message: String,
}

impl PgError {
    /// A client-side error: no SQLSTATE.
    #[must_use]
    pub fn client(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            sqlstate: None,
            message: message.into(),
        }
    }

    /// `psycopg.errors.error_from_result`: the class `sqlstate` picks; the
    /// attribute is the code itself whenever the server sent one.
    #[must_use]
    pub fn from_server(sqlstate: &str, message: impl Into<String>) -> Self {
        Self {
            class: class_for_state(sqlstate),
            sqlstate: (!sqlstate.is_empty()).then(|| sqlstate.to_owned()),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for PgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.class, self.message)
    }
}

impl std::error::Error for PgError {}

/// `psycopg.errors._class_for_state(sqlstate).__name__`: the generated class
/// for a known code (`lookup` upper-cases it), else the class prefix's base
/// class (two characters, then one), else `DatabaseError`.
#[must_use]
pub fn class_for_state(sqlstate: &str) -> &'static str {
    let upper = sqlstate.to_ascii_uppercase();
    if let Ok(i) = SQLCODES.binary_search_by(|(code, _)| (*code).cmp(upper.as_str())) {
        return SQLCODES[i].1;
    }
    // `sqlstate[:2]` / `sqlstate[:1]` on the code as received (not upper-cased).
    let prefix = |n: usize| {
        sqlstate
            .char_indices()
            .nth(n)
            .map_or(sqlstate, |(i, _)| &sqlstate[..i])
    };
    for n in [2, 1] {
        if let Some((_, class)) = BASE_EXC.iter().find(|(p, _)| *p == prefix(n)) {
            return class;
        }
    }
    "DatabaseError"
}
