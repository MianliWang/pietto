//! Mirror of `pietto._project.source_selection` (`src/pietto/_project/source_selection.py`, 599 lines; Pietto 191f0eed).
//!
//! Private deterministic project source selection. Python's `ProjectRootChangedError` and
//! `ProjectIdentityUnavailableError`, which unwind to [`select_project_sources`], are the
//! `Err(PathTrustError)` of the walk; every other `OSError` becomes a discovery error in place.
//! A file name that is not UTF-8, which Python carries with surrogate escapes, is a `PyStr`
//! (`pyvalue::os::fsdecode`), in Python's code-point order.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pietto_package::_project::discovery::PROJECT_CONFIG_FILENAME;
use pietto_project_base::_project::path_trust::_lstat_state;
use pietto_project_base::_project::path_trust::{
    _stat_state, _verify_pinned_root, PathTrustError, ProjectFilesystemState,
    ProjectPhysicalIdentity, ProjectPinnedRoot, realpath_strict,
};
use pietto_project_core::_project::model::{
    ProjectConfig, ProjectConfigLoadResult, ProjectConfigPath, ProjectDiscoveryError,
    ProjectDiscoveryErrorKind, ProjectDiscoveryResult, ProjectInput, ProjectRoot,
};
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode, ProjectModuleIdentity,
};
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Value as Json};

/// py: `_project/source_selection.py:42`
pub const _PROJECT_ROOT_PATH: &str = ".";
/// py: `_project/source_selection.py:43`
pub const _SELECTED_STATUS: &str = "selected";
/// py: `_project/source_selection.py:44`
pub const _PIETTO_SUFFIX: &str = ".pietto";

const S_IFMT: i64 = 0o170_000;
fn s_isdir(mode: i64) -> bool {
    mode & S_IFMT == 0o040_000
}
fn s_isreg(mode: i64) -> bool {
    mode & S_IFMT == 0o100_000
}
fn s_islnk(mode: i64) -> bool {
    mode & S_IFMT == 0o120_000
}

fn error(
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<&PyStr>,
) -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind,
        message: message.to_owned(),
        path: path.cloned(),
    })
}

/// py: `_project/source_selection.py:47`: select configured project sources without reading
/// source text; a project-relative path in `exclude` is left out as one the configured exclude
/// patterns name. (Python's unused `root` argument is dropped.)
pub fn select_project_sources(
    config_result: &ProjectConfigLoadResult,
    exclude: &BTreeSet<PyStr>,
) -> Arc<ProjectDiscoveryResult> {
    select(config_result, exclude, false)
}

/// [`select_project_sources`] for partial analysis. A project of explicit modules keeps the sources
/// that it can use beside the errors of the names that it cannot. A directory that another program
/// changes while it is listed is listed again: the editor asks for no other selection until the next
/// edit.
pub fn select_usable_sources(
    config_result: &ProjectConfigLoadResult,
    exclude: &BTreeSet<PyStr>,
) -> Arc<ProjectDiscoveryResult> {
    select(config_result, exclude, true)
}

