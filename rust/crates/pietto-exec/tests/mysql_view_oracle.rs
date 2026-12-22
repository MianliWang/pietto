//! `_project.project_mysql_view_source` and its verification against the oracle: the cases of
//! `tools/exec2/dump_mysql_view.py` (oracle 191f0eed): `lex`, `recognize_view` + `verify_view`
//! over generated and mutated view texts, `verify_view` over damaged derivation trees, and
//! `verify_closure` + `security_paths` over generated closures. `PIETTO_MYSQL_VIEW=<file>` runs
//! another dump.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_mysql_view_source::{
    Node, ViewDefinition, ViewLimits, ViewSourceError, lex, recognize_view,
};
use pietto_exec::_project::project_mysql_view_source_verification::{
    Key, SourceObject, security_paths, verify_closure, verify_view, verify_view_columns,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::json::{Key as JKey, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == JKey::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn at<'a>(value: &'a Value, name: &str) -> &'a Value {
    get(value, name).unwrap_or_else(|| panic!("no {name}"))
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn s(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("UTF-8").to_owned(),
        _ => panic!("not a string: {value:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(found) => found.decimal_unlimited().parse().expect("an i64"),
        _ => panic!("not an int: {value:?}"),
    }
}

fn key(value: &Value) -> Key {
    let items = arr(value);
    (s(&items[0]), s(&items[1]))
}

fn limits(value: Option<&Value>) -> ViewLimits {
    match value {
        None | Some(Value::Null) => ViewLimits::default(),
        Some(items) => {
            let n: Vec<i64> = arr(items).iter().map(int).collect();
            ViewLimits {
                bytes: n[0],
                tokens: n[1],
                depth: n[2],
                objects: n[3],
                edges: n[4],
            }
        }
    }
}

fn vs(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn vi(n: i64) -> Value {
    Value::Int(PyInt::from(n))
}

fn err(error: &ViewSourceError) -> Value {
    Value::Object(vec![(JKey::Str(PyStr::from("err")), vs(&error.0))])
}

fn tree(node: &Node) -> Value {
    Value::Array(vec![
        vs(&node.rule),
        vi(node.start),
        vi(node.end),
        Value::Array(node.children.iter().map(|c| tree(c)).collect()),
    ])
}

fn refs(items: &[(i64, String, String)]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|(site, schema, name)| Value::Array(vec![vi(*site), vs(schema), vs(name)]))
            .collect(),
    )
}

fn key_value(key: &Key) -> Value {
    Value::Array(vec![vs(&key.0), vs(&key.1)])
}

/// A node table row list back to a tree (a shared id is one shared node).
fn build(rows: &[Value]) -> Arc<Node> {
    fn node(rows: &[Value], id: usize, made: &mut Vec<Option<Arc<Node>>>) -> Arc<Node> {
        if let Some(done) = &made[id] {
            return done.clone();
        }
        let row = arr(&rows[id]);
        let children = arr(&row[3])
            .iter()
            .map(|c| node(rows, int(c) as usize, made))
            .collect();
        let built = Node::new(&s(&row[0]), int(&row[1]), int(&row[2]), children);
        made[id] = Some(built.clone());
        built
    }
    node(rows, 0, &mut vec![None; rows.len()])
}

fn view_of(doc: &Value) -> ViewDefinition {
    let mut view = ViewDefinition::new(
        key(at(doc, "key")),
        s(at(doc, "sql")),
        s(at(doc, "charset")),
        s(at(doc, "collation")),
        build(arr(at(doc, "tree"))),
        arr(at(doc, "refs"))
            .iter()
            .map(|r| {
                let r = arr(r);
                (int(&r[0]), s(&r[1]), s(&r[2]))
            })
            .collect(),
    );
    view.sql_mode = s(at(doc, "sql_mode"));
    view.quote_show_create = int(at(doc, "qsc"));
    view
}

