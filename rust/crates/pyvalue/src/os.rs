//! `os.urandom`: bytes from the OS CSPRNG (`getrandom(2)` on Linux, `ProcessPrng` on Windows),
//! the sources CPython 3.13 reads.

/// `os.urandom(size)`.
///
/// ```
/// assert_eq!(pyvalue::os::urandom(16).unwrap().len(), 16);
/// ```
///
/// # Errors
/// The OS error (`OSError`) when the CSPRNG fails.
pub fn urandom(size: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0_u8; size];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

/// The filesystem codec CPython 3.13 chose (`sys.getfilesystemencoding()` with
/// `sys.getfilesystemencodeerrors()`): one of the three this crate serves itself (lane fscodec),
/// or any other through CPython's own (lane fscodec2, lead ruling R-W9-56).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsCodec {
    /// `utf-8`: `surrogateescape` on POSIX (UTF-8 mode, every UTF-8 locale), `surrogatepass`
    /// on Windows, whose names are UTF-16.
    Utf8,
    /// `ascii` with `surrogateescape` (POSIX C locale without UTF-8 mode or coercion).
    Ascii,
    /// `iso8859-1` with `surrogateescape` (a Latin-1 locale).
    Latin1,
    /// Any other pair (`euc_jp`, `gb18030`, ...): CPython's codec through the [`FsHook`] that
    /// the native shell installs.
    Host,
}

/// CPython's own filesystem codec, which the native shell hands in (pyvalue stays free of PyO3).
///
/// GIL rule: each call attaches to the interpreter (takes the GIL) for its duration, so a caller
/// on a thread that does not hold the GIL waits for it. Such a caller must hold nothing that a
/// GIL holder may wait for: no lock that an attached native entry takes, and no thread that an
/// attached native entry joins. The native entries that reach a conversion run detached
/// (`py.detach`) before they lock or spawn anything (pietto-native's `fs_decode`).
#[derive(Clone, Copy, Debug)]
pub struct FsHook {
    /// `bytes.decode(encoding, errors)` of the process's pair, as `os.fsdecode`.
    pub decode: fn(&[u8]) -> crate::PyStr,
    /// `text.encode(encoding, errors)` of the process's pair, as `os.fsencode`; Err is its
    /// `UnicodeEncodeError`.
    pub encode: fn(&crate::PyStr) -> Result<Vec<u8>, crate::PyError>,
}

static FS_CODEC: std::sync::OnceLock<FsCodec> = std::sync::OnceLock::new();
static FS_HOOK: std::sync::OnceLock<FsHook> = std::sync::OnceLock::new();

/// The codec [`fsdecode`] and [`fsencode`] use.
///
/// shortcut: without [`set_fs_codec`] (the standalone binary) it is UTF-8, CPython's under UTF-8
/// mode and every UTF-8 locale; read the locale there when the binary must serve others.
#[must_use]
pub fn fs_codec() -> FsCodec {
    FS_CODEC.get().copied().unwrap_or(FsCodec::Utf8)
}

/// Choose the process's codec from `sys.getfilesystemencoding()` and
/// `sys.getfilesystemencodeerrors()` (the native module's init): a pair this crate serves stays
/// in Rust, any other goes through `host`, CPython's own codec.
///
/// `standalone_crate`: the codec is the process's, and in the one process that the merged
/// examples share, this hook would answer the reads of the others.
///
/// ```standalone_crate
/// # #[cfg(unix)] {
/// fn decode(_: &[u8]) -> pyvalue::PyStr { unreachable!() }
/// fn encode(_: &pyvalue::PyStr) -> Result<Vec<u8>, pyvalue::PyError> { unreachable!() }
/// let host = pyvalue::os::FsHook { decode, encode };
/// assert!(pyvalue::os::set_fs_codec("euc_jp", "surrogateescape", host).is_ok());
/// assert_eq!(pyvalue::os::fs_codec(), pyvalue::os::FsCodec::Host);
/// assert!(pyvalue::os::set_fs_codec("ascii", "surrogateescape", host).is_err());
/// # }
/// ```
///
/// # Errors
/// The one fixed refusal text, naming the pair, for a second pair that chooses another codec.
pub fn set_fs_codec(encoding: &str, errors: &str, host: FsHook) -> Result<(), String> {
    let codec = match (encoding, errors) {
        #[cfg(windows)]
        ("utf-8", "surrogatepass") => FsCodec::Utf8,
        #[cfg(not(windows))]
        ("utf-8", "surrogateescape") => FsCodec::Utf8,
        #[cfg(not(windows))]
        ("ascii", "surrogateescape") => FsCodec::Ascii,
        #[cfg(not(windows))]
        ("iso8859-1" | "latin-1", "surrogateescape") => FsCodec::Latin1,
        _ => FsCodec::Host,
    };
    // The hook first, so that no reader sees Host without it.
    FS_HOOK.get_or_init(|| host);
    if *FS_CODEC.get_or_init(|| codec) == codec {
        Ok(())
    } else {
        Err(format!(
            "PIETTO_NATIVE_FS_ENCODING: the filesystem encoding '{encoding}' with '{errors}' is not \
             the one this process chose"
        ))
    }
}

fn host() -> FsHook {
    *FS_HOOK.get().expect("set_fs_codec installs the hook before it chooses Host")
}

