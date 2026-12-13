//! `pietto-winfs`: the Windows file system calls of `pietto._batch_output`'s path writer and
//! `pietto._project.path_trust` that std has no safe form of (lead ruling R-W9-31). Each unsafe
//! site is allowed one by one with its `SAFETY` comment, and the integrator reviews each; the
//! crate is empty off Windows.
//!
//! - [`rename`]: `os.rename`, a `MoveFileExW` that refuses an existing target;
//! - [`delete_on_close`]: `_remove_directory`'s `SetFileInformationByHandle(FileDispositionInfo)`;
//! - [`mkdir_owner_only`]: `os.mkdir(path, 0o700)`, whose owner-only protected DACL (CPython
//!   3.12.4 and later) is why Python supports Windows batch output at all. This third site is
//!   outside R-W9-31's two; lead ruling R-W9-34 accepts it under the same rule;
//! - [`stat`] and [`fstat`]: `os.stat`, `os.lstat` and `os.fstat` as CPython 3.13.13 computes
//!   them (lane winparity): `FILE_ID_INFO`'s 64-bit volume serial and 128-bit file id, devices
//!   and pipes by `GetFileType`, `S_IFLNK` for a symbolic link's tag only (a junction is a
//!   directory). std's `Metadata` has no device kind and counts any name surrogate as a link.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]
#![cfg(windows)]
#![deny(unsafe_code)]

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BAD_NET_NAME, ERROR_CANT_ACCESS_FILE, ERROR_FILE_NOT_FOUND,
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_READY, ERROR_NOT_SUPPORTED,
    ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION, GENERIC_READ, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_BASIC_INFO, FILE_DISPOSITION_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_INFO_BY_HANDLE_CLASS, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_TYPE_CHAR, FILE_TYPE_DISK, FILE_TYPE_PIPE, FILE_TYPE_UNKNOWN, FileAttributeTagInfo,
    FileBasicInfo, FileDispositionInfo, FileIdInfo, FindClose, FindFirstFileW, GetFileAttributesW,
    GetFileInformationByHandle, GetFileInformationByHandleEx, GetFileType, INVALID_FILE_ATTRIBUTES,
    MoveFileExW, SetFileInformationByHandle, WIN32_FIND_DATAW,
};

/// A NUL-terminated wide string; an embedded NUL is refused (CPython: `ValueError`).
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "embedded null character in path",
        ));
    }
    wide.push(0);
    Ok(wide)
}

/// `os.rename(source, target)` on Windows: `MoveFileExW(source, target, 0)`, which raises
/// `FileExistsError` instead of replacing an existing target.
///
/// # Errors
/// The call's `OSError` (its Windows error code).
pub fn rename(source: &Path, target: &Path) -> io::Result<()> {
    let (source, target) = (wide(source.as_os_str())?, wide(target.as_os_str())?);
    // SAFETY: both pointers are NUL-terminated UTF-16 buffers owned by this frame that outlive
    // the call, which only reads them; flags 0 takes no other argument.
    #[allow(unsafe_code)]
    let moved = unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) };
    if moved == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// `SetFileInformationByHandle(handle, FileDispositionInfo, {DeleteFile: TRUE}, 1)`: the file
/// or empty directory `file` holds is removed when its last handle closes. `file` must have been
/// opened with `DELETE` access.
///
/// # Errors
/// The call's `OSError` (a non-empty directory: `ERROR_DIR_NOT_EMPTY`).
pub fn delete_on_close(file: &File) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    let size = u32::try_from(size_of::<FILE_DISPOSITION_INFO>()).expect("one byte");
    // SAFETY: `file` is borrowed, so its handle stays open and valid for the call; the buffer is
    // a `FILE_DISPOSITION_INFO` on this frame passed with its exact size, read only during the
    // call, which matches the `FileDispositionInfo` class.
    #[allow(unsafe_code)]
    let set = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const disposition).cast(),
            size,
        )
    };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// `os.mkdir(path, 0o700)` on Windows (CPython 3.12.4 and later): `CreateDirectoryW` with the
