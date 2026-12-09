//! Native only, no Python twin: the front half of package compilation (PC0 signature, PC2 body;
//! PC.02 (3) in docs/decisions.md).

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectConfigLoadResult, ProjectDiscoveryError, ProjectDiscoveryErrorKind,
};
use pietto_project_core::_project::module_package_compilation::ProjectPackageCompilation;
use pietto_project_core::_project::trusted_source::ProjectTrustedSourceSnapshot;

use crate::_project::discovery::PROJECT_CONFIG_FILENAME;
use crate::_project::package_loader::_error;

/// Locate, verify and plan the package tree of the schema-4 root `_config_result` loaded, then
/// mount it: the compilation and every module's verified snapshot, in K order. Any failure
/// stops the front half and returns every error (kinds and texts the loader's, paths rebased
/// onto the failing package's mount). `_frames` counts Python frames as in
/// [`crate::_project::config`].
///
/// # Errors
/// The front half's errors.
#[allow(clippy::type_complexity)] // the frozen signature (PC0)
pub fn load_package_compilation(
    _config_result: &ProjectConfigLoadResult,
    _frames: u32,
) -> Result<
    (
        Arc<ProjectPackageCompilation>,
        Vec<Arc<ProjectTrustedSourceSnapshot>>,
    ),
    Vec<Arc<ProjectDiscoveryError>>,
> {
    // shortcut: until PC2 fills this body, the schema-4 root is refused as
    // `select_project_sources` refuses it.
    Err(vec![_error(
        ProjectDiscoveryErrorKind::ConfigSchema,
        "check --project reads schema_version 1 or 2 projects and emit-sql --project \
         schema_version 2 ones; this schema_version 4 package-root project is read by explain \
         --project.",
        Some(PROJECT_CONFIG_FILENAME),
    )])
}