fn cell(value: &Value) -> PyValue {
    match value {
        Value::Null => PyValue::None,
        Value::Bool(b) => PyValue::Bool(*b),
        Value::Int(n) => PyValue::Int(n.clone()),
        Value::Float(f) => PyValue::Float(*f),
        Value::Str(text) => PyValue::Str(text.clone()),
        _ => panic!("not a cell: {value:?}"),
    }
}

fn object(doc: &Value) -> Arc<SourceObject> {
    Arc::new(SourceObject {
        key: key(at(doc, "key")),
        kind: s(at(doc, "kind")),
        engine: match at(doc, "engine") {
            Value::Null => None,
            other => Some(s(other)),
        },
        columns: arr(at(doc, "columns"))
            .iter()
            .map(|c| arr(c).iter().map(cell).collect())
            .collect(),
        view: match at(doc, "view") {
            Value::Null => None,
            other => Some(Arc::new(view_of(other))),
        },
        context: arr(at(doc, "context")).iter().map(cell).collect(),
        native_definition: s(at(doc, "native")),
    })
}

fn result<T>(found: Result<T, ViewSourceError>, ok: impl FnOnce(T) -> Value) -> Value {
    found.map_or_else(|e| err(&e), ok)
}

#[test]
fn mysql_view_source_matches_the_oracle() {
    let path = std::env::var("PIETTO_MYSQL_VIEW").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mysql_view.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let kind = s(at(&record, "t"));
        for side in ["out", "verify"] {
            if let Some(expected @ Value::Object(_)) = get(&record, side) {
                assert!(get(expected, "exc").is_none(), "the oracle raised: {line}");
            }
        }
        match kind.as_str() {
            "lex" => {
                let found = result(
                    lex(&s(at(&record, "sql")), &limits(get(&record, "limits"))),
                    |tokens| {
                        Value::Array(
                            tokens
                                .iter()
                                .map(|t| {
                                    Value::Array(vec![
                                        vs(&t.kind),
                                        vs(&t.value),
                                        vi(t.start),
                                        vi(t.end),
                                    ])
                                })
                                .collect(),
                        )
                    },
                );
                assert_eq!(&found, at(&record, "out"), "{line}");
            }
            "view" => {
                let lim = limits(get(&record, "limits"));
                let view = recognize_view(
                    &key(at(&record, "key")),
                    &s(at(&record, "sql")),
                    &s(at(&record, "charset")),
                    &s(at(&record, "collation")),
                    &lim,
                );
                let found = match &view {
                    Err(e) => err(e),
                    Ok(view) => Value::Object(vec![
                        (JKey::Str(PyStr::from("tree")), tree(&view.tree)),
                        (JKey::Str(PyStr::from("refs")), refs(&view.references)),
                    ]),
                };
                assert_eq!(&found, at(&record, "out"), "{line}");
                if let Ok(view) = view {
                    let verified = result(verify_view(&view, &lim), |r| refs(&r));
                    assert_eq!(&verified, at(&record, "verify"), "{line}");
                }
            }
            "vtree" => {
                let view = view_of(&record);
                let verified = result(verify_view(&view, &ViewLimits::default()), |r| refs(&r));
                assert_eq!(&verified, at(&record, "verify"), "{line}");
            }
            "closure" => {
                let roots: Vec<Key> = arr(at(&record, "roots")).iter().map(key).collect();
                let objects: Vec<Arc<SourceObject>> =
                    arr(at(&record, "objects")).iter().map(object).collect();
                let context: Vec<PyValue> = arr(at(&record, "context")).iter().map(cell).collect();
                let lim = limits(get(&record, "limits"));
                let found = result(verify_closure(&roots, &objects, &context, &lim), |edges| {
                    Value::Array(
                        edges
                            .iter()
                            .map(|(a, site, b)| {
                                Value::Array(vec![key_value(a), vi(*site), key_value(b)])
                            })
                            .collect(),
                    )
                });
                assert_eq!(&found, at(&record, "out"), "{line}");
                if let Some(security) = get(&record, "security") {
                    let paths = security_paths(
                        &roots,
                        &objects,
                        &s(at(security, "account")),
                        &s(at(security, "roles")),
                        &lim,
                    );
                    let found = result(paths, |paths| {
                        Value::Array(
                            paths
                                .iter()
                                .map(|(path, key, sec, eff, roles)| {
                                    Value::Array(vec![
                                        Value::Array(path.iter().map(|p| vi(*p)).collect()),
                                        key_value(key),
                                        vs(sec),
                                        vs(eff),
                                        vs(roles),
                                    ])
                                })
                                .collect(),
                        )
                    });
                    assert_eq!(&found, at(security, "out"), "{line}");
                }
            }
            other => panic!("unknown record {other}"),
        }
        *counts.entry(kind).or_default() += 1;
    }
    eprintln!("mysql_view: {counts:?} equal");
    assert!(counts.len() == 4, "{counts:?}");
}

