//! Mirror of `pietto._output_file` (`src/pietto/_output_file.py`, 240 lines; Pietto 191f0eed).
//!
//! The temporary file through which both emit-sql writers replace an output file. Each writer
//! fills the file returned by [`open_replacement`] and installs it with one `os.replace`, so the
//! output path only ever holds the old or the new complete content.
//!
//! Python's `OSError` is [`std::io::Error`] (its errno is `raw_os_error`). `dir_fd` is an opened
//! directory ([`DirFd`]); only POSIX callers pass one.
#![allow(clippy::unnecessary_cast, clippy::useless_conversion)] // stat field widths differ by platform

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// An opened directory that `dir_fd` paths are relative to.
#[cfg(unix)]
pub type DirFd<'a> = std::os::fd::BorrowedFd<'a>;
/// No platform but POSIX passes a `dir_fd`.
#[cfg(not(unix))]
pub type DirFd<'a> = std::marker::PhantomData<&'a ()>;

/// `os.stat_result`, as `os.stat` gives it.
#[cfg(unix)]
pub type OsStatResult = rustix::fs::Stat;
/// `os.stat_result`, as `os.stat` gives it.
#[cfg(not(unix))]
pub type OsStatResult = std::fs::Metadata;

/// `pathlib.PurePath.name`: the last component, `""` for a root or an empty path.
pub(crate) fn path_name(path: &Path) -> &std::ffi::OsStr {
    use std::path::Component;
    match path.components().next_back() {
        Some(Component::Normal(name)) => name,
        Some(Component::ParentDir) => "..".as_ref(),
        _ => "".as_ref(),
    }
}

/// `secrets.token_hex(count)`.
pub(crate) fn token_hex(count: usize) -> io::Result<String> {
    let bytes = pyvalue::os::urandom(count)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(unix)]
pub(crate) fn is_reg(state: &OsStatResult) -> bool {
    rustix::fs::FileType::from_raw_mode(state.st_mode as _) == rustix::fs::FileType::RegularFile
}

#[cfg(unix)]
pub(crate) fn is_dir(state: &OsStatResult) -> bool {
    rustix::fs::FileType::from_raw_mode(state.st_mode as _) == rustix::fs::FileType::Directory
}

