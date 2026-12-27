//! Mirror of `pietto._project.config` (`src/pietto/_project/config.py`, 1445 lines; Pietto 191f0eed).
//!
//! Private project configuration loading and schema validation.
//!
//! Python's `RecursionError` is counted, not hit: every function that can reach a TOML parse or
//! `_toml_values_equivalent` takes `frames`, the Python frames it may push with its own included
//! (`pietto_toml::RECURSION_LIMIT` minus its caller's stack depth), and passes `frames - 1` to
//! its callees, so the port fails where CPython 3.13.13 raises. Frames that path handling pushes
//! before the parse are not counted: they matter only below about 100 frames.
#![allow(non_snake_case)] // Python's module constants that became functions keep their names

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use pietto_project_base::_project::path_trust::{_fstat_state, _lstat_state, _open_pinned_file};
use pietto_project_base::_project::path_trust::{
    _pin_project_root, _verify_pinned_root, PathTrustError, ProjectPinnedRoot, S_IFLNK, S_IFREG,
};
use pietto_project_core::_project::model::{
    _is_valid_project_root_package_path, ProjectCapabilityEnvironmentConfig,
    ProjectCapabilityProfileDeclaration, ProjectCapabilityProfileFactDeclaration,
    ProjectCapabilityTargetSelection, ProjectConfig, ProjectConfigLoadResult, ProjectConfigPath,
    ProjectContractFiles, ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectRoot,
    ProjectRootPackageActivation, ProjectSourceConfig,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDomain, CapabilityKey, CapabilitySupport,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileIdentity, CapabilityProfileKind, CapabilityProfileReference,
    CapabilityProfileTarget, CapabilityProfileTargetKind,
};
use pietto_toml::_project::toml_text::{Error as TomlTextError, load_toml_text};
use pietto_toml::value::{Datetime, Table, Value};

use crate::_project::discovery::PROJECT_CONFIG_FILENAME;
use crate::py::StrOrPath;

/// Python's `RecursionError`: the frames ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecursionError;

type Checked<T> = Result<T, RecursionError>;

/// py: `_project/config.py:55`
pub const _PROJECT_ROOT_PATH: &str = ".";

/// py: `_project/config.py:56`
#[must_use]
pub fn _COMPILATION_MODE_BY_SCHEMA_VERSION(version: i64) -> Option<ProjectCompilationMode> {
    match version {
        1 => Some(ProjectCompilationMode::LegacyFlat),
        2 => Some(ProjectCompilationMode::ExplicitModules),
        3 | 4 => Some(ProjectCompilationMode::PackageRoot),
        _ => None,
    }
}

/// py: `_project/config.py:62`
pub const _TOP_LEVEL_KEYS: &[&str] = &[
    "schema_version",
    "sources",
    "package",
    "capability_environment",
    "contract",
];

/// Native only: the database families that `[contract.FAMILY]` names.
const _CONTRACT_FAMILIES: &[&str] = &["postgres", "mysql", "duckdb", "sqlite"];

/// py: `_project/config.py:65`
pub const _SOURCE_KEYS: &[&str] = &["include", "exclude"];

/// py: `_project/config.py:66`
pub const _PACKAGE_KEYS: &[&str] = &["path", "namespace", "name", "version", "sha256"];

/// One of the module's table-header regexes, `(?m)^(?P<indent>[ \t]*)` + `[` x `brackets` +
/// the dotted `path` with `[ \t]*` around every key and dot + `]` x `brackets` +
/// `(?P<suffix>[ \t]*(?:#[^\r\n]*)?(?:\r?\n|$))`. Each part matches greedily with no other
/// way to succeed, so a hand matcher returns the regex's matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderPattern {
    pub brackets: usize,
    pub path: &'static [&'static str],
}

/// One `re.Match` of a [`HeaderPattern`], in byte offsets (every boundary is ASCII).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderMatch {
    pub start: usize,
    pub end: usize,
    pub indent_end: usize,
    pub suffix_start: usize,
}

impl HeaderPattern {
    /// `tuple(pattern.finditer(text))`: every match starts at a line start and ends at one or at
    /// the end of the text, so trying each line start after the last match is `finditer`.
    #[must_use]
    pub fn finditer(&self, text: &str) -> Vec<HeaderMatch> {
        let mut matches = Vec::new();
        let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1));
        let mut cursor = 0;
        for start in starts {
            if start < cursor {
                continue;
            }
            if let Some(found) = self.match_at(text.as_bytes(), start) {
                cursor = found.end;
                matches.push(found);
            }
        }
        matches
    }

    fn match_at(&self, text: &[u8], start: usize) -> Option<HeaderMatch> {
        let blanks = |mut i: usize| {
            while matches!(text.get(i), Some(b' ' | b'\t')) {
                i += 1;
            }
            i
        };
        let literal = |i: usize, word: &[u8]| {
            text.get(i..i + word.len())
                .filter(|got| *got == word)
                .map(|_| i + word.len())
        };
        let indent_end = blanks(start);
        let mut i = indent_end;
        for _ in 0..self.brackets {
            i = literal(i, b"[")?;
        }
        for (position, key) in self.path.iter().enumerate() {
            if position > 0 {
                i = literal(blanks(i), b".")?;
            }
            i = literal(blanks(i), key.as_bytes())?;
        }
        i = blanks(i);
        for _ in 0..self.brackets {
            i = literal(i, b"]")?;
        }
        let suffix_start = i;
        i = blanks(i);
        if text.get(i) == Some(&b'#') {
            while !matches!(text.get(i), None | Some(b'\r' | b'\n')) {
                i += 1;
            }
        }
        let end = match text.get(i..) {
            Some([b'\r', b'\n', ..]) => i + 2,
            Some([b'\n', ..]) => i + 1,
            Some([]) => i,
            _ => return None,
        };
        Some(HeaderMatch {
            start,
            end,
            indent_end,
            suffix_start,
        })
    }
}

/// py: `_project/config.py:67`
pub const _PACKAGE_TABLE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 1,
    path: &["package"],
};

/// py: `_project/config.py:71`
pub const _CAPABILITY_ENVIRONMENT_TABLE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 1,
    path: &["capability_environment"],
};

/// py: `_project/config.py:75`
pub const _CAPABILITY_PROFILE_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["capability_environment", "profiles"],
};

/// py: `_project/config.py:80`
pub const _CAPABILITY_PROFILE_FACT_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["capability_environment", "profiles", "facts"],
};

/// py: `_project/config.py:85`
pub const _CAPABILITY_TARGET_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["capability_environment", "targets"],
};

/// py: `_project/config.py:90`
pub const _CAPABILITY_TARGET_OVERLAY_HEADER: HeaderPattern = HeaderPattern {
    brackets: 2,
    path: &["capability_environment", "targets", "overlays"],
};

/// py: `_project/config.py:95`
pub const _CAPABILITY_ENVIRONMENT_KEYS: &[&str] = &["profiles", "targets"];

/// py: `_project/config.py:96`
pub const _CAPABILITY_PROFILE_COMMON_KEYS: &[&str] = &[
    "namespace",
    "name",
    "release",
    "kind",
    "database_family",
    "database_release",
    "facts",
];

/// py: `_project/config.py:107`
pub const _CAPABILITY_PROFILE_OVERLAY_KEYS: &[&str] = &[
    "extension_identity",
    "extension_release",
    "base_namespace",
    "base_name",
    "base_release",
];

/// py: `_project/config.py:116`
pub const _CAPABILITY_FACT_KEYS: &[&str] = &[
    "support",
    "domain",
    "subject",
    "operation",
    "operands",
    "context",
    "dialect",
    "extension",
];

