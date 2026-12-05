//! `OSError.errno` as CPython 3.13 sets it from an operating-system error, and the `errno`
//! module's values on the platform Pietto runs on.
//!
//! On POSIX an `OSError` carries the C `errno` unchanged. On Windows CPython builds the
//! `OSError` from the Windows error code (`winerror`) and derives `errno` with
//! `winerror_to_errno` (`PC/errmap.h`); the subclass (`FileNotFoundError`,
//! `PermissionError`, ...) follows that errno. Rust's [`std::io::Error::raw_os_error`] is the
//! Windows error code there, so callers that test or print `error.errno` go through [`errno`].
//!
//! ```
//! use pyvalue::oserror::{self, codes};
//! let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
//! assert_eq!(oserror::errno(&missing), None);
//! assert_eq!(oserror::winerror_to_errno(2), codes::windows::ENOENT);
//! assert_eq!(oserror::winerror_to_errno(267), codes::windows::ENOTDIR);
//! assert_eq!(oserror::winerror_to_errno(123), codes::windows::EINVAL);
//! ```

/// `error.errno` of an `OSError` built from `error`: `None` when it carries no OS code.
#[must_use]
pub fn errno(error: &std::io::Error) -> Option<i32> {
    let code = error.raw_os_error()?;
    Some(if cfg!(windows) { winerror_to_errno(code) } else { code })
}

/// CPython 3.13's `winerror_to_errno` (`PC/errmap.h`), returning the Windows CRT's errno values.
///
/// shortcut: CRT-raised errors (`os.open`, `os.read`, builtin `open`) use the CRT's
/// `_dosmaperr`, which differs only for codes 267, 232 and 1113 (EINVAL there); those do not
/// arise from the CRT calls Pietto makes. Upgrade if a corpus cell shows one.
#[must_use]
pub const fn winerror_to_errno(winerror: i32) -> i32 {
    use codes::windows as e;
    // FACILITY_WIN32 HRESULTs carry the Windows error code in their low word.
    #[allow(clippy::cast_possible_wrap)] // the HRESULT bit pattern 0x8007xxxx
    let winerror =
        if winerror & (0xFFFF_0000_u32 as i32) == (0x8007_0000_u32 as i32) { winerror & 0xFFFF } else { winerror };
    if winerror >= 10_000 && winerror < 12_000 {
        // Winsock codes are errno values; WSAEINTR, WSAEBADF, WSAEACCES, WSAEFAULT, WSAEINVAL
        // and WSAEMFILE are the C errno plus 10000.
        return match winerror {
            10_004 | 10_009 | 10_013 | 10_014 | 10_022 | 10_024 => winerror - 10_000,
            _ => winerror,
        };
    }
    match winerror {
        2 | 3 | 15 | 18 | 53 | 67 | 161 | 206 => e::ENOENT,
        10 => e::E2BIG,
        11 | 188..=202 => e::ENOEXEC,
        6 | 114 | 130 => e::EBADF,
        128 | 129 => e::ECHILD,
        89 | 164 | 215 => e::EAGAIN,
        7 | 8 | 9 | 1816 => e::ENOMEM,
        5 | 16 | 19..=34 | 35 | 36 | 65 | 82 | 83 | 108 | 132 | 158 | 167 => e::EACCES,
        80 | 183 => e::EEXIST,
        17 => e::EXDEV,
        267 => e::ENOTDIR,
        4 => e::EMFILE,
        112 => e::ENOSPC,
        109 | 232 => e::EPIPE,
        145 => e::ENOTEMPTY,
        1113 => e::EILSEQ,
        _ => e::EINVAL,
    }
}

/// The `errno` module's values that Pietto tests or prints.
pub mod codes {
    #[cfg(windows)]
    pub use windows::*;

    #[cfg(not(windows))]
    pub use posix::*;

    /// Values shared by Linux and macOS.
    #[cfg(not(windows))]
    mod posix {
        #[cfg(target_os = "macos")]
        pub use super::macos::*;

        #[cfg(not(target_os = "macos"))]
        pub use super::linux::*;

