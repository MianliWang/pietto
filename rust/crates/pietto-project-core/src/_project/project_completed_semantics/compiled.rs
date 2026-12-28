//! Interpret compiled records and check the resulting scalar and relation facts.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    Address, Arc, Ast, Conversion, Fraction, HashMap, HashSet, IndexMap, Part, Record, SchemaError,
    Value, aggregate_function, compiled_grouping_sets, decimal_quotients,
};

mod derive;
mod verify;

pub use derive::derive_compiled_semantics;
pub use verify::verify_compiled_semantics;

/// `root.records`: the compiled records by address (each record is an identity).
pub type _CompiledRecords = pietto_project_base::_project::project_compiled_schema::Records;

/// A compiled-route result: Python's `CompiledError`, and the `KeyError`/`TypeError`/
/// `ValueError` a malformed record graph raises, which the compiled route's callers catch.
pub type _Compiled<T> = Result<T, SchemaError>;

/// `records[address]`.
fn _compiled_at<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
) -> _Compiled<&'a Arc<Record>> {
    records.get(address).ok_or(SchemaError::Python("KeyError"))
}

/// A record field read as an address.
fn _compiled_address(value: &Value) -> _Compiled<&Address> {
    value.address().ok_or(SchemaError::Python("TypeError"))
}

/// A record field read as a tuple.
fn _compiled_tuple(value: &Value) -> _Compiled<&[Value]> {
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// `CompiledError(category)` on the compiled route.
fn _compiled_fail<T>(category: &str) -> _Compiled<T> {
    Err(SchemaError::Compiled(
        pietto_project_base::_project::project_compiled_schema::CompiledError::new(category),
    ))
}

/// `records.get(value)`: None unless `value` is the address of a record.
fn _compiled_get<'a>(records: &'a _CompiledRecords, value: &Value) -> Option<&'a Arc<Record>> {
    value.address().and_then(|address| records.get(address))
}

/// `value == text` for a record value.
fn _is_str(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(item) if item == text)
}

/// Python truthiness of a record value.
fn _truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// The records of each kind, in record order (Python's `by_kind`).
fn _by_kind(records: &_CompiledRecords) -> IndexMap<&str, Vec<&Arc<Record>>> {
    let mut by_kind: IndexMap<&str, Vec<&Arc<Record>>> = IndexMap::new();
    for record in records.values() {
        by_kind
            .entry(record.address.kind.as_str())
            .or_default()
            .push(record);
    }
    by_kind
}

/// The `{f.address: f.value for f in facts}` the compiled key readers read, as the two facts
/// they read of each value (`CompiledLiteral`): whether it is 0 and whether it is below 2**53
/// in magnitude.
pub fn compiled_literals(
    facts: &[std::sync::Arc<CompiledScalarFact>],
) -> pietto_project_base::_project::project_compiled_schema::CompiledLiterals<'_> {
    use crate::ports::PyValue;
    use pietto_project_base::_project::project_compiled_schema::CompiledLiteral;
    facts
        .iter()
        .map(|fact| {
            // shortcut: a Decimal value counts as no small number; Int and Float literals
            // bind Int and Float values.
            let literal = match &fact.value {
                PyValue::Int(value) => CompiledLiteral {
                    zero: value.decimal_unlimited() == "0",
                    small: crate::_project::aggregate_grouped_clause_facts::below_2_53(value),
                },
                PyValue::Float(value) => CompiledLiteral {
                    zero: false,
                    small: value.abs() < 9_007_199_254_740_992.0,
                },
                _ => CompiledLiteral::default(),
            };
            (&*fact.address, literal)
        })
        .collect()
}

/// The one type of `arguments`: their own where they agree, and Decimal for Decimals and Ints.
fn _common_type(
    arguments: &[Arc<pietto_semantic::semantic::model::ValueType>],
) -> Option<&Arc<pietto_semantic::semantic::model::ResolvedType>> {
    let first = &arguments.first()?.resolved_type;
    if arguments.iter().all(|item| item.resolved_type == *first) {
        return Some(first);
    }
    let numbers = (arguments.iter())
        .all(|item| ["Decimal", "Int"].contains(&item.resolved_type.name.as_str()));
    (arguments.iter().map(|item| &item.resolved_type))
        .find(|item| numbers && item.name == "Decimal")
}

/// The type and value of each Int, Text or Timestamp literal among the operands of a call or a
/// branch: for a conditional, `coalesce` or `nullif`, whose Decimal type counts its digits, of one
/// that is written there; for any other function also of a `let`.
fn _static_values(
    records: &_CompiledRecords,
    operands: &[impl std::borrow::Borrow<Address>],
    facts: &[impl AsRef<CompiledScalarFact>],
    token: &str,
) -> _Compiled<Vec<Option<(String, crate::ports::PyValue)>>> {
    use crate::ports::PyValue;
    let named = !matches!(token, "if_else" | "coalesce" | "nullif");
    (operands.iter().zip(facts))
        .map(|(operand, fact)| {
            let fact = fact.as_ref();
            let literal = fact.origin == "literal"
                && matches!(
                    fact.value,
                    PyValue::Int(_) | PyValue::Str(_) | PyValue::Datetime(_)
                );
            let read = literal && (named || _compiled_written_literal(records, operand.borrow())?);
            Ok(read.then(|| {
                let tag = fact.value_type.resolved_type.name.clone();
                (tag, fact.value.clone())
            }))
        })
        .collect()
}
/// py: `_project/project_completed_semantics.py:2450`
#[derive(Debug)]
pub struct CompiledScalarFact {
    pub root: std::sync::Arc<crate::_project::model::CompiledProjectInput>,
    pub address: std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub value: crate::ports::PyValue,
    pub operator: Option<(String, String)>,
    pub operands:
        Vec<std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>>,
    pub realization: Option<std::sync::Arc<crate::ports::Realization>>,
    pub origin: String,
    pub parameters: Option<(i64, i64)>,
    pub introduction:
        Option<std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>>,
    pub nulling:
        Vec<std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>>,
    pub nested: Option<std::sync::Arc<crate::_project::model::ProjectResolvedType>>,
}
/// The type a written text takes beside a Date, Timestamp, UUID or enum in this test.
pub fn civil_literals(
    role: &str,
    token: &str,
    operands: &[&Arc<CompiledScalarFact>],
) -> Vec<Option<&'static str>> {
    // The Timestamp that `instant` reads and the origin of `date_bin`.
    let read = match (role, token) {
        ("scalar_call", "instant") => Some(0),
        ("scalar_call", "date_bin") => Some(2),
        _ => None,
    };
    if !(matches!(role, "comparison" | "between" | "membership")
        || role == "scalar_call" && token == "same_value"
        || read.is_some())
    {
        return vec![None; operands.len()];
    }
    if let Some(read) = read {
        return (operands.iter().enumerate())
            .map(|(index, fact)| {
                (index == read && fact.value_type.resolved_type.name == "Text")
                    .then_some("Timestamp")
            })
            .collect();
    }
    let operands: Vec<_> = (operands.iter())
        .map(|fact| {
            let text = match &fact.value {
                crate::ports::PyValue::Str(text) if fact.address.kind == "literal" => text.as_str(),
                _ => None,
            };
            (fact.value_type.resolved_type.name.as_str(), text)
        })
        .collect();
    pietto_semantic::semantic::constants::civil_literals(&operands)
}
/// The value that `civil_literals` reads as a Date, Timestamp, UUID or enum label.
fn _civil_type(
    tag: &str,
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::TypeKind;
    let kind = if tag == ENUM {
        TypeKind::Enum
    } else {
        TypeKind::Builtin
    };
    _value_type(tag, kind, nullability)
}
/// The realization of the operand that `civil_literals` reads as `tag`. A label is held as the first
/// `enum` beside it that is not a bare None.
fn _civil_realization(
    port: &dyn crate::ports::CompletionPort,
    family: &str,
    tag: &str,
    literal: &CompiledScalarFact,
    operands: &[&Arc<CompiledScalarFact>],
) -> _Compiled<Arc<crate::ports::Realization>> {
    use pyvalue::json::Value as Json;
    if tag != ENUM {
        let none = &crate::ports::PyValue::None;
        return port.parameter_realization(family, tag, false, false, none, None);
    }
    let of = (operands.iter())
        .filter_map(|fact| fact.realization.as_ref())
        .find(|of| of.tag == ENUM && of.domain.contains_key("labels"));
    let Some(of) = of else {
        return _compiled_fail("COMPILED_LOGICAL_ONLY_FACT");
    };
    // Source checking saw the written label. A Text slot can now hold another value.
    let (crate::ports::PyValue::Str(text), Some(Json::Array(labels))) =
        (&literal.value, of.domain.get("labels"))
    else {
        return _compiled_fail("COMPILED_LOGICAL_ONLY_FACT");
    };
    let mut member = false;
    for label in labels {
        let Json::Str(name) = label else {
            return _compiled_fail("COMPILED_LOGICAL_ONLY_FACT");
        };
        member |= name == text;
    }
    if !member {
        return _compiled_fail("COMPILED_OPERATOR_TYPE");
    }
    Ok(Arc::new(crate::ports::Realization::new(
        ENUM,
        of.storage.clone(),
        crate::py::BoolOrStr::Bool(false),
        of.domain.clone(),
        None,
    )))
}
/// The name of the type of each `enum` in the compiled records, whichever it is: the domain of a
/// value has its labels.
const ENUM: &str = "Enum";

/// A NULL bound takes the tested value's type after the literal is read in context.
fn null_bound_type(
    value: &Arc<CompiledScalarFact>,
    other: &Arc<CompiledScalarFact>,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    let source = match civil_literals("between", "", &[value, other]).as_slice() {
        [Some(_), _] => other,
        _ => value,
    };
    Arc::clone(&source.value_type)
}

/// The types that a NULL of the test or call `(role, token)` may take from its other operands: a
/// builtin name for a `Text` literal that `civil_literals` reads as one, else the operand's own.
fn null_siblings(
    role: &str,
    token: &str,
    siblings: &[&Arc<CompiledScalarFact>],
) -> Vec<Result<String, Arc<pietto_semantic::semantic::model::ValueType>>> {
    (siblings.iter().zip(civil_literals(role, token, siblings)))
        .map(|(fact, civil)| civil.map_or(Err(Arc::clone(&fact.value_type)), |tag| Ok(tag.into())))
        .collect()
}
pyvalue::identity_eq!(CompiledScalarFact);
impl CompiledScalarFact {
    /// py: line 2469
    pub fn require_realization(&self) -> _Compiled<Arc<crate::ports::Realization>> {
        match &self.realization {
            Some(realization) => Ok(Arc::clone(realization)),
            None => _compiled_fail("COMPILED_LOGICAL_ONLY_FACT"),
        }
    }
}

/// py: `_project/project_completed_semantics.py:2479`
#[derive(Debug)]
pub struct CompiledCompletedSemanticResult {
    pub root: std::sync::Arc<crate::_project::model::CompiledProjectInput>,
    pub values: Vec<crate::ports::PyValue>,
    pub declarations:
        Vec<std::sync::Arc<crate::_project::module_attribution::CompiledDeclarationOccurrence>>,
    pub facts:
        Vec<std::sync::Arc<crate::_project::project_completed_semantics::CompiledScalarFact>>,
    /// `(row address, _SQL_ROW_RETENTION_EFFECTS)` per filtered row.
    pub retention: Vec<(
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        Vec<
            std::sync::Arc<
                crate::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect,
            >,
        >,
    )>,
    pub single_match_requests:
        Vec<std::sync::Arc<crate::_project::project_single_match::CompiledSingleMatchRequest>>,
    pub parameters: Option<Vec<crate::ports::PyValue>>,
}
pyvalue::identity_eq!(CompiledCompletedSemanticResult);

