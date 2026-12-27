//! `_project.project_duckdb_sql` against the oracle: random ASTs from
//! `tools/emit/dump_duckdb_sql.py` (oracle 191f0eed), each record holding the oracle's render (SQL
//! and tokens), `nodes`, `ast_rules_hold`, `written`, `int_bounds` and `literal_holds`.
//! `PIETTO_DUCKDB_SQL_CASES=<file>` runs another dump instead of the fixture.

use std::sync::Arc;

use pietto_emit::_project::project_duckdb_sql as d;
use pietto_emit::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter as Term;
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pyvalue::PyStr;
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(items) = value else {
        panic!("not an object")
    };
    &items
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn i(value: &Value) -> i64 {
    let Value::Int(int) = value else {
        panic!("not an int: {value:?}")
    };
    int.decimal_unlimited().parse().expect("i64")
}

fn oi(value: &Value) -> Option<i64> {
    (!matches!(value, Value::Null)).then(|| i(value))
}

fn os(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| s(value))
}

fn b(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn decimal(text: &str) -> DecimalValue {
    let (negative, body) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let nan = |signaling| DecimalValue::NaN {
        negative,
        signaling,
        payload: String::new(),
    };
    match body {
        "Infinity" => DecimalValue::Infinite { negative },
        "NaN" => nan(false),
        "sNaN" => nan(true),
        _ => DecimalValue::Finite(PyDecimal::from_literal(text).expect("a finite Decimal")),
    }
}

fn value(v: &Value) -> PyValue {
    let a = arr(v);
    let n = |k: usize| i(&a[k]);
    let date = || Date::new(n(1) as i32, n(2) as u32, n(3) as u32).expect("date");
    match s(&a[0]).as_str() {
        "bool" => PyValue::Bool(b(&a[1])),
        "int" => {
            let text = s(&a[1]);
            let (neg, digits) = text
                .strip_prefix('-')
                .map_or((false, text.as_str()), |d| (true, d));
            PyValue::Int(pyvalue::PyInt::from_decimal(neg, digits).expect("digits"))
        }
        "float" => {
            PyValue::Float(pyvalue::float::fromhex(&PyStr::from(s(&a[1]).as_str())).expect("hex"))
        }
        "str" => PyValue::Str(
            PyStr::from_code_points(arr(&a[1]).iter().map(|c| i(c) as u32)).expect("cps"),
        ),
        "dec" => PyValue::Decimal(decimal(&s(&a[1]))),
        "date" => PyValue::Date(date()),
        "dt" => PyValue::Datetime(Datetime {
            date: date(),
            hour: n(4) as u32,
            minute: n(5) as u32,
            second: n(6) as u32,
            microsecond: n(7) as u32,
            utcoffset: oi(&a[8]),
        }),
        other => panic!("value kind {other}"),
    }
}

fn read(v: &Value) -> d::DuckDBRead {
    d::DuckDBRead {
        extra_fields: Vec::new(),
        field: oi(get(v, "field")),
        function: os(get(v, "function")),
    }
}

fn term(v: &Value) -> Term {
    match s(get(v, "t")).as_str() {
        "read" => Term::DuckDBRead(Arc::new(read(v))),
        "lit" => Term::DuckDBLiteral(Arc::new(d::DuckDBLiteral {
            value: value(get(v, "v")),
        })),
        _ => Term::DuckDBParameter(Arc::new(d::DuckDBParameter {
            placeholder: i(get(v, "placeholder")),
            nullable: false,
            tag: s(get(v, "tag")),
            decimal: match get(v, "decimal") {
                Value::Null => None,
                pair => Some((i(&arr(pair)[0]), i(&arr(pair)[1]))),
            },
        })),
    }
}

fn predicate(v: &Value) -> Option<d::Predicate> {
    if matches!(v, Value::Null) {
        return None;
    }
    Some(match s(get(v, "t")).as_str() {
        "logic" => d::Predicate::DuckDBLogic(Arc::new(d::DuckDBLogic {
            operator: s(get(v, "op")),
            operands: arr(get(v, "operands"))
                .iter()
                .map(|o| predicate(o).expect("operand"))
                .collect(),
        })),
        "null" => d::Predicate::DuckDBNullTest(Arc::new(d::DuckDBNullTest {
            read: Arc::new(read(get(v, "read"))),
            negated: b(get(v, "negated")),
        })),
        _ => d::Predicate::DuckDBComparison(Arc::new(d::DuckDBComparison {
            left: term(get(v, "left")),
            operator: s(get(v, "op")),
            right: term(get(v, "right")),
        })),
    })
}

fn select(v: &Value) -> d::DuckDBSelect {
    d::DuckDBSelect {
        early: true,
        stages: None,
        distinct: false,
        decimal_sums: Default::default(),
        zero_sums: Default::default(),
        float_aggregates: Default::default(),
        float_keys: Default::default(),
        float_picks: Default::default(),
        relation: s(get(v, "relation")),
        columns: arr(get(v, "columns"))
            .iter()
            .map(|c| {
                Arc::new(d::DuckDBColumn {
                    extra_fields: Vec::new(),
                    field: oi(get(c, "field")),
                    label: s(get(c, "label")),
                    function: os(get(c, "function")),
                    value: match get(c, "value") {
                        Value::Null => None,
                        a => Some(Arc::new(d::DuckDBComputed {
                            decimal_inputs: Vec::new(),
                            digits: None,
                            operator: s(get(a, "op")),
                            operands: arr(get(a, "operands")).iter().map(term).collect(),
                            tag: s(get(a, "tag")),
                        })),
                    },
                })
            })
            .collect(),
        r#where: predicate(get(v, "where")),
        group_by: arr(get(v, "group_by")).iter().map(i).collect(),
        having: predicate(get(v, "having")),
        order_by: arr(get(v, "order_by"))
            .iter()
            .map(|k| {
                let k = arr(k);
                Arc::new(d::DuckDBOrderKey {
                    computed: None,
                    extra_fields: Vec::new(),
                    field: oi(&k[0]),
                    function: os(&k[1]),
                    descending: b(&k[2]),
                    nulls_first: b(&k[2]),
                })
            })
            .collect(),
        limit: oi(get(v, "limit")).map(d::DuckDBLimit::Static),
        parameters: Vec::new(),
        joins: arr(get(v, "joins"))
            .iter()
            .map(|j| {
                let j = arr(j);
                Arc::new(d::DuckDBJoin {
                    kind: s(&j[0]),
                    start: i(&j[1]),
                    asof: false,
                    on: arr(&j[2])
                        .iter()
                        .map(|p| (i(&arr(p)[0]), i(&arr(p)[1]), false))
                        .collect(),
                })
            })
            .collect(),
    }
}

fn literals(ast: &d::DuckDBSelect) -> Vec<PyValue> {
    fn t(out: &mut Vec<PyValue>, x: &Term) {
        if let Term::DuckDBLiteral(l) = x {
            out.push(l.value.clone());
        }
    }
    fn p(out: &mut Vec<PyValue>, x: &d::Predicate) {
        match x {
            d::Predicate::DuckDBLogic(l) => l.operands.iter().for_each(|o| p(out, o)),
            d::Predicate::DuckDBComparison(c) => {
                t(out, &c.left);
                t(out, &c.right);
            }
            d::Predicate::FieldTest { options, .. } => {
                options.iter().flatten().for_each(|item| t(out, item))
            }
            d::Predicate::Scalar(c) => c.operands.iter().for_each(|item| t(out, item)),
            d::Predicate::DuckDBNullTest(_) => {}
        }
    }
    let mut out = Vec::new();
    for c in &ast.columns {
        for o in c.value.iter().flat_map(|v| &v.operands) {
            t(&mut out, o);
        }
    }
    for x in [&ast.r#where, &ast.having].into_iter().flatten() {
        p(&mut out, x);
    }
    out
}

fn subject_json(subject: &[d::SubjectPart]) -> Vec<String> {
    subject
        .iter()
        .map(|p| match p {
            d::SubjectPart::Name(n) => format!("{n:?}"),
            d::SubjectPart::Index(k) => k.to_string(),
        })
        .collect()
}

// The dump predates field comparisons. Check the shape of each side separately
// using two null tests in the same position, retaining the other restrictions.
fn split_field_pairs(predicate: &mut d::Predicate) -> bool {
    match predicate {
        d::Predicate::DuckDBLogic(node) => {
            let mut changed = false;
            for child in &mut Arc::make_mut(node).operands {
                changed |= split_field_pairs(child);
            }
            changed
        }
        d::Predicate::DuckDBComparison(node) => {
            let (Term::DuckDBRead(left), Term::DuckDBRead(right)) = (&node.left, &node.right)
            else {
                return false;
            };
            if !matches!(node.operator.as_str(), "=" | "<>" | "<" | "<=" | ">" | ">=") {
                return false;
            }
            *predicate = d::Predicate::DuckDBLogic(Arc::new(d::DuckDBLogic {
                operator: "AND".into(),
                operands: [left, right]
                    .map(|read| {
                        d::Predicate::DuckDBNullTest(Arc::new(d::DuckDBNullTest {
                            read: read.clone(),
                            negated: false,
                        }))
                    })
                    .into(),
            }));
            true
        }
        _ => false,
    }
}

#[test]
fn duckdb_sql_matches_oracle() {
    let path = std::env::var("PIETTO_DUCKDB_SQL_CASES").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/duckdb_sql.jsonl"
        )
        .to_owned()
    });
    let text = std::fs::read_to_string(&path).expect("cases");
    let (mut cases, mut rendered) = (0, 0);
    for (line_no, line) in text.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("a record");
        let ast = select(get(&record, "ast"));
        let fields = i(get(&record, "fields"));
        let labels: Vec<String> = arr(get(&record, "labels")).iter().map(s).collect();
        let at = format!("line {}", line_no + 1);
        assert_eq!(ast.nodes(), i(get(&record, "nodes")), "nodes, {at}");
        let mut expanded = ast.clone();
        let paired = expanded.r#where.as_mut().is_some_and(split_field_pairs)
            | expanded.having.as_mut().is_some_and(split_field_pairs);
        let expected = if paired {
            assert!(!b(get(&record, "rules")), "historical field pair, {at}");
            d::ast_rules_hold(&expanded, fields, &labels)
        } else {
            b(get(&record, "rules"))
        };
        assert_eq!(
            d::ast_rules_hold(&ast, fields, &labels),
            expected,
            "rules, {at}"
        );
        if let Value::Array(expected) = get(&record, "render") {
            let (sql, tokens) = d::render(&ast);
            assert_eq!(
                String::from_utf8(sql).expect("UTF-8"),
                s(&expected[0]),
                "sql, {at}"
            );
            let expected_tokens = arr(&expected[1]);
            assert_eq!(tokens.len(), expected_tokens.len(), "token count, {at}");
            for (token, want) in tokens.iter().zip(expected_tokens) {
                let want = arr(want);
                let subject: Vec<String> = arr(&want[4])
                    .iter()
                    .map(|p| match p {
                        Value::Str(_) => format!("{:?}", s(p)),
                        _ => i(p).to_string(),
                    })
                    .collect();
                assert_eq!(
                    (
                        token.start,
                        token.end,
                        token.kind.as_str(),
                        token.role.as_str(),
                        subject_json(&token.subject)
                    ),
                    (
                        i(&want[0]),
                        i(&want[1]),
                        s(&want[2]).as_str(),
                        s(&want[3]).as_str(),
                        subject
                    ),
                    "token, {at}"
                );
            }
            rendered += 1;
        }
        let ranges: indexmap::IndexMap<i64, (i64, i64)> = arr(get(&record, "ranges"))
            .iter()
            .enumerate()
            .map(|(k, r)| (k as i64, (i(&arr(r)[0]), i(&arr(r)[1]))))
            .collect();
        let computed: Vec<_> = ast.columns.iter().filter_map(|c| c.value.clone()).collect();
        let bounds = arr(get(&record, "bounds"));
        let written = arr(get(&record, "written"));
        for ((node, want), count) in computed.iter().zip(bounds).zip(written) {
            assert_eq!(d::written(node), i(count), "written, {at}");
            match want {
                Value::Str(_) => {}
                Value::Null => assert_eq!(d::int_bounds(node, &ranges), None, "bounds, {at}"),
                pair => assert_eq!(
                    d::int_bounds(node, &ranges),
                    Some((i(&arr(pair)[0]), i(&arr(pair)[1]))),
                    "bounds, {at}"
                ),
            }
        }
        let holds = arr(get(&record, "literal_holds"));
        let values = literals(&ast);
        assert_eq!(values.len(), holds.len(), "literal count, {at}");
        for (v, want) in values.iter().zip(holds) {
            assert_eq!(d::literal_holds(v), b(want), "literal_holds {v:?}, {at}");
        }
        cases += 1;
    }
    eprintln!("duckdb_sql: {cases} cases equal ({rendered} rendered)");
    assert!(cases > 0);
}
