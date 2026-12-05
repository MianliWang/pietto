//! Mirror of `pietto._project.module_carrier` (`src/pietto/_project/module_carrier.py`, 146 lines; Pietto 191f0eed).
#![allow(clippy::wrong_self_convention)] // Python names kept (RS-6)

use std::sync::Arc;

use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::{ProjectInput, ProjectParsedInput};

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/module_carrier.py:16`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectCompilationMode {
    /// `LEGACY_FLAT`
    LegacyFlat,
    /// `EXPLICIT_MODULES`
    ExplicitModules,
    /// `PACKAGE_ROOT`
    PackageRoot,
}
impl ProjectCompilationMode {
    pub const ALL: &'static [Self] = &[Self::LegacyFlat, Self::ExplicitModules, Self::PackageRoot];
    pub fn value(self) -> &'static str {
        match self {
            Self::LegacyFlat => "legacy_flat",
            Self::ExplicitModules => "explicit_modules",
            Self::PackageRoot => "package_root",
        }
    }
}
impl PartialOrd for ProjectCompilationMode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectCompilationMode {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/module_carrier.py:25`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectModuleIdentity {
    pub path: String,
}
impl ProjectModuleIdentity {
    /// `ProjectModuleIdentity(path=...)`, validated.
    pub fn new(path: &str) -> Result<Self, PyError> {
        let identity = Self {
            path: path.to_owned(),
        };
        identity.__post_init__()?;
        Ok(identity)
    }
    /// py: line 30
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !_is_normalized_project_relative_path(&self.path) || !self.path.ends_with(".pietto") {
            return Err(value_error(
                "Project module identity path must be a normalized project-relative .pietto path.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/module_carrier.py:45`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectLogicalModule {
    pub compilation_mode: ProjectCompilationMode,
    pub path: String,
    pub position: i64,
    pub project_input: Arc<ProjectInput>,
    pub parsed_input: Option<Arc<ProjectParsedInput>>,
}
impl ProjectLogicalModule {
    /// py: line 54 (the `TypeError`s are Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.compilation_mode == ProjectCompilationMode::PackageRoot {
            return Err(value_error(
                "Project logical modules forbid package-root mode.",
            ));
        }
        if !_is_normalized_project_relative_path(&self.path) {
            return Err(value_error(
                "Project logical module path must be normalized and project-relative.",
            ));
        }
        if self.position < 0 {
            return Err(value_error(
                "Project logical module position must be a non-negative integer.",
            ));
        }
        if self.project_input.path != self.path {
            return Err(value_error(
                "Project logical module path must match its project input.",
            ));
        }
        if let Some(parsed) = &self.parsed_input
            && parsed.path != self.path
        {
            return Err(value_error(
                "Project logical module path must match its parsed input.",
            ));
        }
        Ok(())
    }
    /// py: line 90
    pub fn identity(&self) -> Result<ProjectModuleIdentity, PyError> {
        ProjectModuleIdentity::new(&self.path)
    }
}

/// py: `_project/module_carrier.py:96`
pub fn _build_project_logical_modules(
    compilation_mode: ProjectCompilationMode,
    inputs: &[Arc<ProjectInput>],
    parsed_inputs: &[Arc<ProjectParsedInput>],
) -> Result<Vec<Arc<ProjectLogicalModule>>, PyError> {
    if compilation_mode == ProjectCompilationMode::PackageRoot {
        return Err(value_error(
            "Project logical modules forbid package-root mode.",
        ));
    }
    let mut input_paths = std::collections::HashSet::new();
    if !inputs
        .iter()
        .all(|input| input_paths.insert(input.path.as_str()))
    {
        return Err(value_error(
            "Project logical module input paths must be unique.",
        ));
    }
    let mut parsed_by_path = std::collections::HashMap::new();
    for parsed in parsed_inputs {
        if parsed_by_path
            .insert(parsed.path.as_str(), parsed)
            .is_some()
        {
            return Err(value_error(
                "Project logical module parsed paths must be unique.",
            ));
        }
    }
    if parsed_by_path
        .keys()
        .any(|path| !input_paths.contains(path))
    {
        return Err(value_error(
            "Project logical modules reject unmatched parsed inputs.",
        ));
    }
    inputs
        .iter()
        .enumerate()
        .map(|(position, input)| {
            let module = ProjectLogicalModule {
                compilation_mode,
                path: input.path.clone(),
                position: position as i64,
                project_input: input.clone(),
                parsed_input: parsed_by_path
                    .get(input.path.as_str())
                    .map(|p| (*p).clone()),
            };
            module.__post_init__()?;
            Ok(Arc::new(module))
        })
        .collect()
}

/// py: `_project/module_carrier.py:133`
pub fn _is_normalized_project_relative_path(value: &str) -> bool {
    if value.is_empty() || value.contains('\0') || value.contains('\\') {
        return false;
    }
    // `Path(value).is_absolute()`: POSIX needs a leading `/`, which the next test
    // covers; Windows also takes any `X:` drive plus a root.
    let bytes = value.as_bytes();
    let windows_absolute =
        cfg!(windows) && value.chars().nth(1) == Some(':') && value.chars().nth(2) == Some('/');
    if windows_absolute || value.starts_with('/') {
        return false;
    }
    if _is_windows_drive_path(value) || value.starts_with("//") {
        return false;
    }
    if bytes.last() == Some(&b'/') {
        return false;
    }
    value
        .split('/')
        .all(|part| !matches!(part, "" | "." | ".."))
}

/// py: `_project/module_carrier.py:145`
pub fn _is_windows_drive_path(value: &str) -> bool {
    let mut chars = value.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(':')) => pyvalue::unicode::is_alpha(first as u32),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_paths() {
        for ok in ["a.pietto", "a/b.pietto", "x", "é/ü"] {
            assert!(_is_normalized_project_relative_path(ok), "{ok}");
        }
        for bad in [
            "", "/a", "a/", "a//b", "./a", "a/../b", "C:a", "é:x", "a\\b", "a\0b", "//x",
        ] {
            assert!(!_is_normalized_project_relative_path(bad), "{bad}");
        }
        assert!(_is_normalized_project_relative_path("1:x"));
        assert!(ProjectModuleIdentity::new("a/b.txt").is_err());
    }
}