/// py: `_project/config.py:128`
pub const _CAPABILITY_OPTIONAL_TEXT_KEYS: &[&str] =
    &["subject", "operation", "context", "dialect", "extension"];

/// py: `_project/config.py:135`
pub const _CAPABILITY_TARGET_KEYS: &[&str] = &[
    "database_family",
    "database_release",
    "base_profile_namespace",
    "base_profile_name",
    "base_profile_release",
    "overlays",
];

/// py: `_project/config.py:145`
pub const _CAPABILITY_TARGET_OVERLAY_KEYS: &[&str] = &["namespace", "name", "release"];

/// py: `_project/config.py:146`
pub const _CAPABILITY_DOMAIN_VALUES: &[&str] = &[
    "logical_type",
    "literal",
    "parameter",
    "scalar_function",
    "unary_operator",
    "binary_operator",
    "comparison",
    "null_test",
    "clause",
    "aggregate",
    "window_function",
    "expression_stage",
    "conversion",
    "dialect_lowering",
    "extension_signature",
];

/// py: `_project/config.py:165`
#[must_use]
pub fn _CAPABILITY_SUPPORTS(value: &str) -> Option<CapabilitySupport> {
    match value {
        "supported" => Some(CapabilitySupport::Supported),
        "explicitly_unsupported" => Some(CapabilitySupport::ExplicitlyUnsupported),
        _ => None,
    }
}

/// py: `_project/config.py:169`
pub const _EXTGLOB_MARKERS: &[&str] = &["@(", "+(", "?(", "*(", "!("];

/// py: `_project/config.py:172`: load and validate the private Phase 44 project config contract.
#[must_use]
pub fn load_project_config(root: &StrOrPath, frames: u32) -> Arc<ProjectConfigLoadResult> {
    let root_path = match root {
        StrOrPath::Str(text) => Path::new(text),
        StrOrPath::Path(path) => path.as_path(),
    };
    let pinned_root = match _pin_project_root(root_path) {
        Ok(pinned_root) => Arc::new(pinned_root),
        Err(PathTrustError::IdentityUnavailable) => {
            return _root_resource_error("Project filesystem identity is unavailable.");
        }
        Err(error) if error.is_not_a_directory() => {
            return _root_error("Project root must be an existing directory.");
        }
        // `OSError` or `RuntimeError`
        Err(_) => return _root_error("Project root does not exist or is not accessible."),
    };

    let root_model = Arc::new(ProjectRoot {
        path: pyvalue::PyStr::from(_PROJECT_ROOT_PATH),
    });
    let config_model = Arc::new(ProjectConfigPath {
        path: PROJECT_CONFIG_FILENAME.to_owned(),
    });
    let config_path = pinned_root.canonical_path.join(PROJECT_CONFIG_FILENAME);
    let load_error =
        |kind, message: &str| _load_error(&root_model, &config_model, kind, message, &pinned_root);

    let config_bytes = match _read_project_config_bytes(&pinned_root, &config_path) {
        Ok(config_bytes) => config_bytes,
        Err(_ReadError::Trust(error)) => return load_error(error.kind, &error.message),
        Err(_ReadError::Os(PathTrustError::RootChanged)) => {
            return _project_level_error(
                &root_model,
                &config_model,
                ProjectDiscoveryErrorKind::ProjectRoot,
                "Project root identity changed during project loading.",
                &pinned_root,
            );
        }
        Err(_ReadError::Os(PathTrustError::IdentityUnavailable)) => {
            return _project_level_error(
                &root_model,
                &config_model,
                ProjectDiscoveryErrorKind::ProjectResource,
                "Project filesystem identity is unavailable.",
                &pinned_root,
            );
        }
        Err(_ReadError::Os(_)) => {
            return load_error(
                ProjectDiscoveryErrorKind::ConfigRead,
                "Project configuration file is not readable.",
            );
        }
    };

    let Ok(config_text) = String::from_utf8(config_bytes) else {
        return load_error(
            ProjectDiscoveryErrorKind::ConfigParse,
            "Project configuration file must be valid UTF-8 TOML.",
        );
    };

    if config_text.starts_with('\u{feff}') {
        return load_error(
            ProjectDiscoveryErrorKind::ConfigParse,
            "pietto.toml starts with a UTF-8 byte-order mark; save it as UTF-8 without BOM.",
        );
    }

    let frames = frames.saturating_sub(1);
    let validated = match load_toml_text(&config_text, frames) {
        Ok(parsed) => _validate_config(
            &root_model,
            &config_model,
            &parsed,
            &config_text,
            &pinned_root,
            frames,
        ),
        Err(TomlTextError::TomlText(error)) => {
            return load_error(
                ProjectDiscoveryErrorKind::ConfigParse,
                &format!("Project configuration TOML is invalid: {error}."),
            );
        }
        Err(TomlTextError::Recursion) => Err(RecursionError),
    };
    // Parsing, and validation's parses of the text with header probes, recurse once per
    // nesting level.
    validated.unwrap_or_else(|RecursionError| {
        load_error(
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project configuration TOML is nested too deeply.",
        )
    })
}

/// py: `_project/config.py:273`: one config-leaf trust failure adapted to the existing envelope
/// (an `OSError` subclass in Python).
#[derive(Debug, Clone)]
pub struct _ConfigTrustError {
    pub kind: ProjectDiscoveryErrorKind,
    pub message: String,
}
impl _ConfigTrustError {
    /// py: line 276
    #[must_use]
    pub fn new(kind: ProjectDiscoveryErrorKind, message: &str) -> Self {
        Self {
            kind,
            message: message.to_owned(),
        }
    }
}

/// What `_read_project_config_bytes` raises: its own `_ConfigTrustError`, or an `OSError` from
/// `path_trust` or the read.
#[derive(Debug)]
pub enum _ReadError {
    Trust(_ConfigTrustError),
    Os(PathTrustError),
}

impl From<PathTrustError> for _ReadError {
    fn from(error: PathTrustError) -> Self {
        Self::Os(error)
    }
}

fn config_read(message: &str) -> _ReadError {
    _ReadError::Trust(_ConfigTrustError::new(
        ProjectDiscoveryErrorKind::ConfigRead,
        message,
    ))
}

const _CHANGED: &str = "Project configuration file changed while being read.";
const _MISMATCH: &str = "Project configuration opened identity does not match the inspected file.";

