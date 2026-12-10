//! Mirror of `pietto._batch_output` (`src/pietto/_batch_output.py`, 557 lines; Pietto 191f0eed).
//!
//! Batch directory publication that never replaces an existing name. Linux pins every directory
//! by descriptor. Windows writes by path ([`_publish_by_path`]) into new owner-only directories
//! that it holds open without delete sharing, so they cannot be renamed or removed while it
//! writes; their ancestors are resolved by path.
//!
//! Python's `OSError` is [`std::io::Error`]; `UnsupportedPlatform` is an `io::Error` whose inner
//! error is [`UnsupportedPlatform`] (test with [`is_unsupported_platform`]).
//!
//! The Windows calls that std has no safe form of (`_remove_directory`'s
//! `SetFileInformationByHandle`, `os.rename`'s non-replacing `MoveFileExW`, `os.mkdir`'s
//! owner-only DACL) are `pietto-winfs`'s (lead ruling R-W9-31).
#![allow(clippy::unnecessary_cast, clippy::useless_conversion)] // stat field widths differ by platform

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use pietto_argparse::Version;

/// py: `_batch_output.py:24` — an `OSError` subclass: safe batch output is unavailable here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedPlatform(pub String);

impl std::fmt::Display for UnsupportedPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UnsupportedPlatform {}

fn unsupported(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        UnsupportedPlatform(message.to_owned()),
    )
}

/// `except UnsupportedPlatform`.
pub fn is_unsupported_platform(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<UnsupportedPlatform>())
}

/// py: `_batch_output.py:28` — from CPython 3.12.4 `os.mkdir(path, 0o700)` gives a Windows
/// directory an owner-only protected DACL ([`pietto_winfs::mkdir_owner_only`] here); `python`
/// is the running interpreter's `sys.version_info`, so Windows refuses below 3.12.4 as Python
/// does (w84 paths-4).
pub fn supported(python: Version) -> bool {
    #[cfg(feature = "forge-hooks")]
    if crate::forge_hooks::UNSUPPORTED.get() {
        return false;
    }
    (cfg!(windows) && python >= Version(3, 12, 4)) || _descriptors_supported()
}

/// py: `_batch_output.py:35` — Linux with `/proc/self/fd` (the flags and `dir_fd` functions
/// Python asks for are all there on Linux).
pub fn _descriptors_supported() -> bool {
    cfg!(target_os = "linux") && Path::new("/proc/self/fd").is_dir()
}

/// py: `_batch_output.py:259` — publish `manifest.json` and `artifacts/NNNNNN.json` under a new
/// directory `output`; the installed and checked manifest is the completion point. On failure
/// only what is still provably ours is removed.
///
/// # Errors
/// `UnsupportedPlatform` where safe batch output is unavailable; any other `OSError`.
pub fn publish(
    output: &Path,
    artifacts: &[Vec<u8>],
    manifest: &[u8],
    inputs_current: &dyn Fn() -> bool,
) -> io::Result<()> {
    // `os.rename` raises FileExistsError on Windows instead of replacing.
    #[cfg(windows)]
    return _publish_by_path(
        output,
        artifacts,
        manifest,
        inputs_current,
        &windows::_pin_directory,
        &pietto_winfs::rename,
        &windows::_remove_directory,
    );
    #[cfg_attr(windows, allow(unreachable_code))]
    if !_descriptors_supported() {
        return Err(unsupported("safe batch directory output unavailable"));
    }
    #[cfg(target_os = "linux")]
    {
        linux::publish(output, artifacts, manifest, inputs_current)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (output, artifacts, manifest, inputs_current);
        Err(unsupported("safe batch directory output unavailable"))
    }
}

/// `stat.FILE_ATTRIBUTE_REPARSE_POINT`.
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// The `os.stat_result` fields the path writer reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathState {
    /// `stat.S_ISDIR(st_mode)`.
    pub directory: bool,
    /// `stat.S_ISREG(st_mode)`.
    pub regular: bool,
    /// `st_file_attributes` (Windows; 0 elsewhere, as `getattr(state, ..., 0)`).
    pub file_attributes: u32,
    pub st_dev: u64,
    /// 128 bits: Windows CPython reports `FILE_ID_INFO`'s file id.
    pub st_ino: u128,
    pub st_nlink: u64,
    pub st_size: u64,
    pub st_mtime_ns: i128,
}

