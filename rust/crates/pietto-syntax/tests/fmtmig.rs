//! `format_source` and `migrate_source` on a few sources, against what the oracle printed
//! (Pietto 10d55d6c, CPython 3.13.13). `fmtmig_oracle.rs` holds the full differential.

use pietto_syntax::source_format::format_source;
use pietto_syntax::source_migration::migrate_source;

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
