//! The parser API's edges, against values the oracle printed (Pietto 191f0eed,
//! CPython 3.13.13): file reading, budgets, the BOM, `source_declares_concat`.

use pietto_syntax::parser_api::{
    _parse_legacy_source, ReadError, parse_file, parse_source, parse_source_diagnostics,
    source_declares_concat,
};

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
fn parsed_numbers_keep_their_values_across_the_tree_boundary() {
    use pietto_ast::ast_nodes::{LiteralExpr, LiteralValue};

    // This binary fraction is halfway between two shortest decimal spellings.
    let digits = "9".repeat(4096);
    let source = format!("x: Float = 0.0000000298023223876953125\ny: Int = {digits}\n");
    let result = parse_source(&source, None);
    assert!(
        result.diagnostics.is_empty(),
        "{:?}",
        reprs(&result.diagnostics)
    );
    let values: Vec<_> = result
        .nodes
        .ids()
        .filter_map(|raw| {
            result
                .nodes
                .cast::<LiteralExpr>(raw)
                .map(|id| &result.nodes.get(id).value)
        })
        .collect();
    assert!(
        matches!(values.as_slice(), [x @ LiteralValue::Decimal(_), LiteralValue::Int(n)]
        if x.binary64().map(f64::to_bits) == Some(2f64.powi(-25).to_bits())
            && n.decimal_unlimited() == digits)
    );
}

/// A read of a header parameter holds the digits that a `Decimal(precision, scale)` declares, in
/// its AST document too.
#[test]
fn a_parameter_read_holds_the_declared_digits() {
    use pietto_ast::ast_nodes::ParameterRefExpr;

    for (declared, digits) in [
        ("Decimal(10, 2)", Some((10, 2))),
        ("Decimal(65, 65) | None", Some((65, 65))),
        ("Decimal(66, 2)", None),
        ("Decimal(2, 3)", None),
        ("Decimal(9223372036854775808, 2)", None),
        ("Decimal(precision = 10, scale = 2)", None),
        ("Decimal", None),
        ("Int", None),
    ] {
        let source = format!("query q(p: {declared}):\n    from t\n    select x = p\n");
        let result = parse_source(&source, None);
        let root = result.ast.expect("a script").raw();
        let text = pietto_ast::codec::encode_document(&result.nodes, Some(root)).expect("a text");
        let (again, _) = pietto_ast::codec::decode_document(&text).expect("the same document");
        for nodes in [result.nodes, again] {
            let reads: Vec<_> = (nodes.ids())
                .filter_map(|raw| Some(nodes.get(nodes.cast::<ParameterRefExpr>(raw)?).decimal))
                .collect();
            assert_eq!(reads, [digits], "{source}");
        }
    }
}

/// Every place that takes an order item takes the place of `None`, and nothing but `first` or
/// `last` follows `nulls`.
#[test]
fn an_order_item_says_where_none_goes() {
    use pietto_ast::ast_nodes::{NullOrder, OrderItem};

    let query = |order: &str| {
        [
            format!("query q:\n    from t\n    select id\n    order by {order}\n"),
            format!("query q:\n    from t\n    select x = f(id, order by {order})\n"),
            format!("query q:\n    from t\n    select x = f() window(order by {order})\n"),
            format!(
                "query q:\n    from t\n    select x = f() window(partition by b order by {order} rows 1 preceding)\n"
            ),
        ]
    };
    let placed = "a nulls first, b desc nulls last, c asc nulls first, exists nulls last, nulls nulls first, d";
    for source in query(placed) {
        let result = parse_source(&source, None);
        assert!(
            result.diagnostics.is_empty(),
            "{source}{:?}",
            reprs(&result.diagnostics)
        );
        let places: Vec<_> = result
            .nodes
            .ids()
            .filter_map(|raw| {
                let id = result.nodes.cast::<OrderItem>(raw)?;
                Some(result.nodes.get(id).nulls)
            })
            .collect();
        let (first, last) = (Some(NullOrder::First), Some(NullOrder::Last));
        assert_eq!(places, [first, last, first, last, first, None], "{source}");
    }
    // `exists` is a field wherever the key itself ends, also after a nested order has closed.
    for placed in [
        "-exists nulls last",
        "1 + exists nulls first",
        "a if b else exists nulls last",
        "-f(a, order by b) + exists nulls first",
    ] {
        for source in query(placed) {
            let found = parse_source(&source, None).diagnostics;
            assert!(found.is_empty(), "{source}{:?}", reprs(&found));
        }
    }
    for refused in [
        "(exists nulls first)",
        "f(exists nulls first)",
        "a nulls",
        "a nulls asc",
        "a nulls first desc",
        "a nulls first last",
        "a nulls first nulls last",
        "a first",
        "nulls first",
    ] {
        for source in query(refused) {
            assert!(
                reprs(&parse_source(&source, None).diagnostics)
                    .iter()
                    .any(|d| d.contains("PIE-P1000")),
                "{source}"
            );
        }
    }
}

