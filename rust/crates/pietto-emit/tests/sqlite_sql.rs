//! `_project.project_sqlite_sql` against the oracle: the random ASTs of
//! `tools/emit3/dump_sqlite_sql.py` (oracle 191f0eed) and their `render`, `size`,
//! `ast_rules_hold` and `literal_text`. `PIETTO_SQLITE_SQL=<file>` runs another dump.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::LiteralValue;
use pietto_emit::_project::project_sqlite_sql::*;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn int(value: &Value) -> i64 {
    let Value::Int(found) = value else {
        panic!("not an int: {value:?}")
    };
    found.decimal_unlimited().parse().expect("an i64")
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn b(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn sub(value: &Value) -> Subject {
    usize::try_from(int(value)).expect("a subject")
}

fn literal(value: &Value) -> LiteralValue {
    let parts = arr(value);
    match s(&parts[0]).as_str() {
        "none" => LiteralValue::None,
        "bool" => LiteralValue::Bool(b(&parts[1])),
        "int" => {
            let text = s(&parts[1]);
            let negative = text.starts_with('-');
            LiteralValue::Int(PyInt::from_decimal(negative, text.trim_start_matches('-')).unwrap())
        }
        "float" => LiteralValue::Float(
            pyvalue::float::fromhex(&PyStr::from(s(&parts[1]).as_str())).expect("hex"),
        ),
        _ => LiteralValue::Str(
            arr(&parts[1])
                .iter()
                .map(|c| char::from_u32(int(c) as u32).unwrap())
                .collect(),
        ),
    }
}

fn opt(value: &Value) -> Option<SQLiteExpression> {
    (!matches!(value, Value::Null)).then(|| expr(value))
}

fn column(p: &[Value]) -> Arc<SQLiteColumn> {
    Arc::new(SQLiteColumn {
        field: int(&p[1]),
        subject: sub(&p[2]),
        input: int(&p[3]),
    })
}

fn key(value: &Value) -> Arc<SQLiteKey> {
    let p = arr(value);
    Arc::new(SQLiteKey {
        value: expr(&p[0]),
        collate: b(&p[1]),
        descending: (!matches!(p[2], Value::Null)).then(|| b(&p[2])),
        subject: sub(&p[3]),
    })
}

fn bound(value: &Value) -> Bound {
    let p = arr(value);
    (s(&p[0]), (!matches!(p[1], Value::Null)).then(|| int(&p[1])))
}

fn expr(value: &Value) -> SQLiteExpression {
    use SQLiteExpression as E;
    let p = arr(value);
    match s(&p[0]).as_str() {
        "col" => E::SQLiteColumn(column(p)),
        "lit" => E::SQLiteLiteral(Arc::new(SQLiteLiteral {
            value: literal(&p[1]),
            subject: sub(&p[2]),
        })),
        "param" => E::SQLiteParameter(Arc::new(SQLiteParameter {
            number: int(&p[1]),
            subject: sub(&p[2]),
        })),
        "cmp" => E::SQLiteComparison(Arc::new(SQLiteComparison {
            operator: s(&p[1]),
            left: expr(&p[2]),
            right: expr(&p[3]),
            collate: b(&p[4]),
            subject: sub(&p[5]),
        })),
        "log" => E::SQLiteLogical(Arc::new(SQLiteLogical {
            operator: s(&p[1]),
            left: expr(&p[2]),
            right: expr(&p[3]),
            subject: sub(&p[4]),
        })),
        "not" => E::SQLiteNot(Arc::new(SQLiteNot {
            operand: expr(&p[1]),
            subject: sub(&p[2]),
        })),
        "null" => E::SQLiteIsNull(Arc::new(SQLiteIsNull {
            operand: expr(&p[1]),
            negated: b(&p[2]),
            subject: sub(&p[3]),
        })),
        "arith" => E::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
            operator: s(&p[1]),
            left: expr(&p[2]),
            right: expr(&p[3]),
            subject: sub(&p[4]),
        })),
        "neg" => E::SQLiteNegative(Arc::new(SQLiteNegative {
            operand: expr(&p[1]),
            subject: sub(&p[2]),
        })),
        "abs" => E::SQLiteAbs(Arc::new(SQLiteAbs {
            operand: expr(&p[1]),
            subject: sub(&p[2]),
        })),
        "agg" => E::SQLiteAggregate(Arc::new(SQLiteAggregate {
            function: s(&p[1]),
            argument: opt(&p[2]),
            second_argument: None,
            order_by: vec![],
            collate: b(&p[3]),
            subject: sub(&p[4]),
        })),
        "win" => E::SQLiteWindow(Arc::new(SQLiteWindow {
            function: s(&p[1]),
            argument: (!matches!(p[2], Value::Null)).then(|| column(arr(&p[2]))),
            count: None,
            default: None,
            partition_by: arr(&p[3]).iter().map(key).collect(),
            order_by: arr(&p[4]).iter().map(key).collect(),
            frame: (!matches!(p[5], Value::Null)).then(|| {
                let f = arr(&p[5]);
                Arc::new(SQLiteFrame {
                    unit: s(&f[0]),
                    start: bound(&f[1]),
                    end: bound(&f[2]),
                    subject: sub(&f[3]),
                })
            }),
            subject: sub(&p[6]),
        })),
        other => panic!("unknown node {other}"),
    }
}

