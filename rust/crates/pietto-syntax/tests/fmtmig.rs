//! `format_source` and `migrate_source` on a few sources, against what the oracle printed
//! (Pietto 10d55d6c, CPython 3.13.13). `fmtmig_oracle.rs` holds the full differential.

use pietto_syntax::cst::Ch;
use pietto_syntax::parser_api::{_parse_contained, ParseTree, Reading};
use pietto_syntax::source_format::{canonical_source, format_source, is_canonical_source};
use pietto_syntax::source_migration::migrate_source;
use pietto_syntax::tokens::{
    COMMA, LPAREN, NEWLINE, RPAREN, RULE_exportStatement, RULE_importStatement,
};

fn codes(diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>]) -> Vec<&str> {
    diagnostics.iter().map(|d| d.code.as_str()).collect()
}

#[test]
fn formats() {
    let cases: [(&str, Option<&str>, &[&str]); 4] = [
        ("import \"m\": table a\n", None, &["PIE-P1000"]),
        (
            "query q:\n  from t\n  select:\n      a   # keep\n\n\n  order by a asc\n",
            Some("query q:\n    from t\n    select:\n        a  # keep\n\n    order by a\n"),
            &[],
        ),
        (
            "source s = postgres.table('x')  \n",
            Some("source s = postgres.table(\"x\")\n"),
            &[],
        ),
        (
            "from \"m\" import (\n    table a,\n)\n",
            Some("from \"m\" import (\n    table a,\n)\n"),
            &[],
        ),
    ];
    for (source, formatted, expected) in cases {
        let result = format_source(source, None).expect("not refused");
        assert_eq!(result.source.as_deref(), formatted, "{source:?}");
        assert_eq!(codes(&result.diagnostics), expected, "{source:?}");
        assert_eq!(result.changed(), formatted.is_some_and(|f| f != source));
    }
}

/// `tests/test_parser_format.py` (Pietto 8a6617ec): the gaps inside a line (rule T') and the
/// blank line under the comment lines that open a file (rule L2).
#[test]
fn normalizes_the_gaps_inside_a_line() {
    let rows = "shape R:\n    id: Int\n    name: Text\n    asc: Int\n\nsource r: R = postgres.table(\"r\")\n\nquery q:\n    from r\n";
    let cases: [(&str, &str); 11] = [
        (
            "source a   =  postgres . table( \"a # b\" )   # c  #  d \n",
            "source a = postgres.table(\"a # b\")  # c  #  d\n",
        ),
        (
            "query q:\n    from a\n    where x+y*2>-z-1 and x%2!=0 and x==1 and y<2 and z>=3\n    select x, n = - y, p = +  y, s = y - -x, t = y--x\n",
            "query q:\n    from a\n    where x + y * 2 > -z - 1 and x % 2 != 0 and x == 1 and y < 2 and z >= 3\n    select x, n = -y, p = +y, s = y - -x, t = y --x\n",
        ),
        (
            "query q:\n    from a\n    select x\n    qualify - row_number() window(order by x)-1<=+3\n",
            "query q:\n    from a\n    select x\n    qualify -row_number() window(order by x) - 1 <= +3\n",
        ),
        (
            "query q:\n    from a\n    where -\t+y < y -  -x\n    select x, a = + +y, b = - +y, c = +-y, d = - + - y, e = y +-x\n    qualify + + row_number() window(order by x) > - +2\n",
            "query q:\n    from a\n    where - +y < y - -x\n    select x, a = + +y, b = - +y, c = +-y, d = - + -y, e = y + -x\n    qualify + +row_number() window(order by x) > - +2\n",
        ),
        (
            "def f( x:Int ,y : Int )->Int:return x/ y\nshape A:\n    id :Int  @ key\n    b: Text|None\ntype T=Decimal( 9,scale=2 ,)\n",
            "def f(x: Int, y: Int) -> Int: return x / y\n\nshape A:\n    id: Int @key\n    b: Text | None\n\ntype T = Decimal(9, scale=2,)\n",
        ),
        (
            "type U = Text(max = 255, encoding\t=  utf8)\ntype V = Decimal(9, scale = - 2)\n",
            "type U = Text(max=255, encoding=utf8)\n\ntype V = Decimal(9, scale=-2)\n",
        ),
        (
            "query q:\n    from \t a\n    select   x\n",
            "query q:\n    from a\n    select x\n",
        ),
        (
            "\n\n# head\n\n\n\nshape A:\n    id: Int\n\n\n\n    name: Text\n\n\n",
            "# head\n\nshape A:\n    id: Int\n\n    name: Text\n",
        ),
        (
            "# license\n\n# about A\n\nshape A:\n    id: Int\n",
            "# license\n\n# about A\nshape A:\n    id: Int\n",
        ),
        ("shape A:\n  id:\tInt\n", "shape A:\n    id: Int\n"),
        (
            "from 'm.pietto' import ( def pos ,relationship oc , )\n",
            "from \"m.pietto\" import def pos, relationship oc\n",
        ),
    ];
    for (source, formatted) in cases {
        let result = format_source(source, None).expect("not refused");
        assert_eq!(result.source.as_deref(), Some(formatted), "{source:?}");
    }
    let ordered = format!("{rows}    select id\n    order by id  asc ,name desc\n");
    let result = format_source(&ordered, None).expect("not refused");
    assert_eq!(
        result.source.as_deref(),
        Some(format!("{rows}    select id\n    order by id, name desc\n").as_str())
    );
    // `nulls last` is the default place of `None`, as `asc` is the default direction.
    for (written, kept) in [
        ("id asc nulls last, name desc  nulls last", "id, name desc"),
        (
            "id asc  nulls first,nulls nulls last",
            "id nulls first, nulls",
        ),
    ] {
        let result = format_source(
            &format!("{rows}    select id\n    order by {written}\n"),
            None,
        )
        .expect("not refused");
        assert_eq!(
            result.source.as_deref(),
            Some(format!("{rows}    select id\n    order by {kept}\n").as_str())
        );
    }
    let warned = "query q:\n  from a\n  where 1 -- 2 > 0\n  select x = 1\n";
    let result = format_source(warned, None).expect("not refused");
    let formatted = result.source.expect("formatted");
    assert!(formatted.contains("where 1 --2 > 0"), "{formatted:?}");
    assert_eq!(codes(&result.diagnostics), ["PIE-P1009"]);
}