/// py: `_project/project_completed_semantics.py:2492`. A captured field read widened to
/// nullable or unknown by the capture rule.
pub fn _captured(
    records: &_CompiledRecords,
    read: &Address,
    typed: Arc<pietto_semantic::semantic::model::ValueType>,
    realized: Option<Arc<crate::ports::Realization>>,
) -> _Compiled<(
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<Arc<crate::ports::Realization>>,
)> {
    use crate::py::BoolOrStr;
    use pietto_semantic::semantic::model::{EffectiveNullability, ValueType, ValueTypeKind};
    let (_, nullability) =
        pietto_project_base::_project::project_compiled_schema::captured_logical(
            records,
            &Value::Address(read.clone()),
        )?;
    let (nullability, nullable) = if _is_str(&nullability, "nullable") {
        (EffectiveNullability::Nullable, BoolOrStr::Bool(true))
    } else if _is_str(&nullability, "unknown") {
        (
            EffectiveNullability::Unknown,
            BoolOrStr::Str("unknown".to_owned()),
        )
    } else {
        return Ok((typed, realized));
    };
    Ok((
        Arc::new(ValueType {
            resolved_type: Arc::clone(&typed.resolved_type),
            nullability,
            kind: ValueTypeKind::Known,
            digits: typed.digits,
        }),
        realized.map(|realized| {
            Arc::new(crate::ports::Realization {
                nullable,
                ..(*realized).clone()
            })
        }),
    ))
}

/// py: `_project/project_completed_semantics.py:2505`. The ports of the terminal result unit one
/// Collect operation reads, in order: its one expression block use names that unit (Phase71
/// S09).
pub fn compiled_collected_ports(
    records: &_CompiledRecords,
    operation: &Value,
) -> _Compiled<Vec<Address>> {
    let uses = records.with("expression_block_use", "operation", operation)?;
    let [r#use] = uses[..] else {
        return Err(SchemaError::Compiled(
            pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                "COMPILED_BLOCK_READ",
            ),
        ));
    };
    pietto_project_base::_project::project_compiled_schema::owned_ports(
        records,
        r#use.get("producer")?,
    )
}

/// py: `_project/project_completed_semantics.py:2524`. The value type of a nested fact: no
/// builtin, never NULL (D71.04).
pub fn compiled_nested_value() -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::{
        EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
    };
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: crate::_project::model::NESTED_RELATION_TYPE_NAME.to_owned(),
            kind: TypeKind::Unknown,
            definition: None,
        }),
        nullability: EffectiveNullability::NonNull,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// py: `_project/project_completed_semantics.py:2540`. A Collect's S04 descriptor from compiled
/// records alone: its let's occurrence and the scalar facts of that let's terminal ports
/// (I-S04-C1).
pub fn _compiled_nested_type(
    records: &_CompiledRecords,
    operation: &Value,
    children: &[Arc<CompiledScalarFact>],
) -> _Compiled<Arc<crate::_project::model::ProjectResolvedType>> {
    use crate::_project::model::{
        ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity,
        ProjectModuleRowFieldKind, ProjectNestedRelationElementField, ProjectNestedRelationType,
        ProjectNominalDeclarationIdentity, ProjectResolvedType, ProjectResolvedTypeKind,
        ProjectRowField, ProjectRowFieldNullability, ProjectRowResultRole, ProjectSymbolKind,
        ProjectSymbolNamespace, nested_relation_type,
    };
    let uses = records.with("expression_block_use", "operation", operation)?;
    let [r#use] = uses[..] else {
        return Err(SchemaError::Python("ValueError"));
    };
    let producer = _compiled_at(records, _compiled_address(r#use.get("producer")?)?)?;
    let owner = _compiled_at(records, _compiled_address(producer.get("owner")?)?)?;
    let [
        module,
        module_position,
        position,
        namespace,
        kind,
        label,
        r#let,
    ] = &owner.values[..]
    else {
        return Err(SchemaError::Python("ValueError"));
    };
    if children.is_empty() || children.iter().any(|child| child.nested.is_some()) {
        return _compiled_fail("COMPILED_COLLECT_ELEMENT");
    }
    // The `try` body: its TypeError and ValueError are COMPILED_COLLECT_ELEMENT.
    let element = || {
        SchemaError::Compiled(
            pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                "COMPILED_COLLECT_ELEMENT",
            ),
        )
    };
    let text = |value: &Value| match value {
        Value::Str(text) => Ok(text.clone()),
        _ => Err(element()),
    };
    let int = |value: &Value| match value {
        Value::Int(number) => Ok(*number),
        _ => Err(element()),
    };
    let path = |value: &Value| match value {
        Value::Str(text) => Ok(pyvalue::PyStr::from(text)),
        Value::Path(path) => Ok(path.clone()),
        _ => Err(element()),
    };
    let namespace = ProjectSymbolNamespace::ALL
        .iter()
        .find(|item| _is_str(namespace, item.value()))
        .ok_or_else(element)?;
    let kind = ProjectSymbolKind::ALL
        .iter()
        .find(|item| _is_str(kind, item.value()))
        .ok_or_else(element)?;
    let identity =
        ProjectNominalDeclarationIdentity::new(&path(module)?, *namespace, *kind, &text(label)?)
            .map_err(|_| element())?;
    let relation = ProjectDeclarationOccurrenceIdentity {
        identity: Arc::new(identity),
        module_position: int(module_position)?,
        declaration_position: int(position)?,
        let_position: match r#let {
            Value::None => None,
            other => Some(int(other)?),
        },
        table_function: false,
        unnest_position: None,
    };
    relation.__post_init__().map_err(|_| element())?;
    let relation = Arc::new(relation);
    let mut fields = Vec::new();
    for (ordinal, child) in children.iter().enumerate() {
        let name = match _compiled_at(records, &child.address)?.get("label") {
            Ok(value) => text(value)?,
            Err(SchemaError::Python("ValueError" | "TypeError")) => return Err(element()),
            Err(error) => return Err(error),
        };
        let resolved = ProjectResolvedType {
            name: child.value_type.resolved_type.name.clone(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
            digits: child.value_type.column_digits(),
        };
        resolved.__post_init__().map_err(|_| element())?;
        let nullability = *ProjectRowFieldNullability::ALL
            .iter()
            .find(|item| item.value() == child.value_type.nullability.value())
            .ok_or_else(element)?;
        let evidence = Arc::new(ProjectRowField {
            name: name.clone(),
            resolved_type: Arc::new(resolved),
            nullability,
            field_def: None,
            provenance: None,
            result_role: ProjectRowResultRole::OrdinaryRowValue,
        });
        let identity = ProjectModuleRowFieldIdentity {
            owner: Arc::clone(&relation),
            kind: ProjectModuleRowFieldKind::RelationOutput,
            field_position: ordinal as i64,
            name,
        };
        identity.__post_init__().map_err(|_| element())?;
        let field = ProjectNestedRelationElementField {
            position: ordinal as i64,
            identity: Arc::new(identity),
            field: evidence,
            effective_nullability: nullability,
        };
        field.__post_init__().map_err(|_| element())?;
        fields.push(Arc::new(field));
    }
    let nested = ProjectNestedRelationType {
        element_relation: relation,
        element_fields: fields,
        collection_depth: 1,
        unique_order: None,
    };
    nested.__post_init__().map_err(|_| element())?;
    Ok(nested_relation_type(&Arc::new(nested)))
}

/// py: `_project/project_completed_semantics.py:2615`. Header records in order; a binding gives
/// every one a valid value.
pub fn _compiled_parameter_values(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    parameters: Option<&[crate::ports::PyValue]>,
    family: &str,
) -> _Compiled<(
    Vec<Arc<Record>>,
    Option<std::collections::HashMap<Address, crate::ports::PyValue>>,
)> {
    let declared: Vec<Arc<Record>> = records
        .values()
        .filter(|record| record.address.kind == "parameter")
        .cloned()
        .collect();
    let Some(parameters) = parameters else {
        return Ok((declared, None));
    };
    if parameters.len() != declared.len() {
        return _compiled_fail("COMPILED_BINDING_PARAMETERS");
    }
    for (record, value) in declared.iter().zip(parameters) {
        let valid = if matches!(value, crate::ports::PyValue::None) {
            _truthy(record.get("nullable")?)
        } else {
            match record.get("tag")? {
                Value::Str(tag) => {
                    port.parameter_valid(tag, value, family, _decimal_pair(record.get("decimal")?))
                }
                _ => false,
            }
        };
        if !valid {
            return _compiled_fail("COMPILED_BINDING_PARAMETERS");
        }
    }
    let bound = declared
        .iter()
        .zip(parameters)
        .map(|(record, value)| (record.address.clone(), value.clone()))
        .collect();
    Ok((declared, Some(bound)))
}

/// A record's `(precision, scale)` pair (`decimal`), or None.
fn _decimal_pair(value: &Value) -> Option<(i64, i64)> {
    match value.tuple() {
        Some([Value::Int(precision), Value::Int(scale)]) => Some((*precision, *scale)),
        _ => None,
    }
}

/// The declared digits of a window's value: those of the argument that `function` gives back; a
/// sum, an average and a count declare none.
fn _window_digits(
    function: &str,
    argument: Option<&std::sync::Arc<CompiledScalarFact>>,
) -> Option<(i64, i64)> {
    argument
        .filter(|_| !matches!(function, "sum" | "avg" | "count"))?
        .parameters
}

/// Whether `digits`, those of an Unnest field's column, are the digits of the collected `child`
/// that it reads: the declared ones or, of a computed Decimal, which declares none, the ones of
/// its value, where the statement writes it.
fn _forwards_digits(
    port: &dyn crate::ports::CompletionPort,
    family: &str,
    child: &CompiledScalarFact,
    digits: Option<(i64, i64)>,
) -> bool {
    match (child.parameters, &child.realization) {
        _ if child.value_type.resolved_type.name != "Decimal" => digits.is_none(),
        (None, None) => true,
        (None, Some(realization)) => port._decimal_parameters(family, realization) == digits,
        (declared, _) => declared == digits,
    }
}

/// py: `_project/project_completed_semantics.py:2637`. Arithmetic with a NULL operand, which
/// takes the other operand's type, is NULL on every row: of the operator's result type,
/// nullable (D-12).
pub fn _null_arithmetic_type(
    token: &str,
    typed: &Arc<pietto_semantic::semantic::model::ValueType>,
    operand_kinds: &[&str],
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::{EffectiveNullability, ValueType, ValueTypeKind};
    if matches!(token, "+" | "-" | "*" | "/" | "%")
        && typed.kind == ValueTypeKind::Known
        && operand_kinds.contains(&"null_literal")
    {
        return Arc::new(ValueType {
            resolved_type: Arc::clone(&typed.resolved_type),
            nullability: EffectiveNullability::Nullable,
            kind: ValueTypeKind::Known,
            digits: typed.digits,
        });
    }
    Arc::clone(typed)
}

/// py: `_project/project_completed_semantics.py:2663`. The operand a static Float fold reads, and
/// one that has the digits it writes beside a Decimal, as emission and plain verification read
/// them: a direct, possibly signed, literal, never a let or port read, whose fact carries its
/// literal's origin and value.
pub fn _compiled_written_literal(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    let mut record = _compiled_at(records, address)?;
    while record.address.kind == "operation" && {
        let operator = record.get("operator")?;
        operator.is_pair("unary", "+") || operator.is_pair("unary", "-")
    } {
        let operands = _compiled_tuple(record.get("operands")?)?;
        let first = operands.first().ok_or(SchemaError::Python("IndexError"))?;
        record = _compiled_at(records, _compiled_address(first)?)?;
    }
    Ok(record.address.kind == "literal")
}

/// Whether the operation `record` has a type that is never None and the divisor `address` is a
/// number other than 0 in the query, whatever value its slot holds. A constant is such a literal
/// here too, but the type over it says `| None`, which holds as well.
fn _written_nonzero(
    records: &_CompiledRecords,
    record: &Record,
    token: &str,
    address: &Address,
) -> _Compiled<bool> {
    use pietto_semantic::semantic::model::EffectiveNullability;
    if !matches!(token, "/" | "%")
        || !_compiled_written_literal(records, address)?
        || _declared(record.get("logical")?)?.nullability != EffectiveNullability::NonNull
    {
        return Ok(false);
    }
    let mut literal = _compiled_at(records, address)?;
    while literal.address.kind == "operation" {
        let operands = _compiled_tuple(literal.get("operands")?)?;
        let first = operands.first().ok_or(SchemaError::Python("IndexError"))?;
        literal = _compiled_at(records, _compiled_address(first)?)?;
    }
    let Value::Scalar(written) = literal.get("value")? else {
        return _compiled_fail("COMPILED_LITERAL");
    };
    let written = _literal_value(&_scalar_value(written)).typed("Float");
    Ok(written.binary64().is_some_and(|number| number != 0.0))
}

/// The MySQL operations that render a value more than once accept leaves;
/// a Float `round` also accepts what it can write five times. Literal
/// validity and type are checked before either replay reaches the scalar call.
pub(super) fn compiled_repeatable_operands(
    records: &_CompiledRecords,
    token: &str,
    tag: &str,
    children: &[impl std::borrow::Borrow<Address>],
) -> _Compiled<bool> {
    if children.iter().all(|child| {
        matches!(
            child.borrow().kind.as_str(),
            "read" | "literal" | "parameter_read"
        )
    }) {
        return Ok(true);
    }
    match children {
        [child] if token == "round" && tag == "Float" => {
            compiled_repeatable(records, child.borrow(), 0)
        }
        _ => Ok(false),
    }
}

/// The exact fraction that a Decimal `round` rounds (rule R of the decision Q2), with the
/// realization and the literal of each of its values.
fn compiled_fraction<'a>(
    records: &_CompiledRecords,
    value: &Address,
    fact: impl Fn(&Address) -> Option<&'a Arc<CompiledScalarFact>>,
) -> _Compiled<Fraction<crate::ports::DecimalLeaf>> {
    let failure = std::cell::RefCell::new(None);
    let part = |address: &Address| {
        compiled_decimal_part(records, address).unwrap_or_else(|error| {
            *failure.borrow_mut() = Some(error);
            Part::Whole
        })
    };
    let fraction = decimal_quotients::fraction(value.clone(), &part);
    if let Some(error) = failure.into_inner() {
        return Err(error);
    }
    fraction.read(|address| {
        let fact = fact(address).ok_or(SchemaError::Python("KeyError"))?;
        let realization = fact.realization.clone();
        let realization = realization.ok_or(SchemaError::Python("AttributeError"))?;
        // A name, of a `let` too, is an `Int` of any value.
        let mut literal = _static_values(records, &[address], &[fact], "coalesce")?;
        Ok((realization, literal.pop().flatten()))
    })
}

