//! `pathlib.PurePosixPath` as Pietto shows and orders paths: `str(p)` drops
//! `.` components, repeated and trailing slashes (keeping `..` and a leading
//! `//`), and paths order by their `/`-separated components, which differs
//! from plain string order (`a/b.py`, `a-b.py`, `a.py` as paths; `a-b.py`,
//! `a.py`, `a/b.py` as strings, [`PyStr`]'s own order). [`PureWindowsPath`] is
//! CPython 3.13's Windows flavour, and [`PurePath`] the one `pathlib.Path` uses
//! on the platform Pietto runs on; both have the same methods.

use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use crate::{PyError, PyStr};

/// `pathlib.PurePath` of the running platform: [`PureWindowsPath`] on Windows,
/// [`PurePosixPath`] elsewhere.
#[cfg(windows)]
pub type PurePath = PureWindowsPath;
/// `pathlib.PurePath` of the running platform: [`PureWindowsPath`] on Windows,
/// [`PurePosixPath`] elsewhere.
#[cfg(not(windows))]
pub type PurePath = PurePosixPath;

/// `quote_from_bytes(bytes, safe="/")`.
fn quote_path(bytes: &[u8], out: &mut String) {
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
}

/// A `PurePosixPath`: its root (`""`, `"/"` or `"//"`) and its components.
///
/// ```
/// use pyvalue::path::PurePosixPath;
/// use pyvalue::PyStr;
/// let p = |t: &str| PurePosixPath::new(&PyStr::from(t));
/// assert_eq!(p(".//sub/./t.pietto/").to_pystr(), PyStr::from("sub/t.pietto"));
/// assert_eq!(p("sub/../t").to_pystr(), PyStr::from("sub/../t"));
/// assert_eq!(p("").to_pystr(), PyStr::from("."));
/// assert_eq!(p("///a").to_pystr(), PyStr::from("/a"));
/// assert_eq!(p("//a").to_pystr(), PyStr::from("//a"));
/// assert!(p("a/b.py") < p("a-b.py") && p("a-b.py") < p("a.py"));
/// assert!(PyStr::from("a.py") < PyStr::from("a/b.py"));
/// ```
#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "forge-seam"), derive(PartialEq, Eq, Hash))]
pub struct PurePosixPath {
    root: &'static str,
    tail: Vec<PyStr>,
}

impl PurePosixPath {
    /// `PurePosixPath(text)` (posixpath.splitroot, then the non-empty, non-`.` components).
    #[must_use]
    pub fn new(text: &PyStr) -> Self {
        let b = text.as_surrogatepass_bytes();
        let (root, rel) = match b {
            [b'/', b'/', rest @ ..] if rest.first() != Some(&b'/') => ("//", rest),
            [b'/', rest @ ..] => ("/", rest),
            _ => ("", b),
        };
        // `/` never occurs inside a multi-byte sequence, so the byte split is a code-point split.
        let tail = rel
            .split(|&c| c == b'/')
            .filter(|part| !part.is_empty() && *part != b".")
            .map(|part| PyStr::from_surrogatepass_bytes(part).unwrap_or_default())
            .collect();
        Self { root, tail }
    }

    /// `str(p)` / `p.as_posix()`.
    #[must_use]
    pub fn to_pystr(&self) -> PyStr {
        let mut out = PyStr::from(self.root);
        for (k, part) in self.tail.iter().enumerate() {
            if k > 0 {
                out.push_str("/");
            }
            out.push_pystr(part);
        }
        if out.is_empty() {
            out.push_str(".");
        }
        out
    }

    /// `p.parts`: the root (when there is one), then the components.
    #[must_use]
    pub fn parts(&self) -> Vec<PyStr> {
        let root = (!self.root.is_empty()).then(|| PyStr::from(self.root));
        root.into_iter().chain(self.tail.iter().cloned()).collect()
    }

    /// `p.is_absolute()`.
    #[must_use]
    pub fn is_absolute(&self) -> bool {
        !self.root.is_empty()
    }

    /// `p.as_posix()`.
    #[must_use]
    pub fn as_posix(&self) -> PyStr {
        self.to_pystr()
    }

