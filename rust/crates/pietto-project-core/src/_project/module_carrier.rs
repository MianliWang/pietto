//! Mirror of `pietto._project.module_carrier` (`src/pietto/_project/module_carrier.py`, 146 lines; Pietto 191f0eed).
#![allow(clippy::wrong_self_convention)] // Python names kept (RS-6)

use std::sync::Arc;

use pyvalue::{PyError, PyErrorKind, PyStr};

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
    pub path: PyStr,
}
impl ProjectModuleIdentity {
    /// `ProjectModuleIdentity(path=...)`, validated.
    pub fn new(path: &PyStr) -> Result<Self, PyError> {
        let identity = Self { path: path.clone() };
        identity.__post_init__()?;
        Ok(identity)
    }
    /// py: line 30
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !_is_normalized_project_relative_path(&self.path)
            || !self.path.as_surrogatepass_bytes().ends_with(b".pietto")
        {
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
    pub path: pyvalue::PyStr,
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
    if !inputs.iter().all(|input| input_paths.insert(&input.path)) {
        return Err(value_error(
            "Project logical module input paths must be unique.",
        ));
    }
    let mut parsed_by_path = std::collections::HashMap::new();
    for parsed in parsed_inputs {
        if parsed_by_path.insert(&parsed.path, parsed).is_some() {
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
                parsed_input: parsed_by_path.get(&input.path).map(|p| (*p).clone()),
            };
            module.__post_init__()?;
            Ok(Arc::new(module))
        })
        .collect()
}

/// py: `_project/module_carrier.py:133`; the separators are ASCII, so they are read on the
/// surrogatepass bytes, and the drive test on code points.
pub fn _is_normalized_project_relative_path(value: &PyStr) -> bool {
    let bytes = value.as_surrogatepass_bytes();
    if bytes.is_empty() || bytes.contains(&0) || bytes.contains(&b'\\') {
        return false;
    }
    // `Path(value).is_absolute()`: POSIX needs a leading `/`, which the next test
    // covers; Windows also takes any `X:` drive plus a root.
    let mut after = value.code_points().skip(1);
    let windows_absolute = cfg!(windows)
        && after.next() == Some(u32::from(':'))
        && after.next() == Some(u32::from('/'));
    if windows_absolute || bytes.starts_with(b"/") {
        return false;
    }
    if _is_windows_drive_path(value) || bytes.starts_with(b"//") {
        return false;
    }
    if bytes.last() == Some(&b'/') {
        return false;
    }
    bytes
        .split(|&b| b == b'/')
        .all(|part| !matches!(part, b"" | b"." | b".."))
}

/// py: `_project/module_carrier.py:145`: `value[0].isalpha() and value[1] == ":"`, on code points.
pub fn _is_windows_drive_path(value: &PyStr) -> bool {
    let mut points = value.code_points();
    match (points.next(), points.next()) {
        (Some(first), Some(0x3A)) => pyvalue::unicode::is_alpha(first),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_paths() {
        let path = |text: &str| PyStr::from(text);
        for ok in ["a.pietto", "a/b.pietto", "x", "é/ü"] {
            assert!(_is_normalized_project_relative_path(&path(ok)), "{ok}");
        }
        for bad in [
            "", "/a", "a/", "a//b", "./a", "a/../b", "C:a", "é:x", "a\\b", "a\0b", "//x",
        ] {
            assert!(!_is_normalized_project_relative_path(&path(bad)), "{bad}");
        }
        assert!(_is_normalized_project_relative_path(&path("1:x")));
        assert!(ProjectModuleIdentity::new(&path("a/b.txt")).is_err());
        let surrogate = PyStr::from_code_points([0x41, 0xDCFF, 0x2E, 0x70]).unwrap();
        assert!(_is_normalized_project_relative_path(&surrogate));
    }

    /// F6: the drive test reads code points (`é:` is a drive, as `str.isalpha` says).
    #[test]
    fn drive_test_reads_code_points() {
        let drive = PyStr::from_code_points([0xDCFF, 0x3A, 0x2F, 0x61]).unwrap();
        assert!(!_is_windows_drive_path(&drive));
        assert!(_is_windows_drive_path(&PyStr::from("é:/a.pietto")));
        assert!(!_is_windows_drive_path(&PyStr::from("1:/a")));
        assert!(_is_windows_drive_path(&PyStr::from("a:/x")));
        assert!(!_is_normalized_project_relative_path(&PyStr::from(
            "é:/a.pietto"
        )));
    }
}