/// What one compiled value is to the search for the quotient that a `round` takes.
fn compiled_decimal_part(
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Part<Address>> {
    let mut source = address;
    while source.kind == "read" {
        let port = _compiled_address(_compiled_at(records, source)?.get("port")?)?;
        if port.kind != "port" {
            return Ok(Part::Whole);
        }
        source = _compiled_address(_compiled_at(records, port)?.get("source")?)?;
    }
    if source != address && source.kind == "aggregate_value" {
        let aggregate = _compiled_at(records, source)?;
        let carried = matches!(aggregate.get("function")?,
            Value::Str(function) if aggregate_function(function).1);
        return Ok(match _compiled_tuple(aggregate.get("arguments")?)? {
            [averaged] if carried => Part::Average(_compiled_address(averaged)?.clone()),
            _ => Part::Whole,
        });
    }
    if address.kind != "operation" {
        return Ok(Part::Whole);
    }
    let record = _compiled_at(records, address)?;
    let [Value::Str(role), Value::Str(token)] = _compiled_tuple(record.get("operator")?)? else {
        return _compiled_fail("COMPILED_OPERATOR");
    };
    if _declared(record.get("logical")?)?.resolved_type.name != "Decimal" {
        return Ok(Part::Whole);
    }
    let operands = (_compiled_tuple(record.get("operands")?)?.iter())
        .map(|operand| _compiled_address(operand).cloned())
        .collect::<_Compiled<Vec<_>>>()?;
    Ok(match (role.as_str(), token.as_str(), operands.as_slice()) {
        ("exists" | "scalar" | "relation_membership", ..) | ("scalar_call", "round", _) => {
            Part::Whole
        }
        ("binary", "/", [left, right]) => Part::Quotient(left.clone(), right.clone()),
        ("binary", "*", [left, right]) => Part::Times(left.clone(), right.clone()),
        ("binary", "+", [left, right]) => Part::Plus(left.clone(), right.clone()),
        ("binary", "-", [left, right]) => Part::Minus(left.clone(), right.clone()),
        ("unary", "-", [value]) => Part::Negated(value.clone()),
        ("unary", _, [value]) => Part::Signed(value.clone()),
        ("conditional", _, [yes, _, no]) => Part::Of(vec![yes.clone(), no.clone()]),
        _ => Part::Of(operands),
    })
}

/// Whether MySQL's Float `round` may write this value again: it reads no
/// header parameter and no other relation, and `copies`, the computed Float
/// `round` calls and the Decimal operations that repeat an operand above it,
/// stays below two.
fn compiled_repeatable(
    records: &_CompiledRecords,
    address: &Address,
    copies: usize,
) -> _Compiled<bool> {
    if address.kind != "operation" {
        return Ok(matches!(
            address.kind.as_str(),
            "read" | "literal" | "null_literal"
        ));
    }
    let record = _compiled_at(records, address)?;
    let [Value::Str(role), Value::Str(token)] = _compiled_tuple(record.get("operator")?)? else {
        return _compiled_fail("COMPILED_OPERATOR");
    };
    if matches!(role.as_str(), "exists" | "scalar" | "relation_membership") {
        return Ok(false);
    }
    let operands = (_compiled_tuple(record.get("operands")?)?.iter())
        .map(_compiled_address)
        .collect::<_Compiled<Vec<_>>>()?;
    // A signed literal is an operation here and a literal to emission.
    let computed = match operands[..] {
        [operand] => operand.kind == "operation" && !_compiled_written_literal(records, operand)?,
        _ => false,
    };
    let round = role == "scalar_call" && token == "round";
    let copying = matches!(token.as_str(), "/" | "%") || round;
    let copying = copying
        && match _declared(record.get("logical")?)?
            .resolved_type
            .name
            .as_str()
        {
            "Float" => round && computed,
            "Decimal" if round => operands.len() == 3,
            "Decimal" => match operands[..] {
                [_, divisor] => !_compiled_written_literal(records, divisor)?,
                _ => false,
            },
            _ => false,
        };
    let copies = copies + usize::from(copying);
    if copies == 2 {
        return Ok(false);
    }
    for operand in operands {
        if !compiled_repeatable(records, operand, copies)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_completed_semantics.py:2736`. MC E4B: whether the source field a read
/// carries through JOIN values is declared nullable (its contract representation), or `None`.
pub fn _compiled_declared_null(
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Option<bool>> {
    let mut address = address.clone();
    for _ in 0..3 {
        let Some(read) = records
            .get(&address)
            .filter(|read| read.address.kind == "read")
        else {
            return Ok(None);
        };
        let port = _compiled_at(records, _compiled_address(read.get("port")?)?)?;
        let holder = _compiled_at(records, _compiled_address(port.get("owner")?)?)?;
        let source = _compiled_at(records, _compiled_address(port.get("source")?)?)?;
        match (holder.address.kind.as_str(), source.address.kind.as_str()) {
            ("source", _) => {
                // `json.loads(physical)["nullable"] is True`; KeyError, TypeError and
                // ValueError give `None`.
                let Value::Str(physical) = source.get("physical")? else {
                    return Ok(None);
                };
                let loaded = pyvalue::json_read::loads(
                    &pyvalue::PyStr::from(physical.as_str()),
                    &mut pyvalue::json_read::Hooks::default(),
                );
                return Ok(match loaded {
                    Ok(pyvalue::json::Value::Object(pairs)) => pairs
                        .iter()
                        .rev()
                        .find(|(key, _)| {
                            *key == pyvalue::json::Key::Str(pyvalue::PyStr::from("nullable"))
                        })
                        .map(|(_, value)| matches!(value, pyvalue::json::Value::Bool(true))),
                    _ => None,
                });
            }
            ("join", "join_value") => {
                address = _compiled_address(source.get("input")?)?.clone();
            }
            ("row", "read") => address = source.address.clone(),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// py: `_project/project_completed_semantics.py:3013`. The `first` and `last` of the one MySQL
/// aggregate that compiled replay finds in the S13 statement class (`ranked_records`), by
/// address.
pub fn _ranked_values(
    port: &dyn crate::ports::CompletionPort,
    records: &_CompiledRecords,
    entry: &Record,
    family: &str,
) -> _Compiled<std::collections::HashSet<Value>> {
    let aggregate = if family != "mysql" {
        None
    } else {
        port.ranked_records(records, entry, None)?
    };
    let Some(aggregate) = aggregate else {
        return Ok(std::collections::HashSet::new());
    };
    Ok(
        _compiled_tuple(_compiled_at(records, &aggregate)?.get("values")?)?
            .iter()
            .cloned()
            .collect(),
    )
}

/// py: `_project/project_completed_semantics.py:3406`. What `address` holds when it reads a
/// `let:` name of its own statement: the `let:` value, through the stages that carry it on, a
/// GROUP BY key included; `address` itself for a read of an input field, of an aggregate value
/// or of any other record.
pub fn _let_value(records: &_CompiledRecords, address: &Address) -> _Compiled<Address> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&_CompiledRecords, &Address) -> _Compiled<Address>,
    >("semantics._let_value")
    {
        return replaced(records, address);
    }
    if address.kind != "read" {
        return Ok(address.clone());
    }
    let field = |address: &Address, name: &str| -> _Compiled<Address> {
        Ok(_compiled_address(_compiled_at(records, address)?.get(name)?)?.clone())
    };
    let owner = _compiled_at(records, &field(&field(address, "use")?, "consumer")?)?
        .get("owner")?
        .clone();
    let mut address = address.clone();
    while address.kind == "read" {
        let port = _compiled_at(records, &field(&address, "port")?)?;
        let stage = _compiled_address(port.get("owner")?)?;
        if !matches!(stage.kind.as_str(), "row" | "window" | "aggregate")
            || *_compiled_at(records, stage)?.get("owner")? != owner
        {
            break;
        }
        let source = _compiled_address(port.get("source")?)?;
        if source.kind != "read"
            && (stage.kind != "row"
                || !matches!(_compiled_at(records, stage)?.get("stage")?, Value::Str(kind) if kind == "let"))
        {
            break;
        }
        address = source.clone();
    }
    Ok(address)
}

/// py: `_project/project_completed_semantics.py:3430`. Whether `address` reads a computed
/// `let:` value of its own statement, itself or below its operations.
pub fn _reads_a_let_value(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    if address.kind == "operation" {
        for operand in _compiled_tuple(_compiled_at(records, address)?.get("operands")?)? {
            if _reads_a_let_value(records, _compiled_address(operand)?)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    Ok(address.kind == "read" && _let_value(records, address)?.kind != "read")
}

/// py: `_project/project_completed_semantics.py:3444`. The operands of aggregate `function` that
/// compile_query writes over fields alone, so that none reads a computed `let:` value
/// (`_reads_a_let_value`): each input of a conditional count or sum and of a test of the group
/// (PIE-S2102, PIE-S2334).
pub fn _field_operands<'a>(
    port: &dyn crate::ports::CompletionPort,
    function: &str,
    operands: &'a [Value],
) -> &'a [Value] {
    if port.filtered_functions().contains(&function) {
        operands
    } else {
        &[]
    }
}

/// Whether `record` is a conversion to `target`.
fn _converts(record: &Record, target: &str) -> _Compiled<bool> {
    if record.address.kind != "operation" {
        return Ok(false);
    }
    Ok(match _compiled_tuple(record.get("operator")?)? {
        [role, Value::Str(token)] if _is_str(role, "cast") => {
            Conversion::read(token).is_some_and(|found| found.target == target)
        }
        _ => false,
    })
}

/// The reads and constants below `address`, a `let:` value already followed, through these
/// operators and one-argument calls, following each operand's `let:` value; None for any other
/// form (`_source_argument.leaves`).
fn _argument_leaves<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
    unary: &[&str],
    binary: &[&str],
    calls: &[&str],
) -> _Compiled<Option<Vec<&'a Arc<Record>>>> {
    let mut found = Vec::new();
    let forms = [unary, binary, calls];
    let taken = _leaves_below(records, address, forms, &mut found, &mut HashMap::new())?;
    Ok(taken.map(|_| found))
}

/// Adds the leaves below `address` to `found`: whether a read is among them, None for another form.
/// `known` holds the answers, since a chain of `let` values that each read the last twice has a path
/// to the first for each of 2^n readings: an operation adds its leaves once.
fn _leaves_below<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
    forms: [&[&str]; 3],
    found: &mut Vec<&'a Arc<Record>>,
    known: &mut HashMap<Address, Option<bool>>,
) -> _Compiled<Option<bool>> {
    let record = _compiled_at(records, address)?;
    if address.kind != "operation" {
        found.push(record);
        return Ok(Some(address.kind == "read"));
    }
    if let Some(answer) = known.get(address) {
        return Ok(*answer);
    }
    let [unary, binary, calls] = forms;
    let [role, token] = _compiled_tuple(record.get("operator")?)? else {
        return Err(SchemaError::Python("ValueError"));
    };
    let mut operands = Vec::new();
    for operand in _compiled_tuple(record.get("operands")?)? {
        operands.push(_let_value(records, _compiled_address(operand)?)?);
    }
    let among = |tokens: &[&str]| tokens.iter().any(|item| _is_str(token, item));
    let count = operands.len();
    let admitted = _is_str(role, "unary") && count == 1 && among(unary)
        || _is_str(role, "binary")
            && count == 2
            && among(binary)
            // An arithmetic `null` has no type of its own (count's law).
            && (_is_str(token, "and")
                || _is_str(token, "or")
                || operands.iter().all(|operand| operand.kind != "null_literal"))
        || _is_str(role, "scalar_call") && count == 1 && among(calls);
    // In a number argument `Float(...)` holds what its value holds, and `Decimal(...)` of a constant
    // is one, as the semantic law reads them.
    let number = !binary.is_empty();
    let constant = number && _converts(record, "Decimal")?;
    if !admitted && !constant && !(number && _converts(record, "Float")?) {
        return Ok(None);
    }
    let (mut reads, mut missing) = (false, false);
    for operand in &operands {
        match _leaves_below(records, operand, forms, found, known)? {
            Some(read) => reads |= read,
            None => missing = true,
        }
    }
    let answer = (!missing && !(constant && reads)).then_some(reads);
    known.insert(address.clone(), answer);
    Ok(answer)
}

/// Whether each of these leaves of a numeric argument is a read or a numeric constant.
fn _numeric_leaves(records: &_CompiledRecords, leaves: &[&Arc<Record>]) -> _Compiled<bool> {
    use pietto_project_base::_project::project_compiled_schema::ScalarValue;
    for record in leaves {
        let admitted = match record.address.kind.as_str() {
            "read" => true,
            "literal" => match record.get("value")? {
                Value::Scalar(scalar) => {
                    use ScalarValue::{Decimal, Float, Int};
                    matches!(scalar.value, Int(_) | Float(_) | Decimal(_))
                }
                _ => return Err(SchemaError::Python("AttributeError")),
            },
            "parameter_read" => {
                let parameter = _compiled_address(record.get("parameter")?)?;
                let tag = _compiled_at(records, parameter)?.get("tag")?;
                _is_str(tag, "Int") || _is_str(tag, "Float")
            }
            _ => false,
        };
        if !admitted {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The leaves of a value that `count` takes, a field or not among them; None for another form.
fn _counted_leaves<'a>(
    records: &'a _CompiledRecords,
    address: &Address,
) -> _Compiled<Option<Vec<&'a Arc<Record>>>> {
    let found = _argument_leaves(
        records,
        address,
        &["+", "-"],
        &["+", "-", "*", "%", "and", "or"],
        &["lower", "trim", "len"],
    )?;
    let kinds = ["read", "literal", "null_literal", "parameter_read"];
    Ok(found
        .filter(|found| (found.iter()).all(|record| kinds.contains(&record.address.kind.as_str()))))
}

/// The type of a set column, what a conditional over its inputs has, and its declared precision
/// and scale, None beside a computed input; no answer where the inputs have no common type.
fn _set_parameters(
    inputs: &[&Arc<CompiledScalarFact>],
) -> Option<(
    Arc<pietto_semantic::semantic::model::ResolvedType>,
    Option<(i64, i64)>,
)> {
    use pietto_semantic::semantic::decimal_types::{self, DecimalType};
    use pietto_semantic::semantic::model::EffectiveNullability;
    let named = |item: &&&Arc<CompiledScalarFact>, name: &str| {
        let own = &item.value_type.resolved_type;
        own.kind == pietto_semantic::semantic::model::TypeKind::Builtin && own.name == name
    };
    // An operand that is only None has the type of the others.
    let inputs: Vec<_> = (inputs.iter().copied())
        .filter(|item| {
            item.origin != "literal"
                || item.value_type.nullability != EffectiveNullability::Nullable
        })
        .collect();
    let decimal = inputs.iter().find(|item| named(item, "Decimal"));
    let common = &decimal.or(inputs.first())?.value_type.resolved_type;
    let same = (inputs.iter()).all(|item| {
        item.value_type.resolved_type == *common || decimal.is_some() && named(&item, "Int")
    });
    let digits: Option<Vec<_>> = (inputs.iter())
        .map(|item| match item.parameters {
            Some((precision, scale)) => Some(DecimalType { precision, scale }),
            None => named(&item, "Int").then_some(decimal_types::INT),
        })
        .collect();
    let digits = digits.filter(|_| decimal.is_some());
    let digits = digits.map(|digits| decimal_types::branches(&digits).digits);
    same.then(|| {
        (
            Arc::clone(common),
            digits.map(|digits| (digits.precision, digits.scale)),
        )
    })
}

/// The values that a conditional at `address` can be: each branch of it, of one in a branch
/// too, but for None, each `let:` value followed; None for another record.
fn _conditional_values(
    records: &_CompiledRecords,
    address: &Address,
) -> _Compiled<Option<Vec<Address>>> {
    let (mut conditional, mut values) = (false, Vec::new());
    let (mut pending, mut seen) = (vec![address.clone()], HashSet::new());
    while let Some(value) = pending.pop() {
        if !seen.insert(value.clone()) {
            continue;
        }
        if value.kind == "operation" {
            let record = _compiled_at(records, &value)?;
            let [role, _] = _compiled_tuple(record.get("operator")?)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if _is_str(role, "conditional") {
                let [when_true, _, when_false] = _compiled_tuple(record.get("operands")?)? else {
                    return Err(SchemaError::Python("ValueError"));
                };
                for branch in [when_true, when_false] {
                    pending.push(_let_value(records, _compiled_address(branch)?)?);
                }
                conditional = true;
                continue;
            }
        }
        if value.kind != "null_literal" {
            values.push(value);
        }
    }
    Ok(conditional.then_some(values))
}

/// Whether aggregate `function` takes this value of a conditional: a field, a constant or an
/// expression that it takes itself.
fn _conditional_value(
    records: &_CompiledRecords,
    function: &str,
    value: &Address,
) -> _Compiled<bool> {
    if matches!(value.kind.as_str(), "read" | "literal" | "parameter_read") {
        return Ok(true);
    }
    if function == "count" {
        return Ok(_counted_leaves(records, value)?.is_some());
    }
    if function == "count_distinct" {
        let texts = _argument_leaves(records, value, &[], &[], &["lower", "trim"])?;
        if texts.is_some_and(|found| found.iter().all(|record| record.address.kind == "read")) {
            return Ok(true);
        }
    }
    let Some(found) = _argument_leaves(records, value, &["+", "-"], &["+", "-", "*"], &[])? else {
        return Ok(false);
    };
    Ok(_numeric_leaves(records, &found)?
        && (function != "count_distinct"
            || found.iter().all(|record| record.address.kind != "read")))
}

/// Whether the value at `address` reads an input or an `any(...)`, in a part of it or in its tests.
fn _reads_an_input(records: &_CompiledRecords, address: &Address) -> _Compiled<bool> {
    let (mut pending, mut seen) = (vec![address.clone()], HashSet::new());
    while let Some(value) = pending.pop() {
        if value.kind == "read" {
            return Ok(true);
        }
        if !seen.insert(value.clone()) {
            continue;
        }
        if value.kind == "operation" {
            let record = _compiled_at(records, &value)?;
            let [role, _] = _compiled_tuple(record.get("operator")?)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if _is_str(role, "exists") {
                return Ok(true);
            }
            for operand in _compiled_tuple(record.get("operands")?)? {
                pending.push(_let_value(records, _compiled_address(operand)?)?);
            }
        }
    }
    Ok(false)
}

/// A computed extremum needs one ordinary aggregation over an unjoined row.
/// Match its own declaration, so a JOIN in another query or a producer does
/// not affect it. A missing or shared aggregate value supplies no evidence.
fn single_input_values(
    records: &_CompiledRecords,
) -> _Compiled<std::collections::HashSet<&Address>> {
    use std::collections::HashSet;

    let mut joined = HashSet::new();
    for join in records.values().filter(|r| r.address.kind == "join") {
        joined.insert(_compiled_address(join.get("owner")?)?);
    }
    let mut seen = HashSet::new();
    let mut admitted = HashSet::new();
    for aggregate in records.values().filter(|r| r.address.kind == "aggregate") {
        let single = !joined.contains(_compiled_address(aggregate.get("owner")?)?);
        for value in _compiled_tuple(aggregate.get("values")?)? {
            let value = _compiled_address(value)?;
            if seen.insert(value) && single {
                admitted.insert(value);
            } else {
                admitted.remove(value);
            }
        }
    }
    Ok(admitted)
}

/// py: `_project/project_completed_semantics.py:3456`. Whether compile_query admits this
/// aggregate argument: the semantic projection law (`accepts_projection_argument`)
/// restated over the records, without building a source expression (PL.48 (1)).
pub fn _source_argument(
    records: &_CompiledRecords,
    function: &str,
    argument: &CompiledScalarFact,
    single_input: bool,
) -> _Compiled<bool> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&_CompiledRecords, &str, &CompiledScalarFact) -> _Compiled<bool>,
    >("semantics._source_argument")
    {
        return replaced(records, function, argument);
    }
    use pietto_semantic::semantic::aggregates::{
        CONDITIONAL_AGGREGATE_NAMES, FLOAT_STATISTIC_AGGREGATE_NAMES, is_supported_count_argument,
        is_supported_extrema_argument, is_supported_semantic_aggregate_argument,
        is_supported_sum_argument,
    };
    use pietto_semantic::semantic::model::TypeKind;
    let builtin = |names: &[&str]| {
        let resolved = &argument.value_type.resolved_type;
        resolved.kind == TypeKind::Builtin && names.contains(&resolved.name.as_str())
    };
    let mut address = (*argument.address).clone();
    if !matches!(function, "min" | "max") {
        address = _let_value(records, &address)?;
    }
    if address.kind == "read" {
        return Ok(true);
    }
    let reads = |record: &&Arc<Record>| record.address.kind == "read";
    if CONDITIONAL_AGGREGATE_NAMES.contains(&function)
        && let Some(values) = _conditional_values(records, &address)?
    {
        for value in &values {
            if !_conditional_value(records, function, value)? {
                return Ok(false);
            }
        }
        return Ok(_reads_an_input(records, &address)?
            && is_supported_semantic_aggregate_argument(function, &argument.value_type));
    }
    let statistic = FLOAT_STATISTIC_AGGREGATE_NAMES.contains(&function);
    match function {
        "min" | "max" if !single_input || address.kind != "operation" => Ok(false),
        // A statistic computes no number argument but `Float(...)`.
        _ if statistic && !_converts(_compiled_at(records, &address)?, "Float")? => Ok(false),
        _ if statistic || matches!(function, "sum" | "avg" | "min" | "max") => {
            let found = _argument_leaves(records, &address, &["+", "-"], &["+", "-", "*"], &[])?;
            let Some(found) = found.filter(|found| found.iter().any(reads)) else {
                return Ok(false);
            };
            let supported = match function {
                "min" | "max" => is_supported_extrema_argument,
                _ => is_supported_sum_argument,
            };
            if !supported(&argument.value_type) {
                return Ok(false);
            }
            _numeric_leaves(records, &found)
        }
        "count" => {
            let found = _counted_leaves(records, &address)?;
            Ok(found.is_some_and(|found| found.iter().any(reads))
                && is_supported_count_argument(&argument.value_type))
        }
        "count_distinct" => {
            let found = _argument_leaves(records, &address, &[], &[], &["lower", "trim"])?;
            Ok(builtin(&["Text"]) && found.is_some_and(|found| found.first().is_some_and(reads)))
        }
        _ => Ok(function == "string_agg" && builtin(&["Text"])),
    }
}

/// py: `_project/project_completed_semantics.py:3548`. The result type of one compiled aggregate
/// value: a `first` or `last` of an aggregation without GROUP BY may read an empty input, which
/// gives None; None when its aggregation's mode is not one of the two.
pub fn _ordered_value_type(
    records: &_CompiledRecords,
    record: &Record,
    typed: Option<Arc<pietto_semantic::semantic::model::ValueType>>,
) -> _Compiled<Option<Arc<pietto_semantic::semantic::model::ValueType>>> {
    let Some(typed) = typed else {
        return Ok(None);
    };
    let function = record.get("function")?;
    if !_is_str(function, "first") && !_is_str(function, "last") {
        return Ok(Some(typed));
    }
    let mut modes: Vec<&Value> = Vec::new();
    let mut total = false;
    for parent in records.of("aggregate") {
        if _compiled_tuple(parent.get("values")?)?
            .iter()
            .any(|value| value.address() == Some(&record.address))
        {
            let mode = parent.get("mode")?;
            if !modes.contains(&mode) {
                modes.push(mode);
            }
            // The set of no key has its row also without a row of the input.
            let sets = compiled_grouping_sets(records, &parent.address)?;
            total |= sets.iter().any(Vec::is_empty);
        }
    }
    let grouped = match modes[..] {
        [mode] if _is_str(mode, "grouped") => !total,
        [mode] if _is_str(mode, "global") => false,
        _ => return Ok(None),
    };
    Ok(Some(
        pietto_semantic::semantic::aggregates::ordered_value_result(&typed, grouped),
    ))
}

/// The role of a LIMIT's or a frame offset's parameter: a signed 64-bit count from 0.
const SIGNED64: &str = "signed64";

/// The parameter reads that are a LIMIT or a frame offset.
fn _signed64_reads(records: &_CompiledRecords) -> _Compiled<Vec<Address>> {
    let mut found = Vec::new();
    let mut keep = |value: &Value| {
        found.extend(
            value
                .address()
                .filter(|a| a.kind == "parameter_read")
                .cloned(),
        );
    };
    for record in records.values() {
        match record.address.kind.as_str() {
            "result" => keep(record.get("limit_literal")?),
            "window_spec" => {
                let frame = record.get("frame")?.tuple().unwrap_or_default();
                for bound in frame.iter().filter_map(Value::tuple) {
                    bound.iter().for_each(&mut keep);
                }
            }
            _ => {}
        }
    }
    Ok(found)
}

/// The scalar record kinds a compiled fact derives (py 3755).
const _SCALAR_KINDS: &[&str] = &[
    "field",
    "port",
    "read",
    "literal",
    "null_literal",
    "parameter_read",
    "operation",
    "aggregate_value",
    "window_value",
    "set_value",
    "join_value",
];

/// Each MySQL operation or read represents one expression occurrence. Repeated
/// reads of a column or a let share the port but have separate read records.
/// Count only inputs to evaluation, never port, block-use or requirement
/// metadata that points back to that occurrence. Report operation and read
/// uniqueness separately so existing argument diagnostics precede read reuse.
fn mysql_unique_expression_sites(
    family: &str,
    records: &_CompiledRecords,
) -> _Compiled<(bool, bool)> {
    if family != "mysql" {
        return Ok((true, true));
    }
    let mut unique_reads = true;
    let mut seen = std::collections::HashSet::new();
    for record in records.values() {
        // The expression roots checked by compiled verification, plus each
        // operation's immediate inputs. Do not traverse shared upstream units.
        let fields: &[&str] = match record.address.kind.as_str() {
            "row" => &["values", "predicate"],
            "join" => &["predicate"],
            "aggregate_value" => &["arguments"],
            "aggregate_order" => &["value"],
            "operation" => &["operands"],
            _ => continue,
        };
        for field in fields {
            let value = record.get(field)?;
            for input in value.tuple().unwrap_or_else(|| std::slice::from_ref(value)) {
                if let Some(address) = input.address()
                    && matches!(address.kind.as_str(), "operation" | "read")
                    && !seen.insert(address)
                {
                    if address.kind == "operation" {
                        return Ok((false, unique_reads));
                    }
                    unique_reads = false;
                }
            }
        }
    }
    Ok((true, unique_reads))
}

/// `records[value]` for a record value: a KeyError unless it is the address of a record.
fn _compiled_at_value<'a>(
    records: &'a _CompiledRecords,
    value: &Value,
) -> _Compiled<&'a Arc<Record>> {
    _compiled_get(records, value).ok_or(SchemaError::Python("KeyError"))
}

/// Whether a port shows a key of GROUP BY or of DISTINCT.
fn _shows_key(records: &_CompiledRecords, port: &Record) -> _Compiled<bool> {
    let owner = _compiled_at_value(records, port.get("owner")?)?;
    Ok(match owner.address.kind.as_str() {
        "aggregate" => port.get("source")?.kind()? == "read",
        "result" => matches!(owner.get("distinct")?, Value::Bool(true)),
        _ => false,
    })
}

/// Whether a port shows a key of GROUP BY that a grouping set of its aggregation leaves out.
fn _totals_key(records: &_CompiledRecords, port: &Record) -> _Compiled<bool> {
    let owner = _compiled_address(port.get("owner")?)?;
    if owner.kind != "aggregate" || port.get("source")?.kind()? != "read" {
        return Ok(false);
    }
    let sets = compiled_grouping_sets(records, owner)?;
    let place = port.get("ordinal")?;
    let of =
        |key: &usize| matches!(place, Value::Int(place) if usize::try_from(*place) == Ok(*key));
    Ok(sets.iter().any(|set| !set.iter().any(of)))
}

/// The type of a key that a grouping set totals: None in the rows that total it, whatever its input
/// holds.
fn _or_none(
    typed: &pietto_semantic::semantic::model::ValueType,
    realized: Option<Arc<crate::ports::Realization>>,
) -> (
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<Arc<crate::ports::Realization>>,
) {
    let typed = pietto_semantic::semantic::model::ValueType {
        nullability: pietto_semantic::semantic::model::EffectiveNullability::Nullable,
        ..typed.clone()
    };
    let realized = realized.map(|key| {
        let mut key = (*key).clone();
        key.nullable = crate::py::BoolOrStr::Bool(true);
        Arc::new(key)
    });
    (Arc::new(typed), realized)
}

/// A record value read as a str (a TypeError otherwise).
fn _compiled_str(value: &Value) -> _Compiled<&str> {
    match value {
        Value::Str(text) => Ok(text),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// `facts[address]`: a KeyError when no fact is derived there yet.
fn _fact<'a>(
    facts: &'a std::collections::HashMap<Address, Arc<CompiledScalarFact>>,
    address: &Address,
) -> _Compiled<&'a Arc<CompiledScalarFact>> {
    facts.get(address).ok_or(SchemaError::Python("KeyError"))
}

/// A fact's realization (`fact.realization`, read as one): an AttributeError on None.
fn _realization_of(fact: &CompiledScalarFact) -> _Compiled<&crate::ports::Realization> {
    fact.realization
        .as_deref()
        .ok_or(SchemaError::Python("AttributeError"))
}

/// `expressions.resolved_comparison_value_type(left, right)`, the module function Python's
/// derivation and verifier look up at call time (a `forge-hooks` stand-in when a test set one).
fn _comparison_value_type(
    left: &pietto_semantic::semantic::model::ValueType,
    right: &pietto_semantic::semantic::model::ValueType,
) -> (
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<&'static str>,
) {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &pietto_semantic::semantic::model::ValueType,
            &pietto_semantic::semantic::model::ValueType,
        ) -> (
            Arc<pietto_semantic::semantic::model::ValueType>,
            Option<&'static str>,
        ),
    >("expressions.resolved_comparison_value_type")
    {
        return replaced(left, right);
    }
    pietto_semantic::semantic::expressions::resolved_comparison_value_type(
        &Ast::new(),
        left,
        right,
        None,
        None,
    )
}

/// `ValueType(ResolvedType(name, kind), nullability)`.
fn _value_type(
    name: &str,
    kind: pietto_semantic::semantic::model::TypeKind,
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    use pietto_semantic::semantic::model::{ResolvedType, ValueType, ValueTypeKind};
    Arc::new(ValueType {
        resolved_type: Arc::new(ResolvedType {
            name: name.to_owned(),
            kind,
            definition: None,
        }),
        nullability,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// `ValueType(resolved_type, nullability)`.
fn _retyped(
    resolved_type: &Arc<pietto_semantic::semantic::model::ResolvedType>,
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> Arc<pietto_semantic::semantic::model::ValueType> {
    Arc::new(pietto_semantic::semantic::model::ValueType {
        resolved_type: Arc::clone(resolved_type),
        nullability,
        kind: pietto_semantic::semantic::model::ValueTypeKind::Known,
        digits: Default::default(),
    })
}

/// `("non_null", "unknown", "nullable").index(nullability.value)`.
fn _nullability_rank(nullability: pietto_semantic::semantic::model::EffectiveNullability) -> u8 {
    use pietto_semantic::semantic::model::EffectiveNullability as N;
    match nullability {
        N::NonNull => 0,
        N::Unknown => 1,
        N::Nullable => 2,
    }
}

/// `max(nullabilities, key=_nullability_rank)`: a ValueError when there is none.
fn _widest<I>(nullabilities: I) -> _Compiled<pietto_semantic::semantic::model::EffectiveNullability>
where
    I: IntoIterator<Item = pietto_semantic::semantic::model::EffectiveNullability>,
{
    let mut widest = None;
    for nullability in nullabilities {
        if widest.is_none_or(|current| _nullability_rank(nullability) > _nullability_rank(current))
        {
            widest = Some(nullability);
        }
    }
    widest.ok_or(SchemaError::Python("ValueError"))
}

/// The `declared(value)` of `derive_compiled_semantics`: a record's `(tag, nullability)` pair.
fn _declared(value: &Value) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>> {
    use pietto_semantic::semantic::model::EffectiveNullability;
    const TAGS: &[&str] = &[
        "Int",
        "Bool",
        "Float",
        "Text",
        "Decimal",
        "Date",
        "Timestamp",
        "Duration",
        "Instant",
        "UUID",
        "Bytes",
        "Json",
    ];
    if let Some([Value::Str(tag), Value::Str(nullability)]) = value.tuple()
        && (TAGS.contains(&tag.as_str()) || tag == ENUM)
        && let Some(nullability) = EffectiveNullability::ALL
            .iter()
            .find(|item| item.value() == nullability)
    {
        return Ok(_civil_type(tag, *nullability));
    }
    _compiled_fail("COMPILED_LOGICAL_TYPE")
}

/// `json.loads(value)` of a record value: a TypeError for a non-str, a ValueError when it does
/// not parse.
fn _json_loads(value: &Value) -> _Compiled<pyvalue::json::Value> {
    let Value::Str(text) = value else {
        return Err(SchemaError::Python("TypeError"));
    };
    pyvalue::json_read::loads(
        &pyvalue::PyStr::from(text.as_str()),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .map_err(|_| SchemaError::Python("ValueError"))
}

/// `described[key]` of a loaded JSON dict (a TypeError for another value, a KeyError when absent).
fn _json_item<'a>(
    described: &'a pyvalue::json::Value,
    key: &str,
) -> _Compiled<&'a pyvalue::json::Value> {
    let pyvalue::json::Value::Object(pairs) = described else {
        return Err(SchemaError::Python("TypeError"));
    };
    pairs
        .iter()
        .rev()
        .find(|(item, _)| *item == pyvalue::json::Key::Str(pyvalue::PyStr::from(key)))
        .map(|(_, value)| value)
        .ok_or(SchemaError::Python("KeyError"))
}

/// A loaded JSON dict as a `Realization`'s `storage` or `domain` dict.
fn _realization_dict(value: &pyvalue::json::Value) -> _Compiled<crate::ports::RealizationDict> {
    // shortcut: a realization's dicts are typed str -> JSON; another shape (which Python would
    // carry until a reader trips on it) is a TypeError here.
    let pyvalue::json::Value::Object(pairs) = value else {
        return Err(SchemaError::Python("TypeError"));
    };
    pairs
        .iter()
        .map(|(key, item)| match key {
            pyvalue::json::Key::Str(text) => text
                .as_str()
                .map(|text| (text.to_owned(), item.clone()))
                .ok_or(SchemaError::Python("TypeError")),
            _ => Err(SchemaError::Python("TypeError")),
        })
        .collect()
}

/// The value of a field that no other value of the records gives. A Text of VALUES comes from no
/// column, as a literal elsewhere.
fn _source_value(
    port: &dyn crate::ports::CompletionPort,
    field: &Record,
    name: &str,
    described: &pyvalue::json::Value,
) -> _Compiled<Option<Arc<crate::ports::Realization>>> {
    let described = Arc::new(_described_realization(name, described, None)?);
    let mut value = port.source_realization(&described);
    if field.get("source")?.kind()? != "source"
        && let Some(value) = &mut value
    {
        Arc::make_mut(value).origins.clear();
    }
    Ok(value)
}

/// `physical.Realization(tag, d["storage"], d["nullable"], d["domain"], proven)` of a loaded
/// `{storage, nullable, domain}` dict.
fn _described_realization(
    tag: &str,
    described: &pyvalue::json::Value,
    proven: Option<(i64, i64)>,
) -> _Compiled<crate::ports::Realization> {
    let storage = _realization_dict(_json_item(described, "storage")?)?;
    let nullable = match _json_item(described, "nullable")? {
        pyvalue::json::Value::Bool(flag) => crate::py::BoolOrStr::Bool(*flag),
        pyvalue::json::Value::Str(text) => crate::py::BoolOrStr::Str(
            text.as_str()
                .ok_or(SchemaError::Python("TypeError"))?
                .to_owned(),
        ),
        _ => return Err(SchemaError::Python("TypeError")),
    };
    let domain = _realization_dict(_json_item(described, "domain")?)?;
    Ok(crate::ports::Realization::new(
        tag, storage, nullable, domain, proven,
    ))
}

/// `canonical(value)` (a ValueError for a non-finite float).
fn _canonical(value: &pyvalue::json::Value) -> _Compiled<Vec<u8>> {
    pyvalue::json::dumps_canonical(value).map_err(|_| SchemaError::Python("ValueError"))
}

/// Whether a field of a collected list, which the compiled records describe, is `value`. The field
/// has the range and the width of the template, a value that `varies` those of its binding.
pub fn is_described(value: &crate::ports::Realization, described: &Value) -> _Compiled<bool> {
    let described = _json_loads(described)?;
    let mut held = value.clone();
    if value.varies {
        let mut domain = _realization_dict(_json_item(&described, "domain")?)?;
        for key in ["min", "max", "max_characters"] {
            if let (Some(own), Some(range)) = (held.domain.get_mut(key), domain.swap_remove(key)) {
                *own = range;
            }
        }
    }
    Ok(_canonical(&described)? == _canonical(&_realization_json(&held))?)
}

/// `{"storage": .., "nullable": .., "domain": ..}` of a realization, as JSON.
fn _realization_json(realization: &crate::ports::Realization) -> pyvalue::json::Value {
    use pyvalue::json::{Key, Value as J};
    let dict = |items: &crate::ports::RealizationDict| {
        J::Object(
            items
                .iter()
                .map(|(key, value)| (Key::Str(pyvalue::PyStr::from(key.as_str())), value.clone()))
                .collect(),
        )
    };
    let nullable = match &realization.nullable {
        crate::py::BoolOrStr::Bool(flag) => J::Bool(*flag),
        crate::py::BoolOrStr::Str(text) => J::Str(pyvalue::PyStr::from(text.as_str())),
    };
    J::Object(vec![
        (
            Key::Str(pyvalue::PyStr::from("storage")),
            dict(&realization.storage),
        ),
        (Key::Str(pyvalue::PyStr::from("nullable")), nullable),
        (
            Key::Str(pyvalue::PyStr::from("domain")),
            dict(&realization.domain),
        ),
    ])
}

/// A record `Scalar`'s Python value.
pub fn _scalar_value(
    scalar: &pietto_project_base::_project::project_compiled_schema::Scalar,
) -> crate::ports::PyValue {
    use crate::ports::PyValue;
    use pietto_ast::ast_nodes::{Date, DateTime, LiteralValue};
    use pietto_project_base::_project::project_compiled_schema::ScalarValue;
    match &scalar.value {
        ScalarValue::Str(text) if scalar.tag == "Date" => {
            Date::from_isoformat(text).map_or(PyValue::None, |d| (&LiteralValue::Date(d)).into())
        }
        ScalarValue::Str(text) if scalar.tag == "Timestamp" => DateTime::from_isoformat(text)
            .map_or(PyValue::None, |t| (&LiteralValue::DateTime(t)).into()),
        ScalarValue::Bool(flag) => PyValue::Bool(*flag),
        ScalarValue::Int(number) => PyValue::Int(pyvalue::PyInt::from(*number)),
        ScalarValue::Float(number) => PyValue::Float(*number),
        ScalarValue::Decimal(number) => {
            PyValue::Decimal(crate::ports::DecimalValue::Finite(number.clone()))
        }
        ScalarValue::Str(text) => PyValue::Str(pyvalue::PyStr::from(text.as_str())),
    }
}

/// A literal value as the AST's literal (`resolved_literal_value_type` reads its type); a
/// compiled literal holds only a `Scalar`'s bool, int, float, Decimal, str, date or naive
/// datetime (`value_valid` admits no other), so any other value reads as unknown, as Python's
/// does.
fn _literal_value(value: &crate::ports::PyValue) -> pietto_ast::ast_nodes::LiteralValue {
    use crate::ports::PyValue;
    use pietto_ast::ast_nodes::LiteralValue;
    match value {
        PyValue::Bool(flag) => LiteralValue::Bool(*flag),
        PyValue::Int(number) => LiteralValue::Int(number.clone()),
        PyValue::Float(number) => LiteralValue::Float(*number),
        PyValue::Decimal(crate::ports::DecimalValue::Finite(number)) => {
            LiteralValue::Decimal(number.clone().into())
        }
        PyValue::Str(text) => LiteralValue::Str(text.as_str().unwrap_or_default().into()),
        PyValue::Date(date) => ast_date(date).map_or(LiteralValue::None, LiteralValue::Date),
        PyValue::Datetime(stamp) if stamp.utcoffset.is_none() => ast_date(&stamp.date)
            .and_then(|date| {
                Some(pietto_ast::ast_nodes::DateTime {
                    date,
                    hour: stamp.hour.try_into().ok()?,
                    minute: stamp.minute.try_into().ok()?,
                    second: stamp.second.try_into().ok()?,
                    microsecond: stamp.microsecond,
                })
            })
            .map_or(LiteralValue::None, LiteralValue::DateTime),
        _ => LiteralValue::None,
    }
}

fn ast_date(date: &crate::ports::Date) -> Option<pietto_ast::ast_nodes::Date> {
    pietto_ast::ast_nodes::Date::new(
        date.year.try_into().ok()?,
        date.month.try_into().ok()?,
        date.day.try_into().ok()?,
    )
}

/// The class of one operand of a Decimal operation or of `Decimal(...)`, from its fact.
fn _operand_origin(
    port: &dyn crate::ports::CompletionPort,
    family: &str,
    records: &_CompiledRecords,
    address: &Address,
    item: &CompiledScalarFact,
) -> _Compiled<Option<&'static str>> {
    let sql = matches!(family, "postgres" | "mysql");
    let kind = item.address.kind.as_str();
    let computed = sql && ["read", "port", "operation"].contains(&kind);
    let realized = |test: &dyn Fn(&Arc<crate::ports::Realization>) -> bool| {
        item.realization.as_ref().is_some_and(test)
    };
    Ok(
        match (item.value_type.resolved_type.name.as_str(), &*item.origin) {
            ("Decimal", "field") => Some("decimal_column"),
            ("Decimal", _)
                if (computed || sql && kind == "literal")
                    && realized(&|found| port._decimal_parameters(family, found).is_some()) =>
            {
                Some("decimal")
            }
            ("Decimal", "parameter") => Some("decimal_parameter"),
            ("Int", "literal")
                if matches!(item.value, crate::ports::PyValue::Int(_))
                    && _compiled_written_literal(records, address)? =>
            {
                Some("int_literal")
            }
            ("Int", "field") => Some("int"),
            ("Int", _)
                if computed && realized(&|found| port.proven_int_bounds(found).is_some()) =>
            {
                Some("int")
            }
            ("Int", "parameter") => Some("int_parameter"),
            _ => None,
        },
    )
}

/// An int value within i64, or None.
fn _int64(value: &crate::ports::PyValue) -> Option<i64> {
    match value {
        crate::ports::PyValue::Int(number) => number.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// The type of the literal of `record`, `value` in place of `original`: one that the plan notes as a
/// read of an `Int` constant in a Decimal operation counts as any `Int`, and a Decimal has the digits
/// that its source writes, whatever value is bound to it.
fn _literal_type(
    records: &_CompiledRecords,
    record: &Record,
    original: &pietto_project_base::_project::project_compiled_schema::Scalar,
    value: &crate::ports::PyValue,
) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>> {
    use pietto_semantic::semantic::decimal_types::{Digits, INT};
    use pietto_semantic::semantic::expressions::{_with_digits, resolved_literal_value_type};
    let typed = if original.tag == "Decimal" {
        resolved_literal_value_type(&_literal_value(&_scalar_value(original)))
    } else {
        resolved_literal_value_type(&_literal_value(value))
    };
    let site = _compiled_at_value(records, record.get("site")?)?;
    if *site.get("reason")? != Value::str("declared_constant_type") {
        return Ok(typed);
    }
    if typed.resolved_type.name != "Int" {
        return _compiled_fail("COMPILED_LITERAL");
    }
    Ok(_with_digits(typed, Digits(Some(INT), false)))
}

/// The type (precision, scale) of a Decimal slot that is part of a value, from the digits that its
/// source writes; None for one that a comparison reads and for another tag.
pub fn compiled_slot_digits(
    records: &_CompiledRecords,
    slot: &Record,
) -> _Compiled<Option<(i64, i64)>> {
    if *slot.get("tag")? != Value::str("Decimal") {
        return Ok(None);
    }
    let site = _compiled_at_value(records, slot.get("site")?)?;
    let ancestry = match site.get("ancestry")? {
        Value::Tuple(ancestry) => ancestry.as_slice(),
        _ => &[],
    };
    let reader = (ancestry.iter().rev())
        .filter_map(|around| match around {
            Value::Tuple(around) => around.first(),
            _ => None,
        })
        .find(|kind| !_is_str(kind, "unary"));
    let comparisons = ["comparison", "between", "membership"];
    if reader.is_some_and(|kind| comparisons.iter().any(|name| _is_str(kind, name))) {
        return Ok(None);
    }
    let literal = _compiled_at_value(records, slot.get("literal")?)?;
    let Value::Scalar(original) = literal.get("value")? else {
        return _compiled_fail("COMPILED_LITERAL");
    };
    let typed = pietto_semantic::semantic::expressions::resolved_literal_value_type(
        &_literal_value(&_scalar_value(original)),
    );
    match typed.digits.0 {
        Some(digits) => Ok(Some((digits.precision, digits.scale))),
        None => _compiled_fail("COMPILED_LITERAL"),
    }
}

/// The type (precision, scale) of each Decimal slot of `slots`, by its literal.
fn _slot_digits(
    records: &_CompiledRecords,
    slots: &[&Arc<Record>],
) -> _Compiled<IndexMap<Value, (i64, i64)>> {
    use pietto_semantic::semantic::decimal_types::COMPARED;
    let mut digits = IndexMap::new();
    for slot in slots {
        if *slot.get("tag")? == Value::str("Decimal") {
            let typed = compiled_slot_digits(records, slot)?;
            let held = typed.unwrap_or((COMPARED.precision, COMPARED.scale));
            digits.insert(slot.get("literal")?.clone(), held);
        }
    }
    Ok(digits)
}

/// The type (precision, scale) of a literal that is a Decimal: its slot's, else that of its digits.
fn _literal_digits(
    slots: &IndexMap<Value, (i64, i64)>,
    literal: &Address,
    typed: &pietto_semantic::semantic::model::ValueType,
) -> Option<(i64, i64)> {
    let digits = typed
        .digits
        .0
        .map(|digits| (digits.precision, digits.scale));
    slots
        .get(&Value::Address(literal.clone()))
        .copied()
        .or(digits)
}

/// The proven range of a literal of the type `typed`: its value, or any `Int`.
fn _literal_range(
    tag: &str,
    typed: &pietto_semantic::semantic::model::ValueType,
    value: &crate::ports::PyValue,
) -> Option<(i64, i64)> {
    let value = _int64(value).filter(|_| tag == "Int")?;
    let any = pietto_semantic::semantic::expressions::counts_as_any_int(typed, &value.to_string());
    Some(if any {
        (i64::MIN, i64::MAX)
    } else {
        (value, value)
    })
}

/// `-value` (`token == "-"`) or `+value` of an int, float or Decimal; None for another value.
fn _signed(value: &crate::ports::PyValue, token: &str) -> Option<crate::ports::PyValue> {
    use crate::ports::{DecimalValue, PyValue};
    match value {
        PyValue::Int(number) if token == "-" => {
            let text = number.decimal_unlimited();
            let (negative, digits) = match text.strip_prefix('-') {
                Some(digits) => (false, digits),
                None => (true, text.as_str()),
            };
            pyvalue::PyInt::from_decimal(negative, digits).map(PyValue::Int)
        }
        PyValue::Float(number) if token == "-" => Some(PyValue::Float(-number)),
        PyValue::Decimal(DecimalValue::Finite(number)) if token == "-" => {
            Some(PyValue::Decimal(DecimalValue::Finite(number.negated())))
        }
        PyValue::Int(_) | PyValue::Float(_) | PyValue::Decimal(DecimalValue::Finite(_)) => {
            Some(value.clone())
        }
        _ => None,
    }
}

/// The dependencies of one scalar record (py 3705): the raw tuple (None: not a tuple).
fn _value_dependencies(
    records: &_CompiledRecords,
    record: &Record,
) -> _Compiled<Option<Vec<Value>>> {
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, scalar_read_port, unnest_field_source,
    };
    let kind = record.address.kind.as_str();
    let raw = |value: &Value| value.tuple().map(<[Value]>::to_vec);
    let address = |value: &Address| Value::Address(value.clone());
    if kind == "field" {
        return Ok(Some(
            unnest_field_source(records, record)?
                .iter()
                .map(address)
                .collect(),
        ));
    }
    if kind == "operation"
        && record
            .get("operator")?
            .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
    {
        // A Collect reads its let's whole terminal result unit (S09).
        if _truthy(record.get("operands")?) {
            return _compiled_fail("COMPILED_BLOCK_READ");
        }
        let operation = Value::Address(record.address.clone());
        return Ok(Some(
            compiled_collected_ports(records, &operation)?
                .iter()
                .map(address)
                .collect(),
        ));
    }
    if kind == "operation" && record.get("operator")?.is_pair("scalar", "scalar") {
        // A scalar read reads the one producer output its block use names.
        let port = scalar_read_port(records, &Value::Address(record.address.clone()))?;
        return match port {
            Some(port) if !_truthy(record.get("operands")?) => Ok(Some(vec![Value::Address(port)])),
            _ => _compiled_fail("COMPILED_BLOCK_READ"),
        };
    }
    match kind {
        "operation" => return Ok(raw(record.get("operands")?)),
        "aggregate_value" => return Ok(raw(record.get("arguments")?)),
        "set_value" => return Ok(raw(record.get("inputs")?)),
        _ => {}
    }
    if kind == "join_value"
        || kind == "port"
            && record.get("owner")?.kind()? == "join"
            && record.get("source")?.kind()? == "port"
    {
        let join = _compiled_at_value(records, record.get("owner")?)?;
        let mut children = vec![
            record
                .get(if kind == "join_value" {
                    "input"
                } else {
                    "source"
                })?
                .clone(),
        ];
        for equality in _compiled_tuple(join.get("equalities")?)? {
            let equality = _compiled_at_value(records, equality)?;
            children.push(equality.get("left")?.clone());
            children.push(equality.get("right")?.clone());
        }
        let predicate = join.get("predicate")?;
        if !predicate.is_none() {
            children.push(predicate.clone());
        }
        return Ok(Some(children));
    }
    if kind == "window_value" {
        let spec = _compiled_at_value(records, record.get("specification")?)?;
        let mut children = _compiled_tuple(record.get("inputs")?)?.to_vec();
        for argument in _compiled_tuple(record.get("arguments")?)? {
            let [_, read] = _compiled_tuple(argument)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            children.push(read.clone());
        }
        children.extend(_compiled_tuple(spec.get("partition")?)?.iter().cloned());
        for item in _compiled_tuple(spec.get("ordering")?)? {
            let [read, _, _] = _compiled_tuple(item)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            children.push(read.clone());
        }
        return Ok(Some(children));
    }
    Ok(Some(match kind {
        "port" => vec![record.get("source")?.clone()],
        "read" => vec![record.get("port")?.clone()],
        _ => Vec::new(),
    }))
}

/// What each NULL literal takes its type from: the operations that hold it, with its place in each,
/// and the windows whose default it is, with the place of the value that the window reads.
type _NullParents<'a> = std::collections::HashMap<Address, Vec<(&'a Arc<Record>, usize)>>;

fn _null_parents(records: &_CompiledRecords) -> _Compiled<_NullParents<'_>> {
    let mut parents = _NullParents::new();
    for record in records.values() {
        let mut add = |null: &Value, position| -> _Compiled<()> {
            let null = _compiled_address(null)?.clone();
            parents.entry(null).or_default().push((record, position));
            Ok(())
        };
        if record.address.kind == "operation" {
            for (position, operand) in _compiled_tuple(record.get("operands")?)?.iter().enumerate()
            {
                if operand.kind()? == "null_literal" {
                    add(operand, position)?;
                }
            }
        } else if record.address.kind == "window_value" {
            let arguments = _compiled_tuple(record.get("arguments")?)?;
            let place = |wanted: &str| {
                arguments.iter().position(
                    |argument| matches!(argument.tuple(), Some([role, _]) if _is_str(role, wanted)),
                )
            };
            if let (Some(value), Some(default)) = (place("value"), place("default"))
                && let [_, default] = _compiled_tuple(&arguments[default])?
                && default.kind()? == "null_literal"
            {
                add(default, value)?;
            }
        }
    }
    Ok(parents)
}

/// The NULL literals that no value reads. A HAVING over an output has a site of its own for each
/// literal of that output, beside the one that the output's value holds.
fn _unread_nulls(
    records: &_CompiledRecords,
    parents: &_NullParents<'_>,
) -> _Compiled<std::collections::HashSet<Address>> {
    let mut unread = std::collections::HashSet::new();
    for address in records.keys() {
        if address.kind == "null_literal"
            && !parents.contains_key(address)
            && (records.with("port", "source", &Value::Address((**address).clone()))?).is_empty()
        {
            unread.insert((**address).clone());
        }
    }
    Ok(unread)
}

/// Why the literal of a NULL with these parents stays in the text: a window's argument is no slot.
fn _null_reason(parents: &[(&Arc<Record>, usize)]) -> &'static str {
    if (parents.iter()).any(|(parent, _)| parent.address.kind == "window_value") {
        "specialized_or_structural_context"
    } else {
        "contextual_typed_null"
    }
}

/// `_value_dependencies` checked (py 3790): each a scalar record's address; None when not.
fn _value_children(
    records: &_CompiledRecords,
    record: &Record,
) -> _Compiled<Option<Vec<Arc<Address>>>> {
    let Some(children) = _value_dependencies(records, record)? else {
        return Ok(None);
    };
    Ok(children
        .iter()
        .map(|child| {
            child
                .address()
                .and_then(|address| records.get_key_value(address))
                .filter(|(address, _)| _SCALAR_KINDS.contains(&address.kind.as_str()))
                .map(|(address, _)| Arc::clone(address))
        })
        .collect())
}

/// The characters of each MySQL `concat` and `replace` in the query itself, whose CASTs are those of
/// each binding of it; None for the query itself and for another target.
fn _written_texts<'a>(
    port: &dyn crate::ports::CompletionPort,
    root: &'a Arc<crate::_project::model::CompiledProjectInput>,
    family: &str,
    slots: &[&Arc<Record>],
    values: &[crate::ports::PyValue],
    parameters: Option<&[crate::ports::PyValue]>,
) -> _Compiled<Option<&'a HashMap<Address, i128>>> {
    if family != "mysql" {
        return Ok(None);
    }
    let mut own = Vec::with_capacity(slots.len());
    let mut binding = parameters.is_some();
    for (slot, value) in slots.iter().zip(values) {
        let literal = _compiled_at_value(&root.records, slot.get("literal")?)?;
        let Value::Scalar(original) = literal.get("value")? else {
            return _compiled_fail("COMPILED_LITERAL");
        };
        let original = _scalar_value(original);
        binding |= !port.same_value(&original, value)?;
        own.push(original);
    }
    if binding && root.texts.get().is_none() {
        derive_compiled_semantics(port, root, &own, None)?;
    }
    Ok(root.texts.get().filter(|_| binding))
}

/// The `(type, problem)` of a scalar call over its arguments' value types (the `scalar_call`
/// typing that `derive_compiled_semantics` and `verify_compiled_semantics` share).
fn _scalar_call_type(
    token: &str,
    arguments: &[Arc<pietto_semantic::semantic::model::ValueType>],
) -> _Compiled<(
    Arc<pietto_semantic::semantic::model::ValueType>,
    Option<String>,
)> {
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
    let n = arguments.len();
    let comparison = |left: &pietto_semantic::semantic::model::ValueType,
                      right: &pietto_semantic::semantic::model::ValueType| {
        _comparison_value_type(left, right)
    };
    let bool_type = |nullability| _value_type("Bool", TypeKind::Builtin, nullability);
    let mut error: Option<String> = None;
    let result;
    if token == "now" {
        // The UTC statement snapshot, never None.
        if n > 0 {
            error = Some("scalar call signature".to_owned());
        }
        result = _value_type(
            "Timestamp",
            TypeKind::Builtin,
            EffectiveNullability::NonNull,
        );
    } else if token == "same_value" {
        // NULL-safe equality of `==` operands is never NULL.
        error = if n == 2 {
            comparison(&arguments[0], &arguments[1])
                .1
                .map(str::to_owned)
        } else {
            Some("same_value operands".to_owned())
        };
        result = bool_type(EffectiveNullability::NonNull);
    } else if token == "coalesce" || token == "nullif" {
        let arity = if token == "coalesce" { n >= 2 } else { n == 2 };
        let common = _common_type(arguments);
        if !arity || common.is_none() {
            error = Some("common call operands".to_owned());
        }
        let any = |wanted| arguments.iter().any(|item| item.nullability == wanted);
        let nullability = if token == "coalesce" {
            if any(EffectiveNullability::NonNull) {
                EffectiveNullability::NonNull
            } else if any(EffectiveNullability::Unknown) {
                EffectiveNullability::Unknown
            } else {
                EffectiveNullability::Nullable
            }
        } else {
            match arguments
                .first()
                .ok_or(SchemaError::Python("IndexError"))?
                .nullability
            {
                EffectiveNullability::NonNull => EffectiveNullability::Nullable,
                other => other,
            }
        };
        let first = arguments.first().ok_or(SchemaError::Python("IndexError"))?;
        result = _retyped(common.unwrap_or(&first.resolved_type), nullability);
    } else {
        use pietto_semantic::semantic::catalog::CIVIL_DATE_PART_NAMES;
        let civil_part = CIVIL_DATE_PART_NAMES.contains(&token);
        let special = civil_part || token == "sign" || token == "months_between";
        let name = |position: usize| arguments[position].resolved_type.name.as_str();
        let fits = |signature: &pietto_semantic::semantic::catalog::BuiltinFunction| {
            n == signature.parameter_types.len()
                && arguments
                    .iter()
                    .zip(&signature.parameter_types)
                    .all(|(argument, expected)| argument.resolved_type.name == *expected)
        };
        // The signature the arguments fit, as `add_months` of a Timestamp, else the first.
        let signatures = pietto_semantic::semantic::catalog::builtin_signatures(token, n as i64);
        let signature = signatures
            .iter()
            .find(|signature| fits(signature))
            .or(signatures.first())
            .cloned();
        let c5_kept = token == "round"
            && ((1..=2).contains(&n) && ["Decimal", "Float"].contains(&name(0))
                || n == 3 && name(0) == "Decimal" && name(2) == "Text")
            && (n == 1 || name(1) == "Int")
            || token == "date_trunc"
                && n == 2
                && name(0) == "Text"
                && ["Date", "Timestamp"].contains(&name(1));
        // `abs` keeps an Int or Float argument's type.
        let kept = token == "abs" && n == 1 && ["Int", "Float", "Duration"].contains(&name(0));
        if !(kept
            || c5_kept
            || token == "sign" && n == 1 && ["Int", "Decimal"].contains(&name(0))
            || civil_part && n == 1 && ["Date", "Timestamp"].contains(&name(0))
            || token == "months_between"
                && n == 2
                && name(0) == name(1)
                && ["Date", "Timestamp"].contains(&name(0))
            || signature.as_deref().is_some_and(fits))
        {
            error = Some("scalar call signature".to_owned());
        }
        let result_name = if special {
            "Int".to_owned()
        } else if kept || c5_kept {
            name(if token == "date_trunc" && n == 2 {
                1
            } else {
                0
            })
            .to_owned()
        } else {
            signature.as_ref().map_or_else(
                || "<unknown>".to_owned(),
                |signature| signature.return_type.clone(),
            )
        };
        let known = special || c5_kept || signature.is_some();
        result = _value_type(
            &result_name,
            if known {
                TypeKind::Builtin
            } else {
                TypeKind::Unknown
            },
            // The semantic catalog leaves native regular expression nullability unknown.
            if token == "matches" || signature.is_none() && !special && !c5_kept {
                EffectiveNullability::Unknown
            } else {
                _widest(arguments.iter().map(|item| item.nullability))?
            },
        );
    }
    Ok((result, error))
}

/// The header parameter that a window's `default` argument reads.
fn _default_parameter<'a>(
    records: &'a _CompiledRecords,
    arguments: &'a Value,
) -> _Compiled<Option<&'a Address>> {
    for argument in _compiled_tuple(arguments)? {
        if let [role, read] = _compiled_tuple(argument)?
            && _is_str(role, "default")
            && read.kind()? == "parameter_read"
        {
            let read = _compiled_at(records, _compiled_address(read)?)?;
            return Ok(Some(_compiled_address(read.get("parameter")?)?));
        }
    }
    Ok(None)
}

/// The rendered `default` of a window value function's static arguments (None: no default).
fn _window_default(
    port: &dyn crate::ports::CompletionPort,
    r#static: &[(String, crate::ports::WindowStatic)],
    typed: &str,
    family: &str,
    bound: Option<&crate::ports::PyValue>,
) -> _Compiled<Option<String>> {
    use crate::ports::{PyValue, WindowStatic};
    use pietto_ast::ast_nodes::LiteralValue;
    Ok(match r#static.iter().find(|(role, _)| role == "default") {
        None => None,
        Some((_, WindowStatic::Literal(LiteralValue::None))) => Some("NULL".to_owned()),
        Some((_, WindowStatic::Parameter { .. })) => {
            let binding = port.window_binding_default();
            // A bound Text gives its characters, as its realization does.
            Some(match bound.filter(|_| typed == "Text") {
                None => binding.to_owned(),
                Some(PyValue::Str(text)) => {
                    let text = text.as_str().ok_or(SchemaError::Python("ValueError"))?;
                    format!("{binding} {}", text.chars().count())
                }
                Some(_) => format!("{binding} 0"),
            })
        }
        Some((_, WindowStatic::Literal(LiteralValue::Str(text)))) if typed == "Text" => {
            port._text_literal(text, family)
        }
        Some((_, WindowStatic::Literal(literal))) => Some(match literal {
            LiteralValue::Str(text) => text.to_string(),
            LiteralValue::Int(number) => number.decimal_unlimited(),
            LiteralValue::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
            LiteralValue::Float(number) => pyvalue::float::repr(*number),
            LiteralValue::Decimal(number) => number.format_f(),
            // resolved_arguments yields only None, int and str literals.
            _ => return Err(SchemaError::Python("TypeError")),
        }),
    })
}

/// A raised exception of an emission law (a port call's `Err`: `Class`, `Class: message`, or a
/// ValueError's bare message): its class, with Python's message when the port carries one.
pub(super) fn _raised(error: &'static str) -> SchemaError {
    const CLASSES: [&str; 5] = [
        "KeyError",
        "TypeError",
        "IndexError",
        "AttributeError",
        "ValueError",
    ];
    match error.split_once(": ") {
        _ if CLASSES.contains(&error) => SchemaError::Python(error),
        Some((class, message)) if CLASSES.contains(&class) => SchemaError::Raised(class, message),
        _ => SchemaError::Raised("ValueError", error),
    }
}

/// `name, nullable = value` of a record's `(name, nullability)` pair, read as
/// `ResolvedType(name, BUILTIN)` and `EffectiveNullability(nullable)`.
fn _logical(
    value: &Value,
) -> _Compiled<(&str, pietto_semantic::semantic::model::EffectiveNullability)> {
    let [name, nullable] = _compiled_tuple(value)? else {
        return Err(SchemaError::Python("ValueError"));
    };
    let nullability = pietto_semantic::semantic::model::EffectiveNullability::ALL
        .iter()
        .copied()
        .find(|item| _is_str(nullable, item.value()))
        .ok_or(SchemaError::Python("ValueError"))?;
    Ok((_compiled_str(name)?, nullability))
}

/// A realization's `str` key -> `str` value dict.
fn _str_dict(items: &[(&str, &str)]) -> crate::ports::RealizationDict {
    items
        .iter()
        .map(|(key, value)| {
            (
                (*key).to_owned(),
                pyvalue::json::Value::Str(pyvalue::PyStr::from(*value)),
            )
        })
        .collect()
}
