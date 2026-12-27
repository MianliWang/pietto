//! Mirror of `pietto.execution` (`src/pietto/execution/__init__.py`, 232 lines; Pietto 191f0eed).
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

pub mod _access;
pub mod _check;
pub mod _duckdb;
pub mod _errors;
pub mod _handle;
pub mod _identity;
#[cfg(unix)] // imports fcntl through the job store
pub mod _inspection;
#[cfg(unix)] // imports fcntl through the job store
pub mod _publication;
pub mod _query;
#[cfg(unix)] // imports fcntl through the job store
pub mod _r2;
#[cfg(unix)] // imports fcntl through the job store
mod _reason;
pub mod _reference_sink;
#[cfg(unix)] // imports fcntl through the job store
pub mod _relay;
#[cfg(unix)] // imports fcntl through the job store
pub mod _retirement;
#[cfg(unix)] // imports fcntl through the job store
pub mod _saved;
#[cfg(unix)] // imports fcntl through the job store
pub mod _saved_read;
pub mod _sqlite;
#[cfg(unix)] // imports fcntl through the job store
pub mod _verified_export;
#[cfg(unix)] // imports fcntl through the job store
pub mod _workspace;

/// py: `execution/__init__.py:107`
pub const _COMPILER_OWNERS: &[(&str, &str)] = &[
    ("CheckReport", "_check"),
    ("CheckResult", "_check"),
    ("CompiledChecks", "_check"),
    ("check", "_check"),
    ("compile_checks", "_check"),
    ("AttemptFailed", "_errors"),
    ("CompileRejected", "_errors"),
    ("ExecutionError", "_errors"),
    ("Failure", "_errors"),
    ("HandleMisuse", "_errors"),
    ("RequestRejected", "_errors"),
    ("Outcome", "_handle"),
    ("ResultBatch", "_handle"),
    ("ResultHandle", "_handle"),
    ("RowSecurity", "_handle"),
    ("UnclosedHandleWarning", "_handle"),
    ("execute", "_handle"),
    ("CompiledQuery", "_query"),
    ("QueryBundle", "_query"),
    ("compile_query", "_query"),
    ("export_bundle", "_query"),
    ("load_bundle", "_query"),
];

/// py: `execution/__init__.py:129`
pub const _SAVED_RESULT_OWNERS: &[(&str, &str)] = &[
    ("GenerationObservation", "_inspection"),
    ("JobObservation", "_inspection"),
    ("inspect_job", "_inspection"),
    ("PublicationReply", "_publication"),
    ("publish_saved_generation", "_publication"),
    ("R2SourceInput", "_r2"),
    ("recover", "_r2"),
    ("save_recoverable", "_r2"),
    ("ReferenceSinkDescriptor", "_reference_sink"),
    ("create_reference_sink", "_reference_sink"),
    ("RelayCloseHandle", "_relay"),
    ("RelayReply", "_relay"),
    ("relay_live", "_relay"),
    ("retire_generation", "_retirement"),
    ("SaveCloseHandle", "_saved"),
    ("SaveReply", "_saved"),
    ("save", "_saved"),
    ("SavedBatch", "_saved_read"),
    ("SavedRead", "_saved_read"),
    ("SavedReadEnd", "_saved_read"),
    ("new_consumer_identity", "_saved_read"),
    ("open_saved_read", "_saved_read"),
    ("release_saved_read", "_saved_read"),
    ("VerifiedExport", "_verified_export"),
    ("verified_export", "_verified_export"),
    ("OperationReply", "_workspace"),
    ("WorkspaceRef", "_workspace"),
    ("create_workspace", "_workspace"),
    ("new_operation", "_workspace"),
    ("open_workspace", "_workspace"),
    ("operation_result", "_workspace"),
];

/// py: `execution/__init__.py:164`: `Ok(owner)` names the submodule whose `name` the package
/// imports and caches in its globals; `Err` is the `AttributeError` text.
pub fn __getattr__(name: &pyvalue::PyStr) -> Result<&'static str, String> {
    let owner = name.as_str().and_then(|name| {
        _COMPILER_OWNERS
            .iter()
            .chain(_SAVED_RESULT_OWNERS)
            .find(|(key, _)| *key == name)
    });
    owner.map(|(_, owner)| *owner).ok_or_else(|| {
        format!(
            "module 'pietto.execution' has no attribute {}",
            pyvalue::repr::repr_str(name)
        )
    })
}

/// py: `execution/__init__.py:173`, over the names now in the package's `globals()`.
pub fn __dir__(globals: &[String]) -> Vec<String> {
    let names: std::collections::BTreeSet<&str> = globals
        .iter()
        .map(String::as_str)
        .chain(_COMPILER_OWNERS.iter().map(|(name, _)| *name))
        .chain(_SAVED_RESULT_OWNERS.iter().map(|(name, _)| *name))
        .collect();
    names.into_iter().map(str::to_owned).collect()
}