impl PathState {
    /// py: `_batch_output.py:60` (`_identity`).
    pub fn identity(&self) -> (u64, u128) {
        (self.st_dev, self.st_ino)
    }
}

/// `os.stat`, `os.lstat` and `os.fstat` as the path writer reads them.
pub mod os_stat {
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use super::PathState;

    /// `os.lstat(path)`.
    ///
    /// # Errors
    /// Its `OSError`.
    pub fn lstat(path: &Path) -> io::Result<PathState> {
        imp::path(path, false)
    }

    /// `os.stat(path)`.
    ///
    /// # Errors
    /// Its `OSError`.
    pub fn stat(path: &Path) -> io::Result<PathState> {
        imp::path(path, true)
    }

    /// `os.fstat(descriptor)`.
    ///
    /// # Errors
    /// Its `OSError`.
    pub fn fstat(file: &File) -> io::Result<PathState> {
        imp::handle(file)
    }

    #[cfg(unix)]
    mod imp {
        use std::fs::{File, Metadata};
        use std::io;
        use std::os::unix::fs::MetadataExt;
        use std::path::Path;

        use super::PathState;

        fn state(metadata: &Metadata) -> PathState {
            PathState {
                directory: metadata.file_type().is_dir(),
                regular: metadata.file_type().is_file(),
                file_attributes: 0,
                st_dev: metadata.dev(),
                st_ino: u128::from(metadata.ino()),
                st_nlink: metadata.nlink(),
                st_size: metadata.size(),
                st_mtime_ns: i128::from(metadata.mtime()) * 1_000_000_000
                    + i128::from(metadata.mtime_nsec()),
            }
        }

        pub(super) fn path(path: &Path, follow: bool) -> io::Result<PathState> {
            Ok(state(&if follow {
                std::fs::metadata(path)?
            } else {
                std::fs::symlink_metadata(path)?
            }))
        }

        pub(super) fn handle(file: &File) -> io::Result<PathState> {
            Ok(state(&file.metadata()?))
        }
    }

    /// CPython's own `os.stat` ([`pietto_winfs::stat`]): std's Windows file type has no device
    /// kind and counts a junction (a directory to CPython) as a symbolic link.
    #[cfg(windows)]
    mod imp {
        use std::fs::File;
        use std::io;
        use std::path::Path;

        use super::PathState;

        fn state(stat: &pietto_winfs::Stat) -> PathState {
            PathState {
                directory: stat.file_type == pietto_winfs::S_IFDIR,
                regular: stat.file_type == pietto_winfs::S_IFREG,
                file_attributes: stat.st_file_attributes,
                st_dev: stat.st_dev,
                st_ino: stat.st_ino,
                st_nlink: stat.st_nlink,
                st_size: stat.st_size,
                st_mtime_ns: stat.st_mtime_ns,
            }
        }

        pub(super) fn path(path: &Path, follow: bool) -> io::Result<PathState> {
            pietto_winfs::stat(path, follow).map(|stat| state(&stat))
        }

        pub(super) fn handle(file: &File) -> io::Result<PathState> {
            pietto_winfs::fstat(file).map(|stat| state(&stat))
        }
    }
}

/// py: `_batch_output.py:418`
pub fn _plain_directory(state: &PathState) -> bool {
    state.directory && state.file_attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

/// `(st_dev, st_ino, st_size, st_mtime_ns)`.
pub type PathFileIdentity = (u64, u128, u64, i128);

/// py: `_batch_output.py:425` — Windows ctime differs between path and descriptor stat, and a
/// written file's modification time can change when it is closed: take it by path.
pub fn _path_file_identity(state: &PathState) -> PathFileIdentity {
    (state.st_dev, state.st_ino, state.st_size, state.st_mtime_ns)
}

/// `OSError(message)`: no errno.
fn os_error(message: &str) -> io::Error {
    io::Error::other(message.to_owned())
}

/// py: `_batch_output.py:431`
///
/// # Errors
/// `OSError` when `path` is not a regular file with one link, or cannot be read.
pub fn _installed_file(path: &Path) -> io::Result<PathFileIdentity> {
    #[cfg(feature = "forge-hooks")]
    crate::forge_hooks::point("installed_file", path)?;
    let state = os_stat::lstat(path)?;
    if !state.regular || state.st_nlink != 1 {
        return Err(os_error("batch file identity changed"));
    }
    Ok(_path_file_identity(&state))
}

/// `open(path, mode)` for `"rb"` and `"xb"`: the C runtime shares reading and writing but not
/// deletion on Windows.
fn open_file(path: &Path, create: bool) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    if create {
        options.write(true).create_new(true);
    } else {
        options.read(true);
    }
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0x0001 | 0x0002);
    options.open(path)
}

