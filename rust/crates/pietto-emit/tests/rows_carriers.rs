//! Differential test of the rows module's Realization carrier laws against the oracle dump
//! (`tools/emit/dump_rows_carriers.py`): earlier operations keep the same value (dict
//! insertion order included), the same `ValueError`, or panics where the oracle raises another
//! error. New Boolean comparisons use an independent profile below.
//! `ROWS_CARRIERS_VECTORS` names a full dump to run instead of the fixture sample.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_rows::{self as rows, Cell, Dict, Realization};
use pietto_emit::py::BoolOrStr;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().unwrap().to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn flag(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        other => panic!("not a bool: {other:?}"),
    }
}

fn int(value: &Value) -> i128 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn big(value: i128) -> Value {
    let digits = value.unsigned_abs().to_string();
    Value::Int(PyInt::from_decimal(value < 0, &digits).unwrap())
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .unwrap()
        .1
}

fn dict(value: &Value) -> Dict {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    pairs
        .iter()
        .map(|(k, v)| match k {
            Key::Str(k) => (k.as_str().unwrap().to_owned(), v.clone()),
            other => panic!("key {other:?}"),
        })
        .collect()
}

fn opt_dict(value: &Value) -> Option<Dict> {
    (!matches!(value, Value::Null)).then(|| dict(value))
}

fn nullable(value: &Value) -> BoolOrStr {
    match value {
        Value::Bool(b) => BoolOrStr::Bool(*b),
        other => BoolOrStr::Str(text(other)),
    }
}

fn decode(value: &Value) -> Arc<Realization> {
    let proven = match field(value, "proven") {
        Value::Null => None,
        pair => Some((int(&items(pair)[0]) as i64, int(&items(pair)[1]) as i64)),
    };
    let mut r = Realization::new(
        &text(field(value, "tag")),
        dict(field(value, "storage")),
        nullable(field(value, "nullable")),
        dict(field(value, "domain")),
        proven,
    );
    r.binding = flag(field(value, "binding"));
    r.obligation = match field(value, "obligation") {
        Value::Null => None,
        other => Some(text(other)),
    };
    Arc::new(r)
}

fn encode_dict(d: &Dict) -> Value {
    Value::Object(
        d.iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k.as_str())), v.clone()))
            .collect(),
    )
}

fn encode(r: Option<&Realization>) -> Value {
    let Some(r) = r else { return Value::Null };
    let key = |k: &str| Key::Str(PyStr::from(k));
    Value::Object(vec![
        (key("tag"), s(&r.tag)),
        (key("storage"), encode_dict(&r.storage)),
        (
            key("nullable"),
            match &r.nullable {
                BoolOrStr::Bool(b) => Value::Bool(*b),
                BoolOrStr::Str(t) => s(t),
            },
        ),
        (key("domain"), encode_dict(&r.domain)),
        (
            key("proven"),
            r.proven_int_range.map_or(Value::Null, |(a, b)| {
                Value::Array(vec![big(a.into()), big(b.into())])
            }),
        ),
        (key("binding"), Value::Bool(r.binding)),
        (
            key("obligation"),
            r.obligation.as_deref().map_or(Value::Null, s),
        ),
    ])
}

fn opt(value: Option<&Value>) -> Value {
    value.cloned().unwrap_or(Value::Null)
}

fn py_value(value: &Value) -> PyValue {
    match value {
        Value::Null => PyValue::None,
        Value::Bool(b) => PyValue::Bool(*b),
        Value::Int(n) => PyValue::Int(n.clone()),
        Value::Float(f) => PyValue::Float(*f),
        Value::Str(t) => PyValue::Str(t.clone()),
        other => panic!("value {other:?}"),
    }
}

/// A cell as the dump writes it: nested lists of strs and ints, None for no cell.
fn cell(value: &Value) -> Option<Cell> {
    fn tree(value: &Value) -> Cell {
        match value {
            Value::Str(_) => Cell::Str(text(value)),
            Value::Int(_) => Cell::Int(int(value) as i64),
            Value::Array(items) => Cell::Tuple(items.iter().map(tree).collect()),
            other => panic!("cell {other:?}"),
        }
    }
    (!matches!(value, Value::Null)).then(|| tree(value))
}