/// The directory `dir_fd` names, or the working directory.
#[cfg(unix)]
pub(crate) fn at(dir_fd: Option<DirFd<'_>>) -> DirFd<'_> {
    dir_fd.unwrap_or(rustix::fs::CWD)
}

/// The path `os` functions get: `output` itself, or its name relative to `dir_fd`.
fn relative<'a>(output: &'a Path, dir_fd: Option<DirFd<'_>>) -> &'a Path {
    if dir_fd.is_some() {
        Path::new(path_name(output))
    } else {
        output
    }
}

/// py: `_output_file.py:20` — whether output is an existing regular file the user may not write.
///
/// `os.access` asks what an ordinary `open(output, "w")` would face: the mode bits, ACLs and root
/// on POSIX, the read-only attribute on Windows.
///
/// # Errors
/// When the state of output cannot be read.
pub fn is_read_only(output: &Path, dir_fd: Option<DirFd<'_>>) -> io::Result<bool> {
    let Some(replaced) = _replaced(output, dir_fd)? else {
        return Ok(false);
    };
    #[cfg(unix)]
    {
        // os.access answers False for every failure.
        let writable = rustix::fs::accessat(
            at(dir_fd),
            relative(output, dir_fd),
            rustix::fs::Access::WRITE_OK,
            rustix::fs::AtFlags::empty(),
        )
        .is_ok();
        Ok(is_reg(&replaced) && !writable)
    }
    #[cfg(not(unix))]
    {
        Ok(replaced.is_file() && replaced.permissions().readonly())
    }
}

/// py: `_output_file.py:38` — whether output exists and is not shown to belong to this
/// process's user.
///
/// The replacement would belong to this process's user, and the owner bits it keeps would then
/// grant that user access the original did not, so such an output is not replaced. Root may
/// replace any output, but an owner shown as the overflow id is unknown, and when Linux does not
/// tell which id that is no existing output is replaced. Windows has no POSIX owner to compare.
///
/// # Errors
/// When the state of output cannot be read.
pub fn is_owned_by_another_user(output: &Path, dir_fd: Option<DirFd<'_>>) -> io::Result<bool> {
    #[cfg(unix)]
    {
        let Some(replaced) = _replaced(output, dir_fd)? else {
            return Ok(false);
        };
        let user = rustix::process::geteuid().as_raw();
        #[cfg(feature = "forge-hooks")]
        let user = crate::forge_hooks::GETEUID.get().unwrap_or(user);
        let user = i64::from(user);
        let owner = replaced.st_uid as i64;
        Ok(match _overflow_id("uid") {
            None => true,
            Some(overflow) if owner == overflow => true,
            Some(_) => user != 0 && owner != user,
        })
    }
    #[cfg(not(unix))]
    {
        let _ = (output, dir_fd);
        Ok(false)
    }
}

/// py: `_output_file.py:66` — create the hidden same-directory temporary file that will replace
/// output.
///
/// The short `.pietto-*.tmp` name keeps every output name writable; exclusive creation never
/// reuses an existing name. A new output gets the mode `open(output, "w")` gives (0o666 less the
/// umask). What output holds other than a directory bounds the new file's permission bits: all
/// of a regular file's read, write and execute bits, but only the owner's read and write bits of
/// anything else. The file is created with the owner's share of that bound, then receives the
/// whole bound where [`_same_access`] holds, otherwise the owner's share alone; a refused
/// `fchmod` leaves the creation mode. With `dir_fd`, the returned path is relative to it.
///
/// # Errors
/// Every error comes before the file exists.
pub fn open_replacement(output: &Path, dir_fd: Option<DirFd<'_>>) -> io::Result<(File, PathBuf)> {
    let replaced = _replaced(output, dir_fd)?;
    let name = format!(".pietto-{}.tmp", token_hex(4)?);
    let temporary = if dir_fd.is_some() {
        PathBuf::from(&name)
    } else {
        output.parent().unwrap_or(Path::new("")).join(&name)
    };
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags};
        let bound = replaced.as_ref().map_or(0, |state| {
            state.st_mode as u32 & if is_reg(state) { 0o777 } else { 0o600 }
        });
        let creation = creation_mode(replaced.is_some().then_some(bound));
        let handle = rustix::fs::openat(
            at(dir_fd),
            &temporary,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::from_raw_mode(creation as _),
        )?;
        if let Some(state) = &replaced {
            let same = _same_access(state, output, &handle, dir_fd);
            // A file system without permission bits (FAT, some shares) refuses; the owner-only
            // creation mode then stands.
            let _ = rustix::fs::fchmod(
                &handle,
                Mode::from_raw_mode((bound & if same { 0o777 } else { 0o700 }) as _),
            );
        }
        Ok((File::from(handle), temporary))
    }
    #[cfg(not(unix))]
    {
        let _ = replaced;
        let handle = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        Ok((handle, temporary))
    }
}

/// The temporary file's creation mode: `open(output, "w")`'s for a new output, else the owner's
/// share of the bound, which stands should `fchmod` be refused.
#[cfg(unix)]
fn creation_mode(bound: Option<u32>) -> u32 {
    bound.map_or(0o666, |bound| bound & 0o700)
}

/// py: `_output_file.py:134` — whether the replaced bits grant on the new file exactly what they
/// did.
///
/// Only on Linux, and only when both have the same owner and group and neither carries an ACL.
/// An owner or group shown as the overflow id is unknown. Whatever cannot be read, for any
/// reason, counts as different.
#[cfg(unix)]
pub fn _same_access(
    replaced: &OsStatResult,
    output: &Path,
    descriptor: impl std::os::fd::AsFd,
    dir_fd: Option<DirFd<'_>>,
) -> bool {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{Mode, OFlags};
        use std::os::fd::AsFd;
        let check = || -> io::Result<bool> {
            let source = match dir_fd {
                Some(directory) => {
                    let source = rustix::fs::openat(
                        directory,
                        path_name(output),
                        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                        Mode::empty(),
                    )?;
                    let opened = rustix::fs::fstat(&source)?;
                    if (opened.st_dev, opened.st_ino) != (replaced.st_dev, replaced.st_ino) {
                        return Ok(false);
                    }
                    Some(source)
                }
                None => None,
            };
            let created = rustix::fs::fstat(&descriptor)?;
            let (Some(overflow_user), Some(overflow_group)) =
                (_overflow_id("uid"), _overflow_id("gid"))
            else {
                return Ok(false);
            };
            Ok(
                (created.st_uid, created.st_gid) == (replaced.st_uid, replaced.st_gid)
                    && replaced.st_uid as i64 != overflow_user
                    && replaced.st_gid as i64 != overflow_group
                    && !match &source {
                        None => _has_acl(AclTarget::Path(output))?,
                        Some(source) => _has_acl(AclTarget::Fd(source.as_fd()))?,
                    }
                    && !_has_acl(AclTarget::Fd(descriptor.as_fd()))?,
            )
        };
        check().unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (replaced, output, descriptor, dir_fd);
        false
    }
}

