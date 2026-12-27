//! The `reliance` records: the facts of the stored data that a statement relies on.

use std::collections::{HashMap, HashSet};

use pietto_emit::_project::project_sql_emission_aggregation::DISTINCT_FUNCTIONS;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Records, ScalarValue, SchemaError, Value, unnest_field_source,
};
use pietto_semantic::semantic::premises::PremiseRole;

use super::{R, Refs, at, is, need, nth, points, truthy};

/// The shape of one record: its subject is a field or a key of its source.
pub(super) fn verify_reliance_record(refs: &Refs<'_>, record: &Record) -> R<()> {
    let source = refs.one(record.get("source")?, &["source"])?;
    let kind = record.get("kind")?;
    let subject = if is(kind, "unique") {
        "source_unique"
    } else {
        "field"
    };
    let subject = refs.one(record.get("subject")?, &[subject])?;
    let roles = record.get("roles")?.tuple().unwrap_or_default();
    let known = |role| (PremiseRole::ALL.iter()).any(|known| is(role, known.value()));
    need(
        ["non_null", "unique", "collation"]
            .iter()
            .any(|known| is(kind, known))
            && points(subject.get("source")?, &source.address)
            && !roles.is_empty()
            && roles.iter().all(known)
            && roles.iter().collect::<HashSet<_>>().len() == roles.len(),
        "RELIANCE",
    )
    .map_err(Into::into)
}

/// The shape of one record of an index, or of a check that each row of a source has one in a parent:
/// fields of the one source, and as many of the other. It chooses between two right texts, so what
/// it says has no part in the rows (`pietto_sql::sql::mysql_lookups`).
pub(super) fn verify_access_record(refs: &Refs<'_>, record: &Record) -> R<()> {
    let own = |of: &Value, fields: &Value| -> R<usize> {
        let source = refs.one(of, &["source"])?;
        let fields = refs.all(fields, &["field"])?;
        let distinct: HashSet<_> = fields.iter().map(|field| &field.address).collect();
        let mut ok = !fields.is_empty() && distinct.len() == fields.len();
        for field in &fields {
            ok = ok && points(field.get("source")?, &source.address);
        }
        need(ok, "ACCESS")?;
        Ok(fields.len())
    };
    let count = own(record.get("source")?, record.get("fields")?)?;
    let (parent, matches) = (record.get("parent")?, record.get("matches")?);
    let same = if parent.is_none() {
        matches.tuple().is_some_and(<[_]>::is_empty)
    } else {
        own(parent, matches)? == count
    };
    need(same, "ACCESS").map_err(Into::into)
}

/// Each fact has one record. The `non_null` ones are the non-null fields that the statement reads,
/// and those of a key that bounds a sum; the `collation` ones, the Text fields that it compares,
/// sorts or groups. Which keys its proofs used is the compiler's to say: this is no second proof.
pub(super) fn verify_reliances(records: &Records, entry: &Record) -> R<()> {
    let (read, bound) = (PremiseRole::Read.value(), PremiseRole::SumBound.value());
    let mut subjects = HashSet::new();
    let mut found = HashSet::new();
    let mut collations = HashSet::new();
    let reached = read_records(records, entry)?;
    let mut expected: HashSet<(Value, Value)> = (non_null_fields(records, &reached)?.into_iter())
        .map(|field| (field, Value::str(read)))
        .collect();
    for record in records.values().filter(|r| r.address.kind == "reliance") {
        let (subject, kind) = (record.get("subject")?, record.get("kind")?);
        need(subjects.insert((subject, kind)), "RELIANCE_REPEATED")?;
        for role in record.get("roles")?.tuple().unwrap_or_default() {
            if is(kind, "non_null") {
                found.insert((subject.clone(), role.clone()));
            } else if is(kind, "collation") {
                collations.insert((subject.clone(), role.clone()));
            } else if is(role, bound) {
                let key = at(records, subject)?.get("fields")?;
                for port in key.tuple().unwrap_or_default() {
                    let field = at(records, port)?.get("source")?.clone();
                    expected.insert((field, role.clone()));
                }
            }
        }
    }
    need(found == expected, "RELIANCE_FIELDS")?;
    need(
        collations == collated_fields(records, &reached)?,
        "RELIANCE_COLLATIONS",
    )?;
    verify_zones(records, &reached)
}

/// The named zones have one record each, and are those of the `local` and `instant` calls in
/// `reached`.
fn verify_zones(records: &Records, reached: &HashSet<Address>) -> R<()> {
    let mut named = HashSet::new();
    for record in records.values().filter(|r| r.address.kind == "time_zone") {
        need(
            named.insert(record.get("name")?.clone()),
            "TIME_ZONE_REPEATED",
        )?;
    }
    let mut converted = HashSet::new();
    for address in reached.iter().filter(|address| address.kind == "operation") {
        let record = at(records, &Value::Address(address.clone()))?;
        let converts = matches!(record.get("operator")?.tuple(),
            Some([kind, name]) if is(kind, "scalar_call") && (is(name, "local") || is(name, "instant")));
        if converts {
            let zone = written_text(records, nth(record.get("operands")?, 1)?)?;
            if !is(&zone, "UTC") {
                converted.insert(zone);
            }
        }
    }
    need(named == converted, "TIME_ZONES").map_err(Into::into)
}