fn select(
    config_result: &ProjectConfigLoadResult,
    exclude: &BTreeSet<PyStr>,
    partial: bool,
) -> Arc<ProjectDiscoveryResult> {
    let (true, Some(config)) = (config_result.ok(), config_result.config.as_ref()) else {
        return Arc::new(ProjectDiscoveryResult {
            root: config_result.root.clone(),
            config_path: config_result.config_path.clone(),
            inputs: Vec::new(),
            errors: config_result.errors.clone(),
            compilation_mode: ProjectCompilationMode::LegacyFlat,
            modules: Vec::new(),
            pinned_root: config_result.pinned_root.clone(),
            selected_input_index: None,
        });
    };
    let Some(pinned_root) = &config_result.pinned_root else {
        return _project_level_error(
            config_result,
            ProjectDiscoveryErrorKind::ProjectResource,
            "Project filesystem identity is unavailable.",
            None,
        );
    };
    let selected = _verify_pinned_root(pinned_root).and_then(|()| {
        if config.compilation_mode == ProjectCompilationMode::PackageRoot {
            // Native only (package compilation): check --project and emit-sql --project admit
            // a schema-4 root themselves; every other reader still refuses it here.
            let version = config.schema_version;
            return Ok(Err(format!(
                "check --project reads schema_version 1, 2 or 4 projects and emit-sql --project \
                 schema_version 2 or 4 ones; this schema_version {version} package-root project is \
                 read by check --project, emit-sql --project and explain --project{}.",
                if version == 4 {
                    ""
                } else {
                    " once converted to schema_version 4"
                }
            )));
        }
        let selected = _select_from_config(pinned_root, config, exclude, partial)?;
        _verify_pinned_root(pinned_root)?;
        Ok(Ok(selected))
    });
    let (inputs, entries, errors) = match selected {
        Ok(Ok(selected)) => selected,
        Ok(Err(message)) => {
            return _project_level_error(
                config_result,
                ProjectDiscoveryErrorKind::ConfigSchema,
                &message,
                Some(PROJECT_CONFIG_FILENAME),
            );
        }
        Err(PathTrustError::IdentityUnavailable) => {
            return _project_level_error(
                config_result,
                ProjectDiscoveryErrorKind::ProjectResource,
                "Project filesystem identity is unavailable.",
                None,
            );
        }
        Err(_) => {
            return _project_level_error(
                config_result,
                ProjectDiscoveryErrorKind::ProjectRoot,
                "Project root identity changed during project loading.",
                None,
            );
        }
    };
    let usable = partial
        && config.compilation_mode == ProjectCompilationMode::ExplicitModules
        && !inputs.is_empty();
    let selected_input_index = (errors.is_empty() || usable).then(|| {
        Arc::new(
            ProjectSelectedInputIndex::new(Arc::clone(pinned_root), entries)
                .expect("selection builds contiguous, unique entries inside the root"),
        )
    });
    let modules = _build_project_logical_modules(config.compilation_mode, &inputs, &[])
        .expect("selection never runs in package-root mode");
    Arc::new(ProjectDiscoveryResult {
        root: Some(config_result.root.clone().unwrap_or_else(|| {
            Arc::new(ProjectRoot {
                path: PyStr::from(_PROJECT_ROOT_PATH),
            })
        })),
        config_path: Some(config_result.config_path.clone().unwrap_or_else(|| {
            Arc::new(ProjectConfigPath {
                path: PROJECT_CONFIG_FILENAME.to_owned(),
            })
        })),
        inputs,
        errors,
        compilation_mode: config.compilation_mode,
        modules,
        pinned_root: Some(Arc::clone(pinned_root)),
        selected_input_index,
    })
}

type Selection = (
    Vec<Arc<ProjectInput>>,
    Vec<Arc<ProjectSelectedInputEntry>>,
    Vec<Arc<ProjectDiscoveryError>>,
);

/// py: `_project/source_selection.py:136`. Package-root mode and a missing source table are
/// Python `ValueError`s its only caller rules out first.
pub fn _select_from_config(
    pinned_root: &ProjectPinnedRoot,
    config: &ProjectConfig,
    exclude: &BTreeSet<PyStr>,
    partial: bool,
) -> Result<Selection, PathTrustError> {
    let sources = config
        .sources
        .as_ref()
        .expect("Project source selection requires source configuration.");
    let reach = _SelectionReach::new(&sources.include_patterns, &sources.exclude_patterns);
    let (discovered, traversal_errors) = _discover_candidate_paths(pinned_root, &reach, partial)?;
    let selected_paths: BTreeMap<&PyStr, &PathBuf> = discovered
        .iter()
        .filter(|(relative_path, _)| {
            relative_path.ends_with(_PIETTO_SUFFIX)
                && _matches_any(&sources.include_patterns, relative_path)
                && !_matches_any(&sources.exclude_patterns, relative_path)
                && !exclude.contains(*relative_path)
        })
        .collect();
    let mut errors = traversal_errors;
    // A path that is left out reports nothing, also where the walk cannot read it.
    errors.retain(|error| (error.path.as_ref()).is_none_or(|path| !exclude.contains(path)));
    let (mut inputs, mut entries) = (Vec::new(), Vec::new());
    let mut identities: HashMap<ProjectPhysicalIdentity, PyStr> = HashMap::new();
    for (relative_path, path) in selected_paths {
        let (input, entry, input_errors) = _validate_selected_path(
            pinned_root,
            relative_path,
            path,
            &mut identities,
            entries.len() as i64,
        )?;
        errors.extend(input_errors);
        if let (Some(input), Some(entry)) = (input, entry) {
            inputs.push(input);
            entries.push(entry);
        }
    }
    if inputs.is_empty() && errors.is_empty() {
        let patterns = |patterns: &[String]| {
            let list = Json::Array(
                patterns
                    .iter()
                    .map(|p| Json::Str(PyStr::from(p.as_str())))
                    .collect(),
            );
            let options = DumpsOptions {
                ensure_ascii: false,
                ..DumpsOptions::default()
            };
            pyvalue::json::dumps(&list, &options)
                .expect("a list of str always encodes")
                .as_str()
                .expect("UTF-8 patterns encode to UTF-8")
                .to_owned()
        };
        errors.push(error(
            ProjectDiscoveryErrorKind::ProjectGlob,
            &format!(
                "Project source selection matched no .pietto files: include {}, exclude {}.",
                patterns(&sources.include_patterns),
                patterns(&sources.exclude_patterns)
            ),
            Some(&PyStr::from(PROJECT_CONFIG_FILENAME)),
        ));
    }
    Ok((inputs, entries, errors))
}

