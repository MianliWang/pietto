//! `pietto-winfs`: the Windows file system calls of `pietto._batch_output`'s path writer that std
//! has no safe form of (lead ruling R-W9-31). Each unsafe site is allowed one by one with its
//! `SAFETY` comment, and the integrator reviews each; the crate is empty off Windows.
//!
//! - [`rename`]: `os.rename`, a `MoveFileExW` that refuses an existing target;
//! - [`delete_on_close`]: `_remove_directory`'s `SetFileInformationByHandle(FileDispositionInfo)`;
//! - [`mkdir_owner_only`]: `os.mkdir(path, 0o700)`, whose owner-only protected DACL (CPython
//!   3.12.4 and later) is why Python supports Windows batch output at all. This third site is
//!   outside R-W9-31's two; lead ruling R-W9-34 accepts it under the same rule.
#![cfg(windows)]
#![deny(unsafe_code)]

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_DISPOSITION_INFO, FileDispositionInfo, MoveFileExW,
    SetFileInformationByHandle,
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
/// SYSTEM, Administrators and the owner, inherited by children, nothing from the parent.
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
    // LocalAlloc, which this function frees below. The SDDL is byte-equal to CPython 3.13.13's
    // `os_mkdir_impl` (`Modules/posixmodule.c` line 5639, tag `v3.13.13`).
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