/// The value of a literal, also of one that a `let` names.
fn written_text(records: &Records, mut value: Value) -> R<Value> {
    // No chain of names is longer than the records.
    for _ in 0..=records.len() {
        let record = at(records, &value)?;
        value = match record.address.kind.as_str() {
            "literal" => {
                return match record.get("value")? {
                    Value::Scalar(text) => match &text.value {
                        ScalarValue::Str(text) => Ok(Value::str(text)),
                        _ => Err(SchemaError::Python("TypeError")),
                    },
                    _ => Err(SchemaError::Python("TypeError")),
                };
            }
            "read" => record.get("port")?.clone(),
            "port" => record.get("source")?.clone(),
            _ => break,
        };
    }
    Err(SchemaError::Python("TypeError"))
}

/// The Text fields of the sources that the statement compares, sorts by or groups by, each with
/// its role: from every operand of such a use in `reached`, through what the operand's Text is
/// made of.
fn collated_fields(
    records: &Records,
    reached: &HashSet<Address>,
) -> Result<HashSet<(Value, Value)>, SchemaError> {
    use PremiseRole::{Compare, Group, Order};
    let columns = block_columns(records)?;
    let none = Value::Tuple(Vec::new());
    let mut pending: Vec<(PremiseRole, Value)> = Vec::new();
    for address in reached {
        let at_address = Value::Address(address.clone());
        let record = at(records, &at_address)?;
        let uses: Vec<(PremiseRole, &Value)> = match address.kind.as_str() {
            "operation" => {
                let compares = match record.get("operator")?.tuple() {
                    Some([Value::Str(kind), Value::Str(name)]) => match kind.as_str() {
                        "comparison" | "between" | "membership" | "relation_membership" => true,
                        "scalar_call" => matches!(
                            name.as_str(),
                            "contains"
                                | "starts_with"
                                | "ends_with"
                                | "same_value"
                                | "nullif"
                                | "matches"
                                | "lower"
                                | "upper"
                        ),
                        _ => false,
                    },
                    _ => false,
                };
                if compares {
                    let column = columns.get(&at_address).into_iter().flatten();
                    pending.extend(column.map(|port| (Compare, port.clone())));
                    vec![(Compare, record.get("operands")?)]
                } else {
                    vec![]
                }
            }
            "join_equality" => vec![
                (Compare, record.get("left")?),
                (Compare, record.get("right")?),
            ],
            "aggregate" => vec![(Group, record.get("keys")?)],
            "aggregate_value" => {
                let function = record.get("function")?;
                let distinct = DISTINCT_FUNCTIONS.iter().any(|name| is(function, name));
                let compared = record.get("arguments")?;
                vec![
                    (Order, record.get("order_by")?),
                    (Group, if distinct { compared } else { &none }),
                ]
            }
            "window_spec" => vec![
                (Group, record.get("partition")?),
                (Order, record.get("ordering")?),
            ],
            "result" if truthy(record.get("distinct")?) => vec![
                (Order, record.get("ordering")?),
                (Group, record.get("outputs")?),
            ],
            "result" => vec![(Order, record.get("ordering")?)],
            "set" if compares_rows(record)? => vec![(Group, record.get("outputs")?)],
            _ => vec![],
        };
        pending.extend(uses.into_iter().map(|(role, value)| (role, value.clone())));
    }
    let mut fields = HashSet::new();
    let mut seen: HashSet<(PremiseRole, Address)> = HashSet::new();
    while let Some((role, value)) = pending.pop() {
        if let Value::Tuple(items) = value {
            pending.extend(items.into_iter().map(|item| (role, item)));
            continue;
        }
        let Some(address) = value.address() else {
            continue;
        };
        if !seen.insert((role, address.clone())) {
            continue;
        }
        let record = at(records, &value)?;
        // No Text comes out of another type here.
        let part = match address.kind.as_str() {
            "read" => "port",
            "aggregate_order" => "value",
            "port" if is_text(record)? => "source",
            "join_value" if is_text(record)? => "input",
            "set_value" if is_text(record)? => "inputs",
            "operation" if is_text(record)? => "operands",
            "aggregate_value" | "window_value" if is_text(record)? => "arguments",
            "field" if is_text(record)? => {
                if of_a_source(record)? {
                    fields.insert((value.clone(), Value::str(role.value())));
                } else if let Some(element) = unnest_field_source(records, record)? {
                    pending.push((role, Value::Address(element)));
                }
                continue;
            }
            _ => continue,
        };
        pending.push((role, record.get(part)?.clone()));
        let column = columns.get(&value).into_iter().flatten();
        pending.extend(column.map(|port| (role, port.clone())));
    }
    Ok(fields)
}

/// Whether a source holds this field; the statement writes the values of any other itself.
fn of_a_source(field: &Record) -> Result<bool, SchemaError> {
    let source = field.get("source")?.address();
    Ok(source.is_some_and(|address| address.kind == "source"))
}