/// py: `_batch_output.py:438`
///
/// # Errors
/// `OSError` when `path` cannot be read or is no longer a regular file with one link.
pub fn _matches_path(path: &Path, identity: &PathFileIdentity, data: &[u8]) -> io::Result<bool> {
    use std::io::Read;
    if _installed_file(path)? != *identity {
        return Ok(false);
    }
    {
        let handle = open_file(path, false)?;
        if os_stat::fstat(&handle)?.identity() != (identity.0, identity.1) {
            return Ok(false);
        }
        let mut read = Vec::with_capacity(data.len() + 1);
        handle.take(data.len() as u64 + 1).read_to_end(&mut read)?;
        if read != data {
            return Ok(false);
        }
    }
    Ok(_installed_file(path)? == *identity)
}

/// `os.mkdir(path, 0o700)`: from CPython 3.12.4 an owner-only protected DACL on Windows.
fn mkdir_owner_only(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(windows)]
    {
        pietto_winfs::mkdir_owner_only(path)
    }
}

/// `Path.parent` (the parent of `a` is `.`).
fn path_parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
        Some(parent) => parent,
        None => path,
    }
}

/// `pin(path)`: a handle that keeps `path`'s directory (Windows: from being renamed or removed).
pub type Pin<'a> = &'a dyn Fn(&Path) -> io::Result<File>;
/// `rename(source, target)`, which must refuse an existing target.
pub type Rename<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;
/// `remove(path, identity)`: remove the empty directory at `path` only while it is `identity`.
pub type Remove<'a> = &'a dyn Fn(&Path, (u64, u128)) -> io::Result<()>;

/// py: `_batch_output.py:346` — the Windows pin and checked removal.
#[cfg(windows)]
pub mod windows {
    use std::fs::File;
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;

    use super::{_plain_directory, os_error, os_stat};

