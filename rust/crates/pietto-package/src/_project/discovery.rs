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
use pyvalue::PyStr;

/// py: `_project/discovery.py:17`
pub const PROJECT_CONFIG_FILENAME: &str = "pietto.toml";

/// py: `_project/discovery.py:19`
pub const _PROJECT_ROOT_PATH: &str = ".";

/// py: `_project/discovery.py:20`
pub const _SELECTED_STATUS: &str = "selected";

fn error(
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<PyStr>,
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
            Some(PyStr::from(PROJECT_CONFIG_FILENAME)),
        ));
    }

    let mut inputs: Vec<Arc<ProjectInput>> = Vec::new();
    let mut identities: HashMap<(u64, u128), PyStr> = HashMap::new();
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
        // R4: the normalized path is config text or names that came from `fsdecode`.
        let candidate =
            pyvalue::os::fsencode(&normalized_path).expect("a name from fsdecode re-encodes");
        let Ok(resolved_candidate) = realpath_strict(&resolved_root.join(candidate)) else {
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
            path: PyStr::from(_PROJECT_ROOT_PATH),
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

/// py: `_project/discovery.py:149`; the separators are ASCII, so they are read on the
/// surrogatepass bytes, and the drive test on code points.
#[must_use]
pub fn _normalize_project_relative_path(raw_path: &StrOrPath) -> Option<PyStr> {
    let value = _path_text(raw_path);
    let bytes = value.as_surrogatepass_bytes();
    if bytes.is_empty() || bytes.contains(&0) || bytes.contains(&b'\\') {
        return None;
    }
    if bytes.starts_with(b"/") || _is_windows_drive_path(&value) || bytes.ends_with(b"/") {
        return None;
    }
    if bytes
        .split(|&b| b == b'/')
        .any(|part| matches!(part, b"" | b"." | b".."))
    {
        return None;
    }
    Some(value)
}

/// py: `_project/discovery.py:169`
#[must_use]
pub fn _safe_error_path(raw_path: &StrOrPath) -> Option<PyStr> {
    let value = _path_text(raw_path);
    let bytes = value.as_surrogatepass_bytes();
    if bytes.is_empty()
        || bytes.contains(&b'\\')
        || bytes.starts_with(b"/")
        || _is_windows_drive_path(&value)
    {
        return None;
    }
    Some(value)
}

/// py: `_project/discovery.py:180`: a Path's text with `/`, the project path separator; each
/// part is `os.fsdecode`d, as Python keeps a name that is not UTF-8 with surrogate escapes.
#[must_use]
pub fn _path_text(raw_path: &StrOrPath) -> PyStr {
    match raw_path {
        StrOrPath::Str(s) => PyStr::from(s.as_str()),
        // `PurePosixPath(p).as_posix()`: `.` parts and repeated or trailing separators dropped.
        StrOrPath::Path(p) => {
            let mut text = PyStr::new();
            for component in p.components() {
                match component {
                    Component::RootDir => text.push_str("/"),
                    Component::CurDir => {}
                    other => {
                        if !text.is_empty() && !text.as_surrogatepass_bytes().ends_with(b"/") {
                            text.push_str("/");
                        }
                        text.push_pystr(&pyvalue::os::fsdecode(other.as_os_str()));
                    }
                }
            }
            if text.is_empty() {
                PyStr::from(".")
            } else {
                text
            }
        }
    }
}

/// py: `_project/discovery.py:186`: `len(value) >= 2 and value[0].isalpha() and value[1] == ":"`,
/// on code points.
#[must_use]
pub fn _is_windows_drive_path(value: &PyStr) -> bool {
    let mut points = value.code_points();
    matches!((points.next(), points.next()), (Some(first), Some(0x3A)) if pyvalue::unicode::is_alpha(first))
}