fn is_text(record: &Record) -> Result<bool, SchemaError> {
    Ok(is(&nth(record.get("logical")?, 0)?, "Text"))
}

/// Whether a set operation compares its rows: only UNION ALL keeps each row as it is.
fn compares_rows(set: &Record) -> Result<bool, SchemaError> {
    Ok(!(is(set.get("kind")?, "union") && is(set.get("quantifier")?, "all")))
}

/// The column that each operation reads of a query it names, where it reads one.
fn block_columns(records: &Records) -> Result<HashMap<Value, Vec<Value>>, SchemaError> {
    let mut columns: HashMap<(&Value, &Value), &Record> = HashMap::new();
    for record in records.values().filter(|r| r.address.kind == "port") {
        columns.insert((record.get("owner")?, record.get("ordinal")?), record);
    }
    let mut found: HashMap<Value, Vec<Value>> = HashMap::new();
    for record in (records.values()).filter(|r| r.address.kind == "expression_block_use") {
        let key = (record.get("producer")?, record.get("column")?);
        if let Some(port) = columns.get(&key) {
            (found.entry(record.get("operation")?.clone()).or_default())
                .push(Value::Address(port.address.clone()));
        }
    }
    Ok(found)
}

/// The non-null fields of the sources that the statement reads: those that its result's rows, their
/// order or their values come from.
///
/// # Errors
/// For records that are not a description.
pub fn read_fields(records: &Records, entry: &Record) -> Result<HashSet<Value>, SchemaError> {
    non_null_fields(records, &read_records(records, entry)?)
}

/// The Text fields of the sources whose collation the statement relies on, each with its role.
///
/// # Errors
/// For records that are not a description.
pub fn read_collations(
    records: &Records,
    entry: &Record,
) -> Result<HashSet<(Value, Value)>, SchemaError> {
    collated_fields(records, &read_records(records, entry)?)
}

fn non_null_fields(
    records: &Records,
    reached: &HashSet<Address>,
) -> Result<HashSet<Value>, SchemaError> {
    let mut fields = HashSet::new();
    for address in reached.iter().filter(|address| address.kind == "field") {
        let value = Value::Address(address.clone());
        let record = at(records, &value)?;
        if of_a_source(record)? && is(&nth(record.get("logical")?, 1)?, "non_null") {
            fields.insert(value);
        }
    }
    Ok(fields)
}

/// Every record that the statement reads: what its result's rows, their order or their values come
/// from.
fn read_records(records: &Records, entry: &Record) -> Result<HashSet<Address>, SchemaError> {
    let mut blocks: HashMap<&Value, &Record> = HashMap::new();
    let mut columns: HashMap<&Value, Vec<&Record>> = HashMap::new();
    for record in records.values() {
        if record.address.kind == "expression_block_use" {
            blocks.insert(record.get("operation")?, record);
        } else if record.address.kind == "port" {
            columns
                .entry(record.get("owner")?)
                .or_default()
                .push(record);
        }
    }
    let mut seen: HashSet<Address> = HashSet::new();
    let mut pending = vec![
        entry.get("terminal")?.clone(),
        entry.get("exports")?.clone(),
    ];
    while let Some(value) = pending.pop() {
        if let Value::Tuple(items) = value {
            pending.extend(items);
            continue;
        }
        let Some(address) = value.address() else {
            continue;
        };
        if !seen.insert(address.clone()) {
            continue;
        }
        let record = at(records, &value)?;
        // A relation is read for its rows, and each of its columns only where something names it.
        let mut read: Vec<&str> = match address.kind.as_str() {
            "port" => vec!["source"],
            "read" => vec!["port"],
            "use" => vec!["producer"],
            "row" => vec!["use", "predicate"],
            "join" => vec!["inputs", "equalities", "predicate"],
            "aggregate" => vec!["use", "keys"],
            "window" => vec!["use"],
            "result" => vec!["input", "ordering"],
            "set" => vec!["operands"],
            "unnest" => vec!["source"],
            "operation" => vec!["operands"],
            "aggregate_value" => vec!["arguments", "order_by"],
            "aggregate_order" => vec!["value"],
            "window_value" => vec!["arguments", "specification"],
            "window_spec" => vec!["partition", "ordering", "frame"],
            "join_value" => vec!["input"],
            "join_equality" => vec!["left", "right"],
            "set_value" => vec!["inputs"],
            _ => vec![],
        };
        // Each of these compares its rows by every column.
        if address.kind == "result" && truthy(record.get("distinct")?)
            || address.kind == "set" && compares_rows(record)?
        {
            read.push("outputs");
        }
        for name in read {
            pending.push(record.get(name)?.clone());
        }
        if let Some(block) = blocks.get(&value) {
            let producer = block.get("producer")?;
            pending.push(producer.clone());
            // A collected query gives each of its columns, a scalar or a membership one, and an
            // existence none.
            let column = block.get("column")?;
            let every = !record.get("operator")?.is_pair("exists", "exists");
            for port in columns.get(producer).into_iter().flatten() {
                if port.get("ordinal")? == column || column.is_none() && every {
                    pending.push(Value::Address(port.address.clone()));
                }
            }
        }
    }
    Ok(seen)
}