fn select(value: &Value) -> SQLiteSelect {
    let strings = |v: &Value| arr(v).iter().map(s).collect::<Vec<_>>();
    SQLiteSelect {
        distinct: None,
        table: s(get(value, "table")),
        columns: strings(get(value, "columns")),
        results: arr(get(value, "results"))
            .iter()
            .map(|r| {
                let p = arr(r);
                Arc::new(SQLiteResult {
                    collate: false,
                    value: expr(&p[0]),
                    label: s(&p[1]),
                    subject: sub(&p[2]),
                    export: sub(&p[3]),
                })
            })
            .collect(),
        r#where: opt(get(value, "where")),
        group_by: arr(get(value, "group_by")).iter().map(key).collect(),
        having: opt(get(value, "having")),
        order_by: arr(get(value, "order_by")).iter().map(key).collect(),
        limit: match get(value, "limit") {
            Value::Null => None,
            limit => Some(Arc::new(SQLiteLimit {
                value: int(&arr(limit)[0]),
                subject: sub(&arr(limit)[1]),
            })),
        },
        subject: sub(get(value, "subject")),
        source: sub(get(value, "source")),
        joins: arr(get(value, "joins"))
            .iter()
            .map(|j| {
                let p = arr(j);
                Arc::new(SQLiteJoin {
                    kind: s(&p[0]),
                    table: s(&p[1]),
                    columns: strings(&p[2]),
                    on: Some(expr(&p[3])),
                    subject: sub(&p[4]),
                    source: sub(&p[5]),
                })
            })
            .collect(),
    }
}

/// The literals in the oracle's order (a stack walk from the last root).
fn literals(ast: &SQLiteSelect) -> Vec<(Option<String>, Option<String>)> {
    let mut pending: Vec<SQLiteExpression> = ast
        .results
        .iter()
        .map(|r| r.value.clone())
        .chain(ast.joins.iter().filter_map(|j| j.on.clone()))
        .chain(ast.r#where.clone())
        .chain(ast.having.clone())
        .chain(
            ast.group_by
                .iter()
                .chain(&ast.order_by)
                .map(|k| k.value.clone()),
        )
        .collect();
    let mut found = Vec::new();
    while let Some(node) = pending.pop() {
        if let SQLiteExpression::SQLiteLiteral(n) = &node {
            found.push((literal_text(&n.value, false), literal_text(&n.value, true)));
        }
        pending.extend(_children(&node));
    }
    found
}

#[test]
fn sqlite_sql_matches_oracle() {
    let path = std::env::var("PIETTO_SQLITE_SQL").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/sqlite_sql.jsonl"
        )
        .into()
    });
    let text = std::fs::read_to_string(&path).expect("the dump");
    let (mut cases, mut rendered, mut held) = (0, 0, 0);
    for (number, line) in text.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let ast = select(get(&record, "ast"));
        let labels: Vec<String> = arr(get(&record, "labels")).iter().map(s).collect();
        let fields: BTreeSet<(i64, i64)> = arr(get(&record, "text_fields"))
            .iter()
            .map(|p| (int(&arr(p)[0]), int(&arr(p)[1])))
            .collect();
        let parameters: BTreeSet<i64> = arr(get(&record, "text_parameters"))
            .iter()
            .map(int)
            .collect();
        let size_found = size(&ast);
        let size_expected = arr(get(&record, "size"));
        assert_eq!(
            size_found,
            (int(&size_expected[0]), int(&size_expected[1])),
            "size, case {number}"
        );
        let rules = ast_rules_hold(&ast, &labels, &fields, &parameters);
        assert_eq!(
            rules,
            b(get(&record, "rules")),
            "rules, case {number}: {line}"
        );
        held += usize::from(rules);
        let expected: Vec<(Option<String>, Option<String>)> = arr(get(&record, "literals"))
            .iter()
            .map(|p| {
                let o = |v: &Value| (!matches!(v, Value::Null)).then(|| s(v));
                (o(&arr(p)[0]), o(&arr(p)[1]))
            })
            .collect();
        assert_eq!(literals(&ast), expected, "literals, case {number}");
        if let Value::Array(render_expected) = get(&record, "render") {
            let (sql, tokens) = render(&ast);
            let sql_expected: Vec<u8> = arr(&render_expected[0])
                .iter()
                .map(|b| int(b) as u8)
                .collect();
            assert_eq!(sql, sql_expected, "sql, case {number}");
            let tokens_expected: Vec<Token> = arr(&render_expected[1])
                .iter()
                .map(|t| {
                    let p = arr(t);
                    let leak = |v: &Value| -> &'static str { Box::leak(s(v).into_boxed_str()) };
                    Token {
                        start: int(&p[0]),
                        end: int(&p[1]),
                        kind: leak(&p[2]),
                        role: leak(&p[3]),
                        subject: sub(&p[4]),
                    }
                })
                .collect();
            assert_eq!(tokens, tokens_expected, "tokens, case {number}");
            rendered += 1;
        }
        cases += 1;
    }
    eprintln!("{cases} cases equal: {rendered} rendered, {held} hold the rules");
    assert!(cases > 0 && rendered > 0 && held > 0);
}
