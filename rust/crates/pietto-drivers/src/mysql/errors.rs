//! mysql-connector-python's exception classes: Pietto records the class
//! name, `errno` and `sqlstate` (`project_execution_mysql_native.failure`).

use super::tables::{ERROR_EXCEPTIONS, SQLSTATE_CLASS_EXCEPTION};

/// A raised `mysql.connector.errors.Error` (or another exception the driver lets through).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MyError {
    /// `type(error).__name__`.
    pub class: &'static str,
    /// `error.errno` when it is an int.
    pub errno: Option<i32>,
    /// `error.sqlstate` when it is a str.
    pub sqlstate: Option<String>,
    /// `error.msg`, best effort.
    pub message: String,
}

impl std::fmt::Display for MyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.class, self.message)
    }
}

impl std::error::Error for MyError {}

/// `errors.get_mysql_exception(errno, msg, sqlstate)`'s class name (no custom
/// mapping is registered): the errno table, then for a non-empty SQLSTATE its
/// two-character class, else `DatabaseError`.
#[must_use]
pub fn exception_class(errno: i32, sqlstate: Option<&str>) -> &'static str {
    if let Ok(n) = u16::try_from(errno)
        && let Ok(i) = ERROR_EXCEPTIONS.binary_search_by_key(&n, |e| e.0)
    {
        return ERROR_EXCEPTIONS[i].1;
    }
    match sqlstate {
        None | Some("") => "DatabaseError",
        Some(state) => {
            let class = state
                .char_indices()
                .nth(2)
                .map_or(state, |(i, _)| &state[..i]);
            SQLSTATE_CLASS_EXCEPTION
                .iter()
                .find(|(p, _)| *p == class)
                .map_or("DatabaseError", |(_, c)| c)
        }
    }
}

impl MyError {
    /// The exception for a server ERR packet.
    #[must_use]
    pub fn from_server(errno: i32, sqlstate: Option<&str>, message: impl Into<String>) -> Self {
        // An errno outside the table with an empty SQLSTATE raises DatabaseError(msg, errno): no sqlstate.
        let in_table = u16::try_from(errno)
            .is_ok_and(|n| ERROR_EXCEPTIONS.binary_search_by_key(&n, |e| e.0).is_ok());
        Self {
            class: exception_class(errno, sqlstate),
            errno: Some(errno),
            sqlstate: sqlstate
                .filter(|s| in_table || !s.is_empty())
                .map(str::to_owned),
            message: message.into(),
        }
    }

    /// A client-side exception (`errno` as the driver sets it, often 2013 or 2055).
    #[must_use]
    pub fn client(class: &'static str, errno: Option<i32>, message: impl Into<String>) -> Self {
        Self {
            class,
            errno,
            sqlstate: None,
            message: message.into(),
        }
    }
}
