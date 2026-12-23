//! Mirror of `pietto._project.trusted_source` (`src/pietto/_project/trusted_source.py`, 374 lines; Pietto 191f0eed).
//!
//! Private trusted project-source loading and snapshot facts, and the editor-buffer sources a
//! project check may read in their place.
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

/// py: `_project/trusted_source.py:30`
pub const _PROJECT_SOURCE_UTF8_BYTES: i64 = 1048576;

/// py: `_project/trusted_source.py:33`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectTrustedSourceFailure {
    /// `ROOT_CHANGED`
    RootChanged,
    /// `IDENTITY_UNAVAILABLE`
    IdentityUnavailable,
    /// `SYMBOLIC_LINK_CHANGED`
    SymbolicLinkChanged,
    /// `SOURCE_CHANGED`
    SourceChanged,
    /// `OPENED_IDENTITY_MISMATCH`
    OpenedIdentityMismatch,
    /// `NOT_REGULAR`
    NotRegular,
    /// `READ_MUTATION`
    ReadMutation,
}
impl ProjectTrustedSourceFailure {
    pub const ALL: &'static [Self] = &[
        Self::RootChanged,
        Self::IdentityUnavailable,
        Self::SymbolicLinkChanged,
        Self::SourceChanged,
        Self::OpenedIdentityMismatch,
        Self::NotRegular,
        Self::ReadMutation,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::RootChanged => "root_changed",
            Self::IdentityUnavailable => "identity_unavailable",
            Self::SymbolicLinkChanged => "symbolic_link_changed",
            Self::SourceChanged => "source_changed",
            Self::OpenedIdentityMismatch => "opened_identity_mismatch",
            Self::NotRegular => "not_regular",
            Self::ReadMutation => "read_mutation",
        }
    }
}
impl PartialOrd for ProjectTrustedSourceFailure {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectTrustedSourceFailure {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/trusted_source.py:45`: `ProjectTrustedSourceError(OSError)`; `str()` is the
/// reason's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectTrustedSourceError {
    pub reason: crate::_project::trusted_source::ProjectTrustedSourceFailure,
}
impl ProjectTrustedSourceError {
    /// py: line 48
    pub fn new(reason: crate::_project::trusted_source::ProjectTrustedSourceFailure) -> Self {
        Self { reason }
    }
}

/// What `_load_trusted_source` and its helpers raise, by Python class.
#[derive(Debug)]
pub enum TrustedSourceLoadError {
    /// `ProjectTrustedSourceError`.
    Trusted(ProjectTrustedSourceError),
    /// `UnicodeDecodeError` of a source that is not UTF-8.
    UnicodeDecode,
    /// Any other exception of `path_trust` or the operating system (an `OSError`, except
    /// `PathTrustError::NotRelative`, a `ValueError`).
    PathTrust(pietto_project_base::_project::path_trust::PathTrustError),
    /// `ValueError` on a byte limit other than [`_PROJECT_SOURCE_UTF8_BYTES`].
    Value(pyvalue::PyError),
}

impl From<ProjectTrustedSourceFailure> for TrustedSourceLoadError {
    fn from(reason: ProjectTrustedSourceFailure) -> Self {
        Self::Trusted(ProjectTrustedSourceError::new(reason))
    }
}

impl From<pietto_project_base::_project::path_trust::PathTrustError> for TrustedSourceLoadError {
    fn from(error: pietto_project_base::_project::path_trust::PathTrustError) -> Self {
        Self::PathTrust(error)
    }
}

fn value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// `hashlib.sha256(data).hexdigest()`.
fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// py: `_project/trusted_source.py:54`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectTrustedSourceSnapshot {
    pub selected_input:
        std::sync::Arc<crate::_project::selected_input_index::ProjectSelectedInputEntry>,
    pub byte_count: i64,
    pub sha256: String,
    pub source_text: String,
    /// The constants a `--set` gave a value, by name, each with the text of that value.
    pub constants: Vec<(String, String)>,
    pub opened_target_state:
        std::sync::Arc<pietto_project_base::_project::path_trust::ProjectFilesystemState>,
}
impl ProjectTrustedSourceSnapshot {
    /// py: line 63 (the `TypeError`s are Rust types)
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.byte_count < 0 {
            return Err(value_error(
                "Trusted source byte count must be non-negative.",
            ));
        }
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(value_error(
                "Trusted source SHA-256 must be lowercase hexadecimal.",
            ));
        }
        if self.opened_target_state != self.selected_input.final_target_state {
            return Err(value_error(
                "Trusted source opened state must match selection.",
            ));
        }
        let source_bytes = self.source_text.as_bytes();
        if usize::try_from(self.byte_count) != Ok(source_bytes.len()) {
            return Err(value_error(
                "Trusted source byte count must match source text.",
            ));
        }
        if self.sha256 != sha256_hex(source_bytes) {
            return Err(value_error(
                "Trusted source SHA-256 must match source text.",
            ));
        }
        Ok(())
    }
    /// py: line 87
    pub fn identity(
        &self,
    ) -> std::sync::Arc<crate::_project::module_carrier::ProjectModuleIdentity> {
        self.selected_input.identity.clone()
    }
    /// py: line 93
    pub fn path(&self) -> pyvalue::PyStr {
        self.selected_input.identity.path.clone()
    }
    /// py: line 99
    pub fn position(&self) -> i64 {
        self.selected_input.position
    }
}

/// py: `_project/trusted_source.py:106`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectOverlaySource {
    pub selected_input:
        std::sync::Arc<crate::_project::selected_input_index::ProjectSelectedInputEntry>,
    pub source_text: String,
}
impl ProjectOverlaySource {
    /// py: line 114: only `TypeError`s, which are Rust types.
    pub fn __post_init__(&self) {}
    /// py: line 121
    pub fn byte_count(&self) -> i64 {
        i64::try_from(self.source_text.len()).expect("a source text is under 2**63 bytes")
    }
    /// py: line 125
    pub fn sha256(&self) -> String {
        sha256_hex(self.source_text.as_bytes())
    }
    /// py: line 129
    pub fn identity(
        &self,
    ) -> std::sync::Arc<crate::_project::module_carrier::ProjectModuleIdentity> {
        self.selected_input.identity.clone()
    }
    /// py: line 133
    pub fn path(&self) -> pyvalue::PyStr {
        self.selected_input.identity.path.clone()
    }
    /// py: line 137
    pub fn position(&self) -> i64 {
        self.selected_input.position
    }
}

/// py: `_project/trusted_source.py:141`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectSource {
    ProjectTrustedSourceSnapshot(
        std::sync::Arc<crate::_project::trusted_source::ProjectTrustedSourceSnapshot>,
    ),
    ProjectOverlaySource(std::sync::Arc<crate::_project::trusted_source::ProjectOverlaySource>),
}

// py: `_project/trusted_source.py:142`: `PROJECT_SOURCE_TYPES` is the `ProjectSource` enum.

/// py: `_project/trusted_source.py:145`
///
/// # Errors
/// Python's `TypeError` when any source is an editor overlay.
pub fn require_trusted_sources(
    sources: &[crate::_project::trusted_source::ProjectSource],
) -> Result<
    Vec<std::sync::Arc<crate::_project::trusted_source::ProjectTrustedSourceSnapshot>>,
    pyvalue::PyError,
> {
    sources
        .iter()
        .map(|source| match source {
            ProjectSource::ProjectTrustedSourceSnapshot(snapshot) => Ok(snapshot.clone()),
            ProjectSource::ProjectOverlaySource(_) => Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::TypeError,
                message: "Project sources must be trusted reads, not editor buffers.".to_owned(),
            }),
        })
        .collect()
}

/// py: `_project/trusted_source.py:159`
///
/// # Errors
/// What Python raises: see [`TrustedSourceLoadError`].
pub fn _load_trusted_source(
    pinned_root: &pietto_project_base::_project::path_trust::ProjectPinnedRoot,
    selected_input: &std::sync::Arc<
        crate::_project::selected_input_index::ProjectSelectedInputEntry,
    >,
    byte_limit: i64,
) -> Result<crate::py::ProjectTrustedSourceSnapshotOrDiagnostic, TrustedSourceLoadError> {
    use ProjectTrustedSourceFailure as F;
    use pietto_project_base::_project::path_trust::{_fstat_state, _open_pinned_file};
    use pietto_project_base::_project::path_trust::{PathTrustError, S_IFREG};
    use std::io::Read;

    if byte_limit != _PROJECT_SOURCE_UTF8_BYTES {
        return Err(TrustedSourceLoadError::Value(value_error(
            "Trusted source byte limit must be exactly 1048576.",
        )));
    }
    _verify_selected_input(pinned_root, selected_input, false)?;
    let read = || -> Result<_, TrustedSourceLoadError> {
        let mut source_file = _open_pinned_file(pinned_root, &selected_input.canonical_path)?;
        let opened_state = _fstat_state(&source_file)?;
        let fail = |reason: F| -> Result<(), TrustedSourceLoadError> {
            _verify_trusted_root(pinned_root)?;
            Err(reason.into())
        };
        if opened_state.file_type != S_IFREG {
            fail(F::NotRegular)?;
        }
        if opened_state.physical_identity != selected_input.final_target_state.physical_identity {
            fail(F::OpenedIdentityMismatch)?;
        }
        if opened_state != *selected_input.final_target_state {
            fail(F::SourceChanged)?;
        }
        let mut source_bytes = Vec::new();
        (&mut source_file)
            .take(u64::try_from(byte_limit).expect("a positive limit") + 1)
            .read_to_end(&mut source_bytes)
            .map_err(PathTrustError::Os)?;
        let final_opened_state = _fstat_state(&source_file)?;
        Ok((opened_state, source_bytes, final_opened_state))
    };
    let (opened_state, source_bytes, final_opened_state) = read().map_err(|error| match error {
        TrustedSourceLoadError::PathTrust(PathTrustError::OpenedFileChanged {
            identity_changed,
        }) => if identity_changed {
            F::OpenedIdentityMismatch
        } else {
            F::SourceChanged
        }
        .into(),
        TrustedSourceLoadError::PathTrust(PathTrustError::RootChanged) => F::RootChanged.into(),
        TrustedSourceLoadError::PathTrust(PathTrustError::IdentityUnavailable) => {
            F::IdentityUnavailable.into()
        }
        other => other,
    })?;

    if final_opened_state != opened_state {
        _verify_trusted_root(pinned_root)?;
        return Err(F::ReadMutation.into());
    }
    _verify_selected_input(pinned_root, selected_input, true)?;

    if source_bytes.len() > usize::try_from(byte_limit).expect("a positive limit") {
        return Ok(
            crate::py::ProjectTrustedSourceSnapshotOrDiagnostic::Diagnostic(std::sync::Arc::new(
                pietto_diag::errors::Diagnostic::new(
                    "PIE-P1006",
                    pietto_diag::errors::Severity::Error,
                    format!(
                        "Source exceeds the maximum supported size of {byte_limit} UTF-8 bytes."
                    ),
                    std::sync::Arc::new(pietto_diag::errors::SourceLocation::new(
                        Some(selected_input.identity.path.clone()),
                        1,
                        1,
                        None,
                        None,
                    )),
                    None,
                ),
            )),
        );
    }

    let sha256 = sha256_hex(&source_bytes);
    let byte_count = i64::try_from(source_bytes.len()).expect("at most the byte limit");
    let source_text =
        String::from_utf8(source_bytes).map_err(|_| TrustedSourceLoadError::UnicodeDecode)?;
    Ok(
        crate::py::ProjectTrustedSourceSnapshotOrDiagnostic::ProjectTrustedSourceSnapshot(
            std::sync::Arc::new(ProjectTrustedSourceSnapshot {
                selected_input: selected_input.clone(),
                byte_count,
                sha256,
                source_text,
                constants: Vec::new(),
                opened_target_state: std::sync::Arc::new(opened_state),
            }),
        ),
    )
}

/// py: `_project/trusted_source.py:248`
///
/// # Errors
/// What Python raises: see [`TrustedSourceLoadError`].
pub fn _verify_selected_input(
    pinned_root: &pietto_project_base::_project::path_trust::ProjectPinnedRoot,
    selected_input: &std::sync::Arc<
        crate::_project::selected_input_index::ProjectSelectedInputEntry,
    >,
    after_read: bool,
) -> Result<(), TrustedSourceLoadError> {
    use ProjectTrustedSourceFailure as F;
    use pietto_project_base::_project::path_trust::_lstat_state;
    use pietto_project_base::_project::path_trust::{
        _stat_state, PathTrustError, S_IFLNK, S_IFREG,
    };

    _verify_trusted_root(pinned_root)?;
    let changed = if after_read {
        F::ReadMutation
    } else {
        F::SourceChanged
    };
    // `except ProjectIdentityUnavailableError` then `except OSError`: verify the root, then
    // raise `reason`; any other exception propagates.
    let adapt = |error: PathTrustError, reason: F| -> TrustedSourceLoadError {
        match error {
            PathTrustError::IdentityUnavailable => F::IdentityUnavailable.into(),
            error if error.is_os_error() => match _verify_trusted_root(pinned_root) {
                Err(root) => root,
                Ok(()) => reason.into(),
            },
            error => error.into(),
        }
    };
    let fail = |reason: F| -> TrustedSourceLoadError {
        match _verify_trusted_root(pinned_root) {
            Err(root) => root,
            Ok(()) => reason.into(),
        }
    };

    let logical_path = pinned_root.canonical_path.join(
        pyvalue::os::fsencode(&selected_input.identity.path).expect("a listed name re-encodes"),
    );
    let selected_was_symlink = selected_input.final_leaf_is_symlink;
    let logical_state = _lstat_state(&logical_path).map_err(|error| {
        adapt(
            error,
            if after_read {
                F::ReadMutation
            } else if selected_was_symlink {
                F::SymbolicLinkChanged
            } else {
                F::SourceChanged
            },
        )
    })?;

    let current_is_symlink = logical_state.file_type == S_IFLNK;
    let symlink_target = if current_is_symlink {
        // `os.fsdecode`, as source_selection builds it.
        let target = std::fs::read_link(&logical_path).map_err(|error| {
            adapt(
                PathTrustError::Os(error),
                if after_read {
                    F::ReadMutation
                } else {
                    F::SymbolicLinkChanged
                },
            )
        })?;
        Some(pyvalue::os::fsdecode(target.as_os_str()))
    } else {
        None
    };

    let symlink_changed = selected_was_symlink
        && (!current_is_symlink
            || logical_state != *selected_input.logical_leaf_state
            || symlink_target != selected_input.symlink_target);
    let leaf_changed = !selected_was_symlink && logical_state != *selected_input.logical_leaf_state;
    if after_read && (symlink_changed || leaf_changed) {
        return Err(fail(F::ReadMutation));
    }
    if symlink_changed {
        return Err(fail(F::SymbolicLinkChanged));
    }
    if leaf_changed {
        return Err(fail(F::SourceChanged));
    }

    let final_state = _stat_state(&logical_path).map_err(|error| adapt(error, changed))?;
    if final_state != *selected_input.final_target_state {
        return Err(fail(changed));
    }

    let canonical_leaf_state =
        _lstat_state(&selected_input.canonical_path).map_err(|error| adapt(error, changed))?;
    if canonical_leaf_state.file_type != S_IFREG
        || canonical_leaf_state != *selected_input.final_target_state
    {
        return Err(fail(changed));
    }
    _verify_trusted_root(pinned_root)
}

/// py: `_project/trusted_source.py:362`
///
/// # Errors
/// `ROOT_CHANGED` or `IDENTITY_UNAVAILABLE`; any other `path_trust` error as it is.
pub fn _verify_trusted_root(
    pinned_root: &pietto_project_base::_project::path_trust::ProjectPinnedRoot,
) -> Result<(), TrustedSourceLoadError> {
    use pietto_project_base::_project::path_trust::{_verify_pinned_root, PathTrustError};
    _verify_pinned_root(pinned_root).map_err(|error| match error {
        PathTrustError::RootChanged => ProjectTrustedSourceFailure::RootChanged.into(),
        PathTrustError::IdentityUnavailable => {
            ProjectTrustedSourceFailure::IdentityUnavailable.into()
        }
        error => error.into(),
    })
}
