//! Mirror of `pietto._project.path_trust` (`src/pietto/_project/path_trust.py`, 477 lines; Pietto 191f0eed).
//!
//! Private pinned-root and filesystem identity helpers. Descriptors are owned (`OwnedFd`,
//! `File`) and close on drop; Python's `os.close` calls are those drops.
//!
//! On Windows, `os.stat`/`os.lstat`/`os.fstat` identity (`st_dev`, `st_ino`) comes from the
//! opened handle's `GetFileInformationByHandle` facts; Pietto only compares identities, never
//! shows them.

#[cfg(unix)]
pub use std::os::fd::{AsFd as AsDescriptor, OwnedFd as OwnedDescriptor};
#[cfg(windows)]
pub use std::os::windows::io::{AsHandle as AsDescriptor, OwnedHandle as OwnedDescriptor};
use std::path::{Component, Path, PathBuf};

/// py: `_project/path_trust.py:16`: Windows reports path-based and descriptor-based `st_ctime`
/// as different facts, so ctime stays neutral there.
pub const _CTIME_IS_COMPARABLE: bool = !cfg!(windows);

#[cfg(unix)]
const S_IFMT: i64 = 0o170_000;
/// `stat.S_IFDIR`
pub const S_IFDIR: i64 = 0o040_000;
/// `stat.S_IFREG`
pub const S_IFREG: i64 = 0o100_000;
/// `stat.S_IFLNK`
pub const S_IFLNK: i64 = 0o120_000;

/// The exceptions `path_trust` raises, with their Python classes.
#[derive(Debug)]
pub enum PathTrustError {
    /// py: line 19, `ProjectIdentityUnavailableError(OSError)`.
    IdentityUnavailable,
    /// py: line 23, `ProjectRootChangedError(OSError)`.
    RootChanged,
    /// py: line 27, `ProjectSymbolicLinkTraversalError(OSError)`.
    SymbolicLinkTraversal,
    /// py: line 31, `ProjectOpenedFileChangedError(OSError)`.
    OpenedFileChanged { identity_changed: bool },
    /// `NotADirectoryError(message)` raised by this module.
    NotADirectory(&'static str),
    /// `OSError(message)` raised by this module.
    Message(&'static str),
    /// An `OSError` from the operating system; its errno picks the Python subclass.
    Os(std::io::Error),
    /// `ValueError` from `Path.relative_to` (a path outside the root), not an `OSError`.
    NotRelative,
}

impl PathTrustError {
    /// `error.errno`: set only for an operating-system error.
    #[must_use]
    pub fn errno(&self) -> Option<i32> {
        match self {
            Self::Os(error) => pyvalue::oserror::errno(error),
            _ => None,
        }
    }

    /// `isinstance(error, OSError)`.
    #[must_use]
    pub fn is_os_error(&self) -> bool {
        !matches!(self, Self::NotRelative)
    }

    /// `isinstance(error, PermissionError)` (`EACCES`, `EPERM`).
    #[must_use]
    pub fn is_permission_error(&self) -> bool {
        matches!(self.errno(), Some(e) if e == errno::EACCES || e == errno::EPERM)
    }

    /// `isinstance(error, FileNotFoundError)` (`ENOENT`).
    #[must_use]
    pub fn is_file_not_found(&self) -> bool {
        self.errno() == Some(errno::ENOENT)
    }

    /// `isinstance(error, NotADirectoryError)`.
    #[must_use]
    pub fn is_not_a_directory(&self) -> bool {
        matches!(self, Self::NotADirectory(_)) || self.errno() == Some(errno::ENOTDIR)
    }

    /// `str(exc)` of a module-raised exception; `None` for an operating-system error or a
    /// `relative_to` `ValueError`, whose texts name their paths.
    #[must_use]
    pub fn message(&self) -> Option<&'static str> {
        Some(match self {
            Self::IdentityUnavailable => "Project filesystem identity is unavailable.",
            Self::RootChanged => "Project root identity changed during project loading.",
            Self::SymbolicLinkTraversal => {
                "Project directory traversal must not use symbolic links."
            }
            Self::OpenedFileChanged { .. } => {
                "Project stored canonical file changed while being opened."
            }
            Self::NotADirectory(m) | Self::Message(m) => m,
            Self::Os(_) | Self::NotRelative => return None,
        })
    }

    /// `isinstance(error, (ProjectIdentityUnavailableError, ProjectRootChangedError))`.
    fn is_identity_or_root(&self) -> bool {
        matches!(self, Self::IdentityUnavailable | Self::RootChanged)
    }
}

impl From<std::io::Error> for PathTrustError {
    fn from(error: std::io::Error) -> Self {
        Self::Os(error)
    }
}

/// The errno values whose Python `OSError` subclasses callers test.
use pyvalue::oserror::codes as errno;

type Result<T> = std::result::Result<T, PathTrustError>;

/// py: `_project/path_trust.py:40`: private stable physical identity for one filesystem object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectPhysicalIdentity {
    pub device: u64,
    pub inode: u64,
}

