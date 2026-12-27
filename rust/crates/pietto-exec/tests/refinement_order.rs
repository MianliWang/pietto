//! `_project.project_refinement_order` and the pure helpers of `project_refinement_rendering`
//! against the oracle: the cases of `tools/exec1/dump_refinement_order.py` (oracle 191f0eed).
//! `PIETTO_REFINEMENT_ORDER=<file>` runs another dump.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_refinement_order::{
    Coordinate, CoordinateAddress, KeyOrder, before, check_coordinates, compare, equality,
};
use pietto_exec::_project::project_refinement_rendering::{
    Arg, CTE, Expr, Join, Order, Relation, Select, SetQuery, Source, Statement, Syntax, syntax_work,
};
use pietto_exec::py::{IntOrExpr, SelectOrSetQuery, ValueError};
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no {name} in {value:?}"))
}

fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(pairs) if pairs.iter().any(|(k, _)| *k == Key::Str(PyStr::from(name))))
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("not a str: {value:?}")
    };
    s.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(i) = value else {
        panic!("not an int: {value:?}")
    };
    i.decimal_unlimited().parse().expect("i64")
}

fn boolean(value: &Value) -> bool {
    let Value::Bool(b) = value else {
        panic!("not a bool: {value:?}")
    };
    *b
}

fn expr(value: &Value) -> Arc<Expr> {
    Expr::new(
        &text(get(value, "E")),
        arr(get(value, "a")).iter().map(arg).collect(),
    )
}

fn opt_expr(value: &Value) -> Option<Arc<Expr>> {
    (!matches!(value, Value::Null)).then(|| expr(value))
}

fn arg(value: &Value) -> Arg {
    if matches!(value, Value::Null) {
        Arg::None
    } else if has(value, "s") {
        Arg::Str(text(get(value, "s")))
    } else if has(value, "i") {
        Arg::Int(int(get(value, "i")))
    } else if has(value, "b") {
        Arg::Bool(boolean(get(value, "b")))
    } else if has(value, "E") {
        Arg::Expr(expr(value))
    } else if has(value, "X") {
        Arg::Exprs(arr(get(value, "X")).iter().map(expr).collect())
    } else if has(value, "Os") {
        Arg::Orders(arr(get(value, "Os")).iter().map(order).collect())
    } else {
        Arg::Query(query(value))
    }
}

fn order(value: &Value) -> Arc<Order> {
    Arc::new(Order {
        value: expr(get(value, "O")),
        order: recorded(&text(get(value, "d")), "postgres"),
    })
}

/// The order that 0.2.3 gave a key: None went where the server's own order puts it.
fn recorded(direction: &str, family: &str) -> KeyOrder {
    let descending = direction == "desc";
    KeyOrder {
        descending,
        nulls_first: descending == (family == "postgres"),
        nullable: true,
    }
}

fn orders(case: &Value) -> Vec<KeyOrder> {
    let family = text(get(case, "family"));
    (strs(get(case, "directions")).iter())
        .map(|direction| recorded(direction, &family))
        .collect()
}

fn source(value: &Value) -> Source {
    if has(value, "R") {
        Source::Relation(Arc::new(Relation {
            name: arr(get(value, "R")).iter().map(text).collect(),
            alias: text(get(value, "al")),
        }))
    } else {
        let sides = arr(get(value, "J"));
        Source::Join(Arc::new(Join {
            left: source(&sides[0]),
            right: source(&sides[1]),
            kind: text(get(value, "k")),
            condition: opt_expr(get(value, "c")),
        }))
    }
}

fn bound(value: &Value) -> IntOrExpr {
    if has(value, "i") {
        IntOrExpr::Int(int(get(value, "i")))
    } else {
        IntOrExpr::Expr(expr(value))
    }
}