    /// `p / segment` (`posixpath.join`).
    #[must_use]
    pub fn join(&self, segment: &PyStr) -> Self {
        let mut path = self.to_pystr();
        if segment.as_surrogatepass_bytes().starts_with(b"/") {
            path = segment.clone();
        } else {
            if !path.as_surrogatepass_bytes().ends_with(b"/") {
                path.push_str("/");
            }
            path.push_pystr(segment);
        }
        Self::new(&path)
    }

    fn parent_at(&self, len: usize) -> Self {
        Self { root: self.root, tail: self.tail[..len].to_vec() }
    }

    /// `p.is_relative_to(other)`: `other == p or other in p.parents`.
    #[must_use]
    pub fn is_relative_to(&self, other: &Self) -> bool {
        (0..=self.tail.len()).any(|len| self.parent_at(len) == *other)
    }

    /// `p.relative_to(other)`, `None` where Python raises `ValueError`.
    #[must_use]
    pub fn relative_to(&self, other: &Self) -> Option<Self> {
        let tail = self.tail.get(other.tail.len()..).unwrap_or_default().to_vec();
        self.is_relative_to(other).then_some(Self { root: "", tail })
    }

    /// `p.as_uri()`; `os.fsencode` is [`crate::os::fs_codec`] with `surrogateescape`.
    ///
    /// # Errors
    /// Python's `ValueError` for a relative path, and `os.fsencode`'s `UnicodeEncodeError`.
    pub fn as_uri(&self) -> Result<PyStr, PyError> {
        if !self.is_absolute() {
            return Err(relative_uri());
        }
        let bytes = crate::os::fs_codec().encode(&self.to_pystr())?;
        let mut uri = String::from("file://");
        quote_path(&bytes, &mut uri);
        Ok(PyStr::from(uri))
    }
}

/// Test seam (feature `forge-seam`, dev-dependencies only): while [`forge_seam::fold_case`] is on
/// in a thread, its POSIX paths compare and hash as `str(p).lower()`, as the Python tests'
/// `FoldedPath` (a `Path` whose `__eq__`/`__hash__` ignore letter case, as on Windows). Order is
/// unchanged, as `FoldedPath` keeps `__lt__`.
#[cfg(feature = "forge-seam")]
pub mod forge_seam {
    use std::cell::Cell;
    use std::hash::{Hash, Hasher};

    use super::PurePosixPath;

    thread_local! {
        static FOLD: Cell<bool> = const { Cell::new(false) };
    }

    /// Turn folding on or off in this thread; returns the previous setting.
    pub fn fold_case(on: bool) -> bool {
        FOLD.with(|fold| fold.replace(on))
    }

    fn key(path: &PurePosixPath) -> Result<crate::PyStr, (&'static str, &[crate::PyStr])> {
        if FOLD.with(Cell::get) { Ok(crate::unicode::lower(&path.to_pystr())) } else { Err((path.root, &path.tail)) }
    }

    impl PartialEq for PurePosixPath {
        fn eq(&self, other: &Self) -> bool {
            key(self) == key(other)
        }
    }

    impl Eq for PurePosixPath {}

    impl Hash for PurePosixPath {
        fn hash<H: Hasher>(&self, state: &mut H) {
            key(self).hash(state);
        }
    }
}

impl Ord for PurePosixPath {
    /// `PurePath.__lt__`: `str(p).split("/")` compared as lists.
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b) = (self.to_pystr(), other.to_pystr());
        a.as_surrogatepass_bytes().split(|&c| c == b'/').cmp(b.as_surrogatepass_bytes().split(|&c| c == b'/'))
    }
}