        /// `errno.EPERM`
        pub const EPERM: i32 = 1;
        /// `errno.ENOENT`
        pub const ENOENT: i32 = 2;
        /// `errno.EIO`
        pub const EIO: i32 = 5;
        /// `errno.EBADF`
        pub const EBADF: i32 = 9;
        /// `errno.EACCES`
        pub const EACCES: i32 = 13;
        /// `errno.EEXIST`
        pub const EEXIST: i32 = 17;
        /// `errno.ENOTDIR`
        pub const ENOTDIR: i32 = 20;
        /// `errno.EISDIR`
        pub const EISDIR: i32 = 21;
        /// `errno.EINVAL`
        pub const EINVAL: i32 = 22;
        /// `errno.ENOSPC`
        pub const ENOSPC: i32 = 28;
        /// `errno.EROFS`
        pub const EROFS: i32 = 30;
    }

    /// Linux values that differ from macOS.
    #[cfg(not(target_os = "macos"))]
    pub mod linux {
        /// `errno.ENAMETOOLONG`
        pub const ENAMETOOLONG: i32 = 36;
        /// `errno.ELOOP`
        pub const ELOOP: i32 = 40;
    }

    /// macOS values that differ from Linux.
    #[cfg(target_os = "macos")]
    pub mod macos {
        /// `errno.ENAMETOOLONG`
        pub const ENAMETOOLONG: i32 = 63;
        /// `errno.ELOOP`
        pub const ELOOP: i32 = 62;
    }

    /// The Windows CRT's values (`errno.h` of the Universal CRT), on every platform so that
    /// [`super::winerror_to_errno`] is testable anywhere.
    #[allow(missing_docs)]
    pub mod windows {
        pub const EPERM: i32 = 1;
        pub const ENOENT: i32 = 2;
        pub const ESRCH: i32 = 3;
        pub const EINTR: i32 = 4;
        pub const EIO: i32 = 5;
        pub const E2BIG: i32 = 7;
        pub const ENOEXEC: i32 = 8;
        pub const EBADF: i32 = 9;
        pub const ECHILD: i32 = 10;
        pub const EAGAIN: i32 = 11;
        pub const ENOMEM: i32 = 12;
        pub const EACCES: i32 = 13;
        pub const EEXIST: i32 = 17;
        pub const EXDEV: i32 = 18;
        pub const ENOTDIR: i32 = 20;
        pub const EISDIR: i32 = 21;
        pub const EINVAL: i32 = 22;
        pub const EMFILE: i32 = 24;
        pub const ENOSPC: i32 = 28;
        pub const EROFS: i32 = 30;
        pub const EPIPE: i32 = 32;
        pub const ENAMETOOLONG: i32 = 38;
        pub const ENOTEMPTY: i32 = 41;
        pub const EILSEQ: i32 = 42;
        // CPython's `errno` module prefers the Winsock values for these (`WSAE*`).
        pub const ELOOP: i32 = 10_062;
        pub const EWOULDBLOCK: i32 = 10_035;
        pub const EINPROGRESS: i32 = 10_036;
        pub const EALREADY: i32 = 10_037;
        pub const ECONNABORTED: i32 = 10_053;
        pub const ECONNRESET: i32 = 10_054;
        pub const ESHUTDOWN: i32 = 10_058;
        pub const ETIMEDOUT: i32 = 10_060;
        pub const ECONNREFUSED: i32 = 10_061;
    }
}

#[cfg(test)]
mod tests {
    use super::codes::windows as e;
    use super::winerror_to_errno;

    #[test]
    fn winerror_classes() {
        assert_eq!(winerror_to_errno(5), e::EACCES);
        assert_eq!(winerror_to_errno(32), e::EACCES);
        assert_eq!(winerror_to_errno(3), e::ENOENT);
        assert_eq!(winerror_to_errno(183), e::EEXIST);
        assert_eq!(winerror_to_errno(145), e::ENOTEMPTY);
        assert_eq!(winerror_to_errno(87), e::EINVAL);
        #[allow(clippy::cast_possible_wrap)]
        let hresult = 0x8007_0005_u32 as i32;
        assert_eq!(winerror_to_errno(hresult), e::EACCES);
        assert_eq!(winerror_to_errno(10_013), e::EACCES);
        assert_eq!(winerror_to_errno(10_054), 10_054);
    }
}