/// py: `_project/config.py:282`: read the exact bytes of one verified non-symlink regular config.
///
/// # Errors
/// The `_ConfigTrustError`s and `OSError`s Python raises.
pub fn _read_project_config_bytes(
    pinned_root: &ProjectPinnedRoot,
    config_path: &Path,
) -> Result<Vec<u8>, _ReadError> {
    let inspected_state = match _lstat_state(config_path) {
        Ok(state) => state,
        Err(error) if error.is_file_not_found() => {
            _verify_pinned_root(pinned_root)?;
            return Err(config_read("Project configuration file is required."));
        }
        Err(error @ PathTrustError::IdentityUnavailable) => return Err(error.into()),
        Err(error) => {
            _verify_pinned_root(pinned_root)?;
            return Err(error.into());
        }
    };

    if inspected_state.file_type == S_IFLNK {
        _verify_pinned_root(pinned_root)?;
        return Err(config_read(
            "Project configuration path must not be a symbolic link.",
        ));
    }
    if inspected_state.file_type != S_IFREG {
        _verify_pinned_root(pinned_root)?;
        return Err(config_read(
            "Project configuration path must be a regular file.",
        ));
    }

    let mut config_file = match _open_pinned_file(pinned_root, config_path) {
        Ok(config_file) => config_file,
        Err(error @ (PathTrustError::RootChanged | PathTrustError::IdentityUnavailable)) => {
            return Err(error.into());
        }
        Err(error) if error.is_permission_error() => return Err(error.into()),
        // `config_path` is inside the root, so `relative_to`'s `ValueError` cannot reach here.
        Err(error) => {
            let message = match error {
                PathTrustError::OpenedFileChanged {
                    identity_changed: false,
                } => _CHANGED,
                _ => _MISMATCH,
            };
            return Err(config_read(message));
        }
    };
    let opened_state = _fstat_state(&config_file)?;
    if opened_state.file_type != S_IFREG
        || opened_state.physical_identity != inspected_state.physical_identity
    {
        _verify_pinned_root(pinned_root)?;
        return Err(config_read(_MISMATCH));
    }
    if opened_state != inspected_state {
        _verify_pinned_root(pinned_root)?;
        return Err(config_read(_CHANGED));
    }

    let mut config_bytes = Vec::new();
    config_file
        .read_to_end(&mut config_bytes)
        .map_err(PathTrustError::from)?;
    let final_opened_state = _fstat_state(&config_file)?;
    drop(config_file);

    if final_opened_state != opened_state {
        _verify_pinned_root(pinned_root)?;
        return Err(config_read(_CHANGED));
    }
    let final_inspected_state = match _lstat_state(config_path) {
        Ok(state) => state,
        Err(error @ PathTrustError::IdentityUnavailable) => return Err(error.into()),
        Err(_) => {
            _verify_pinned_root(pinned_root)?;
            return Err(config_read(_CHANGED));
        }
    };
    if final_inspected_state.file_type == S_IFLNK || final_inspected_state != inspected_state {
        _verify_pinned_root(pinned_root)?;
        return Err(config_read(_CHANGED));
    }
    _verify_pinned_root(pinned_root)?;
    Ok(config_bytes)
}

/// `sorted(set(mapping) - allowed)[0]`.
fn first_unknown<'a>(mapping: &'a Table, allowed: &[&str]) -> Option<&'a str> {
    mapping
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .min()
}

/// py: `_project/config.py:389`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _validate_config(
    root: &Arc<ProjectRoot>,
    config_path: &Arc<ProjectConfigPath>,
    document: &Table,
    config_text: &str,
    pinned_root: &Arc<ProjectPinnedRoot>,
    frames: u32,
) -> Checked<Arc<ProjectConfigLoadResult>> {
    let schema_error = |message: &str| _schema_error(root, config_path, message, pinned_root);
    if let Some(key) = first_unknown(document, _TOP_LEVEL_KEYS) {
        return Ok(schema_error(&format!(
            "Project configuration contains unsupported top-level key: {key}."
        )));
    }

    let Some(Value::Int(schema_version)) = document.get("schema_version") else {
        return Ok(schema_error(
            "Project configuration schema_version must be integer 1, 2, 3, or 4.",
        ));
    };
    let Some((schema_version, mode)) = schema_version
        .to_i64()
        .and_then(|version| Some((version, _COMPILATION_MODE_BY_SCHEMA_VERSION(version)?)))
    else {
        return Ok(schema_error(
            "Project configuration schema_version must be 1, 2, 3, or 4.",
        ));
    };

    let allowed_keys: &[&str] = match schema_version {
        3 => &["schema_version", "package"],
        4 => &[
            "schema_version",
            "package",
            "capability_environment",
            "contract",
        ],
        2 => &["schema_version", "sources", "contract"],
        _ => &["schema_version", "sources"],
    };
    if let Some(key) = first_unknown(document, allowed_keys) {
        return Ok(schema_error(&format!(
            "Project configuration contains unsupported top-level key: {key}."
        )));
    }

    let contracts = match contract_files(document.get("contract")) {
        Ok(contracts) => contracts,
        Err((message, None)) => return Ok(schema_error(&message)),
        Err((message, Some(path))) => {
            return Ok(Arc::new(ProjectConfigLoadResult {
                root: Some(Arc::clone(root)),
                config_path: Some(Arc::clone(config_path)),
                config: None,
                errors: vec![Arc::new(ProjectDiscoveryError {
                    kind: ProjectDiscoveryErrorKind::ProjectPath,
                    message,
                    path: Some(pyvalue::PyStr::from(path)),
                })],
                pinned_root: Some(Arc::clone(pinned_root)),
            }));
        }
    };

    let frames = frames.saturating_sub(1);
    if matches!(schema_version, 3 | 4) {
        if !_has_exact_root_package_table(config_text, document, frames)? {
            return Ok(schema_error(&format!(
                "Project configuration schema-v{schema_version} package activation requires an \
                 exact [package] root table."
            )));
        }
        let mut capability_environment = None;
        if schema_version == 4 {
            if !_has_exact_root_table(
                config_text,
                document,
                "capability_environment",
                &_CAPABILITY_ENVIRONMENT_TABLE_HEADER,
                frames,
            )? {
                return Ok(schema_error(
                    "Project configuration schema-v4 requires an exact [capability_environment] \
                     root table.",
                ));
            }
            match _normalize_capability_environment(config_text, document, frames)? {
                Ok(environment) => capability_environment = Some(environment),
                Err(environment_error) => return Ok(schema_error(&environment_error)),
            }
        }
        return Ok(_validate_root_package_config(
            root,
            config_path,
            document.get("package"),
            pinned_root,
            schema_version,
            capability_environment.as_ref(),
            contracts,
        ));
    }

    let Some(Value::Table(sources)) = document.get("sources") else {
        return Ok(schema_error(
            "Project configuration requires a [sources] table.",
        ));
    };
    if let Some(key) = first_unknown(sources, _SOURCE_KEYS) {
        return Ok(schema_error(&format!(
            "Project [sources] contains unsupported key: {key}."
        )));
    }

    let Some(Value::Array(include)) = sources.get("include") else {
        return Ok(schema_error(
            "Project [sources].include must be a non-empty array of strings.",
        ));
    };
    if include.is_empty() {
        return Ok(schema_error("Project [sources].include must be non-empty."));
    }
    let Some(include) = strings(include) else {
        return Ok(schema_error(
            "Project [sources].include must contain only strings.",
        ));
    };

    let exclude = match sources.get("exclude") {
        None => Vec::new(),
        Some(Value::Array(exclude)) => {
            let Some(exclude) = strings(exclude) else {
                return Ok(schema_error(
                    "Project [sources].exclude must contain only strings.",
                ));
            };
            exclude
        }
        Some(_) => {
            return Ok(schema_error(
                "Project [sources].exclude must be an array of strings.",
            ));
        }
    };

    let path_errors: Vec<_> = include
        .iter()
        .chain(&exclude)
        .filter_map(|pattern| {
            let (kind, message) = _project_pattern_problem(pattern)?;
            Some(Arc::new(ProjectDiscoveryError {
                kind,
                message: message.to_owned(),
                path: Some(pyvalue::PyStr::from(pattern)),
            }))
        })
        .collect();
    if !path_errors.is_empty() {
        return Ok(Arc::new(ProjectConfigLoadResult {
            root: Some(Arc::clone(root)),
            config_path: Some(Arc::clone(config_path)),
            config: None,
            errors: path_errors,
            pinned_root: Some(Arc::clone(pinned_root)),
        }));
    }

    let config = ProjectConfig {
        schema_version,
        sources: Some(Arc::new(ProjectSourceConfig {
            include_patterns: include,
            exclude_patterns: exclude,
        })),
        compilation_mode: mode,
        root_package: None,
        capability_environment: None,
        contracts,
    };
    config.__post_init__().expect("schema-v1/v2 sources config");
    Ok(Arc::new(ProjectConfigLoadResult {
        root: Some(Arc::clone(root)),
        config_path: Some(Arc::clone(config_path)),
        config: Some(Arc::new(config)),
        errors: Vec::new(),
        pinned_root: Some(Arc::clone(pinned_root)),
    }))
}