    const FILE_LIST_DIRECTORY: u32 = 0x0001;
    const FILE_READ_ATTRIBUTES: u32 = 0x0080;
    const DELETE: u32 = 0x0001_0000;
    const FILE_SHARE_READ: u32 = 0x0001;
    const FILE_SHARE_WRITE: u32 = 0x0002;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    /// py: `_batch_output.py:369` — a handle of `path` itself, never of a reparse point's
    /// target. It shares reading and writing but not deletion, so while it is open nobody can
    /// rename or remove the directory; its list or delete right makes it take part in that
    /// sharing check.
    ///
    /// # Errors
    /// `CreateFileW`'s `OSError`.
    pub fn _open_directory(path: &Path, access: u32) -> io::Result<File> {
        std::fs::OpenOptions::new()
            .access_mode(access | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    /// py: `_batch_output.py:394`
    ///
    /// # Errors
    /// `CreateFileW`'s `OSError`.
    pub fn _pin_directory(path: &Path) -> io::Result<File> {
        _open_directory(path, FILE_LIST_DIRECTORY)
    }

    /// py: `_batch_output.py:397` — remove the empty directory at `path` only while it is
    /// `identity`. The removal goes through the handle whose identity was checked, so a
    /// directory put in its place is never removed.
    ///
    /// # Errors
    /// `OSError` when it cannot be opened, is no longer ours, or cannot be removed.
    pub fn _remove_directory(path: &Path, identity: (u64, u128)) -> io::Result<()> {
        let descriptor = _open_directory(path, DELETE)?;
        let state = os_stat::fstat(&descriptor)?;
        if !_plain_directory(&state) || state.identity() != identity {
            return Err(os_error("batch directory changed"));
        }
        // FILE_DISPOSITION_INFO: removed on close.
        pietto_winfs::delete_on_close(&descriptor)
    }
}

/// A held directory: its path, its pin and, once checked, its identity.
type Held = (PathBuf, File, Option<(u64, u128)>);

/// py: `_batch_output.py:450` — publish by path; `rename` must refuse an existing target.
///
/// Each new owner-only directory is held by `pin` and checked against its path before every
/// step. Each file is created exclusively under a temporary name, checked again, renamed into
/// place and checked there; the manifest is renamed last. On failure only paths whose identity
/// is still ours are removed, a directory by `remove` once its handle is closed.
///
/// # Errors
/// Any `OSError` (or what `pin`, `rename` or `remove` raise).
#[allow(clippy::too_many_lines)] // one Python function with its nested closures
pub fn _publish_by_path(
    output: &Path,
    artifacts: &[Vec<u8>],
    manifest: &[u8],
    inputs_current: &dyn Fn() -> bool,
    pin: Pin<'_>,
    rename: Rename<'_>,
    remove: Remove<'_>,
) -> io::Result<()> {
    use std::cell::RefCell;
    use std::io::Write;

    let output_parent = path_parent(output);
    let parent = os_stat::stat(output_parent)?.identity();
    let held: RefCell<Vec<Held>> = RefCell::new(Vec::new());
    let mut temporary: Vec<(PathBuf, (u64, u128))> = Vec::new();
    let mut created: Vec<(PathBuf, PathFileIdentity, &[u8])> = Vec::new();

    let new_directory = |path: &Path| -> io::Result<()> {
        mkdir_owner_only(path)?;
        let descriptor = pin(path)?;
        let mut held = held.borrow_mut();
        held.push((path.to_owned(), descriptor, None));
        let state = os_stat::fstat(&held.last().expect("just held").1)?;
        let named = os_stat::lstat(path)?;
        if !_plain_directory(&state)
            || !_plain_directory(&named)
            || named.identity() != state.identity()
        {
            return Err(os_error("created directory identity changed"));
        }
        held.last_mut().expect("just held").2 = Some(state.identity());
        Ok(())
    };

    let namespace_current = || -> io::Result<()> {
        if os_stat::stat(output_parent)?.identity() != parent {
            return Err(os_error("batch directory parent changed"));
        }
        for (path, _descriptor, identity) in held.borrow().iter() {
            let state = os_stat::lstat(path)?;
            if !_plain_directory(&state) || Some(state.identity()) != *identity {
                return Err(os_error("batch directory namespace changed"));
            }
        }
        Ok(())
    };

    let write_new = |temporary: &mut Vec<(PathBuf, (u64, u128))>,
                     path: &Path,
                     data: &[u8],
                     before_install: &dyn Fn() -> io::Result<()>|
     -> io::Result<PathFileIdentity> {
        let staged = path_parent(path).join(format!(
            ".pietto-{}.tmp",
            crate::_output_file::token_hex(4)?
        ));
        let opened;
        {
            let mut handle = open_file(&staged, true)?;
            opened = os_stat::fstat(&handle)?.identity();
            temporary.push((staged.clone(), opened));
            handle.write_all(data)?;
            handle.flush()?;
            handle.sync_all()?;
        }
        let identity = _installed_file(&staged)?;
        if (identity.0, identity.1, identity.2) != (opened.0, opened.1, data.len() as u64) {
            return Err(os_error("batch file identity changed"));
        }
        before_install()?;
        if !_matches_path(&staged, &identity, data)? {
            return Err(os_error("batch file changed"));
        }
        rename(&staged, path)?;
        temporary.pop();
        if _installed_file(path)? != identity {
            return Err(os_error("installed batch file changed")); // a foreign name stays
        }
        Ok(identity)
    };

    let result = (|| -> io::Result<()> {
        new_directory(output)?;
        let children = output.join("artifacts");
        new_directory(&children)?;
        for (index, data) in artifacts.iter().enumerate() {
            namespace_current()?;
            let path = children.join(format!("{index:06}.json"));
            let identity = write_new(&mut temporary, &path, data, &namespace_current)?;
            created.push((path, identity, data));
        }
        let created = &created;
        let before_manifest = || -> io::Result<()> {
            namespace_current()?;
            if !inputs_current() {
                return Err(os_error("project inputs changed"));
            }
            for (path, identity, data) in created {
                if !_matches_path(path, identity, data)? {
                    return Err(os_error("published artifact changed"));
                }
            }
            Ok(())
        };
        // The installed and checked manifest is the completion point.
        write_new(
            &mut temporary,
            &output.join("manifest.json"),
            manifest,
            &before_manifest,
        )?;
        Ok(())
    })();

    let mut keep = result.is_ok();
    if !keep {
        let cleaned = (|| -> io::Result<()> {
            for (path, opened) in &temporary {
                if os_stat::lstat(path)?.identity() == *opened {
                    std::fs::remove_file(path)?;
                }
            }
            for (path, identity, data) in created.iter().rev() {
                if _matches_path(path, identity, data)? {
                    std::fs::remove_file(path)?;
                }
            }
            Ok(())
        })();
        keep = cleaned.is_err(); // an ambiguous name keeps every directory
    }
    let mut held = held.into_inner();
    while let Some((path, descriptor, identity)) = held.pop() {
        drop(descriptor); // our handle shares no deletion
        if !keep
            && let Some(identity) = identity
            && remove(&path, identity).is_ok()
        {
            continue;
        }
        keep = true; // a directory left behind keeps its parents
    }
    result
}

#[cfg(target_os = "linux")]
pub use linux::{
    _anonymous, _close, _creation_watch, _file_identity, _identity, _matches_file, _named_identity,
    _new_directory, _verify_creation, _write_new,
};

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
    use std::path::Path;

    use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};
    use rustix::io::Errno;

