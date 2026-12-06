//! Mirror of `pietto._project_explain.model` (`src/pietto/_project_explain/model.py`, 212 lines; Pietto 191f0eed).
//!
//! Every `__post_init__` returns the Python exception as a [`PyError`]; the exact-type checks
//! (`type(x) is not C`) are the Rust types. [`ProjectExplainEnvelope`] is
//! `ProjectExplainEnvelope[ProjectExplainPayload]`, its only instantiation.

use std::sync::Arc;

use pietto_diag::errors::Severity;
use pyvalue::{PyError, PyErrorKind};

use crate::_project_explain::composition::ProjectExplainPayload;

/// py: `_project_explain/model.py:13`
pub const PROJECT_EXPLAIN_ARTIFACT_NAME: &str = "Project Explain Artifact v1";

pub(crate) fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

pub(crate) fn type_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::TypeError,
        message: message.into(),
    }
}

/// `raise ValueError(message)` unless `condition`.
pub(crate) fn require(condition: bool, message: &str) -> Result<(), PyError> {
    if condition {
        Ok(())
    } else {
        Err(value_error(message))
    }
}

/// Build a dataclass value: run its `__post_init__` and share it.
macro_rules! post {
    ($value:expr) => {{
        let value = $value;
        value.__post_init__()?;
        ::std::sync::Arc::new(value)
    }};
}
pub(crate) use post;

/// The StrEnum boilerplate: variants, `value()`, and ordering by value.
macro_rules! str_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant),+
        }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub fn value(self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
            /// `Enum(value)`; `None` is Python's `ValueError`.
            pub fn from_value(value: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|item| item.value() == value)
            }
        }
        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $name {
            /// A StrEnum orders as its str value.
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.value().cmp(other.value())
            }
        }
    };
}
pub(crate) use str_enum;

str_enum!(
    /// py: `_project_explain/model.py:16`
    ProjectExplainFormat { ProjectExplainV1 = "pietto.project-explain.v1" }
);

str_enum!(
    /// py: `_project_explain/model.py:20`
    ProjectExplainEvidencePosture {
        SourceFact = "source_fact",
        DeterministicDerivation = "deterministic_derivation",
        Unavailable = "unavailable",
        Conflicting = "conflicting",
    }
);

str_enum!(
    /// py: `_project_explain/model.py:27`
    ProjectExplainRequirementStage {
        Request = "request",
        Resolution = "resolution",
        Result = "result",
    }
);

str_enum!(
    /// py: `_project_explain/model.py:33`
    ProjectExplainLogicalPathKind {
        ProjectRelative = "project_relative",
        PackageRelative = "package_relative",
        UpstreamSourceLocator = "upstream_source_locator",
    }
);

/// py: `_project_explain/model.py:40`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainLogicalPath {
    pub kind: ProjectExplainLogicalPathKind,
    pub value: String,
}
/// shortcut: Project Explain keeps `String` text, so a path or message holding a lone surrogate
/// (a file name that is not UTF-8) is the `UnicodeEncodeError` its JSON writer raises, where
/// Python's text writer would print it; upgrade with a cell that reaches it.
///
/// # Errors
/// `UnicodeEncodeError` at the first surrogate.
pub fn _utf8(text: &pyvalue::PyStr) -> Result<String, PyError> {
    match text.as_str() {
        Some(text) => Ok(text.to_owned()),
        None => Err(
            pyvalue::codec::encode_utf8(text, pyvalue::codec::Errors::Strict)
                .expect_err("a str with a surrogate"),
        ),
    }
}

impl ProjectExplainLogicalPath {
    pub fn new(
        kind: ProjectExplainLogicalPathKind,
        value: impl Into<String>,
    ) -> Result<Arc<Self>, PyError> {
        Ok(post!(Self {
            kind,
            value: value.into()
        }))
    }

    /// py: line 44
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if matches!(
            self.kind,
            ProjectExplainLogicalPathKind::ProjectRelative
                | ProjectExplainLogicalPathKind::PackageRelative
        ) {
            return require(
                _is_relative_logical_path(&self.value),
                "Project-relative and package-relative paths must be exact normalized logical paths.",
            );
        }
        require(
            _is_upstream_source_locator(&self.value),
            "Upstream source locators must be exact relocation-stable values.",
        )
    }
}

/// py: `_project_explain/model.py:66`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainLocation {
    pub path: Option<Arc<ProjectExplainLogicalPath>>,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub end_line: Option<i64>,
    pub end_column: Option<i64>,
}
impl ProjectExplainLocation {
    /// py: line 73
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let start = _coordinate_pair(self.line, self.column, "start")?;
        let end = _coordinate_pair(self.end_line, self.end_column, "end")?;
        if end.is_some() && start.is_none() {
            return Err(value_error(
                "Project Explain end coordinates require a start.",
            ));
        }
        if let (Some(start), Some(end)) = (start, end) {
            require(
                end >= start,
                "Project Explain end coordinates cannot precede the start.",
            )?;
        }
        Ok(())
    }
}