/// `[contract]`: the emission contract and the catalog snapshot of each database family, or the
/// error's message with the path at fault when the message is about one.
fn contract_files(
    contract: Option<&Value>,
) -> Result<BTreeMap<String, ProjectContractFiles>, (String, Option<&str>)> {
    let mut files = BTreeMap::new();
    let families = match contract {
        None => return Ok(files),
        Some(Value::Table(families)) => families,
        Some(_) => {
            return Err((
                "Project configuration [contract] must be a table.".to_owned(),
                None,
            ));
        }
    };
    if let Some(key) = first_unknown(families, _CONTRACT_FAMILIES) {
        return Err((
            format!(
                "Project [contract] contains unsupported key: {key}. It holds one table for each \
                 database family: [contract.postgres], [contract.mysql], [contract.duckdb] or \
                 [contract.sqlite]."
            ),
            None,
        ));
    }
    for family in _CONTRACT_FAMILIES {
        let table = match families.get(*family) {
            None => continue,
            Some(Value::Table(table)) => table,
            Some(_) => {
                return Err((
                    format!("Project [contract.{family}] must be a table."),
                    None,
                ));
            }
        };
        if let Some(key) = first_unknown(table, &["emission_contract", "snapshot"]) {
            return Err((
                format!("Project [contract.{family}] contains unsupported key: {key}."),
                None,
            ));
        }
        let path = |key: &str| match table.get(key) {
            None => Ok(None),
            Some(Value::Str(path)) if !path.is_empty() => {
                if path != "." && _is_valid_project_root_package_path(path) {
                    Ok(Some(path.clone()))
                } else {
                    Err((
                        format!(
                            "Project [contract.{family}].{key} must be a normalized \
                             project-relative file path."
                        ),
                        Some(path.as_str()),
                    ))
                }
            }
            Some(_) => Err((
                format!("Project [contract.{family}].{key} must be a non-empty string."),
                None,
            )),
        };
        files.insert(
            (*family).to_owned(),
            ProjectContractFiles {
                emission_contract: path("emission_contract")?,
                snapshot: path("snapshot")?,
            },
        );
    }
    Ok(files)
}

/// The items of a `list` when all are `str`.
fn strings(values: &[Value]) -> Option<Vec<String>> {
    values
        .iter()
        .map(|value| match value {
            Value::Str(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The `dict` items of a `list` that `_is_nonempty_mapping_list` admitted (none when absent).
fn tables(value: Option<&Value>) -> Vec<&Table> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::Table(table) => Some(table),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `cast(str, mapping[key])` after `_is_nonblank_text` or an equal check.
fn text<'a>(mapping: &'a Table, key: &str) -> &'a str {
    match mapping.get(key) {
        Some(Value::Str(text)) => text,
        _ => "",
    }
}

/// `cast(str | None, value.get(key))` after a check.
fn optional_text<'a>(mapping: &'a Table, key: &str) -> Option<&'a str> {
    mapping.get(key).map(|_| text(mapping, key))
}

fn reference(namespace: &str, name: &str, release: &str) -> Arc<CapabilityProfileReference> {
    let identity = CapabilityProfileIdentity::new(namespace, name).expect("checked nonblank");
    Arc::new(
        CapabilityProfileReference::new(Arc::new(identity), release).expect("checked nonblank"),
    )
}

/// py: `_project/config.py:571`: the environment, or the schema message that refuses it.
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _normalize_capability_environment(
    config_text: &str,
    document: &Table,
    frames: u32,
) -> Checked<Result<Arc<ProjectCapabilityEnvironmentConfig>, String>> {
    let Some(Value::Table(environment)) = document.get("capability_environment") else {
        return Ok(Err(
            "Project [capability_environment] must be an exact table.".to_owned(),
        ));
    };
    if let Some(key) = first_unknown(environment, _CAPABILITY_ENVIRONMENT_KEYS) {
        return Ok(Err(format!(
            "Project [capability_environment] contains unsupported key: {key}."
        )));
    }
    let frames = frames.saturating_sub(1);
    let exact_aot = |path: &[&str], header: &HeaderPattern| {
        _has_exact_aot_path(config_text, document, path, header, frames)
    };

    let profiles_value = environment.get("profiles");
    if profiles_value.is_some() && !_is_nonempty_mapping_list(profiles_value) {
        return Ok(Err(
            "Project capability profiles must be omitted or use one or more exact \
                       [[capability_environment.profiles]] entries."
                .to_owned(),
        ));
    }
    if profiles_value.is_some()
        && !exact_aot(
            &["capability_environment", "profiles"],
            &_CAPABILITY_PROFILE_HEADER,
        )?
    {
        return Ok(Err("Project capability profiles must use exact \
                       [[capability_environment.profiles]] syntax."
            .to_owned()));
    }
    let profiles = tables(profiles_value);

    for (position, profile) in profiles.iter().enumerate() {
        let facts_value = profile.get("facts");
        if facts_value.is_some() && !_is_nonempty_mapping_list(facts_value) {
            return Ok(Err(format!(
                "Project capability profile[{position}].facts must be omitted or use exact \
                 nested array-of-table entries."
            )));
        }
    }
    if profiles.iter().any(|profile| profile.contains_key("facts"))
        && !exact_aot(
            &["capability_environment", "profiles", "facts"],
            &_CAPABILITY_PROFILE_FACT_HEADER,
        )?
    {
        return Ok(Err("Project capability profile facts must use exact \
                       [[capability_environment.profiles.facts]] syntax."
            .to_owned()));
    }

    let targets_value = environment.get("targets");
    if targets_value.is_some() && !_is_nonempty_mapping_list(targets_value) {
        return Ok(Err(
            "Project capability targets must be omitted or use one or more exact \
                       [[capability_environment.targets]] entries."
                .to_owned(),
        ));
    }
    if targets_value.is_some()
        && !exact_aot(
            &["capability_environment", "targets"],
            &_CAPABILITY_TARGET_HEADER,
        )?
    {
        return Ok(Err("Project capability targets must use exact \
                       [[capability_environment.targets]] syntax."
            .to_owned()));
    }
    let targets = tables(targets_value);

    for (position, target) in targets.iter().enumerate() {
        let overlays_value = target.get("overlays");
        if overlays_value.is_some() && !_is_nonempty_mapping_list(overlays_value) {
            return Ok(Err(format!(
                "Project capability target[{position}].overlays must be omitted or use exact \
                 nested array-of-table entries."
            )));
        }
    }
    if targets.iter().any(|target| target.contains_key("overlays"))
        && !exact_aot(
            &["capability_environment", "targets", "overlays"],
            &_CAPABILITY_TARGET_OVERLAY_HEADER,
        )?
    {
        return Ok(Err("Project capability target overlays must use exact \
                       [[capability_environment.targets.overlays]] syntax."
            .to_owned()));
    }

    let mut profile_declarations = Vec::new();
    for (position, profile) in profiles.iter().enumerate() {
        match _normalize_capability_profile(profile, position as i64) {
            Ok(declaration) => profile_declarations.push(declaration),
            Err(error) => return Ok(Err(error)),
        }
    }
    let mut target_selections = Vec::new();
    for (position, target) in targets.iter().enumerate() {
        match _normalize_capability_target(target, position as i64) {
            Ok(selection) => target_selections.push(selection),
            Err(error) => return Ok(Err(error)),
        }
    }
    let environment = ProjectCapabilityEnvironmentConfig {
        profiles: profile_declarations,
        targets: target_selections,
    };
    environment.__post_init__().expect("dense positions");
    Ok(Ok(Arc::new(environment)))
}