fn name_of(path: &Path) -> PyStr {
    path.file_name()
        .map(pyvalue::os::fsdecode)
        .unwrap_or_default()
}

type Discovered = (BTreeMap<PyStr, PathBuf>, Vec<Arc<ProjectDiscoveryError>>);
/// What a directory holds, last name first, each with its no-follow state.
type Children = Vec<(Result<ProjectFilesystemState, PathTrustError>, PathBuf)>;

/// py: `_project/source_selection.py:196`: walk the directories that can hold a selected path; a
/// directory no include pattern reaches, or an exclude pattern covers, is never listed, so it need
/// not be readable. `partial` is [`select_usable_sources`]'s.
pub fn _discover_candidate_paths(
    pinned_root: &ProjectPinnedRoot,
    reach: &_SelectionReach,
    partial: bool,
) -> Result<Discovered, PathTrustError> {
    let mut discovered = BTreeMap::new();
    let mut errors = Vec::new();
    let root = &pinned_root.canonical_path;
    let root_state = match _lstat_state(root) {
        Ok(state) => state,
        Err(PathTrustError::IdentityUnavailable) => {
            return Err(PathTrustError::IdentityUnavailable);
        }
        Err(_) => return Err(PathTrustError::RootChanged),
    };
    let mut stack: Vec<(
        PathBuf,
        Vec<PyStr>,
        ProjectFilesystemState,
        _PatternPositions,
    )> = vec![(root.clone(), Vec::new(), root_state, reach.start.clone())];
    // How long one walk waits for a program that changes the directories: 127 ms in all.
    let mut pauses = if partial { 0..7 } else { 0..0 };
    while let Some((directory, prefix, inspected_state, positions)) = stack.pop() {
        let list = |inspected_state: ProjectFilesystemState| -> Result<Children, PathTrustError> {
            _verify_pinned_root(pinned_root)?;
            let current_state = _lstat_state(&directory)?;
            if current_state != inspected_state || !s_isdir(current_state.file_type) {
                return Err(PathTrustError::Message(
                    "Project source directory changed during selection.",
                ));
            }
            let mut children = std::fs::read_dir(&directory)
                .and_then(|entries| {
                    entries
                        .map(|entry| entry.map(|entry| entry.path()))
                        .collect::<Result<Vec<_>, _>>()
                })
                .map_err(PathTrustError::Os)?;
            children.sort_by_key(|child| name_of(child));
            if _lstat_state(&directory)? != inspected_state {
                return Err(PathTrustError::Message(
                    "Project source directory changed during selection.",
                ));
            }
            let children = children.into_iter().rev();
            Ok(children
                .map(|child| (_lstat_state(&child), child))
                .collect())
        };
        // A file that is gone since the listing is a change too, as the temporary one of a save.
        let changed = |listed: &Result<Children, PathTrustError>| match listed {
            Ok(children) => (children.iter())
                .any(|(state, _)| state.as_ref().is_err_and(PathTrustError::is_file_not_found)),
            Err(error) => matches!(error, PathTrustError::Message(_)),
        };
        let mut listed = list(inspected_state);
        while changed(&listed)
            && let Some(pause) = pauses.next()
        {
            std::thread::sleep(Duration::from_millis(1 << pause));
            listed = match _lstat_state(&directory) {
                Ok(now) if now.physical_identity == inspected_state.physical_identity => list(now),
                _ => break,
            };
        }
        let children = match listed {
            Ok(children) => children,
            Err(error @ (PathTrustError::RootChanged | PathTrustError::IdentityUnavailable)) => {
                return Err(error);
            }
            Err(error) => {
                _verify_pinned_root(pinned_root)?;
                let message = match error {
                    PathTrustError::Message(changed) => changed,
                    _ => "Project source directory is not accessible.",
                };
                errors.push(self::error(
                    ProjectDiscoveryErrorKind::ProjectGlob,
                    message,
                    _optional_relative_path(&prefix).as_ref(),
                ));
                continue;
            }
        };
        for (child_state, child) in children {
            let name = name_of(&child);
            let mut relative_parts = prefix.clone();
            relative_parts.push(name.clone());
            let relative_path = _relative_path(&relative_parts);
            let child_state = match child_state {
                Ok(state) => state,
                Err(PathTrustError::IdentityUnavailable) => {
                    return Err(PathTrustError::IdentityUnavailable);
                }
                Err(_) => {
                    _verify_pinned_root(pinned_root)?;
                    errors.push(self::error(
                        ProjectDiscoveryErrorKind::ProjectGlob,
                        "Project source path is not accessible during selection.",
                        Some(&relative_path),
                    ));
                    continue;
                }
            };
            discovered.insert(relative_path, child.clone());
            if s_islnk(child_state.file_type) {
                continue;
            }
            if s_isdir(child_state.file_type) {
                let child_positions = reach.step(&positions, &name);
                if reach.may_select_below(&child_positions) {
                    stack.push((child, relative_parts, child_state, child_positions));
                }
            }
        }
    }
    Ok((discovered, errors))
}