    use super::{os_error, unsupported};
    use crate::_output_file::path_name;

    /// py: `_batch_output.py:51` — `os.close`, whose error Linux makes moot: it releases a
    /// valid descriptor even when close reports one.
    pub fn _close(fd: OwnedFd) {
        drop(fd);
    }

    /// py: `_batch_output.py:60`
    pub fn _identity(state: &Stat) -> (u64, u64) {
        (state.st_dev as u64, state.st_ino as u64)
    }

    /// py: `_batch_output.py:64`
    ///
    /// # Errors
    /// `os.stat(name, dir_fd=parent, follow_symlinks=False)`'s.
    pub fn _named_identity(parent: BorrowedFd<'_>, name: &Path) -> io::Result<(u64, u64)> {
        Ok(_identity(&rustix::fs::statat(
            parent,
            name,
            AtFlags::SYMLINK_NOFOLLOW,
        )?))
    }

    fn euid() -> u32 {
        rustix::process::geteuid().as_raw()
    }

    fn is(state: &Stat, kind: FileType) -> bool {
        FileType::from_raw_mode(state.st_mode as _) == kind
    }

    fn mode(state: &Stat) -> u32 {
        state.st_mode as u32
    }

    /// py: `_batch_output.py:68` — an anonymous owner-only file in `directory`.
    ///
    /// # Errors
    /// `UnsupportedPlatform` where the file system has no `O_TMPFILE`.
    pub fn _anonymous(directory: BorrowedFd<'_>) -> io::Result<OwnedFd> {
        rustix::fs::openat(
            directory,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(|error| match error {
            Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL => {
                unsupported("anonymous file publication unavailable")
            }
            error => error.into(),
        })
    }

    const IN_ATTRIB: u32 = 0x4;
    const IN_MOVED_FROM: u32 = 0x40;
    const IN_MOVED_TO: u32 = 0x80;
    const IN_CREATE: u32 = 0x100;
    const IN_DELETE: u32 = 0x200;
    const IN_DELETE_SELF: u32 = 0x400;
    const IN_MOVE_SELF: u32 = 0x800;
    const IN_Q_OVERFLOW: u32 = 0x4000;
    const IN_IGNORED: u32 = 0x8000;
    const IN_ISDIR: u32 = 0x4000_0000;

    /// py: `_batch_output.py:81` — mkdir has no atomic create-and-open form; queued namespace
    /// events close the interval before we can pin its resulting directory descriptor.
    ///
    /// # Errors
    /// `OSError` when the watch cannot be made.
    pub fn _creation_watch(parent: BorrowedFd<'_>) -> io::Result<OwnedFd> {
        use rustix::fs::inotify;
        let fd = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)?;
        let mask = IN_ATTRIB
            | IN_MOVED_FROM
            | IN_MOVED_TO
            | IN_CREATE
            | IN_DELETE
            | IN_DELETE_SELF
            | IN_MOVE_SELF;
        inotify::add_watch(
            &fd,
            format!("/proc/self/fd/{}", parent.as_raw_fd()),
            inotify::WatchFlags::from_bits_retain(mask),
        )?;
        Ok(fd)
    }