/// py: `_project/config.py:692`
///
/// # Errors
/// The schema message that refuses the profile.
pub fn _normalize_capability_profile(
    profile: &Table,
    position: i64,
) -> Result<Arc<ProjectCapabilityProfileDeclaration>, String> {
    let prefix = format!("Project capability profile[{position}]");
    if let Some(key) = profile
        .keys()
        .map(String::as_str)
        .filter(|key| {
            !_CAPABILITY_PROFILE_COMMON_KEYS.contains(key)
                && !_CAPABILITY_PROFILE_OVERLAY_KEYS.contains(key)
        })
        .min()
    {
        return Err(format!("{prefix} contains unsupported key: {key}."));
    }
    for key in [
        "namespace",
        "name",
        "release",
        "kind",
        "database_family",
        "database_release",
    ] {
        if !_is_nonblank_text(profile.get(key)) {
            return Err(format!("{prefix}.{key} must be a nonblank string."));
        }
    }

    let kind = match text(profile, "kind") {
        "base" => CapabilityProfileKind::Base,
        "overlay" => CapabilityProfileKind::Overlay,
        _ => return Err(format!("{prefix}.kind must be exactly base or overlay.")),
    };
    let mut overlay_keys = _CAPABILITY_PROFILE_OVERLAY_KEYS.to_vec();
    overlay_keys.sort_unstable();
    if kind == CapabilityProfileKind::Base
        && let Some(key) = overlay_keys.iter().find(|key| profile.contains_key(**key))
    {
        return Err(format!(
            "{prefix} BASE declaration forbids overlay-only key: {key}."
        ));
    }
    if kind == CapabilityProfileKind::Overlay {
        for key in &overlay_keys {
            if !_is_nonblank_text(profile.get(*key)) {
                return Err(format!(
                    "{prefix}.{key} must be a nonblank string for OVERLAY."
                ));
            }
        }
    }

    let mut facts: Vec<Arc<ProjectCapabilityProfileFactDeclaration>> = Vec::new();
    let mut first_position_by_fact: HashMap<(CapabilitySupport, Arc<CapabilityKey>), usize> =
        HashMap::new();
    for (fact_position, fact_value) in tables(profile.get("facts")).into_iter().enumerate() {
        let fact = _normalize_capability_fact(fact_value, position, fact_position as i64)?;
        let first_position = *first_position_by_fact
            .entry((fact.support, Arc::clone(&fact.key)))
            .or_insert(fact_position);
        if first_position != fact_position {
            return Err(format!(
                "{prefix}.facts[{fact_position}] duplicates support and CapabilityKey from \
                 facts[{first_position}]."
            ));
        }
        facts.push(fact);
    }

    let profile_reference = reference(
        text(profile, "namespace"),
        text(profile, "name"),
        text(profile, "release"),
    );
    let family = text(profile, "database_family");
    let release = text(profile, "database_release");
    let (target, base) = if kind == CapabilityProfileKind::Base {
        let target = CapabilityProfileTarget::new(
            CapabilityProfileTargetKind::Database,
            family,
            release,
            None,
            None,
        );
        (target, None)
    } else {
        let target = CapabilityProfileTarget::new(
            CapabilityProfileTargetKind::Extension,
            family,
            release,
            Some(text(profile, "extension_identity")),
            Some(text(profile, "extension_release")),
        );
        let base = reference(
            text(profile, "base_namespace"),
            text(profile, "base_name"),
            text(profile, "base_release"),
        );
        (target, Some(base))
    };
    let declaration = ProjectCapabilityProfileDeclaration {
        position,
        reference: profile_reference,
        kind,
        target: Arc::new(target.expect("checked nonblank")),
        base,
        facts,
    };
    declaration.__post_init__().expect("checked profile shape");
    Ok(Arc::new(declaration))
}

/// py: `_project/config.py:795`
///
/// # Errors
/// The schema message that refuses the fact.
pub fn _normalize_capability_fact(
    value: &Table,
    profile_position: i64,
    fact_position: i64,
) -> Result<Arc<ProjectCapabilityProfileFactDeclaration>, String> {
    let prefix = format!("Project capability profile[{profile_position}].facts[{fact_position}]");
    if let Some(key) = first_unknown(value, _CAPABILITY_FACT_KEYS) {
        return Err(format!("{prefix} contains unsupported key: {key}."));
    }

    let Some(support) = (match value.get("support") {
        Some(Value::Str(support)) => _CAPABILITY_SUPPORTS(support),
        _ => None,
    }) else {
        return Err(format!(
            "{prefix}.support must be exactly supported or explicitly_unsupported."
        ));
    };
    let Some(domain) = (match value.get("domain") {
        Some(Value::Str(domain)) if _CAPABILITY_DOMAIN_VALUES.contains(&domain.as_str()) => {
            CapabilityDomain::ALL
                .iter()
                .copied()
                .find(|member| member.value() == domain)
        }
        _ => None,
    }) else {
        return Err(format!(
            "{prefix}.domain must be one exact current CapabilityDomain value."
        ));
    };

    let Some(Value::Array(operands)) = value.get("operands") else {
        return Err(format!("{prefix}.operands must be an array of strings."));
    };
    let mut operand_texts = Vec::new();
    for (operand_position, operand) in operands.iter().enumerate() {
        let Value::Str(operand) = operand else {
            return Err(format!(
                "{prefix}.operands[{operand_position}] must be a string."
            ));
        };
        if is_blank(operand) {
            return Err(format!(
                "{prefix}.operands[{operand_position}] must be nonblank."
            ));
        }
        operand_texts.push(operand.as_str());
    }

    for key in _CAPABILITY_OPTIONAL_TEXT_KEYS {
        if value.contains_key(*key) && !_is_nonblank_text(value.get(*key)) {
            return Err(format!(
                "{prefix}.{key} must be nonblank text when present."
            ));
        }
    }
    if !value.contains_key("subject") && !value.contains_key("operation") {
        return Err(format!("{prefix} requires subject or operation."));
    }
    if value.contains_key("extension") && !value.contains_key("dialect") {
        return Err(format!("{prefix}.extension requires dialect."));
    }

    let key = CapabilityKey::new(
        domain,
        optional_text(value, "subject"),
        optional_text(value, "operation"),
        &operand_texts,
        optional_text(value, "context"),
        optional_text(value, "dialect"),
        optional_text(value, "extension"),
    )
    .expect("checked key shape");
    let declaration = ProjectCapabilityProfileFactDeclaration {
        position: fact_position,
        support,
        key: Arc::new(key),
    };
    declaration.__post_init__().expect("non-negative position");
    Ok(Arc::new(declaration))
}