type Validated = (
    Option<Arc<ProjectInput>>,
    Option<Arc<ProjectSelectedInputEntry>>,
    Vec<Arc<ProjectDiscoveryError>>,
);

fn rejected(kind: ProjectDiscoveryErrorKind, message: &str, relative_path: &PyStr) -> Validated {
    (None, None, vec![error(kind, message, Some(relative_path))])
}

/// py: `_project/source_selection.py:272`
pub fn _validate_selected_path(
    pinned_root: &ProjectPinnedRoot,
    relative_path: &PyStr,
    path: &Path,
    identities: &mut HashMap<ProjectPhysicalIdentity, PyStr>,
    position: i64,
) -> Result<Validated, PathTrustError> {
    use ProjectDiscoveryErrorKind as K;
    let Ok(module_identity) = ProjectModuleIdentity::new(relative_path) else {
        return Ok(rejected(
            K::ProjectPath,
            "Project source path must be a normalized relative path.",
            relative_path,
        ));
    };
    const UNREADABLE: &str = "Project source file does not exist or is not accessible.";
    let leaf = (|| {
        let logical_leaf_state = _lstat_state(path)?;
        let final_leaf_is_symlink = s_islnk(logical_leaf_state.file_type);
        let symlink_target = if final_leaf_is_symlink {
            Some(pyvalue::os::fsdecode(
                std::fs::read_link(path)
                    .map_err(PathTrustError::Os)?
                    .as_os_str(),
            ))
        } else {
            None
        };
        Ok((
            logical_leaf_state,
            final_leaf_is_symlink,
            symlink_target,
            realpath_strict(path)?,
        ))
    })();
    let (logical_leaf_state, final_leaf_is_symlink, symlink_target, resolved_path) = match leaf {
        Ok(leaf) => leaf,
        Err(PathTrustError::IdentityUnavailable) => {
            return Err(PathTrustError::IdentityUnavailable);
        }
        Err(_) => {
            _verify_pinned_root(pinned_root)?;
            return Ok(rejected(K::SourceRead, UNREADABLE, relative_path));
        }
    };
    if resolved_path
        .strip_prefix(&pinned_root.canonical_path)
        .is_err()
    {
        return Ok(rejected(
            K::ProjectPath,
            "Project source path escapes the project root.",
            relative_path,
        ));
    }
    let final_target_state = match _stat_state(&resolved_path) {
        Ok(state) => state,
        Err(PathTrustError::IdentityUnavailable) => {
            return Err(PathTrustError::IdentityUnavailable);
        }
        Err(_) => {
            _verify_pinned_root(pinned_root)?;
            return Ok(rejected(K::SourceRead, UNREADABLE, relative_path));
        }
    };
    if !s_isreg(final_target_state.file_type) {
        return Ok(rejected(
            K::SourceRead,
            "Project source path must resolve to a regular file.",
            relative_path,
        ));
    }
    let identity = final_target_state.physical_identity;
    if identities.contains_key(&identity) {
        return Ok(rejected(
            K::ProjectPath,
            "Project source path duplicates an already selected file.",
            relative_path,
        ));
    }
    identities.insert(identity, relative_path.clone());
    let input = Arc::new(ProjectInput {
        path: relative_path.clone(),
        status: _SELECTED_STATUS.to_owned(),
    });
    let entry = Arc::new(ProjectSelectedInputEntry {
        identity: Arc::new(module_identity),
        position,
        project_input: Arc::clone(&input),
        canonical_path: resolved_path,
        logical_leaf_state: Arc::new(logical_leaf_state),
        final_target_state: Arc::new(final_target_state),
        final_leaf_is_symlink,
        symlink_target,
    });
    Ok((Some(input), Some(entry), Vec::new()))
}