fn cell_set(value: &Value) -> HashSet<Cell> {
    items(value).iter().map(|v| cell(v).unwrap()).collect()
}

/// `[realization, None]` or `[None, [code, detail]]`.
fn law(result: rows::Resolved) -> Value {
    match result {
        Ok(r) => Value::Array(vec![encode(Some(&r)), Value::Null]),
        Err((code, detail)) => {
            Value::Array(vec![Value::Null, Value::Array(vec![s(code), s(detail)])])
        }
    }
}

fn opt_text(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| text(value))
}

pub(crate) fn mysql_decimal_input(value: &Realization) -> Option<(i128, i128)> {
    let p = value.storage.get("precision")?;
    let scale = value.storage.get("scale")?;
    (value.tag == "Decimal"
        && value.storage.get("kind") == Some(&s("my_decimal"))
        && value.domain.get("kind") == Some(&s("decimal"))
        && value.domain.get("precision") == Some(p)
        && value.domain.get("scale") == Some(scale)
        && (1..=65).contains(&int(p))
        && (0..=int(p).min(30)).contains(&int(scale)))
    .then(|| (int(p), int(scale)))
}

pub(crate) fn comparison_bool(
    family: &str,
    tag: &str,
    operator: Option<&str>,
    nullable: BoolOrStr,
    operands: &[&Realization],
) -> Option<Realization> {
    let kind = |name: &str| Dict::from([("kind".to_owned(), s(name))]);
    if tag != "Bool"
        || !matches!(
            (operands.len(), operator),
            (2, Some("==" | "!=" | "<" | "<=" | ">" | ">=")) | (3, Some("between"))
        )
        || !operands.iter().all(|r| {
            r.tag == "Bool"
                && r.domain == kind("bool01")
                && match family {
                    "postgres" => r.storage == kind("pg_bool"),
                    "mysql" => {
                        r.storage == kind("my_bool01") || r.storage == kind("my_signed_bool")
                    }
                    _ => false,
                }
        })
    {
        return None;
    }
    let result = if family == "postgres" {
        "pg_bool"
    } else {
        "my_signed_bool"
    };
    Some(Realization::new(
        "Bool",
        kind(result),
        nullable,
        kind("bool01"),
        None,
    ))
}

/// A window distribution in PostgreSQL as the finite Float it is. The oracles refused to
/// compute with one.
pub(crate) fn finite(value: &Realization) -> Option<Arc<Realization>> {
    (value.tag == "Float"
        && value.storage == rows::dict(&[("kind", "pg_float8")])
        && value.domain == rows::dict(rows::DISTRIBUTION_FLOAT))
    .then(|| {
        Arc::new(Realization::new(
            "Float",
            value.storage.clone(),
            value.nullable.clone(),
            rows::dict(rows::FINITE_FLOAT),
            None,
        ))
    })
}

/// The sign of one, a finite Float too.
pub(crate) fn distribution_sign(value: &Realization, nullable: BoolOrStr) -> Option<Realization> {
    finite(value).map(|value| Realization {
        nullable,
        ..Arc::unwrap_or_clone(value)
    })
}