/// py: `_project/config.py:855`
///
/// # Errors
/// The schema message that refuses the target.
pub fn _normalize_capability_target(
    value: &Table,
    position: i64,
) -> Result<Arc<ProjectCapabilityTargetSelection>, String> {
    let prefix = format!("Project capability target[{position}]");
    if let Some(key) = first_unknown(value, _CAPABILITY_TARGET_KEYS) {
        return Err(format!("{prefix} contains unsupported key: {key}."));
    }
    for key in [
        "database_family",
        "database_release",
        "base_profile_namespace",
        "base_profile_name",
        "base_profile_release",
    ] {
        if !_is_nonblank_text(value.get(key)) {
            return Err(format!("{prefix}.{key} must be a nonblank string."));
        }
    }

    let mut overlay_references = Vec::new();
    for (overlay_position, overlay) in tables(value.get("overlays")).into_iter().enumerate() {
        let overlay_prefix = format!("{prefix}.overlays[{overlay_position}]");
        if let Some(key) = first_unknown(overlay, _CAPABILITY_TARGET_OVERLAY_KEYS) {
            return Err(format!("{overlay_prefix} contains unsupported key: {key}."));
        }
        for key in _CAPABILITY_TARGET_OVERLAY_KEYS {
            if !_is_nonblank_text(overlay.get(*key)) {
                return Err(format!("{overlay_prefix}.{key} must be a nonblank string."));
            }
        }
        overlay_references.push(reference(
            text(overlay, "namespace"),
            text(overlay, "name"),
            text(overlay, "release"),
        ));
    }

    let selection = ProjectCapabilityTargetSelection {
        position,
        database_family: text(value, "database_family").to_owned(),
        database_release: text(value, "database_release").to_owned(),
        base_profile: reference(
            text(value, "base_profile_namespace"),
            text(value, "base_profile_name"),
            text(value, "base_profile_release"),
        ),
        overlay_profiles: overlay_references,
    };
    selection.__post_init__().expect("checked target shape");
    Ok(Arc::new(selection))
}

/// py: `_project/config.py:918`
#[must_use]
pub fn _is_nonempty_mapping_list(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Array(items))
        if !items.is_empty() && items.iter().all(|item| matches!(item, Value::Table(_))))
}

/// `not text.strip()`, with Python's whitespace.
fn is_blank(text: &str) -> bool {
    text.chars()
        .all(|ch| pyvalue::unicode::is_space(u32::from(ch)))
}

/// py: `_project/config.py:926`
#[must_use]
pub fn _is_nonblank_text(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Str(text)) if !is_blank(text))
}

/// `load_toml_text` for a probe parse: `TomlTextError` is `None`, `RecursionError` propagates.
fn probe_parse(text: &str, frames: u32) -> Checked<Option<Table>> {
    match load_toml_text(text, frames) {
        Ok(parsed) => Ok(Some(parsed)),
        Err(TomlTextError::TomlText(_)) => Ok(None),
        Err(TomlTextError::Recursion) => Err(RecursionError),
    }
}

/// py: `_project/config.py:930`: prove that TOML's `package` mapping came from a root table
/// header.
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_root_package_table(
    config_text: &str,
    document: &Table,
    frames: u32,
) -> Checked<bool> {
    let matches = _PACKAGE_TABLE_HEADER.finditer(config_text);
    if matches.is_empty() {
        return Ok(false);
    }
    let frames = frames.saturating_sub(1);
    let probe_keys = _allocate_probe_keys(document, "package", matches.len());
    // One parse finds the one header line whose probe lands in the table.
    let every: BTreeSet<usize> = (0..matches.len()).collect();
    let Some(located) = probe_parse(
        &_insert_header_probes(config_text, &matches, &probe_keys, &every),
        frames,
    )?
    else {
        return Ok(false);
    };
    let positions = _mapping_probe_positions(located.get("package"), &probe_keys);
    let Some(&position) = positions
        .as_ref()
        .filter(|positions| positions.len() == 1)
        .and_then(|positions| positions.first())
    else {
        return Ok(false);
    };
    let (found, probe_key) = (&matches[position], &probe_keys[position]);
    // Renaming that line must move the whole table: it is the header itself.
    let renamed = format!(
        "{}{}[{probe_key}]{}{}",
        &config_text[..found.start],
        &config_text[found.start..found.indent_end],
        &config_text[found.suffix_start..found.end],
        &config_text[found.end..],
    );
    let Some(mut probed) = probe_parse(&renamed, frames)? else {
        return Ok(false);
    };
    let Some(probe_value @ Value::Table(_)) = probed.shift_remove(probe_key.as_str()) else {
        return Ok(false);
    };
    if probed.contains_key("package") {
        return Ok(false);
    }
    probed.insert("package".to_owned(), probe_value);
    _toml_tables_equivalent(&probed, document, frames)
}

/// py: `_project/config.py:975`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_root_table(
    config_text: &str,
    document: &Table,
    key: &str,
    header_pattern: &HeaderPattern,
    frames: u32,
) -> Checked<bool> {
    let matches = header_pattern.finditer(config_text);
    if matches.is_empty() {
        return Ok(false);
    }
    let frames = frames.saturating_sub(1);
    let probe_keys = _allocate_probe_keys(document, key, matches.len());
    let every: BTreeSet<usize> = (0..matches.len()).collect();
    let Some(first_probe) = probe_parse(
        &_insert_header_probes(config_text, &matches, &probe_keys, &every),
        frames,
    )?
    else {
        return Ok(false);
    };
    let value = first_probe.get(key);
    if !matches!(value, Some(Value::Table(_))) {
        return Ok(false);
    }
    let Some(real_positions) =
        _mapping_probe_positions(value, &probe_keys).filter(|positions| positions.len() == 1)
    else {
        return Ok(false);
    };
    let Some(mut probed) = probe_parse(
        &_insert_header_probes(config_text, &matches, &probe_keys, &real_positions),
        frames,
    )?
    else {
        return Ok(false);
    };
    if !_remove_mapping_probes(probed.get_mut(key), &probe_keys, &real_positions) {
        return Ok(false);
    }
    _toml_tables_equivalent(&probed, document, frames)
}

/// py: `_project/config.py:1020`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _has_exact_aot_path(
    config_text: &str,
    document: &Table,
    path: &[&str],
    header_pattern: &HeaderPattern,
    frames: u32,
) -> Checked<bool> {
    let matches = header_pattern.finditer(config_text);
    if matches.is_empty() {
        return Ok(false);
    }
    let frames = frames.saturating_sub(1);
    let probe_keys = _allocate_probe_keys(document, &path.join("_"), matches.len());
    let every: BTreeSet<usize> = (0..matches.len()).collect();
    let Some(mut first_probe) = probe_parse(
        &_insert_header_probes(config_text, &matches, &probe_keys, &every),
        frames,
    )?
    else {
        return Ok(false);
    };
    let entries = _toml_path_entries(&mut first_probe, path);
    let Some(real_positions) = _entry_probe_positions(&entries, &probe_keys)
        .filter(|positions| positions.len() == entries.len())
    else {
        return Ok(false);
    };
    let Some(mut probed) = probe_parse(
        &_insert_header_probes(config_text, &matches, &probe_keys, &real_positions),
        frames,
    )?
    else {
        return Ok(false);
    };
    if !_remove_entry_probes(
        &mut _toml_path_entries(&mut probed, path),
        &probe_keys,
        &real_positions,
    ) {
        return Ok(false);
    }
    _toml_tables_equivalent(&probed, document, frames)
}

/// py: `_project/config.py:1066`: the `dict` entries the arrays at `path` hold, or none when one
/// of those values is not an array of tables.
pub fn _toml_path_entries<'a>(document: &'a mut Table, path: &[&str]) -> Vec<&'a mut Table> {
    crate::_project::package_manifest::_toml_path_mappings(document, path, true)
}

/// py: `_project/config.py:1087`
#[must_use]
pub fn _allocate_probe_keys(document: &Table, label: &str, count: usize) -> Vec<String> {
    let mut occupied = _toml_mapping_keys(document);
    let mut probes = Vec::new();
    let mut candidate_position = 0;
    while probes.len() < count {
        let candidate = format!("__pietto_schema_v4_{label}_probe_{candidate_position}__");
        candidate_position += 1;
        if occupied.contains(&candidate) {
            continue;
        }
        occupied.insert(candidate.clone());
        probes.push(candidate);
    }
    probes
}