/// protected DACL `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)`, full control for
/// SYSTEM, Administrators and the owner, inherited by children, nothing from the parent. The
/// SDDL is byte-equal to CPython 3.13.13's `os_mkdir_impl` (`Modules/posixmodule.c` line 5639,
/// tag `v3.13.13`).
///
/// # Errors
/// The `OSError` of the descriptor's conversion, the creation or the descriptor's release, in
/// CPython's precedence (a failed release wins over a failed creation).
pub fn mkdir_owner_only(path: &Path) -> io::Result<()> {
    let path = wide(path.as_os_str())?;
    let sddl = wide(OsStr::new(
        "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)",
    ))?;
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let mut size = 0_u32;
    // SAFETY: `sddl` is a NUL-terminated UTF-16 buffer on this frame; `descriptor` and `size`
    // are valid out pointers for the call; on success the call allocates the descriptor with
    // LocalAlloc, which this function frees below.
    #[allow(unsafe_code)]
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor,
            &raw mut size,
        )
    };
    if converted == 0 {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).expect("small struct"),
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: `path` is a NUL-terminated UTF-16 buffer on this frame; `attributes` is a valid
    // `SECURITY_ATTRIBUTES` whose descriptor stays allocated until after the call, which only
    // reads both.
    #[allow(unsafe_code)]
    let created = unsafe { CreateDirectoryW(path.as_ptr(), &raw const attributes) };
    let failure = (created == 0).then(io::Error::last_os_error);
    // SAFETY: `descriptor` came from the successful conversion above (LocalAlloc), is freed
    // exactly once here and is not used afterwards.
    #[allow(unsafe_code)]
    let leaked = unsafe { LocalFree(descriptor) };
    if !leaked.is_null() {
        return Err(io::Error::last_os_error());
    }
    failure.map_or(Ok(()), Err)
}

/// `stat.S_IFDIR`.
pub const S_IFDIR: u32 = 0o040_000;
/// `stat.S_IFREG`.
pub const S_IFREG: u32 = 0o100_000;
/// `stat.S_IFLNK`.
pub const S_IFLNK: u32 = 0o120_000;
/// `stat.S_IFCHR`.
pub const S_IFCHR: u32 = 0o020_000;
/// `stat.S_IFIFO`.
pub const S_IFIFO: u32 = 0o010_000;
/// `stat.S_IFBLK`.
pub const S_IFBLK: u32 = 0o060_000;
/// `stat.IO_REPARSE_TAG_SYMLINK`: the one tag CPython reports as `S_IFLNK`.
pub const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
/// `IsReparseTagNameSurrogate`'s bit: a symbolic link, a junction and the like.
pub const NAME_SURROGATE: u32 = 0x2000_0000;
/// 1601-01-01 (the `FILETIME` epoch) to 1970-01-01, in 100 ns ticks.
const EPOCH_TICKS: i128 = 116_444_736_000_000_000;

/// The `os.stat_result` fields Pietto reads, as CPython 3.13.13 fills them on Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    /// `stat.S_IFMT(st_mode)`.
    pub file_type: u32,
    /// `FILE_ID_INFO`'s 64-bit volume serial, else `dwVolumeSerialNumber`.
    pub st_dev: u64,
    /// `FILE_ID_INFO`'s 128-bit file id (CPython 3.12 and later), else (or where it is 0) the
    /// 64-bit file index; 0 for a device, a pipe or a path read from its directory's entry.
    pub st_ino: u128,
    pub st_nlink: u64,
    pub st_size: u64,
    pub st_mtime_ns: i128,
    pub st_file_attributes: u32,
    pub st_reparse_tag: u32,
}

