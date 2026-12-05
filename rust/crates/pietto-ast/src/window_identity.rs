//! `pietto/_window_identity.py`: private source-preserving identities for
//! parsed window-function calls.

use crate::ast_nodes::AstError;

crate::ast_nodes::str_enum! {
    /// The syntactic role carried by a parsed window-function identity.
    WindowFunctionRole { WindowFunction = "window_function" }
}

/// A private, source-preserving window-function identity value (a plain
/// frozen dataclass: compared by value, never by identity).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WindowFunctionIdentity {
    /// The dotted callee parts before the name, as written.
    pub namespace: Vec<String>,
    /// The callee name.
    pub name: String,
    /// Always [`WindowFunctionRole::WindowFunction`].
    pub role: WindowFunctionRole,
}

impl WindowFunctionIdentity {
    /// `__post_init__`: reject malformed identity values without
    /// normalizing source text (the type checks are Rust's).
    ///
    /// # Errors
    /// The `ValueError` Python raises for an empty component or name.
    pub fn check(&self) -> Result<(), AstError> {
        if self.namespace.iter().any(String::is_empty) {
            return Err(AstError::value("namespace components must be non-empty"));
        }
        if self.name.is_empty() {
            return Err(AstError::value("name must be non-empty"));
        }
        Ok(())
    }
}
