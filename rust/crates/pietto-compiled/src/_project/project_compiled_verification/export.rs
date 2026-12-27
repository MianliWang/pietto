//! `verify_export` (py 3341-4936), `verify_any_export` (py 2670), `verify_predicate_export`
//! (py 3006) and `verify_requirement_export` (py 7854): the original complete inventory read
//! back against one exported description, without calling the exporter. Python's `id()` keys are
//! the `Arc` pointers of the same objects, as in `_Export`.
#![allow(clippy::arc_with_non_send_sync)]

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_emit::_project::project_premises::{Premise, relied_evidence, request_premises};
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_ast::{self as sql, Producer, RowColumn, Unit};
use pietto_emit::_project::project_sql_emission_contract::PremiseScope;
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::_project::project_sql_emission_nested::CollectColumn;
use pietto_emit::_project::project_sql_emission_rendering::declared_access;
use pietto_emit::_project::project_sql_emission_results::LimitValue;
use pietto_emit::_project::project_sql_emission_rows::{
    RowOriginal, RowValue, SQLParameterRead, StageColumn, realization_of,
};
use pietto_emit::_project::project_sql_emission_windows::WindowSpecification;
use pietto_emit::py::{
    ResultColumnOrResultGroupColumn as RC, SQLColumnOrSQLLiteralColumn as SC,
    StageColumnOrNestedRead,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    Original, Parameter, Slot, same_value, typed_null,
};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLCountRead, ProjectSQLExpression,
};
use pietto_plan::_project::project_sql_plan_literals::{
    ProjectSQLLiteralContext, ProjectSQLLiteralRole,
};
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowPolicy;
use pietto_project_base::_project::project_compiled_schema::{
    Address, BLOCK_READ_OPERATORS, COLLECT_OPERATOR, Description, FIELDS, Record, Records, Scalar,
    ScalarValue, SchemaError, Value, compiled_flag_keys, compiled_grouping_sets,
    declaration_values, row_bindings,
};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::_scalar_value;
use pietto_project_core::ports::PyValue;

use super::{RELATIONS, at, items, length, need, nth, raise, slot_decimal, verify_description};
use crate::_project::project_compiled_build::{
    _Export, Body, ColumnRef, Source, join_law, key, literal_column_value, node_identity,
    operation_token, original_key, plan_ref_key, row_original, site_ordinal,
};
use crate::ports::{ExecArtifactPort, NoExec};
use pietto_semantic::semantic::window_semantics::FrameSide;

type R<T> = Result<T, SchemaError>;

fn s(text: &str) -> Value {
    Value::str(text)
}

fn addr(kind: &str, position: usize) -> Value {
    Value::Address(Address::new(kind, position as i64))
}

/// `value[-1]`.
fn last(value: &Value) -> R<Value> {
    match value {
        Value::Tuple(items) => items
            .last()
            .cloned()
            .map_or_else(|| raise("IndexError"), Ok),
        Value::Str(text) => (text.chars().last())
            .map_or_else(|| raise("IndexError"), |c| Ok(Value::Str(c.to_string()))),
        _ => raise("TypeError"),
    }
}

/// `value[a:b]` of a tuple (`b` None: to the end).
fn slice(value: &Value, from: usize, to: Option<usize>) -> R<Vec<Value>> {
    let items = items(value)?;
    let end = to.unwrap_or(items.len()).min(items.len());
    Ok(items.get(from.min(end)..end).unwrap_or_default().to_vec())
}

/// `value.position` of an address.
fn position(value: &Value) -> R<i64> {
    value
        .address()
        .map(|a| a.position)
        .ok_or(SchemaError::Python("AttributeError"))
}

/// `sequence[index]` with Python's negative indexes.
fn py_index(len: usize, index: i64) -> R<usize> {
    let i = if index < 0 { index + len as i64 } else { index };
    if (0..len as i64).contains(&i) {
        Ok(i as usize)
    } else {
        raise("IndexError")
    }
}

fn index_of(value: &Value) -> R<i64> {
    match value {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        _ => raise("TypeError"),
    }
}

fn owner_values(owner: &ProjectDeclarationOccurrence) -> Vec<Value> {
    declaration_values(
        &owner.identity.module_path,
        owner.module_position,
        owner.declaration_position,
        owner.identity.namespace.value(),
        owner.identity.declaration_kind.value(),
        &owner.identity.declared_name,
        owner.let_position,
    )
}

/// `type(value) is Scalar and same_value(value.value, expected)`.
fn same_scalar(value: &Value, expected: &PyValue) -> R<bool> {
    match value {
        Value::Scalar(scalar) => same_value(&_scalar_value(scalar), expected)
            .map_err(|_| SchemaError::Python("TypeError")),
        _ => Ok(false),
    }
}

/// `literal.get("value").value` compared with `same_value` (an `AttributeError` off a scalar).
fn scalar_value_same(value: &Value, expected: &PyValue) -> R<bool> {
    match value {
        Value::Scalar(_) => same_scalar(value, expected),
        _ => raise("AttributeError"),
    }
}

/// A JOIN predicate's input contexts: `(id(symbol), producer, use)`.
type Contexts = Vec<(usize, Source, Value)>;

/// The state of one `verify_export` run: Python's closures are its methods.
struct Check<'a> {
    ast: &'a Ast,
    artifact: &'a EmissionArtifactBase,
    plan: Arc<ProjectSQLPlan>,
    records: &'a Records,
    grouped: HashMap<&'static str, Vec<&'a Record>>,
    // shortcut: keyed by the record values, not `id(owner)`, as `_Export.declarations` is.
    expected_declarations: HashMap<Address, Vec<Value>>,
    source_map: HashMap<usize, Address>,
    unit_map: HashMap<usize, Address>,
    inline_units: HashSet<Address>,
    inline_seen: HashSet<Address>,
    capture_seen: HashSet<Address>,
    current_units: Vec<Body>,
    capture_context: Vec<(Option<Source>, Value)>,
    predicate_values: HashMap<usize, (Value, Vec<Value>)>,
    any_inputs: HashMap<
        usize,
        (
            Arc<pietto_emit::_project::project_sql_emission_rows::SQLBlockTarget>,
            Value,
        ),
    >,
    index_of: HashMap<usize, i64>,
    /// `list_inputs`: a list operation's element alias, Collect block use and let producer, by
    /// the operation's plan ref, while its body is checked.
    list_inputs: HashMap<usize, (Option<Arc<sql::SQLSymbol>>, Value, Source)>,
}

impl<'a> Check<'a> {
    fn group(&self, kind: &str) -> &[&'a Record] {
        self.grouped.get(kind).map_or(&[], Vec::as_slice)
    }

    fn produced(&self, producer: &Source) -> Option<Address> {
        let k = producer.key();
        (self.source_map.get(&k).or_else(|| self.unit_map.get(&k))).cloned()
    }

    fn check_declaration(
        &mut self,
        address: &Value,
        owner: &ProjectDeclarationOccurrence,
    ) -> R<()> {
        let record = at(self.records, address)?;
        let values = owner_values(owner);
        need(
            record.address.kind == "declaration" && record.values == values,
            "EXPORT_DECLARATION",
        )?;
        let previous = (self.expected_declarations)
            .entry(record.address.clone())
            .or_insert_with(|| values.clone());
        need(*previous == values, "EXPORT_DECLARATION_ALIAS")?;
        Ok(())
    }

    /// `port_address(column, producer)`.
    fn port_address(&self, column: &StageColumnOrNestedRead, producer: &Source) -> R<Value> {
        let source = self.source_map.get(&producer.key()).cloned();
        let (positions, owner): (Vec<usize>, Option<Address>) = match column {
            StageColumnOrNestedRead::NestedRead(column) => {
                need(source.is_none(), "EXPORT_CAPTURE_PORT")?;
                let positions = producer.nested_positions(column);
                need(
                    positions.len() == 1 && usize::try_from(column.position) == Ok(positions[0]),
                    "EXPORT_CAPTURE_PORT",
                )?;
                (positions, self.unit_map.get(&producer.key()).cloned())
            }
            StageColumnOrNestedRead::StageColumn(column) => match (&source, producer) {
                (Some(_), Source::Bound(bound)) => (
                    (bound.fields.iter().enumerate())
                        .filter(|(_, f)| column.field.as_ref().is_some_and(|c| Arc::ptr_eq(c, f)))
                        .map(|(i, _)| i)
                        .collect(),
                    source.clone(),
                ),
                _ => {
                    let columns = producer.columns();
                    if columns.iter().any(Option::is_none) {
                        return raise("AttributeError");
                    }
                    (
                        (columns.iter().enumerate())
                            .filter(|(_, c)| {
                                c.as_ref().is_some_and(|c| c.terminal == column.terminal)
                            })
                            .map(|(i, _)| i)
                            .collect(),
                        self.unit_map.get(&producer.key()).cloned(),
                    )
                }
            },
        };
        need(positions.len() == 1, "EXPORT_CAPTURE_PORT")?;
        let owner = owner.map_or(Value::None, Value::Address);
        let mut found = Vec::new();
        for r in self.group("port") {
            if *r.get("owner")? == owner && *r.get("ordinal")? == Value::Int(positions[0] as i64) {
                found.push(Value::Address(r.address.clone()));
            }
        }
        need(found.len() == 1, "EXPORT_CAPTURE_PORT")?;
        Ok(found.remove(0))
    }

    fn check_inline_units(
        &mut self,
        first: Value,
        terminal: &Unit,
        context: (Option<Source>, Value),
    ) -> R<()> {
        let chain = sql::inline_chain(terminal);
        let mut addresses = vec![first];
        loop {
            let tail = addresses.last().cloned().unwrap_or(Value::None);
            let mut uses = Vec::new();
            for r in self.group("use") {
                if *r.get("consumer")? == tail {
                    uses.push(*r);
                }
            }
            need(uses.len() == 1, "EXPORT_INLINE_USE")?;
            let producer = uses[0].get("producer")?.clone();
            if !producer
                .address()
                .is_some_and(|a| self.inline_units.contains(a))
            {
                break;
            }
            addresses.push(producer);
        }
        addresses.reverse();
        need(
            addresses.len() == chain.len() && chain.iter().all(sql::inline_body),
            "EXPORT_INLINE",
        )?;
        self.capture_context.push(context);
        let result = (|| {
            for (address, body) in addresses.iter().zip(&chain) {
                let record = at(self.records, address)?;
                let (kind, symbol, owner) = match body {
                    Unit::Result(b) => (
                        "result",
                        b.scan.symbol.name.clone(),
                        b.definition.original.entry.owner().clone(),
                    ),
                    Unit::Row(b) => (
                        "row",
                        b.scan.symbol().name.clone(),
                        b.definition.original.entry.owner().clone(),
                    ),
                    _ => return raise("AttributeError"),
                };
                let a = record.address.clone();
                need(
                    self.inline_units.contains(&a)
                        && !self.inline_seen.contains(&a)
                        && record.address.kind == kind
                        && *record.get("layout")?
                            == Value::Tuple(vec![
                                Value::None,
                                Value::Tuple(vec![]),
                                s(&symbol),
                                Value::Bool(false),
                                Value::None,
                            ]),
                    "EXPORT_INLINE_UNIT",
                )?;
                self.inline_seen.insert(a.clone());
                let body = Body::Unit(body.clone());
                self.unit_map.insert(body.key(), a);
                self.check_declaration(record.get("owner")?, &owner)?;
                self.check_unit(record, &body)?;
            }
            Ok(())
        })();
        self.capture_context.pop();
        result
    }