impl ProjectPhysicalIdentity {
    /// py: line 46: reject unavailable identity values (`device < 0` cannot occur unsigned).
    pub fn new(device: u64, inode: u64) -> Result<Self> {
        if inode == 0 {
            return Err(PathTrustError::IdentityUnavailable);
        }
        Ok(Self { device, inode })
    }
}

/// py: `_project/path_trust.py:58`: private metadata consistency facts for one filesystem object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectFilesystemState {
    pub physical_identity: ProjectPhysicalIdentity,
    pub file_type: i64,
    pub size: i64,
    pub mtime_ns: i64,
    pub ctime_ns: i64,
}

/// py: `_project/path_trust.py:69`: one once-resolved private project-root trust context
/// (`display_path` is always `"."`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectPinnedRoot {
    pub display_path: String,
    pub invocation_path: PathBuf,
    pub canonical_path: PathBuf,
    pub physical_identity: ProjectPhysicalIdentity,
}

fn s_isdir(file_type: i64) -> bool {
    file_type == S_IFDIR
}

/// py: `_project/path_trust.py:88`: resolve the invocation root exactly once and pin its
/// physical identity.
pub fn _pin_project_root(root: &Path) -> Result<ProjectPinnedRoot> {
    // `Path(root)`: pathlib drops `.` parts, repeated and trailing separators; "" is ".".
    let root: PathBuf = if root.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        root.components().collect()
    };
    let invocation_path = std::path::absolute(&root)?;
    let canonical_path = realpath_strict(&root)?;
    let root_state = _stat_state(&canonical_path)?;
    if !s_isdir(root_state.file_type) {
        return Err(PathTrustError::NotADirectory(
            "Project root must be an existing directory.",
        ));
    }
    Ok(ProjectPinnedRoot {
        display_path: ".".to_owned(),
        invocation_path,
        canonical_path,
        physical_identity: root_state.physical_identity,
    })
}

/// py: `_project/path_trust.py:104`: require both invocation and canonical paths to retain the
/// pinned root.
pub fn _verify_pinned_root(pinned_root: &ProjectPinnedRoot) -> Result<()> {
    let states = _stat_state(&pinned_root.invocation_path)
        .and_then(|invocation| Ok([invocation, _stat_state(&pinned_root.canonical_path)?]));
    let states = match states {
        Ok(states) => states,
        Err(PathTrustError::IdentityUnavailable) => {
            return Err(PathTrustError::IdentityUnavailable);
        }
        Err(_) => return Err(PathTrustError::RootChanged),
    };
    for current_state in states {
        if !s_isdir(current_state.file_type)
            || current_state.physical_identity != pinned_root.physical_identity
        {
            return Err(PathTrustError::RootChanged);
        }
    }
    Ok(())
}

/// py: `_project/path_trust.py:130`: a Windows name-surrogate reparse tag.
pub const _NAME_SURROGATE_REPARSE_TAG: u32 = 0x2000_0000;