/// `os.stat(path, follow_symlinks=follow_symlinks)`: CPython 3.13.13's `win32_xstat_slow_impl`
/// (`Modules/posixmodule.c`). It opens the path for its attributes; a path it may not open
/// takes its directory's entry, whose identity is 0; a device is `S_IFCHR` and a pipe
/// `S_IFIFO`, each with a zero identity; without `follow_symlinks` it still traverses a reparse
/// point that is no name surrogate.
///
/// # Errors
/// Its `OSError` (a Windows error code).
// shortcut: no `GetFileInformationByName` fast path (Windows 11 24H2 and later), which gives a
// file or directory on disk the same facts; upgrade if a Windows run shows a difference.
pub fn stat(path: &Path, follow_symlinks: bool) -> io::Result<Stat> {
    let wide_path = wide(path.as_os_str())?;
    let mut traverse = follow_symlinks;
    let mut unhandled_tag = false;
    let file = match open(path, FILE_READ_ATTRIBUTES, 0, traverse) {
        Ok(file) => file,
        Err(error) => match code(&error) {
            ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION => {
                return from_directory(&wide_path, traverse, error);
            }
            // `\\.\con` needs read or write access.
            ERROR_INVALID_PARAMETER => open(
                path,
                FILE_READ_ATTRIBUTES | GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                traverse,
            )
            .map_err(|_| error)?,
            // bpo-37834: open an unhandled reparse point itself when traversing it fails.
            ERROR_CANT_ACCESS_FILE if traverse => {
                traverse = false;
                unhandled_tag = true;
                open(path, FILE_READ_ATTRIBUTES, 0, false).map_err(|_| error)?
            }
            _ => return Err(error),
        },
    };
    if let Some(device) = device(&file, Some(&wide_path))? {
        return Ok(device);
    }
    let mut reparse_tag = 0;
    if !traverse {
        match information_ex::<FILE_ATTRIBUTE_TAG_INFO>(&file) {
            // Devices that do not support `FileAttributeTagInfo`.
            Err(error) if unsupported(&error) => {}
            Err(error) => return Err(error),
            Ok(tag) => {
                if tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    if tag.ReparseTag & NAME_SURROGATE != 0 {
                        if unhandled_tag {
                            return Err(io::Error::from_raw_os_error(
                                ERROR_CANT_ACCESS_FILE as i32,
                            ));
                        }
                    } else if !unhandled_tag {
                        drop(file);
                        return stat(path, true);
                    }
                }
                reparse_tag = tag.ReparseTag;
            }
        }
    }
    let (info, basic) = match information(&file)
        .and_then(|info| Ok((info, information_ex::<FILE_BASIC_INFO>(&file)?)))
    {
        Ok(both) => both,
        // Volumes and physical disks (`\\.\C:`, `\\.\PhysicalDrive0`) are block devices.
        Err(error) if unsupported(&error) => {
            return Ok(Stat {
                file_type: S_IFBLK,
                ..Stat::default()
            });
        }
        Err(error) => return Err(error),
    };
    let id = information_ex::<FILE_ID_INFO>(&file).ok();
    Ok(to_stat(&info, reparse_tag, Some(&basic), id.as_ref()))
}

/// `os.fstat` of the file `file` holds: CPython 3.13.13's `_Py_fstat_noraise`
/// (`Python/fileutils.c`), whose `st_reparse_tag` is 0, so a handle is never `S_IFLNK`.
///
/// # Errors
/// Its `OSError` (a Windows error code).
pub fn fstat(file: &File) -> io::Result<Stat> {
    if let Some(device) = device(file, None)? {
        return Ok(device);
    }
    let info = information(file)?;
    let basic = information_ex::<FILE_BASIC_INFO>(file)?;
    let id = information_ex::<FILE_ID_INFO>(file).ok();
    Ok(to_stat(&info, 0, Some(&basic), id.as_ref()))
}

/// The Windows error code of `error` (0 without one).
fn code(error: &io::Error) -> u32 {
    error.raw_os_error().map_or(0, |code| code as u32)
}

/// The errors of a device that does not answer a file information class.
fn unsupported(error: &io::Error) -> bool {
    matches!(
        code(error),
        ERROR_INVALID_PARAMETER | ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED
    )
}