/// `verify_view_columns` beside the oracle: each output column of a view, of a union branch and of
/// a derived table, is a column, a bare literal or an operation that is NULL when a column that it
/// reads is; a subquery of a WHERE publishes no column.
#[test]
fn view_columns_are_null_in_a_missing_row() {
    let key = ("db".to_owned(), "v".to_owned());
    let view = |query: &str| {
        let sql = format!(
            "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER VIEW `v` AS {query}"
        );
        let lim = ViewLimits::default();
        recognize_view(&key, &sql, "utf8mb4", "utf8mb4_0900_bin", &lim).expect(&sql)
    };
    let computed = Err(ViewSourceError::new("MYSQL_VIEW_COMPUTED_COLUMN"));
    for (columns, admitted) in [
        ("`t`.`id` AS `id`,`t`.`m` AS `m`", true),
        ("`t`.*", true),
        ("1 AS `x`", true),
        ("_utf8mb4'a' AS `x`", true),
        ("NULL AS `x`", true),
        ("-(`t`.`m`) AS `x`", true),
        ("(not(`t`.`m`)) AS `x`", true),
        ("cast(`t`.`m` as signed) AS `x`", true),
        ("((`t`.`m` + 1) * 2) AS `x`", true),
        ("(`t`.`m` = 1) AS `x`", true),
        ("((`t`.`m` > 0) and (`t`.`id` > 0)) AS `x`", true),
        ("cast(1 as signed) AS `x`", false),
        ("(1 + 0) AS `x`", false),
        ("-(1) AS `x`", false),
        ("(`t`.`m` is null) AS `x`", false),
        ("(`t`.`m` is not null) AS `x`", false),
        ("(`t`.`m` <=> 1) AS `x`", false),
        ("((`t`.`m` > 0) or true) AS `x`", false),
        ("((`t`.`m` > 0) and false) AS `x`", false),
        ("current_user() AS `x`", false),
        ("(select `u`.`id` from `u`) AS `x`", false),
    ] {
        let found = verify_view_columns(&view(&format!("select {columns} from `t`")));
        assert_eq!(
            found,
            if admitted { Ok(()) } else { computed.clone() },
            "{columns}"
        );
    }
    for (query, admitted) in [
        (
            "select `t`.`id` AS `id` from `t` union all select 1 AS `id` from `u`",
            true,
        ),
        (
            "select `t`.`id` AS `id` from `t` union all select -(1) AS `id` from `u`",
            false,
        ),
        (
            "select `d`.`x` AS `x` from (select (1 + 0) AS `x` from `t`) `d`",
            false,
        ),
        (
            "select `t`.`id` AS `id` from `t` where (`t`.`id` = (select (1 + 0) from `u`))",
            true,
        ),
    ] {
        let found = verify_view_columns(&view(query));
        assert_eq!(
            found,
            if admitted { Ok(()) } else { computed.clone() },
            "{query}"
        );
    }
}
