//! `PyStr` as the one carrier of Python text (lane carryfix): exact `From`, code-point order and
//! search, the `fsdecode`/`fsencode` pair and `as_uri`'s errors.

use pyvalue::{PyErrorKind, PyStr};

const POOL: [u32; 28] = [
    0, 0x2F, 0x41, 0x7F, 0x80, 0xFF, 0xD7FE, 0xD7FF, 0xD800, 0xDBFF, 0xDC00, 0xDC80, 0xDCFF, 0xDFFF, 0xE000, 0xFF41,
    0xFFFD, 0xFFFF, 0x1_0000, 0x1_F600, 0x10_D7FE, 0x10_D7FF, 0x10_D800, 0x10_DC80, 0x10_DCFF, 0x10_DFFF, 0x10_E000,
    0x10_FFFF,
];

fn strings() -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new()];
    for &a in &POOL {
        out.push(vec![a]);
        for &b in &POOL {
            out.push(vec![a, b]);
        }
    }
    out
}

fn py(points: &[u32]) -> PyStr {
    PyStr::from_code_points(points.iter().copied()).unwrap()
}

#[test]
fn from_str_keeps_every_plane_16_code_point() {
    for point in 0x10_D800..=0x10_DFFF {
        let text = char::from_u32(point).unwrap().to_string();
        assert_eq!(PyStr::from(text.as_str()).as_str(), Some(text.as_str()));
        assert_eq!(PyStr::from(text.clone()).code_points().collect::<Vec<_>>(), [point]);
    }
}

#[test]
fn order_and_contains_are_code_point_order_and_search() {
    let all = strings();
    for a in &all {
        for b in &all {
            assert_eq!(py(a).cmp(&py(b)), a.cmp(b), "{a:x?} {b:x?}");
            let found = b.is_empty() || a.windows(b.len()).any(|w| w == b.as_slice());
            assert_eq!(py(a).contains(&py(b)), found, "{a:x?} {b:x?}");
        }
    }
    assert!(!py(&[0xD83D, 0xDE00]).contains(&py(&[0x1_F600])));
}

#[test]
fn eq_str_is_byte_equality() {
    assert!("a\u{10dcff}" == "a\u{10dcff}");
    assert!(py(&[0x61, 0xDCFF]) != "a\u{10dcff}");
}

#[cfg(unix)]
#[test]
fn fsdecode_then_fsencode_round_trips_bytes() {
    use std::os::unix::ffi::OsStrExt as _;
    for bytes in [&b"\xff"[..], b"\x80", b"\xf4\x8d\xb2\x80", b"\xed\x9f\xbf", b"p\xffq.pietto"] {
        let name = pyvalue::os::fsdecode(std::ffi::OsStr::from_bytes(bytes));
        assert_eq!(pyvalue::os::fsencode(&name).unwrap().as_os_str().as_bytes(), bytes);
    }
    assert_eq!(pyvalue::os::fsdecode(std::ffi::OsStr::from_bytes(b"\xf4\x8d\xb2\x80")), "\u{10dc80}");
    let error = pyvalue::os::fsencode(&py(&[0xD800])).unwrap_err();
    assert_eq!(error.kind, PyErrorKind::UnicodeEncodeError);
}

#[test]
fn posix_as_uri_errors_as_python() {
    use pyvalue::path::PurePosixPath;
    let path = |points: &[u32]| PurePosixPath::new(&py(points));
    let text = |s: &str| s.chars().map(u32::from).collect::<Vec<_>>();
    let mut high = text("/r/a");
    high.push(0xD800);
    high.extend(text(".pietto"));
    assert_eq!(path(&high).as_uri().unwrap_err().kind, PyErrorKind::UnicodeEncodeError);
    let mut low = text("/r/a");
    low.push(0xDCFF);
    low.extend(text(".pietto"));
    assert_eq!(path(&low).as_uri().unwrap(), "file:///r/a%FF.pietto");
    let relative = path(&text("r/a.pietto")).as_uri().unwrap_err();
    assert_eq!(relative.kind, PyErrorKind::ValueError);
    assert_eq!(relative.message, "relative path can't be expressed as a file URI");
}

/// Lanes fscodec and fscodec2: a pair this crate does not serve goes through the host's codec
/// (R-W9-56), and a second pair that chooses another codec is refused with the one fixed text.
#[cfg(unix)]
#[test]
fn the_filesystem_codec_is_chosen_once() {
    use pyvalue::PyError;
    use pyvalue::os::{FsCodec, FsHook, fs_codec, set_fs_codec};
    fn decode(bytes: &[u8]) -> PyStr {
        PyStr::from_code_points(bytes.iter().map(|&b| 0x3000 + u32::from(b))).unwrap()
    }
    fn encode(_: &PyStr) -> Result<Vec<u8>, PyError> {
        Err(PyError { kind: PyErrorKind::UnicodeEncodeError, message: "hooked".to_owned() })
    }
    let host = FsHook { decode, encode };
    // The default (UTF-8) stays, so the other tests of this binary see no change.
    assert_eq!(set_fs_codec("utf-8", "surrogateescape", host), Ok(()));
    assert_eq!(
        set_fs_codec("euc_jp", "surrogateescape", host).unwrap_err(),
        "PIETTO_NATIVE_FS_ENCODING: the filesystem encoding 'euc_jp' with 'surrogateescape' is not \
         the one this process chose"
    );
    assert!(set_fs_codec("utf-8", "strict", host).is_err());
    assert!(set_fs_codec("ascii", "surrogateescape", host).is_err());
    assert_eq!(fs_codec(), FsCodec::Utf8);
    // Host is the installed hook, both ways.
    assert_eq!(FsCodec::Host.decode(b"\x01"), PyStr::from_code_points([0x3001]).unwrap());
    assert_eq!(FsCodec::Host.encode(&PyStr::from("a")).unwrap_err().message, "hooked");
}

#[test]
fn json_text_checks_syntax_without_number_or_object_conversion() {
    use pyvalue::json_read::is_json_text;
    assert!(is_json_text(&format!(r#" {{"x":{},"x":[1.23e9999,"{}",null]}} "#, "9".repeat(5000), '\u{96ea}')));
    assert!(is_json_text("null"));
    for bad in ["", "NaN", "-Infinity", "[1,]", "null null", "{\"x\":Infinity}", "[00]", "1e", "\"\\x\""] {
        assert!(!is_json_text(bad), "{bad}");
    }
}