/// py: `_project/source_selection.py:400`
pub fn _matches_any(patterns: &[String], relative_path: &PyStr) -> bool {
    patterns
        .iter()
        .any(|pattern| _matches_path(pattern, relative_path))
}

/// py: `_project/source_selection.py:404`
pub fn _matches_path(pattern: &str, relative_path: &PyStr) -> bool {
    let parts: Vec<&str> = pattern.split('/').collect();
    _path_positions(
        &parts,
        &relative_path.split_ascii(b'/').collect::<Vec<_>>(),
        [0],
    )
    .contains(&parts.len())
}

/// py: `_project/source_selection.py:409`: `**` takes zero or more path parts that do not start
/// with a dot. `start` is `_sequence_positions`'s (Python's default `(0,)`).
pub fn _path_positions<'a>(
    pattern: &[&str],
    parts: impl IntoIterator<Item = &'a PyStr>,
    start: impl IntoIterator<Item = usize>,
) -> BTreeSet<usize> {
    _sequence_positions(
        pattern,
        parts,
        |token| *token == "**",
        |part| !part.starts_with("."),
        |token, part| _matches_segment(token, part),
        start,
    )
}

/// py: `_project/source_selection.py:420`
pub type _PatternPositions = Vec<BTreeSet<usize>>;

/// py: `_project/source_selection.py:423`: the include and exclude pattern positions a
/// directory's parts reach, advanced one part at a time as the walk descends.
///
/// An include pattern reaches below a directory when, having read its parts, the pattern still
/// has a part left. An exclude pattern covers it when only `**` parts are left, which take every
/// path below it whose parts do not start with a dot; it covers the directory unless a reaching
/// include pattern has a part left that starts with a dot, the one way to select such a path.
#[derive(Debug)]
pub struct _SelectionReach {
    pub patterns: Vec<Vec<String>>,
    pub includes: usize,
    /// Per pattern: the last part starting with a dot (-1 for none).
    pub last_dot: Vec<i64>,
    /// Per pattern: where its all-`**` tail begins.
    pub star_tail: Vec<usize>,
    pub start: _PatternPositions,
}
impl _SelectionReach {
    /// py: line 435
    pub fn new(include: &[String], exclude: &[String]) -> Self {
        let patterns: Vec<Vec<String>> = include
            .iter()
            .chain(exclude)
            .map(|pattern| pattern.split('/').map(str::to_owned).collect())
            .collect();
        let last_dot = patterns
            .iter()
            .map(|parts| {
                parts
                    .iter()
                    .rposition(|part| part.starts_with('.'))
                    .map_or(-1, |index| index as i64)
            })
            .collect();
        let star_tail = patterns
            .iter()
            .map(|parts| {
                (0..=parts.len())
                    .rev()
                    .find(|&index| index == 0 || parts[index - 1] != "**")
                    .unwrap_or(0)
            })
            .collect();
        let start = patterns
            .iter()
            .map(|parts| _path_positions(&borrowed(parts), [], [0]))
            .collect();
        Self {
            patterns,
            includes: include.len(),
            last_dot,
            star_tail,
            start,
        }
    }
    /// py: line 459
    pub fn step(&self, positions: &_PatternPositions, part: &PyStr) -> _PatternPositions {
        self.patterns
            .iter()
            .zip(positions)
            .map(|(parts, reachable)| {
                _path_positions(&borrowed(parts), [part], reachable.iter().copied())
            })
            .collect()
    }
    /// py: line 474
    pub fn may_select_below(&self, positions: &_PatternPositions) -> bool {
        let left: Vec<(usize, usize)> = positions
            .iter()
            .enumerate()
            .flat_map(|(pattern, reachable)| reachable.iter().map(move |&index| (pattern, index)))
            .filter(|&(pattern, index)| index < self.patterns[pattern].len())
            .collect();
        let mut includes = left
            .iter()
            .filter(|&&(pattern, _)| pattern < self.includes)
            .peekable();
        if includes.peek().is_none() {
            return false;
        }
        includes.any(|&(pattern, index)| index as i64 <= self.last_dot[pattern])
            || !left.iter().any(|&(pattern, index)| {
                pattern >= self.includes && index >= self.star_tail[pattern]
            })
    }
}

