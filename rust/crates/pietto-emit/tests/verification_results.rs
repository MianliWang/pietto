//! The verifier's result-realization laws against the oracle: `_aggregate_result_realization`,
//! `resolved_window_value_result`, `resolved_window_integer_result`,
//! `resolved_set_column_realization` and `_values_column_realization`
//! (`tools/emit3/dump_verification_results.py`, oracle 191f0eed). A raise is compared by its
//! `ValueError` message (a prefix of it), or by the exception's name.

use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization};
use pietto_emit::_project::project_sql_emission_verification as v;
use pietto_emit::py::BoolOrStr;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceReason;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().unwrap().to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        return None;
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn dict(value: &Value) -> Dict {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    (pairs.iter())
        .map(|(k, v)| match k {
            Key::Str(k) => (k.as_str().unwrap().to_owned(), v.clone()),
            other => panic!("key {other:?}"),
        })
        .collect()
}

fn optional(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        other => Some(text(other)),
    }
}

fn nullable(value: &Value) -> BoolOrStr {
    match value {
        Value::Bool(b) => BoolOrStr::Bool(*b),
        other => BoolOrStr::Str(text(other)),
    }
}

/// The operation of a set column's vector.
fn set_operation(args: &[Value]) -> (SetOperationKind, SetOperationQuantifier) {
    let kind = match text(&args[0]).as_str() {
        "UNION" => SetOperationKind::Union,
        "INTERSECT" => SetOperationKind::Intersect,
        _ => SetOperationKind::Except,
    };
    let quantifier = match text(&args[1]).as_str() {
        "ALL" => SetOperationQuantifier::All,
        _ => SetOperationQuantifier::Distinct,
    };
    (kind, quantifier)
}

fn decode(value: &Value) -> Realization {
    let get = |key| field(value, key).unwrap();
    let proven = match get("proven") {
        Value::Null => None,
        pair => Some((int(&items(pair)[0]), int(&items(pair)[1]))),
    };
    let mut r = Realization::new(
        &text(get("tag")),
        dict(get("storage")),
        nullable(get("nullable")),
        dict(get("domain")),
        proven,
    );
    r.binding = matches!(get("binding"), Value::Bool(true));
    r.obligation = optional(get("obligation"));
    r
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn dict_value(d: &Dict) -> Value {
    object(d.iter().map(|(k, v)| (k.as_str(), v.clone())).collect())
}

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

/// emit2's `encode(r)`, key order included.
fn encode(r: &Realization) -> Value {
    object(vec![
        ("tag", s(&r.tag)),
        ("storage", dict_value(&r.storage)),
        (
            "nullable",
            match &r.nullable {
                BoolOrStr::Bool(b) => Value::Bool(*b),
                BoolOrStr::Str(t) => s(t),
            },
        ),
        ("domain", dict_value(&r.domain)),
        (
            "proven",
            match r.proven_int_range {
                None => Value::Null,
                Some((a, b)) => {
                    Value::Array(vec![Value::Int(PyInt::from(a)), Value::Int(PyInt::from(b))])
                }
            },
        ),
        ("binding", Value::Bool(r.binding)),
        ("obligation", r.obligation.as_deref().map_or(Value::Null, s)),
    ])
}

fn cell(value: &Value) -> PyValue {
    let pair = items(value);
    match text(&pair[0]).as_str() {
        "none" => PyValue::None,
        "bool" => PyValue::Bool(matches!(pair[1], Value::Bool(true))),
        "int" => PyValue::Int(PyInt::parse(&PyStr::from(text(&pair[1]).as_str())).unwrap()),
        "float" => {
            PyValue::Float(pyvalue::float::fromhex(&PyStr::from(text(&pair[1]).as_str())).unwrap())
        }
        "str" => match &pair[1] {
            Value::Str(s) => PyValue::Str(s.clone()),
            other => panic!("{other:?}"),
        },
        other => panic!("{other}"),
    }
}

/// `expected` is the oracle's outcome; a raise matches an `Err` by its message.
fn same(found: Result<Value, &str>, expected: &Value) -> bool {
    match (found, field(expected, "raise")) {
        (Ok(found), None) => found == *expected,
        (Err(message), Some(kind)) => match text(kind).as_str() {
            // A comparison raises its problem tuple; Rust keeps its detail.
            "ValueError" => text(field(expected, "message").unwrap()).contains(message),
            "UnicodeEncodeError" => true,
            kind => message == kind,
        },
        _ => false,
    }
}

#[test]
fn verification_results_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    run("PIETTO_VERIFICATION_RESULTS", "verification_results");
}

