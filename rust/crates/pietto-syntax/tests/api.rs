//! The parser API's edges, against values the oracle printed (Pietto 191f0eed,
//! CPython 3.13.13): file reading, budgets, the BOM, `source_declares_concat`.

use pietto_syntax::parser_api::{ReadError, parse_file, parse_source, source_declares_concat};

/// `repr(path)`: Python doubles a Windows path's backslashes.
fn repr(path: &str) -> String {
    pyvalue::repr::repr_str(&pyvalue::PyStr::from(path))
}

fn reprs(diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>]) -> Vec<String> {
    diagnostics.iter().map(|d| d.repr()).collect()
}

fn scratch(name: &str, bytes: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("pietto-syntax-api-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("a scratch file");
    path.to_str().expect("UTF-8").to_owned()
}

const SIZE: &str = "Diagnostic(code='PIE-P1006', severity=<Severity.ERROR: 'error'>, message='Source exceeds the maximum supported size of 1048576 UTF-8 bytes.', location=SourceLocation(path=PATH, line=1, column=1, end_line=None, end_column=None), suggestion=None)";

#[test]
fn concat_declarations() {
    assert!(source_declares_concat(
        "def concat(a: Text, b: Text) -> Text:\n    a\n"
    ));
    assert!(!source_declares_concat("query concat:\n    from t\n"));
}

#[test]
fn budgets() {
    assert_eq!(
        reprs(&parse_source(&"a ".repeat(200_001), None).diagnostics),
        [
            "Diagnostic(code='PIE-P1007', severity=<Severity.ERROR: 'error'>, message='Token count exceeds the maximum supported limit of 200000 non-EOF tokens.', location=SourceLocation(path=None, line=1, column=400001, end_line=None, end_column=None), suggestion=None)"
        ]
    );
    assert_eq!(
        reprs(&parse_source(&"x".repeat(1_048_577), None).diagnostics),
        [SIZE.replace("PATH", "None")]
    );
    let big = scratch("big.pietto", &[b'x'; 1_048_577]);
    let parsed = parse_file(&pyvalue::PyStr::from(&big)).expect("readable");
    assert_eq!(
        reprs(&parsed.diagnostics),
        [SIZE.replace("PATH", &repr(&big))]
    );
    assert!(parsed.ast.is_none() && parsed.source.is_none());
}

#[test]
fn file_reading() {
    let bad = scratch(
        "bad.pietto",
        b"query q:\n    from t\n    select:\n        x\n\xff\n",
    );
    match parse_file(&pyvalue::PyStr::from(&bad)) {
        Err(ReadError::Decode(error)) => assert_eq!(
            error.message,
            "'utf-8' codec can't decode byte 0xff in position 42: invalid start byte"
        ),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        parse_file(&pyvalue::PyStr::from(format!("{bad}.missing"))),
        Err(ReadError::Os(_))
    ));
    let bom = scratch(
        "bom.pietto",
        "\u{feff}query q:\n    from t\n    select:\n        x  -- y\n".as_bytes(),
    );
    let sep = std::path::MAIN_SEPARATOR;
    let dotted = bom.replace(
        &format!("{sep}bom.pietto"),
        &format!("{sep}.{sep}bom.pietto"),
    );
    assert_ne!(dotted, bom);
    let parsed = parse_file(&pyvalue::PyStr::from(&dotted)).expect("readable");
    assert!(parsed.ast.is_some());
    assert_eq!(
        parsed.source.as_deref(),
        Some("\u{feff}query q:\n    from t\n    select:\n        x  -- y\n")
    );
    assert_eq!(
        reprs(&parsed.diagnostics),
        [format!(
            "Diagnostic(code='PIE-P1009', severity=<Severity.WARNING: 'warning'>, message='`--` is not a comment in Pietto: it is two minus signs, so `a -- b` is `a - (-b)`; start a comment with `#`, or write `- -b` for the minus signs', location=SourceLocation(path={}, line=4, column=12, end_line=4, end_column=14), suggestion=None)",
            repr(&bom)
        )]
    );
}