/// `CreateFileW(path, access, share, NULL, OPEN_EXISTING, flags, NULL)` as
/// `win32_xstat_slow_impl` opens a path.
// shortcut: std's `File::open` hands CreateFileW a verbatim (`\\?\`) path from GetFullPathNameW
// for a relative path or one of 248+ units, where CPython passes the path raw, so with
// LongPathsEnabled=0 a path of 260+ units opens here but raises in CPython; and `wide` does not
// refuse a path of more than 32,767 units as CPython's `path_converter` does (ValueError).
// Upgrade with a raw CreateFileW (a 12th unsafe site) if a caller can meet such a path.
fn open(path: &Path, access: u32, share: u32, traverse: bool) -> io::Result<File> {
    let reparse = if traverse {
        0
    } else {
        FILE_FLAG_OPEN_REPARSE_POINT
    };
    std::fs::OpenOptions::new()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | reparse)
        .open(path)
}

/// The `GetFileType` branch of `win32_xstat_slow_impl` (with `path`) and `_Py_fstat_noraise`:
/// a handle that is no file on disk has a zero `os.stat_result` but for its type, `S_IFDIR`
/// where `path` has the directory attribute (`\\.\pipe\`), else `S_IFCHR` (`NUL`), `S_IFIFO`
/// or 0. `path` ends in a NUL (from `wide`).
fn device(file: &File, path: Option<&[u16]>) -> io::Result<Option<Stat>> {
    // SAFETY: `file` is borrowed, so its handle stays open and valid for the call, which takes
    // no other argument.
    #[allow(unsafe_code)]
    let kind = unsafe { GetFileType(file.as_raw_handle()) };
    if kind == FILE_TYPE_DISK {
        return Ok(None);
    }
    if kind == FILE_TYPE_UNKNOWN {
        let error = io::Error::last_os_error();
        if code(&error) != 0 {
            return Err(error);
        }
    }
    let directory = path.is_some_and(|path| {
        assert_eq!(path.last(), Some(&0), "a NUL-terminated path");
        // SAFETY: `path` ends in a NUL (asserted above), so the call, which only reads it up to
        // its first NUL, stays within it; it outlives the call.
        #[allow(unsafe_code)]
        let attributes = unsafe { GetFileAttributesW(path.as_ptr()) };
        attributes != INVALID_FILE_ATTRIBUTES && attributes & FILE_ATTRIBUTE_DIRECTORY != 0
    });
    let file_type = match kind {
        _ if directory => S_IFDIR,
        FILE_TYPE_CHAR => S_IFCHR,
        FILE_TYPE_PIPE => S_IFIFO,
        _ => 0,
    };
    Ok(Some(Stat {
        file_type,
        ..Stat::default()
    }))
}

/// `win32_xstat_slow_impl` for a path it may not open (`error`, access denied or a sharing
/// violation): `attributes_from_dir`, the entry `FindFirstFileW` finds for the path without
/// its trailing separators, whose volume serial and file index are 0. `path` ends in a NUL
/// (from `wide`).
fn from_directory(path: &[u16], traverse: bool, error: io::Error) -> io::Result<Stat> {
    assert_eq!(path.last(), Some(&0), "a NUL-terminated path");
    let is_sep = |c: u16| c == u16::from(b'\\') || c == u16::from(b'/');
    let mut name = path[..path.len() - 1].to_vec();
    if name.last().is_some_and(|&c| is_sep(c)) {
        let mut n = name.len() - 1;
        while n > 0 && is_sep(name[n]) {
            n -= 1;
        }
        // Nothing left to query: a lone character or drive.
        if n == 0 || (n == 1 && name[1] == u16::from(b':')) {
            return Err(error);
        }
        name.truncate(n + 1);
    }
    name.push(0);
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `name` is a NUL-terminated UTF-16 buffer on this frame and `data` a
    // `WIN32_FIND_DATAW` on this frame, which the call only reads and writes respectively.
    #[allow(unsafe_code)]
    let found = unsafe { FindFirstFileW(name.as_ptr(), &raw mut data) };
    if found == INVALID_HANDLE_VALUE {
        let failure = io::Error::last_os_error();
        return Err(match code(&failure) {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_NOT_READY | ERROR_BAD_NET_NAME => {
                failure
            }
            _ => error,
        });
    }
    // SAFETY: `found` is the valid search handle the call above returned; it is closed exactly
    // once here and not used afterwards.
    #[allow(unsafe_code)]
    unsafe {
        FindClose(found);
    }
    let reparse_tag = if data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        // The stat has to traverse but cannot.
        if traverse || data.dwReserved0 & NAME_SURROGATE == 0 {
            return Err(error);
        }
        data.dwReserved0
    } else {
        0
    };
    let info = BY_HANDLE_FILE_INFORMATION {
        dwFileAttributes: data.dwFileAttributes,
        ftCreationTime: data.ftCreationTime,
        ftLastAccessTime: data.ftLastAccessTime,
        ftLastWriteTime: data.ftLastWriteTime,
        nFileSizeHigh: data.nFileSizeHigh,
        nFileSizeLow: data.nFileSizeLow,
        ..BY_HANDLE_FILE_INFORMATION::default()
    };
    Ok(to_stat(&info, reparse_tag, None, None))
}

