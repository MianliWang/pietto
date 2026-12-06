//! The anonymous unions of this crate's Python signatures.

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectOverlaySourceOrDiagnostic {
    ProjectOverlaySource(
        std::sync::Arc<pietto_project_core::_project::trusted_source::ProjectOverlaySource>,
    ),
    Diagnostic(std::sync::Arc<pietto_diag::errors::Diagnostic>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectParseCheckResultOrProjectSemanticResult {
    ProjectParseCheckResult(
        std::sync::Arc<pietto_project_core::_project::model::ProjectParseCheckResult>,
    ),
    ProjectSemanticResult(
        std::sync::Arc<pietto_project_core::_project::model::ProjectSemanticResult>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrPath {
    Str(String),
    Path(std::path::PathBuf),
}