#[cfg(unix)]
#[allow(clippy::unnecessary_cast, clippy::useless_conversion)] // stat field widths differ by platform
fn state_of(stat: &rustix::fs::Stat) -> Result<ProjectFilesystemState> {
    let ns = |sec: i64, nsec: i64| sec * 1_000_000_000 + nsec;
    Ok(ProjectFilesystemState {
        physical_identity: ProjectPhysicalIdentity::new(stat.st_dev as u64, stat.st_ino as u64)?,
        file_type: i64::from(stat.st_mode) & S_IFMT,
        size: stat.st_size as i64,
        mtime_ns: ns(stat.st_mtime as i64, stat.st_mtime_nsec as i64),
        ctime_ns: if _CTIME_IS_COMPARABLE {
            ns(stat.st_ctime as i64, stat.st_ctime_nsec as i64)
        } else {
            0
        },
    })
}

#[cfg(unix)]
fn os(error: rustix::io::Errno) -> PathTrustError {
    PathTrustError::Os(std::io::Error::from_raw_os_error(error.raw_os_error()))
}

/// py: `_project/path_trust.py:133`: no-follow metadata consistency facts for one path.
pub fn _lstat_state(path: &Path) -> Result<ProjectFilesystemState> {
    #[cfg(unix)]
    return state_of(&rustix::fs::lstat(path).map_err(os)?);
    // Name-surrogate reparse points (symbolic links, junctions) are `S_IFLNK`, which is
    // `FileType::is_symlink` on Windows.
    #[cfg(windows)]
    return windows_stat::path_state(path, false);
}

/// py: `_project/path_trust.py:143`: followed metadata consistency facts for one path.
pub fn _stat_state(path: &Path) -> Result<ProjectFilesystemState> {
    #[cfg(unix)]
    return state_of(&rustix::fs::stat(path).map_err(os)?);
    #[cfg(windows)]
    return windows_stat::path_state(path, true);
}

/// py: `_project/path_trust.py:149`: metadata consistency facts for one opened descriptor.
pub fn _fstat_state(file_descriptor: impl AsDescriptor) -> Result<ProjectFilesystemState> {
    #[cfg(unix)]
    return state_of(&rustix::fs::fstat(file_descriptor).map_err(os)?);
    #[cfg(windows)]
    return windows_stat::handle_state(&std::fs::File::from(
        file_descriptor.as_handle().try_clone_to_owned()?,
    ));
}

/// `os.stat` facts on Windows, from an opened handle.
#[cfg(windows)]
mod windows_stat {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::Path;

    use super::{
        ProjectFilesystemState, ProjectPhysicalIdentity, Result, S_IFDIR, S_IFLNK, S_IFREG,
    };

    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    /// 1601-01-01 (the `FILETIME` epoch) to 1970-01-01, in 100 ns ticks.
    const EPOCH_TICKS: i64 = 116_444_736_000_000_000;

    /// `os.stat(path, follow_symlinks=follow)`: CPython opens the path for its attributes; with
    /// `follow_symlinks=False` it still traverses a reparse point that is no name surrogate.
    pub(super) fn path_state(path: &Path, follow: bool) -> Result<ProjectFilesystemState> {
        let open = |flags: u32| {
            std::fs::OpenOptions::new()
                .access_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | flags)
                .open(path)
        };
        let mut file = open(if follow {
            0
        } else {
            FILE_FLAG_OPEN_REPARSE_POINT
        })?;
        if !follow {
            let metadata = file.metadata()?;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                && !metadata.file_type().is_symlink()
            {
                file = open(0)?;
            }
        }
        handle_state(&file)
    }

    /// `os.fstat(fd)`: `st_dev` and `st_ino` from `GetFileInformationByHandle`, `st_mtime_ns`
    /// from the last write `FILETIME`; ctime stays neutral (`_CTIME_IS_COMPARABLE`).
    #[allow(clippy::cast_possible_wrap)] // sizes and FILETIMEs are below 2**63
    pub(super) fn handle_state(file: &std::fs::File) -> Result<ProjectFilesystemState> {
        let metadata = file.metadata()?;
        let information = winapi_util::file::information(file)?;
        let file_type = if metadata.file_type().is_symlink() {
            S_IFLNK
        } else if metadata.is_dir() {
            S_IFDIR
        } else {
            S_IFREG
        };
        Ok(ProjectFilesystemState {
            physical_identity: ProjectPhysicalIdentity::new(
                information.volume_serial_number(),
                information.file_index(),
            )?,
            file_type,
            size: metadata.file_size() as i64,
            mtime_ns: (metadata.last_write_time() as i64 - EPOCH_TICKS) * 100,
            ctime_ns: 0,
        })
    }
}