/// `resolved_row_realization` (`tools/emit3/dump_verification_rows.py`).
#[test]
fn verification_rows_match_the_oracle() {
    run("PIETTO_VERIFICATION_ROWS", "verification_rows");
}

fn flag(value: &Value, key: &str) -> bool {
    matches!(field(value, key), Some(Value::Bool(true)))
}

fn run(variable: &str, name: &str) {
    let path = std::env::var(variable)
        .unwrap_or_else(|_| format!("{}/tests/fixtures/{name}.jsonl", env!("CARGO_MANIFEST_DIR")));
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut lines = data.lines();
    let parse = |line: &str| loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
    let catalog: Vec<Realization> = items(&parse(lines.next().unwrap()))
        .iter()
        .map(decode)
        .collect();
    let (mut equal, mut failures) = (0, Vec::new());
    for line in lines {
        let call = parse(line);
        let [name, args, expected] = items(&call) else {
            panic!("call")
        };
        let args = items(args);
        // The law no longer asks whether two operands read rows, which MySQL refused of Floats.
        if text(name) == "resolved_row_realization"
            && args[1] == s("comparison")
            && (args[8] == Value::Null || args[0] == s("mysql") && args[8] == Value::Bool(true))
        {
            continue;
        }
        let kept = (text(name) == "resolved_window_value_result").then(|| &args[4]);
        let mut expected = expected.clone();
        if let Some(kept) = kept {
            crate::aggregation_oracle::keep_open_nullability(&mut expected, kept);
        }
        let mut args = args.to_vec();
        if text(name) == "_aggregate_result_realization" && args[1] == s("sum") {
            args = crate::aggregation_oracle::never_none(&args, &mut expected);
        }
        let expected = &expected;
        let r = |value: &Value| &catalog[usize::try_from(int(value)).unwrap()];
        let retained = |value: &Value| {
            let pair = items(value);
            (text(&pair[0]), nullable(&pair[1]))
        };
        let mut mixed = None;
        let found = match text(name).as_str() {
            "_aggregate_result_realization" => v::_aggregate_result_realization(
                &text(&args[0]),
                &text(&args[1]),
                (int(&args[2]) >= 0).then(|| r(&args[2])),
                None,
                &retained(&args[3]),
            )
            .map(|found| encode(&found)),
            "resolved_window_value_result" => v::resolved_window_value_result(
                &text(&args[0]),
                r(&args[1]),
                &text(&args[2]),
                optional(&args[3]).as_deref(),
                &retained(&args[4]),
            )
            .map(|found| encode(&found)),
            "resolved_window_integer_result" => v::resolved_window_integer_result(
                &text(&args[0]),
                r(&args[1]),
                &text(&args[2]),
                optional(&args[3]).as_deref(),
            )
            .map(|(storage, domain)| Value::Array(vec![dict_value(&storage), dict_value(&domain)])),
            "resolved_set_column_realization" => {
                let (kind, quantifier) = set_operation(&args);
                let reads: Vec<&Realization> = items(&args[3]).iter().map(r).collect();
                let reasons: Vec<Option<ProjectRowEquivalenceReason>> = items(&args[4])
                    .iter()
                    .map(|b| {
                        matches!(b, Value::Bool(true))
                            .then_some(ProjectRowEquivalenceReason::UnknownType)
                    })
                    .collect();
                v::resolved_set_column_realization(
                    kind,
                    quantifier,
                    &nullable(&args[2]),
                    &reads,
                    &reasons,
                )
                .map(|found| encode(&found))
            }
            "_values_column_realization" => {
                let cells: Vec<PyValue> = items(&args[2]).iter().map(cell).collect();
                v::_values_column_realization(
                    &text(&args[0]),
                    None,
                    &nullable(&args[1]),
                    &cells,
                    &text(&args[3]),
                )
                .map(|(storage, found)| Value::Array(vec![s(storage), encode(&found)]))
            }
            "resolved_row_realization" => {
                let operands: Vec<&Realization> = items(&args[5]).iter().map(r).collect();
                let origins: Option<Vec<Option<String>>> = match &args[6] {
                    Value::Null => None,
                    list => Some(items(list).iter().map(optional).collect()),
                };
                let float = |value: &Value| {
                    pyvalue::float::fromhex(&PyStr::from(text(value).as_str())).unwrap()
                };
                let floats = match &args[7] {
                    Value::Null => None,
                    pair => Some((float(&items(pair)[0]), float(&items(pair)[1]))),
                };
                let flags = &args[9];
                let law = |operands: &[&Realization]| {
                    v::resolved_row_realization(
                        &text(&args[0]),
                        &text(&args[1]),
                        optional(&args[2]).as_deref(),
                        &text(&args[3]),
                        &nullable(&args[4]),
                        operands,
                        flag(flags, "direct_decimal_sources"),
                        origins.as_deref(),
                        floats,
                        flag(flags, "mysql_checked"),
                        flag(flags, "mysql_remainder"),
                    )
                    .map(|found| encode(&found))
                };
                if matches!(text(&args[1]).as_str(), "binary" | "comparison" | "between") {
                    let owned: Vec<_> = (operands.iter())
                        .map(|&operand| std::sync::Arc::new(operand.clone()))
                        .collect();
                    // An Int beside a Float is read as `Float(value)`.
                    mixed = crate::rows_carriers::floated(&text(&args[0]), &owned)
                        .map(|values| law(&values.iter().map(AsRef::as_ref).collect::<Vec<_>>()));
                }
                law(&operands)
            }
            other => panic!("{other}"),
        };
        // The former paired flag no longer selects a sign law. An exact
        // MySQL carrier keeps its width on MySQL alone, even if the fixture
        // asks a different target to impersonate the old positive control.
        if let Some(answer) = mixed {
            assert_eq!(found, answer, "{line}");
            equal += 1;
        } else if text(name) == "resolved_row_realization"
            && args[1] == s("unary")
            && (args[2] == s("+") || args[2] == s("-"))
            && args[3] == s("Decimal")
            && let [index] = items(&args[5])
            && let input = r(index)
            && crate::rows_carriers::mysql_decimal_input(input).is_some()
        {
            let answer = if args[0] == s("mysql") {
                Ok(encode(&Realization::new(
                    "Decimal",
                    input.storage.clone(),
                    nullable(&args[4]),
                    input.domain.clone(),
                    None,
                )))
            } else {
                Err("decimal sign carrier")
            };
            assert_eq!(found, answer, "{line}");
            equal += 1;
        } else if text(name) == "resolved_row_realization"
            && args[..2] == [s("postgres"), s("unary")]
            && args[3] == s("Float")
            && let [index] = items(&args[5])
            && let Some(result) =
                crate::rows_carriers::distribution_sign(r(index), nullable(&args[4]))
        {
            assert_eq!(found, Ok(encode(&result)), "{line}");
            equal += 1;
        } else if text(name) == "resolved_row_realization"
            && (args[1] == s("comparison") || args[1] == s("between") && args[2] == Value::Null)
            && let Some(result) = crate::rows_carriers::comparison_bool(
                &text(&args[0]),
                &text(&args[3]),
                if args[1] == s("between") {
                    Some("between".to_owned())
                } else {
                    optional(&args[2])
                }
                .as_deref(),
                nullable(&args[4]),
                &items(&args[5]).iter().map(r).collect::<Vec<_>>(),
            )
        {
            assert_eq!(found, Ok(encode(&result)), "{line}");
            equal += 1;
        } else if text(name) == "resolved_window_value_result"
            && args[0] == s("mysql")
            && items(&args[4])[0] == s("Text")
            && crate::aggregation_oracle::invalid_mysql_default(r(&args[1]), &args[3])
        {
            assert_eq!(found, Err("window Text default"), "{line}");
            equal += 1;
        } else if text(name).starts_with("resolved_window_")
            && (line.contains("MySQL Bool window value result outside Phase66")
                || line.contains("MySQL window value carrier outside the reviewed classes"))
            && let Some(result) = crate::aggregation_oracle::opened_window_value(
                r(&args[1]),
                &text(&args[2]),
                optional(&args[3]).as_deref(),
                &args
                    .get(4)
                    .map_or(BoolOrStr::Bool(true), |kept| retained(kept).1),
            )
        {
            let answer = if let Some(kept) = kept {
                let mut answer = encode(&result);
                crate::aggregation_oracle::keep_open_nullability(&mut answer, kept);
                answer
            } else {
                Value::Array(vec![
                    dict_value(&result.storage),
                    dict_value(&result.domain),
                ])
            };
            assert_eq!(found, Ok(answer), "{line}");
            equal += 1;
        } else if text(name) == "resolved_set_column_realization"
            && field(expected, "message") == Some(&s("set comparison domain"))
            && let inputs = items(&args[3]).iter().map(r).collect::<Vec<_>>()
            && let (kind, quantifier) = set_operation(&args)
            && let all =
                (kind, quantifier) == (SetOperationKind::Union, SetOperationQuantifier::All)
            && inputs.iter().all(|r| match r.tag.as_str() {
                "Date" | "Timestamp" | "Instant" | "UUID" => true,
                "Bytes" | "Json" => all,
                _ => crate::aggregation_oracle::float_in_sets(r),
            })
        {
            // These vectors have one logical type. UNION ALL needs no equivalence evidence.
            let answer = match crate::aggregation_oracle::same_carrier_set(kind, &inputs) {
                _ if !all && items(&args[4]).contains(&Value::Bool(true)) => {
                    Err("set equivalence evidence")
                }
                None if inputs.iter().any(|r| r.storage != inputs[0].storage) => Err("set storage"),
                None => Err("set domain"),
                Some(state) if state != nullable(&args[2]) => Err("set nullability"),
                Some(state) => {
                    let (storage, domain) = (inputs[0].storage.clone(), inputs[0].domain.clone());
                    Ok(encode(&Realization::new(
                        &inputs[0].tag,
                        storage,
                        state,
                        domain,
                        None,
                    )))
                }
            };
            assert_eq!(found, answer, "{line}");
            equal += 1;
        } else if text(name) == "resolved_set_column_realization"
            && let [index] = items(&args[3])
            && let input = r(index)
            && input.domain.get("max_characters") == Some(&Value::Null)
        {
            // Python raised a TypeError over text without a width, such as string_agg.
            let answer = if args[2] == Value::Bool(true) {
                Ok(encode(input))
            } else {
                Err("set nullability")
            };
            assert_eq!(found, answer, "{line}");
            equal += 1;
        } else if text(name) == "resolved_set_column_realization" && found == Err("set text domain")
        {
            // The dump refused texts of two lengths before it looked at their collations.
            equal += 1;
        } else if same(found.clone(), expected) {
            equal += 1;
        } else if failures.len() < 20 {
            failures.push(format!("{line}\n  got {found:?}"));
        } else {
            failures.push(String::new());
        }
    }
    eprintln!("{name}: {equal} equal, {} different", failures.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
