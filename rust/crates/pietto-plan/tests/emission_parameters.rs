//! `_project.project_sql_emission_parameters`'s value-domain functions against the oracle.
//!
//! The fixture is `tools/oracle-dumps/dump_emission_parameters.py`'s output (oracle 191f0eed):
//! one `{"f", "a", "r"}` record per call.

// The constant nodes are Send + Sync (rustc proves it); clippy's lint cannot see through the
// plan's recursive records.
#![allow(clippy::arc_with_non_send_sync)]

use p::{Date, Datetime, DecimalValue, PyValue, Raised};
use pietto_plan::_project::project_sql_emission_parameters as p;
use pyvalue::PyStr;
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn s(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("UTF-8").to_owned(),
        // An encoded `str` argument.
        Value::Array(items) if items.len() == 2 => match dec(value) {
            PyValue::Str(text) => text.as_str().expect("UTF-8").to_owned(),
            other => panic!("not a string: {other:?}"),
        },
        other => panic!("not a string: {other:?}"),
    }
}

fn i(value: &Value) -> i64 {
    match value {
        Value::Int(int) => int.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn opt_i(value: &Value) -> Option<i64> {
    (!matches!(value, Value::Null)).then(|| i(value))
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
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

fn decimal(text: &str) -> DecimalValue {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    match body {
        "Infinity" => DecimalValue::Infinite { negative },
        "NaN" => DecimalValue::NaN {
            negative,
            signaling: false,
            payload: String::new(),
        },
        "sNaN" => DecimalValue::NaN {
            negative,
            signaling: true,
            payload: String::new(),
        },
        _ => DecimalValue::Finite(PyDecimal::from_literal(text).expect("a finite Decimal")),
    }
}

fn dec(value: &Value) -> PyValue {
    let a = arr(value);
    let n = |k: usize| i(&a[k]);
    match s(&a[0]).as_str() {
        "none" => PyValue::None,
        "bool" => PyValue::Bool(matches!(a[1], Value::Bool(true))),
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
        "date" => PyValue::Date(Date::new(n(1) as i32, n(2) as u32, n(3) as u32).expect("date")),
        "dt" => PyValue::Datetime(Datetime {
            date: Date::new(n(1) as i32, n(2) as u32, n(3) as u32).expect("date"),
            hour: n(4) as u32,
            minute: n(5) as u32,
            second: n(6) as u32,
            microsecond: n(7) as u32,
            utcoffset: opt_i(&a[8]),
        }),
        "uuid" => PyValue::Uuid(u128::from_str_radix(&s(&a[1]), 16).expect("hex")),
        _ => PyValue::Other,
    }
}

fn json_text(value: &Value) -> String {
    let text = pyvalue::json::dumps(value, &pyvalue::json::DumpsOptions::default()).expect("dumps");
    text.as_str().expect("UTF-8").to_owned()
}

fn enc(value: &PyValue) -> String {
    let st = |t: &str| Value::Str(PyStr::from(t));
    let int = |n: i64| Value::Int(pyvalue::PyInt::from(n));
    let items = match value {
        PyValue::None => vec![st("none")],
        PyValue::Str(text) => vec![
            st("str"),
            Value::Array(text.code_points().map(|c| int(i64::from(c))).collect()),
        ],
        PyValue::Decimal(DecimalValue::Finite(d)) => vec![st("dec"), st(&d.to_sci_string())],
        PyValue::Date(d) => vec![
            st("date"),
            int(d.year.into()),
            int(d.month.into()),
            int(d.day.into()),
        ],
        PyValue::Datetime(t) => vec![
            st("dt"),
            int(t.date.year.into()),
            int(t.date.month.into()),
            int(t.date.day.into()),
            int(t.hour.into()),
            int(t.minute.into()),
            int(t.second.into()),
            int(t.microsecond.into()),
            t.utcoffset.map_or(Value::Null, int),
        ],
        PyValue::Uuid(u) => vec![st("uuid"), st(&format!("{u:032x}"))],
        PyValue::Bool(b) => vec![st("bool"), Value::Bool(*b)],
        PyValue::Int(n) => vec![st("int"), st(&n.decimal_unlimited())],
        PyValue::Float(x) => vec![st("float"), st(&pyvalue::float::hex(*x))],
        other => panic!("enc: {other:?}"),
    };
    json_text(&Value::Array(items))
}

fn raised(error: Raised) -> String {
    format!("raise:{}:{}", error.class, error.message)
}

fn py_bool(b: bool) -> String {
    (if b { "True" } else { "False" }).to_owned()
}

fn storage(value: &Value) -> Option<(i64, i64)> {
    (!matches!(value, Value::Null))
        .then(|| (i(field(value, "precision")), i(field(value, "scale"))))
}

fn decimal_arg(value: &Value) -> Option<(i64, i64)> {
    // `None` comes encoded (`["none"]`), a declared pair as two plain ints.
    matches!(arr(value), [Value::Int(_), Value::Int(_)])
        .then(|| (i(&arr(value)[0]), i(&arr(value)[1])))
}

fn call(f: &str, a: &[Value]) -> Option<String> {
    Some(match f {
        "parameter_physical" => p::parameter_physical(&s(&a[0]), &s(&a[1]))
            .map_or("[\"none\"]".to_owned(), |t| format!("\"{t}\"")),
        "value_valid" => py_bool(p::value_valid(&s(&a[0]), &dec(&a[1]), &s(&a[2]))),
        "scalar_token" => json_text(&Value::Str(PyStr::from(
            p::scalar_token(&s(&a[0]), &dec(&a[1]), &s(&a[2])).as_str(),
        ))),
        "literal_representation" => {
            let value = dec(&a[1]);
            p::literal_representation(&s(&a[0]), &value, &s(&a[2]), p::literal_digits(&value))
                .map_or_else(raised, |v| json_text(&v))
        }
        "parameter_valid" => py_bool(p::parameter_valid(
            &s(&a[0]),
            &dec(&a[1]),
            &s(&a[2]),
            decimal_arg(&a[3]),
        )),
        "wire_value" => {
            let value = p::wire_value(&s(&a[0]), &dec(&a[1]));
            // The dump writes a str result as JSON text and a bool as `True`/`False`.
            match value {
                PyValue::Str(text) => json_text(&Value::Str(text)),
                PyValue::Bool(b) => py_bool(b),
                other => enc(&other),
            }
        }
        "parameter_text" => p::parameter_text(&s(&a[0]), &dec(&a[1]))
            .map_or_else(raised, |t| json_text(&Value::Str(PyStr::from(t.as_str())))),
        "same_value" => {
            // shortcut: two "other" objects have no Rust value to compare.
            if matches!(dec(&a[0]), PyValue::Other) && matches!(dec(&a[1]), PyValue::Other) {
                return None;
            }
            p::same_value(&dec(&a[0]), &dec(&a[1])).map_or_else(raised, py_bool)
        }
        "decimal_fits" => py_bool(p::decimal_fits(&dec(&a[0]), i(&a[1]), i(&a[2]))),
        "parameter_value" => {
            let text = match &a[1] {
                Value::Array(_) => dec(&a[1]),
                _ => PyValue::Other,
            };
            p::parameter_value(&s(&a[0]), &text).map_or_else(raised, |v| enc(&v))
        }
        "anchor_suffix" => p::anchor_suffix(&s(&a[0]), storage(&a[1]))
            .map_or_else(raised, |t| json_text(&Value::Str(PyStr::from(t.as_str())))),
        other => panic!("unknown function {other}"),
    })
}

#[test]
fn emission_parameters_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let text = include_str!("fixtures/emission_parameters.jsonl");
    let (mut equal, mut skipped, mut failures) = (0, 0, Vec::new());
    for line in text.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("a record");
        let f = s(field(&record, "f"));
        let args = arr(field(&record, "a"));
        let mut want = s(field(&record, "r"));
        if f == "parameter_physical" && s(&args[0]) == "mysql" && s(&args[1]) == "UUID" {
            // The dump predates MySQL's 16-byte UUID parameter binding.
            assert_eq!(want, r#"["none"]"#);
            want = r#""my_uuid_bytes""#.to_owned();
        }
        let dated = |k: usize, kind: &str| s(&arr(&args[k])[0]) == kind;
        if f == "wire_value" && (dated(1, "date") || dated(1, "dt")) {
            // The dump predates the constants of these types, whose wire value is a text.
            let part = |k: usize| i(&arr(&args[1])[k]);
            want = format!("\"{:04}-{:02}-{:02}", part(1), part(2), part(3));
            if dated(1, "dt") {
                let time = [4, 5, 6].map(|k| format!("{:02}", part(k))).join(":");
                want = format!("{want} {time}.{:06}", part(7));
            }
            want.push('"');
        }
        let Some(got) = call(&f, args) else {
            skipped += 1;
            continue;
        };
        // A library ValueError's message (datetime, UUID) never surfaces: callers catch the class.
        let masked =
            want.starts_with("raise:ValueError:") && got == "raise:ValueError:parameter text";
        if got == want || masked {
            equal += 1;
        } else {
            failures.push(format!("{line}\n    got {got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        equal + failures.len(),
        failures[..failures.len().min(30)].join("\n")
    );
    assert!(
        equal > 7000 && skipped == 1,
        "{equal} equal, {skipped} skipped"
    );
}

mod chains {
    //! The constant-chain readers (`tag_of`, `typed_null`, `value_nodes`, `result_value`,
    //! `representation`, `literal_token`) over compiled plan values, against
    //! `tools/plan/dump_constant_chains.py`'s output (`PIETTO_PLAN_CHAINS` names a larger run).

    use super::*;
    use p::{Original, SQLAnchor, SQLLiteral, SQLNull, SQLUnary, Site, ValueNode};
    use pietto_ast::ast_nodes::Ast;
    use pietto_plan::_project::project_sql_plan::{CompiledLiteralPosition, CompiledLiteralSite};
    use pietto_plan::_project::project_sql_plan_expressions::{
        CompiledExpressionPrimitive, CompiledLiteral, CompiledPlanValue, CompiledPlanValueBase,
    };
    use pietto_plan::_project::project_sql_plan_literals::{
        ProjectSQLLiteralDisposition, ProjectSQLLiteralRole,
    };
    use pietto_plan::py::{
        SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter, SQLNullOrSQLAnchorOrSQLUnary,
    };
    use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
    use pietto_semantic::semantic::model::{
        EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
    };
    use std::sync::Arc;

    fn value_type(d: &Value) -> Arc<ValueType> {
        let d = arr(d);
        Arc::new(ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: s(&d[0]),
                kind: if s(&d[1]) == "builtin" {
                    TypeKind::Builtin
                } else {
                    TypeKind::Enum
                },
                definition: None,
            }),
            nullability: match s(&d[2]).as_str() {
                "non_null" => EffectiveNullability::NonNull,
                "nullable" => EffectiveNullability::Nullable,
                _ => EffectiveNullability::Unknown,
            },
            kind: if s(&d[3]) == "known" {
                ValueTypeKind::Known
            } else {
                ValueTypeKind::Unknown
            },
            digits: Default::default(),
        })
    }

    fn reference() -> Arc<CompiledIRReference> {
        Arc::new(CompiledIRReference {
            scope: pietto_project_core::py::Object,
            kind: "literal".to_owned(),
            position: 0,
        })
    }

    fn primitive(value: PyValue, operator: Option<String>) -> Arc<CompiledExpressionPrimitive> {
        Arc::new(CompiledExpressionPrimitive {
            value,
            operator,
            negated: false,
        })
    }

    /// The chain `c` describes, and its leaf's original.
    fn build(c: &Value) -> (SQLNullOrSQLAnchorOrSQLUnary, Original) {
        let value = dec(field(c, "value"));
        let literal = primitive(value.clone(), None);
        let leaf = Original::Compiled(CompiledPlanValue::CompiledLiteral(Arc::new(
            CompiledLiteral {
                r#ref: reference(),
                value_type: value_type(field(c, "leaf")),
                expression: literal.clone(),
                operands: Vec::new(),
            },
        )));
        let site = Site::Compiled(Arc::new(CompiledLiteralSite {
            r#ref: reference(),
            position: Arc::new(CompiledLiteralPosition {
                owner: pietto_plan::py::Object,
                role: ProjectSQLLiteralRole::Select,
                literal,
                expression: reference(),
                ancestry: pietto_project_base::_project::project_compiled_schema::Value::Tuple(
                    Vec::new(),
                ),
            }),
            disposition: ProjectSQLLiteralDisposition::Bound,
            reason: None,
        }));
        if matches!(field(c, "null"), Value::Bool(true)) {
            let null = SQLNull {
                original: leaf.clone(),
                site,
            };
            return (SQLNullOrSQLAnchorOrSQLUnary::SQLNull(Arc::new(null)), leaf);
        }
        let operand = SQLLiteralOrSQLParameter::SQLLiteral(Arc::new(SQLLiteral {
            original: leaf.clone(),
            site,
            value,
        }));
        let anchor = SQLAnchor {
            original: leaf.clone(),
            physical_type: "carrier".to_owned(),
            operand,
            label: None,
        };
        let mut node = SQLAnchorOrSQLUnary::SQLAnchor(Arc::new(anchor));
        for sign in arr(field(c, "signs")) {
            let original = Original::Compiled(CompiledPlanValue::CompiledPlanValueBase(Arc::new(
                CompiledPlanValueBase {
                    r#ref: reference(),
                    value_type: value_type(field(sign, "type")),
                    expression: primitive(PyValue::None, Some(s(field(sign, "op")))),
                    operands: Vec::new(),
                },
            )));
            node = SQLAnchorOrSQLUnary::SQLUnary(Arc::new(SQLUnary {
                original,
                operand: node,
            }));
        }
        let node = match node {
            SQLAnchorOrSQLUnary::SQLAnchor(a) => SQLNullOrSQLAnchorOrSQLUnary::SQLAnchor(a),
            SQLAnchorOrSQLUnary::SQLUnary(u) => SQLNullOrSQLAnchorOrSQLUnary::SQLUnary(u),
        };
        (node, leaf)
    }

    fn text(value: Option<&str>) -> String {
        value.map_or("None".to_owned(), |t| {
            json_text(&Value::Str(PyStr::from(t)))
        })
    }

    /// `scalar_token`'s precondition: the value has `tag`'s Python type (else Python raises
    /// AttributeError or spells an off-domain value, which no caller reaches).
    fn token_domain(tag: Option<&str>, value: &PyValue) -> bool {
        match tag {
            Some("Bool") => matches!(value, PyValue::Bool(_)),
            Some("Int") => matches!(value, PyValue::Int(_)),
            Some("Float") => matches!(value, PyValue::Float(_)),
            _ => matches!(value, PyValue::Str(_)),
        }
    }

    #[test]
    fn constant_chains_match_the_oracle() {
        let _floats = pietto_syntax::forge_float_literals::read();
        let owned;
        let text_all = match std::env::var("PIETTO_PLAN_CHAINS") {
            Ok(path) => {
                owned = std::fs::read_to_string(path).expect("chains file");
                owned.as_str()
            }
            Err(_) => include_str!("fixtures/constant_chains.jsonl"),
        };
        let ast = Ast::new();
        let (mut cells, mut failures) = (0, Vec::new());
        for line in text_all.lines() {
            let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("a record");
            let (c, r) = (field(&record, "c"), field(&record, "r"));
            if line.contains(r#"["Date", "builtin", "non_null", "known"]"#)
                || line.contains(r#"["Timestamp", "builtin", "non_null", "known"]"#)
            {
                // The dump predates the constants of these types and gives the chain another
                // value: `a_date_constant_is_a_literal_in_its_header_carrier` has theirs.
                continue;
            }
            let (node, leaf) = build(c);
            let nodes = p::value_nodes(&node);
            let names: Vec<Value> = nodes
                .iter()
                .map(|n| {
                    Value::Str(PyStr::from(match n {
                        ValueNode::SQLNull(_) => "SQLNull",
                        ValueNode::SQLUnary(_) => "SQLUnary",
                        ValueNode::SQLAnchor(_) => "SQLAnchor",
                        ValueNode::SQLLiteral(_) => "SQLLiteral",
                        ValueNode::SQLParameter(_) => "SQLParameter",
                    }))
                })
                .collect();
            let mut got = vec![
                ("tag_of", text(p::tag_of(&ast, &leaf))),
                ("typed_null", py_bool(p::typed_null(&ast, &leaf))),
                (
                    "result_value",
                    p::result_value(&ast, &node).map_or_else(raised, |v| enc(&v)),
                ),
            ];
            for family in ["postgres", "mysql"] {
                let representation =
                    p::representation(&ast, &node, family).map_or_else(raised, |v| json_text(&v));
                got.push((
                    if family == "postgres" {
                        "representation_postgres"
                    } else {
                        "representation_mysql"
                    },
                    representation,
                ));
                let token_key = if family == "postgres" {
                    "literal_token_postgres"
                } else {
                    "literal_token_mysql"
                };
                let leaf_node = nodes.last().expect("a leaf");
                let in_domain = match leaf_node {
                    ValueNode::SQLLiteral(l) => {
                        token_domain(p::tag_of(&ast, &l.original), &l.value)
                    }
                    _ => true,
                };
                if in_domain {
                    let token = p::literal_token(&ast, leaf_node, family);
                    got.push((
                        token_key,
                        json_text(&Value::Str(PyStr::from(token.as_str()))),
                    ));
                }
            }
            let mut check = |key: &str, have: String| {
                cells += 1;
                let want = match field(r, key) {
                    Value::Str(t) => t.as_str().expect("UTF-8").to_owned(),
                    other => json_text(other),
                };
                // The oracle had no exact literal: a leaf of that type has a tag here, and a value
                // that is none fails with another error.
                let exact = line.contains(r#"["Decimal", "builtin", "non_null", "known"]"#)
                    && (key == "tag_of" && want == "None" && have == r#""Decimal""#
                        || want.starts_with("raise:") && have.starts_with("raise:"));
                if have != want && !exact {
                    failures.push(format!("{key}: {line}\n    got {have}"));
                }
            };
            check("value_nodes", json_text(&Value::Array(names)));
            for (key, have) in got {
                check(key, have);
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {cells} differ:\n{}",
            failures.len(),
            failures[..failures.len().min(20)].join("\n")
        );
        eprintln!("{cells} cells equal");
        assert!(cells > 8000, "{cells} cells");
    }

    #[test]
    fn a_date_constant_is_a_literal_in_its_header_carrier() {
        let ast = Ast::new();
        for (family, kind, value, storage, token) in [
            (
                "postgres",
                "Date",
                r#"["date", 2024, 2, 29]"#,
                r#"{"kind": "pg_date"}"#,
                "'2024-02-29'",
            ),
            (
                "mysql",
                "Date",
                r#"["date", 1000, 1, 1]"#,
                r#"{"kind": "my_date"}"#,
                "'1000-01-01'",
            ),
            (
                "postgres",
                "Timestamp",
                r#"["dt", 2024, 2, 29, 8, 30, 0, 250000, null]"#,
                r#"{"kind": "pg_timestamp", "fractional_seconds": 6}"#,
                "'2024-02-29 08:30:00.250000'",
            ),
            (
                "mysql",
                "Timestamp",
                r#"["dt", 2024, 2, 29, 8, 30, 0, 0, null]"#,
                r#"{"kind": "my_datetime", "fractional_seconds": 6}"#,
                "'2024-02-29 08:30:00.000000'",
            ),
        ] {
            let chain = format!(
                r#"{{"null": false, "leaf": ["{kind}", "builtin", "non_null", "known"], "value": {value}, "signs": []}}"#
            );
            let chain = loads(&PyStr::from(chain), &mut Hooks::default()).expect("a chain");
            let (node, leaf) = build(&chain);
            assert_eq!(p::tag_of(&ast, &leaf), Some(kind));
            let representation = p::representation(&ast, &node, family).expect("in its domain");
            assert_eq!(
                json_text(&representation),
                format!(
                    r#"{{"storage": {storage}, "nullable": false, "domain": {{"kind": "{}"}}}}"#,
                    kind.to_lowercase()
                )
            );
            let nodes = p::value_nodes(&node);
            let leaf = nodes.last().expect("a leaf");
            assert_eq!(p::literal_token(&ast, leaf, family), token);
        }
    }
}