fn select(value: &Value) -> Arc<Select> {
    let src = get(value, "src");
    let limit = get(value, "l");
    Arc::new(Select {
        columns: arr(get(value, "S"))
            .iter()
            .map(|c| (text(&arr(c)[0]), expr(&arr(c)[1])))
            .collect(),
        source: (!matches!(src, Value::Null)).then(|| source(src)),
        r#where: opt_expr(get(value, "w")),
        groups: arr(get(value, "g")).iter().map(expr).collect(),
        orders: arr(get(value, "o")).iter().map(order).collect(),
        limit: (!matches!(limit, Value::Null)).then(|| bound(limit)),
        offset: bound(get(value, "off")),
        distinct: boolean(get(value, "d")),
    })
}

fn query(value: &Value) -> SelectOrSetQuery {
    if has(value, "U") {
        let sides = arr(get(value, "U"));
        SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
            left: query(&sides[0]),
            right: query(&sides[1]),
            kind: text(get(value, "k")),
            quantifier: text(get(value, "q")),
        }))
    } else {
        SelectOrSetQuery::Select(select(value))
    }
}

fn statement(value: &Value) -> Statement {
    Statement {
        ctes: arr(get(value, "T"))
            .iter()
            .map(|c| {
                Arc::new(CTE {
                    name: text(get(c, "C")),
                    columns: arr(get(c, "cols")).iter().map(text).collect(),
                    query: query(get(c, "q")),
                })
            })
            .collect(),
        query: select(get(value, "q")),
    }
}

fn address(value: &Value) -> CoordinateAddress {
    if has(value, "tu") {
        CoordinateAddress::Tuple(arr(get(value, "tu")).iter().map(address).collect())
    } else if has(value, "i") {
        CoordinateAddress::Int(int(get(value, "i")))
    } else {
        CoordinateAddress::Str(text(get(value, "s")))
    }
}

fn coordinate(value: &Value) -> Coordinate {
    let items = |v: &Value| {
        arr(v)
            .iter()
            .map(|p| (text(&arr(p)[0]), arr(p)[1].clone()))
            .collect()
    };
    Coordinate {
        address: address(get(value, "address")),
        tag: text(get(value, "tag")),
        nullable: boolean(get(value, "nullable")),
        domain: items(get(value, "domain")),
        storage: items(get(value, "storage")),
        active: arr(get(value, "active"))
            .iter()
            .map(|p| (int(&arr(p)[0]), int(&arr(p)[1])))
            .collect(),
    }
}

fn py_value(value: &Value) -> PyValue {
    let v = || get(value, "v");
    match text(get(value, "t")).as_str() {
        "none" => PyValue::None,
        "bool" => PyValue::Bool(boolean(v())),
        "int" => PyValue::Int(PyInt::parse(&PyStr::from(text(v()).as_str())).expect("int")),
        "str" => PyValue::Str(
            PyStr::from_code_points(arr(v()).iter().map(|c| int(c) as u32)).expect("code points"),
        ),
        "dec" => PyValue::Decimal(
            match pyvalue::decimal::DecimalValue::parse(&PyStr::from(text(v()).as_str()))
                .expect("Decimal")
            {
                pyvalue::decimal::DecimalValue::Finite(d) => DecimalValue::Finite(d),
                pyvalue::decimal::DecimalValue::Infinite { negative } => {
                    DecimalValue::Infinite { negative }
                }
                pyvalue::decimal::DecimalValue::NaN {
                    negative,
                    signaling,
                    payload,
                } => DecimalValue::NaN {
                    negative,
                    signaling,
                    payload,
                },
            },
        ),
        // Only the type matters: no coordinate admits a float.
        "float" => PyValue::Float(1.5),
        other => panic!("value kind {other}"),
    }
}

/// `type(a) is type(b) and a == b` for the values a coordinate check returns.
fn same_value(a: &PyValue, b: &PyValue) -> bool {
    match (a, b) {
        (PyValue::None, PyValue::None) => true,
        (PyValue::Bool(a), PyValue::Bool(b)) => a == b,
        (PyValue::Int(a), PyValue::Int(b)) => a == b,
        (PyValue::Str(a), PyValue::Str(b)) => a == b,
        (PyValue::Decimal(DecimalValue::Finite(a)), PyValue::Decimal(DecimalValue::Finite(b))) => {
            a.to_sci_string() == b.to_sci_string()
        }
        _ => false,
    }
}