/// py: `_project_explain/model.py:87`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectExplainDiagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    pub location: Option<Arc<ProjectExplainLocation>>,
    pub suggestion: Option<String>,
}
impl ProjectExplainDiagnostic {
    /// py: line 94
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_non_empty_text(&self.code, "diagnostic code")?;
        _require_non_empty_text(&self.message, "diagnostic message")?;
        if let Some(suggestion) = &self.suggestion {
            _require_non_empty_text(suggestion, "diagnostic suggestion")?;
        }
        Ok(())
    }
}

/// py: `_project_explain/model.py:109`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectExplainEnvelope {
    pub format: ProjectExplainFormat,
    pub ok: bool,
    pub diagnostics: Vec<Arc<ProjectExplainDiagnostic>>,
    pub payload: Option<Arc<ProjectExplainPayload>>,
}
impl ProjectExplainEnvelope {
    /// py: line 115
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let has_error = self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error);
        if self.ok {
            require(
                self.payload.is_some(),
                "Successful Project Explain envelopes need a payload.",
            )?;
            return require(
                !has_error,
                "Successful Project Explain envelopes forbid error diagnostics.",
            );
        }
        require(
            self.payload.is_none(),
            "Failed Project Explain envelopes forbid a payload.",
        )?;
        require(
            has_error,
            "Failed Project Explain envelopes require an error diagnostic.",
        )
    }
}

/// py: `_project_explain/model.py:149` (the `str` type check is the Rust type)
pub fn _require_non_empty_text(value: &str, label: &str) -> Result<(), PyError> {
    require(
        !value.is_empty(),
        &format!("Project Explain {label} must be non-empty."),
    )
}

/// py: `_project_explain/model.py:156`: `unicodedata.category(c) == "Cc"` is `char::is_control`.
pub fn _has_control_character(value: &str) -> bool {
    value.chars().any(char::is_control)
}

/// py: `_project_explain/model.py:160`
pub fn _has_windows_drive_prefix(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(first), Some(':')) if first.is_ascii_alphabetic()
    )
}

/// py: `_project_explain/model.py:168`
pub fn _is_relative_logical_path(value: &str) -> bool {
    if value.is_empty() || _has_control_character(value) || value.contains('\\') {
        return false;
    }
    if value == "." {
        return true;
    }
    if value.starts_with('/') || value.ends_with('/') || _has_windows_drive_prefix(value) {
        return false;
    }
    value
        .split('/')
        .all(|part| !matches!(part, "" | "." | ".."))
}

/// py: `_project_explain/model.py:180`
pub fn _is_file_uri(value: &str) -> bool {
    let chars: Vec<char> = value.chars().take(5).collect();
    chars.len() >= 5
        && matches!(chars[0], 'f' | 'F')
        && matches!(chars[1], 'i' | 'I')
        && matches!(chars[2], 'l' | 'L')
        && matches!(chars[3], 'e' | 'E')
        && chars[4] == ':'
}

/// py: `_project_explain/model.py:191`
pub fn _is_upstream_source_locator(value: &str) -> bool {
    if value.is_empty() || _has_control_character(value) {
        return false;
    }
    if value.starts_with(['/', '\\', '~']) || _has_windows_drive_prefix(value) {
        return false;
    }
    !_is_file_uri(value)
}

/// py: `_project_explain/model.py:199` (the `int` type check is the Rust type)
pub fn _coordinate_pair(
    line: Option<i64>,
    column: Option<i64>,
    label: &str,
) -> Result<Option<(i64, i64)>, PyError> {
    match (line, column) {
        (None, None) => Ok(None),
        (Some(line), Some(column)) => {
            require(
                line > 0 && column > 0,
                &format!("Project Explain {label} coordinates must be positive."),
            )?;
            Ok(Some((line, column)))
        }
        _ => Err(value_error(format!(
            "Project Explain {label} coordinates must be paired."
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_paths() {
        for (value, relative, upstream) in [
            (".", true, true),
            ("a/b", true, true),
            ("a/./b", false, true),
            ("a//b", false, true),
            ("/a", false, false),
            ("a/", false, true),
            ("C:x", false, false),
            ("a\\b", false, true),
            ("a\u{85}", false, false),
            ("FiLe:x", true, false),
            ("~x", true, false),
            ("é:x", true, true),
            ("", false, false),
        ] {
            assert_eq!(_is_relative_logical_path(value), relative, "{value:?}");
            assert_eq!(_is_upstream_source_locator(value), upstream, "{value:?}");
        }
    }
}