#[test]
fn migrates() {
    let cases: [(&str, Option<&str>, &[&str]); 6] = [
        (
            "source users is postgres.table(\"users\")\n",
            Some("source users = postgres.table(\"users\")\n"),
            &[],
        ),
        (
            "enum Status active, inactive\n",
            Some("enum Status: active, inactive\n"),
            &[],
        ),
        (
            "constraint positive(x: Int not null) -> Bool not null:\n    x > 0\n",
            Some("constraint positive(x: Int) -> Bool:\n    return x > 0\n"),
            &[],
        ),
        (
            "type T = Bool ensure self is not null\n",
            Some("type T = Bool ensure self is not None\n"),
            &[],
        ),
        (
            "shape S:\n    a: Int nullable\n    b: Int\n",
            Some("shape S:\n    a: Int | None\n    b: Int | None\n"),
            &[],
        ),
        (
            "mode strict\nshape S:\n    a: Int\n",
            None,
            &["PIE-P1011", "PIE-P1011"],
        ),
    ];
    for (source, migrated, expected) in cases {
        let result = migrate_source(source, None);
        assert_eq!(result.source.as_deref(), migrated, "{source:?}");
        assert_eq!(codes(&result.diagnostics), expected, "{source:?}");
    }
}

/// Q17: comments, blank lines, line breaks in parentheses, gaps, indentation, line ends, a BOM and
/// the spellings the formatter replaces do not reach the canonical text; each token does.
#[test]
fn canonical_text_is_a_function_of_the_tokens() {
    let canonical = "from \"m.pietto\" import def pos, relationship oc\n\n\
         source r: R = postgres.table(\"a  # b\")\n\n\
         query q:\n    from r\n    where x - -y > pos(1, z.id) and not (a or b)\n    \
         select:\n        id\n        n = -y\n    order by id, n desc\n";
    let layouts = [
        canonical.to_owned(),
        canonical.replace('\n', "\r\n"),
        format!("\u{feff}# head\n\n\n{canonical}\n\n# tail"),
        canonical.replace("    ", "  "),
        canonical.replace("\n        ", "  # c\n\n  # c\n           "),
        canonical.replace("x - -y", "x--y").replace("-y\n", "- y\n"),
        canonical.replace("(1, z.id)", "( # c\n1 ,\n\n      z . id)"),
        canonical.replace("(a or b)", "(\n  a or b\n)"),
        canonical.replace(
            "def pos, relationship oc",
            "(\n    def pos,\n    relationship oc,\n)",
        ),
        canonical.replace("\"m.pietto\"", "'m.pietto'"),
        canonical.replace("by id,", "by id  asc ,"),
    ];
    for source in layouts {
        assert_eq!(
            canonical_source(&source).as_deref(),
            Ok(canonical),
            "{source:?}"
        );
        assert_eq!(is_canonical_source(&source), source == canonical);
    }
    for (from, to) in [
        ("a  # b", "a # b"),
        ("(a or b)", "a or b"),
        ("(a or b)", "((a or b))"),
        ("id, n desc", "id"),
        ("query q", "table q"),
    ] {
        let other = canonical_source(&canonical.replace(from, to)).expect("a program");
        assert_ne!(other, canonical, "{from:?}");
    }
    // Comments, which the formatter indents by four spaces, count toward no limit.
    let comments = "  # n\n".repeat(100_000);
    let commented = format!("query q:\n from t\n select:\n{comments}  id\n");
    assert!(format_source(&commented, None).is_err());
    assert_eq!(
        canonical_source(&commented).as_deref(),
        Ok("query q:\n    from t\n    select:\n        id\n")
    );
    assert_eq!(canonical_source("").as_deref(), Ok(""));
    assert_eq!(canonical_source("# only\n").as_deref(), Ok(""));
    // The formatter's four spaces take these comments past its limit, and no comment is kept.
    let comments = "        # c\n".repeat(90_000);
    let commented = canonical.replace("    select:\n", &format!("    select:\n{comments}"));
    let commented = commented.replace("    ", " ");
    assert!(format_source(&commented, None).is_err());
    assert_eq!(canonical_source(&commented).as_deref(), Ok(canonical));
    for refused in [
        "query q:\n",
        "query q:\n\tfrom a\n",
        "query q:\n    from a\n  select b\n",
        "import \"m\": table a\n",
        "shape A:\n    id: Int \u{1}\n",
    ] {
        assert!(canonical_source(refused).is_err(), "{refused:?}");
        assert!(!is_canonical_source(refused), "{refused:?}");
    }
}