    fn check_inline(
        &mut self,
        block_use: &'a Record,
        terminal: &Unit,
        read: Option<usize>,
        producer: Option<&Source>,
        r#use: &Value,
    ) -> R<()> {
        let Some(Body::Unit(Unit::Row(outer))) = self.current_units.last().cloned() else {
            return need(false, "EXPORT_INLINE").map_err(Into::into);
        };
        self.check_inline_units(
            block_use.get("producer")?.clone(),
            terminal,
            (producer.cloned(), r#use.clone()),
        )?;
        let captures: Vec<_> = (self.plan.captures.iter())
            .filter(|c| Some(key(&c.read)) == read)
            .cloned()
            .collect();
        let mut described = Vec::new();
        for r in self.group("capture_use") {
            if r.get("read")?.address() == Some(&block_use.address) {
                described.push(*r);
            }
        }
        need(
            described.len() == captures.len() && !captures.is_empty(),
            "EXPORT_CAPTURES",
        )?;
        let producer = producer
            .cloned()
            .ok_or(SchemaError::Python("AttributeError"))?;
        for (record, capture) in described.iter().zip(&captures) {
            let mut ports = Vec::new();
            for reference in &capture.ports {
                let position = (outer.block.inputs.iter())
                    .position(|i| Arc::ptr_eq(i, reference))
                    .ok_or(SchemaError::Python("ValueError"))?;
                let column = sql::_stage_read(&self.plan, &outer.scan, position, reference);
                need(column.is_some(), "EXPORT_CAPTURE_PORT")?;
                ports.push(self.port_address(&column.expect("checked"), &producer)?);
            }
            need(
                record.values
                    == vec![
                        Value::Address(block_use.address.clone()),
                        Value::Int(capture.edge.capture.ordinal),
                        Value::Tuple(ports),
                    ],
                "EXPORT_CAPTURE",
            )?;
            self.capture_seen.insert(record.address.clone());
        }
        Ok(())
    }

    fn check_lateral(
        &mut self,
        use_address: &Value,
        item: &pietto_emit::_project::project_sql_emission_joins::JoinInput,
        left: &pietto_emit::_project::project_sql_emission_joins::JoinInput,
        left_producer: &Source,
        left_use: &Value,
    ) -> R<()> {
        let Producer::Unit(terminal) = &item.producer else {
            return raise("AttributeError");
        };
        let first = at(self.records, use_address)?.get("producer")?.clone();
        self.check_inline_units(
            first,
            terminal,
            (Some(left_producer.clone()), left_use.clone()),
        )?;
        let captures: Vec<_> = (self.plan.captures.iter())
            .filter(|c| Arc::ptr_eq(&c.read, &item.original.r#ref))
            .cloned()
            .collect();
        let mut described = Vec::new();
        for r in self.group("capture_use") {
            if *r.get("read")? == *use_address {
                described.push(*r);
            }
        }
        need(
            described.len() == captures.len() && !captures.is_empty(),
            "EXPORT_CAPTURES",
        )?;
        for (record, capture) in described.iter().zip(&captures) {
            let mut ports = Vec::new();
            for reference in &capture.ports {
                let positions: Vec<usize> = (left.ports.iter().enumerate())
                    .filter(|(_, p)| plan_ref_key(p) == key(reference))
                    .map(|(i, _)| i)
                    .collect();
                need(positions.len() == 1, "EXPORT_CAPTURE_PORT")?;
                ports.push(self.port_address(&left.columns[positions[0]], left_producer)?);
            }
            need(
                record.values
                    == vec![
                        use_address.clone(),
                        Value::Int(capture.edge.capture.ordinal),
                        Value::Tuple(ports),
                    ],
                "EXPORT_CAPTURE",
            )?;
            self.capture_seen.insert(record.address.clone());
        }
        Ok(())
    }

    fn check_read(
        &self,
        address: &Value,
        actual: &StageColumn,
        producer: Option<&Source>,
        r#use: &Value,
        role: &str,
    ) -> R<()> {
        let record = at(self.records, address)?;
        need(
            record.address.kind == "read"
                && *record.get("use")? == *r#use
                && *record.get("role")? == s(role),
            "EXPORT_READ",
        )?;
        let port = at(self.records, record.get("port")?)?;
        let producer = producer.ok_or(SchemaError::Python("AttributeError"))?;
        if let (Some(source), Source::Bound(bound)) =
            (self.source_map.get(&producer.key()), producer)
        {
            let positions: Vec<usize> = (bound.fields.iter().enumerate())
                .filter(|(_, f)| actual.field.as_ref().is_some_and(|a| Arc::ptr_eq(a, f)))
                .map(|(i, _)| i)
                .collect();
            need(
                positions.len() == 1
                    && port.get("owner")?.address() == Some(source)
                    && *port.get("ordinal")? == Value::Int(positions[0] as i64),
                "EXPORT_READ_SOURCE",
            )?;
            return Ok(());
        }
        let positions: Vec<usize> = (producer.columns().iter().enumerate())
            .filter(|(_, c)| c.as_ref().is_some_and(|c| c.terminal == actual.terminal))
            .map(|(i, _)| i)
            .collect();
        let ok = positions.len() == 1 && {
            let owner = self
                .unit_map
                .get(&producer.key())
                .ok_or(SchemaError::Python("KeyError"))?;
            port.get("owner")?.address() == Some(owner)
                && *port.get("ordinal")? == Value::Int(positions[0] as i64)
        };
        need(ok, "EXPORT_READ_PORT")?;
        Ok(())
    }

    fn check_scalar(
        &mut self,
        address: &Value,
        actual: &RowValue,
        producer: Option<&Source>,
        r#use: &Value,
        join_contexts: Option<&Contexts>,
    ) -> R<()> {
        use pietto_plan::py::{SQLAnchorOrSQLUnary as AU, SQLLiteralOrSQLParameter as LP};
        if let Some(reference) = row_original(actual) {
            let uses = match join_contexts {
                Some(contexts) if !contexts.is_empty() => {
                    contexts.iter().map(|(_, _, u)| u.clone()).collect()
                }
                _ => vec![r#use.clone()],
            };
            self.predicate_values
                .insert(reference, (address.clone(), uses));
        }
        let record = at(self.records, address)?;
        match actual {
            RowValue::SQLCapturedReference(actual) => {
                need(
                    join_contexts.is_none() && !self.capture_context.is_empty(),
                    "EXPORT_CAPTURE",
                )?;
                let (outer_producer, outer_use) =
                    self.capture_context.last().cloned().expect("checked");
                self.check_read(
                    address,
                    &actual.column,
                    outer_producer.as_ref(),
                    &outer_use,
                    "capture",
                )
            }
            RowValue::SQLListOperation(actual) => {
                // A list operation (S06): its read of the row's collected field, then its body
                // and test over the Collect's let ports.
                let group = pietto_emit::_project::project_sql_emission_nested::original_group(
                    &actual.read.group,
                );
                let Some(group) = group else {
                    return Ok(need(false, "EXPORT_LIST")?);
                };
                let operands = record.get("operands")?.clone();
                need(
                    join_contexts.is_none()
                        && record.address.kind == "operation"
                        && *record.get("operator")?
                            == Value::Tuple(vec![s("list"), s(&actual.operation)])
                        && length(&operands)? == 1 + actual.operands.len(),
                    "EXPORT_LIST",
                )?;
                let read = at(self.records, &nth(&operands, 0)?)?;
                let owner = (producer.and_then(|p| self.unit_map.get(&p.key())).cloned())
                    .map_or(Value::None, Value::Address);
                need(
                    read.address.kind == "read"
                        && *read.get("use")? == *r#use
                        && *read.get("role")? == s("value")
                        && *at(self.records, read.get("port")?)?.get("owner")? == owner
                        && *at(self.records, read.get("port")?)?.get("ordinal")?
                            == Value::Int(actual.read.position),
                    "EXPORT_LIST_READ",
                )?;
                let target = &group.lateral.target;
                let blocks: Vec<&Record> = (self.records.values().map(Arc::as_ref))
                    .filter(|r| {
                        r.address.kind == "expression_block_use"
                            && r.address.position == target.r#use.r#ref.position
                    })
                    .collect();
                need(blocks.len() == 1, "EXPORT_LIST_COLLECT")?;
                let RowOriginal::Project(original) = &actual.original else {
                    return raise("AttributeError");
                };
                let scope = key(original.r#ref());
                let block = Value::Address(blocks[0].address.clone());
                self.list_inputs.insert(
                    scope,
                    (actual.symbol.clone(), block, Source::of(&target.producer)),
                );
                let children = items(&operands)?.into_owned();
                let mut result = Ok(());
                for (child, expected) in children[1..].iter().zip(&actual.operands) {
                    result = self.check_scalar(child, expected, producer, r#use, None);
                    if result.is_err() {
                        break;
                    }
                }
                self.list_inputs.remove(&scope);
                result
            }
            RowValue::SQLStageReference(actual) => {
                use ProjectSQLExpression as X;
                if let RowOriginal::Project(X::ProjectSQLElementReference(element)) =
                    &actual.original
                {
                    let local = self.list_inputs.get(&key(&element.operation)).cloned();
                    let Some((symbol, block, producer)) =
                        local.filter(|_| address.address().is_some_and(|a| a.kind == "read"))
                    else {
                        return Ok(need(false, "EXPORT_LIST_SCOPE")?);
                    };
                    let port = at(self.records, record.get("port")?)?;
                    let owner = (self.unit_map.get(&producer.key()).cloned())
                        .map_or(Value::None, Value::Address);
                    let same = match (&actual.scope, &symbol) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    };
                    return Ok(need(
                        same && *record.get("use")? == block
                            && *record.get("role")? == s("element")
                            && *port.get("owner")? == owner
                            && *port.get("ordinal")? == Value::Int(element.position),
                        "EXPORT_ELEMENT_READ",
                    )?);
                }
                if let RowOriginal::Project(X::ProjectSQLAnyReference(any)) = &actual.original
                    && let Some(any_use) = &any.r#use
                {
                    let Some((target, block)) = self.any_inputs.get(&key(any_use)).cloned() else {
                        return need(false, "EXPORT_ANY_SCOPE")
                            .map_err(|_| SchemaError::from(pietto_project_base::_project::project_compiled_schema::CompiledError::new("COMPILED_EXPORT_ANY_SCOPE")));
                    };
                    need(
                        actual
                            .scope
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(s, &target.symbol)),
                        "EXPORT_ANY_SCOPE",
                    )?;
                    return self.check_read(
                        address,
                        &actual.column,
                        Some(&Source::of(&target.producer)),
                        &block,
                        "any",
                    );
                }
                let (producer, r#use) = match join_contexts {
                    Some(contexts) => {
                        let scope = actual.scope.as_ref().map(key);
                        let matches: Vec<_> = (contexts.iter())
                            .filter(|(symbol, _, _)| Some(*symbol) == scope)
                            .collect();
                        need(matches.len() == 1, "EXPORT_MATCH_SCOPE")?;
                        (Some(matches[0].1.clone()), matches[0].2.clone())
                    }
                    None => (producer.cloned(), r#use.clone()),
                };
                self.check_read(address, &actual.column, producer.as_ref(), &r#use, "value")
            }
            RowValue::SQLAnchor(actual) => {
                let (original, value) = match &actual.operand {
                    LP::SQLLiteral(l) => (&l.original, l.value.clone()),
                    LP::SQLParameter(p) => (&p.original, p.fixed.value()),
                };
                if let Original::Expression(e) = original {
                    let uses = match join_contexts {
                        Some(contexts) if !contexts.is_empty() => {
                            contexts.iter().map(|(_, _, u)| u.clone()).collect()
                        }
                        _ => vec![r#use.clone()],
                    };
                    self.predicate_values
                        .insert(key(e.r#ref()), (address.clone(), uses));
                }
                need(record.address.kind == "literal", "EXPORT_LITERAL")?;
                need(
                    same_scalar(record.get("value")?, &value)?,
                    "EXPORT_LITERAL_VALUE",
                )?;
                Ok(())
            }
            RowValue::SQLParameterRead(actual) => {
                let ordinal = match &actual.original {
                    Original::Expression(ProjectSQLExpression::ProjectSQLParameterRead(read)) => {
                        read.parameter.ordinal
                    }
                    _ => return raise("AttributeError"),
                };
                let ok = record.address.kind == "parameter_read"
                    && *record.get("parameter")? == addr("parameter", ordinal as usize)
                    && {
                        let natives = self.group("native_use");
                        if natives.len() != self.artifact.parameter_uses.len() {
                            return raise("ValueError");
                        }
                        let mut any = false;
                        for (u, native) in self.artifact.parameter_uses.iter().zip(natives) {
                            if Arc::ptr_eq(u, &actual.r#use) && native.get("slot")? == address {
                                any = true;
                                break;
                            }
                        }
                        any
                    };
                need(ok, "EXPORT_PARAMETER_READ")?;
                Ok(())
            }
            RowValue::SQLNull(actual) => {
                let pietto_plan::_project::project_sql_emission_parameters::Site::Project(site) =
                    &actual.site
                else {
                    return raise("AttributeError");
                };
                let literal_none = matches!(
                    self.ast.get(site.position.literal).value,
                    pietto_ast::ast_nodes::LiteralValue::None
                );
                need(
                    record.address.kind == "null_literal"
                        && typed_null(self.ast, &actual.original)
                        && literal_none
                        && site.disposition.value() == "preserved_with_reason"
                        && site
                            .reason
                            .as_ref()
                            .is_some_and(|r| r.value() == "contextual_typed_null"),
                    "EXPORT_NULL_LITERAL",
                )?;
                Ok(())
            }
            RowValue::SQLUnary(_) | RowValue::SQLOperation(_) => {
                need(record.address.kind == "operation", "EXPORT_OPERATION")?;
                let (role, token, operands): (&str, String, Vec<RowValue>) = match actual {
                    RowValue::SQLUnary(u) => {
                        let Original::Expression(ProjectSQLExpression::ProjectSQLUnary(unary)) =
                            &u.original
                        else {
                            return raise("AttributeError");
                        };
                        let operand = match &u.operand {
                            AU::SQLAnchor(a) => RowValue::SQLAnchor(a.clone()),
                            AU::SQLUnary(u) => RowValue::SQLUnary(u.clone()),
                        };
                        (
                            "unary",
                            self.ast.get(unary.expression).operator.clone(),
                            vec![operand],
                        )
                    }
                    RowValue::SQLOperation(o) => {
                        let role = match o.kind.as_str() {
                            "sign" => "unary",
                            "not" => "not",
                            "arithmetic" | "logical" => "binary",
                            "comparison" => "comparison",
                            "null_test" => "null_test",
                            "between" => "between",
                            "scalar_call" => "scalar_call",
                            "conditional" => "conditional",
                            "membership" => "membership",
                            "cast" => "cast",
                            _ => return need(false, "EXPORT_OPERATION").map_err(Into::into),
                        };
                        let RowOriginal::Project(original) = &o.original else {
                            return raise("AttributeError");
                        };
                        (
                            role,
                            {
                                let source = match o.operands.first() {
                                    Some(first) => {
                                        let family = self.artifact.request.family.as_str();
                                        realization_of(self.ast, first, family).tag.clone()
                                    }
                                    None => String::new(),
                                };
                                operation_token(self.ast, role, original, &source)?
                            },
                            o.operands.clone(),
                        )
                    }
                    _ => unreachable!("matched above"),
                };
                let operands_value = record.get("operands")?.clone();
                need(
                    *record.get("operator")? == Value::Tuple(vec![s(role), s(&token)])
                        && length(&operands_value)? == operands.len(),
                    "EXPORT_OPERATION",
                )?;
                for (child, expected) in items(&operands_value)?.iter().zip(&operands) {
                    self.check_scalar(child, expected, producer, r#use, join_contexts)?;
                }
                Ok(())
            }
            RowValue::SQLBlockRead(actual) => {
                let operator = if matches!(actual.kind.as_str(), "exists" | "scalar") {
                    Value::Tuple(vec![s(&actual.kind), s(&actual.kind)])
                } else {
                    Value::Tuple(vec![s("relation_membership"), s(&actual.kind)])
                };
                let operands_value = record.get("operands")?.clone();
                let known = BLOCK_READ_OPERATORS
                    .iter()
                    .any(|(a, b)| operator == Value::Tuple(vec![s(a), s(b)]));
                need(
                    record.address.kind == "operation"
                        && *record.get("operator")? == operator
                        && known
                        && length(&operands_value)?
                            == actual.operands.len() + usize::from(actual.predicate.is_some())
                        && actual.operands.len()
                            == usize::from(matches!(actual.kind.as_str(), "in" | "not_in")),
                    "EXPORT_BLOCK_READ",
                )?;
                let children = slice(&operands_value, 0, Some(actual.operands.len()))?;
                for (child, expected) in children.iter().zip(&actual.operands) {
                    self.check_scalar(child, expected, producer, r#use, join_contexts)?;
                }
                let mut matches = Vec::new();
                for r in self.records.values() {
                    if r.address.kind == "expression_block_use" && *r.get("operation")? == *address
                    {
                        matches.push(r);
                    }
                }
                need(matches.len() == 1, "EXPORT_BLOCK_READ")?;
                let target = actual.target.clone();
                let reference = key(&target.r#use.r#ref);
                if let Some(predicate) = &actual.predicate {
                    self.any_inputs.insert(
                        reference,
                        (target.clone(), Value::Address(matches[0].address.clone())),
                    );
                    let result = last(&operands_value).and_then(|child| {
                        self.check_scalar(&child, predicate, producer, r#use, join_contexts)
                    });
                    self.any_inputs.remove(&reference);
                    result?;
                }
                let target_producer = Source::of(&target.producer);
                let mut expected = if target.source.is_some() {
                    self.source_map.get(&target_producer.key()).cloned()
                } else {
                    self.unit_map.get(&target_producer.key()).cloned()
                };
                if target.source.is_none()
                    && let Producer::Unit(unit) = &target.producer
                    && sql::inline_body(unit)
                {
                    let read = match &actual.original {
                        RowOriginal::Project(e) => Some(key(e.r#ref())),
                        _ => None,
                    };
                    self.check_inline(matches[0], unit, read, producer, r#use)?;
                    expected = self.unit_map.get(&target_producer.key()).cloned();
                }
                let position = target.r#use.r#ref.position;
                let ok = expected.is_some()
                    && matches[0].address.position == position
                    && target.symbol.name == format!("e{position}")
                    && {
                        let reader = match join_contexts {
                            Some(contexts) if !contexts.is_empty() => contexts[0].2.clone(),
                            _ => r#use.clone(),
                        };
                        let consumer = at(self.records, &reader)?.get("consumer")?.clone();
                        matches[0].values
                            == vec![
                                address.clone(),
                                consumer,
                                Value::Address(expected.clone().expect("checked")),
                                actual.column.map_or(Value::None, Value::Int),
                            ]
                    };
                need(ok, "EXPORT_BLOCK_READ")?;
                Ok(())
            }
        }
    }

    fn check_collect(
        &mut self,
        port: &Record,
        actual: &CollectColumn,
        producer: Option<&Source>,
        r#use: &Value,
    ) -> R<()> {
        let address = port.get("source")?.clone();
        let record = at(self.records, &address)?;
        let target = actual.lateral.target.clone();
        need(
            *port.get("logical")? == Value::Tuple(vec![s("collection"), s("non_null")])
                && record.address.kind == "operation"
                && *record.get("operator")?
                    == Value::Tuple(vec![s(COLLECT_OPERATOR.0), s(COLLECT_OPERATOR.1)])
                && *record.get("operands")? == Value::Tuple(vec![])
                && target.source.is_none()
                && Arc::ptr_eq(&target.r#use.r#ref, &actual.collect.r#use),
            "EXPORT_COLLECT",
        )?;
        let mut matches = Vec::new();
        for r in self.group("expression_block_use") {
            if *r.get("operation")? == address {
                matches.push(*r);
            }
        }
        need(matches.len() == 1, "EXPORT_COLLECT")?;
        let target_producer = Source::of(&target.producer);
        if let Producer::Unit(unit) = &target.producer
            && sql::inline_body(unit)
        {
            self.check_inline(
                matches[0],
                unit,
                Some(key(&actual.collect.r#ref)),
                producer,
                r#use,
            )?;
        }
        let expected = self.unit_map.get(&target_producer.key()).cloned();
        let position = target.r#use.r#ref.position;
        let ok = expected.is_some()
            && matches[0].address.position == position
            && target.symbol.name == format!("e{position}")
            && {
                let consumer = at(self.records, r#use)?.get("consumer")?.clone();
                matches[0].values
                    == vec![
                        address.clone(),
                        consumer,
                        Value::Address(expected.clone().expect("checked")),
                        Value::None,
                    ]
            };
        need(ok, "EXPORT_COLLECT")?;
        Ok(())
    }

    // One written frame supplies every window that takes it, through any
    // chain of names. Its repeated uses each have a site, in policy order,
    // even though each emitted frame reads the bound of the first. The
    // written frame tells them: a short one gets a new end at each use.
    fn shared_frame_sites(&self, policy: &ProjectSQLWindowPolicy, positions: &[usize]) -> bool {
        let Some(named) = &policy.named_use else {
            return false;
        };
        let first = &self.plan.literal_sites[positions[0]];
        let mut uses = self.plan.window_policies.iter().filter(|other| {
            (other.named_use.as_ref())
                .is_some_and(|other| other.resolved.frame.authored == named.resolved.frame.authored)
        });
        positions.iter().all(|index| {
            let site = &self.plan.literal_sites[*index];
            let p = &site.position;
            let ProjectSQLLiteralContext::ProjectSQLWindowPolicy(actual) = &p.context else {
                return false;
            };
            uses.next()
                .is_some_and(|expected| Arc::ptr_eq(expected, actual))
                && Arc::ptr_eq(&p.context_ref, &actual.r#ref)
                && Arc::ptr_eq(&p.definition, &first.position.definition)
                && Arc::ptr_eq(&p.owner, &first.position.owner)
                && p.role == ProjectSQLLiteralRole::Frame
                && p.ancestry.is_empty()
                && site.disposition == first.disposition
                && site.reason == first.reason
                && site.span == first.span
        }) && uses.next().is_none()
    }

    fn check_window_spec(
        &self,
        address: &Value,
        actual: &WindowSpecification,
        policy: &ProjectSQLWindowPolicy,
        producer: Option<&Source>,
        r#use: &Value,
        definitions: &HashMap<usize, Value>,
    ) -> R<()> {
        let described = at(self.records, address)?;
        let kind = address.kind()?;
        need(
            kind == "window_spec"
                && length(described.get("partition")?)? == actual.partitions.len()
                && length(described.get("ordering")?)? == actual.orders.len(),
            "EXPORT_WINDOW_SPEC",
        )?;
        for (child, (_, read)) in items(described.get("partition")?)?
            .iter()
            .zip(&actual.partitions)
        {
            self.check_read(child, read, producer, r#use, "value")?;
        }
        for (child, item) in items(described.get("ordering")?)?
            .iter()
            .zip(&actual.orders)
        {
            need(
                slice(child, 1, None)? == vec![s(&item.direction), s(item.nulls.value())],
                "EXPORT_WINDOW_ORDER",
            )?;
            self.check_read(&nth(child, 0)?, &item.read, producer, r#use, "value")?;
        }
        let expected_named = match &actual.symbol {
            None => Value::None,
            Some(symbol) => definitions
                .get(&key(symbol))
                .cloned()
                .ok_or(SchemaError::Python("KeyError"))?,
        };
        need(
            *described.get("named")? == expected_named,
            "EXPORT_WINDOW_NAMED",
        )?;
        let frame = described.get("frame")?.clone();
        need(
            matches!(frame, Value::None) == actual.frame.is_none(),
            "EXPORT_WINDOW_FRAME",
        )?;
        if matches!(frame, Value::None) {
            return Ok(());
        }
        use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as F;
        let F::ValidatedFrame(validated) = &policy.specification.frame else {
            return raise("AttributeError");
        };
        let resolved = &validated.resolved;
        let attribute = || SchemaError::Python("AttributeError");
        let unit = resolved.unit.ok_or_else(attribute)?.value();
        let actual_frame = actual.frame.as_ref().expect("checked");
        need(
            nth(&frame, 0)? == s(unit)
                && unit == actual_frame.unit
                && nth(&frame, 3)?
                    == resolved
                        .exclusion
                        .as_ref()
                        .map_or(Value::None, |e| s(e.value())),
            "EXPORT_WINDOW_FRAME",
        )?;
        let bounds = slice(&frame, 1, Some(3))?;
        if bounds.len() != 2 {
            return raise("ValueError");
        }
        let mut reads = policy.frame_parameters.iter();
        for ((bound, source), leaf) in (bounds.iter())
            .zip([resolved.start, resolved.end])
            .zip(&actual_frame.parameters)
        {
            let source = self.ast.get(source.ok_or_else(attribute)?);
            need(
                nth(bound, 0)? == s(source.kind.value())
                    && matches!(nth(bound, 1)?, Value::None) == source.offset.is_none(),
                "EXPORT_WINDOW_BOUND",
            )?;
            if let Some(leaf) = leaf {
                need(
                    matches!(source.offset, Some(Expr::ParameterRefExpr(_))),
                    "EXPORT_WINDOW_BOUND",
                )?;
                self.check_count(&nth(bound, 1)?, leaf, reads.next())?;
            } else if let Some(offset) = source.offset {
                let positions: Vec<usize> = (self.plan.literal_sites.iter().enumerate())
                    .filter(|(_, site)| site.position.literal.raw() == offset.raw())
                    .map(|(i, _)| i)
                    .collect();
                let ok = (positions.len() == 1
                    || positions.len() > 1 && self.shared_frame_sites(policy, &positions))
                    && *at(self.records, &nth(bound, 1)?)?.get("site")?
                        == addr("site", positions[0]);
                need(ok, "EXPORT_WINDOW_BOUND_SITE")?;
            }
        }
        Ok(())
    }

    /// A LIMIT's or a frame offset's placeholder: the read of its header parameter in the plan.
    fn check_count(
        &self,
        address: &Value,
        leaf: &Arc<SQLParameterRead>,
        read: Option<&Arc<ProjectSQLCountRead>>,
    ) -> R<()> {
        let is_read = |original: &Original| matches!((original, read), (Original::Count(found), Some(read)) if Arc::ptr_eq(found, read));
        let record = at(self.records, address)?;
        let natives = self.group("native_use");
        if natives.len() != self.artifact.parameter_uses.len() {
            return raise("ValueError");
        }
        let mut native = None;
        for (r#use, found) in self.artifact.parameter_uses.iter().zip(natives) {
            if Arc::ptr_eq(r#use, &leaf.r#use) {
                native = Some(found.get("slot")?);
            }
        }
        let ok = is_read(&leaf.original)
            && is_read(&leaf.r#use.original)
            && record.address.kind == "parameter_read"
            && read.is_some_and(|read| {
                record.get("parameter").ok()
                    == Some(&addr("parameter", read.parameter.ordinal as usize))
            })
            && native == Some(address);
        need(ok, "EXPORT_COUNT_PARAMETER")?;
        Ok(())
    }

    fn check_unit(&mut self, record: &'a Record, unit: &Body) -> R<()> {
        self.current_units.push(unit.clone());
        let result = self.check_unit_body(record, unit);
        self.current_units.pop();
        result
    }
}

impl<'a> Check<'a> {
    fn uses_of(&self, consumer: &Address) -> R<Vec<&'a Record>> {
        let mut found = Vec::new();
        for r in self.group("use") {
            if r.get("consumer")?.address() == Some(consumer) {
                found.push(*r);
            }
        }
        Ok(found)
    }

    fn check_join(
        &mut self,
        record: &'a Record,
        unit: &Arc<pietto_emit::_project::project_sql_emission_joins::JoinBody>,
    ) -> R<()> {
        let inputs = [&unit.inputs.0, &unit.inputs.1];
        need(
            *record.get("kind")? == s(unit.join.kind.value())
                && *record.get("ordinal")? == Value::Int(unit.join.position)
                && length(record.get("inputs")?)? == inputs.len()
                && length(record.get("outputs")?)? == unit.columns.len()
                && length(record.get("equalities")?)? == unit.equalities.len(),
            "EXPORT_JOIN",
        )?;
        let (law, positions) = join_law(self.ast, &unit.join)?;
        need(
            *record.get("law")? == s(law)
                && *record.get("source_positions")?
                    == Value::Tuple(positions.into_iter().map(Value::Int).collect()),
            "EXPORT_JOIN_LAW",
        )?;
        let mut contexts: Contexts = Vec::new();
        for (position, (a, item)) in items(record.get("inputs")?)?.iter().zip(inputs).enumerate() {
            let use_record = at(self.records, a)?;
            let producer = Source::of(&item.producer);
            if position > 0
                && let Producer::Unit(inline) = &item.producer
                && sql::inline_body(inline)
            {
                let (_, left_producer, left_use) = contexts[0].clone();
                self.check_lateral(a, item, inputs[0], &left_producer, &left_use)?;
            }
            if let Producer::Unnest(rows) = &item.producer {
                let mut candidates = Vec::new();
                for r in self.records.values() {
                    if r.address.kind == "unnest"
                        && nth(r.get("layout")?, 2)?.address() == Some(&record.address)
                    {
                        candidates.push(r);
                    }
                }
                need(position == 1 && candidates.len() == 1, "EXPORT_UNNEST")?;
                let raw = candidates[0];
                need(
                    *raw.get("position")? == Value::Int(rows.unnest.r#ref.position)
                        && length(raw.get("fields")?)? == rows.columns.len(),
                    "EXPORT_UNNEST",
                )?;
                let definitions: Vec<_> = (self.plan.bindings.definitions.iter())
                    .filter(|d| Arc::ptr_eq(&d.r#ref, &rows.unnest.definition))
                    .cloned()
                    .collect();
                need(
                    definitions.len() == 1 && definitions[0].exports.len() == rows.columns.len(),
                    "EXPORT_UNNEST_CHILDREN",
                )?;
                need(
                    (rows.columns.iter().zip(&definitions[0].exports)).all(|(child, port)| {
                        plan_ref_key(&child.column.terminal) == key(&port.r#ref)
                    }),
                    "EXPORT_UNNEST_CHILDREN",
                )?;
                let fields = items(raw.get("fields")?)?.to_vec();
                let outputs = items(raw.get("outputs")?)?.to_vec();
                if fields.len() != outputs.len() || fields.len() != rows.columns.len() {
                    return raise("ValueError");
                }
                for (ordinal, ((field_address, port_address), child)) in
                    fields.iter().zip(&outputs).zip(&rows.columns).enumerate()
                {
                    let (field, port) = (
                        at(self.records, field_address)?,
                        at(self.records, port_address)?,
                    );
                    let realization = (child.column.realization.as_deref())
                        .ok_or(SchemaError::Python("AttributeError"))?;
                    let logical =
                        crate::_project::project_compiled_build::realized_strict(realization);
                    let storage = |name: &str| -> R<Value> {
                        match realization.storage.get(name) {
                            Some(pyvalue::json::Value::Int(i)) => Ok(Value::Int(
                                crate::_project::project_compiled_build::pyint(i)?,
                            )),
                            Some(_) => raise("TypeError"),
                            None => raise("KeyError"),
                        }
                    };
                    let ok = *field.get("source")? == Value::Address(raw.address.clone())
                        && *field.get("ordinal")? == Value::Int(ordinal as i64)
                        && *field.get("logical")? == logical
                        && *field.get("decimal")?
                            == if realization.tag == "Decimal" {
                                Value::Tuple(vec![storage("precision")?, storage("scale")?])
                            } else {
                                Value::None
                            }
                        && *field.get("meaning")?
                            == if matches!(realization.tag.as_str(), "Timestamp" | "UUID") {
                                s(&realization.tag)
                            } else {
                                Value::None
                            }
                        && *port.get("logical")? == logical
                        && *port.get("owner")? == Value::Address(raw.address.clone())
                        && *port.get("source")? == *field_address
                        && *port.get("ordinal")? == Value::Int(ordinal as i64)
                        && *field.get("physical")?
                            == s(&crate::_project::project_compiled_build::physical(
                                realization,
                            )?);
                    need(ok, "EXPORT_UNNEST_FIELD")?;
                }
                self.unit_map.insert(key(rows), raw.address.clone());
            }
            let expected = self.produced(&producer).map_or(Value::None, Value::Address);
            need(
                *use_record.get("producer")? == expected
                    && *use_record.get("ordinal")? == Value::Int(position as i64)
                    && nth(&nth(record.get("layout")?, 2)?, position)? == s(&item.symbol.name),
                "EXPORT_JOIN_INPUT",
            )?;
            contexts.push((key(&item.symbol), producer, a.clone()));
        }
        for (a, equality) in items(record.get("equalities")?)?
            .iter()
            .zip(&unit.equalities)
        {
            let described = at(self.records, a)?;
            let (_, p0, u0) = contexts[0].clone();
            let (_, p1, u1) = contexts
                .get(1)
                .cloned()
                .ok_or(SchemaError::Python("IndexError"))?;
            self.check_read(
                described.get("left")?,
                &equality.left,
                Some(&p0),
                &u0,
                "value",
            )?;
            self.check_read(
                described.get("right")?,
                &equality.right,
                Some(&p1),
                &u1,
                "value",
            )?;
        }
        need(
            matches!(record.get("predicate")?, Value::None) == unit.predicate.is_none(),
            "EXPORT_JOIN_PREDICATE",
        )?;
        if let Some(predicate) = &unit.predicate {
            let child = record.get("predicate")?.clone();
            self.check_scalar(&child, predicate, None, &Value::None, Some(&contexts))?;
        }
        for (a, column) in items(record.get("outputs")?)?.iter().zip(&unit.columns) {
            let port = at(self.records, a)?;
            let (scope, read, label) = match column {
                JoinOutput::Withheld(withheld) => {
                    need(
                        super::_hidden_unnest_port(self.records, port)?
                            && *port.get("ordinal")? == Value::Int(withheld.position),
                        "EXPORT_UNNEST_HIDDEN",
                    )?;
                    continue;
                }
                JoinOutput::Column(c) => (c.scope.as_ref().map(key), &c.read, &c.label),
                JoinOutput::Group(c) => (c.read.scope.as_ref().map(key), &c.read, &c.label),
            };
            let value = at(self.records, port.get("source")?)?;
            let matches: Vec<_> = (contexts.iter())
                .filter(|(symbol, _, _)| Some(*symbol) == scope)
                .cloned()
                .collect();
            need(
                matches.len() == 1 && *port.get("label")? == s(label),
                "EXPORT_JOIN_COLUMN",
            )?;
            let (_, producer, r#use) = &matches[0];
            self.check_read(value.get("input")?, read, Some(producer), r#use, "value")?;
        }
        Ok(())
    }

    fn check_unit_body(&mut self, record: &'a Record, unit: &Body) -> R<()> {
        let kind = record.address.kind.clone();
        if kind == "join" {
            let Body::Unit(Unit::Join(join)) = unit else {
                return need(false, "EXPORT_JOIN").map_err(Into::into);
            };
            return self.check_join(record, join);
        }
        if kind == "set" {
            let Body::Unit(Unit::Set(unit)) = unit else {
                return need(false, "EXPORT_SET").map_err(Into::into);
            };
            need(
                *record.get("kind")? == s(unit.kind.value())
                    && *record.get("quantifier")? == s(unit.quantifier.value())
                    && length(record.get("operands")?)? == unit.operands.len()
                    && length(record.get("outputs")?)? == unit.columns.len(),
                "EXPORT_SET",
            )?;
            for (position, (address, operand)) in items(record.get("operands")?)?
                .iter()
                .zip(&unit.operands)
                .enumerate()
            {
                let r#use = at(self.records, address)?;
                let producer = Source::of(&operand.producer);
                let expected = self.produced(&producer).map_or(Value::None, Value::Address);
                need(
                    r#use.get("consumer")?.address() == Some(&record.address)
                        && *r#use.get("ordinal")? == Value::Int(position as i64)
                        && *r#use.get("producer")? == expected
                        && nth(&nth(record.get("layout")?, 2)?, position)?
                            == s(&operand.symbol.name),
                    "EXPORT_SET_OPERAND",
                )?;
                for (index, port_address) in items(record.get("outputs")?)?.iter().enumerate() {
                    let port = at(self.records, port_address)?;
                    let value = at(self.records, port.get("source")?)?;
                    let column = unit
                        .columns
                        .get(index)
                        .ok_or(SchemaError::Python("IndexError"))?;
                    need(*port.get("label")? == s(&column.label), "EXPORT_SET_LABEL")?;
                    let read = operand
                        .columns
                        .get(index)
                        .ok_or(SchemaError::Python("IndexError"))?;
                    self.check_read(
                        &nth(value.get("inputs")?, position)?,
                        read,
                        Some(&producer),
                        address,
                        "value",
                    )?;
                }
            }
            return Ok(());
        }
        if kind == "table_function" || kind == "values" {
            let Body::Unit(Unit::Values(unit)) = unit else {
                return need(
                    false,
                    if kind == "values" {
                        "EXPORT_VALUES"
                    } else {
                        "EXPORT_TABLE_FUNCTION"
                    },
                )
                .map_err(Into::into);
            };
            let position = self
                .index_of
                .get(&key(unit))
                .copied()
                .ok_or(SchemaError::Python("KeyError"))?;
            let layout = Value::Tuple(vec![
                unit.symbol.as_ref().map_or(Value::None, |sym| s(&sym.name)),
                Value::Tuple(unit.cte_columns.iter().map(|c| s(&c.name)).collect()),
                s(&unit.scope.name),
                Value::Bool(unit.r#final),
                Value::Int(position),
            ]);
            let mut consumed = false;
            for r in self.group("use") {
                if r.get("consumer")?.address() == Some(&record.address) {
                    consumed = true;
                }
            }
            if kind == "table_function" {
                return self.check_table_function(record, unit, layout, consumed);
            }
            let fields = items(record.get("fields")?)?.to_vec();
            need(
                fields.len() == unit.columns.len()
                    && unit.columns.len() == length(record.get("outputs")?)?
                    && !consumed
                    && *record.get("layout")? == layout
                    && length(record.get("rows")?)? == unit.rows.len(),
                "EXPORT_VALUES",
            )?;
            let outputs = items(record.get("outputs")?)?.to_vec();
            for ((column, field), port_address) in unit.columns.iter().zip(&fields).zip(&outputs) {
                let field = at(self.records, field)?;
                let realization = &column.realization;
                need(
                    *field.get("label")? == s(&column.source.source.name)
                        && *field.get("logical")?
                            == crate::_project::project_compiled_build::realized_strict(
                                realization,
                            )
                        && *field.get("physical")?
                            == s(&crate::_project::project_compiled_build::physical(
                                realization,
                            )?)
                        && *at(self.records, port_address)?.get("label")? == s(&column.label),
                    "EXPORT_VALUES_COLUMN",
                )?;
            }
            for (row, cells) in unit.rows.iter().zip(items(record.get("rows")?)?.iter()) {
                let cells = items(cells)?;
                if cells.len() != row.len() || row.len() != unit.columns.len() {
                    return raise("ValueError");
                }
                let mut ok = true;
                for ((value, cell), column) in row.iter().zip(cells.iter()).zip(&unit.columns) {
                    let expected = crate::_project::project_compiled_build::values_cell(value);
                    ok = match expected {
                        None => matches!(cell, Value::None),
                        Some(expected) => match cell {
                            Value::Scalar(c) => {
                                let expected = Scalar {
                                    tag: c.tag.clone(),
                                    value: expected,
                                };
                                c.tag == column.realization.tag
                                    && same_value(&_scalar_value(c), &_scalar_value(&expected))
                                        .map_err(|_| SchemaError::Python("TypeError"))?
                            }
                            _ => false,
                        },
                    };
                    if !ok {
                        break;
                    }
                }
                need(ok, "EXPORT_VALUES_ROW")?;
            }
            return Ok(());
        }
        let (producer, columns): (Source, Vec<ColumnRef>) = match unit {
            Body::Select(u) => (
                _Export::<NoExec>::select_producer(&u.scan),
                u.columns.iter().cloned().map(ColumnRef::Select).collect(),
            ),
            Body::Unit(Unit::Row(u)) => (
                _Export::<NoExec>::producer(&u.scan),
                u.columns.iter().cloned().map(ColumnRef::Row).collect(),
            ),
            Body::Unit(Unit::Result(u)) => (
                _Export::<NoExec>::producer(&sql::Scan::Result(u.scan.clone())),
                u.columns.iter().cloned().map(ColumnRef::Result).collect(),
            ),
            _ => return raise("AttributeError"),
        };
        let producer_address = self.produced(&producer).map_or(Value::None, Value::Address);
        let uses = self.uses_of(&record.address)?;
        need(
            uses.len() == 1 && *uses[0].get("producer")? == producer_address,
            "EXPORT_INPUT",
        )?;
        let r#use = Value::Address(uses[0].address.clone());
        let mut definitions: HashMap<usize, Value> = HashMap::new();
        if kind == "window" {
            let Body::Unit(Unit::Row(row)) = unit else {
                return Err(
                    pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                        "COMPILED_EXPORT_WINDOW_STAGE",
                    )
                    .into(),
                );
            };
            let declared = items(record.get("definitions")?)?.to_vec();
            let stage = row.window.clone();
            need(
                stage
                    .as_ref()
                    .is_some_and(|stage| declared.len() == stage.definitions.len()),
                "EXPORT_WINDOW_STAGE",
            )?;
            let stage = stage.expect("checked");
            for (a, d) in declared.iter().zip(&stage.definitions) {
                definitions.insert(key(&d.symbol), a.clone());
            }
            for (a, d) in declared.iter().zip(&stage.definitions) {
                let described = at(self.records, a)?;
                need(
                    *described.get("ordinal")? == Value::Int(d.index)
                        && *described.get("label")? == s(&d.label),
                    "EXPORT_WINDOW_DEFINITION",
                )?;
                let columns: Vec<_> = (stage.columns.iter())
                    .filter(|c| {
                        c.specification
                            .symbol
                            .as_ref()
                            .is_some_and(|sym| Arc::ptr_eq(sym, &d.symbol))
                    })
                    .collect();
                need(!columns.is_empty(), "EXPORT_WINDOW_UNUSED_DEFINITION")?;
                let policy = (self.plan.window_policies.iter())
                    .find(|p| Arc::ptr_eq(&p.r#ref, &columns[0].window.policy))
                    .cloned()
                    .ok_or(SchemaError::Python("StopIteration"))?;
                self.check_window_spec(
                    described.get("specification")?,
                    &d.specification,
                    &policy,
                    Some(&producer),
                    &r#use,
                    &definitions,
                )?;
            }
        }
        // The original terminal remains positional even when labels repeat; a collected
        // terminal's port keeps its let's field name (S09).
        let outputs = items(record.get("outputs")?)?.to_vec();
        need(outputs.len() == columns.len(), "EXPORT_COLUMNS")?;
        let collected = kind == "result"
            && match unit {
                Body::Unit(Unit::Result(u)) => {
                    let reference = u.definition.original.r#ref();
                    (self.plan.collects.iter())
                        .any(|c| key(&c.producer) == plan_ref_key(&reference))
                }
                _ => false,
            };
        for (address, actual) in outputs.iter().zip(&columns) {
            let port = at(self.records, address)?;
            let label = if collected {
                actual.export_name()?
            } else {
                actual.port_label().to_owned()
            };
            need(*port.get("label")? == s(&label), "EXPORT_COLUMN_LABEL")?;
            self.check_column(
                record,
                port,
                actual,
                &producer,
                &producer_address,
                &r#use,
                &definitions,
            )?;
        }
        if kind == "aggregate" {
            let Body::Unit(Unit::Row(row)) = unit else {
                return Err(
                    pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                        "COMPILED_EXPORT_AGGREGATE_STAGE",
                    )
                    .into(),
                );
            };
            let Some(stage) = &row.aggregation else {
                return raise("AttributeError");
            };
            let risk = crate::_project::project_compiled_build::aggregate_risk_law(stage)?;
            need(
                *record.get("risk_law")? == risk.map_or(Value::None, s),
                "EXPORT_AGGREGATE_RISK_LAW",
            )?;
            // shortcut: `tuple(stage.keys) + tuple(stage.values) == unit.columns` compares the
            // value columns by identity and the keys by count; upgrade if a stage's keys diverge.
            let values_same = row.columns.len() == stage.keys.len() + stage.values.len()
                && (row.columns[stage.keys.len()..].iter().zip(&stage.values))
                    .all(|(c, v)| matches!(c, RowColumn::AggregateValue(c) if Arc::ptr_eq(c, v)));
            need(
                *record.get("mode")? == s(&stage.mode)
                    && stage.sets == compiled_grouping_sets(self.records, &record.address)?
                    && stage.empty_input
                        == if stage.mode == "grouped" && !stage.sets.iter().any(Vec::is_empty) {
                            "no_groups"
                        } else {
                            "one_global_row"
                        }
                    && length(record.get("keys")?)? == stage.keys.len()
                    && length(record.get("values")?)? == stage.values.len()
                    && values_same,
                "EXPORT_AGGREGATE_STAGE",
            )?;
        }
        if kind == "result" {
            let Body::Unit(Unit::Result(result)) = unit else {
                return Err(
                    pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                        "COMPILED_EXPORT_RESULT_BODY",
                    )
                    .into(),
                );
            };
            need(
                *record.get("distinct")? == Value::Bool(result.distinct.is_some()),
                "EXPORT_DISTINCT",
            )?;
            need(
                *record.get("limit")?
                    == result
                        .limit
                        .as_ref()
                        .map_or(Value::None, |l| match l.value {
                            LimitValue::Static(value) => Value::Int(value),
                            LimitValue::Parameter(_) => Value::None,
                        }),
                "EXPORT_LIMIT",
            )?;
            if let Some(limit) = &result.limit
                && let Some(leaf) = limit.parameter()
            {
                let read = limit.limit.parameter.as_ref();
                self.check_count(record.get("limit_literal")?, leaf, read)?;
            } else if let Some(limit) = &result.limit {
                let literal = at(self.records, record.get("limit_literal")?)?;
                let index = py_index(
                    self.plan.literal_sites.len(),
                    position(literal.get("site")?)?,
                )?;
                need(
                    limit.limit.literal().map(|literal| literal.raw())
                        == Some(self.plan.literal_sites[index].position.literal.raw()),
                    "EXPORT_LIMIT_SITE",
                )?;
            }
            let expected: Vec<_> = result
                .order
                .as_ref()
                .map_or_else(Vec::new, |o| o.items.clone());
            let ordering = items(record.get("ordering")?)?.to_vec();
            need(ordering.len() == expected.len(), "EXPORT_ORDER")?;
            for (described, item) in ordering.iter().zip(&expected) {
                need(
                    length(described)? == 3
                        && nth(described, 1)? == s(&item.direction)
                        && nth(described, 2)? == s(item.nulls.value()),
                    "EXPORT_ORDER_ITEM",
                )?;
                self.check_read(
                    &nth(described, 0)?,
                    &item.read,
                    Some(&producer),
                    &r#use,
                    "value",
                )?;
            }
        }
        if kind == "row" {
            let predicate = match unit {
                Body::Unit(Unit::Row(row)) => row.predicate.clone(),
                _ => None,
            };
            need(
                matches!(record.get("predicate")?, Value::None) == predicate.is_none(),
                "EXPORT_PREDICATE",
            )?;
            if let Some(predicate) = predicate {
                let child = record.get("predicate")?.clone();
                self.check_scalar(&child, &predicate.value, Some(&producer), &r#use, None)?;
            }
        }
        Ok(())
    }
}

impl<'a> Check<'a> {
    fn check_table_function(
        &mut self,
        record: &'a Record,
        unit: &pietto_emit::_project::project_sql_emission_values::ValuesBody,
        layout: Value,
        consumed: bool,
    ) -> R<()> {
        use pietto_project_core::_project::module_catalog::occ_def_raw;
        use pietto_qbir::_project::project_query_block_ir_verification::table_function_facts;
        let owner = unit.definition.original.entry.owner().clone();
        let authored = self
            .ast
            .cast::<pietto_ast::ast_nodes::TableFunctionRelationDef>(occ_def_raw(
                &owner.definition,
            ));
        let facts = authored.and_then(|a| table_function_facts(self.ast, a));
        let fields = items(record.get("fields")?)?.to_vec();
        let [field] = fields.as_slice() else {
            return raise("ValueError");
        };
        let field = at(self.records, field)?;
        let [column] = unit.columns.as_slice() else {
            return raise("ValueError");
        };
        let ok = match (facts, authored) {
            (Some((function, (start, stop, step), _)), Some(authored)) => {
                let expected = vec![start, stop, step];
                let cells: Vec<Option<i64>> = items(record.get("arguments")?)?
                    .iter()
                    .map(|cell| match cell {
                        Value::Scalar(c) => match c.value {
                            ScalarValue::Int(i) => Some(i),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect();
                let name = self.ast.get(authored).name.clone();
                unit.function.as_deref() == Some(function)
                    && *record.get("function")? == s(function)
                    && unit.arguments == expected
                    && cells == expected.iter().copied().map(Some).collect::<Vec<_>>()
                    && *field.get("label")? == s(&name)
                    && name == unit.scope.name
                    && *at(self.records, &nth(record.get("outputs")?, 0)?)?.get("label")?
                        == s(&column.label)
                    && !consumed
                    && *record.get("layout")? == layout
            }
            _ => false,
        };
        need(ok, "EXPORT_TABLE_FUNCTION")?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn check_column(
        &mut self,
        record: &'a Record,
        port: &'a Record,
        actual: &ColumnRef,
        producer: &Source,
        producer_address: &Value,
        r#use: &Value,
        definitions: &HashMap<usize, Value>,
    ) -> R<()> {
        let source = port.get("source")?.clone();
        let p = Some(producer);
        match actual {
            ColumnRef::Row(RowColumn::Carry(c)) => {
                self.check_read(&source, &c.read, p, r#use, "value")
            }
            ColumnRef::Row(RowColumn::AggregateKey(c)) => {
                self.check_read(&source, &c.read, p, r#use, "value")
            }
            ColumnRef::Row(RowColumn::AggregateProjection(c)) => {
                self.check_read(&source, &c.read, p, r#use, "value")
            }
            ColumnRef::Row(RowColumn::WindowProjection(c)) => {
                self.check_read(&source, &c.read, p, r#use, "value")
            }
            ColumnRef::Row(RowColumn::ResultGroup(c))
            | ColumnRef::Result(RC::ResultGroupColumn(c)) => {
                self.check_read(&source, &c.read, p, r#use, "value")
            }
            ColumnRef::Result(RC::ResultColumn(c)) => {
                self.check_read(&source, &c.read, p, r#use, "value")
            }
            ColumnRef::Row(RowColumn::Collect(c)) => {
                need(record.address.kind == "row", "EXPORT_COLLECT")?;
                self.check_collect(port, c, p, r#use)
            }
            ColumnRef::Row(RowColumn::Value(c)) => {
                self.check_scalar(&source, &c.value, p, r#use, None)
            }
            ColumnRef::Row(RowColumn::Window(c)) => {
                let value = at(self.records, &source)?;
                need(
                    value.address.kind == "window_value"
                        && *value.get("function")? == s(&c.function)
                        && *value.get("selected")? == Value::Bool(c.selected)
                        && length(value.get("inputs")?)? == c.inputs.len()
                        && length(value.get("arguments")?)? == c.arguments.len(),
                    "EXPORT_WINDOW_VALUE",
                )?;
                let declared: Vec<_> = (self.plan.window_arguments.iter())
                    .filter(|a| Arc::ptr_eq(&a.window, &c.window.r#ref))
                    .cloned()
                    .collect();
                let described = items(value.get("arguments")?)?.to_vec();
                if declared.len() != described.len() {
                    return raise("ValueError");
                }
                for ((pair_value, item), original) in
                    described.iter().zip(&c.arguments).zip(&declared)
                {
                    let (role, a) = super::pair(pair_value)?;
                    need(
                        role == s(&item.role) && item.role == original.role.value(),
                        "EXPORT_WINDOW_ARGUMENT_ROLE",
                    )?;
                    if let Some(leaf) = &item.parameter {
                        let is_source = |o: &Original| matches!(o, Original::WindowArgument(w) if Arc::ptr_eq(w, original));
                        let ok = match &original.parameter {
                            None => false,
                            Some(parameter) => {
                                is_source(&leaf.original)
                                    && is_source(&leaf.r#use.original)
                                    && matches!(&leaf.r#use.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, parameter))
                                    && at(self.records, &a)?.address.kind == "parameter_read"
                                    && *at(self.records, &a)?.get("parameter")?
                                        == addr("parameter", parameter.ordinal as usize)
                                    && {
                                        let natives = self.group("native_use");
                                        if natives.len() != self.artifact.parameter_uses.len() {
                                            return raise("ValueError");
                                        }
                                        let mut any = false;
                                        for (u, native) in
                                            self.artifact.parameter_uses.iter().zip(natives)
                                        {
                                            if Arc::ptr_eq(u, &leaf.r#use)
                                                && *native.get("slot")? == a
                                            {
                                                any = true;
                                                break;
                                            }
                                        }
                                        any
                                    }
                            }
                        };
                        need(ok, "EXPORT_WINDOW_PARAMETER")?;
                    } else if let Some(read) = &item.read {
                        self.check_read(&a, read, p, r#use, "value")?;
                    } else {
                        let node =
                            crate::_project::project_compiled_build::window_argument_literal(
                                &original.expression,
                            )?;
                        let positions: Vec<usize> = (self.plan.literal_sites.iter().enumerate())
                            .filter(|(_, site)| site.position.literal.raw().index() == node)
                            .map(|(i, _)| i)
                            .collect();
                        let ok = positions.len() == 1
                            && *at(self.records, &a)?.get("site")? == addr("site", positions[0]);
                        need(ok, "EXPORT_WINDOW_ARGUMENT_SITE")?;
                    }
                }
                let policy = (self.plan.window_policies.iter())
                    .find(|policy| Arc::ptr_eq(&policy.r#ref, &c.window.policy))
                    .cloned()
                    .ok_or(SchemaError::Python("StopIteration"))?;
                self.check_window_spec(
                    value.get("specification")?,
                    &c.specification,
                    &policy,
                    p,
                    r#use,
                    definitions,
                )?;
                let guard = c.guard.as_ref();
                if let Some((guard, leaf)) =
                    guard.and_then(|guard| Some((guard, guard.parameter.as_ref()?)))
                {
                    let frame = at(self.records, value.get("specification")?)?.get("frame")?;
                    let (bound, read) = match guard.side {
                        FrameSide::Before => (2, policy.frame_parameters.last()),
                        FrameSide::After => (1, policy.frame_parameters.first()),
                    };
                    self.check_count(&nth(&nth(frame, bound)?, 1)?, leaf, read)?;
                }
                Ok(())
            }
            ColumnRef::Row(RowColumn::AggregateValue(c)) => {
                let value = at(self.records, &source)?;
                let expected = match &c.argument {
                    None => 0,
                    Some(_)
                        if matches!(
                            c.function.as_str(),
                            "string_agg" | "quantile" | "filtered_sum"
                        ) =>
                    {
                        2
                    }
                    Some(_) => 1 + c.extra_arguments.len(),
                };
                let arguments = items(value.get("arguments")?)?.to_vec();
                let order_by = items(value.get("order_by")?)?.to_vec();
                need(
                    value.address.kind == "aggregate_value"
                        && *value.get("function")? == s(c.recorded_function())
                        && arguments.len() == expected
                        && order_by.len() == c.order_by.len()
                        && c.flags == compiled_flag_keys(self.records, &value.address)?,
                    "EXPORT_AGGREGATE",
                )?;
                if let Some(argument) = &c.argument {
                    self.check_scalar(&nth(value.get("arguments")?, 0)?, argument, p, r#use, None)?;
                }
                if let Some(delimiter) = &c.delimiter {
                    self.check_scalar(
                        &nth(value.get("arguments")?, 1)?,
                        delimiter,
                        p,
                        r#use,
                        None,
                    )?;
                }
                for (address, extra) in arguments.iter().skip(1).zip(&c.extra_arguments) {
                    self.check_scalar(address, extra, p, r#use, None)?;
                }
                for (order, address) in c.order_by.iter().zip(&order_by) {
                    let item = at(self.records, address)?;
                    need(
                        *item.get("direction")? == s(&order.direction)
                            && *item.get("nulls")? == s(order.nulls.value()),
                        "EXPORT_AGGREGATE_ORDER",
                    )?;
                    let child = item.get("value")?.clone();
                    self.check_scalar(&child, &order.value, p, r#use, None)?;
                }
                Ok(())
            }
            ColumnRef::Select(SC::SQLLiteralColumn(c)) => match &c.value {
                Some(value) => {
                    self.check_scalar(&source, &literal_column_value(value), p, r#use, None)
                }
                None => {
                    let (Source::Select(select), Some(carried)) = (producer, &c.producer) else {
                        return Err(pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                            "COMPILED_EXPORT_LITERAL_CARRY",
                        )
                        .into());
                    };
                    let read = at(self.records, &source)?;
                    let pointed = at(self.records, read.get("port")?)?;
                    let positions: Vec<usize> = (select.columns.iter().enumerate())
                        .filter(|(_, col)| {
                            Arc::ptr_eq(
                                &crate::_project::project_compiled_build::select_export(col).r#ref,
                                &carried.canonical.r#ref,
                            )
                        })
                        .map(|(i, _)| i)
                        .collect();
                    need(
                        positions.len() == 1
                            && read.address.kind == "read"
                            && *read.get("use")? == *r#use
                            && *pointed.get("owner")? == *producer_address
                            && *pointed.get("ordinal")? == Value::Int(positions[0] as i64),
                        "EXPORT_LITERAL_CARRY",
                    )?;
                    Ok(())
                }
            },
            ColumnRef::Select(SC::SQLColumn(c)) => {
                let read = at(self.records, &source)?;
                let pointed = at(self.records, read.get("port")?)?;
                let positions: Vec<usize> = match producer {
                    Source::Bound(bound) => (bound.fields.iter().enumerate())
                        .filter(|(_, f)| Arc::ptr_eq(f, &c.source_field))
                        .map(|(i, _)| i)
                        .collect(),
                    Source::Select(select) => (select.columns.iter().enumerate())
                        .filter(|(_, col)| {
                            c.input_port.producer_port.as_ref().is_some_and(|p| {
                                Arc::ptr_eq(
                                    &crate::_project::project_compiled_build::select_export(col)
                                        .r#ref,
                                    p,
                                )
                            })
                        })
                        .map(|(i, _)| i)
                        .collect(),
                    _ => return raise("AttributeError"),
                };
                need(
                    positions.len() == 1
                        && *read.get("use")? == *r#use
                        && *pointed.get("ordinal")? == Value::Int(positions[0] as i64),
                    "EXPORT_PROJECTION",
                )?;
                Ok(())
            }
        }
    }
}

/// py: `_project/project_compiled_verification.py:3341`: read the original complete inventory,
/// without calling the exporter. `guarded` is the guard preparation (`None` for a plain artifact),
/// `refinement` the export's `RefinedQuery`.
pub fn verify_export<E: ExecArtifactPort>(
    description: &Description,
    ast: &Ast,
    artifact: &EmissionArtifactBase,
    guarded: Option<&E::GuardedPreparation>,
    refinement: Option<&E::RefinedQuery>,
    exec: &E,
) -> R<()> {
    let view = exec
        .inspect(artifact, guarded)
        .map_err(|_| SchemaError::Python("BindingError"))?;
    verify_description(description, exec)?;
    let records = description.by_address();
    verify_view_export(
        description,
        &records,
        &view,
        ast,
        artifact,
        guarded,
        refinement,
        exec,
    )
}

/// `verify_export` of a description that its own check accepted, with its records and with the
/// view of `artifact` that `exec` inspected.
#[allow(clippy::too_many_arguments)]
pub(crate) fn verify_view_export<E: ExecArtifactPort>(
    description: &Description,
    records: &Records,
    view: &[String],
    ast: &Ast,
    artifact: &EmissionArtifactBase,
    guarded: Option<&E::GuardedPreparation>,
    refinement: Option<&E::RefinedQuery>,
    exec: &E,
) -> R<()> {
    use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let original = &artifact.request;
    let plan = original
        .plan()
        .map_err(|_| SchemaError::Python("ValueError"))?;
    let mut grouped: HashMap<&'static str, Vec<&Record>> = HashMap::new();
    for (kind, _) in FIELDS.iter() {
        grouped.insert(kind, Vec::new());
    }
    for record in records.values() {
        if let Some(group) = grouped.get_mut(record.address.kind.as_str()) {
            group.push(record);
        }
    }
    let mut check = Check {
        ast,
        artifact,
        plan: plan.clone(),
        records,
        grouped,
        expected_declarations: HashMap::new(),
        source_map: HashMap::new(),
        unit_map: HashMap::new(),
        inline_units: HashSet::new(),
        inline_seen: HashSet::new(),
        capture_seen: HashSet::new(),
        current_units: Vec::new(),
        capture_context: Vec::new(),
        predicate_values: HashMap::new(),
        any_inputs: HashMap::new(),
        list_inputs: HashMap::new(),
        index_of: HashMap::new(),
    };
    let target = *check
        .group("target")
        .first()
        .ok_or(SchemaError::Python("IndexError"))?;
    let accepted = String::from_utf8(original.accepted_bytes.clone())
        .map_err(|_| SchemaError::Python("UnicodeDecodeError"))?;
    need(
        target.values.get(..3)
            == Some(&[s(&original.family), s(&original.release), s(&accepted)][..]),
        "EXPORT_TARGET",
    )?;
    let sources = check.group("source").to_vec();
    need(sources.len() == original.sources.len(), "EXPORT_SOURCES")?;
    for (record, source) in sources.iter().zip(&original.sources) {
        check.source_map.insert(key(source), record.address.clone());
        need(
            *record.get("namespace")? == s(&source.namespace)
                && *record.get("name")? == s(&source.name),
            "EXPORT_SOURCE",
        )?;
        let fields = items(record.get("fields")?)?.to_vec();
        need(fields.len() == source.fields.len(), "EXPORT_FIELDS")?;
        for (address, actual) in fields.iter().zip(&source.fields) {
            let described = at(records, address)?;
            let representation = String::from_utf8(actual.representation.clone())
                .map_err(|_| SchemaError::Python("UnicodeDecodeError"))?;
            let meaning = if actual.scalar_meaning.is_some() {
                _Export::<NoExec>::source_meaning_of(actual)?
            } else {
                Value::None
            };
            need(
                described.values
                    == vec![
                        Value::Address(record.address.clone()),
                        Value::Int(actual.ordinal),
                        s(&actual.name),
                        s(&actual.column),
                        Value::Tuple(vec![
                            s(enums::recorded_field(&actual.field.evidence.resolved_type)),
                            s(actual.field.effective_nullability.value()),
                        ]),
                        s(&representation),
                        actual.decimal.as_ref().map_or(Value::None, |d| {
                            Value::Tuple(vec![Value::Int(d.precision), Value::Int(d.scale)])
                        }),
                        meaning,
                    ],
                "EXPORT_FIELD",
            )?;
        }
    }
    let premises = check.group("premise").to_vec();
    need(premises.len() == original.premises.len(), "EXPORT_PREMISES")?;
    let references =
        pietto_emit::_project::project_sql_emission_scopes::reference_source_ports(&plan);
    for (record, premise) in premises.iter().zip(&original.premises) {
        let ok = *record.get("position")? == Value::Int(premise.position)
            && *record.get("key")? == s(&premise.key)
            && match record.get("value")? {
                Value::Str(text) => text.as_bytes() == premise.value.as_slice(),
                _ => return raise("AttributeError"),
            };
        need(ok, "EXPORT_PREMISE")?;
        let scope = record.get("scope")?;
        match &premise.scope {
            PremiseScope::Statement => need(*scope == s("statement"), "EXPORT_PREMISE_SCOPE")?,
            PremiseScope::Expression(owner, context) => {
                need(
                    scope.tuple().is_some_and(|t| t.len() == 2),
                    "EXPORT_PREMISE_SCOPE",
                )?;
                let described_owner = at(records, &nth(scope, 0)?)?;
                let described_context = at(records, &nth(scope, 1)?)?;
                need(
                    described_owner.values == owner_values(owner),
                    "EXPORT_PREMISE_OWNER",
                )?;
                let pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite::ProjectSQLExpressionSite(site) = context else {
                    return raise("AttributeError");
                };
                need(
                    described_context.values.get(1..5)
                        == Some(
                            &[
                                s(context.r#ref().kind.value()),
                                Value::Int(context.r#ref().position),
                                s(site.block.kind.value()),
                                Value::Int(site.block.position),
                            ][..],
                        ),
                    "EXPORT_PREMISE_CONTEXT",
                )?;
                let expected: Vec<_> = (references.values())
                    .filter(|(expression, _)| expression.site() == *context)
                    .map(|(_, port)| port.field.clone())
                    .collect();
                let fields = items(described_context.get("fields")?)?.to_vec();
                need(fields.len() == expected.len(), "EXPORT_CONTEXT_FIELDS")?;
                for (address, field) in fields.iter().zip(&expected) {
                    let described = at(records, address)?;
                    let source = (original.sources)
                        .get(py_index(
                            original.sources.len(),
                            position(described.get("source")?)?,
                        )?)
                        .expect("indexed");
                    let ordinal =
                        py_index(source.fields.len(), index_of(described.get("ordinal")?)?)?;
                    need(
                        Arc::ptr_eq(&source.fields[ordinal].field, field),
                        "EXPORT_CONTEXT_FIELD",
                    )?;
                }
            }
            PremiseScope::Source(owner) => {
                need(
                    at(records, scope)?.values == owner_values(owner),
                    "EXPORT_PREMISE_OWNER",
                )?;
            }
            _ => return raise("AttributeError"),
        }
    }
    need(
        check.group("site").len() == plan.literal_sites.len(),
        "EXPORT_SITES",
    )?;
    for (record, source) in sources.iter().zip(&original.sources) {
        check.check_declaration(record.get("declaration")?, &source.owner)?;
    }
    let premises = request_premises(original).and_then(Result::ok);
    need(premises.is_some(), "EXPORT_RELIANCE_INVENTORY")?;
    let premises = premises.unwrap_or_default();
    let mut original_keys = Vec::new();
    let mut key_seen = HashSet::new();
    for source in &original.sources {
        let definitions: Vec<_> = (plan.bindings.definitions.iter())
            .filter(|d| Arc::ptr_eq(&d.entry.owner(), &source.owner))
            .collect();
        need(definitions.len() == 1, "EXPORT_SOURCE_KEYS")?;
        for unique in &definitions[0].entry.active_properties().relational.keys {
            for fact in &unique.supports {
                use pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport as F;
                let F::CandidateKeyFact(fact) = fact else {
                    return raise("AttributeError");
                };
                for support in &fact.supports {
                    if key_seen.insert(key(support)) {
                        original_keys.push((source.clone(), support.clone()));
                    }
                }
            }
        }
        for support in relied_evidence(&plan, &premises, &source.owner) {
            if key_seen.insert(key(&support)) {
                original_keys.push((source.clone(), support));
            }
        }
    }
    let uniques = check.group("source_unique").to_vec();
    need(
        uniques.len() == original_keys.len(),
        "EXPORT_SOURCE_KEY_INVENTORY",
    )?;
    for (record, (source, support)) in uniques.iter().zip(&original_keys) {
        check.check_declaration(record.get("shape")?, &support.declaration.shape_occurrence)?;
        let ok = record.get("source")?.address() == check.source_map.get(&key(source))
            && *record.get("position")?
                == Value::Int(support.identity.declaration.shape_item_position)
            && {
                let mut ordinals = Vec::new();
                for a in items(record.get("fields")?)?.iter() {
                    ordinals.push(at(records, a)?.get("ordinal")?.clone());
                }
                ordinals
                    == (support.determinants.iter())
                        .map(|d| Value::Int(d.source_field_identity().field_position))
                        .collect::<Vec<_>>()
            }
            && record.values.len() >= 4
            && record.values[record.values.len() - 4..]
                == [
                    s(support.null_policy.value()),
                    s(support.origin.value()),
                    s(support.trust.value()),
                    s(support.enforcement.value()),
                ];
        need(ok, "EXPORT_SOURCE_KEY")?;
    }
    let mut relied = Vec::new();
    for (source, facts) in plan.sources.iter().zip(premises) {
        relied.extend(facts.into_iter().map(|fact| (source.clone(), fact)));
    }
    let reliances = check.group("reliance").to_vec();
    need(reliances.len() == relied.len(), "EXPORT_RELIANCE_INVENTORY")?;
    for (record, (source, fact)) in reliances.iter().zip(&relied) {
        let owner = at(records, record.get("source")?)?;
        check.check_declaration(owner.get("declaration")?, &source.source.owner())?;
        let subject = at(records, record.get("subject")?)?;
        let ok = *record.get("roles")?
            == Value::Tuple(fact.roles.iter().map(|role| s(role.value())).collect())
            && match &fact.subject {
                Premise::NonNull(port) | Premise::Collation(port) => {
                    let kind = match &fact.subject {
                        Premise::Collation(_) => "collation",
                        _ => "non_null",
                    };
                    *record.get("kind")? == s(kind)
                        && subject.address.kind == "field"
                        && *subject.get("ordinal")? == Value::Int(port.identity.field_position)
                }
                Premise::Unique(item) => {
                    let position = (original_keys.iter())
                        .find(|(_, support)| support.declaration.unique == *item)
                        .map(|(_, support)| support.identity.declaration.shape_item_position);
                    *record.get("kind")? == s("unique")
                        && subject.address.kind == "source_unique"
                        && position.is_some_and(|at| subject.get("position") == Ok(&Value::Int(at)))
                }
            };
        need(ok, "EXPORT_RELIANCE")?;
    }
    let declared = declared_access(original);
    let access = check.group("access").to_vec();
    need(access.len() == declared.len(), "EXPORT_ACCESS")?;
    for (record, fact) in access.iter().zip(declared) {
        let same = |of: &Value, source: usize, fields: &Value, positions: Vec<i64>| -> R<bool> {
            let mut ordinals = Vec::new();
            for field in items(fields)?.iter() {
                ordinals.push(at(records, field)?.get("ordinal")?.clone());
            }
            let source = check.source_map.get(&key(&original.sources[source]));
            let positions: Vec<_> = positions.into_iter().map(Value::Int).collect();
            Ok(of.address() == source && ordinals == positions)
        };
        let (parent, matches) = (record.get("parent")?, record.get("matches")?);
        let ok = same(
            record.get("source")?,
            fact.source,
            record.get("fields")?,
            fact.fields,
        )? && match fact.parent {
            Some((source, fields)) => same(parent, source, matches, fields)?,
            None => parent.is_none(),
        };
        need(ok, "EXPORT_ACCESS")?;
    }
    let all_literals: Vec<&Record> = (check.group("literal").iter())
        .chain(check.group("null_literal"))
        .copied()
        .collect();
    need(
        all_literals.len() == plan.literal_sites.len(),
        "EXPORT_LITERALS",
    )?;
    let sites = check.group("site").to_vec();
    for (index, (record, site)) in sites.iter().zip(&plan.literal_sites).enumerate() {
        use pietto_ast::ast_nodes::Expr as X;
        let p = &site.position;
        check.check_declaration(record.get("owner")?, &p.owner)?;
        let mut ancestry = Vec::new();
        for (parent, ordinal) in &p.ancestry {
            let name = match parent {
                X::UnaryExpr(_) => "unary",
                X::BinaryExpr(_) => "binary",
                X::ComparisonExpr(_) => "comparison",
                X::IsNullExpr(_) => "null_test",
                X::BetweenExpr(_) => "between",
                X::CallExpr(_) => "call",
                X::ConditionalExpr(_) => "conditional",
                X::MembershipExpr(_) => "membership",
                X::RelationMembershipExpr(_) => "relation_membership",
                X::AnyExpr(_) => "exists",
                X::CastExpr(_) => "cast",
                X::GeneratorExpr(_) => "generator",
                _ => return raise("KeyError"),
            };
            ancestry.push(Value::Tuple(vec![s(name), Value::Int(*ordinal)]));
        }
        need(
            record.values.get(1..)
                == Some(
                    &[
                        s(p.role.value()),
                        Value::Int(index as i64),
                        Value::Tuple(ancestry),
                        s(site.disposition.value()),
                        site.reason.as_ref().map_or(Value::None, |r| s(r.value())),
                    ][..],
                ),
            "EXPORT_SITE",
        )?;
        let mut literals = Vec::new();
        for r in &all_literals {
            if r.get("site")?.address() == Some(&record.address) {
                literals.push(*r);
            }
        }
        need(literals.len() == 1, "EXPORT_SITE_LITERAL")?;
        let literal = literals[0];
        let value = PyValue::from(&p.value(ast));
        let ok = (literal.address.kind == "null_literal" && matches!(value, PyValue::None))
            || (literal.address.kind == "literal"
                && scalar_value_same(literal.get("value")?, &value)?);
        need(ok, "EXPORT_STATIC_LITERAL")?;
    }
    let slots = check.group("slot").to_vec();
    need(slots.len() == plan.literal_slots.len(), "EXPORT_SLOTS")?;
    for (record, slot) in slots.iter().zip(&plan.literal_slots) {
        let positions: Vec<usize> = (plan.literal_sites.iter().enumerate())
            .filter(|(_, site)| Arc::ptr_eq(site, &slot.site))
            .map(|(i, _)| i)
            .collect();
        let literal = at(records, record.get("literal")?)?;
        need(
            positions.len() == 1
                && *record.get("site")? == addr("site", positions[0])
                && *record.get("tag")? == s(slot.tag.value())
                && slot.decimal == slot_decimal(at(records, record.get("site")?)?, literal)?,
            "EXPORT_SLOT",
        )?;
        let value = PyValue::from(&slot.site.position.value(ast));
        need(
            same_scalar(literal.get("value")?, &value)?,
            "EXPORT_LITERAL",
        )?;
    }
    let parameters = check.group("parameter").to_vec();
    need(
        parameters.len() == plan.parameters.len(),
        "EXPORT_PARAMETERS",
    )?;
    for (record, parameter) in parameters.iter().zip(&plan.parameters) {
        check.check_declaration(record.get("declaration")?, &parameter.owner)?;
        need(
            record.values.get(1..)
                == Some(
                    &[
                        Value::Int(parameter.ordinal),
                        s(&ast.get(parameter.declaration).name),
                        s(&parameter.tag),
                        Value::Bool(parameter.value_type.nullability.value() == "nullable"),
                        parameter.decimal.map_or(Value::None, |(p, q)| {
                            Value::Tuple(vec![Value::Int(p), Value::Int(q)])
                        }),
                    ][..],
                ),
            "EXPORT_PARAMETER",
        )?;
    }
    let natives = check.group("native_use").to_vec();
    need(
        natives.len() == artifact.parameter_uses.len(),
        "EXPORT_USES",
    )?;
    let mut reads = check.group("parameter_read").iter();
    // The record of each read, which every writing of the read in the SQL shares.
    let mut found = HashMap::new();
    for (record, r#use) in natives.iter().zip(&artifact.parameter_uses) {
        let tail = vec![
            Value::Int(r#use.ordinal),
            Value::Int(r#use.server_index),
            s(&r#use.physical_type),
        ];
        if let Some(parameter) = &r#use.parameter {
            let Parameter::Project(parameter) = parameter else {
                return raise("AttributeError");
            };
            let read = match found.entry(original_key(&r#use.original)) {
                Entry::Occupied(read) => *read.get(),
                Entry::Vacant(read) => *read.insert(reads.next()),
            };
            let ok = match read {
                None => false,
                Some(read) => {
                    *read.get("parameter")? == addr("parameter", parameter.ordinal as usize)
                        && record.values
                            == [vec![Value::Address(read.address.clone())], tail].concat()
                }
            };
            need(ok, "EXPORT_USE")?;
            continue;
        }
        let positions: Vec<usize> = (plan.literal_slots.iter().enumerate())
            .filter(
                |(_, slot)| matches!(&r#use.slot, Some(Slot::Project(s)) if Arc::ptr_eq(s, slot)),
            )
            .map(|(i, _)| i)
            .collect();
        need(
            positions.len() == 1
                && record.values == [vec![addr("slot", positions[0])], tail].concat(),
            "EXPORT_USE",
        )?;
    }
    need(reads.next().is_none(), "EXPORT_PARAMETER_READS")?;
    let units: Vec<Body> = match &artifact.ast {
        Q::SQLSelect(select) => (select.ctes.iter())
            .map(|c| Body::Select(c.body.clone()))
            .chain([Body::Select(select.clone())])
            .collect(),
        Q::SQLRowQuery(query) => query.bodies.iter().cloned().map(Body::Unit).collect(),
        Q::SQLJoinQuery(query) => query.units.iter().cloned().map(Body::Unit).collect(),
        Q::CompiledSQLQuery(_) => {
            return Err(
                pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                    "COMPILED_EXPORT_ROOT",
                )
                .into(),
            );
        }
    };
    // An inline let's units have no unit position: they are checked at the live read that
    // renders them.
    let mut described_units = Vec::new();
    for r in records.values() {
        if r.address.kind != "source" && RELATIONS.contains(&r.address.kind.as_str()) {
            if matches!(last(r.get("layout")?)?, Value::None) {
                check.inline_units.insert(r.address.clone());
            } else {
                described_units.push(r);
            }
        }
    }
    need(described_units.len() == units.len(), "EXPORT_UNITS")?;
    for (index, unit) in units.iter().enumerate() {
        check.index_of.insert(unit.key(), index as i64);
    }
    for (index, (record, unit)) in described_units.iter().zip(&units).enumerate() {
        need(
            last(record.get("layout")?)? == Value::Int(index as i64),
            "EXPORT_UNIT_ORDER",
        )?;
        check.unit_map.insert(unit.key(), record.address.clone());
        let owner = match unit {
            Body::Unit(Unit::Join(join)) => {
                let definitions: Vec<_> = (plan.bindings.definitions.iter())
                    .filter(|d| Arc::ptr_eq(&d.r#ref, &join.join.definition))
                    .collect();
                need(definitions.len() == 1, "EXPORT_JOIN_OWNER")?;
                definitions[0].entry.owner().clone()
            }
            Body::Unit(Unit::Row(u)) => u.definition.original.entry.owner().clone(),
            Body::Unit(Unit::Result(u)) => u.definition.original.entry.owner().clone(),
            Body::Unit(Unit::Set(u)) => u.definition.original.entry.owner().clone(),
            Body::Unit(Unit::Values(u)) => u.definition.original.entry.owner().clone(),
            Body::Select(u) => u.definition.original.entry.owner().clone(),
        };
        check.check_declaration(record.get("owner")?, &owner)?;
    }
    for (record, unit) in described_units.iter().zip(&units) {
        check.check_unit(record, unit)?;
    }
    let captures: HashSet<Address> = check
        .group("capture_use")
        .iter()
        .map(|r| r.address.clone())
        .collect();
    need(
        check.inline_seen == check.inline_units && check.capture_seen == captures,
        "EXPORT_INLINE_INVENTORY",
    )?;
    let entry = at(records, &Value::Address(description.query.clone()))?;
    check_requests(&mut check, entry, &units)?;
    let policy = at(records, &addr("policy", 0))?;
    need(
        *policy.get("guarded")? == Value::Bool(guarded.is_some()),
        "EXPORT_GUARD_POLICY",
    )?;
    if let Some(value) = refinement {
        let refined = (exec.verify_refinement(value, artifact, guarded))
            .map_err(|raised| SchemaError::Python(raised.class))?;
        let root = refined.root
            && *policy.get("refinement")? == Value::Str(refined.choice.clone())
            && length(policy.get("sources")?)? == refined.sources.len();
        need(root, "EXPORT_REFINEMENT_ROOT")?;
        let addresses = items(policy.get("sources")?)?;
        for (address, (source, values)) in addresses.iter().zip(&refined.sources) {
            let record = at(records, address)?;
            let source =
                (check.source_map.get(&key(source))).ok_or(SchemaError::Python("KeyError"))?;
            let mut expected = vec![Value::Address(source.clone())];
            expected.extend(values.iter().cloned());
            need(record.values == expected, "EXPORT_PROVIDER_REQUIREMENT")?;
        }
    } else {
        need(
            matches!(policy.get("refinement")?, Value::None)
                && !super::truthy(policy.get("sources")?),
            "EXPORT_REFINEMENT_POLICY",
        )?;
    }
    let values = std::mem::take(&mut check.predicate_values);
    verify_any_export(records, ast, &plan, Some(&values))?;
    verify_predicate_export(records, ast, &plan, &values)?;
    verify_requirement_export(&mut check, artifact)?;
    check.check_declaration(
        entry.get("declaration")?,
        &original.verification.selected_owner,
    )?;
    let declarations: HashSet<Address> = check
        .group("declaration")
        .iter()
        .map(|r| r.address.clone())
        .collect();
    need(
        check
            .expected_declarations
            .keys()
            .cloned()
            .collect::<HashSet<_>>()
            == declarations,
        "EXPORT_DECLARATION_INVENTORY",
    )?;
    let terminal = units.last().ok_or(SchemaError::Python("IndexError"))?;
    need(
        entry.get("terminal")?.address() == check.unit_map.get(&terminal.key()),
        "EXPORT_TERMINAL",
    )?;
    let mut labels = Vec::new();
    for r in check.group("output") {
        labels.push(r.get("label")?.clone());
    }
    need(
        labels == view.iter().map(|l| s(l)).collect::<Vec<_>>(),
        "EXPORT_OUTPUTS",
    )?;
    Ok(())
}

/// The single-match requests of `verify_export` (py 4822-4885).
fn check_requests(check: &mut Check<'_>, entry: &Record, units: &[Body]) -> R<()> {
    use pietto_project_core::_project::project_single_match::_boundaries;
    let plan = check.plan.clone();
    let completed = &check.artifact.request.verification.completed;
    let reached: Vec<_> = (plan.bindings.definitions.iter())
        .map(|d| d.entry.owner().clone())
        .collect();
    let requests: Vec<_> = (completed.single_match_requests.iter())
        .filter(|r| reached.iter().any(|owner| Arc::ptr_eq(&r.owner, owner)))
        .cloned()
        .collect();
    let described = items(entry.get("requests")?)?.to_vec();
    need(described.len() == requests.len(), "EXPORT_REQUESTS")?;
    let mut request_ids: HashMap<usize, Value> = HashMap::new();
    let mut use_ids: HashMap<usize, Address> = HashMap::new();
    for (address, request) in described.iter().zip(&requests) {
        let record = at(check.records, address)?;
        let previous = request_ids
            .entry(key(request))
            .or_insert_with(|| address.clone())
            .clone();
        need(
            previous == *address
                && (described.iter().zip(&requests))
                    .all(|(a, other)| Arc::ptr_eq(other, request) || a != address),
            "EXPORT_REQUEST_ALIAS",
        )?;
        check.check_declaration(record.get("owner")?, &request.owner)?;
        let r#use = at(check.records, record.get("use")?)?;
        let previous_use = use_ids
            .entry(key(&request.r#use))
            .or_insert_with(|| r#use.address.clone())
            .clone();
        need(
            previous_use == r#use.address
                && *record.get("scope")? == s(request.scope.value())
                && *record.get("unit")? == s(request.unit.value()),
            "EXPORT_REQUEST_KIND",
        )?;
        let originals: Vec<_> = (plan.single_matches.iter())
            .filter(|o| Arc::ptr_eq(&o.request, request))
            .collect();
        need(!originals.is_empty(), "EXPORT_RETAINED_REQUEST_SCOPE")?;
        let condition = originals[0].assessment.condition.clone();
        need(condition.is_some(), "EXPORT_REQUEST_CONDITION")?;
        let condition = condition.expect("checked");
        let mut expected = Vec::new();
        for boundary in _boundaries(&completed.effective_outputs, &condition) {
            let found: Vec<&Body> = (units.iter())
                .filter(|u| matches!(u, Body::Unit(Unit::Join(j)) if Arc::ptr_eq(&j.join.source.source, &boundary)))
                .collect();
            need(found.len() == 1, "EXPORT_REQUEST_BOUNDARY")?;
            let address = check
                .unit_map
                .get(&found[0].key())
                .cloned()
                .ok_or(SchemaError::Python("KeyError"))?;
            expected.push(Value::Address(address));
        }
        need(
            *r#use.get("boundaries")? == Value::Tuple(expected),
            "EXPORT_REQUEST_BOUNDARIES",
        )?;
        let authority = crate::_project::project_compiled_build::operative_entries(
            &completed.effective_outputs.operative_conditions,
        )?;
        let positions: Vec<Value> = (authority.iter().enumerate())
            .filter(|(_, c)| Arc::ptr_eq(c, &condition))
            .map(|(i, _)| Value::Int(i as i64))
            .collect();
        need(
            positions == vec![r#use.get("position")?.clone()],
            "EXPORT_REQUEST_ORDER",
        )?;
        // No JOIN is a relationship path: no use, request or hop names one.
        need(
            matches!(r#use.get("path")?, Value::None),
            "EXPORT_REQUEST_PATH",
        )?;
        need(
            matches!(record.get("path")?, Value::None),
            "EXPORT_REQUEST_PATH_PRESENCE",
        )?;
        need(
            matches!(record.get("hop")?, Value::None),
            "EXPORT_REQUEST_HOP",
        )?;
    }
    Ok(())
}

fn kind_records<'r>(records: &'r Records, kind: &str) -> Vec<&'r Record> {
    records
        .values()
        .map(Arc::as_ref)
        .filter(|r| r.address.kind == kind)
        .collect()
}

/// py: `_project/project_compiled_verification.py:2670`: bind the complete ordered generator
/// inventory to actual normalized stages.
pub fn verify_any_export(
    records: &Records,
    ast: &Ast,
    plan: &ProjectSQLPlan,
    values: Option<&HashMap<usize, (Value, Vec<Value>)>>,
) -> R<()> {
    use pietto_project_base::_project::project_compiled_schema::any_context;
    let actual = kind_records(records, "any_filter");
    need(
        actual.len() == plan.existence_generators().len(),
        "EXPORT_ANY_INVENTORY",
    )?;
    for (described, r#use) in actual.iter().zip(plan.existence_generators()) {
        use pietto_semantic::py::JoinFilterClauseOrWhereClause as C;
        let joins: Vec<_> = (plan.joins.iter())
            .filter(|j| j.source.condition.r#use.clause == r#use.clause)
            .collect();
        let context = match r#use.context {
            C::JoinFilterClause(context) if joins.len() == 1 => context,
            _ => return super::fail("COMPILED_EXPORT_ANY_STAGE"),
        };
        let join = joins[0];
        let owners: Vec<_> = (plan.bindings.definitions.iter())
            .filter(|d| Arc::ptr_eq(&d.r#ref, &join.definition))
            .map(|d| d.entry.owner())
            .collect();
        need(owners.len() == 1, "EXPORT_ANY_OWNER")?;
        let stage = at(records, described.get("join")?)?;
        let ok = stage.address.kind == "join"
            && at(records, stage.get("owner")?)?.values == owner_values(&owners[0])
            && *stage.get("ordinal")? == Value::Int(join.position)
            && join.position == r#use.input_ordinal - 1
            && join.source.condition.r#use.identity.join_position == r#use.input_ordinal - 1
            && *stage.get("kind")? == s(ast.get(r#use.clause).kind.value())
            && *described.get("location")? == node_identity(ast, r#use.expression.raw())?
            && *described.get("context")? == s("join_filter")
            && *described.get("context_location")? == node_identity(ast, context.raw())?
            && *described.get("prefix")? == Value::Int(r#use.preceding_join_count);
        need(ok, "EXPORT_ANY_OCCURRENCE")?;
    }
    let actual_values = kind_records(records, "any_value");
    let expressions: Vec<_> = (plan.expressions.iter())
        .filter_map(|e| match e {
            ProjectSQLExpression::ProjectSQLAny(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    need(
        actual_values.len() == expressions.len(),
        "EXPORT_ANY_VALUE_INVENTORY",
    )?;
    let generators = plan.scalar_existence_generators();
    for (record, expression) in actual_values.iter().zip(&expressions) {
        let origin = &expression.evidence.input.binding.origin;
        need(
            generators.iter().any(|g| Arc::ptr_eq(g, origin)),
            "EXPORT_ANY_VALUE_ORIGIN",
        )?;
        let Some(value) = values.and_then(|v| v.get(&key(&expression.r#ref))) else {
            return Err(
                pietto_project_base::_project::project_compiled_schema::CompiledError::new(
                    "COMPILED_EXPORT_ANY_VALUE_EXPRESSION",
                )
                .into(),
            );
        };
        let read = at(records, record.get("read")?)?;
        let ok = *read.get("operation")? == value.0
            && *record.get("location")? == node_identity(ast, origin.authored_expression.raw())?
            && *record.get("context")? == s(any_context(ast.kind(origin.authored_context))?)
            && *record.get("context_location")? == node_identity(ast, origin.authored_context)?
            && *record.get("prefix")? == Value::Int(origin.authored_join_count);
        need(ok, "EXPORT_ANY_VALUE_OCCURRENCE")?;
    }
    Ok(())
}

/// py: `_project/project_compiled_verification.py:3006`: independently bind every compact call
/// back to its source site and uses.
pub fn verify_predicate_export(
    records: &Records,
    ast: &Ast,
    plan: &ProjectSQLPlan,
    values: &HashMap<usize, (Value, Vec<Value>)>,
) -> R<()> {
    use pietto_plan::_project::project_sql_plan::{predicate_bindings, predicate_expression};
    use pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding as B;
    let same = |a: &B, b: &B| match (a, b) {
        (B::ProjectRelationBindingOccurrence(a), B::ProjectRelationBindingOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            B::ProjectResolvedModuleRelationReference(a),
            B::ProjectResolvedModuleRelationReference(b),
        ) => Arc::ptr_eq(a, b),
        (B::ProjectAnyRowBinding(a), B::ProjectAnyRowBinding(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    let actual = kind_records(records, "predicate_call");
    let mut expected = 0;
    for site in &plan.expression_sites {
        let predicate =
            predicate_expression(site).map_err(|_| SchemaError::Python("ValueError"))?;
        let Some(predicate) = predicate.filter(|p| !p.calls.is_empty()) else {
            continue;
        };
        let expressions: HashMap<_, _> = (plan.expressions.iter())
            .filter(|item| item.site() == *site)
            .map(|item| (item.node(), key(item.r#ref())))
            .collect();
        let value = |node: pietto_ast::ast_nodes::NodeId| -> R<(Value, Vec<Value>)> {
            let found = expressions.get(&node).and_then(|r| values.get(r)).cloned();
            need(found.is_some(), "EXPORT_PREDICATE_EXPRESSION")?;
            Ok(found.expect("checked"))
        };
        let (root, uses) = value(predicate.expression.raw())?;
        let bindings =
            predicate_bindings(ast, site).map_err(|_| SchemaError::Python("ValueError"))?;
        let mut groups = Vec::new();
        for r#use in &uses {
            let address = r#use.address().ok_or(SchemaError::Python("KeyError"))?;
            for ports in row_bindings(records, address)? {
                groups.push((r#use.clone(), ports));
            }
        }
        need(
            bindings.len() == groups.len()
                || !(predicate.argument_bindings.iter().flatten())
                    .any(|b| !matches!(b, B::ProjectAnyRowBinding(_))),
            "EXPORT_PREDICATE_BINDINGS",
        )?;
        if predicate.calls.len() != predicate.argument_bindings.len() {
            return raise("ValueError");
        }
        for (call, bindings_here) in predicate.calls.iter().zip(&predicate.argument_bindings) {
            if let Some(parent) = &predicate.parent {
                let ok = parent.parent.is_none()
                    && Arc::ptr_eq(&parent.owner, &predicate.owner)
                    && parent.context == predicate.context
                    && parent.calls.len() == parent.argument_bindings.len()
                    && (parent.calls.iter().zip(&parent.argument_bindings)).any(|(c, b)| {
                        Arc::ptr_eq(c, call)
                            && b.len() == bindings_here.len()
                            && b.iter().zip(bindings_here).all(|(a, b)| same(a, b))
                    });
                need(ok, "EXPORT_PREDICATE_PARENT")?;
            }
            need(expected < actual.len(), "EXPORT_PREDICATE_INVENTORY")?;
            let described = actual[expected];
            expected += 1;
            let mut owner = Vec::new();
            for r#use in &uses {
                let consumer = at(records, r#use)?.get("consumer")?.clone();
                if !owner.contains(&consumer) {
                    owner.push(consumer);
                }
            }
            let role = site.role().value();
            let ok = owner.len() == 1
                && owner.contains(described.get("owner")?)
                && *described.get("role")? == s(if role == "match" { "on" } else { role })
                && *described.get("site")? == Value::Int(site_ordinal(site))
                && *described.get("ordinal")? == Value::Int(call.ordinal)
                && *described.get("template")?
                    == node_identity(ast, call.template.declaration.raw())?
                && *described.get("location")? == node_identity(ast, call.call.raw())?
                && *described.get("root")? == root
                && *described.get("expression")? == value(call.expanded.raw())?.0
                && *described.get("equalities")?
                    == Value::Tuple(
                        (call.mandatory_equalities.iter())
                            .map(|item| value(item.raw()).map(|v| v.0))
                            .collect::<R<_>>()?,
                    )
                && length(described.get("arguments")?)? == call.arguments.len();
            need(ok, "EXPORT_PREDICATE_CALL")?;
            let arguments = items(described.get("arguments")?)?.to_vec();
            if arguments.len() != bindings_here.len() {
                return raise("ValueError");
            }
            for (ordinal, ((address, argument), binding)) in arguments
                .iter()
                .zip(&call.arguments)
                .zip(bindings_here)
                .enumerate()
            {
                let (r#use, ports) = if let B::ProjectAnyRowBinding(any) = binding {
                    let local: Vec<_> = (plan.expression_block_uses.iter())
                        .filter(|item| item.edge.expression() == any.resolution.read.expression)
                        .collect();
                    let operations: Vec<Value> = (plan.expressions.iter())
                        .filter_map(|item| match item {
                            ProjectSQLExpression::ProjectSQLAny(a)
                                if local.len() == 1 && Arc::ptr_eq(&a.r#use, &local[0].r#ref) =>
                            {
                                values.get(&key(&a.r#ref)).map(|v| v.0.clone())
                            }
                            _ => None,
                        })
                        .collect();
                    let mut uses_here = Vec::new();
                    for item in records.values() {
                        if item.address.kind == "expression_block_use"
                            && operations.contains(item.get("operation")?)
                        {
                            uses_here.push(item.address.clone());
                        }
                    }
                    need(uses_here.len() == 1, "EXPORT_PREDICATE_BINDING")?;
                    let rows = row_bindings(records, &uses_here[0])?;
                    let [ports] = rows.as_slice() else {
                        return raise("ValueError");
                    };
                    (Value::Address(uses_here[0].clone()), ports.clone())
                } else {
                    let positions: Vec<usize> = (bindings.iter().enumerate())
                        .filter(|(_, item)| same(item, binding))
                        .map(|(i, _)| i)
                        .collect();
                    need(positions.len() == 1, "EXPORT_PREDICATE_BINDING")?;
                    groups[positions[0]].clone()
                };
                let position = match binding {
                    B::ProjectRelationBindingOccurrence(b) => b.identity.binding_position,
                    _ => 0,
                };
                need(
                    at(records, address)?.values
                        == vec![
                            Value::Address(described.address.clone()),
                            Value::Int(ordinal as i64),
                            s(&ast.get(argument.parameter).name),
                            node_identity(ast, argument.shape.raw())?,
                            Value::Int(position),
                            r#use,
                            Value::Tuple(ports.into_iter().map(Value::Address).collect()),
                        ],
                    "EXPORT_PREDICATE_ARGUMENT",
                )?;
            }
        }
    }
    need(expected == actual.len(), "EXPORT_PREDICATE_INVENTORY")?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:7854`: read the complete original producer
/// graph, independently of export maps.
fn verify_requirement_export(check: &mut Check<'_>, artifact: &EmissionArtifactBase) -> R<()> {
    use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
    let records = check.records;
    let plan = check.plan.clone();
    let report = artifact.request.report.report.clone();
    let origins = kind_records(records, "requirement_origin");
    let demands = kind_records(records, "requirement");
    let links = kind_records(records, "requirement_link");
    need(
        origins.len() == plan.origins.len()
            && demands.len() == report.entries.len()
            && links.len() == report.links.len(),
        "EXPORT_REQUIREMENT_INVENTORY",
    )?;
    let scope = key(&plan.scope);
    let reference = |value: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>| {
        Value::Tuple(vec![s(value.kind.value()), Value::Int(value.position)])
    };
    let subject = |value: &Subject| match value {
        Subject::ProjectSQLPlanScope(v) if key(v) == scope => {
            Value::Tuple(vec![s("scope"), Value::Int(0)])
        }
        Subject::ProjectSQLPlanScope(_) => Value::Tuple(vec![s("scope"), Value::Int(0)]),
        Subject::ProjectSQLPlanRef(r) => reference(r),
    };
    for (described, actual) in origins.iter().zip(&plan.origins) {
        let span = (check
            .ast
            .node(pietto_plan::_project::project_sql_plan_verification::cause_raw(&actual.cause)))
        .span()
        .cloned()
        .ok_or(SchemaError::Python("AttributeError"))?;
        check.check_declaration(described.get("owner")?, &actual.owner)?;
        let ok = described.address.position == actual.r#ref.position
            && *described.get("subject")? == subject(&actual.subject)
            && *described.get("role")? == s(actual.role.value())
            && *described.get("provenance")? == s(actual.provenance.value())
            && *described.get("location")?
                == Value::Tuple(vec![
                    span.path
                        .as_deref()
                        .map_or(Value::None, |path| Value::Path(path.clone())),
                    Value::Int(i64::from(span.line)),
                    Value::Int(i64::from(span.column)),
                    Value::Int(i64::from(span.end_line)),
                    Value::Int(i64::from(span.end_column)),
                ])
            && *described.get("antecedents")?
                == Value::Tuple(actual.antecedents.iter().map(reference).collect());
        need(ok, "EXPORT_REQUIREMENT_ORIGIN")?;
    }
    for (described, actual) in demands.iter().zip(&report.entries) {
        need(
            described.values.get(..7)
                == Some(
                    &[
                        s(actual.family.value()),
                        actual.subkind.value().map_or(Value::None, s),
                        reference(&actual.subject),
                        reference(&actual.scope.definition),
                        Value::Tuple(actual.scope.stages.iter().map(reference).collect()),
                        Value::Tuple(actual.scope.input_uses.iter().map(reference).collect()),
                        addr("requirement_origin", actual.origin.r#ref.position as usize),
                    ][..],
                ),
            "EXPORT_REQUIREMENT_ENTRY",
        )?;
        let family = actual.family.value();
        let subject_kind = actual.subject.kind.value();
        if family == "collection" && subject_kind == "unnest" {
            let mut anchors = Vec::new();
            for r in records.values() {
                if r.address.kind == "unnest"
                    && *r.get("position")? == Value::Int(actual.subject.position)
                {
                    anchors.push(Value::Address(r.address.clone()));
                }
            }
            need(
                anchors.len() == 1 && *described.get("anchors")? == Value::Tuple(anchors),
                "EXPORT_REQUIREMENT_UNNEST_ANCHOR",
            )?;
        } else if family == "collection" {
            use pietto_plan::_project::project_sql_plan_nested::collect_of;
            use pietto_project_base::_project::project_compiled_schema::collection_source;
            let found: Vec<_> = if subject_kind == "collect" {
                (plan.collects.iter())
                    .filter(|c| Arc::ptr_eq(&c.r#ref, &actual.subject))
                    .cloned()
                    .collect()
            } else {
                vec![
                    collect_of(&plan, &actual.subject)
                        .map_err(|_| SchemaError::Python("ValueError"))?,
                ]
            };
            need(found.len() == 1, "EXPORT_REQUIREMENT_COLLECT_ANCHOR")?;
            let origin = &found[0];
            let mut operations = Vec::new();
            for r in records.values() {
                if r.address.kind == "expression_block_use"
                    && r.address.position == origin.r#use.position
                    && *at(records, r.get("operation")?)?.get("operator")?
                        == Value::Tuple(vec![s(COLLECT_OPERATOR.0), s(COLLECT_OPERATOR.1)])
                {
                    operations.push(r.get("operation")?.clone());
                }
            }
            need(operations.len() == 1, "EXPORT_REQUIREMENT_COLLECT_ANCHOR")?;
            let expected = if subject_kind == "collect" {
                operations.clone()
            } else {
                let exports: Vec<_> = (plan.all_exports.iter())
                    .filter(|p| Arc::ptr_eq(&p.r#ref, &actual.subject))
                    .cloned()
                    .collect();
                need(exports.len() == 1, "EXPORT_REQUIREMENT_COLLECT_ANCHOR")?;
                let exported = &exports[0];
                let definitions: Vec<_> = (plan.bindings.definitions.iter())
                    .filter(|d| Arc::ptr_eq(&d.r#ref, &exported.owner))
                    .collect();
                need(definitions.len() == 1, "EXPORT_REQUIREMENT_COLLECT_ANCHOR")?;
                let definition = definitions[0];
                let ordinals: Vec<usize> = (definition.exports.iter().enumerate())
                    .filter(|(_, value)| Arc::ptr_eq(value, exported))
                    .map(|(i, _)| i)
                    .collect();
                need(ordinals.len() == 1, "EXPORT_REQUIREMENT_COLLECT_ANCHOR")?;
                let owner = owner_values(&definition.entry.owner());
                let mut expected = Vec::new();
                for r in records.values() {
                    if r.address.kind != "port"
                        || *r.get("ordinal")? != Value::Int(ordinals[0] as i64)
                    {
                        continue;
                    }
                    let unit = at(records, r.get("owner")?)?;
                    if !matches!(unit.address.kind.as_str(), "row" | "result") {
                        continue;
                    }
                    if !(unit.address.kind == "result" || *unit.get("stage")? == s("projection")) {
                        continue;
                    }
                    if at(records, unit.get("owner")?)?.values != owner {
                        continue;
                    }
                    let address = Value::Address(r.address.clone());
                    if collection_source(records, &address)?
                        .map(|c| Value::Address(c.address.clone()))
                        == Some(operations[0].clone())
                    {
                        expected.push(address);
                    }
                }
                need(!expected.is_empty(), "EXPORT_REQUIREMENT_COLLECT_ANCHOR")?;
                expected
            };
            need(
                *described.get("anchors")? == Value::Tuple(expected),
                "EXPORT_REQUIREMENT_COLLECT_ANCHOR",
            )?;
        }
        if family == "expression" {
            let index = py_index(plan.expressions.len(), actual.subject.position)?;
            let expression = &plan.expressions[index];
            use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
            let logical = match expression.site().evidence() {
                E::ProjectModuleNestedCarryFact(fact) => {
                    (s("collection"), s(fact.nullability.value()))
                }
                _ => {
                    let value_type = expression.value_type();
                    (
                        s(enums::recorded(&value_type.resolved_type)),
                        s(value_type.nullability.value()),
                    )
                }
            };
            let mut scalar_anchors = Vec::new();
            for a in items(described.get("anchors")?)?.iter() {
                if matches!(
                    a.kind()?,
                    "literal" | "null_literal" | "parameter_read" | "read" | "operation"
                ) {
                    scalar_anchors.push(at(records, a)?);
                }
            }
            if scalar_anchors.is_empty() {
                need(
                    typed_null(check.ast, &Original::Expression(expression.clone())),
                    "EXPORT_REQUIREMENT_EXPRESSION_ANCHOR",
                )?;
            }
            for anchor in scalar_anchors {
                let expected = match anchor.address.kind.as_str() {
                    "literal" => (anchor.get("tag")?.clone(), s("non_null")),
                    "null_literal" => continue,
                    "read" if *anchor.get("role")? == s("capture") => {
                        pietto_project_base::_project::project_compiled_schema::captured_logical(
                            records,
                            &Value::Address(anchor.address.clone()),
                        )?
                    }
                    "read" => {
                        let logical = at(records, anchor.get("port")?)?.get("logical")?.clone();
                        super::pair(&logical)?
                    }
                    "parameter_read" => {
                        let declared = at(records, anchor.get("parameter")?)?;
                        (
                            declared.get("tag")?.clone(),
                            s(if super::truthy(declared.get("nullable")?) {
                                "nullable"
                            } else {
                                "non_null"
                            }),
                        )
                    }
                    _ => super::pair(anchor.get("logical")?)?,
                };
                need(expected == logical, "EXPORT_REQUIREMENT_EXPRESSION_TYPE")?;
            }
        }
    }
    for (described, actual) in links.iter().zip(&report.links) {
        need(
            described.values
                == vec![
                    s(actual.kind.value()),
                    addr("requirement", actual.source.position as usize),
                    addr("requirement", actual.target.position as usize),
                ],
            "EXPORT_REQUIREMENT_LINK",
        )?;
    }
    Ok(())
}