fn borrowed(parts: &[String]) -> Vec<&str> {
    parts.iter().map(String::as_str).collect()
}

/// py: `_project/source_selection.py:489`: `*` takes zero or more characters and `?` exactly one.
pub fn _matches_segment(pattern: &str, value: &PyStr) -> bool {
    if value.starts_with(".") && !pattern.starts_with('.') {
        return false;
    }
    let pattern: Vec<char> = pattern.chars().collect();
    _sequence_positions(
        &pattern,
        value.code_points(),
        |token| *token == '*',
        |_| true,
        |token, &point| *token == '?' || u32::from(*token) == point,
        [0],
    )
    .contains(&pattern.len())
}

/// py: `_project/source_selection.py:502`: the pattern positions reachable after reading `values`
/// from the `start` positions, where each star token matches zero or more values it takes and
/// every other token one value it takes; `values` match `pattern` when its end is reachable.
///
/// One pass over `values` keeps only the reachable pattern positions and stops once none is
/// left, so the stack depth stays fixed, a pattern without stars reads each value at most once,
/// and no match costs more than the product of the lengths.
pub fn _sequence_positions<T, V>(
    pattern: &[T],
    values: impl IntoIterator<Item = V>,
    is_star: impl Fn(&T) -> bool,
    star_takes: impl Fn(&V) -> bool,
    token_takes: impl Fn(&T, &V) -> bool,
    start: impl IntoIterator<Item = usize>,
) -> BTreeSet<usize> {
    let end = pattern.len();
    // A star may match no value, so the position after it is reachable too.
    let with_skipped_stars = |positions: Vec<usize>| {
        let mut reachable = BTreeSet::new();
        for mut index in positions {
            while reachable.insert(index) {
                if index == end || !is_star(&pattern[index]) {
                    break;
                }
                index += 1;
            }
        }
        reachable
    };
    // Each position: the values read so far leave pattern[position:] to match.
    let mut reachable = with_skipped_stars(start.into_iter().collect());
    for value in values {
        let mut stepped = Vec::new();
        for &index in &reachable {
            if index == end {
                continue;
            }
            if is_star(&pattern[index]) {
                if star_takes(&value) {
                    stepped.push(index);
                }
            } else if token_takes(&pattern[index], &value) {
                stepped.push(index + 1);
            }
        }
        if stepped.is_empty() {
            return BTreeSet::new();
        }
        reachable = with_skipped_stars(stepped);
    }
    reachable
}

/// py: `_project/source_selection.py:552`
pub fn _relative_path(parts: &[PyStr]) -> PyStr {
    PyStr::join("/", parts)
}

/// py: `_project/source_selection.py:556`
pub fn _optional_relative_path(parts: &[PyStr]) -> Option<PyStr> {
    (!parts.is_empty()).then(|| _relative_path(parts))
}

/// py: `_project/source_selection.py:562`
pub fn _root_error(
    message: &str,
    compilation_mode: ProjectCompilationMode,
) -> Arc<ProjectDiscoveryResult> {
    Arc::new(ProjectDiscoveryResult {
        root: None,
        config_path: None,
        inputs: Vec::new(),
        errors: vec![error(ProjectDiscoveryErrorKind::ProjectRoot, message, None)],
        compilation_mode,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
    })
}

/// py: `_project/source_selection.py:582`
pub fn _project_level_error(
    config_result: &ProjectConfigLoadResult,
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<&str>,
) -> Arc<ProjectDiscoveryResult> {
    Arc::new(ProjectDiscoveryResult {
        root: config_result.root.clone(),
        config_path: config_result.config_path.clone(),
        inputs: Vec::new(),
        errors: vec![error(kind, message, path.map(PyStr::from).as_ref())],
        compilation_mode: config_result
            .config
            .as_ref()
            .map_or(ProjectCompilationMode::LegacyFlat, |config| {
                config.compilation_mode
            }),
        modules: Vec::new(),
        pinned_root: config_result.pinned_root.clone(),
        selected_input_index: None,
    })
}
