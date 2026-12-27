//! Mirror of `pietto.sql.model` (`src/pietto/sql/model.py`, 31 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `sql/model.py:11`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SqlArtifactKind {
    /// `RELATION`
    Relation,
    /// native: the count of a data rule's violations (`check_shapes`).
    Check,
    /// native: the rows that violate a data rule.
    CheckRows,
}
impl SqlArtifactKind {
    pub const ALL: &'static [Self] = &[Self::Relation, Self::Check, Self::CheckRows];
    pub fn value(self) -> &'static str {
        match self {
            Self::Relation => "relation",
            Self::Check => "check",
            Self::CheckRows => "check_rows",
        }
    }
}
impl PartialOrd for SqlArtifactKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for SqlArtifactKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `sql/model.py:18`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SqlArtifact {
    pub name: String,
    pub kind: crate::sql::model::SqlArtifactKind,
    pub sql: String,
}

/// py: `sql/model.py:27`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SqlResult {
    pub artifacts: Vec<std::sync::Arc<crate::sql::model::SqlArtifact>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}