/// The parts of `path.relative_to(root)`; `None` when `path` is not beneath `root` (Python's
/// `ValueError`).
fn relative_parts<'a>(path: &'a Path, root: &Path) -> Option<Vec<&'a std::ffi::OsStr>> {
    let relative = path.strip_prefix(root).ok()?;
    Some(
        relative
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(Component::as_os_str)
            .collect(),
    )
}

fn escapes(parts: &[&std::ffi::OsStr]) -> bool {
    parts.iter().any(|p| *p == "..")
}

/// `except (ProjectIdentityUnavailableError, ProjectRootChangedError): raise; except OSError:
/// _verify_pinned_root(pinned_root); raise` around `body` (a verify failure replaces the error).
fn verify_on_error<T>(pinned_root: &ProjectPinnedRoot, body: Result<T>) -> Result<T> {
    match body {
        Err(error) if error.is_os_error() && !error.is_identity_or_root() => {
            _verify_pinned_root(pinned_root)?;
            Err(error)
        }
        other => other,
    }
}

/// `_lstat_state(path)` under `except ProjectIdentityUnavailableError: raise; except OSError:
/// _verify_pinned_root(pinned_root); raise`.
fn lstat_verified(pinned_root: &ProjectPinnedRoot, path: &Path) -> Result<ProjectFilesystemState> {
    match _lstat_state(path) {
        Err(PathTrustError::IdentityUnavailable) => Err(PathTrustError::IdentityUnavailable),
        Err(error) => {
            _verify_pinned_root(pinned_root)?;
            Err(error)
        }
        ok => ok,
    }
}

/// py: `_project/path_trust.py:170`: capture one unchanged no-symlink directory beneath a pinned
/// root.
pub fn _capture_pinned_directory_state(
    pinned_root: &ProjectPinnedRoot,
    path: &Path,
) -> Result<ProjectFilesystemState> {
    const ESCAPES: &str = "Project directory path escapes the pinned root.";
    _verify_pinned_root(pinned_root)?;
    let components = relative_parts(path, &pinned_root.canonical_path)
        .ok_or(PathTrustError::Message(ESCAPES))?;
    if escapes(&components) {
        return Err(PathTrustError::Message(ESCAPES));
    }
    let components = if components.is_empty() {
        vec![std::ffi::OsStr::new(".")]
    } else {
        components
    };

    let mut inspected: Vec<(PathBuf, ProjectFilesystemState)> = Vec::new();
    let mut current_path = pinned_root.canonical_path.clone();
    for component in components {
        if component != "." {
            current_path.push(component);
        }
        let current_state = lstat_verified(pinned_root, &current_path)?;
        if current_state.file_type == S_IFLNK {
            _verify_pinned_root(pinned_root)?;
            if current_path == pinned_root.canonical_path {
                return Err(PathTrustError::RootChanged);
            }
            return Err(PathTrustError::SymbolicLinkTraversal);
        }
        if !s_isdir(current_state.file_type) {
            _verify_pinned_root(pinned_root)?;
            return Err(PathTrustError::NotADirectory(
                "Project stored canonical path must remain a directory.",
            ));
        }
        if current_path == pinned_root.canonical_path
            && current_state.physical_identity != pinned_root.physical_identity
        {
            return Err(PathTrustError::RootChanged);
        }
        inspected.push((current_path.clone(), current_state));
    }

    let opened = (|| {
        let opened_state = if _supports_directory_relative_open() {
            _fstat_state(_open_pinned_directory(pinned_root, path)?)?
        } else {
            _stat_state(path)?
        };
        if !s_isdir(opened_state.file_type)
            || Some(&opened_state) != inspected.last().map(|(_, s)| s)
        {
            _verify_pinned_root(pinned_root)?;
            return Err(PathTrustError::Message(
                "Project directory changed while being located.",
            ));
        }
        Ok(opened_state)
    })();
    let opened_state = verify_on_error(pinned_root, opened)?;

    for (inspected_path, inspected_state) in &inspected {
        let final_state = lstat_verified(pinned_root, inspected_path)?;
        if final_state != *inspected_state {
            _verify_pinned_root(pinned_root)?;
            return Err(PathTrustError::Message(
                "Project directory changed while being located.",
            ));
        }
    }
    _verify_pinned_root(pinned_root)?;
    Ok(opened_state)
}