impl FsCodec {
    /// `bytes.decode(encoding, "surrogateescape")`; [`FsCodec::Host`] is the hook's.
    ///
    /// ```
    /// use pyvalue::{os::FsCodec, PyStr};
    /// let cps = |s: PyStr| s.code_points().collect::<Vec<_>>();
    /// assert_eq!(cps(FsCodec::Ascii.decode(b"\xc3\xa9")), [0xDCC3, 0xDCA9]);
    /// assert_eq!(cps(FsCodec::Latin1.decode(b"\xff")), [0xFF]);
    /// ```
    #[must_use]
    pub fn decode(self, bytes: &[u8]) -> crate::PyStr {
        let byte = |b: &u8| match self {
            Self::Ascii if *b >= 0x80 => 0xDC00 + u32::from(*b),
            _ => u32::from(*b),
        };
        match self {
            Self::Host => (host().decode)(bytes),
            Self::Utf8 => match std::str::from_utf8(bytes) {
                Ok(text) => crate::PyStr::from(text),
                Err(_) => crate::codec::decode_utf8(bytes, crate::codec::Errors::SurrogateEscape)
                    .expect("surrogateescape decodes every byte string"),
            },
            Self::Ascii | Self::Latin1 => {
                crate::PyStr::from_code_points(bytes.iter().map(byte)).expect("a byte or its escape is a code point")
            }
        }
    }

    /// `text.encode(encoding, "surrogateescape")`; [`FsCodec::Host`] is the hook's.
    ///
    /// ```
    /// use pyvalue::{os::FsCodec, PyStr};
    /// let s = PyStr::from_code_points([0x61, 0xDCFF, 0xE9]).unwrap();
    /// assert_eq!(FsCodec::Latin1.encode(&s).unwrap(), b"a\xff\xe9");
    /// let e = FsCodec::Ascii.encode(&s).unwrap_err();
    /// assert_eq!(e.message, "'ascii' codec can't encode character '\\xe9' in position 2: ordinal not in range(128)");
    /// ```
    ///
    /// # Errors
    /// `UnicodeEncodeError` for a code point the codec cannot write, over CPython's range: the
    /// rest of that run of code points at or above the limit.
    pub fn encode(self, text: &crate::PyStr) -> Result<Vec<u8>, crate::PyError> {
        let (encoding, limit) = match self {
            Self::Utf8 => return crate::codec::encode_utf8(text, crate::codec::Errors::SurrogateEscape),
            Self::Host => return (host().encode)(text),
            Self::Ascii => ("ascii", 0x80),
            Self::Latin1 => ("latin-1", 0x100),
        };
        let cps: Vec<u32> = text.code_points().collect();
        let mut out = Vec::with_capacity(cps.len());
        let mut i = 0;
        while i < cps.len() {
            let end = i + cps[i..].iter().take_while(|&&cp| cp >= limit).count();
            if end == i {
                out.push(u8::try_from(cps[i]).expect("below the limit"));
                i += 1;
                continue;
            }
            while i < end && (0xDC80..=0xDCFF).contains(&cps[i]) {
                out.push(u8::try_from(cps[i] - 0xDC00).expect("an escaped byte"));
                i += 1;
            }
            if i < end {
                let reason = format!("ordinal not in range({limit})");
                return Err(crate::codec::encode_error(encoding, &cps, i, end, &reason));
            }
        }
        Ok(out)
    }
}

/// `os.fsdecode(name)`: [`fs_codec`] with `surrogateescape` on POSIX, UTF-16 with its lone
/// surrogates kept on Windows.
///
/// ```
/// # #[cfg(unix)] {
/// use std::os::unix::ffi::OsStrExt as _;
/// use pyvalue::PyStr;
/// let name = pyvalue::os::fsdecode(std::ffi::OsStr::from_bytes(b"a\xff"));
/// assert_eq!(name, PyStr::from_code_points([0x61, 0xDCFF]).unwrap());
/// assert_eq!(pyvalue::os::fsencode(&name).unwrap().as_os_str().as_bytes(), b"a\xff");
/// assert!(pyvalue::os::fsencode(&PyStr::from_code_points([0xD800]).unwrap()).is_err());
/// # }
/// ```
#[must_use]
pub fn fsdecode(name: &std::ffi::OsStr) -> crate::PyStr {
    #[cfg(windows)]
    {
        if let Some(text) = name.to_str() {
            return crate::PyStr::from(text);
        }
        use std::os::windows::ffi::OsStrExt as _;
        let units: Vec<u16> = name.encode_wide().collect();
        crate::PyStr::from_code_points(char::decode_utf16(units).map(|unit| match unit {
            Ok(c) => u32::from(c),
            Err(error) => u32::from(error.unpaired_surrogate()),
        }))
        .expect("UTF-16 code points are in range")
    }
    #[cfg(not(windows))]
    fs_codec().decode(name.as_encoded_bytes())
}

/// `os.fsencode(text)` as a path: [`fs_codec`] with `surrogateescape` on POSIX, UTF-16 units
/// (lone surrogates included) on Windows.
///
/// # Errors
/// Python's `UnicodeEncodeError` (a `ValueError`) on POSIX, for a code point the codec cannot
/// write; never on Windows.
pub fn fsencode(text: &crate::PyStr) -> Result<std::path::PathBuf, crate::PyError> {
    #[cfg(windows)]
    {
        if let Some(text) = text.as_str() {
            return Ok(std::path::PathBuf::from(text));
        }
        use std::os::windows::ffi::OsStringExt as _;
        let mut wide = Vec::new();
        for point in text.code_points() {
            match char::from_u32(point) {
                Some(c) => wide.extend_from_slice(c.encode_utf16(&mut [0; 2])),
                None => wide.push(u16::try_from(point).expect("a surrogate is one UTF-16 unit")),
            }
        }
        Ok(std::ffi::OsString::from_wide(&wide).into())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStringExt as _;
        fs_codec().encode(text).map(|bytes| std::ffi::OsString::from_vec(bytes).into())
    }
}