/// The nodes and tokens the parser read, without their places, the line ends and the punctuation
/// of an import or export list, which the formatter keeps only over several lines.
fn tree(source: &str) -> Option<Vec<String>> {
    let mut trees = Vec::new();
    _parse_contained(source, None, Reading::MODERN, Some(&mut trees));
    let parsed: ParseTree = trees.pop()?;
    let tree = parsed.cst();
    let mut out = Vec::new();
    let mut pending = vec![(ParseTree::ROOT, 0)];
    while let Some((node, next)) = pending.pop() {
        let rule = tree.rule_of(node);
        if next == 0 {
            out.push(format!("({rule}"));
        }
        let Some(&child) = tree.n(node).kids.get(next) else {
            out.push(")".to_owned());
            continue;
        };
        pending.push((node, next + 1));
        match child {
            Ch::N(child) => pending.push((child, 0)),
            Ch::T(token) => {
                let token = &parsed.tokens[token as usize];
                let list = (rule == RULE_importStatement || rule == RULE_exportStatement)
                    && matches!(token.ty, LPAREN | RPAREN | COMMA);
                if token.ty != NEWLINE && !list {
                    let text = token.text(&parsed.source).trim();
                    out.push(format!("{} {text}", token.ty));
                }
            }
        }
    }
    Some(out)
}

/// Every source of the repository's fixtures that formats has a canonical text, with the
/// formatted text's parse tree.
#[test]
fn canonical_text_parses_to_the_same_tree() {
    let mut pending = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")];
    let (mut seen, mut compared) = (std::collections::HashSet::new(), 0);
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|name| name != "pietto") {
                continue;
            }
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            if !seen.insert(source.clone()) {
                continue;
            }
            let Ok(Some(formatted)) = format_source(&source, None).map(|result| result.source)
            else {
                assert!(canonical_source(&source).is_err(), "{}", path.display());
                assert!(!is_canonical_source(&source), "{}", path.display());
                continue;
            };
            let canonical = canonical_source(&source)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert!(is_canonical_source(&canonical), "{}", path.display());
            let same = canonical == source;
            assert_eq!(is_canonical_source(&source), same, "{}", path.display());
            let parsed = tree(&canonical);
            assert!(parsed.is_some(), "{}", path.display());
            assert_eq!(parsed, tree(&formatted), "{}", path.display());
            compared += 1;
        }
    }
    assert!(compared > 0);
}