#[cfg(unix)]
fn directory_flags() -> rustix::fs::OFlags {
    use rustix::fs::OFlags;
    OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::NONBLOCK
}

#[cfg(unix)]
fn open_at(
    directory: &OwnedDescriptor,
    name: &std::ffi::OsStr,
    flags: rustix::fs::OFlags,
) -> Result<OwnedDescriptor> {
    rustix::fs::openat(directory, name, flags, rustix::fs::Mode::empty()).map_err(os)
}

/// Open the pinned root (`os.open(canonical_path, directory_flags)`, whose failure verifies the
/// root first), then walk `parents` beneath it, each a directory, and open `leaf` (if any) with
/// `leaf_flags`. A transient descriptor closes as soon as the next one is open.
#[cfg(unix)]
fn open_beneath(
    pinned_root: &ProjectPinnedRoot,
    parents: &[&std::ffi::OsStr],
    parent_message: &'static str,
    leaf: Option<(&std::ffi::OsStr, rustix::fs::OFlags)>,
) -> Result<OwnedDescriptor> {
    let root = match rustix::fs::open(
        &pinned_root.canonical_path,
        directory_flags(),
        rustix::fs::Mode::empty(),
    ) {
        Ok(root) => root,
        Err(error) => {
            _verify_pinned_root(pinned_root)?;
            return Err(os(error));
        }
    };
    let walked = (|| {
        let root_state = _fstat_state(&root)?;
        if !s_isdir(root_state.file_type)
            || root_state.physical_identity != pinned_root.physical_identity
        {
            return Err(PathTrustError::RootChanged);
        }
        let mut last = root;
        for component in parents {
            // shortcut: a transient descriptor's close error is dropped (Python re-raises the
            // first one); upgrade if a close failure ever reaches a corpus cell.
            last = open_at(&last, component, directory_flags())?;
            if !s_isdir(_fstat_state(&last)?.file_type) {
                return Err(PathTrustError::Message(parent_message));
            }
        }
        match leaf {
            Some((name, flags)) => open_at(&last, name, flags),
            None => Ok(last),
        }
    })();
    let descriptor = verify_on_error(pinned_root, walked)?;
    _verify_pinned_root(pinned_root)?;
    Ok(descriptor)
}

/// py: `_project/path_trust.py:255`: open one no-symlink directory at or beneath a verified
/// pinned root.
pub fn _open_pinned_directory(
    pinned_root: &ProjectPinnedRoot,
    path: &Path,
) -> Result<OwnedDescriptor> {
    const ESCAPES: &str = "Project directory path escapes the pinned root.";
    if !_supports_directory_relative_open() {
        return Err(PathTrustError::Message(
            "Directory-relative opening is unavailable.",
        ));
    }
    _verify_pinned_root(pinned_root)?;
    let parts = relative_parts(path, &pinned_root.canonical_path)
        .ok_or(PathTrustError::Message(ESCAPES))?;
    if escapes(&parts) {
        return Err(PathTrustError::Message(ESCAPES));
    }
    #[cfg(unix)]
    return open_beneath(
        pinned_root,
        &parts,
        "Project stored canonical path must remain a directory.",
        None,
    );
    #[cfg(not(unix))]
    unreachable!("directory-relative opening is unix-only")
}