/// `_Py_attribute_data_to_stat` (`Python/fileutils.c`) for the fields of [`Stat`]: only a
/// symbolic link's tag makes `S_IFLNK` (bpo-37834).
fn to_stat(
    info: &BY_HANDLE_FILE_INFORMATION,
    reparse_tag: u32,
    basic: Option<&FILE_BASIC_INFO>,
    id: Option<&FILE_ID_INFO>,
) -> Stat {
    let attributes = info.dwFileAttributes;
    let file_type = if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && reparse_tag == IO_REPARSE_TAG_SYMLINK
    {
        S_IFLNK
    } else if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        S_IFDIR
    } else {
        S_IFREG
    };
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    let st_ino = match id.map(|id| u128::from_le_bytes(id.FileId.Identifier)) {
        Some(id) if id != 0 => id,
        _ => u128::from(index),
    };
    let written = info.ftLastWriteTime;
    let ticks = basic.map_or(
        (i64::from(written.dwHighDateTime) << 32) | i64::from(written.dwLowDateTime),
        |basic| basic.LastWriteTime,
    );
    Stat {
        file_type,
        st_dev: id.map_or(u64::from(info.dwVolumeSerialNumber), |id| {
            id.VolumeSerialNumber
        }),
        st_ino,
        st_nlink: u64::from(info.nNumberOfLinks),
        st_size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        st_mtime_ns: (i128::from(ticks) - EPOCH_TICKS) * 100,
        st_file_attributes: attributes,
        st_reparse_tag: reparse_tag,
    }
}

/// `GetFileInformationByHandle(handle)` for the file `file` holds.
fn information(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is borrowed, so its handle stays open and valid for the call; the out
    // pointer is a `BY_HANDLE_FILE_INFORMATION` on this frame, which the call only writes.
    #[allow(unsafe_code)]
    let got = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut information) };
    if got == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(information)
}

/// A `FILE_INFO_BY_HANDLE_CLASS` and the structure it fills.
trait InformationClass: Default {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS;
}

impl InformationClass for FILE_ATTRIBUTE_TAG_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileAttributeTagInfo;
}

impl InformationClass for FILE_BASIC_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileBasicInfo;
}

impl InformationClass for FILE_ID_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileIdInfo;
}

/// `GetFileInformationByHandleEx(handle, T::CLASS)` for the file `file` holds.
fn information_ex<T: InformationClass>(file: &File) -> io::Result<T> {
    let mut information = T::default();
    let size = u32::try_from(size_of::<T>()).expect("a small structure");
    // SAFETY: `file` is borrowed, so its handle stays open and valid for the call; the buffer
    // is a `T` on this frame and the size argument is exactly `size_of::<T>()`, which bounds
    // the call's write. Each impl above pairs a class with its own structure of plain integers,
    // so any bytes the call writes make a valid `T`.
    #[allow(unsafe_code)]
    let got = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            T::CLASS,
            (&raw mut information).cast(),
            size,
        )
    };
    if got == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(information)
}
