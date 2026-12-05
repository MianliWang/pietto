//! Mirror of `pietto._project.discovery` (`src/pietto/_project/discovery.py`, 187 lines; Pietto 191f0eed).
//!
//! Private project discovery for future project-mode work.

use std::collections::HashMap;
use std::path::{Component, Path};
use std::sync::Arc;

use pietto_project_base::_project::path_trust::{_stat_state, S_IFDIR, S_IFREG, realpath_strict};
use pietto_project_core::_project::model::{
    ProjectConfigPath, ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectDiscoveryResult,
    ProjectInput, ProjectRoot,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;

use crate::py::StrOrPath;

/// py: `_project/discovery.py:17`
pub const PROJECT_CONFIG_FILENAME: &str = "pietto.toml";

/// py: `_project/discovery.py:19`
pub const _PROJECT_ROOT_PATH: &str = ".";

/// py: `_project/discovery.py:20`
pub const _SELECTED_STATUS: &str = "selected";

fn error(
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<String>,
) -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind,
        message: message.to_owned(),
        path,
    })
}

fn result(
    root: Option<ProjectRoot>,
    config_path: Option<ProjectConfigPath>,
    inputs: Vec<Arc<ProjectInput>>,
    errors: Vec<Arc<ProjectDiscoveryError>>,
) -> ProjectDiscoveryResult {
    ProjectDiscoveryResult {
        root: root.map(Arc::new),
        config_path: config_path.map(Arc::new),
        inputs,
        errors,
        compilation_mode: ProjectCompilationMode::LegacyFlat,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
    }
}

/// `Path.is_dir()` / `Path.is_file()`: a followed stat of that type; any error is `False`.
fn has_type(path: &Path, file_type: i64) -> bool {
    _stat_state(path).is_ok_and(|state| state.file_type == file_type)
}

/// py: `_project/discovery.py:23`: discover explicitly selected project inputs without reading
/// source text.
#[must_use]
pub fn discover_project_inputs(
    root: &StrOrPath,
    source_paths: &[StrOrPath],
) -> ProjectDiscoveryResult {
    let root_path = match root {
        StrOrPath::Str(s) if s.is_empty() => Path::new("."),
        StrOrPath::Str(s) => Path::new(s),
        StrOrPath::Path(p) => p.as_path(),
    };
    let Ok(resolved_root) =
        realpath_strict(&root_path.components().collect::<std::path::PathBuf>())
    else {
        return _root_error("Project root does not exist or is not accessible.");
    };
    if !has_type(&resolved_root, S_IFDIR) {
        return _root_error("Project root must be an existing directory.");
    }

    let mut errors = Vec::new();
    if !has_type(&resolved_root.join(PROJECT_CONFIG_FILENAME), S_IFREG) {
        errors.push(error(
            ProjectDiscoveryErrorKind::ConfigRead,
            "Project configuration file is required.",
            Some(PROJECT_CONFIG_FILENAME.to_owned()),
        ));
    }

    let mut inputs: Vec<Arc<ProjectInput>> = Vec::new();
    let mut identities: HashMap<(u64, u64), String> = HashMap::new();
    for raw_path in source_paths {
        let Some(normalized_path) = _normalize_project_relative_path(raw_path) else {
            errors.push(error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Project source path must be a normalized relative path.",
                _safe_error_path(raw_path),
            ));
            continue;
        };
        let source_error = |kind, message| error(kind, message, Some(normalized_path.clone()));
        let Ok(resolved_candidate) = realpath_strict(&resolved_root.join(&normalized_path)) else {
            errors.push(source_error(
                ProjectDiscoveryErrorKind::SourceRead,
                "Project source file does not exist or is not accessible.",
            ));
            continue;
        };
        if resolved_candidate.strip_prefix(&resolved_root).is_err() {
            errors.push(source_error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Project source path escapes the project root.",
            ));
            continue;
        }
        if !has_type(&resolved_candidate, S_IFREG) {
            errors.push(source_error(
                ProjectDiscoveryErrorKind::SourceRead,
                "Project source path must be a regular file.",
            ));
            continue;
        }
        let Ok(state) = _stat_state(&resolved_candidate) else {
            errors.push(source_error(
                ProjectDiscoveryErrorKind::SourceRead,
                "Project source file does not exist or is not accessible.",
            ));
            continue;
        };
        let identity = (
            state.physical_identity.device,
            state.physical_identity.inode,
        );
        if identities.contains_key(&identity) {
            errors.push(source_error(
                ProjectDiscoveryErrorKind::ProjectPath,
                "Project source path duplicates an already selected file.",
            ));
            continue;
        }
        identities.insert(identity, normalized_path.clone());
        inputs.push(Arc::new(ProjectInput {
            path: normalized_path,
            status: _SELECTED_STATUS.to_owned(),
        }));
    }
    inputs.sort_by(|a, b| a.path.cmp(&b.path));
    result(
        Some(ProjectRoot {
            path: _PROJECT_ROOT_PATH.to_owned(),
        }),
        Some(ProjectConfigPath {
            path: PROJECT_CONFIG_FILENAME.to_owned(),
        }),
        inputs,
        errors,
    )
}

/// py: `_project/discovery.py:134`
#[must_use]
pub fn _root_error(message: &str) -> ProjectDiscoveryResult {
    result(
        None,
        None,
        Vec::new(),
        vec![error(ProjectDiscoveryErrorKind::ProjectRoot, message, None)],
    )
}

/// py: `_project/discovery.py:149`
#[must_use]
pub fn _normalize_project_relative_path(raw_path: &StrOrPath) -> Option<String> {
    let value = _path_text(raw_path);
    if value.is_empty() || value.contains('\0') || value.contains('\\') {
        return None;
    }
    if value.starts_with('/') || _is_windows_drive_path(&value) || value.ends_with('/') {
        return None;
    }
    let parts: Vec<&str> = value.split('/').collect();
    if parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        return None;
    }
    Some(parts.join("/"))
}

/// py: `_project/discovery.py:169`
#[must_use]
pub fn _safe_error_path(raw_path: &StrOrPath) -> Option<String> {
    let value = _path_text(raw_path);
    if value.is_empty()
        || value.contains('\\')
        || value.starts_with('/')
        || _is_windows_drive_path(&value)
    {
        return None;
    }
    Some(value)
}

/// py: `_project/discovery.py:180`: a Path's text with `/`, the project path separator.
// shortcut: a non-UTF-8 path is read lossily (Python keeps surrogate escapes); upgrade with the
// CLI's argv decoding.
#[must_use]
pub fn _path_text(raw_path: &StrOrPath) -> String {
    match raw_path {
        StrOrPath::Str(s) => s.clone(),
        // `PurePosixPath(p).as_posix()`: `.` parts and repeated or trailing separators dropped.
        StrOrPath::Path(p) => {
            let mut text = String::new();
            for component in p.components() {
                match component {
                    Component::RootDir => text.push('/'),
                    Component::CurDir => {}
                    other => {
                        if !text.is_empty() && !text.ends_with('/') {
                            text.push('/');
                        }
                        text.push_str(&other.as_os_str().to_string_lossy());
                    }
                }
            }
            if text.is_empty() {
                ".".to_owned()
            } else {
                text
            }
        }
    }
}

/// py: `_project/discovery.py:186`: `len(value) >= 2 and value[0].isalpha() and value[1] == ":"`.
#[must_use]
pub fn _is_windows_drive_path(value: &str) -> bool {
    let mut chars = value.chars();
    matches!((chars.next(), chars.next()), (Some(first), Some(':')) if pyvalue::unicode::is_alpha(u32::from(first)))
}