/// py: `_project/path_trust.py:324`: open one stored canonical path beneath a verified pinned
/// root, as a file.
pub fn _open_pinned_file(pinned_root: &ProjectPinnedRoot, path: &Path) -> Result<std::fs::File> {
    const ESCAPES: &str = "Project stored canonical path escapes the pinned root.";
    _verify_pinned_root(pinned_root)?;
    let parts =
        relative_parts(path, &pinned_root.canonical_path).ok_or(PathTrustError::NotRelative)?;
    let Some((leaf, parents)) = parts.split_last().filter(|_| !escapes(&parts)) else {
        return Err(PathTrustError::Message(ESCAPES));
    };
    #[cfg(unix)]
    if _supports_directory_relative_open() {
        use rustix::fs::OFlags;
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let message = "Project stored canonical parent must remain a directory.";
        return open_beneath(pinned_root, parents, message, Some((leaf, flags)))
            .map(std::fs::File::from);
    }
    let _ = (leaf, parents);
    open_file_by_path(pinned_root, path)
}

/// py: `_project/path_trust.py:398-454`: the path-based route of platforms without
/// directory-relative opening.
fn open_file_by_path(pinned_root: &ProjectPinnedRoot, path: &Path) -> Result<std::fs::File> {
    let parent = path.parent().unwrap_or(path);
    let parent_state = _capture_pinned_directory_state(pinned_root, parent)?;
    let inspected_state = lstat_verified(pinned_root, path)?;
    if inspected_state.file_type != S_IFREG {
        _verify_pinned_root(pinned_root)?;
        return Err(PathTrustError::Message(
            "Project stored canonical path must remain a regular file.",
        ));
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            _verify_pinned_root(pinned_root)?;
            return Err(error.into());
        }
    };
    let opened_state = _fstat_state(&file)?;
    let final_inspected_state = lstat_verified(pinned_root, path)?;
    _verify_pinned_root(pinned_root)?;
    if opened_state.file_type != S_IFREG
        || opened_state != inspected_state
        || final_inspected_state != inspected_state
    {
        return Err(PathTrustError::OpenedFileChanged {
            identity_changed: opened_state.physical_identity != inspected_state.physical_identity
                || final_inspected_state.physical_identity != inspected_state.physical_identity,
        });
    }
    let final_parent_state = _capture_pinned_directory_state(pinned_root, parent)?;
    if final_parent_state.physical_identity != parent_state.physical_identity {
        return Err(PathTrustError::OpenedFileChanged {
            identity_changed: true,
        });
    }
    Ok(file)
}

/// py: `_project/path_trust.py:470`: whether the platform exposes the stronger private open
/// contract (`os.open in os.supports_dir_fd` with `O_DIRECTORY` and `O_NOFOLLOW`).
#[must_use]
pub const fn _supports_directory_relative_open() -> bool {
    cfg!(unix)
}