impl PartialOrd for PurePosixPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A `PureWindowsPath` (CPython 3.13 `pathlib` over `ntpath.splitroot`): its drive, root (`""` or
/// `"\\"`) and components, kept as code points so the drive test sees the second code point.
///
/// ```
/// use pyvalue::path::PureWindowsPath;
/// use pyvalue::PyStr;
/// let p = |t: &str| PureWindowsPath::new(&PyStr::from(t)).to_pystr();
/// assert_eq!(p("src/./a.pietto"), PyStr::from(r"src\a.pietto"));
/// assert_eq!(p("c:/x//y/"), PyStr::from(r"c:\x\y"));
/// assert_eq!(p("//server/share/x"), PyStr::from(r"\\server\share\x"));
/// assert_eq!(p("//server/share"), PyStr::from(r"\\server\share\"));
/// assert_eq!(p("./c:x"), PyStr::from(r".\c:x"));
/// assert_eq!(p(""), PyStr::from("."));
/// let q = |t: &str| PureWindowsPath::new(&PyStr::from(t));
/// assert_eq!(q("C:/Src/A.pietto"), q(r"c:\src\a.PIETTO"));
/// assert_eq!(q(r"C:\w\Src\a").relative_to(&q("c:/W")).unwrap().to_pystr(), PyStr::from(r"Src\a"));
/// assert_eq!(q("c:/w/x y").as_uri().unwrap(), PyStr::from("file:///c:/w/x%20y"));
/// assert!(q("//h/s").is_absolute() && !q("/x").is_absolute() && !q("c:x").is_absolute());
/// ```
#[derive(Clone, Debug)]
pub struct PureWindowsPath {
    /// `_raw_path`: what `/` joins to, as Python joins the unnormalized text.
    raw: Vec<u32>,
    drive: Vec<u32>,
    root: bool,
    tail: Vec<Vec<u32>>,
}

const BACKSLASH: u32 = 0x5C;

/// `PurePath.as_uri`'s `ValueError` for a relative path.
fn relative_uri() -> PyError {
    PyError::new(crate::PyErrorKind::ValueError, "relative path can't be expressed as a file URI")
}

/// `ntpath.splitroot` of a path whose `/` are already `\`.
fn nt_splitroot(p: &[u32]) -> (&[u32], &[u32], &[u32]) {
    let find = |from: usize| p.iter().skip(from).position(|&c| c == BACKSLASH).map(|i| i + from);
    if p.first() == Some(&BACKSLASH) {
        if p.get(1) == Some(&BACKSLASH) {
            // `normp[:8].upper() == '\\\\?\\UNC\\'`: only ASCII letters uppercase to U, N or C.
            let unc = p.len() >= 8
                && p[..8]
                    .iter()
                    .zip(r"\\?\UNC\".bytes())
                    .all(|(&c, e)| c == u32::from(e) || c == u32::from(e.to_ascii_lowercase()));
            let Some(index) = find(if unc { 8 } else { 2 }) else {
                return (p, &[], &[]);
            };
            let Some(index2) = find(index + 1) else {
                return (p, &[], &[]);
            };
            return (&p[..index2], &p[index2..=index2], &p[index2 + 1..]);
        }
        return (&[], &p[..1], &p[1..]);
    }
    if p.get(1) == Some(&u32::from(b':')) {
        if p.get(2) == Some(&BACKSLASH) {
            return (&p[..2], &p[2..3], &p[3..]);
        }
        return (&p[..2], &[], &p[2..]);
    }
    (&[], &[], p)
}

/// `ntpath.splitroot` of any text: drive, root and rest, sliced from `p` itself.
fn nt_splitroot_raw(p: &[u32]) -> (&[u32], &[u32], &[u32]) {
    let normp: Vec<u32> = p.iter().map(|&c| if c == u32::from(b'/') { BACKSLASH } else { c }).collect();
    let (drive, root, _) = nt_splitroot(&normp);
    let (drive, root) = (drive.len(), drive.len() + root.len());
    (&p[..drive], &p[drive..root], &p[root..])
}

fn is_nt_sep(c: u32) -> bool {
    c == BACKSLASH || c == u32::from(b'/')
}

/// `ntpath.isabs(text)` (3.13): a drive with a root, or a leading `\\` (UNC and device paths).
#[must_use]
pub fn ntpath_isabs(text: &PyStr) -> bool {
    let s: Vec<u32> = text.code_points().take(3).collect();
    (s.get(1) == Some(&u32::from(b':')) && s.get(2).copied().is_some_and(is_nt_sep))
        || (s.len() >= 2 && is_nt_sep(s[0]) && is_nt_sep(s[1]))
}

/// `ntpath.normpath(text)` (the pure-Python 3.13 one; Windows runs `nt._path_normpath`, its C
/// twin).
#[must_use]
pub fn ntpath_normpath(text: &PyStr) -> PyStr {
    let path: Vec<u32> = text.code_points().map(|c| if c == u32::from(b'/') { BACKSLASH } else { c }).collect();
    let (drive, root, rest) = nt_splitroot(&path);
    let mut comps: Vec<&[u32]> = rest.split(|&c| c == BACKSLASH).collect();
    let (dot, dotdot): (&[u32], &[u32]) = (&[0x2E], &[0x2E, 0x2E]);
    let mut i = 0;
    while i < comps.len() {
        if comps[i].is_empty() || comps[i] == dot {
            comps.remove(i);
        } else if comps[i] == dotdot {
            if i > 0 && comps[i - 1] != dotdot {
                comps.drain(i - 1..=i);
                i -= 1;
            } else if i == 0 && !root.is_empty() {
                comps.remove(i);
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    if drive.is_empty() && root.is_empty() && comps.is_empty() {
        comps.push(dot);
    }
    let mut out: Vec<u32> = [drive, root].concat();
    out.extend(comps.join(&BACKSLASH));
    PyStr::from_code_points(out).unwrap_or_default()
}

/// `ntpath.join(path, segment)`.
#[must_use]
pub fn ntpath_join(path: &PyStr, segment: &PyStr) -> PyStr {
    let (path, segment): (Vec<u32>, Vec<u32>) = (path.code_points().collect(), segment.code_points().collect());
    PyStr::from_code_points(nt_join(&path, &segment)).unwrap_or_default()
}

/// `pathlib.Path.joinpath(part)` for one part of a `/`-split relative path: `ntpath.join` on
/// Windows, where a part with a drive but no root on the path's own drive (`c:x` under
/// `C:\pkg`) continues the path (`c:\pkg\x`) and `PathBuf::push` would replace it; elsewhere
/// `PathBuf::push` of the part's `os.fsencode`, so that a path of many parts is copied once.
///
/// # Errors
/// The `UnicodeEncodeError` of `os.fsencode(part)` (never on Windows).
pub fn joinpath(path: std::path::PathBuf, part: &PyStr) -> Result<std::path::PathBuf, crate::PyError> {
    #[cfg(windows)]
    return crate::os::fsencode(&ntpath_join(&crate::os::fsdecode(path.as_os_str()), part));
    #[cfg(not(windows))]
    {
        let mut path = path;
        path.push(crate::os::fsencode(part)?);
        Ok(path)
    }
}

/// `ntpath.split(path)`: the head, its trailing separators dropped, and the last component.
#[must_use]
pub fn ntpath_split(path: &PyStr) -> (PyStr, PyStr) {
    let path: Vec<u32> = path.code_points().collect();
    let (drive, root, rest) = nt_splitroot_raw(&path);
    let i = rest.iter().rposition(|&c| is_nt_sep(c)).map_or(0, |i| i + 1);
    let head = rest[..i].iter().rposition(|&c| !is_nt_sep(c)).map_or(0, |end| end + 1);
    let text = |cps: Vec<u32>| PyStr::from_code_points(cps).unwrap_or_default();
    (text([drive, root, &rest[..head]].concat()), text(rest[i..].to_vec()))
}

fn nt_join(path: &[u32], segment: &[u32]) -> Vec<u32> {
    let (drive, root, rest) = nt_splitroot_raw(path);
    let (mut result_drive, mut result_root, mut result_path) = (drive.to_vec(), root.to_vec(), rest.to_vec());
    let (p_drive, p_root, p_path) = nt_splitroot_raw(segment);
    let lower =
        |text: &[u32]| crate::unicode::lower(&PyStr::from_code_points(text.iter().copied()).unwrap_or_default());
    if !p_root.is_empty() {
        if !p_drive.is_empty() || result_drive.is_empty() {
            result_drive = p_drive.to_vec();
        }
        return [result_drive.as_slice(), p_root, p_path].concat();
    }
    if !p_drive.is_empty() && p_drive != result_drive.as_slice() {
        if lower(p_drive) != lower(&result_drive) {
            return segment.to_vec();
        }
        result_drive = p_drive.to_vec();
    }
    if result_path.last().is_some_and(|&c| !is_nt_sep(c)) {
        result_path.push(BACKSLASH);
    }
    result_path.extend_from_slice(p_path);
    let colon_or_sep = |c: u32| c == u32::from(b':') || is_nt_sep(c);
    if !result_path.is_empty() && result_root.is_empty() && result_drive.last().is_some_and(|&c| !colon_or_sep(c)) {
        result_root = vec![BACKSLASH];
    }
    [result_drive, result_root, result_path].concat()
}

impl PureWindowsPath {
    /// `PureWindowsPath(text)` (`PurePath._parse_path`).
    #[must_use]
    pub fn new(text: &PyStr) -> Self {
        let path: Vec<u32> = text.code_points().map(|c| if c == u32::from(b'/') { BACKSLASH } else { c }).collect();
        let (drive, root, rel) = nt_splitroot(&path);
        let mut root = !root.is_empty();
        if !root && drive.first() == Some(&BACKSLASH) && drive.last() != Some(&BACKSLASH) {
            let parts: Vec<&[u32]> = drive.split(|&c| c == BACKSLASH).collect();
            // `drv_parts[2] not in '?.'`: a substring test, so also not '' or '?.'.
            let device = |part: &[u32]| part.is_empty() || part == [0x3F] || part == [0x2E] || part == [0x3F, 0x2E];
            root = (parts.len() == 4 && !device(parts[2])) || parts.len() == 6;
        }
        let tail = rel
            .split(|&c| c == BACKSLASH)
            .filter(|part| !part.is_empty() && *part != [0x2E])
            .map(<[u32]>::to_vec)
            .collect();
        Self { raw: text.code_points().collect(), drive: drive.to_vec(), root, tail }
    }

    /// `str(p)` (`_format_parsed_parts(...) or '.'`).
    #[must_use]
    pub fn to_pystr(&self) -> PyStr {
        let mut out: Vec<u32> = self.drive.clone();
        if self.root {
            out.push(BACKSLASH);
        }
        // A first component that `splitdrive` reads as a drive gets a leading `.`.
        let dotted = self.drive.is_empty()
            && !self.root
            && self.tail.first().is_some_and(|first| first.get(1) == Some(&u32::from(b':')));
        if dotted {
            out.push(u32::from(b'.'));
        }
        for (k, part) in self.tail.iter().enumerate() {
            if k > 0 || dotted {
                out.push(BACKSLASH);
            }
            out.extend_from_slice(part);
        }
        if out.is_empty() {
            out.push(u32::from(b'.'));
        }
        PyStr::from_code_points(out).unwrap_or_default()
    }

    /// `p.parts`: the drive and root together (when either is there), then the components.
    #[must_use]
    pub fn parts(&self) -> Vec<PyStr> {
        let mut anchor = self.drive.clone();
        if self.root {
            anchor.push(BACKSLASH);
        }
        let anchor = (!anchor.is_empty()).then_some(anchor);
        anchor
            .into_iter()
            .chain(self.tail.iter().cloned())
            .map(|part| PyStr::from_code_points(part).unwrap_or_default())
            .collect()
    }

    /// `str(p).lower()`, the key of `==` and `hash`.
    fn normcase(&self) -> PyStr {
        crate::unicode::lower(&self.to_pystr())
    }

    /// `p.is_absolute()`: `ntpath.isabs(str(p))`.
    #[must_use]
    pub fn is_absolute(&self) -> bool {
        ntpath_isabs(&self.to_pystr())
    }

    /// `p.as_posix()`.
    #[must_use]
    pub fn as_posix(&self) -> PyStr {
        let text = self.to_pystr();
        PyStr::from_code_points(text.code_points().map(|c| if c == BACKSLASH { u32::from(b'/') } else { c }))
            .unwrap_or_default()
    }

    /// `p / segment` (`ntpath.join`).
    #[must_use]
    pub fn join(&self, segment: &PyStr) -> Self {
        let segment: Vec<u32> = segment.code_points().collect();
        Self::new(&PyStr::from_code_points(nt_join(&self.raw, &segment)).unwrap_or_default())
    }

    /// `_from_parsed_parts`: its text is the formatted path.
    fn from_parts(drive: Vec<u32>, root: bool, tail: Vec<Vec<u32>>) -> Self {
        let mut path = Self { raw: Vec::new(), drive, root, tail };
        path.raw = path.to_pystr().code_points().collect();
        path
    }

    fn parent_at(&self, len: usize) -> Self {
        Self::from_parts(self.drive.clone(), self.root, self.tail[..len].to_vec())
    }

    /// `p.is_relative_to(other)`: `other == p or other in p.parents`, ignoring case.
    #[must_use]
    pub fn is_relative_to(&self, other: &Self) -> bool {
        (0..=self.tail.len()).any(|len| self.parent_at(len) == *other)
    }

    /// `p.relative_to(other)`, `None` where Python raises `ValueError`.
    #[must_use]
    pub fn relative_to(&self, other: &Self) -> Option<Self> {
        let tail = self.tail.get(other.tail.len()..).unwrap_or_default().to_vec();
        self.is_relative_to(other).then(|| Self::from_parts(Vec::new(), false, tail))
    }

    /// `p.as_uri()`; `os.fsencode` is Windows' UTF-8 with `surrogatepass`, which never fails.
    ///
    /// # Errors
    /// Python's `ValueError` for a relative path.
    pub fn as_uri(&self) -> Result<PyStr, PyError> {
        if !self.is_absolute() {
            return Err(relative_uri());
        }
        let local = self.drive.len() == 2 && self.drive[1] == u32::from(b':');
        // 'file:///c:' + quoted 'as_posix()[2:]' on a drive, else 'file:' + quoted 'as_posix()'.
        let mut uri = PyStr::from(if local { "file:///" } else { "file:" });
        let posix: Vec<u32> = self.as_posix().code_points().collect();
        let path = if local {
            self.drive.iter().for_each(|&c| uri.push(c));
            &posix[2..]
        } else {
            &posix[..]
        };
        let mut quoted = String::new();
        quote_path(
            PyStr::from_code_points(path.iter().copied()).unwrap_or_default().as_surrogatepass_bytes(),
            &mut quoted,
        );
        uri.push_str(&quoted);
        Ok(uri)
    }
}

impl PartialEq for PureWindowsPath {
    fn eq(&self, other: &Self) -> bool {
        self.normcase() == other.normcase()
    }
}

impl Eq for PureWindowsPath {}

impl Hash for PureWindowsPath {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.normcase().hash(state);
    }
}

impl Ord for PureWindowsPath {
    /// `PurePath.__lt__`: `str(p).lower().split("\\")` compared as lists.
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b) = (self.normcase(), other.normcase());
        let split = |text: &PyStr| -> Vec<Vec<u32>> {
            text.code_points().collect::<Vec<u32>>().split(|&c| c == BACKSLASH).map(<[u32]>::to_vec).collect()
        };
        split(&a).cmp(&split(&b))
    }
}

impl PartialOrd for PureWindowsPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `str(pathlib.Path(text))` on the platform Pietto runs on: `WindowsPath` on Windows,
/// `PosixPath` elsewhere.
#[must_use]
pub fn path_str(text: &PyStr) -> PyStr {
    if cfg!(windows) { PureWindowsPath::new(text).to_pystr() } else { PurePosixPath::new(text).to_pystr() }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use std::path::Path;

    /// `PureWindowsPath(r"C:\pkg\dir").joinpath(part)` (CPython 3.13.13): a part on the path's
    /// own drive continues it under the part's spelling, another drive replaces it (lane
    /// winparity, w84 TRUST-6).
    #[test]
    fn joinpath_continues_the_path_for_a_part_on_its_own_drive() {
        let root = Path::new(r"C:\pkg\dir");
        for (part, joined) in
            [("c:x.pietto", r"c:\pkg\dir\x.pietto"), ("d:x.pietto", "d:x.pietto"), ("x.pietto", r"C:\pkg\dir\x.pietto")]
        {
            let path = super::joinpath(root.to_path_buf(), &crate::PyStr::from(part)).unwrap();
            assert_eq!(path.as_os_str(), joined, "{part}");
        }
    }
}

#[cfg(all(test, not(windows)))]
mod posix_tests {
    /// Each part goes behind the last in one buffer: a package manifest can name a path of
    /// 500,000 parts, and a copy for each would take their square.
    #[test]
    fn joinpath_writes_every_part_into_one_buffer() {
        let mut path = std::path::PathBuf::with_capacity(4096);
        path.push("/pkg");
        let buffer = path.as_os_str().as_encoded_bytes().as_ptr();
        for _ in 0..1000 {
            path = super::joinpath(path, &crate::PyStr::from("d")).unwrap();
        }
        assert_eq!(path.as_os_str().to_str().unwrap(), format!("/pkg{}", "/d".repeat(1000)));
        assert_eq!(path.as_os_str().as_encoded_bytes().as_ptr(), buffer);
    }
}
