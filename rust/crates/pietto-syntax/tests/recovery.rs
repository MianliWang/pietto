//! Error recovery where ANTLR's adaptive prediction decides the path, against the
//! diagnostics the oracle printed (Pietto 191f0eed, CPython 3.13.13) for minimal
//! sources taken from the line-mutant fuzz sets.

use pietto_syntax::parser::{P, ST_RESTARTS, ST_STEPS, parse_h1};
use pietto_syntax::parser_api::{_parse_source, Reading, parse_source};

fn check(source: &str, expected: &[&str]) {
    let actual: Vec<String> = parse_source(source, None)
        .diagnostics
        .iter()
        .map(|d| d.repr())
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn export_item_keeps_newline() {
    check(
        r#"export shape U
a <> b
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'a'; expected ',' or end of line.", location=SourceLocation(path=None, line=2, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn export_item_before_bare_def() {
    check(
        r#"export def pos
def
    return x > 0
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'def'; expected ',' or end of line.", location=SourceLocation(path=None, line=2, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn import_item_before_declaration() {
    check(
        r#"from "a.pietto" import table T
table U:
    from T
    select:
        x
"#,
        &[],
    );
}

#[test]
fn scalar_prediction_reads_on() {
    check(
        r#"query q:
    from rows
    select:
        scalar desc
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'desc'; expected ',' or end of line.", location=SourceLocation(path=None, line=4, column=16, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn select_item_ended_its_rule() {
    check(
        r#"query q:
    from rows
    select id, region values(1, 2)
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'values'; expected ',' or end of line.", location=SourceLocation(path=None, line=3, column=23, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn order_by_block_skipped() {
    check(
        r#"query q:
    from rows
    select:
        id
    order by id
        limit limit_n
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected indentation.', location=SourceLocation(path=None, line=6, column=9, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn enum_line_two_token_decision() {
    check(
        r#"enum A: a, b, (with x as y)
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '('.", location=SourceLocation(path=None, line=1, column=15, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn set_quantifier_reading() {
    check(
        r#"query u:
    union all
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected end of line.', location=SourceLocation(path=None, line=2, column=14, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn table_body_loop_back() {
    check(
        r#"query pending:
    from rows

        id
        amount
    select:
        id
        amount
query result:
    from pending
    select:
        id
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected indentation.', location=SourceLocation(path=None, line=4, column=9, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn query_header_recovers_in_place() {
    check(
        r#"query q():
from rows
    select:
        id
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ')'; expected a name. Omit the parentheses for a query without parameters, as in `query name:`.", location=SourceLocation(path=None, line=1, column=9, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Clause `from` is out of order or repeated; a relation body lists from, joins, let, where, group by, select, having, qualify, order by and limit in that order.', location=SourceLocation(path=None, line=2, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn capture_loop_back() {
    check(
        r#"table t:
    let m1:
        capture lhs

        where rhs.key == lhs.key
        select:
            id
    from lhs
    select:
        id
query result:
    from t
    select:
        id
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Clause `where` is out of order or repeated; a relation body lists from, joins, let, where, group by, select, having, qualify, order by and limit in that order.', location=SourceLocation(path=None, line=5, column=9, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unknown clause 'query'; a relation body lists from, joins, let, where, group by, select, having, qualify, order by and limit in that order.", location=SourceLocation(path=None, line=11, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn return_decided_by_antlr() {
    check(
        r#"derive d(return: Int, a: Int) -> Int:
    return - a qualify: x
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'qualify'.", location=SourceLocation(path=None, line=2, column=16, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn cast_and_call_both_die() {
    check(
        r#"type T = Bool ensure (cast(
    asof left join t as p on a
    as Float) between (1 + 2) and 10)
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'left'.", location=SourceLocation(path=None, line=2, column=10, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn import_list_loop_back() {
    check(
        r#"from "a.pietto" import def pos, source rows values(1, 2)
export def neg
def neg(x: Int) -> Bool:
    return pos(0 - x)
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'values'; expected ',' or end of line.", location=SourceLocation(path=None, line=1, column=45, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'def'; expected ',' or end of line.", location=SourceLocation(path=None, line=2, column=8, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn block_open_reports_again() {
    check(
        r#"shape A:
  
$
shape B:
    id: Int
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Expected an indented block after ':'.", location=SourceLocation(path=None, line=3, column=1, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Expected an indented block after ':'.", location=SourceLocation(path=None, line=4, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn shape_body_entry_deletion() {
    check(
        r#"shape Order:
    :status Text
    amount: Int

asof left join t as p on a
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ':'; expected a name or end of line.", location=SourceLocation(path=None, line=2, column=5, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'asof'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=5, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn not_after_operand() {
    check(
        r#"query q:
    from t
    select:
        f = None not
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected end of line.', location=SourceLocation(path=None, line=4, column=21, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn import_body_entry_sync() {
    check(
        r#"import a.b: *
    one
export (
    type Shared)
"#,
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected \'a\'; expected a string. Names come from a file of the project, `from "file.pietto" import (name)`.', location=SourceLocation(path=None, line=1, column=8, end_line=None, end_column=None), suggestion='Names come from a file of the project, `from "file.pietto" import (name)`.')"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '('; expected end of block.", location=SourceLocation(path=None, line=3, column=8, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn import_body_sync_raises() {
    check(
        "import a.b: *\n    from input_relation\nselect:\n        total = 1\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected \'a\'; expected a string. Names come from a file of the project, `from "file.pietto" import (name)`.', location=SourceLocation(path=None, line=1, column=8, end_line=None, end_column=None), suggestion='Names come from a file of the project, `from "file.pietto" import (name)`.')"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected indentation.', location=SourceLocation(path=None, line=4, column=9, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn derive_body_frame() {
    check(
        "derive normalized(x: Text) -> Text:\n    return lower(x) where a = 1\ngroup by f(x)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'where'; expected end of line.", location=SourceLocation(path=None, line=2, column=21, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'group'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=3, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn relationship_parameter_list_no_viable() {
    check(
        "relationship match(\n):\n):\n    a.id == b.id\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ')'; expected a name.", location=SourceLocation(path=None, line=2, column=1, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ')'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=3, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn call_arguments_comma_no_viable() {
    check(
        "query q:\n    from t\n    where matches(self,> \"x\")\n    select:\n        x\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '>'.", location=SourceLocation(path=None, line=3, column=24, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn select_list_comma_no_viable() {
    check(
        "query q:\n    from t\n    select:\n        rid, = id\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '='.", location=SourceLocation(path=None, line=4, column=14, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn shape_body_loop_back_sync() {
    check(
        "shape A:\n  \"  id Int\nexport (\n    shape A)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unterminated string literal; close it with a matching quote on the same line.', location=SourceLocation(path=None, line=2, column=3, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn set_operation_list_sync() {
    check(
        "table n:\n    except dis tinct:\n        from other\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'tinct'; expected ','.", location=SourceLocation(path=None, line=2, column=16, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn scalar_before_identifier() {
    check(
        "query q:\n    from t\n    where scalar ma - 1\n    select:\n        x\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '-'; expected '.'.", location=SourceLocation(path=None, line=3, column=21, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn frame_bound_no_viable() {
    check(
        "query q:\n    from t\n    let w = window(order by id rows between current rw and current row)\n    select:\n        x\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'rw'.", location=SourceLocation(path=None, line=3, column=53, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn relationship_block_sync() {
    check(
        "relationship B(row: Row):/\n    row.m > 0\nquery q:\n    from rows\n    select:\n        x\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '/'; expected an expression or end of line.", location=SourceLocation(path=None, line=1, column=26, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn list_body_newlines() {
    check(
        "query result:\n    from orders\n    group by:\n       \" note\n<    select:\n        note\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unterminated string literal; close it with a matching quote on the same line.', location=SourceLocation(path=None, line=4, column=8, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '<'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=5, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn capture_clause_frame() {
    check(
        "query c:\n    let l:\n        capture rows (select 1 from t)\n        from others\n        where same(rows.id)\n        select:\nid\n    from rows\n    where exists l\n    select:\n        id\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '('; expected end of line.", location=SourceLocation(path=None, line=3, column=22, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn query_let_loop_back() {
    check(
        "query q:\n    let recent:\n        from rows\n        select:\n            id\n            n = row_number() window w select *\nlet w = window(order by id)\n    from recent\n    select:\n        id\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'select'.", location=SourceLocation(path=None, line=6, column=39, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'window'; expected an expression. A named window is a `let` among the lets after FROM and every JOIN, before `where`, `group by` and `select`.", location=SourceLocation(path=None, line=7, column=9, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn list_site_recovery_key() {
    check(
        "query q:\n    from t\n    select:\n        shadowed = any(any(buyer.id > 0 for buyer in] orders) for buyer in customers)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'for'; expected ',' or end of line.", location=SourceLocation(path=None, line=4, column=41, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn return_ambiguity_converges_1() {
    check(
        "from \"a.pietto\" import (source customers)\nconstraint Act(c: customers) -> Bool:\n    return -c == cshape T:\n    id: Int\n    c: customers\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'T'; expected end of line.", location=SourceLocation(path=None, line=3, column=25, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn return_ambiguity_converges_2() {
    check(
        "from \"a.pietto\" import (source customers)\nconstraint Act(c: customers) -> Bool:\n    return (x) T\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'T'; expected end of line.", location=SourceLocation(path=None, line=3, column=16, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn return_ambiguity_no_viable_1() {
    check(
        "from \"a.pietto\" import (source customers)\nconstraint Act(c: customers) -> Bool:\n    return - c T\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'T'.", location=SourceLocation(path=None, line=3, column=16, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn return_ambiguity_no_viable_2() {
    check(
        "from \"a.pietto\" import (source customers)\nconstraint Act(c: customers) -> Bool:\n    return -c * d T\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'T'.", location=SourceLocation(path=None, line=3, column=19, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn type_body_frame() {
    check(
        "type Age = Int:\n\tensre self >= 0\n)",
        &[
            r#"Diagnostic(code='PIE-P1004', severity=<Severity.ERROR: 'error'>, message='Tabs are not allowed in leading indentation.', location=SourceLocation(path=None, line=2, column=1, end_line=None, end_column=None), suggestion='Use spaces for indentation.')"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'ensre'; expected 'ensure' or end of line.", location=SourceLocation(path=None, line=2, column=2, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ')'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=3, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn comparison_loop_takes_not() {
    check(
        "relationship match(\n    a: Row, a: Row, b: Row,\n):\n    a.id == b.id and (aregion == b.regionor not b.active)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Missing 'like' before 'b'.", location=SourceLocation(path=None, line=4, column=49, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn script_start_mismatch_recovers_to_the_end() {
    // Pietto 10d55d6c: no header rule, so `/` before a name is a mismatch at the first
    // NEWLINE* loop entry, and the recovery consumes the rest of the file.
    check(
        "/pietto 0.9\nmode checked\ndial ect postgres\nencoding utf8\n\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '/'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=1, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn table_let_loop_back() {
    check(
        "source tags: Item = postgres.table(\"fixture.tags\")\ntable flagged_items:\n    let tagged:\n        from tags\n        select:\n           tag_id = id\n  [  from items\n    where id not in tagged\n    select:\n]        id = items.id\n",
        &[
            r#"Diagnostic(code='PIE-P1003', severity=<Severity.ERROR: 'error'>, message='Indentation does not match an outer block.', location=SourceLocation(path=None, line=7, column=3, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ']'; expected a declaration, end of file or end of line.", location=SourceLocation(path=None, line=10, column=1, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn body_start_sync_1() {
    check(
        "type Email = Text\n\nenum Status:\n    active\n    inactive\n\nconstraint valid_email(value: Text) -> Bool:\n  /  return value is not None\n\n;derive normalized_email(value: Text) -> Text:\n    return loer(trim(value))\n\nshape User:\n    id: UUID\n    email: Text\n    active: Bool\n\nsource users: User = mysql.table(\"app.users\")\n\ntable FirstRelation:\n    from users\n    where active == True\n    select:\n        id\n          email\n\nquery SecondRelation:\n    from FirstRelation\n    select:\n        normalized_email = lower(trim(email))\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '/'; expected an expression or end of line.", location=SourceLocation(path=None, line=8, column=3, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ';'; expected a declaration, end of file or end of line. Lines do not end with `;`.", location=SourceLocation(path=None, line=10, column=1, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Unexpected indentation.', location=SourceLocation(path=None, line=25, column=11, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn body_start_sync_2() {
    check(
        "def f(x: Int) -> Int:\n  /  x\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '/'; expected 'return' or end of line.", location=SourceLocation(path=None, line=2, column=3, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn select_distinct_prediction_1() {
    check(
        "query stats:\n    from parent\n    select distinct+:\n      @  id\n\n    order by lenparent.xs)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ':'.", location=SourceLocation(path=None, line=3, column=21, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn select_distinct_prediction_2() {
    check(
        "query stats:\n    from parent\n    select distinct ]\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected ']'. A clause lists its items on its header line, or in an indented block after ':'.", location=SourceLocation(path=None, line=3, column=21, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn window_modifier_sync() {
    check(
        "source rows: Row = postg0res.table(\"r?ows\")\nquery result:\n    from rows\n    select:\n        result = nth_value(value, 2) from first respet nulls window(partition by category order by id desc groups between 1 preceding and current row exclude ties)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'respet'; expected 'window', 'respect' or 'ignore'.", location=SourceLocation(path=None, line=5, column=49, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn qualify_window_spec_no_viable() {
    check(
        "query q:\n    from lhs\n    select:\n       id\n    qualify:\n        row_number() window-(\n            order by\n               id\n        ) <= 3 and exists rhs\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '-'.", location=SourceLocation(path=None, line=6, column=28, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn source_type_name_follow() {
    check(
        "shape Row:\n    d: Int\n    a: Int | None\nsource s1: Row = pos-tgres.table(\"s1\")\nsource s:2: Row = postgres.table(\"s2\")\nquery q:\n    from s1\n    let o = s2\n    inner join o on s1.id == o.id\n{tail}",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected '2'; expected a name.", location=SourceLocation(path=None, line=5, column=10, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message='Missing `select:` clause; a relation body lists from, joins, let, where, group by, select, having, qualify, order by and limit in that order.', location=SourceLocation(path=None, line=9, column=34, end_line=None, end_column=None), suggestion=None)"#,
            r#"Diagnostic(code='PIE-P1005', severity=<Severity.ERROR: 'error'>, message='Braces are not supported as Pietto block delimiters.', location=SourceLocation(path=None, line=10, column=1, end_line=None, end_column=None), suggestion='Use a colon followed by an indented block.')"#,
            r#"Diagnostic(code='PIE-P1005', severity=<Severity.ERROR: 'error'>, message='Braces are not supported as Pietto block delimiters.', location=SourceLocation(path=None, line=10, column=6, end_line=None, end_column=None), suggestion='Use a colon followed by an indented block.')"#,
        ],
    );
}

#[test]
fn argument_order_by_or_name() {
    check(
        "query q:\n    from sales\n    where first(plant, order y id) == \"x\"\n    select:\n        id\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="Unexpected 'y'.", location=SourceLocation(path=None, line=3, column=30, end_line=None, end_column=None), suggestion=None)"#,
        ],
    );
}

#[test]
fn distinct_names_a_call() {
    check(
        "query stats:\n    from parent\n    select distinct(a, b)\n",
        &[],
    );
}

#[test]
fn return_names_a_call() {
    check(
        "from \"a.pietto\" import (source customers)\nconstraint Act(c: customers) -> Bool:\n    return(a, b)\n",
        &[
            r#"Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message="This spelling is not accepted by the modern syntax. Add 'return' before the body expression.", location=SourceLocation(path=None, line=3, column=5, end_line=None, end_column=None), suggestion="Add 'return' before the body expression.")"#,
        ],
    );
}

// ---- work on long and nested inputs (fuzzdiff F2) -----------------------------------
// The work is counted in tokens matched (speculation and every pass included), not timed.

const EARLIER_ERROR: &str =
    "query a:\n    from x\n    select:\n        y\n    having sum(f0) window base\n\n";

fn tokens(source: &str) -> Vec<pietto_syntax::lexer::Tok> {
    _parse_source(None, source.to_owned(), None, Reading::MODERN)
        .ptoks
        .expect("the source reaches the parser")
}

/// The fast pass's work and, when it fails, the recovering pass's and its restarts.
fn work(source: &str) -> (u32, Option<(u32, u32)>) {
    let t = tokens(source);
    let mut p = P::new(&t);
    let ok = p.script().is_ok();
    let fast = p.stats[ST_STEPS];
    let h1 = (!ok).then(|| {
        let stats = parse_h1(&t).2;
        (stats[ST_STEPS], stats[ST_RESTARTS])
    });
    (fast, h1)
}

fn nest(form: &str, depth: usize) -> String {
    (0..depth).fold("f0".to_owned(), |e, _| form.replace('E', &e))
}

fn qualify(e: &str) -> String {
    format!("query b:\n    from x\n    select:\n        y\n    qualify {e}\n")
}

fn select(e: &str) -> String {
    format!("query b:\n    from x\n    select:\n        v = {e}\n")
}

/// Doubling the input multiplies the work by at most `ratio`, and no pass restarts.
fn grows(source: impl Fn(usize) -> String, n: usize, ratio: f64) {
    let (small, big) = (work(&source(n)), work(&source(2 * n)));
    let total = |w: (u32, Option<(u32, u32)>)| {
        assert_eq!(w.1.map_or(0, |h| h.1), 0, "a pass restarted");
        f64::from(w.0 + w.1.map_or(0, |h| h.0))
    };
    let (small, big) = (total(small), total(big));
    assert!(big <= ratio * small, "{small} -> {big} tokens matched");
}

#[test]
fn errors_after_an_error_on_one_line_are_linear() {
    grows(
        |n| format!("{}\n", vec!["table"; n + 1].join(" ")),
        1000,
        2.2,
    );
    grows(
        |n| {
            format!(
                "shape Row:\n    id: Int\n    f0: {}\n",
                vec!["Int"; n].join(" + ")
            )
        },
        1000,
        2.2,
    );
    grows(
        |n| {
            format!(
                "table q0:\n    from t0\n    select:\n        c0 = f1 > {}1\n",
                "not ".repeat(n)
            )
        },
        1000,
        2.2,
    );
}

#[test]
fn set_operands_after_an_error_are_linear() {
    // Each operand of `union all:` after a missing NEWLINE parsed the block again.
    let union = |operands: &str| {
        format!(
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    union all:\n{operands}"
        )
    };
    let from = |n| {
        union(&format!(
            "        from rows\n        {}rows\n",
            "from ".repeat(n)
        ))
    };
    let plus = |n| union(&format!("        {}from rows\n", "from + ".repeat(n)));
    grows(from, 1000, 2.2);
    grows(plus, 1000, 2.2);
    // The oracle's diagnostics (0.2.3, CPython 3.13.13) at n = 20,000.
    assert_eq!(
        first(&from(20_000)),
        (1, p1000("Unexpected 'from'; expected a name.", 7, 14))
    );
    assert_eq!(
        first(&plus(20_000)),
        (1, p1000("Unexpected '+'; expected a name.", 6, 14))
    );
}

#[test]
fn bad_lines_in_a_body_are_linear() {
    // A token the body's sync deletes after each NEWLINE: each line parsed the body again
    // from its start.
    let head = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n";
    let query = |n: usize| {
        format!(
            "{head}query q:\n    from rows\n{}    x\n",
            "    :\n".repeat(n)
        )
    };
    let relationship =
        |n: usize| format!("{head}relationship r:\n{}    x\n", "    where\n".repeat(n));
    let bodies: [&dyn Fn(usize) -> String; 6] = [
        &query,
        &relationship,
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    group by x\n{}    select:\n        id\n",
                "    where\n".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    inner join rows as r:\n{}        x\n    select:\n        id\n",
                "        a b\n".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    union all:\n        from rows\n{}        rows\n",
                "        :\n".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    select:\n        id\n    window w:\n{}        x\n",
                "        :\n".repeat(n)
            )
        },
    ];
    for body in bodies {
        grows(body, 300, 2.2);
    }
    // The oracle's diagnostics (0.2.3, CPython 3.13.13) at n = 20,000.
    assert_eq!(
        first(&query(20_000)),
        (
            1,
            p1000(
                "Unknown clause ':'; a relation body lists from, joins, let, where, group by, select, having, qualify, order by and limit in that order.",
                6,
                5
            )
        )
    );
    assert_eq!(
        first(&relationship(20_000)),
        (
            1,
            p1000(
                "Unexpected 'where'; expected 'endpoint' or end of line.",
                5,
                5
            )
        )
    );
}

#[test]
fn list_body_lines_after_a_missing_newline_are_linear() {
    // Each line took the missing NEWLINE on trust and only the DEDENT after the body
    // disproved it: each line parsed the body again from its start.
    let head = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n";
    let check = |n: usize| {
        format!(
            "shape Row:\n    id: Int\n    check c:\n        {}x\n",
            "x, ".repeat(n)
        )
    };
    let bodies: [&dyn Fn(usize) -> String; 4] = [
        &check,
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    where x\n        {}x\n    select:\n        id\n",
                "x ) ".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    select:\n        id\n    qualify:\n        {}x\n",
                "x [ ".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    group by x\n    select:\n        id\n    having:\n        x\n        {}x\n",
                "x = ".repeat(n)
            )
        },
    ];
    for body in bodies {
        grows(body, 1000, 2.2);
    }
    // The oracle's diagnostics (0.2.3, CPython 3.13.13) at n = 20,000.
    assert_eq!(
        first(&check(20_000)),
        (1, p1000("Unexpected ','; expected end of line.", 4, 10))
    );
}

#[test]
fn comma_lists_after_a_bad_item_are_linear() {
    // A token after each item that the list rule's sync deletes, a decision the rule has
    // passed: each item parsed the list again from its start.
    let head = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n";
    let order_by = |n: usize| {
        format!(
            "{head}query q:\n    from rows\n    select:\n        id\n    order by {}a\n",
            "a b, ".repeat(n)
        )
    };
    let group_by = |n: usize| {
        format!(
            "{head}query q:\n    from rows\n    group by {}a\n    select:\n        id\n",
            "a b, ".repeat(n)
        )
    };
    let partition_by = |n: usize| {
        format!(
            "{head}query q:\n    from rows\n    window w:\n        partition by {}id\n    select:\n        id\n",
            "a b, ".repeat(n)
        )
    };
    let in_list = |n: usize| {
        format!(
            "{head}query q:\n    from rows\n    where id in ({}1)\n    select:\n        id\n",
            "1 2, ".repeat(n)
        )
    };
    let import = |n: usize| {
        format!(
            "from \"m.pietto\" import ({}source a)\n{head}",
            "source a b, ".repeat(n)
        )
    };
    let export = |n: usize| format!("{head}export ({}source rows)\n", "source a b, ".repeat(n));
    let lists: [&dyn Fn(usize) -> String; 15] = [
        &order_by,
        &group_by,
        &partition_by,
        &in_list,
        &import,
        &export,
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    select a, {}id\n",
                "a b, ".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    where f({}x)\n    select:\n        id\n",
                "x x , ".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    select:\n        v = x.f(1, {}1)\n",
                "x = , ".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    from rows\n    let:\n        {}x\n    select:\n        id\n",
                "x = , ".repeat(n)
            )
        },
        &|n| format!("enum E:\n    a, {}b\n", "x = , ".repeat(n)),
        &|n| format!("shape S:\n    v: Decimal(1, {}2)\n", "1 2 , ".repeat(n)),
        &|n| {
            format!(
                "{head}relationship r(a: Row, {}b: Row):\n    a.id == b.id\n",
                "x x x , ".repeat(n)
            )
        },
        &|n| {
            format!(
                "shape Row:\n    id: Int\n    unique u on id, {}id\n",
                "x = , ".repeat(n)
            )
        },
        &|n| {
            format!(
                "{head}query q:\n    union all rows, {}rows\n",
                "x x , ".repeat(n)
            )
        },
    ];
    for list in lists {
        grows(list, 1000, 2.2);
    }
    // The oracle's diagnostics (0.2.3, CPython 3.13.13) at n = 20,000.
    let item = "Unexpected 'b'; expected ',' or end of line.";
    assert_eq!(first(&order_by(20_000)), (1, p1000(item, 8, 16)));
    assert_eq!(first(&group_by(20_000)), (1, p1000(item, 6, 16)));
    assert_eq!(first(&partition_by(20_000)), (1, p1000(item, 7, 24)));
    assert_eq!(
        first(&in_list(20_000)),
        (1, p1000("Unexpected '2'; expected ')' or ','.", 6, 20))
    );
    let item = "Unexpected 'b'; expected ')' or ','.";
    assert_eq!(first(&import(20_000)), (1, p1000(item, 1, 34)));
    assert_eq!(first(&export(20_000)), (1, p1000(item, 4, 18)));
}

#[test]
fn declarations_after_a_missing_end_are_linear() {
    // Each `source` ends after its `=`, so the next line's `source` is its expression, and the
    // name after that disproved the NEWLINE insertion at the script's sync: each pair of lines
    // parsed the script again from its start.
    let sources = |n: usize| {
        let lines: String = (0..n).map(|i| format!("source s{i}: Row =\n")).collect();
        format!("shape Row:\n    id: Int\n{lines}")
    };
    grows(sources, 1000, 2.2);
    grows(
        |n| {
            format!(
                "from \"a.pietto\" import (source a, {}x)\n",
                "relationship r:\n".repeat(n)
            )
        },
        1000,
        2.2,
    );
    // The oracle's diagnostics (0.2.3, CPython 3.13.13) at n = 20,000.
    assert_eq!(
        first(&sources(20_000)),
        (
            20_000,
            p1000(
                "Unexpected end of line; expected an expression. A line break ends the clause unless it is inside parentheses.",
                3,
                17
            )
        )
    );
}

#[test]
fn blank_and_comment_lines_are_linear() {
    // Blank and comment lines between and inside declarations; their diagnostics are pinned
    // in tests/test_parser_resource_budgets.py.
    let rows = "shape R:\n    a: Int\nsource r: R = postgres.table(\"r\")\n";
    let query = format!("{rows}query q:\n    from r\n");
    let cases = [
        (String::new(), "type A = Int\n"),
        (String::new(), "pietto 1\ntype A = Int\n"),
        (String::new(), "foo\n"),
        (
            format!("{rows}relationship rel(a: R, b: R):\n"),
            "    a.a == b.a\n",
        ),
        (
            format!("{query}    let x = r\n    inner join x on x.a == r.a\n"),
            "    select a\n",
        ),
        (
            query.clone(),
            "    let w = window(partition by a order by a)\n    select a\n",
        ),
        (format!("{rows}table t:\n    from r\n"), "    select a\n"),
        (
            format!("{query}    select a\n"),
            "    order by a\n    limit 1\n",
        ),
        (
            format!("{rows}query q:\n    let l:\n        capture c\n"),
            "        from r\n        select a\n    from l\n    select a\n",
        ),
    ];
    for (before, after) in &cases {
        for line in ["\n", "# note\n"] {
            grows(|n| format!("{before}{}{after}", line.repeat(n)), 1000, 2.2);
        }
    }
}

#[test]
fn nested_decisions_are_read_once() {
    // A decision nested in another's alternatives: at most quadratic in the depth.
    for form in [
        "g(E)",
        "any(E for c in rows)",
        "cast(E as Int)",
        "g(1, order(E))",
    ] {
        grows(
            |d| format!("{EARLIER_ERROR}{}", qualify(&nest(form, d))),
            5,
            4.5,
        );
        grows(|d| qualify(&nest(form, d)), 5, 4.5);
        grows(|d| select(&nest(form, d)), 5, 4.5);
    }
}

fn first(source: &str) -> (usize, String) {
    let d = parse_source(source, None).diagnostics;
    (d.len(), d.first().map(|d| d.repr()).unwrap_or_default())
}

fn p1000(message: &str, line: u32, column: u32) -> String {
    // Python's repr quotes with `"` only a string that holds a `'`.
    let q = if message.contains('\'') { '"' } else { '\'' };
    format!(
        "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message={q}{message}{q}, location=SourceLocation(path=None, line={line}, column={column}, end_line=None, end_column=None), suggestion=None)"
    )
}

#[test]
fn long_and_nested_recovery_diagnostics() {
    // The oracle's diagnostics (0.2.3, CPython 3.13.13) for fuzzdiff's F2 cases at 30 KB
    // and depth 30 (12 for the any and cast nests).
    // The hint for `window` is later than the oracle.
    let window = p1000(
        "Unexpected 'window'; expected end of line. A window call stands in `select:` or \
         `qualify`: name it in `select:`, and use that name in a query that reads this one with \
         `from`.",
        5,
        20,
    );
    assert_eq!(
        first(&format!("{}\n", vec!["table"; 5001].join(" "))),
        (1, p1000("Unexpected 'table'; expected a name.", 1, 7))
    );
    assert_eq!(
        first(&format!(
            "shape Row:\n    id: Int\n    f0: {}\n",
            vec!["Int"; 5000].join(" + ")
        )),
        (
            1,
            p1000(
                "Unexpected '+'; expected 'derive', 'ensure', '@' or end of line.",
                3,
                13
            )
        )
    );
    let calls = qualify(&nest("g(E)", 30));
    assert_eq!(
        first(&format!("{EARLIER_ERROR}{calls}")),
        (1, window.clone())
    );
    assert_eq!(first(&calls), (0, String::new()));
    let any = select(&nest("any(E for c in rows)", 12));
    assert_eq!(first(&format!("{EARLIER_ERROR}{any}")), (1, window.clone()));
    assert_eq!(first(&any), (0, String::new()));
    let cast = select(&nest("cast(E as Int)", 12));
    assert_eq!(first(&format!("{EARLIER_ERROR}{cast}")), (1, window));
    assert_eq!(first(&cast).0, 12);
}