/// `Path | int`: what `_has_acl` asks about.
#[cfg(target_os = "linux")]
pub enum AclTarget<'a> {
    Path(&'a Path),
    Fd(std::os::fd::BorrowedFd<'a>),
}

/// py: `_output_file.py:182` — whether target carries an ACL.
///
/// Linux lists POSIX and NFSv4 ACLs as `system.` attributes. A CIFS client lists only the
/// server's own attributes, so its security descriptor is asked for by name.
///
/// # Errors
/// When that cannot be told.
#[cfg(target_os = "linux")]
pub fn _has_acl(target: AclTarget<'_>) -> io::Result<bool> {
    // os.listxattr and os.getxattr settle at XATTR_LIST_MAX and XATTR_SIZE_MAX (64 KiB).
    let mut buffer = vec![0_u8; 65536];
    let size = match &target {
        AclTarget::Path(path) => rustix::fs::listxattr(*path, &mut buffer[..])?,
        AclTarget::Fd(fd) => rustix::fs::flistxattr(fd, &mut buffer[..])?,
    };
    if buffer[..size]
        .split(|byte| *byte == 0)
        .any(|name| name.starts_with(b"system."))
    {
        return Ok(true);
    }
    let found = match &target {
        AclTarget::Path(path) => rustix::fs::getxattr(*path, "system.cifs_acl", &mut buffer[..]),
        AclTarget::Fd(fd) => rustix::fs::fgetxattr(fd, "system.cifs_acl", &mut buffer[..]),
    };
    match found {
        Ok(_) => Ok(true),
        Err(rustix::io::Errno::NODATA | rustix::io::Errno::OPNOTSUPP) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// py: `_output_file.py:201` — the id Linux shows for a user (`"uid"`) or group (`"gid"`) it
/// cannot map.
///
/// -1, which no file shows, elsewhere than on Linux and where the map of this process's user
/// namespace covers every id; otherwise the kernel's own setting, or `None` when it cannot be
/// read.
pub fn _overflow_id(kind: &str) -> Option<i64> {
    if !cfg!(target_os = "linux") {
        return Some(-1);
    }
    overflow_id_from(kind, |path: String| -> Option<String> {
        let bytes = std::fs::read(path).ok()?;
        bytes
            .is_ascii()
            .then(|| String::from_utf8(bytes).ok())
            .flatten()
    })
}

/// [`_overflow_id`] on Linux, with `read` giving a `/proc` file's ASCII text.
fn overflow_id_from(kind: &str, read: impl Fn(String) -> Option<String>) -> Option<i64> {
    // The kernel refuses overlapping extents, so their lengths add up to 2**32 - 1, every valid
    // id, only when they cover all of them.
    // shortcut: str.splitlines()/split() as Rust lines()/split_ascii_whitespace() and int() as
    // i64 parsing (no "_" digit groups); the kernel writes plain decimal lines.
    let covered = read(format!("/proc/self/{kind}_map")).and_then(|text| {
        text.lines()
            .map(|extent| extent.split_ascii_whitespace().nth(2)?.parse::<i128>().ok())
            .sum::<Option<i128>>()
    });
    if covered == Some((1_i128 << 32) - 1) {
        return Some(-1);
    }
    read(format!("/proc/sys/kernel/overflow{kind}"))?
        .trim_ascii()
        .parse::<i64>()
        .ok()
}

/// py: `_output_file.py:228` — the state of what output names, unless it is absent or a
/// directory.
///
/// Only a missing entry or a parent that is not a directory shows output absent.
///
/// # Errors
/// Any other failure to read its state, so an output that cannot be inspected is never treated
/// as a new file.
pub fn _replaced(output: &Path, dir_fd: Option<DirFd<'_>>) -> io::Result<Option<OsStatResult>> {
    #[cfg(unix)]
    {
        match rustix::fs::statat(
            at(dir_fd),
            relative(output, dir_fd),
            rustix::fs::AtFlags::empty(),
        ) {
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR) => Ok(None),
            Err(error) => Err(error.into()),
            Ok(state) => Ok((!is_dir(&state)).then_some(state)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir_fd;
        match std::fs::metadata(relative(output, dir_fd)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
            Ok(state) => Ok((!state.is_dir()).then_some(state)),
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Whatever cannot be read counts as different access, a refused `fchmod` leaves only the
    /// owner's share, and an overflow id is -1 only under a full id map (ported from
    /// `tests/test_cli_output_security.py`'s injected ACL, access-step, `fchmod` and `/proc`
    /// cases).
    #[test]
    fn unknown_access_keeps_only_the_owner_bits() {
        assert_eq!(creation_mode(None), 0o666);
        assert_eq!(creation_mode(Some(0o764)), 0o700);
        assert_eq!(creation_mode(Some(0o600)), 0o600);
        let dir = scratch("unknown");
        let output = dir.join("out.sql");
        std::fs::write(&output, b"old").unwrap();
        let replaced = rustix::fs::stat(&output).unwrap();
        let created = File::create(dir.join("new.sql")).unwrap();
        let missing = dir.join("missing.sql");
        assert!(_has_acl(AclTarget::Path(&missing)).is_err());
        assert!(!_same_access(&replaced, &missing, &created, None));
        let directory = File::open(&dir).unwrap();
        let fd = Some(std::os::fd::AsFd::as_fd(&directory));
        assert!(!_same_access(&replaced, &missing, &created, fd));
        // The name now opens another file than the one whose state was read.
        assert!(!_same_access(&replaced, &dir.join("new.sql"), &created, fd));
        if !rustix::process::geteuid().is_root() {
            // A state that cannot be read is an error, never an absent output.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o600)).unwrap();
            let unreadable = _replaced(&output, None).map(|state| state.is_some());
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(unreadable.unwrap_err().raw_os_error(), Some(13));
            // Another user's file (root's) is never replaced by this one.
            let passwd = Path::new("/etc/passwd");
            assert!(!passwd.exists() || is_owned_by_another_user(passwd, None).unwrap());
        }
        std::fs::remove_dir_all(&dir).unwrap();
        let full = "         0          0 4294967295\n";
        let proc = |map: Option<&'static str>, overflow: Option<&'static str>| {
            overflow_id_from("uid", move |path| {
                match path.as_str() {
                    "/proc/self/uid_map" => map,
                    "/proc/sys/kernel/overflowuid" => overflow,
                    _ => None,
                }
                .map(str::to_owned)
            })
        };
        assert_eq!(proc(Some(full), Some("65534\n")), Some(-1));
        assert_eq!(proc(Some("0 1000 1\n"), Some("65534\n")), Some(65534));
        assert_eq!(proc(None, Some("65534\n")), Some(65534));
        assert_eq!(proc(Some("0 1000 1\n"), None), None);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("clitext-output-file-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn replacement_keeps_the_bound_and_refuses_read_only() {
        let dir = scratch("bound");
        let output = dir.join("out.sql");
        assert!(!is_read_only(&output, None).unwrap());
        assert!(!is_owned_by_another_user(&output, None).unwrap());
        std::fs::write(&output, b"old").unwrap();
        std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o640)).unwrap();
        let (_file, temporary) = open_replacement(&output, None).unwrap();
        let name = temporary.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(".pietto-") && name.ends_with(".tmp") && name.len() == 20);
        assert_eq!(temporary.parent(), Some(dir.as_path()));
        let mode = std::fs::metadata(&temporary).unwrap().permissions().mode() & 0o777;
        // Same owner and group, no ACL on an ordinary scratch file system: the whole bound.
        assert!(mode == 0o640 || mode == 0o600, "{mode:o}");
        let directory = File::open(&dir).unwrap();
        let (_file, relative) =
            open_replacement(&output, Some(std::os::fd::AsFd::as_fd(&directory))).unwrap();
        assert_eq!(relative.parent(), Some(Path::new("")));
        std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o444)).unwrap();
        let root = rustix::process::geteuid().is_root();
        assert_eq!(is_read_only(&output, None).unwrap(), !root);
        assert!(!is_read_only(&dir, None).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