#[test]
fn rows_carrier_laws_match_the_oracle() {
    let data = match std::env::var("ROWS_CARRIERS_VECTORS") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("fixtures/rows_carriers.vectors").to_owned(),
    };
    let read = |raw: &str| {
        pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
            .unwrap()
    };
    let mut lines = data.lines();
    let catalog_line = read(lines.next().unwrap());
    let catalog: Vec<Arc<Realization>> = items(field(&catalog_line, "catalog"))
        .iter()
        .map(decode)
        .collect();
    let real = |v: &Value| catalog[usize::try_from(int(v)).unwrap()].clone();
    let group = |v: &Value| items(v).iter().map(real).collect::<Vec<_>>();
    // The two operands come apart: a finite Float must stand for a window distribution.
    let binary = |a: &[Value], left: &Arc<Realization>, right: &Arc<Realization>| {
        let origins = match &a[7] {
            Value::Null => None,
            list => Some(items(list).iter().map(opt_text).collect::<Vec<_>>()),
        };
        let floats = match &a[8] {
            Value::Null => None,
            pair => {
                let f = |v: &Value| match v {
                    Value::Float(f) => *f,
                    other => panic!("float {other:?}"),
                };
                Some((f(&items(pair)[0]), f(&items(pair)[1])))
            }
        };
        law(rows::resolved_binary_realization(
            &text(&a[0]),
            &text(&a[1]),
            &text(&a[2]),
            &nullable(&a[3]),
            left,
            right,
            flag(&a[6]),
            origins.as_deref(),
            floats.as_ref(),
            flag(&a[9]),
            flag(&a[10]),
            flag(&a[12]),
        ))
    };
    let (mut cases, mut failures) = (0, Vec::new());
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    for raw in lines {
        let line = read(raw);
        let (name, a, want) = (
            text(&items(&line)[0]),
            items(&items(&line)[1]),
            &items(&line)[2],
        );
        // The dump also called the retired query-shape helpers directly.
        // Keep all scalar realization calls, including the old negative cases.
        if matches!(name.as_str(), "MYSQL_SCALAR_CELLS" | "_mysql_cell_admits") {
            continue;
        }
        // The recorded oracle predates comparisons of two Boolean carriers.
        // A MySQL computed Bool has a signed result, even for a tinyint input.
        let updated;
        let want = if name == "resolved_between_realization"
            && let [value, lower, upper] = group(&a[3]).as_slice()
            && let Some(result) = comparison_bool(
                &text(&a[0]),
                &text(&a[1]),
                Some("between"),
                nullable(&a[2]),
                &[value, lower, upper],
            ) {
            updated = law(Ok(Arc::new(result)));
            &updated
        } else if name == "resolved_comparison_realization"
            && let Some(result) = comparison_bool(
                &text(&a[0]),
                &text(&a[1]),
                opt_text(&a[5]).as_deref(),
                nullable(&a[2]),
                &[&real(&a[3]), &real(&a[4])],
            )
        {
            updated = law(Ok(Arc::new(result)));
            &updated
        } else if name == "resolved_membership_realization"
            && text(&a[0]) != "duckdb"
            && text(&a[1]) == "Bool"
            && let values = group(&a[3])
            && let Some(first) = values.iter().find(|v| !rows::_typed_null(v))
            && (values.iter()).all(|v| {
                v.tag == "Date"
                    && (rows::_typed_null(v)
                        || v.storage == first.storage && v.domain == first.domain)
            })
        {
            // The recorded oracle had no Date among the types of a list.
            let is_false = nullable(&a[2]) == BoolOrStr::Bool(false);
            updated = law(if values.len() == 1 && !is_false {
                Err(("PIE-B1002", "internal_empty_membership_not_non_null_bool"))
            } else {
                Ok(rows::_bool(&text(&a[0]), &nullable(&a[2])))
            });
            &updated
        } else if name == "_unary_int"
            && a[0] == s("mysql")
            && !real(&a[1]).binding
            && int(&a[2]) < i128::from(i64::MIN)
        {
            // Even negating the largest positive BIGINT cannot produce
            // a lower endpoint below i64::MIN. The old cell flag hid this.
            &Value::Null
        } else if name == "parameter_realization"
            && a[0] == s("mysql")
            && a[1] == s("UUID")
            && !flag(&a[3])
        {
            // An unbound parameter has the declaration's UUID carrier.
            // Bound non-UUID values still exercise the recorded refusals.
            updated = encode(Some(&Realization::new(
                "UUID",
                rows::dict(&[("kind", "my_uuid_bytes")]),
                nullable(&a[2]),
                rows::dict(&[("kind", "uuid"), ("encoding", "standard_bytes")]),
                None,
            )));
            &updated
        } else if name == "_text_result"
            && a[0] == s("mysql")
            && matches!(&a[3], Value::Int(_))
            && int(&a[3]) > 16383
            && let Some(longest) = rows::_text_result(
                "mysql",
                &real(&a[1]),
                &nullable(&a[2]),
                Some(&Value::Int(PyInt::from(16383))),
            )
        {
            // The oracle refused a text of more characters than a VARCHAR holds; it is a TEXT.
            let mut domain = longest.domain.clone();
            domain.insert("max_characters".to_owned(), a[3].clone());
            let storage = rows::dict(&[("kind", "my_utf8mb4_text")]);
            updated = encode(Some(&Realization::new(
                "Text",
                storage,
                nullable(&a[2]),
                domain,
                None,
            )));
            &updated
        } else if name == "resolved_cast_realization"
            && a[..2] == [s("mysql"), s("Text")]
            && real(&a[3]).tag == "Int"
            && rows::resolved_cast_realization("mysql", "Float", &nullable(&a[2]), &real(&a[3]))
                .is_ok()
        {
            // MySQL's text of an Int, of which the oracle cast only a Float.
            let mut storage = rows::dict(&[("kind", "my_varchar")]);
            storage.insert("length".to_owned(), big(20));
            let mut domain = rows::dict(&[("kind", "text")]);
            domain.insert("max_characters".to_owned(), big(20));
            domain.extend(rows::dict(&[
                ("encoding", "utf8mb4"),
                ("collation", "utf8mb4_0900_bin"),
                ("padding", "NO PAD"),
            ]));
            updated = law(Ok(Arc::new(Realization::new(
                "Text",
                storage,
                nullable(&a[2]),
                domain,
                None,
            ))));
            &updated
        } else if name == "resolved_conditional_realization"
            && a[..2] == [s("mysql"), s("Date")]
            && let Ok(result) = rows::resolved_conditional_realization(
                "postgres",
                "Date",
                &nullable(&a[2]),
                &group(&a[3]),
            )
        {
            // MySQL chooses between two Dates by PostgreSQL's rule, which the oracle has.
            updated = law(Ok(result));
            &updated
        } else if name == "float_sign"
            && a[0] == s("postgres")
            && let Some(result) = distribution_sign(&real(&a[1]), nullable(&a[2]))
        {
            updated = encode(Some(&result));
            &updated
        } else if name == "resolved_binary_realization"
            && a[0] == s("postgres")
            && [4, 5].iter().any(|i| finite(&real(&a[*i])).is_some())
        {
            // PostgreSQL computes with a window distribution as with any finite Float.
            let plain = |value: Arc<Realization>| finite(&value).unwrap_or(value);
            updated = binary(a, &plain(real(&a[4])), &plain(real(&a[5])));
            &updated
        } else if name == "decimal_operand_parameters"
            && a[0] == s("mysql")
            && want != &Value::Null
            && let Some(origin @ ("int" | "int_parameter" | "int_literal")) =
                opt_text(&a[2]).as_deref()
        {
            // Only signed fields retain a physical width. CAST(... AS SIGNED)
            // contributes twenty decimal digits, even for a literal.
            let input = real(&a[1]);
            let storage = text(&input.storage["kind"]);
            match (origin, storage.as_str()) {
                ("int", "my_smallint" | "my_int" | "my_bigint") => want,
                ("int_literal" | "int_parameter", "my_signed_int") => {
                    updated = Value::Array(vec![big(20), big(0)]);
                    &updated
                }
                _ => &Value::Null,
            }
        } else if name == "resolved_scalar_call_realization"
            && a[0..4] == [s("mysql"), s("CALLABLE"), s("now"), s("Timestamp")]
            && a[4] == Value::Bool(false)
            && items(&a[5]).is_empty()
        {
            updated = law(Ok(Arc::new(Realization::new(
                "Timestamp",
                Dict::from([
                    ("kind".to_owned(), s("my_datetime")),
                    ("fractional_seconds".to_owned(), big(6)),
                ]),
                BoolOrStr::Bool(false),
                Dict::from([("kind".to_owned(), s("timestamp"))]),
                None,
            ))));
            &updated
        } else if name == "resolved_scalar_call_realization"
            && a[0..4] == [s("mysql"), s("CALLABLE"), s("add_months"), s("Date")]
            && let [date, delta] = items(&a[5])
            && real(date).storage.get("kind") == Some(&s("my_date"))
            && real(date).domain.get("kind") == Some(&s("date"))
            && real(delta).storage.get("kind") == Some(&s("my_int"))
        {
            updated = law(Ok(Arc::new(Realization::new(
                "Date",
                real(date).storage.clone(),
                nullable(&a[4]),
                real(date).domain.clone(),
                None,
            ))));
            &updated
        } else if name == "resolved_scalar_call_realization"
            && a[0..3] == [s("mysql"), s("CALLABLE"), s("round")]
            && a[3] == s("Decimal")
            && let [index] = items(&a[5])
            && let Some((p, scale)) = mysql_decimal_input(&real(index))
        {
            let width = p - scale + i128::from(scale > 0);
            let decimal = |kind| {
                Dict::from([
                    ("kind".to_owned(), s(kind)),
                    ("precision".to_owned(), big(width)),
                    ("scale".to_owned(), big(0)),
                ])
            };
            updated = law(Ok(Arc::new(Realization::new(
                "Decimal",
                decimal("my_decimal"),
                nullable(&a[4]),
                decimal("decimal"),
                None,
            ))));
            &updated
        } else {
            want
        };
        let got = catch_unwind(AssertUnwindSafe(|| match name.as_str() {
            "scalar_read_realization" => encode(Some(&rows::scalar_read_realization(&real(&a[0])))),
            "_typed_null" => Value::Bool(rows::_typed_null(&real(&a[0]))),
            "typed_null_decimal" => Value::Bool(rows::typed_null_decimal(&real(&a[0]))),
            "_text_domain" => Value::Array(rows::_text_domain(&real(&a[0])).map(opt).to_vec()),
            "_decimal_domain" => {
                Value::Array(rows::_decimal_domain(&real(&a[0])).map(opt).to_vec())
            }
            "decimal_operand_parameters" => {
                let origin = match &a[2] {
                    Value::Null => None,
                    other => Some(text(other)),
                };
                rows::decimal_operand_parameters(&text(&a[0]), &real(&a[1]), origin.as_deref())
                    .map_or(Value::Null, |(p, q)| {
                        Value::Array(vec![big(p.into()), big(q.into())])
                    })
            }
            "_membership_carrier_matches" => Value::Bool(rows::_membership_carrier_matches(
                &real(&a[0]),
                &real(&a[1]),
            )),
            "_text_result" => encode(
                rows::_text_result(&text(&a[0]), &real(&a[1]), &nullable(&a[2]), Some(&a[3]))
                    .as_deref(),
            ),
            "_binding_text_result" => {
                let family = text(&a[0]);
                let profile = rows::TEXT_PROFILE
                    .iter()
                    .find(|(f, _)| *f == family)
                    .map(|(_, p)| *p);
                encode(
                    rows::_binding_text_result(&family, &real(&a[1]), &nullable(&a[2]), profile)
                        .as_deref(),
                )
            }
            "_text_carrier_result" => encode(
                rows::_text_carrier_result(
                    &text(&a[0]),
                    &group(&a[1]),
                    &nullable(&a[2]),
                    Some(&a[3]),
                )
                .as_deref(),
            ),
            "_concrete_values" => encode(rows::_concrete_values(&group(&a[0])).as_deref()),
            "_int_carrier_result" => encode(
                rows::_int_carrier_result(
                    &text(&a[0]),
                    &group(&a[1]),
                    &nullable(&a[2]),
                    flag(&a[3]),
                )
                .as_deref(),
            ),
            "_bool_carrier_result" => encode(
                rows::_bool_carrier_result(
                    &text(&a[0]),
                    &group(&a[1]),
                    &nullable(&a[2]),
                    flag(&a[3]),
                )
                .as_deref(),
            ),
            "mysql_checked_operands" => Value::Bool(rows::mysql_checked_operands(&group(&a[0]))),
            "mysql_float_operands" => Value::Bool(rows::mysql_float_operands(&group(&a[0]))),
            "mysql_remainder_operands" => {
                Value::Bool(rows::mysql_remainder_operands(&text(&a[0]), &group(&a[1])))
            }
            "_arithmetic_storage" => {
                rows::_arithmetic_storage(&text(&a[0]), &real(&a[1]), &real(&a[2]))
                    .map_or(Value::Null, |d| encode_dict(&d))
            }
            "deferred_int" => {
                encode(rows::deferred_int(opt_dict(&a[0]).as_ref(), &nullable(&a[1])).as_deref())
            }
            "_target_checked_int" => encode(
                rows::_target_checked_int(
                    &text(&a[0]),
                    opt_dict(&a[1]).as_ref(),
                    int(&a[2]),
                    int(&a[3]),
                    &nullable(&a[4]),
                    &group(&a[5]),
                )
                .as_deref(),
            ),
            "_widened_int" => encode(
                rows::_widened_int(
                    &text(&a[0]),
                    opt_dict(&a[1]).as_ref(),
                    int(&a[2]),
                    int(&a[3]),
                    &nullable(&a[4]),
                )
                .as_deref(),
            ),
            "_unary_int" => encode(
                rows::_unary_int(
                    &text(&a[0]),
                    &real(&a[1]),
                    int(&a[2]),
                    int(&a[3]),
                    &nullable(&a[4]),
                    flag(&a[5]),
                )
                .as_deref(),
            ),
            "float_sign" => encode(
                rows::float_sign(&text(&a[0]), &real(&a[1]), &nullable(&a[2]), flag(&a[3]))
                    .as_deref(),
            ),
            "_interval" => {
                let pair = |v: &Value| (int(&items(v)[0]) as i64, int(&items(v)[1]) as i64);
                let (low, high) = rows::_interval(&text(&a[0]), &pair(&a[1]), &pair(&a[2]));
                Value::Array(vec![big(low), big(high)])
            }
            "parameter_realization" => {
                let decimal = match &a[5] {
                    Value::Null => None,
                    pair => Some((int(&items(pair)[0]) as i64, int(&items(pair)[1]) as i64)),
                };
                match rows::parameter_realization(
                    &text(&a[0]),
                    &text(&a[1]),
                    flag(&a[2]),
                    flag(&a[3]),
                    &py_value(&a[4]),
                    decimal,
                ) {
                    Ok(r) => encode(Some(&r)),
                    Err(_) => {
                        Value::Object(vec![(Key::Str(PyStr::from("raise")), s("ValueError"))])
                    }
                }
            }
            "mysql_float_cell_carrier" => match rows::mysql_float_cell_carrier(&text(&a[0])) {
                None => Value::Null,
                Some(pietto_emit::py::StrOrInt::Str(t)) => s(&t),
                Some(pietto_emit::py::StrOrInt::Int(n)) => big(n.into()),
            },
            "mysql_float_key_carrier" => {
                rows::mysql_float_key_carrier(&text(&a[0]), &text(&a[1])).map_or(Value::Null, s)
            }
            "MYSQL_FLOAT_ROW_CELLS" | "NULLSAFE_JOIN_CELLS" => {
                let set: &HashSet<Cell> = match name.as_str() {
                    "MYSQL_FLOAT_ROW_CELLS" => &rows::MYSQL_FLOAT_ROW_CELLS,
                    _ => &rows::NULLSAFE_JOIN_CELLS,
                };
                if *set == cell_set(want) {
                    want.clone()
                } else {
                    Value::Null
                }
            }
            "NULLSAFE_JOIN_CARRIERS" => {
                let key = |k: &str| Key::Str(PyStr::from(k));
                Value::Object(
                    rows::NULLSAFE_JOIN_CARRIERS
                        .iter()
                        .map(|(family, carriers)| {
                            let inner = carriers
                                .iter()
                                .map(|(carrier, (storage, domain))| {
                                    let pair = Value::Array(vec![
                                        encode_dict(storage),
                                        encode_dict(domain),
                                    ]);
                                    (key(carrier), pair)
                                })
                                .collect();
                            (key(family), Value::Object(inner))
                        })
                        .collect(),
                )
            }
            "null_cast_close" => s(&rows::null_cast_close(&text(&a[0]))),
            "resolved_binary_realization" => binary(a, &real(&a[4]), &real(&a[5])),
            "_null_int_arithmetic" => law(rows::_null_int_arithmetic(
                &text(&a[0]),
                &real(&a[1]),
                &nullable(&a[2]),
            )),
            "resolved_comparison_realization" => law(rows::resolved_comparison_realization(
                &text(&a[0]),
                &text(&a[1]),
                &nullable(&a[2]),
                &real(&a[3]),
                &real(&a[4]),
                opt_text(&a[5]).as_deref(),
                flag(&a[6]),
                cell(&a[7]).as_ref(),
            )),
            "resolved_like_realization" => law(rows::resolved_like_realization(
                &text(&a[0]),
                &text(&a[1]),
                &nullable(&a[2]),
                &real(&a[3]),
                &real(&a[4]),
            )),
            "resolved_between_realization" => law(rows::resolved_between_realization(
                &text(&a[0]),
                &text(&a[1]),
                &nullable(&a[2]),
                &group(&a[3]),
            )),
            "resolved_conditional_realization" => law(rows::resolved_conditional_realization(
                &text(&a[0]),
                &text(&a[1]),
                &nullable(&a[2]),
                &group(&a[3]),
            )),
            "resolved_membership_realization" => law(rows::resolved_membership_realization(
                &text(&a[0]),
                &text(&a[1]),
                &nullable(&a[2]),
                &group(&a[3]),
                flag(&a[4]),
            )),
            "resolved_cast_realization" => law(rows::resolved_cast_realization(
                &text(&a[0]),
                &text(&a[1]),
                &nullable(&a[2]),
                &real(&a[3]),
            )),
            "resolved_scalar_call_realization" => {
                use pietto_ir::ir::model::{SymbolId, SymbolNamespace};
                let symbol = SymbolId {
                    namespace: match text(&a[1]).as_str() {
                        "CALLABLE" => SymbolNamespace::Callable,
                        "TYPE" => SymbolNamespace::Type,
                        other => panic!("namespace {other}"),
                    },
                    name: text(&a[2]),
                };
                let statics: Option<Vec<rows::StaticValue>> = match &a[6] {
                    Value::Null => None,
                    list => Some(
                        items(list)
                            .iter()
                            .map(|v| match v {
                                Value::Null => None,
                                pair => Some((text(&items(pair)[0]), py_value(&items(pair)[1]))),
                            })
                            .collect(),
                    ),
                };
                law(rows::resolved_scalar_call_realization(
                    &text(&a[0]),
                    &symbol,
                    &text(&a[3]),
                    &nullable(&a[4]),
                    &group(&a[5]),
                    statics.as_deref(),
                    flag(&a[7]),
                    cell(&a[8]).as_ref(),
                    matches!(cell(&a[9]), Some(Cell::Tuple(ref t)) if t.first()==Some(&Cell::Str("lpad".to_owned()))),
                    flag(&a[10]),
                ))
            }
            "results.distinct_problem" => {
                pietto_emit::_project::project_sql_emission_results::distinct_problem(
                    &text(&a[0]),
                    &real(&a[1]),
                )
                .map_or(Value::Null, s)
            }
            "results.order_admitted" => Value::Bool(
                pietto_emit::_project::project_sql_emission_results::order_admitted(
                    &text(&a[0]),
                    &real(&a[1]),
                ),
            ),
            "nullsafe_join_fields" => Value::Array(rows::nullsafe_join_fields(
                &text(&a[0]),
                &text(&a[1]),
                &text(&a[2]),
            )),
            "mysql_float_cell_items" => Value::Array(
                rows::mysql_float_cell_items(&cell(&a[0]).unwrap())
                    .iter()
                    .map(|item| s(item))
                    .collect(),
            ),
            other => panic!("unknown call {other}"),
        }));
        let same = match got {
            Ok(value) => &value == want,
            Err(_) => {
                matches!(want, Value::Object(p) if p.first().is_some_and(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some("raise"))))
            }
        };
        cases += 1;
        if !same && failures.len() < 20 {
            failures.push(raw.chars().take(400).collect::<String>());
        } else if !same {
            failures.push(String::new());
        }
    }
    drop(quiet);
    eprintln!(
        "rows carriers: {}/{} calls equal",
        cases - failures.len(),
        cases
    );
    assert!(
        failures.is_empty(),
        "{} differ, first: {:#?}",
        failures.len(),
        &failures[..failures.len().min(20)]
    );
}

#[test]
fn rendered_operand_order_puts_a_conditional_test_first() {
    assert_eq!(
        rows::rendered_operand_order("conditional", 3),
        vec![1, 0, 2]
    );
    assert_eq!(rows::rendered_operand_order("conditional", 2), vec![0, 1]);
    assert_eq!(rows::rendered_operand_order("comparison", 3), vec![0, 1, 2]);
}