#[test]
fn a_number_with_a_dot_keeps_its_written_digits() {
    use pietto_ast::ast_nodes::{LiteralExpr, LiteralValue};

    let long = format!("0.{}1", "0".repeat(4093));
    for (written, digits, scale, value) in [
        ("0.10", "0.10", 2, 0.1),
        ("0.1", "0.1", 1, 0.1),
        ("007.50", "7.50", 2, 7.5),
        ("1_000.000_1", "1000.0001", 4, 1000.0001),
        ("0.00000001", "0.00000001", 8, 1e-8),
        (
            "9007199254740993.0",
            "9007199254740993.0",
            1,
            9_007_199_254_740_992.0,
        ),
        (long.as_str(), long.as_str(), 4094, 0.0),
    ] {
        let result = parse_source(&format!("x: Float = {written}\n"), None);
        assert!(result.diagnostics.is_empty(), "{written}");
        let found = result
            .nodes
            .ids()
            .find_map(|raw| result.nodes.cast::<LiteralExpr>(raw))
            .map(|id| &result.nodes.get(id).value);
        let Some(literal @ LiteralValue::Decimal(number)) = found else {
            panic!("{written}: {found:?}");
        };
        assert_eq!(number.format_f(), digits);
        assert_eq!(number.as_tuple().2, -scale, "{written}");
        assert_eq!(literal.binary64(), Some(value), "{written}");
    }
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

/// A Python `str` with lone surrogates (and a private-use character, which no stand-in may
/// take): the oracle's `parse_source(source, path=...)` reprs.
#[test]
fn lone_surrogates() {
    let unexpected = |character: &str, line: u32| {
        format!(
            "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message=\"Unexpected '{character}'; expected '(' or end of line. Names use ASCII letters, digits and `_`.\", location=SourceLocation(path=None, line={line}, column=11, end_line=None, end_column=None), suggestion=None)"
        )
    };
    let mut source = pyvalue::PyStr::from("query a:\n    from t\u{e000}\nquery b:\n    from t");
    source.push(0xD800);
    source.push_str("\nquery c:\n    from t");
    source.push(0xDFFF);
    source.push_str("\n");
    assert_eq!(
        reprs(&parse_source_diagnostics(&source, None).expect("stand-ins")),
        [
            unexpected("\\ue000", 2),
            unexpected("\\ud800", 4),
            unexpected("\\udfff", 6)
        ]
    );
    let mut path = pyvalue::PyStr::from("m");
    path.push(0xDCFF);
    path.push_str(".pietto");
    let mut source = pyvalue::PyStr::from("\u{feff}");
    source.push(0xDC80);
    assert_eq!(
        reprs(
            &parse_source_diagnostics(&source, Some(pietto_diag::errors::StrOrPath::Str(&path)))
                .expect("stand-ins")
        ),
        [
            "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message=\"Unexpected '\\udc80'; expected a declaration, end of file or end of line. Names use ASCII letters, digits and `_`.\", location=SourceLocation(path='m\\udcff.pietto', line=1, column=1, end_line=None, end_column=None), suggestion=None)"
        ]
    );
    let everything: pyvalue::PyStr = (0xE000..=0xF8FF).chain([0xD800]).collect();
    assert!(parse_source_diagnostics(&everything, None).is_none());
}

/// The 0.1.4 legacy reader (migrate's) still asks a `def` type to state its nullability, in
/// words without backticks (0.2.3 `test_parser_diagnostics.py`'s two `_LEGACY_READER_CASES`).
#[test]
fn legacy_reader_asks_a_def_parameter_for_its_nullability() {
    for source in [
        "def f(x: Int) -> Text(max = \"\\q\"): return 1\n",
        "def f(x: Int, y: Text(max = \"\\q\")) -> Int: return x\n",
    ] {
        assert_eq!(
            reprs(&_parse_legacy_source(source, None).diagnostics),
            [
                "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='A `def` parameter must state its nullability: write nullable or not null after the type.', location=SourceLocation(path=None, line=1, column=10, end_line=None, end_column=None), suggestion=None)"
            ]
        );
    }
}