/// `Path.resolve(strict=True)`: `os.path.realpath(path, strict=True)` exactly as CPython 3.13.13's `posixpath` walks it:
/// lexical `..` after each resolved part, real loop detection, and `ENOTDIR` for a non-directory
/// with parts left.
#[cfg(unix)]
pub fn realpath_strict(filename: &Path) -> Result<PathBuf> {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    enum Part {
        Name(Vec<u8>),
        Resolved(Vec<u8>),
    }
    let bytes = filename.as_os_str().as_bytes();
    let mut rest: Vec<Part> = bytes
        .split(|&b| b == b'/')
        .rev()
        .map(|p| Part::Name(p.to_vec()))
        .collect();
    let mut part_count = rest.len();
    let mut path: Vec<u8> = if bytes.starts_with(b"/") {
        b"/".to_vec()
    } else {
        std::env::current_dir()?.into_os_string().into_vec()
    };
    let mut seen: HashMap<Vec<u8>, Option<Vec<u8>>> = HashMap::new();
    let as_path = |p: &[u8]| PathBuf::from(OsString::from_vec(p.to_vec()));
    while part_count > 0 {
        let name = match rest.pop() {
            Some(Part::Name(name)) => name,
            Some(Part::Resolved(link)) => {
                seen.insert(link, Some(path.clone()));
                continue;
            }
            None => break,
        };
        part_count -= 1;
        if name.is_empty() || name == b"." {
            continue;
        }
        if name == b".." {
            let cut = path.iter().rposition(|&b| b == b'/').unwrap_or(0);
            path.truncate(cut);
            if path.is_empty() {
                path.push(b'/');
            }
            continue;
        }
        let mut newpath = path.clone();
        if newpath != b"/" {
            newpath.push(b'/');
        }
        newpath.extend_from_slice(&name);
        let mode = i64::from(
            rustix::fs::lstat(as_path(&newpath).as_path())
                .map_err(os)?
                .st_mode,
        ) & S_IFMT;
        if mode != S_IFLNK {
            if part_count > 0 && mode != S_IFDIR {
                return Err(PathTrustError::Os(std::io::Error::from_raw_os_error(
                    errno::ENOTDIR,
                )));
            }
            path = newpath;
            continue;
        }
        if let Some(resolved) = seen.get(&newpath) {
            if let Some(resolved) = resolved {
                path = resolved.clone();
                continue;
            }
            // An unresolved link seen again is a loop: `os.stat` raises ELOOP.
            rustix::fs::stat(as_path(&newpath).as_path()).map_err(os)?;
            path = newpath;
            continue;
        }
        let target = std::fs::read_link(as_path(&newpath))?
            .into_os_string()
            .into_vec();
        if target.starts_with(b"/") {
            path = b"/".to_vec();
        }
        seen.insert(newpath.clone(), None);
        rest.push(Part::Resolved(newpath));
        let parts: Vec<Part> = target
            .split(|&b| b == b'/')
            .rev()
            .map(|p| Part::Name(p.to_vec()))
            .collect();
        part_count += parts.len();
        rest.extend(parts);
    }
    Ok(as_path(&path))
}

/// `Path.resolve(strict=True)`: `ntpath.realpath(path, strict=True)`, the final path name
/// (`std::fs::canonicalize`, `GetFinalPathNameByHandleW`) with the `\\?\` prefix it adds dropped
/// when the input had none and the shorter path names the same final path.
#[cfg(windows)]
pub fn realpath_strict(filename: &Path) -> Result<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let wide = |path: &Path| path.as_os_str().encode_wide().collect::<Vec<u16>>();
    let text = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let (prefix, unc_prefix) = (text(r"\\?\"), text(r"\\?\UNC\"));
    // `normcase(normpath(path)) == 'nul'` (bpo-38081) is the NUL device before any lookup.
    let normalized = filename
        .to_str()
        .map(|name| pyvalue::path::ntpath_normpath(&pyvalue::PyStr::from(name)));
    if normalized.is_some_and(|name| {
        name.as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("nul"))
    }) {
        return Ok(PathBuf::from(r"\\.\NUL"));
    }
    if wide(filename).starts_with(&prefix) {
        return Ok(std::fs::canonicalize(filename)?);
    }
    let path = std::fs::canonicalize(filename)?;
    let final_name = wide(&path);
    let stripped = if let Some(rest) = final_name.strip_prefix(unc_prefix.as_slice()) {
        [text(r"\\").as_slice(), rest].concat()
    } else if let Some(rest) = final_name.strip_prefix(prefix.as_slice()) {
        rest.to_vec()
    } else {
        return Ok(path);
    };
    let spath = PathBuf::from(OsString::from_wide(&stripped));
    // A failure keeps the prefixed name: strict mode's `initial_winerror` is 0.
    Ok(match std::fs::canonicalize(&spath) {
        Ok(again) if again == path => spath,
        _ => path,
    })
}