/// The oracle's exception against ours (`ValueError(code)`, or a subclass by name).
fn same_error(expected: &Value, actual: &ValueError) -> bool {
    let class = text(get(expected, "err"));
    if class == "ValueError" {
        text(get(expected, "msg")) == actual.0
    } else {
        class == actual.0
    }
}

fn check<T>(case: &Value, out: Result<T, ValueError>, ok: impl Fn(&Value, &T) -> bool) -> bool {
    let expected = get(case, "out");
    match out {
        Ok(v) => has(expected, "ok") && ok(get(expected, "ok"), &v),
        Err(e) => has(expected, "err") && same_error(expected, &e),
    }
}

fn exprs(value: &Value) -> Vec<Arc<Expr>> {
    arr(value).iter().map(expr).collect()
}

fn strs(value: &Value) -> Vec<String> {
    arr(value).iter().map(text).collect()
}

fn values(value: &Value) -> Vec<PyValue> {
    arr(value).iter().map(py_value).collect()
}

fn coordinates(value: &Value) -> Vec<Coordinate> {
    arr(value).iter().map(coordinate).collect()
}

#[test]
fn refinement_order_matches_the_oracle() {
    let path = std::env::var_os("PIETTO_REFINEMENT_ORDER").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/refinement_order.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(&path).expect("fixture");
    let (mut total, mut unrepresentable, mut failed) = (0, 0, Vec::new());
    for (line, raw) in data.lines().enumerate() {
        let case = loads(&PyStr::from(raw), &mut Hooks::default()).expect("JSON");
        // A `KeyOrder` holds no misspelled direction or family and says itself where None goes.
        let policy = Value::Str(PyStr::from("REFINEMENT_ORDER_POLICY"));
        let out = get(&case, "out");
        if text(get(&case, "fn")) == "null_first" || has(out, "msg") && *get(out, "msg") == policy {
            unrepresentable += 1;
            continue;
        }
        let equal = match text(get(&case, "fn")).as_str() {
            "before" => check(
                &case,
                before(
                    &exprs(get(&case, "left")),
                    &exprs(get(&case, "right")),
                    &orders(&case),
                ),
                |e, v| *expr(e) == **v,
            ),
            "equality" => check(
                &case,
                equality(&exprs(get(&case, "left")), &exprs(get(&case, "right"))),
                |e, v| *expr(e) == **v,
            ),
            "check_coordinates" => check(
                &case,
                check_coordinates(
                    &values(get(&case, "values")),
                    &coordinates(get(&case, "coordinates")),
                ),
                |e, v: &Vec<PyValue>| {
                    let e = values(e);
                    e.len() == v.len() && e.iter().zip(v).all(|(a, b)| same_value(a, b))
                },
            ),
            "compare" => check(
                &case,
                compare(
                    &values(get(&case, "left")),
                    &values(get(&case, "right")),
                    &coordinates(get(&case, "coordinates")),
                    &orders(&case),
                ),
                |e, v| int(e) == i64::from(*v),
            ),
            "syntax_work" => {
                let root = statement(get(&case, "root"));
                check(
                    &case,
                    syntax_work(Syntax::Statement(&root), int(get(&case, "limit"))),
                    |e, v| int(e) == *v,
                )
            }
            other => panic!("function {other}"),
        };
        total += 1;
        if !equal {
            failed.push(line + 1);
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {total} cases differ; first lines: {:?}",
        failed.len(),
        &failed[..failed.len().min(20)]
    );
    eprintln!(
        "refinement_order: {total}/{total} oracle cases equal, {unrepresentable} unrepresentable"
    );
}