    /// py: `_batch_output.py:107` — the watch saw exactly one creation of `name`, as a
    /// directory, and nothing that moved or removed the watched directory.
    ///
    /// # Errors
    /// `OSError` otherwise.
    pub fn _verify_creation(watch: BorrowedFd<'_>, name: &Path) -> io::Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let wanted = name.as_os_str().as_bytes();
        let mut created = 0;
        let mut data = vec![0_u8; 65536];
        for _ in 0..16 {
            let size = match rustix::io::read(watch, &mut data[..]) {
                Err(Errno::AGAIN) => {
                    if created != 1 {
                        return Err(os_error("directory creation identity unavailable"));
                    }
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
                Ok(size) => size,
            };
            let data = &data[..size];
            let mut offset = 0;
            let field =
                |at: usize| u32::from_ne_bytes(data[at..at + 4].try_into().expect("4 bytes"));
            while offset < data.len() {
                if data.len() - offset < 16 {
                    return Err(os_error("directory event truncated"));
                }
                let mask = field(offset + 4);
                let length = field(offset + 12) as usize;
                offset += 16;
                if length > data.len() - offset
                    || mask & (IN_DELETE_SELF | IN_MOVE_SELF | IN_Q_OVERFLOW | IN_IGNORED) != 0
                {
                    return Err(os_error("directory event identity changed"));
                }
                let mut entry = &data[offset..offset + length];
                while let Some((0, rest)) = entry.split_last() {
                    entry = rest;
                }
                offset += length;
                if entry == wanted {
                    if mask != IN_CREATE | IN_ISDIR {
                        return Err(os_error("created directory was replaced"));
                    }
                    created += 1;
                }
            }
        }
        Err(os_error("directory event limit exceeded"))
    }

    /// py: `_batch_output.py:134` — create the owner-only directory `name` in `parent` and pin
    /// it.
    ///
    /// # Errors
    /// `OSError` when it cannot be made or is not provably the one made.
    pub fn _new_directory(parent: BorrowedFd<'_>, name: &Path) -> io::Result<OwnedFd> {
        let watch = _creation_watch(parent)?;
        rustix::fs::mkdirat(parent, name, Mode::from_raw_mode(0o700))?;
        #[cfg(feature = "forge-hooks")]
        crate::forge_hooks::point("mkdir", name)?;
        let before = rustix::fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
        let descriptor = rustix::fs::openat(
            parent,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let observed = rustix::fs::fstat(&descriptor)?;
        _verify_creation(watch.as_fd(), name)?;
        if !is(&observed, FileType::Directory)
            || observed.st_uid != euid()
            || mode(&observed) & 0o077 != 0
            || _identity(&before) != _identity(&observed)
            || _named_identity(parent, name)? != _identity(&observed)
        {
            return Err(os_error("created directory identity changed"));
        }
        Ok(descriptor)
    }

    /// `(st_dev, st_ino, st_ctime_ns, st_mtime_ns, st_size)`.
    pub type FileIdentity = (u64, u64, i128, i128, i64);

    /// py: `_batch_output.py:161`
    pub fn _file_identity(state: &Stat) -> FileIdentity {
        let ns = |sec: i64, nsec: i64| i128::from(sec) * 1_000_000_000 + i128::from(nsec);
        #[cfg(feature = "forge-hooks")]
        if crate::forge_hooks::COARSE_IDENTITY.get() {
            let mtime = ns(state.st_mtime as i64, state.st_mtime_nsec as i64);
            return (
                state.st_dev as u64,
                state.st_ino as u64,
                0,
                mtime,
                state.st_size as i64,
            );
        }
        (
            state.st_dev as u64,
            state.st_ino as u64,
            ns(state.st_ctime as i64, state.st_ctime_nsec as i64),
            ns(state.st_mtime as i64, state.st_mtime_nsec as i64),
            state.st_size as i64,
        )
    }

    /// py: `_batch_output.py:171` — write `data` to an anonymous file, run `before_install`,
    /// then link it in as `name`; linkat creates the final name atomically and fails on EEXIST.
    ///
    /// # Errors
    /// `OSError` (or what `before_install` raises).
    pub fn _write_new(
        directory: BorrowedFd<'_>,
        name: &Path,
        data: &[u8],
        before_install: &dyn Fn() -> io::Result<()>,
        manifest: bool,
    ) -> io::Result<FileIdentity> {
        #[cfg(feature = "forge-hooks")]
        crate::forge_hooks::point("write_new", name)?;
        let descriptor = _anonymous(directory)?;
        let mut remaining = data;
        while !remaining.is_empty() {
            let size = rustix::io::write(&descriptor, remaining)?;
            if size == 0 {
                return Err(io::Error::from_raw_os_error(Errno::IO.raw_os_error()));
            }
            remaining = &remaining[size..];
        }
        rustix::fs::fsync(&descriptor)?;
        let state = rustix::fs::fstat(&descriptor)?;
        if !is(&state, FileType::RegularFile)
            || state.st_nlink != 0
            || state.st_size as u64 != data.len() as u64
        {
            return Err(os_error("batch file identity changed"));
        }
        let mut identity = _file_identity(&state);
        before_install()?;
        #[cfg(feature = "forge-hooks")]
        crate::forge_hooks::point("link", name)?;
        // The source is the opened inode, not a replaceable staging pathname.
        rustix::fs::linkat(
            rustix::fs::CWD,
            format!("/proc/self/fd/{}", descriptor.as_raw_fd()),
            directory,
            name,
            AtFlags::SYMLINK_FOLLOW,
        )?;
        if !manifest {
            let installed = rustix::fs::fstat(&descriptor)?;
            if _identity(&installed) != _identity(&state)
                || installed.st_nlink != 1
                || installed.st_uid != euid()
                || mode(&installed) & 0o077 != 0
                || installed.st_size != state.st_size
                || _file_identity(&installed).3 != identity.3
                || _named_identity(directory, name)? != _identity(&state)
            {
                return Err(os_error("installed batch file changed"));
            }
            identity = _file_identity(&installed);
        }
        #[cfg(feature = "forge-hooks")]
        crate::forge_hooks::point("wrote_new", name)?;
        Ok(identity)
    }

    /// py: `_batch_output.py:223` — whether `name` is still the file we installed, with `data`.
    ///
    /// # Errors
    /// `OSError` when it cannot be opened or read.
    pub fn _matches_file(
        directory: BorrowedFd<'_>,
        name: &Path,
        identity: &FileIdentity,
        data: &[u8],
    ) -> io::Result<bool> {
        let descriptor = rustix::fs::openat(
            directory,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        let before = rustix::fs::fstat(&descriptor)?;
        if !is(&before, FileType::RegularFile)
            || before.st_uid != euid()
            || mode(&before) & 0o077 != 0
            || before.st_nlink != 1
            || _file_identity(&before) != *identity
        {
            return Ok(false);
        }
        let mut offset = 0;
        let mut chunk = vec![0_u8; 65536];
        while offset < data.len() {
            let want = (data.len() - offset).min(65536);
            let size = rustix::io::read(&descriptor, &mut chunk[..want])?;
            if size == 0 || chunk[..size] != data[offset..offset + size] {
                return Ok(false);
            }
            offset += size;
        }
        if rustix::io::read(&descriptor, &mut chunk[..1])? != 0 {
            return Ok(false);
        }
        let after = rustix::fs::fstat(&descriptor)?;
        Ok(_file_identity(&after) == *identity
            && (mode(&after), after.st_uid, after.st_nlink as u64)
                == (mode(&before), before.st_uid, 1)
            && _named_identity(directory, name)? == (identity.0, identity.1))
    }

    fn artifact_name(index: usize) -> String {
        format!("{index:06}.json")
    }

    pub(super) fn publish(
        output: &Path,
        artifacts: &[Vec<u8>],
        manifest: &[u8],
        inputs_current: &dyn Fn() -> bool,
    ) -> io::Result<()> {
        let parent_path = match output.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let name = Path::new(path_name(output));
        let children_name = Path::new("artifacts");
        let mut root: Option<OwnedFd> = None;
        let mut children: Option<OwnedFd> = None;
        let mut root_id = None;
        let mut children_id = None;
        let mut created: Vec<(String, FileIdentity, &[u8])> = Vec::new();
        let mut parent: Option<OwnedFd> = None;
        let result = (|| -> io::Result<()> {
            let opened = rustix::fs::open(
                parent_path,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?;
            let parent = OwnedFd::as_fd(parent.insert(opened));
            let parent_state = rustix::fs::fstat(parent)?;
            // Check filesystem support before creating any named directory.
            _close(_anonymous(parent)?);
            let root = OwnedFd::as_fd(root.insert(_new_directory(parent, name)?));
            root_id = Some(_identity(&rustix::fs::fstat(root)?));
            let children = OwnedFd::as_fd(children.insert(_new_directory(root, children_name)?));
            children_id = Some(_identity(&rustix::fs::fstat(children)?));
            let namespace_current = || -> io::Result<()> {
                if _identity(&rustix::fs::stat(parent_path)?) != _identity(&parent_state)
                    || Some(_named_identity(parent, name)?) != root_id
                    || Some(_named_identity(root, children_name)?) != children_id
                {
                    return Err(os_error("batch directory namespace changed"));
                }
                Ok(())
            };
            for (index, data) in artifacts.iter().enumerate() {
                namespace_current()?;
                let file = artifact_name(index);
                let identity =
                    _write_new(children, Path::new(&file), data, &namespace_current, false)?;
                created.push((file, identity, data));
            }
            let before_manifest = || -> io::Result<()> {
                namespace_current()?;
                if !inputs_current() {
                    return Err(os_error("project inputs changed"));
                }
                for (file, identity, data) in &created {
                    // Filesystems may give successive writes the same timestamp.
                    if !_matches_file(children, Path::new(file), identity, data)? {
                        return Err(os_error("published artifact changed"));
                    }
                }
                Ok(())
            };
            _write_new(
                root,
                Path::new("manifest.json"),
                manifest,
                &before_manifest,
                true,
            )?;
            Ok(())
        })();
        if result.is_err()
            && let (Some(parent), Some(root)) = (&parent, &root)
        {
            {
                // Ambiguous namespaces are left incomplete; never recurse into a replacement.
                // Root removal also needs an exclusively owned parent. Any OSError stops it.
                let _ = (|| -> io::Result<()> {
                    if Some(_named_identity(parent.as_fd(), name)?) == root_id {
                        if let Some(children) = &children
                            && Some(_named_identity(root.as_fd(), children_name)?) == children_id
                        {
                            {
                                for (file, identity, data) in created.iter().rev() {
                                    if _matches_file(
                                        children.as_fd(),
                                        Path::new(file),
                                        identity,
                                        data,
                                    )? {
                                        rustix::fs::unlinkat(
                                            children.as_fd(),
                                            file.as_str(),
                                            AtFlags::empty(),
                                        )?;
                                    }
                                }
                                rustix::fs::unlinkat(
                                    root.as_fd(),
                                    children_name,
                                    AtFlags::REMOVEDIR,
                                )?;
                            }
                        }
                        let owner = rustix::fs::fstat(parent)?;
                        if owner.st_uid == euid()
                            && mode(&owner) & 0o022 == 0
                            && Some(_named_identity(parent.as_fd(), name)?) == root_id
                        {
                            rustix::fs::unlinkat(parent.as_fd(), name, AtFlags::REMOVEDIR)?;
                        }
                    }
                    Ok(())
                })();
            }
        }
        result
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn verify_creation_rejects_an_unwatched_name() {
        let dir = std::env::temp_dir().join(format!("clitext-batch-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let parent = std::fs::File::open(&dir).unwrap();
        use std::os::fd::AsFd;
        let watch = _creation_watch(parent.as_fd()).unwrap();
        let error = _verify_creation(watch.as_fd(), Path::new("x")).unwrap_err();
        assert_eq!(error.to_string(), "directory creation identity unavailable");
        assert!(is_unsupported_platform(&unsupported("u")));
        assert!(!is_unsupported_platform(&os_error("u")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod path_writer_tests {
    use super::*;

    /// py: `supported()`: Windows needs CPython 3.12.4 or later; Linux asks only for descriptors.
    #[test]
    fn windows_needs_cpython_3_12_4() {
        let linux = _descriptors_supported();
        assert_eq!(supported(Version(3, 12, 3)), linux);
        assert_eq!(supported(Version(3, 12, 4)), cfg!(windows) || linux);
        assert_eq!(supported(Version::ANCHOR), cfg!(windows) || linux);
    }

    /// py: `test_path_writer_refuses_a_reparse_point_as_its_directory`.
    #[test]
    fn plain_directory_refuses_a_reparse_point() {
        let here = os_stat::lstat(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(_plain_directory(&here));
        let junction = PathState {
            file_attributes: FILE_ATTRIBUTE_REPARSE_POINT,
            ..here
        };
        assert!(!_plain_directory(&junction));
        assert!(!_plain_directory(&PathState {
            directory: false,
            ..here
        }));
    }
}