/// py: `_project/config.py:1105`: every mapping key at any depth.
#[must_use]
pub fn _toml_mapping_keys(value: &Table) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = value.keys().cloned().collect();
    let mut pending: Vec<&Value> = value.values().collect();
    while let Some(current) = pending.pop() {
        match current {
            Value::Table(mapping) => {
                keys.extend(mapping.keys().cloned());
                pending.extend(mapping.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    keys
}

/// py: `_project/config.py:1119`
#[must_use]
pub fn _mapping_probe_positions(
    value: Option<&Value>,
    probe_keys: &[String],
) -> Option<BTreeSet<usize>> {
    let Some(Value::Table(mapping)) = value else {
        return None;
    };
    let positions_by_key: HashMap<&str, usize> = probe_keys
        .iter()
        .enumerate()
        .map(|(position, key)| (key.as_str(), position))
        .collect();
    let mut found = BTreeSet::new();
    for (item_key, item_value) in mapping {
        let Some(&position) = positions_by_key.get(item_key.as_str()) else {
            continue;
        };
        if !matches!(item_value, Value::Bool(true)) || !found.insert(position) {
            return None;
        }
    }
    Some(found)
}

/// py: `_project/config.py:1137`
pub fn _remove_mapping_probes(
    value: Option<&mut Value>,
    probe_keys: &[String],
    expected_positions: &BTreeSet<usize>,
) -> bool {
    let Some(value) = value else {
        return false;
    };
    if _mapping_probe_positions(Some(value), probe_keys).as_ref() != Some(expected_positions) {
        return false;
    }
    if let Value::Table(mapping) = value {
        for position in expected_positions {
            mapping.shift_remove(probe_keys[*position].as_str());
        }
    }
    true
}

/// py: `_project/config.py:1150`
#[must_use]
pub fn _entry_probe_positions(
    entries: &[&mut Table],
    probe_keys: &[String],
) -> Option<BTreeSet<usize>> {
    if entries.is_empty() {
        return None;
    }
    let positions_by_key: HashMap<&str, usize> = probe_keys
        .iter()
        .enumerate()
        .map(|(position, key)| (key.as_str(), position))
        .collect();
    let mut found = BTreeSet::new();
    for entry in entries {
        let entry_positions: Vec<usize> = entry
            .keys()
            .filter_map(|key| positions_by_key.get(key.as_str()).copied())
            .collect();
        let [position] = entry_positions[..] else {
            return None;
        };
        if !matches!(
            entry.get(probe_keys[position].as_str()),
            Some(Value::Bool(true))
        ) || !found.insert(position)
        {
            return None;
        }
    }
    Some(found)
}

/// py: `_project/config.py:1172`
pub fn _remove_entry_probes(
    entries: &mut [&mut Table],
    probe_keys: &[String],
    expected_positions: &BTreeSet<usize>,
) -> bool {
    if _entry_probe_positions(entries, probe_keys).as_ref() != Some(expected_positions) {
        return false;
    }
    // One pass over each entry's own keys: a loop over every probe key per entry is quadratic
    // in the entry count.
    let probes: HashSet<&str> = probe_keys.iter().map(String::as_str).collect();
    for entry in entries {
        entry.retain(|key, _| !probes.contains(key.as_str()));
    }
    true
}

/// py: `_project/config.py:1186`
#[must_use]
pub fn _insert_header_probes(
    config_text: &str,
    matches: &[HeaderMatch],
    probe_keys: &[String],
    positions: &BTreeSet<usize>,
) -> String {
    let mut parts = String::with_capacity(config_text.len() + 64 * positions.len());
    let mut cursor = 0;
    for (position, found) in matches.iter().enumerate() {
        parts.push_str(&config_text[cursor..found.end]);
        if positions.contains(&position) {
            let suffix = &config_text[found.suffix_start..found.end];
            let newline = if suffix.ends_with("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            if !suffix.ends_with('\n') {
                parts.push_str(newline);
            }
            parts.push_str(&probe_keys[position]);
            parts.push_str(" = true");
            parts.push_str(newline);
        }
        cursor = found.end;
    }
    parts.push_str(&config_text[cursor..]);
    parts
}

/// The `_toml_values_equivalent` call on two `dict`s: its frame, then the `all()` generator's.
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _toml_tables_equivalent(left: &Table, right: &Table, frames: u32) -> Checked<bool> {
    if frames == 0 {
        return Err(RecursionError);
    }
    // `keys() == keys()` compares the key sets.
    if left.len() != right.len() || !left.keys().all(|key| right.contains_key(key)) {
        return Ok(false);
    }
    if frames < 2 {
        return Err(RecursionError);
    }
    for (key, value) in left {
        if !_toml_values_equivalent(value, &right[key.as_str()], frames - 2)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Python's `==` on two `datetime`s: naive ones by fields, aware ones by instant, never mixed.
fn datetimes_equal(left: &Datetime, right: &Datetime) -> bool {
    let instant = |value: &Datetime, offset: i16| {
        let (date, time) = (value.date, value.time);
        // Days from civil (proleptic Gregorian, March-based year), then microseconds.
        let (year, month) = (i64::from(date.year), i64::from(date.month));
        let (y, m) = if month <= 2 {
            (year - 1, month + 9)
        } else {
            (year, month - 3)
        };
        let days = 365 * y + y.div_euclid(4) - y.div_euclid(100)
            + y.div_euclid(400)
            + (153 * m + 2) / 5
            + i64::from(date.day);
        let seconds = days * 86_400
            + i64::from(time.hour) * 3600
            + i64::from(time.minute) * 60
            + i64::from(time.second)
            - i64::from(offset) * 60;
        seconds * 1_000_000 + i64::from(time.microsecond)
    };
    match (left.offset_minutes, right.offset_minutes) {
        (None, None) => left.date == right.date && left.time == right.time,
        (Some(l), Some(r)) => instant(left, l) == instant(right, r),
        _ => false,
    }
}

/// py: `_project/config.py:1207`
///
/// # Errors
/// [`RecursionError`] when the frames run out.
pub fn _toml_values_equivalent(left: &Value, right: &Value, frames: u32) -> Checked<bool> {
    if frames == 0 {
        return Err(RecursionError);
    }
    Ok(match (left, right) {
        (Value::Table(left), Value::Table(right)) => {
            return _toml_tables_equivalent(left, right, frames);
        }
        (Value::Array(left), Value::Array(right)) => {
            if left.len() != right.len() {
                return Ok(false);
            }
            if frames < 2 {
                return Err(RecursionError);
            }
            for (left_value, right_value) in left.iter().zip(right) {
                if !_toml_values_equivalent(left_value, right_value, frames - 2)? {
                    return Ok(false);
                }
            }
            true
        }
        (Value::Float(left), Value::Float(right)) => {
            left == right || (left.is_nan() && right.is_nan())
        }
        (Value::Str(left), Value::Str(right)) => left == right,
        (Value::Int(left), Value::Int(right)) => left == right,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Datetime(left), Value::Datetime(right)) => datetimes_equal(left, right),
        (Value::Date(left), Value::Date(right)) => left == right,
        (Value::Time(left), Value::Time(right)) => left == right,
        _ => false,
    })
}

/// py: `_project/config.py:1233`
#[must_use]
pub fn _validate_root_package_config(
    root: &Arc<ProjectRoot>,
    config_path: &Arc<ProjectConfigPath>,
    package: Option<&Value>,
    pinned_root: &Arc<ProjectPinnedRoot>,
    schema_version: i64,
    capability_environment: Option<&Arc<ProjectCapabilityEnvironmentConfig>>,
    contracts: BTreeMap<String, ProjectContractFiles>,
) -> Arc<ProjectConfigLoadResult> {
    let schema_error = |message: &str| _schema_error(root, config_path, message, pinned_root);
    let Some(Value::Table(package)) = package else {
        return schema_error("Project configuration requires a [package] table.");
    };
    if let Some(key) = first_unknown(package, _PACKAGE_KEYS) {
        return schema_error(&format!(
            "Project [package] contains unsupported key: {key}."
        ));
    }
    for key in _PACKAGE_KEYS {
        let value = package.get(*key);
        // The root's own pin is optional (PC2.08); a dependency's never is.
        if value.is_none() && *key == "sha256" {
            continue;
        }
        if !matches!(value, Some(Value::Str(value)) if !value.is_empty()) {
            return schema_error(&format!(
                "Project [package].{key} must be a non-empty string."
            ));
        }
    }

    let path = text(package, "path");
    if !_is_valid_project_root_package_path(path) {
        return Arc::new(ProjectConfigLoadResult {
            root: Some(Arc::clone(root)),
            config_path: Some(Arc::clone(config_path)),
            config: None,
            errors: vec![Arc::new(ProjectDiscoveryError {
                kind: ProjectDiscoveryErrorKind::ProjectPath,
                message: "Project [package].path must be \".\" or a normalized project-relative \
                          directory."
                    .to_owned(),
                path: Some(pyvalue::PyStr::from(path)),
            })],
            pinned_root: Some(Arc::clone(pinned_root)),
        });
    }

    let activation = ProjectRootPackageActivation {
        path: path.to_owned(),
        namespace: text(package, "namespace").to_owned(),
        name: text(package, "name").to_owned(),
        version: text(package, "version").to_owned(),
        sha256: optional_text(package, "sha256").map(str::to_owned),
    };
    activation.__post_init__().expect("checked package fields");
    let config = ProjectConfig {
        schema_version,
        sources: None,
        compilation_mode: ProjectCompilationMode::PackageRoot,
        root_package: Some(Arc::new(activation)),
        capability_environment: capability_environment.cloned(),
        contracts,
    };
    config.__post_init__().expect("schema-v3/v4 package config");
    Arc::new(ProjectConfigLoadResult {
        root: Some(Arc::clone(root)),
        config_path: Some(Arc::clone(config_path)),
        config: Some(Arc::new(config)),
        errors: Vec::new(),
        pinned_root: Some(Arc::clone(pinned_root)),
    })
}

/// py: `_project/config.py:1306`: the kind and message of one invalid source pattern, `None`
/// when valid.
#[must_use]
pub fn _project_pattern_problem(value: &str) -> Option<(ProjectDiscoveryErrorKind, &'static str)> {
    let parts: Vec<&str> = value.split('/').collect();
    if value.contains('\\') {
        return Some((
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project source pattern must use / as the path separator.",
        ));
    }
    // `Path(value).is_absolute()` adds nothing to the `/` and drive tests once `\` is refused.
    if value.starts_with('/')
        || _is_windows_drive_path(value)
        || parts.contains(&"..")
        || parts.iter().any(|part| part.starts_with('~'))
    {
        return Some((
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project source pattern must be relative to the project root.",
        ));
    }
    if value.is_empty()
        || value.contains('\0')
        || parts.iter().any(|part| matches!(*part, "" | "."))
    {
        return Some((
            ProjectDiscoveryErrorKind::ProjectPath,
            "Project source pattern must be a normalized project-relative pattern.",
        ));
    }
    if value.contains('$')
        || value.contains('`')
        || parts.iter().any(|part| part.starts_with('!'))
        || !parts.iter().all(|part| _is_valid_pattern_segment(part))
    {
        return Some((
            ProjectDiscoveryErrorKind::ProjectGlob,
            "Project source pattern uses unsupported glob syntax; patterns use only *, ? and a \
             whole ** path part.",
        ));
    }
    None
}

/// py: `_project/config.py:1347`
#[must_use]
pub fn _is_valid_pattern_segment(segment: &str) -> bool {
    if segment.contains(['[', ']', '{', '}']) {
        return false;
    }
    if _EXTGLOB_MARKERS
        .iter()
        .any(|marker| segment.contains(marker))
    {
        return false;
    }
    !(segment.contains("**") && segment != "**")
}

/// py: `_project/config.py:1361`
#[must_use]
pub fn _is_windows_drive_path(value: &str) -> bool {
    let mut chars = value.chars();
    matches!((chars.next(), chars.next()), (Some(first), Some(':')) if pyvalue::unicode::is_alpha(u32::from(first)))
}

fn errors_only(kind: ProjectDiscoveryErrorKind, message: &str) -> Arc<ProjectConfigLoadResult> {
    Arc::new(ProjectConfigLoadResult {
        root: None,
        config_path: None,
        config: None,
        errors: vec![Arc::new(ProjectDiscoveryError {
            kind,
            message: message.to_owned(),
            path: None,
        })],
        pinned_root: None,
    })
}

/// py: `_project/config.py:1365`
#[must_use]
pub fn _root_error(message: &str) -> Arc<ProjectConfigLoadResult> {
    errors_only(ProjectDiscoveryErrorKind::ProjectRoot, message)
}

/// py: `_project/config.py:1380`
#[must_use]
pub fn _root_resource_error(message: &str) -> Arc<ProjectConfigLoadResult> {
    errors_only(ProjectDiscoveryErrorKind::ProjectResource, message)
}

fn located_error(
    root: &Arc<ProjectRoot>,
    config_path: &Arc<ProjectConfigPath>,
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<&str>,
    pinned_root: &Arc<ProjectPinnedRoot>,
) -> Arc<ProjectConfigLoadResult> {
    Arc::new(ProjectConfigLoadResult {
        root: Some(Arc::clone(root)),
        config_path: Some(Arc::clone(config_path)),
        config: None,
        errors: vec![Arc::new(ProjectDiscoveryError {
            kind,
            message: message.to_owned(),
            path: path.map(pyvalue::PyStr::from),
        })],
        pinned_root: Some(Arc::clone(pinned_root)),
    })
}

/// py: `_project/config.py:1395`
#[must_use]
pub fn _load_error(
    root: &Arc<ProjectRoot>,
    config_path: &Arc<ProjectConfigPath>,
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    pinned_root: &Arc<ProjectPinnedRoot>,
) -> Arc<ProjectConfigLoadResult> {
    located_error(
        root,
        config_path,
        kind,
        message,
        Some(PROJECT_CONFIG_FILENAME),
        pinned_root,
    )
}

/// py: `_project/config.py:1417`
#[must_use]
pub fn _project_level_error(
    root: &Arc<ProjectRoot>,
    config_path: &Arc<ProjectConfigPath>,
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    pinned_root: &Arc<ProjectPinnedRoot>,
) -> Arc<ProjectConfigLoadResult> {
    located_error(root, config_path, kind, message, None, pinned_root)
}

/// py: `_project/config.py:1433`
#[must_use]
pub fn _schema_error(
    root: &Arc<ProjectRoot>,
    config_path: &Arc<ProjectConfigPath>,
    message: &str,
    pinned_root: &Arc<ProjectPinnedRoot>,
) -> Arc<ProjectConfigLoadResult> {
    _load_error(
        root,
        config_path,
        ProjectDiscoveryErrorKind::ConfigSchema,
        message,
        pinned_root,
    )
}
