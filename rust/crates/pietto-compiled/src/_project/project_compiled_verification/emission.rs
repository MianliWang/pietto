//! `_verify_compiled_emission` (py 4938-6362): the original typed SQL carriers of one compiled
//! emission checked against the complete compiled plan, node by node, then its parameter
//! inventory, requirements and bytes. Python's `is` is `Arc::ptr_eq` of the same objects.
#![allow(clippy::arc_with_non_send_sync)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_needed_rows::key_name;
use pietto_emit::_project::project_scalar_meaning::verify_compiled_scalar_meaning;
use pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_aggregation::{self as grouping, StagePortObject};
use pietto_emit::_project::project_sql_emission_ast::{
    self as ast, OrCompiled, Producer, RowBody, RowColumn, SQLSymbol, Scan, Unit,
    compiled_original_rule, row_generated_requirements,
};
use pietto_emit::_project::project_sql_emission_contract::{
    BoundSource, CompiledPreparedEmission, PremiseScope,
};
use pietto_emit::_project::project_sql_emission_grouping_sets::further_selects;
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::_project::project_sql_emission_nested::{self as collecting, CollectColumn};
use pietto_emit::_project::project_sql_emission_results::PortObject;
use pietto_emit::_project::project_sql_emission_rows::{
    self as rows, PlanRef, Realization, RowOriginal, RowValue, StageColumn,
};
use pietto_emit::_project::project_sql_emission_scopes::ScopeUse;
use pietto_emit::_project::project_sql_emission_verification::{
    _same_group_read, _same_read, verify_row_bytes,
};
use pietto_emit::py::{
    ResultColumnOrResultGroupColumn as RC, SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    StageColumnOrNestedRead,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    self as parameters, Fixed, NativeUse, Original, Site, Slot,
};
use pietto_plan::_project::project_sql_plan::{
    CompiledExpressionIdentity, CompiledSQLDefinition, CompiledSQLPlan, CompiledSQLPort,
    CompiledSQLSingleMatch,
};
use pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue;
use pietto_plan::_project::project_sql_plan_requirements::verify_compiled_requirement_report;
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_plan::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter};
use pietto_project_base::_project::project_compiled_schema::{
    Address, BLOCK_READ_OPERATORS, COLLECT_OPERATOR, CapturedReads, MAX_RECORDS, Record, Records,
    SchemaError, Value, captured_reads, collection_source, compiled_flag_keys,
    compiled_grouping_sets, fields_of, selected_relations, unit_position,
};
use pietto_project_core::_project::project_completed_semantics::{
    CompiledScalarFact, civil_literals,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

use super::{RELATIONS, at, canonical, items, json_object_matches, json_of, member, need, raise};
use crate::ports::ExecArtifactPort;
use pietto_semantic::semantic::window_semantics::FrameSide;

type R<T> = Result<T, SchemaError>;
type Ref = Arc<CompiledIRReference>;
/// A JOIN predicate's readable inputs: each input use's producer, alias and columns.
type Contexts = IndexMap<Address, (Address, Arc<SQLSymbol>, Vec<StageColumnOrNestedRead>)>;
/// `(outer use, outer producer, outer alias, block use)` of the inline let being checked.
type CaptureScope = (Address, Address, Arc<SQLSymbol>, Address);

/// What the unit checks share: Python reads each from `request` again.
pub struct EmissionContext<'a> {
    pub records: &'a Records,
    pub plan: &'a Arc<CompiledSQLPlan>,
    pub request: &'a Arc<CompiledPreparedEmission>,
    pub facts: HashMap<Address, Arc<CompiledScalarFact>>,
    pub sources: IndexMap<Address, Arc<BoundSource>>,
    pub bindings_by_ref: HashMap<Address, Arc<ScopeUse>>,
    pub extras: HashMap<(String, i64), Ref>,
}

impl EmissionContext<'_> {
    pub fn rec(&self, value: &Value) -> R<&Record> {
        at(self.records, value)
    }
    pub fn rec_at(&self, address: &Address) -> R<&Record> {
        (self.records.get(address).map(Arc::as_ref)).ok_or(SchemaError::Python("KeyError"))
    }
    pub fn r(&self, address: &Address) -> R<&Ref> {
        (self.plan.references.get(address)).ok_or(SchemaError::Python("KeyError"))
    }
    pub fn rv(&self, value: &Value) -> R<&Ref> {
        self.r(addr(value)?)
    }
    pub fn port(&self, address: &Address) -> R<&Arc<CompiledSQLPort>> {
        (self.plan.ports.get(address)).ok_or(SchemaError::Python("KeyError"))
    }
    pub fn fact(&self, address: &Address) -> R<&Arc<CompiledScalarFact>> {
        (self.facts.get(address)).ok_or(SchemaError::Python("KeyError"))
    }
    pub fn extra(&self, kind: &str, position: i64) -> R<&Ref> {
        (self.extras.get(&(kind.to_owned(), position))).ok_or(SchemaError::Python("KeyError"))
    }
}

pub(super) fn addr(value: &Value) -> R<&Address> {
    value.address().ok_or(SchemaError::Python("AttributeError"))
}

pub(super) fn int(value: &Value) -> R<i64> {
    match value {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        _ => raise("TypeError"),
    }
}

pub(super) fn str_is(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(s) if s == text)
}

pub(super) fn truthy(value: &Value) -> bool {
    super::truthy(value)
}

/// `sequence[index]` (IndexError past the end).
pub(super) fn get<T>(sequence: &[T], index: i64) -> R<&T> {
    (usize::try_from(index).ok())
        .and_then(|i| sequence.get(i))
        .ok_or(SchemaError::Python("IndexError"))
}

pub(super) fn pr(reference: &Ref) -> PlanRef {
    PlanRef::Compiled(reference.clone())
}

pub(super) fn ref_is(actual: &PlanRef, expected: &Ref) -> bool {
    matches!(actual, PlanRef::Compiled(r) if Arc::ptr_eq(r, expected))
}

/// `o.ref is expected` of a compiled subject (`OrCompiled<_, CompiledSubject>`).
pub(super) fn subject_is<T>(actual: &OrCompiled<T>, expected: &Ref) -> bool {
    matches!(actual, OrCompiled::Compiled(s) if Arc::ptr_eq(&s.r#ref, expected))
}

pub(super) fn port_is(actual: &PortObject, expected: &Arc<CompiledSQLPort>) -> bool {
    matches!(actual, PortObject::Compiled(p) if Arc::ptr_eq(p, expected))
}

pub(super) fn stage_port_is(actual: &StagePortObject, expected: &Arc<CompiledSQLPort>) -> bool {
    matches!(actual, OrCompiled::Compiled(p) if Arc::ptr_eq(p, expected))
}

/// `a is b` of two optional realizations.
pub(super) fn real_is(
    actual: Option<&Arc<Realization>>,
    expected: Option<&Arc<Realization>>,
) -> bool {
    match (actual, expected) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn value_ptr(value: &CompiledPlanValue) -> *const () {
    match value {
        CompiledPlanValue::CompiledLiteral(v) => Arc::as_ptr(v).cast(),
        CompiledPlanValue::CompiledBoundLiteral(v) => Arc::as_ptr(v).cast(),
        CompiledPlanValue::CompiledParameterRead(v) => Arc::as_ptr(v).cast(),
        CompiledPlanValue::CompiledPlanValueBase(v) => Arc::as_ptr(v).cast(),
    }
}

/// `actual.original is expected` of a row node.
pub(super) fn original_is(actual: &RowOriginal, expected: &CompiledPlanValue) -> bool {
    matches!(actual, RowOriginal::Compiled(v) if value_ptr(v) == value_ptr(expected))
}

/// `actual.original is expected` of a parameter-module node.
pub(super) fn leaf_original_is(actual: &Original, expected: &CompiledPlanValue) -> bool {
    matches!(actual, Original::Compiled(v) if value_ptr(v) == value_ptr(expected))
}

fn identity_is(actual: &RowOriginal, expected: &Arc<CompiledExpressionIdentity>) -> bool {
    matches!(actual, RowOriginal::Identity(i) if Arc::ptr_eq(i, expected))
}

/// `None if symbol is None else symbol.name` against a layout value.
pub(super) fn symbol_name_is(symbol: Option<&Arc<SQLSymbol>>, expected: &Value) -> bool {
    match symbol {
        None => expected.is_none(),
        Some(s) => str_is(expected, &s.name),
    }
}

/// `tuple(s.name for s in symbols) == names`.
pub(super) fn names_are(symbols: &[Arc<SQLSymbol>], names: &Value) -> R<bool> {
    let names = items(names)?;
    Ok(names.len() == symbols.len()
        && (symbols.iter().zip(names.iter())).all(|(s, n)| str_is(n, &s.name)))
}

/// `symbol.binding is reference and symbol.position == position and symbol.name == name`.
pub(super) fn symbol_is(symbol: &SQLSymbol, reference: &Ref, position: i64, name: &str) -> bool {
    ref_is(&symbol.binding, reference) && symbol.position == position && symbol.name == name
}

/// `body.columns[index].label` of any unit (a JOIN keeps a withheld slot).
pub(super) fn label_at(unit: &Unit, index: i64) -> R<String> {
    Ok(match unit {
        Unit::Row(u) => row_label(get(&u.columns, index)?).to_owned(),
        Unit::Result(u) => match get(&u.columns, index)? {
            RC::ResultColumn(c) => c.label.clone(),
            RC::ResultGroupColumn(c) => c.label.clone(),
        },
        Unit::Join(u) => match get(&u.columns, index)? {
            JoinOutput::Column(c) => c.label.clone(),
            JoinOutput::Group(c) => c.label.clone(),
            JoinOutput::Withheld(_) => return raise("AttributeError"),
        },
        Unit::Set(u) => get(&u.columns, index)?.label.clone(),
        Unit::Values(u) => get(&u.columns, index)?.label.clone(),
    })
}

/// `column_name(body, index)` (py 5249): a JOIN's logical slot, a CTE column's generated name,
/// or an inline body's label.
pub(super) fn column_name(unit: &Unit, index: i64) -> R<String> {
    if let Unit::Join(body) = unit {
        need(
            !matches!(get(&body.columns, index)?, JoinOutput::Withheld(_)),
            "UNNEST_WITHHELD_READ",
        )?;
        return label_at(unit, index);
    }
    let names = unit.cte_columns();
    if !names.is_empty() {
        return Ok(get(names, index)?.name.clone());
    }
    label_at(unit, index)
}

pub(super) fn row_label(column: &RowColumn) -> &str {
    match column {
        RowColumn::Carry(c) => &c.label,
        RowColumn::Value(c) => &c.label,
        RowColumn::AggregateKey(c) => &c.label,
        RowColumn::AggregateProjection(c) => &c.label,
        RowColumn::AggregateValue(c) => &c.label,
        RowColumn::Window(c) => &c.label,
        RowColumn::WindowProjection(c) => &c.label,
        RowColumn::Collect(c) => &c.label,
        RowColumn::ResultGroup(c) => &c.label,
    }
}

fn row_ordinal(column: &RowColumn) -> i64 {
    match column {
        RowColumn::Carry(c) => c.ordinal,
        RowColumn::Value(c) => c.ordinal,
        RowColumn::AggregateKey(c) => c.ordinal,
        RowColumn::AggregateProjection(c) => c.ordinal,
        RowColumn::AggregateValue(c) => c.ordinal,
        RowColumn::Window(c) => c.ordinal,
        RowColumn::WindowProjection(c) => c.ordinal,
        RowColumn::Collect(c) => c.ordinal,
        RowColumn::ResultGroup(c) => c.ordinal,
    }
}

pub(super) fn row_column(column: &RowColumn) -> &Arc<StageColumn> {
    match column {
        RowColumn::Carry(c) => &c.column,
        RowColumn::Value(c) => &c.column,
        RowColumn::AggregateKey(c) => &c.column,
        RowColumn::AggregateProjection(c) => &c.column,
        RowColumn::AggregateValue(c) => &c.column,
        RowColumn::Window(c) => &c.column,
        RowColumn::WindowProjection(c) => &c.column,
        RowColumn::Collect(c) => &c.column,
        RowColumn::ResultGroup(c) => &c.column,
    }
}

/// `column.export is port` of a stage body's column.
fn row_export_is(column: &RowColumn, port: &Arc<CompiledSQLPort>) -> bool {
    match column {
        RowColumn::Carry(c) => port_is(&c.export, port),
        RowColumn::Value(c) => port_is(&c.export, port),
        RowColumn::AggregateKey(c) => stage_port_is(&c.export, port),
        RowColumn::AggregateValue(c) => stage_port_is(&c.export, port),
        RowColumn::Window(c) => stage_port_is(&c.export, port),
        RowColumn::Collect(c) => port_is(&c.export, port),
        RowColumn::ResultGroup(c) => port_is(&c.export, port),
        RowColumn::AggregateProjection(_) | RowColumn::WindowProjection(_) => false,
    }
}

/// `body.scan.symbol` of the body being checked (a row or result body).
fn scan_symbol(unit: &Unit) -> R<Arc<SQLSymbol>> {
    match unit {
        Unit::Row(body) => Ok(body.scan.symbol().clone()),
        Unit::Result(body) => Ok(body.scan.symbol.clone()),
        _ => raise("AttributeError"),
    }
}

fn producer_is_unit(producer: &Producer, unit: Option<&Unit>) -> bool {
    matches!((producer, unit), (Producer::Unit(a), Some(b)) if a == b)
}

/// The value a `SQLAnchorOrSQLUnary` operand is as a row value.
fn operand_value(operand: &SQLAnchorOrSQLUnary) -> RowValue {
    match operand {
        SQLAnchorOrSQLUnary::SQLAnchor(a) => RowValue::SQLAnchor(a.clone()),
        SQLAnchorOrSQLUnary::SQLUnary(u) => RowValue::SQLUnary(u.clone()),
    }
}

fn site_is(
    site: &Site,
    expected: &Arc<pietto_plan::_project::project_sql_plan::CompiledLiteralSite>,
) -> bool {
    matches!(site, Site::Compiled(s) if Arc::ptr_eq(s, expected))
}

/// py: `_project/project_compiled_verification.py:4938`
/// `guard` is a `CompiledGuardedArtifact`'s scope parts `(obligations, enforcement)` and the port
/// whose `verify_scope` checks them; `None` is a plain `CompiledEmissionArtifact`.
pub fn _verify_compiled_emission<E: ExecArtifactPort>(
    artifact: &CompiledEmissionArtifactBase,
    request: &Arc<CompiledPreparedEmission>,
    guard: Option<Guard<'_, E>>,
) -> R<()> {
    need(Arc::ptr_eq(&artifact.request, request), "EMISSION_ROOT")?;
    let port = pietto_emit::ports::CompletionPortImpl;
    let plan = &request.verification.plan;
    verify_compiled_sql_plan(&port, plan)?;
    let completed = &plan.ir.completed;
    let records = &completed.root.description.by_address();
    let entry = at(
        records,
        &Value::Address(completed.root.description.query.clone()),
    )?;
    let active = selected_relations(records, entry)?;
    let policy =
        (records.get(&Address::new("policy", 0))).ok_or(SchemaError::Python("KeyError"))?;
    let guarded = truthy(policy.get("guarded")?);
    need(guarded == guard.is_some(), "EMISSION_GUARD_POLICY")?;
    if let Some((obligations, enforcement, exec)) = guard {
        // The port's refusal is a `GuardPreparationError`; `verify_description` holds `guarded`
        // to a bool, so a scope `_emit_compiled` built from this plan always passes.
        (exec.verify_scope(request, obligations, enforcement))
            .map_err(|raised| SchemaError::Python(raised.class))?;
    } else {
        need(
            !(plan.single_matches.iter()).any(|o| o.downstream_enforcement_required),
            "EMISSION_PENDING_GUARD",
        )?;
    }
    let facts: HashMap<Address, Arc<CompiledScalarFact>> = (completed.facts.iter())
        .map(|f| ((*f.address).clone(), f.clone()))
        .collect();
    let target =
        (records.get(&Address::new("target", 0))).ok_or(SchemaError::Python("KeyError"))?;
    let contract = target.get("contract")?;
    need(
        matches!(contract, Value::Str(c) if request.accepted_bytes == c.as_bytes())
            && str_is(target.get("family")?, &request.family)
            && str_is(target.get("release")?, &request.release),
        "EMISSION_TARGET",
    )?;
    let document = json_of(
        std::str::from_utf8(&request.accepted_bytes)
            .map_err(|_| SchemaError::Python("UnicodeDecodeError"))?,
    )?;
    need(
        request.normalized_bytes == canonical(&document)?
            && json_object_matches(
                member(&document, "target")?,
                &[
                    ("family", &Value::str(&request.family)),
                    ("release", &Value::str(&request.release)),
                ],
            ),
        "EMISSION_CONTRACT",
    )?;
    let source_records: Vec<&Record> = (records.values().map(Arc::as_ref))
        .filter(|r| {
            r.address.kind == "source" && active.contains(&Value::Address(r.address.clone()))
        })
        .collect();
    let pyvalue::json::Value::Array(contracts) = member(&document, "sources")? else {
        return raise("TypeError");
    };
    need(
        request.sources.len() == source_records.len() && source_records.len() == contracts.len(),
        "EMISSION_SOURCES",
    )?;
    let has_meaning = (records.values())
        .any(|r| r.address.kind == "field" && r.get("meaning").is_ok_and(|m| !m.is_none()));
    need(
        request.scalar_meaning.is_some() == has_meaning,
        "EMISSION_MEANING",
    )?;
    if let Some(bundle) = &request.scalar_meaning {
        verify_compiled_scalar_meaning(bundle, &request.verification).map_err(
            |error| match error {
                pietto_emit::_project::project_scalar_meaning::CompiledMeaningError::Meaning(_) => {
                    SchemaError::Python("ScalarMeaningError")
                }
                pietto_emit::_project::project_scalar_meaning::CompiledMeaningError::Compiled(
                    error,
                ) => error,
            },
        )?;
    }
    let mut sources = IndexMap::new();
    for (position, ((source, record), configured)) in (request.sources.iter().zip(&source_records))
        .zip(contracts)
        .enumerate()
    {
        let plan_source = get(&plan.sources, position as i64)?;
        let relation = member(configured, "relation")?;
        need(
            matches!(&source.owner, OrCompiled::Compiled(o) if Arc::ptr_eq(o, &plan_source.source.owner))
                && source.position == position as i64
                && str_is(record.get("namespace")?, &source.namespace)
                && super::json_text(member(relation, "namespace")?)
                    == Some(source.namespace.as_str())
                && str_is(record.get("name")?, &source.name)
                && super::json_text(member(relation, "name")?) == Some(source.name.as_str())
                && source.selector == canonical(member(configured, "selector")?)?,
            "EMISSION_SOURCE",
        )?;
        let fields = items(record.get("fields")?)?;
        let owner = Value::Address(record.address.clone());
        let ports = records.with("port", "owner", &owner)?;
        let pyvalue::json::Value::Array(configured_fields) = member(configured, "fields")? else {
            return raise("TypeError");
        };
        need(
            source.fields.len() == fields.len()
                && fields.len() == ports.len()
                && ports.len() == configured_fields.len(),
            "EMISSION_FIELDS",
        )?;
        for (ordinal, (((field, address), port), configured)) in
            (source.fields.iter().zip(fields.iter()).zip(&ports))
                .zip(configured_fields)
                .enumerate()
        {
            let described = at(records, address)?;
            let physical = described.get("physical")?;
            let representation = match physical {
                Value::Str(text) => {
                    canonical(&json_of(text)?)? == canonical(member(configured, "representation")?)?
                }
                _ => false,
            };
            let decimal = match (&field.decimal, described.get("decimal")?) {
                (None, Value::None) => true,
                (Some(d), Value::Tuple(pair)) => {
                    matches!(pair.as_slice(), [Value::Int(p), Value::Int(s)] if *p == d.precision && *s == d.scale)
                }
                _ => false,
            };
            need(
                field.ordinal == ordinal as i64
                    && *described.get("ordinal")? == Value::Int(ordinal as i64)
                    && str_is(described.get("label")?, &field.name)
                    && super::json_text(member(configured, "name")?) == Some(field.name.as_str())
                    && str_is(described.get("column")?, &field.column)
                    && super::json_text(member(configured, "column")?)
                        == Some(field.column.as_str())
                    && matches!(&field.field, OrCompiled::Compiled(f)
                        if plan.ports.get(&port.address).is_some_and(|p| Arc::ptr_eq(f, &p.field)))
                    && matches!(physical, Value::Str(p) if field.representation == p.as_bytes())
                    && representation
                    && match (&field.scalar_meaning, &request.scalar_meaning) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    }
                    && decimal,
                "EMISSION_FIELD",
            )?;
        }
        sources.insert(record.address.clone(), source.clone());
    }
    let premise_records: Vec<&Record> = (records.values().map(Arc::as_ref))
        .filter(|r| r.address.kind == "premise")
        .collect();
    need(
        request.premises.len() == premise_records.len(),
        "EMISSION_PREMISES",
    )?;
    let declarations: HashMap<&Address, _> = (completed.declarations.iter())
        .map(|d| (&*d.address, d))
        .collect();
    let declaration = |value: &Value| {
        (declarations.get(addr(value)?).copied()).ok_or(SchemaError::Python("KeyError"))
    };
    let refs = &plan.references;
    let reference = |value: &Value| (refs.get(addr(value)?)).ok_or(SchemaError::Python("KeyError"));
    for (actual, record) in request.premises.iter().zip(&premise_records) {
        let scope = record.get("scope")?;
        match scope {
            Value::Str(s) if s == "statement" => need(
                matches!(actual.scope, PremiseScope::Statement),
                "EMISSION_PREMISE_SCOPE",
            )?,
            Value::Tuple(pair) => {
                let ok = match (&actual.scope, pair.as_slice()) {
                    (PremiseScope::CompiledExpression(d, r), [owner, at]) => {
                        Arc::ptr_eq(d, declaration(owner)?) && Arc::ptr_eq(r, reference(at)?)
                    }
                    (PremiseScope::CompiledExpression(..), _) => {
                        let _ = super::nth(scope, 1)?;
                        false
                    }
                    _ => false,
                };
                need(ok, "EMISSION_PREMISE_SCOPE")?
            }
            _ => {
                let expected = declaration(scope)?;
                need(
                    matches!(&actual.scope, PremiseScope::CompiledSource(d) if Arc::ptr_eq(d, expected)),
                    "EMISSION_PREMISE_SCOPE",
                )?
            }
        }
        need(
            *record.get("position")? == Value::Int(actual.position)
                && str_is(record.get("key")?, &actual.key)
                && matches!(record.get("value")?, Value::Str(v) if actual.value == v.as_bytes()),
            "EMISSION_PREMISE",
        )?;
    }
    let described_uses: Vec<&Record> = (records.values().map(Arc::as_ref))
        .filter(|r| r.address.kind == "use" && r.get("consumer").is_ok_and(|c| active.contains(c)))
        .collect();
    need(
        request.bindings.len() == described_uses.len(),
        "EMISSION_BINDING_INVENTORY",
    )?;
    let definitions: HashMap<*const CompiledIRReference, &Arc<CompiledSQLDefinition>> =
        (plan.definitions.iter())
            .map(|d| (Arc::as_ptr(&d.r#ref), d))
            .collect();
    let definition = |value: &Value| {
        (definitions.get(&Arc::as_ptr(reference(value)?)).copied())
            .ok_or(SchemaError::Python("KeyError"))
    };
    let mut bindings_by_ref = HashMap::new();
    let mut input_position = 0i64;
    for (binding, record) in request.bindings.iter().zip(&described_uses) {
        let producer = definition(record.get("producer")?)?;
        let consumer = definition(record.get("consumer")?)?;
        let own = (refs.get(&record.address)).ok_or(SchemaError::Python("KeyError"))?;
        need(
            subject_is(&binding.original, own)
                && matches!(&binding.producer.original, OrCompiled::Compiled(d) if Arc::ptr_eq(d, producer))
                && matches!(&binding.consumer.original, OrCompiled::Compiled(d) if Arc::ptr_eq(d, consumer)),
            "EMISSION_BINDING_OWNER",
        )?;
        let ports = items(record.get("ports")?)?;
        need(
            binding.bindings.len() == ports.len(),
            "EMISSION_BINDING_PORTS",
        )?;
        for (pair, address) in binding.bindings.iter().zip(ports.iter()) {
            let canonical_port =
                (plan.ports.get(addr(address)?)).ok_or(SchemaError::Python("KeyError"))?;
            use pietto_emit::_project::project_sql_emission_scopes::Terminal;
            // shortcut: `input_port.ref.scope is plan.scope` is not checked: the plan's scope is
            // the plan crate's identity-free `py::Object` stand-in.
            let ok = match (&pair.canonical, &pair.terminal, &pair.input_port) {
                (OrCompiled::Compiled(c), Terminal::Compiled(t), OrCompiled::Compiled(input)) => {
                    Arc::ptr_eq(c, canonical_port)
                        && Arc::ptr_eq(t, c)
                        && !Arc::ptr_eq(input, c)
                        && Arc::ptr_eq(&input.owner, own)
                        && input
                            .producer_port
                            .as_ref()
                            .is_some_and(|p| Arc::ptr_eq(p, &c.r#ref))
                        && input.r#ref.kind == "input_port"
                        && input.r#ref.position == input_position
                }
                _ => false,
            };
            need(ok, "EMISSION_INPUT_PORT")?;
            input_position += 1;
        }
        bindings_by_ref.insert(record.address.clone(), binding.clone());
    }
    let mut expected_subjects: HashSet<*const CompiledIRReference> =
        refs.values().map(Arc::as_ptr).collect();
    for binding in &request.bindings {
        for pair in &binding.bindings {
            if let OrCompiled::Compiled(input) = &pair.input_port {
                expected_subjects.insert(Arc::as_ptr(&input.r#ref));
            }
        }
    }
    let mut extra_keys: HashSet<(String, i64)> = HashSet::new();
    for record in records.values() {
        if record.address.kind != "result"
            || !active.contains(&Value::Address(record.address.clone()))
        {
            continue;
        }
        let base = record.address.position * MAX_RECORDS as i64;
        let outputs = items(record.get("outputs")?)?.len() as i64;
        let distinct = truthy(record.get("distinct")?);
        let ordering = items(record.get("ordering")?)?.len() as i64;
        let limit = !record.get("limit_literal")?.is_none();
        let boundary_count = i64::from(distinct) + i64::from(ordering > 0) + i64::from(limit);
        if distinct {
            extra_keys.insert(("result_distinct".to_owned(), base));
            extra_keys.extend((0..outputs).map(|i| ("result_quotient_field".to_owned(), base + i)));
        }
        if ordering > 0 {
            extra_keys.insert(("result_order".to_owned(), base));
            for kind in [
                "result_order_item",
                "result_order_expression",
                "result_order_use",
            ] {
                extra_keys.extend((0..ordering).map(|i| (kind.to_owned(), base + i)));
            }
        }
        if limit {
            extra_keys.insert(("result_limit".to_owned(), base));
        }
        for stage in 0..(boundary_count - 1).max(0) {
            extra_keys.extend((0..outputs).map(|i| (format!("result_stage_{stage}"), base + i)));
        }
    }
    let extra_subjects: Vec<&Ref> = (request.origin_subjects.iter())
        .filter(|r| !expected_subjects.contains(&Arc::as_ptr(r)))
        .collect();
    // shortcut: `r.scope is plan.scope` is not checked (the plan scope has no identity here).
    need(
        extra_subjects.len() == extra_keys.len(),
        "EMISSION_ORIGIN_INVENTORY",
    )?;
    let observed_keys: HashSet<(String, i64)> = (extra_subjects.iter())
        .map(|r| (r.kind.clone(), r.position))
        .collect();
    need(observed_keys == extra_keys, "EMISSION_ORIGIN_INVENTORY")?;
    let extras: HashMap<(String, i64), Ref> = (extra_subjects.iter())
        .map(|r| ((r.kind.clone(), r.position), (*r).clone()))
        .collect();
    let query = &artifact.ast;
    need(Arc::ptr_eq(&query.request, request), "EMISSION_QUERY")?;
    let mut units: Vec<&Record> = Vec::new();
    let mut inline_units = HashSet::new();
    for r in records.values() {
        if !fields_of(&r.address.kind).is_some_and(|f| f.contains(&"layout")) {
            continue;
        }
        let position = unit_position(r)?;
        if !position.is_none() && active.contains(&Value::Address(r.address.clone())) {
            units.push(r);
        }
        if position.is_none() && RELATIONS.contains(&r.address.kind.as_str()) {
            inline_units.insert(r.address.clone());
        }
    }
    need(query.units.len() == units.len(), "EMISSION_UNITS")?;
    let cx = EmissionContext {
        records,
        plan,
        request,
        facts,
        sources,
        bindings_by_ref,
        extras,
    };
    let mut check = Emission {
        cx: &cx,
        entry,
        inline_units,
        observed_bodies: HashMap::new(),
        again: false,
        used_parameters: Vec::new(),
        current_bodies: Vec::new(),
        capture_scopes: Vec::new(),
        captured: captured_reads(records)?,
        lexical_any: HashMap::new(),
        lexical_lists: indexmap::IndexMap::new(),
    };
    for (index, (body, record)) in query.units.iter().zip(&units).enumerate() {
        check.verify_unit(index as i64, body, record, false)?;
    }
    // Every parameter leaf is checked once; an inline let is checked inside out, so the order
    // is the rendered one.
    let mut used: Vec<*const NativeUse> = check.used_parameters.iter().map(Arc::as_ptr).collect();
    let mut planned: Vec<*const NativeUse> = plan.parameter_uses.iter().map(Arc::as_ptr).collect();
    used.sort();
    planned.sort();
    let leaves = ast::row_parameter_leaves(&query.units);
    let same = |a: &[Arc<NativeUse>], b: &[Arc<NativeUse>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
    };
    need(
        used == planned
            && leaves.len() == plan.parameter_uses.len()
            && (leaves.iter().zip(&plan.parameter_uses))
                .all(|(leaf, u)| Arc::ptr_eq(leaf.r#use(), u))
            && (artifact.rendered.events.iter())
                .filter(|e| e.kind == "parameter")
                .count()
                == plan.parameter_uses.len()
            && same(&artifact.parameter_uses, &plan.parameter_uses)
            && artifact.fixed_values.len() == plan.fixed_envelope.values.len()
            && (artifact
                .fixed_values
                .iter()
                .zip(&plan.fixed_envelope.values))
            .all(|(a, b)| Arc::ptr_eq(a, b)),
        "EMISSION_PARAMETER_INVENTORY",
    )?;
    let report = request
        .report
        .as_ref()
        .ok_or(SchemaError::Python("AttributeError"))?;
    let report = verify_compiled_requirement_report(&port, report, &request.verification)?;
    need(
        artifact.original_requirements.len() == report.entries.len(),
        "EMISSION_ORIGINAL_REQUIREMENTS",
    )?;
    let generated_scopes = query.units.len() > 1;
    for (item, entry) in artifact.original_requirements.iter().zip(&report.entries) {
        need(
            matches!(&item.entry, OrCompiled::Compiled(e) if Arc::ptr_eq(e, entry))
                && item.rule == compiled_original_rule(plan, entry, generated_scopes)?,
            "EMISSION_ORIGINAL_REQUIREMENT",
        )?;
    }
    let wrapped = SQLSelectOrSQLRowQueryOrSQLJoinQuery::CompiledSQLQuery(query.clone());
    // shortcut: Python checks the generated requirements with the independent
    // `verify_row_generated_requirements`, which pietto-emit takes for a project request only;
    // this compares them with the builder's until it takes a compiled request.
    let expected = row_generated_requirements(&Ast::default(), &**request, &wrapped);
    need(
        expected.len() == artifact.generated_requirements.len()
            && (expected.iter().zip(&artifact.generated_requirements)).all(|(e, a)| {
                e.subject == a.subject
                    && e.kind == a.kind
                    && e.rule == a.rule
                    && pietto_emit::_project::project_sql_emission_verification::_same(
                        &a.premises,
                        &e.premises,
                    )
                    && e.evidence == a.evidence
            }),
        "EMISSION_GENERATED_REQUIREMENTS",
    )?;
    let bytes = verify_row_bytes(&Ast::default(), &wrapped, &artifact.rendered)
        .map_err(|_| SchemaError::Python("ValueError"))?;
    need(bytes, "EMISSION_BYTES")?;
    Ok(())
}

/// py: `_project/project_compiled_verification.py:6362`: the complete emission check; repeated
/// checks of these exact objects inside one top-level call rely on the completed one, and an
/// artifact without a guard is checked once in all. `guard` as for `_verify_compiled_emission`.
pub fn verify_compiled_emission<E: ExecArtifactPort>(
    artifact: &Arc<CompiledEmissionArtifactBase>,
    request: &Arc<CompiledPreparedEmission>,
    guard: Option<Guard<'_, E>>,
) -> R<()> {
    use pietto_project_base::_project::project_verification_scope::{Subject, entry, once};
    const CHECK: &str = "project_compiled_verification._verify_compiled_emission";
    if guard.is_none() && Arc::ptr_eq(&artifact.request, request) {
        return entry(|| {
            (artifact.proven).once(CHECK, || {
                _verify_compiled_emission(artifact, request, guard)
            })
        });
    }
    let subjects: [Subject; 2] = [artifact.clone(), request.clone()];
    once(CHECK, &subjects, || {
        _verify_compiled_emission(artifact, request, guard)
    })
}

/// A compiled guarded artifact's scope parts `(obligations, enforcement)` and exec's port.
pub type Guard<'a, E> = (
    &'a [Arc<CompiledSQLSingleMatch>],
    &'a [Arc<CompiledSQLSingleMatch>],
    &'a E,
);

/// `_verify_compiled_emission`'s locals; its closures are the methods.
struct Emission<'a> {
    cx: &'a EmissionContext<'a>,
    entry: &'a Record,
    inline_units: HashSet<Address>,
    observed_bodies: HashMap<Address, Unit>,
    /// Whether the operand being checked is a further writing of one that is checked.
    again: bool,
    used_parameters: Vec<Arc<NativeUse>>,
    current_bodies: Vec<Unit>,
    capture_scopes: Vec<CaptureScope>,
    captured: CapturedReads,
    lexical_any: HashMap<Address, (Address, Arc<SQLSymbol>)>,
    /// `lexical_lists`: the one list operation being checked, by its read record.
    lexical_lists: indexmap::IndexMap<Address, Arc<rows::SQLListOperation>>,
}

impl<'a> Emission<'a> {
    fn family(&self) -> &str {
        &self.cx.request.family
    }

    fn observed(&self, address: &Address) -> R<&Unit> {
        (self.observed_bodies.get(address)).ok_or(SchemaError::Python("KeyError"))
    }

    /// py 5216: the use's own input port reading `port`.
    fn local_port(&self, r#use: &Address, port: &Value) -> R<Ref> {
        let record = self.cx.rec_at(r#use)?;
        let positions: Vec<usize> = (items(record.get("ports")?)?.iter().enumerate())
            .filter(|(_, candidate)| *candidate == port)
            .map(|(i, _)| i)
            .collect();
        need(positions.len() == 1, "EMISSION_INPUT_PORT")?;
        let binding =
            (self.cx.bindings_by_ref.get(r#use)).ok_or(SchemaError::Python("KeyError"))?;
        match &get(&binding.bindings, positions[0] as i64)?.input_port {
            OrCompiled::Compiled(port) => Ok(port.r#ref.clone()),
            OrCompiled::Project(_) => raise("AttributeError"),
        }
    }

    /// The field a source port reads, or the producer body's column name (py 5281-5294).
    fn source_or_stage(
        &self,
        column: &StageColumn,
        producer: &Address,
        port: &Record,
        source_category: &str,
        stage_category: &str,
    ) -> R<()> {
        let ordinal = int(port.get("ordinal")?)?;
        if let Some(source) = self.cx.sources.get(producer) {
            let field = get(&source.fields, ordinal)?;
            need(
                column.field.as_ref().is_some_and(|f| Arc::ptr_eq(f, field))
                    && column.name == field.column,
                source_category,
            )?;
        } else {
            need(
                column.name == column_name(self.observed(producer)?, ordinal)?,
                stage_category,
            )?;
        }
        Ok(())
    }

    /// py 5262.
    fn check_capture_read(&self, actual: &RowValue, address: &Address) -> R<()> {
        let record = self.cx.rec_at(address)?;
        need(!self.capture_scopes.is_empty(), "EMISSION_CAPTURE_SCOPE")?;
        let (outer_use, outer_producer, outer_symbol, block_use) =
            self.capture_scopes.last().expect("checked");
        let port = self.cx.rec(record.get("port")?)?;
        // The read names the record its inline let and line attribute it to.
        let attribution = self
            .captured
            .get(address)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let expected_original =
            (self.cx.plan.expressions.get(address)).ok_or(SchemaError::Python("KeyError"))?;
        let ok = match (attribution, actual) {
            ([(read, Some(named))], RowValue::SQLCapturedReference(actual)) => {
                *read == Value::Address(block_use.clone())
                    && original_is(&actual.original, expected_original)
                    && subject_is(&actual.capture, self.cx.r(named)?)
                    && Arc::ptr_eq(&actual.scope, outer_symbol)
                    && record.get("use")?.address() == Some(outer_use)
                    && port.get("owner")?.address() == Some(outer_producer)
                    && ref_is(&actual.column.terminal, self.cx.rv(record.get("port")?)?)
                    && real_is(
                        Some(&actual.realization),
                        self.cx.fact(address)?.realization.as_ref(),
                    )
            }
            _ => false,
        };
        need(ok, "EMISSION_CAPTURE")?;
        let RowValue::SQLCapturedReference(actual) = actual else {
            unreachable!("checked")
        };
        self.source_or_stage(
            &actual.column,
            outer_producer,
            port,
            "EMISSION_CAPTURE_SOURCE",
            "EMISSION_CAPTURE_STAGE",
        )
    }

    /// py 5297: an inline let ending in `terminal`, unit by unit from its innermost body.
    fn verify_inline_units(
        &mut self,
        first: &Address,
        terminal: &Producer,
        scope: CaptureScope,
        category: &str,
    ) -> R<()> {
        let mut addresses = vec![first.clone()];
        loop {
            let last = Value::Address(addresses.last().expect("non-empty").clone());
            let inputs: Vec<&Value> = (self.cx.records.with("use", "consumer", &last)?.iter())
                .map(|r| r.get("producer"))
                .collect::<R<_>>()?;
            need(inputs.len() == 1, "EMISSION_INLINE_USE")?;
            let input = addr(inputs[0])?;
            if !self.inline_units.contains(input) {
                break;
            }
            addresses.push(input.clone());
        }
        addresses.reverse();
        let Producer::Unit(terminal) = terminal else {
            return raise("AttributeError");
        };
        let chain = ast::inline_chain(terminal);
        need(
            chain.len() == addresses.len()
                && chain.iter().all(ast::inline_body)
                && addresses
                    .iter()
                    .all(|a| self.again || !self.observed_bodies.contains_key(a)),
            category,
        )?;
        self.capture_scopes.push(scope);
        let mut result = Ok(());
        for (index, (address, body)) in addresses.iter().zip(&chain).enumerate() {
            result = self
                .cx
                .rec_at(address)
                .and_then(|record| self.verify_unit(index as i64, body, record, true));
            if result.is_err() {
                break;
            }
        }
        self.capture_scopes.pop();
        result
    }

    /// py 5328: the inline let a read renders, unit by unit, over its read's row.
    fn check_inline(
        &mut self,
        target: &Producer,
        block_use: &Record,
        r#use: Option<&Address>,
        producer: Option<&Address>,
    ) -> R<()> {
        let current = self
            .current_bodies
            .last()
            .ok_or(SchemaError::Python("IndexError"))?;
        let (Some(r#use), Some(producer)) = (r#use, producer) else {
            return raise("KeyError");
        };
        let scope = (
            r#use.clone(),
            producer.clone(),
            scan_symbol(current)?,
            block_use.address.clone(),
        );
        self.verify_inline_units(
            addr(block_use.get("producer")?)?,
            target,
            scope,
            "EMISSION_INLINE",
        )
    }

    /// py 5337: one scalar tree against its records.
    fn scalar(
        &mut self,
        actual: &RowValue,
        address: &Address,
        producer: Option<&Address>,
        r#use: Option<&Address>,
        join_contexts: Option<&Contexts>,
    ) -> R<()> {
        let cx = self.cx;
        let record = cx.rec_at(address)?;
        let expected_original =
            (cx.plan.expressions.get(address)).ok_or(SchemaError::Python("KeyError"))?;
        let role = if address.kind == "read" {
            Some(record.get("role")?)
        } else {
            None
        };
        if role.is_some_and(|r| str_is(r, "any")) {
            let local = self.lexical_any.get(addr(record.get("use")?)?).cloned();
            let Some((owner, symbol)) = local else {
                return need(false, "EMISSION_ANY_REFERENCE").map_err(Into::into);
            };
            let port = cx.rec(record.get("port")?)?;
            let port_ref = cx.r(&port.address)?;
            let RowValue::SQLStageReference(actual) = actual else {
                return need(false, "EMISSION_ANY_REFERENCE").map_err(Into::into);
            };
            need(
                original_is(&actual.original, expected_original)
                    && ref_is(&actual.port, port_ref)
                    && port.get("owner")?.address() == Some(&owner)
                    && actual
                        .scope
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &symbol))
                    && actual
                        .column
                        .scope
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &symbol))
                    && ref_is(&actual.column.terminal, port_ref)
                    && real_is(
                        Some(&actual.realization),
                        cx.fact(address)?.realization.as_ref(),
                    ),
                "EMISSION_ANY_REFERENCE",
            )?;
            return self.source_or_stage(
                &actual.column,
                &owner,
                port,
                "EMISSION_ANY_SOURCE",
                "EMISSION_ANY_OUTPUT",
            );
        }
        if role.is_some_and(|r| str_is(r, "element")) {
            // One child of the one list operation being checked (S06).
            need(
                self.lexical_lists.len() == 1 && join_contexts.is_none(),
                "EMISSION_ELEMENT",
            )?;
            let (read_address, operation) = self.lexical_lists.first().expect("checked");
            let collect = collection_source(cx.records, cx.rec_at(read_address)?.get("port")?)?;
            let port = cx.rec(record.get("port")?)?;
            let position = int(port.get("ordinal")?)?;
            let expected = rows::list_element_column(operation, position);
            let same = |a: Option<&Arc<SQLSymbol>>, b: Option<&Arc<SQLSymbol>>| match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            let ok = match (collect, actual) {
                (Some(collect), RowValue::SQLStageReference(actual)) => {
                    *cx.rec(record.get("use")?)?.get("operation")?
                        == Value::Address(collect.address.clone())
                        && original_is(&actual.original, expected_original)
                        && matches!(&operation.original,
                            RowOriginal::Identity(i) if ref_is(&actual.port, &i.r#ref))
                        && same(actual.scope.as_ref(), operation.symbol.as_ref())
                        && same(actual.column.scope.as_ref(), operation.symbol.as_ref())
                        && actual.column.terminal == expected.terminal
                        && actual.column.name == expected.name
                        && expected.name == format!("c{position}")
                        && actual.realization.tag == cx.fact(address)?.value_type.resolved_type.name
                }
                _ => false,
            };
            return need(ok, "EMISSION_ELEMENT").map_err(Into::into);
        }
        if role.is_some_and(|r| str_is(r, "capture")) {
            need(join_contexts.is_none(), "EMISSION_CAPTURE_SCOPE")?;
            return self.check_capture_read(actual, address);
        }
        if let Some(role) = role {
            need(str_is(role, "value"), "EMISSION_READ_ROLE")?;
            let (mut r#use, mut producer) = (r#use.cloned(), producer.cloned());
            if let Some(contexts) = join_contexts {
                let read_use = addr(record.get("use")?)?;
                need(contexts.contains_key(read_use), "EMISSION_MATCH_USE")?;
                let (context_producer, scope, _) = &contexts[read_use];
                r#use = Some(read_use.clone());
                producer = Some(context_producer.clone());
                let RowValue::SQLStageReference(stage) = actual else {
                    return raise("AttributeError");
                };
                need(
                    stage.scope.as_ref().is_some_and(|s| Arc::ptr_eq(s, scope))
                        && stage
                            .column
                            .scope
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(s, scope)),
                    "EMISSION_MATCH_SCOPE",
                )?;
            }
            let RowValue::SQLStageReference(actual) = actual else {
                return need(false, "EMISSION_READ").map_err(Into::into);
            };
            let use_address = r#use.as_ref().ok_or(SchemaError::Python("KeyError"))?;
            need(
                original_is(&actual.original, expected_original)
                    && ref_is(
                        &actual.port,
                        &self.local_port(use_address, record.get("port")?)?,
                    ),
                "EMISSION_READ",
            )?;
            let port = cx.rec(record.get("port")?)?;
            need(
                record.get("use")?.address() == r#use.as_ref()
                    && port.get("owner")?.address() == producer.as_ref()
                    && ref_is(&actual.column.terminal, cx.rv(record.get("port")?)?),
                "EMISSION_READ_OWNER",
            )?;
            let producer = producer
                .as_ref()
                .ok_or(SchemaError::Python("AttributeError"))?;
            let ordinal = int(port.get("ordinal")?)?;
            if let Some(source) = cx.sources.get(producer) {
                let field = get(&source.fields, ordinal)?;
                need(
                    actual
                        .column
                        .field
                        .as_ref()
                        .is_some_and(|f| Arc::ptr_eq(f, field))
                        && actual.column.name == field.column,
                    "EMISSION_SOURCE_READ",
                )?;
            } else if producer.kind == "unnest" {
                let Some(contexts) = join_contexts else {
                    return need(false, "EMISSION_UNNEST_READ_SCOPE").map_err(Into::into);
                };
                let expected = get(&contexts[use_address].2, ordinal)?;
                // shortcut: a nested read of the Unnest input compares as unequal.
                need(
                    matches!(expected, StageColumnOrNestedRead::StageColumn(e) if _same_read(&actual.column, e)),
                    "EMISSION_UNNEST_READ",
                )?;
            } else {
                let body = self.observed(producer)?;
                let expected = stage_column_at(body, ordinal)?;
                need(
                    real_is(
                        actual.column.realization.as_ref(),
                        expected.realization.as_ref(),
                    ) && actual.column.name == column_name(body, ordinal)?,
                    "EMISSION_STAGE_READ",
                )?;
            }
            return Ok(());
        }
        let fact = cx.fact(address)?;
        let matches_site = || {
            let reference = expected_original.r#ref();
            (cx.plan.literal_sites.iter())
                .filter(|s| Arc::ptr_eq(&s.position.expression, reference))
                .cloned()
                .collect::<Vec<_>>()
        };
        if address.kind == "literal" {
            return self.literal(actual, address, None);
        }
        if address.kind == "parameter_read" {
            let CompiledPlanValue::CompiledParameterRead(read) = expected_original else {
                return raise("AttributeError");
            };
            let parameter = &read.parameter;
            let RowValue::SQLParameterRead(actual) = actual else {
                return need(false, "EMISSION_PARAMETER_READ").map_err(Into::into);
            };
            let physical = parameters::parameter_physical(self.family(), &parameter.tag);
            need(
                leaf_original_is(&actual.original, expected_original)
                    && cx
                        .plan
                        .parameter_uses
                        .iter()
                        .any(|u| Arc::ptr_eq(&actual.r#use, u))
                    && leaf_original_is(&actual.r#use.original, expected_original)
                    && actual.r#use.slot.is_none()
                    && parameter_is(actual.r#use.parameter.as_ref(), parameter)
                    && cx.plan.parameters.iter().any(|p| Arc::ptr_eq(p, parameter))
                    && actual.physical_type == actual.r#use.physical_type
                    && physical == Some(actual.physical_type.as_str())
                    && real_is(Some(&actual.realization), fact.realization.as_ref()),
                "EMISSION_PARAMETER_READ",
            )?;
            self.used_parameters.push(actual.r#use.clone());
            return Ok(());
        }
        if address.kind == "null_literal" {
            let matches = matches_site();
            let ok = match actual {
                RowValue::SQLNull(null) => {
                    leaf_original_is(&null.original, expected_original)
                        && matches.len() == 1
                        && site_is(&null.site, &matches[0])
                        && null_literal_value(expected_original)?
                        && [
                            "Bool",
                            "Int",
                            "Float",
                            "Text",
                            "Decimal",
                            "Date",
                            "Timestamp",
                            "UUID",
                            "Duration",
                            "Instant",
                            "Enum",
                        ]
                        .contains(&fact.value_type.resolved_type.name.as_str())
                        && fact.value_type.nullability.value() == "nullable"
                }
                _ => false,
            };
            return need(ok, "EMISSION_NULL_LITERAL").map_err(Into::into);
        }
        let operator = items(record.get("operator")?)?;
        let [role, token] = operator.as_ref() else {
            return raise("ValueError");
        };
        let (Value::Str(role), Value::Str(token)) = (role, token) else {
            return raise("TypeError");
        };
        let (role, token) = (role.as_str(), token.as_str());
        let children: Vec<Address> = (items(record.get("operands")?)?.iter())
            .map(|c| addr(c).cloned())
            .collect::<R<_>>()?;
        if role == "list" {
            // A list operation (S06): the whole group of its read port in the reading body's
            // input, then its body and test.
            use crate::_project::project_compiled_lowering::group_at;
            use pietto_emit::_project::project_sql_emission_verification::{
                _nested_group_read, _same_nested_read,
            };
            let read_record =
                cx.rec_at(children.first().ok_or(SchemaError::Python("IndexError"))?)?;
            let port = cx.rec(read_record.get("port")?)?;
            let body = producer.and_then(|p| self.observed_bodies.get(p));
            let ordinal = int(port.get("ordinal")?)?;
            let value = |a: Option<&Address>| a.map_or(Value::None, |a| Value::Address(a.clone()));
            let ok = match (body, actual) {
                (Some(body), RowValue::SQLListOperation(actual)) if join_contexts.is_none() => {
                    let identity = (cx.plan.expression_identities.get(address))
                        .ok_or(SchemaError::Python("KeyError"))?;
                    identity_is(&actual.original, identity)
                        && actual.operation == token
                        && real_is(
                            Some(&actual.realization),
                            cx.fact(address)?.realization.as_ref(),
                        )
                        && actual.operands.len() + 1 == children.len()
                        && str_is(read_record.get("role")?, "value")
                        && *read_record.get("use")? == value(r#use)
                        && *port.get("owner")? == value(producer)
                        && ref_is(
                            &actual.port,
                            &self.local_port(
                                r#use.ok_or(SchemaError::Python("KeyError"))?,
                                read_record.get("port")?,
                            )?,
                        )
                        && {
                            let index = usize::try_from(ordinal).or(raise("IndexError"))?;
                            let expected = match group_at(body, index)? {
                                Some(group) => _nested_group_read(
                                    &group,
                                    ordinal,
                                    &actual.read.port,
                                    &scan_symbol(
                                        (self.current_bodies.last())
                                            .ok_or(SchemaError::Python("IndexError"))?,
                                    )?,
                                ),
                                None => None,
                            };
                            expected.is_some_and(|e| _same_nested_read(&actual.read, &e))
                        }
                        && actual.read.port.plan_ref() == actual.port
                        && match (&actual.symbol, token == "len") {
                            (None, true) => true,
                            (Some(symbol), false) => {
                                symbol_is(symbol, &identity.r#ref, 0, rows::LIST_ALIAS)
                            }
                            _ => false,
                        }
                }
                _ => false,
            };
            need(ok, "EMISSION_LIST")?;
            let RowValue::SQLListOperation(actual) = actual else {
                unreachable!("checked")
            };
            self.lexical_lists
                .insert(children[0].clone(), actual.clone());
            let mut result = Ok(());
            for (operand, child) in actual.operands.iter().zip(&children[1..]) {
                result = self.scalar(operand, child, producer, r#use, None);
                if result.is_err() {
                    break;
                }
            }
            self.lexical_lists.shift_remove(&children[0]);
            return result;
        }
        if BLOCK_READ_OPERATORS.contains(&(role, token)) {
            return self.block_read(
                actual,
                address,
                role,
                token,
                &children,
                producer,
                r#use,
                join_contexts,
            );
        }
        if let RowValue::SQLUnary(unary) = actual {
            need(
                role == "unary"
                    && children.len() == 1
                    && leaf_original_is(&unary.original, expected_original),
                "EMISSION_SIGN",
            )?;
            return self.scalar(
                &operand_value(&unary.operand),
                &children[0],
                producer,
                r#use,
                join_contexts,
            );
        }
        let kind = match role {
            "unary" => "sign",
            "not" => "not",
            "comparison" => "comparison",
            "null_test" => "null_test",
            "between" => "between",
            "scalar_call" => "scalar_call",
            "conditional" => "conditional",
            "membership" => "membership",
            "cast" => "cast",
            _ if token == "and" || token == "or" => "logical",
            _ => "arithmetic",
        };
        let identity = cx.plan.expression_identities.get(address);
        let ok = match (actual, identity) {
            (RowValue::SQLOperation(operation), Some(identity)) => {
                identity_is(&operation.original, identity)
                    && operation.kind == kind
                    && operation.operands.len() == children.len()
                    && real_is(Some(&operation.realization), fact.realization.as_ref())
            }
            (RowValue::SQLOperation(_), None) => return raise("KeyError"),
            _ => false,
        };
        need(ok, "EMISSION_OPERATION")?;
        let RowValue::SQLOperation(operation) = actual else {
            unreachable!("checked")
        };
        let facts = (children.iter())
            .map(|child| cx.fact(child))
            .collect::<R<Vec<_>>>()?;
        let civil = match token {
            // Its SQL holds the origin, which stays a `Text` literal here.
            "date_bin" => vec![None; facts.len()],
            // The text of a `let` stays a column.
            "instant" if children.first().is_none_or(|time| time.kind != "literal") => {
                vec![None; facts.len()]
            }
            _ => civil_literals(role, token, &facts),
        };
        let written = operation.written();
        let callee = operation.original.callee_name();
        let positions = rows::written_operand_order(
            self.family(),
            kind,
            callee,
            &operation.realization.tag,
            children.len(),
            rows::written_form(&Ast::default(), callee, &operation.operands),
        );
        let mut repeats = 0;
        for (operand, (position, again)) in written.into_iter().zip(positions) {
            if again {
                if !rows::holds_placeholder(&operation.operands[position]) {
                    continue;
                }
                repeats += 1;
            }
            if civil[position].is_some() {
                self.literal(operand, &children[position], civil[position])?;
                continue;
            }
            let outer = self.again;
            self.again |= again;
            let checked = self.scalar(operand, &children[position], producer, r#use, join_contexts);
            self.again = outer;
            checked?;
        }
        Ok(need(
            operation.repeats.len() == repeats,
            "EMISSION_OPERATION",
        )?)
    }

    /// A literal, cast to its own type, or to the `Date` or `Timestamp` that a `Text` literal
    /// compares as in its test (`civil`).
    fn literal(&mut self, actual: &RowValue, address: &Address, civil: Option<&str>) -> R<()> {
        let cx = self.cx;
        let expected_original =
            (cx.plan.expressions.get(address)).ok_or(SchemaError::Python("KeyError"))?;
        let fact = cx.fact(address)?;
        let RowValue::SQLAnchor(anchor) = actual else {
            return need(false, "EMISSION_LITERAL").map_err(Into::into);
        };
        let labelled = civil == Some("Enum");
        let physical = match civil {
            Some(_) if labelled && self.family() == "postgres" => Some("pg_enum"),
            Some(tag) if !labelled => parameters::parameter_physical(self.family(), tag),
            _ => parameters::literal_physical(self.family(), &fact.value_type.resolved_type.name),
        }
        .ok_or(SchemaError::Python("KeyError"))?;
        need(
            leaf_original_is(&anchor.original, expected_original)
                && anchor.physical_type == physical
                && anchor.label.is_some() == labelled,
            "EMISSION_LITERAL",
        )?;
        let matches: Vec<_> = (cx.plan.literal_sites.iter())
            .filter(|s| Arc::ptr_eq(&s.position.expression, expected_original.r#ref()))
            .collect();
        let (leaf_original, leaf_site) = match &anchor.operand {
            SQLLiteralOrSQLParameter::SQLLiteral(l) => (&l.original, &l.site),
            SQLLiteralOrSQLParameter::SQLParameter(p) => (&p.original, &p.site),
        };
        need(
            matches.len() == 1
                && leaf_original_is(leaf_original, expected_original)
                && site_is(leaf_site, matches[0]),
            "EMISSION_LITERAL_SITE",
        )?;
        match &anchor.operand {
            SQLLiteralOrSQLParameter::SQLParameter(leaf) => {
                let slot_is = match (&leaf.r#use.slot, &leaf.fixed) {
                    (Some(Slot::Compiled(a)), Fixed::Compiled(f)) => Arc::ptr_eq(a, &f.slot),
                    _ => false,
                };
                need(
                    cx.plan
                        .parameter_uses
                        .iter()
                        .any(|u| Arc::ptr_eq(&leaf.r#use, u))
                        && leaf_original_is(&leaf.r#use.original, expected_original)
                        && slot_is
                        && matches!(&leaf.fixed, Fixed::Compiled(f)
                            if cx.plan.fixed_envelope.values.iter().any(|v| Arc::ptr_eq(f, v))),
                    "EMISSION_PARAMETER",
                )?;
                self.used_parameters.push(leaf.r#use.clone());
            }
            SQLLiteralOrSQLParameter::SQLLiteral(leaf) => need(
                parameters::same_value(&leaf.value, &fact.value)
                    .map_err(|raised| SchemaError::Python(raised.class))?
                    && parameters::literal_digits(&leaf.value)
                        == parameters::literal_digits(&fact.value),
                "EMISSION_LITERAL_VALUE",
            )?,
        }
        Ok(())
    }

    /// py 5562-5642: an executed block read (EXISTS, ANY, scalar value, membership).
    #[allow(clippy::too_many_arguments)]
    fn block_read(
        &mut self,
        actual: &RowValue,
        address: &Address,
        role: &str,
        token: &str,
        children: &[Address],
        producer: Option<&Address>,
        r#use: Option<&Address>,
        join_contexts: Option<&Contexts>,
    ) -> R<()> {
        let cx = self.cx;
        let operand_free = role != "relation_membership";
        let predicate_read = role == "exists" && !children.is_empty();
        let this = Value::Address(address.clone());
        let described = cx
            .records
            .with("expression_block_use", "operation", &this)?;
        need(
            described.len() == 1 && children.len() == usize::from(predicate_read || !operand_free),
            "EMISSION_BLOCK_READ",
        )?;
        let block_use = described[0];
        let RowValue::SQLBlockRead(read) = actual else {
            return raise("AttributeError");
        };
        let target = &read.target;
        let compared: &[Address] = if predicate_read { &[] } else { children };
        let producer_address = addr(block_use.get("producer")?)?;
        let inline = self.inline_units.contains(producer_address);
        if inline {
            need(read.operands.len() == compared.len(), "EMISSION_BLOCK_READ")?;
            // A membership read renders its left value before the let.
            for (operand, child) in read.operands.iter().zip(compared) {
                self.scalar(operand, child, producer, r#use, join_contexts)?;
            }
            self.check_inline(&target.producer, block_use, r#use, producer)?;
        }
        let identity =
            (cx.plan.expression_identities.get(address)).ok_or(SchemaError::Python("KeyError"))?;
        let consumers: HashSet<&Value> = match join_contexts {
            Some(contexts) if !contexts.is_empty() => contexts
                .keys()
                .map(|u| cx.rec_at(u).and_then(|r| r.get("consumer")))
                .collect::<R<_>>()?,
            _ => {
                let r#use = r#use.ok_or(SchemaError::Python("KeyError"))?;
                HashSet::from([cx.rec_at(r#use)?.get("consumer")?])
            }
        };
        let use_ref = cx.r(&block_use.address)?;
        let column = match block_use.get("column")? {
            Value::None => None,
            value => Some(int(value)?),
        };
        let producer_ok = if let Some(source) = cx.sources.get(producer_address) {
            matches!(&target.producer, Producer::Source(s) if Arc::ptr_eq(s, source))
                && matches!(&target.source, Some(OrCompiled::Compiled(s)) if Arc::ptr_eq(&s.r#ref, cx.r(producer_address)?))
        } else {
            target.source.is_none()
                && producer_is_unit(&target.producer, self.observed_bodies.get(producer_address))
        };
        need(
            identity_is(&read.original, identity)
                && read.kind == token
                && read.column == column
                && read.operands.len() == compared.len()
                && read.predicate.is_some() == predicate_read
                && real_is(
                    Some(&read.realization),
                    cx.fact(address)?.realization.as_ref(),
                )
                && consumers == HashSet::from([block_use.get("consumer")?])
                && subject_is(&target.r#use, use_ref)
                && symbol_is(
                    &target.symbol,
                    use_ref,
                    0,
                    &format!("e{}", block_use.address.position),
                )
                && producer_ok,
            "EMISSION_BLOCK_READ",
        )?;
        if !inline {
            for (operand, child) in read.operands.iter().zip(compared) {
                self.scalar(operand, child, producer, r#use, join_contexts)?;
            }
        }
        if predicate_read {
            self.lexical_any.insert(
                block_use.address.clone(),
                (producer_address.clone(), target.symbol.clone()),
            );
            let predicate = read.predicate.as_ref().expect("checked");
            let result = self.scalar(predicate, &children[0], producer, r#use, join_contexts);
            self.lexical_any.remove(&block_use.address);
            result?;
        }
        Ok(())
    }

    /// py 5683: a Collect column against its records alone (Phase71 S09).
    #[allow(clippy::too_many_arguments)]
    fn check_collect(
        &mut self,
        column: &RowColumn,
        position: usize,
        address: &Address,
        record: &Record,
        r#use: &Address,
        producer: &Address,
        r#final: bool,
    ) -> R<()> {
        let cx = self.cx;
        let expression = addr(cx.rec_at(address)?.get("source")?)?;
        let this = Value::Address(expression.clone());
        let described = cx
            .records
            .with("expression_block_use", "operation", &this)?;
        let RowColumn::Collect(column) = column else {
            return need(false, "EMISSION_COLLECT").map_err(Into::into);
        };
        need(
            expression.kind == "operation"
                && cx
                    .rec_at(expression)?
                    .get("operator")?
                    .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
                && described.len() == 1
                && described[0].get("consumer")?.address() == Some(&record.address)
                && described[0].get("column")?.is_none(),
            "EMISSION_COLLECT",
        )?;
        let block_use = described[0];
        let n = block_use.address.position;
        let expression_ref = cx.r(expression)?;
        let Some(item) = (cx.plan.collects.iter()).rfind(|c| Arc::ptr_eq(&c.r#ref, expression_ref))
        else {
            return need(false, "EMISSION_COLLECT").map_err(Into::into);
        };
        let lateral = &column.lateral;
        let target = &lateral.target;
        let collect_is = |c: &collecting::CollectRef| matches!(c, OrCompiled::Compiled(c) if Arc::ptr_eq(c, item));
        need(
            collect_is(&column.collect)
                && collect_is(&lateral.collect)
                && Arc::ptr_eq(&item.export, cx.r(address)?)
                && Arc::ptr_eq(&item.r#use, cx.r(&block_use.address)?)
                && Arc::ptr_eq(&item.block, cx.r(&record.address)?)
                && target.source.is_none()
                && subject_is(&target.r#use, &item.r#use)
                && symbol_is(&target.symbol, &item.r#use, 0, &format!("e{n}"))
                && ref_is(&lateral.symbol.binding, &item.r#ref)
                && lateral.symbol.name == format!("g{n}"),
            "EMISSION_COLLECT",
        )?;
        let producer_address = addr(block_use.get("producer")?)?;
        if self.inline_units.contains(producer_address) {
            let current = self
                .current_bodies
                .last()
                .ok_or(SchemaError::Python("IndexError"))?;
            let scope = (
                r#use.clone(),
                producer.clone(),
                scan_symbol(current)?,
                block_use.address.clone(),
            );
            self.verify_inline_units(
                producer_address,
                &target.producer,
                scope,
                "EMISSION_COLLECT_INLINE",
            )?;
        }
        let Producer::Unit(Unit::Result(unit)) = &target.producer else {
            return raise("AttributeError");
        };
        let owner = Value::Address(producer_address.clone());
        let children: Vec<&Address> = (cx.records.with("port", "owner", &owner)?.iter())
            .map(|r| &r.address)
            .collect();
        let width = children.len();
        let Some(order) = &unit.order else {
            return need(false, "EMISSION_COLLECT_TERMINAL").map_err(Into::into);
        };
        let child_refs: Vec<&Ref> = children.iter().map(|p| cx.r(p)).collect::<R<_>>()?;
        need(
            matches!(self.observed_bodies.get(producer_address), Some(Unit::Result(b)) if Arc::ptr_eq(b, unit))
                && unit.columns.len() == width
                && width > 0
                && item.children.len() == width
                && (item.children.iter().zip(&child_refs)).all(|(a, b)| Arc::ptr_eq(a, b))
                && (unit.columns.iter().zip(&children))
                    .all(|(c, p)| cx.port(p).is_ok_and(|port| port_is(result_export(c), port))),
            "EMISSION_COLLECT_TERMINAL",
        )?;
        let visible: Vec<String> = (unit.columns.iter().enumerate())
            .map(|(j, c)| match &unit.symbol {
                Some(_) => get(&unit.cte_columns, j as i64).map(|s| s.name.clone()),
                None => Ok(result_label(c).to_owned()),
            })
            .collect::<R<_>>()?;
        let (ordinal, wrapper) = (&lateral.ordinal, &lateral.wrapper);
        let (keys, scope, reads): (Vec<(&Arc<_>, String, &str)>, Arc<SQLSymbol>, Vec<String>);
        if unit.distinct.is_none() {
            keys = (order.items.iter())
                .map(|i| (i, i.read.name.clone(), i.direction.as_str()))
                .collect();
            scope = unit.scan.symbol.clone();
            reads = visible.clone();
            need(
                wrapper.is_none()
                    && unit
                        .ordinal
                        .as_ref()
                        .is_some_and(|o| Arc::ptr_eq(o, ordinal)),
                "EMISSION_COLLECT_ORDINAL",
            )?;
        } else {
            let positions: Vec<Vec<usize>> = (order.items.iter())
                .map(|i| {
                    (unit.columns.iter().enumerate())
                        .filter(|(_, c)| Arc::ptr_eq(result_read(c), &i.read))
                        .map(|(j, _)| j)
                        .collect()
                })
                .collect();
            let Some(wrapper) = wrapper else {
                return need(false, "EMISSION_COLLECT_ORDINAL").map_err(Into::into);
            };
            need(
                unit.ordinal.is_none()
                    && symbol_is(wrapper, &item.r#ref, 0, &format!("d{n}"))
                    && positions.iter().all(|j| j.len() == 1),
                "EMISSION_COLLECT_ORDINAL",
            )?;
            keys = (order.items.iter().zip(&positions))
                .map(|(i, j)| (i, visible[j[0]].clone(), i.direction.as_str()))
                .collect();
            scope = wrapper.clone();
            reads = (0..width).map(|j| format!("c{j}")).collect();
        }
        let order_ref = match &order.order {
            OrCompiled::Compiled(o) => &o.r#ref,
            OrCompiled::Project(_) => return raise("AttributeError"),
        };
        need(
            Arc::ptr_eq(&ordinal.order, order)
                && Arc::ptr_eq(&ordinal.scope, &scope)
                && ordinal.keys.len() == keys.len()
                && (ordinal.keys.iter().zip(&keys)).all(|((i, name, direction), (j, n, d))| {
                    Arc::ptr_eq(i, j) && name == n && direction == d
                })
                && symbol_is(
                    &ordinal.symbol,
                    order_ref,
                    width as i64,
                    &format!("c{width}"),
                ),
            "EMISSION_COLLECT_ORDINAL",
        )?;
        let labels: Vec<String> = if r#final {
            let mut labels = vec![
                super::text(cx.rec_at(address)?.get("label")?)
                    .ok_or(SchemaError::Python("TypeError"))?
                    .to_owned(),
            ];
            for p in &children {
                labels.push(
                    super::text(cx.rec_at(p)?.get("label")?)
                        .ok_or(SchemaError::Python("TypeError"))?
                        .to_owned(),
                );
            }
            labels
        } else {
            std::iter::once(format!("c{position}"))
                .chain((0..width).map(|j| format!("c{position}_{j}")))
                .collect()
        };
        let own = cx.r(address)?;
        let carriers: Vec<(String, &String, &Ref)> = std::iter::once(collecting::COUNT.to_owned())
            .chain((0..width).map(|j| format!("a{j}")))
            .zip(&labels)
            .zip(std::iter::once(own).chain(child_refs.iter().copied()))
            .map(|((c, l), r)| (c, l, r))
            .collect();
        need(
            lateral.sources == visible
                && lateral.arrays.len() == width
                && (lateral.arrays.iter().enumerate()).all(|(j, (r, read, name, alias))| {
                    ref_is(r, child_refs[j])
                        && *read == reads[j]
                        && *name == ordinal.symbol.name
                        && *alias == format!("a{j}")
                })
                && column.carriers.len() == carriers.len()
                && (column.carriers.iter().zip(&carriers))
                    .all(|((a, b, r), (c, l, s))| a == c && b == *l && ref_is(r, s))
                && column.label == labels[0]
                && symbol_is(&column.symbol, own, position as i64 + 1, &labels[0])
                && column.column.position == position as i64
                && column.column.name == labels[0],
            "EMISSION_COLLECT_CARRIERS",
        )?;
        Ok(())
    }

    /// py 5829.
    fn verify_unit(&mut self, index: i64, body: &Unit, record: &Record, inline: bool) -> R<()> {
        self.current_bodies.push(body.clone());
        let result = self.verify_unit_body(index, body, record, inline);
        self.current_bodies.pop();
        result
    }

    /// py 5836: a LATERAL right input's inline let, unit by unit, over the JOIN's left input row.
    fn check_lateral(&mut self, body: &Unit, record: &Record) -> R<()> {
        let Unit::Join(body) = body else {
            return need(false, "JOIN_UNIT").map_err(Into::into);
        };
        let inputs = items(record.get("inputs")?)?;
        let [left_use, right_use] = inputs.as_ref() else {
            return raise("ValueError");
        };
        let producer = addr(self.cx.rec(right_use)?.get("producer")?)?;
        if !self.inline_units.contains(producer) {
            return Ok(());
        }
        let scope = (
            addr(left_use)?.clone(),
            addr(self.cx.rec(left_use)?.get("producer")?)?.clone(),
            body.inputs.0.symbol.clone(),
            addr(right_use)?.clone(),
        );
        self.verify_inline_units(producer, &body.inputs.1.producer, scope, "EMISSION_LATERAL")
    }

    /// py 5858.
    fn verify_unit_body(
        &mut self,
        index: i64,
        body: &Unit,
        record: &Record,
        inline: bool,
    ) -> R<()> {
        let cx = self.cx;
        let kind = record.address.kind.as_str();
        match kind {
            "join" => {
                self.check_lateral(body, record)?;
                super::verify_compiled_join_unit(body, record, cx, &self.observed_bodies)?;
                let Unit::Join(join) = body else {
                    unreachable!("checked")
                };
                let predicate = record.get("predicate")?;
                if !predicate.is_none() {
                    let inputs = items(record.get("inputs")?)?;
                    let mut contexts = Contexts::new();
                    for (a, item) in inputs.iter().zip([&join.inputs.0, &join.inputs.1]) {
                        let a = addr(a)?;
                        let producer = addr(cx.rec_at(a)?.get("producer")?)?.clone();
                        contexts.insert(
                            a.clone(),
                            (producer, item.symbol.clone(), item.columns.clone()),
                        );
                    }
                    let Some(value) = &join.predicate else {
                        return raise("AttributeError");
                    };
                    self.scalar(value, addr(predicate)?, None, None, Some(&contexts))?;
                }
                self.observed_bodies
                    .insert(record.address.clone(), body.clone());
                return Ok(());
            }
            "set" => {
                super::verify_compiled_set_unit(body, record, cx, &self.observed_bodies)?;
                self.observed_bodies
                    .insert(record.address.clone(), body.clone());
                return Ok(());
            }
            "table_function" => {
                super::verify_compiled_function_unit(body, record, cx)?;
                self.observed_bodies
                    .insert(record.address.clone(), body.clone());
                return Ok(());
            }
            "values" => {
                super::verify_compiled_values_unit(body, record, cx)?;
                self.observed_bodies
                    .insert(record.address.clone(), body.clone());
                return Ok(());
            }
            "result" => {
                let last = items(record.get("layout")?)?
                    .last()
                    .cloned()
                    .ok_or(SchemaError::Python("IndexError"))?;
                need(
                    last.is_none() == inline && (inline || last == Value::Int(index)),
                    "EMISSION_UNIT",
                )?;
                super::verify_compiled_result_unit(body, record, cx, &self.observed_bodies, index)?;
                if let Unit::Result(result) = body
                    && let Some(read) = result.limit.as_ref().and_then(|limit| limit.parameter())
                {
                    let read = RowValue::SQLParameterRead(read.clone());
                    let operand = addr(record.get("limit_literal")?)?;
                    self.scalar(&read, operand, None, None, None)?;
                }
                self.observed_bodies
                    .insert(record.address.clone(), body.clone());
                return Ok(());
            }
            _ => {}
        }
        let Unit::Row(body) = body else {
            return need(false, "EMISSION_UNIT_KIND").map_err(Into::into);
        };
        need(
            matches!(kind, "row" | "aggregate" | "window"),
            "EMISSION_UNIT_KIND",
        )?;
        let layout = items(record.get("layout")?)?;
        let [name, native_names, alias, r#final, position] = layout.as_ref() else {
            return raise("ValueError");
        };
        let own = cx.r(&record.address)?;
        let stage_kind = if kind == "row" {
            super::text(record.get("stage")?).ok_or(SchemaError::Python("TypeError"))?
        } else {
            kind
        };
        let block_ok = match &body.block {
            OrCompiled::Compiled(block) => {
                Arc::ptr_eq(&block.r#ref, own) && block.kind.value() == stage_kind
            }
            OrCompiled::Project(_) => false,
        };
        need(
            position.is_none() == inline
                && (inline || *position == Value::Int(index))
                && index == body.index
                && (!inline || kind == "row")
                && block_ok
                && *r#final == Value::Bool(body.r#final)
                && symbol_name_is(body.symbol.as_ref(), name)
                && names_are(&body.cte_columns, native_names)?
                && str_is(alias, &body.scan.symbol().name),
            "EMISSION_UNIT",
        )?;
        let r#final = body.r#final;
        let producer = addr(record.get("input")?)?;
        let r#use = addr(record.get("use")?)?;
        let use_ref = cx.r(r#use)?;
        let binding = (cx.bindings_by_ref.get(r#use)).ok_or(SchemaError::Python("KeyError"));
        if let Some(source) = cx.sources.get(producer) {
            let ok = match &body.scan {
                Scan::Source(scan) => {
                    Arc::ptr_eq(&scan.realization, source)
                        && matches!(&scan.source, OrCompiled::Compiled(s) if Arc::ptr_eq(&s.r#ref, cx.r(producer)?))
                        && subject_is(&scan.r#use, use_ref)
                        && Arc::ptr_eq(&scan.binding, binding?)
                }
                _ => false,
            };
            need(ok, "EMISSION_SCAN")?;
        } else if cx.rec_at(producer)?.get("owner")? != record.get("owner")? {
            let ok = match &body.scan {
                Scan::Named(scan) => {
                    scan.body == *self.observed(producer)?
                        && subject_is(&scan.r#use, use_ref)
                        && Arc::ptr_eq(&scan.binding, binding?)
                }
                _ => false,
            };
            need(ok, "EMISSION_NAMED_USE")?;
        } else {
            let observed = self.observed(producer);
            let ok = match &body.scan {
                Scan::Join(scan) => {
                    producer.kind == "join"
                        && subject_is(&scan.tail, use_ref)
                        && matches!(observed?, Unit::Join(b) if Arc::ptr_eq(b, &scan.body))
                }
                Scan::Stage(scan) => {
                    producer.kind != "join"
                        && matches!((&scan.block, &body.block), (OrCompiled::Compiled(a), OrCompiled::Compiled(b)) if Arc::ptr_eq(a, b))
                        && matches!(observed?, Unit::Row(b) if Arc::ptr_eq(b, &scan.body))
                }
                _ => false,
            };
            need(ok, "EMISSION_DEPENDENCY")?;
        }
        let ports = items(record.get("outputs")?)?;
        need(body.columns.len() == ports.len(), "EMISSION_COLUMNS")?;
        let nested: Vec<&Arc<CollectColumn>> = (body.columns.iter())
            .filter_map(|c| match c {
                RowColumn::Collect(c) => Some(c),
                _ => None,
            })
            .collect();
        need(
            body.laterals.len() == nested.len()
                && (body.laterals.iter().zip(&nested)).all(|(l, c)| Arc::ptr_eq(l, &c.lateral)),
            "EMISSION_LATERALS",
        )?;
        // A MySQL `first` or `last` only in the S13 statement the records name.
        let ranked = self.family() == "mysql"
            && kind == "aggregate"
            && grouping::ranked_records(
                &cx.plan.ir.completed.root.records,
                self.entry,
                Some(&record.address),
            )?
            .is_some();
        let body_unit = Unit::Row(body.clone());
        for (position, (column, address)) in body.columns.iter().zip(ports.iter()).enumerate() {
            let address = addr(address)?;
            let port = cx.rec_at(address)?;
            let is_nested = matches!(column, RowColumn::Collect(_));
            need(
                row_ordinal(column) == position as i64
                    && row_export_is(column, cx.port(address)?)
                    // A Collect column's labels are checked with its carriers.
                    && (is_nested
                        || str_is(
                            port.get("label")?,
                            key_name(column).unwrap_or_else(|| row_label(column)),
                        ))
                    && ref_is(&row_column(column).terminal, cx.r(address)?)
                    && real_is(row_column(column).realization.as_ref(), cx.fact(address)?.realization.as_ref()),
                "EMISSION_COLUMN",
            )?;
            let expression = addr(port.get("source")?)?;
            if expression.kind == "operation"
                && cx
                    .rec_at(expression)?
                    .get("operator")?
                    .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
            {
                need(kind == "row", "EMISSION_COLLECT")?;
                self.check_collect(column, position, address, record, r#use, producer, r#final)?;
                continue;
            }
            match column {
                RowColumn::Carry(_) | RowColumn::AggregateKey(_) => {
                    let (input_port, read) = match column {
                        RowColumn::Carry(c) => (&c.input_port, &c.read),
                        RowColumn::AggregateKey(c) => (&c.input_port, &c.read),
                        _ => unreachable!("matched"),
                    };
                    let described = cx.rec_at(expression)?;
                    need(
                        described.address.kind == "read"
                            && ref_is(input_port, &self.local_port(r#use, described.get("port")?)?)
                            && ref_is(&read.terminal, cx.rv(described.get("port")?)?),
                        "EMISSION_CARRY",
                    )?;
                    let read_port = cx.rec(described.get("port")?)?;
                    self.source_or_stage(
                        read,
                        producer,
                        read_port,
                        "EMISSION_CARRY_SOURCE",
                        "EMISSION_CARRY_NAME",
                    )?;
                    if let RowColumn::AggregateKey(column) = column {
                        let realization = read.realization.as_ref();
                        let key_problem = match realization {
                            Some(r) => grouping::group_key_problem(r, true).is_some(),
                            None => return raise("AttributeError"),
                        };
                        need(
                            kind == "aggregate"
                                && matches!(&column.key, OrCompiled::Compiled(k) if Arc::ptr_eq(&k.r#ref, cx.r(expression)?))
                                && !key_problem,
                            "EMISSION_GROUP_KEY",
                        )?;
                        let aggregation = body.aggregation.as_ref().map(|s| &s.aggregation);
                        let ok = match &column.column.aggregate {
                            Some(origin) => {
                                origin.kind == "group_key"
                                    && aggregation
                                        .is_some_and(|a| aggregation_is(&origin.aggregation, a))
                                    && matches!(&column.export, OrCompiled::Compiled(p) if ref_is(&origin.result, &p.r#ref))
                                    && origin.inputs.len() == 1
                                    && origin.inputs[0] == read.terminal
                                    && matches!((&origin.key, &column.key), (Some(OrCompiled::Compiled(a)), OrCompiled::Compiled(b)) if Arc::ptr_eq(a, b))
                            }
                            None => false,
                        };
                        need(ok, "EMISSION_GROUP_ORIGIN")?;
                    }
                }
                RowColumn::ResultGroup(column) => {
                    self.check_group_column(
                        column, position, address, record, r#use, producer, &body_unit, r#final,
                    )?;
                }
                RowColumn::Window(column) => {
                    let described = cx.rec_at(expression)?;
                    let arguments = items(described.get("arguments")?)?;
                    need(
                        kind == "window"
                            && expression.kind == "window_value"
                            && column.arguments.len() == arguments.len(),
                        "EMISSION_WINDOW_COLUMN",
                    )?;
                    let frame = cx.rec(described.get("specification")?)?.get("frame")?;
                    let guard = column.guard.as_ref();
                    if let Some((guard, leaf)) =
                        guard.and_then(|guard| Some((guard, guard.parameter.as_ref()?)))
                    {
                        let bound = if guard.side == FrameSide::Before {
                            2
                        } else {
                            1
                        };
                        let offset = super::nth(&super::nth(frame, bound)?, 1)?;
                        let leaf = RowValue::SQLParameterRead(leaf.clone());
                        self.scalar(&leaf, addr(&offset)?, Some(producer), Some(r#use), None)?;
                    }
                    // A header-parameter argument is a placeholder leaf in native order; the
                    // window stage check covers every other argument.
                    for (argument, pair) in column.arguments.iter().zip(arguments.iter()) {
                        let at_address = addr(&super::nth(pair, 1)?)?.clone();
                        if at_address.kind == "parameter_read" {
                            let Some(parameter) = &argument.parameter else {
                                return need(false, "EMISSION_PARAMETER_READ").map_err(Into::into);
                            };
                            self.scalar(
                                &RowValue::SQLParameterRead(parameter.clone()),
                                &at_address,
                                Some(producer),
                                Some(r#use),
                                None,
                            )?;
                        }
                    }
                    if let (Some(actual), false) = (&column.specification.frame, frame.is_none()) {
                        for (leaf, at) in actual.parameters.iter().zip([1, 2]) {
                            let offset = super::nth(&super::nth(frame, at)?, 1)?;
                            let described = offset.address().filter(|a| a.kind == "parameter_read");
                            need(
                                leaf.is_some() == described.is_some(),
                                "EMISSION_FRAME_OFFSET",
                            )?;
                            if let (Some(leaf), Some(offset)) = (leaf, described) {
                                let leaf = RowValue::SQLParameterRead(leaf.clone());
                                self.scalar(&leaf, offset, Some(producer), Some(r#use), None)?;
                            }
                        }
                    }
                }
                RowColumn::AggregateValue(column) => {
                    // MySQL writes one that binds a value again in each further SELECT of the
                    // grouping sets.
                    let further = match &body.aggregation {
                        Some(stage) if column.holds_placeholder() => {
                            let of = |value: &Arc<grouping::AggregateValueColumn>| {
                                value.function.clone()
                            };
                            let functions: Vec<String> = stage.values.iter().map(of).collect();
                            further_selects(&cx.request.family, &stage.sets, &functions)
                        }
                        _ => 0,
                    };
                    need(column.again.len() == further, "EMISSION_AGGREGATE_WRITINGS")?;
                    for column in std::iter::once(column).chain(&column.again) {
                        self.check_aggregate_value(
                            column, expression, body, r#use, producer, ranked,
                        )?;
                    }
                }
                RowColumn::Value(column) => {
                    self.scalar(&column.value, expression, Some(producer), Some(r#use), None)?;
                }
                _ => need(false, "EMISSION_VALUE_COLUMN")?,
            }
        }
        if kind == "aggregate" {
            let keys = items(record.get("keys")?)?.len();
            let ok = match &body.aggregation {
                Some(stage) => {
                    matches!(&stage.aggregation, OrCompiled::Compiled(a) if Arc::ptr_eq(&a.r#ref, own))
                        && stage.keys.len() == keys.min(body.columns.len())
                        && (stage.keys.iter().zip(&body.columns)).all(|(k, c)| stage_key_is(k, c))
                        && stage.values.len() == body.columns.len().saturating_sub(keys)
                        && (stage.values.iter().zip(body.columns.iter().skip(keys))).all(
                            |(v, c)| matches!(c, RowColumn::AggregateValue(c) if Arc::ptr_eq(c, v)),
                        )
                        && str_is(record.get("mode")?, &stage.mode)
                        && stage.sets == compiled_grouping_sets(cx.records, &record.address)?
                        && stage.empty_input
                            == if stage.mode == "grouped" && !stage.sets.iter().any(Vec::is_empty) {
                                "no_groups"
                            } else {
                                "one_global_row"
                            }
                }
                None => false,
            };
            need(ok, "EMISSION_AGGREGATE_STAGE")?;
        } else {
            need(body.aggregation.is_none(), "EMISSION_UNEXPECTED_AGGREGATE")?;
        }
        if kind == "window" {
            super::verify_compiled_window_stage(body, record, cx, &self.observed_bodies)?;
        } else {
            need(body.window.is_none(), "EMISSION_UNEXPECTED_WINDOW")?;
        }
        let predicate = if kind == "row" {
            record.get("predicate")?
        } else {
            &Value::None
        };
        need(
            body.predicate.is_none() == predicate.is_none(),
            "EMISSION_PREDICATE",
        )?;
        if let Some(actual) = &body.predicate {
            let predicate = addr(predicate)?;
            need(
                predicate_original_is(actual, cx.r(predicate)?),
                "EMISSION_PREDICATE_ROOT",
            )?;
            self.scalar(&actual.value, predicate, Some(producer), Some(r#use), None)?;
        }
        self.observed_bodies
            .insert(record.address.clone(), body_unit);
        Ok(())
    }

    /// py 6039-6142: a nested group carried whole into this body (D73.05).
    #[allow(clippy::too_many_arguments)]
    fn check_group_column(
        &self,
        column: &Arc<pietto_emit::_project::project_sql_emission_results::ResultGroupColumn>,
        position: usize,
        address: &Address,
        record: &Record,
        r#use: &Address,
        producer: &Address,
        body: &Unit,
        r#final: bool,
    ) -> R<()> {
        let cx = self.cx;
        let expression = addr(cx.rec_at(address)?.get("source")?)?;
        let read = cx.rec_at(expression)?;
        let kind = record.address.kind.as_str();
        need(
            matches!(kind, "row" | "aggregate" | "window")
                && !cx.sources.contains_key(producer)
                && read.address.kind == "read"
                && read.get("use")?.address() == Some(r#use)
                && str_is(read.get("role")?, "value"),
            "EMISSION_GROUP_READ",
        )?;
        let read_port = cx.rec(read.get("port")?)?;
        let source_body = self.observed_bodies.get(producer);
        let source_index = read_port.get("ordinal")?;
        let binding = (cx.bindings_by_ref.get(r#use)).ok_or(SchemaError::Python("KeyError"))?;
        let index = match (source_body, source_index) {
            (Some(b), Value::Int(i))
                if *i >= 0
                    && (*i as usize) < unit_width(b)
                    && (*i as usize) < binding.bindings.len() =>
            {
                *i
            }
            _ => -1,
        };
        need(
            read_port.get("owner")?.address() == Some(producer) && index >= 0,
            "EMISSION_GROUP_READ",
        )?;
        let source_body = source_body.expect("checked");
        let source_group = group_at(source_body, index)?;
        let group = source_group.as_ref().and_then(collecting::original_group);
        let collect = collection_source(cx.records, &Value::Address(address.clone()))?;
        let ok = match (&source_group, &group, collect) {
            (Some(_), Some(group), Some(collect)) => {
                matches!(&group.collect, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.r(&collect.address)?))
            }
            _ => false,
        };
        need(ok, "EMISSION_GROUP_SOURCE")?;
        let (source_group, group) = (source_group.expect("checked"), group.expect("checked"));
        let pair = &binding.bindings[index as usize];
        let (source_column, source_carriers) = match &source_group {
            collecting::GroupColumn::Collect(c) => (&c.column, &c.carriers),
            collecting::GroupColumn::Result(c) => (&c.column, &c.carriers),
        };
        let current_scan = match body {
            Unit::Row(b) => b.scan.symbol().clone(),
            _ => return raise("AttributeError"),
        };
        let mut source = (**source_column).clone();
        source.position = position as i64;
        source.name = source_carriers
            .first()
            .ok_or(SchemaError::Python("IndexError"))?
            .1
            .clone();
        source.scope = Some(current_scan);
        let plan_port = cx.port(address)?;
        let label = if r#final {
            plan_port.identity.name.clone()
        } else {
            format!("c{position}")
        };
        let collect_children = match &group.collect {
            OrCompiled::Compiled(c) => c.children.clone(),
            OrCompiled::Project(_) => return raise("AttributeError"),
        };
        let mut labels = vec![label.clone()];
        if r#final {
            labels.extend(collecting::field_names(&group.lateral));
        } else {
            labels.extend((0..collect_children.len()).map(|i| format!("c{position}_{i}")));
        }
        let own = cx.r(address)?;
        let expected_expression = if kind == "row"
            && str_is(record.get("stage")?, "projection")
            && producer.kind != "aggregate"
        {
            Some(cx.r(expression)?)
        } else {
            None
        };
        let mut image = source.clone();
        image.name = label.clone();
        image.terminal = pr(own);
        image.scope = None;
        let subjects: Vec<PlanRef> = std::iter::once(pr(own))
            .chain(collect_children.iter().map(pr))
            .collect();
        let input_port = match &pair.input_port {
            OrCompiled::Compiled(p) => p,
            OrCompiled::Project(_) => return raise("AttributeError"),
        };
        let fact = cx.fact(address)?;
        need(
            matches!(&pair.canonical, OrCompiled::Compiled(c) if Arc::ptr_eq(&c.r#ref, cx.r(&read_port.address)?))
                && port_is(&column.projection_port, input_port)
                && port_is(&column.output, plan_port)
                && column
                    .group
                    .as_ref()
                    .is_some_and(|g| Arc::ptr_eq(g, &group))
                && column.stages.is_empty()
                && match (&column.expression, expected_expression) {
                    (None, None) => true,
                    (Some(a), Some(b)) => ref_is(a, b),
                    _ => false,
                }
                && symbol_is(&column.symbol, own, position as i64 + 1, &label)
                && column.label == label
                && _same_group_read(&column.read, &source)
                && _same_group_read(&column.column, &image)
                && source_carriers.len() == labels.len()
                && column.carriers.len() == labels.len()
                && (column
                    .carriers
                    .iter()
                    .zip(source_carriers)
                    .zip(&labels)
                    .zip(&subjects))
                .all(|((((a, b, r), (_, name, _)), l), s)| a == name && b == l && r == s)
                && fact.nested.is_some()
                && fact.realization.is_none(),
            "EMISSION_GROUP_COLUMN",
        )?;
        Ok(())
    }

    /// py 6155-6287: one aggregate value column.
    fn check_aggregate_value(
        &mut self,
        column: &Arc<grouping::AggregateValueColumn>,
        expression: &Address,
        body: &RowBody,
        r#use: &Address,
        producer: &Address,
        ranked: bool,
    ) -> R<()> {
        #[cfg(feature = "forge-hooks")]
        let _caller = pietto_project_core::_project::forge_hooks::frame(
            "project_compiled_verification.verify_unit_body",
        );
        let cx = self.cx;
        let family = cx.request.family.clone();
        let family = family.as_str();
        let value = cx.rec_at(expression)?;
        let function =
            super::text(value.get("function")?).ok_or(SchemaError::Python("TypeError"))?;
        let (function, carried) =
            pietto_project_base::_project::project_compiled_schema::aggregate_function(function);
        need(
            expression.kind == "aggregate_value"
                && column.column.mean.is_some() == carried
                && matches!(&column.aggregate, OrCompiled::Compiled(a) if Arc::ptr_eq(&a.r#ref, cx.r(expression)?))
                && column.function == function
                && column.spelling
                    == grouping::spelling(
                        family,
                        function,
                        column
                            .argument
                            .as_ref()
                            .and_then(grouping::node_realization),
                    )
                && column.distinct == grouping::DISTINCT_FUNCTIONS.contains(&function)
                && column.flags == compiled_flag_keys(cx.records, expression)?,
            "EMISSION_AGGREGATE_VALUE",
        )?;
        let arguments: Vec<Address> = (items(value.get("arguments")?)?.iter())
            .map(|a| addr(a).cloned())
            .collect::<R<_>>()?;
        let order_by = items(value.get("order_by")?)?;
        let expected_arguments = if column.argument.is_none() {
            0
        } else if ["string_agg", "quantile", "filtered_sum"].contains(&function) {
            2
        } else {
            1 + column.extra_arguments.len()
        };
        need(
            arguments.len() == expected_arguments && order_by.len() == column.order_by.len(),
            "EMISSION_AGGREGATE_ARGUMENT",
        )?;
        let ast = Ast::default();
        for (address, extra) in arguments.iter().skip(1).zip(&column.extra_arguments) {
            self.scalar(extra, address, Some(producer), Some(r#use), None)?;
            need(
                grouping::argument_problem(function, extra, family, false).is_none(),
                "EMISSION_AGGREGATE_ARGUMENT",
            )?;
        }
        if let (Some(first), Some(argument)) = (arguments.first(), &column.argument) {
            self.scalar(argument, first, Some(producer), Some(r#use), None)?;
            let ok = if function == "string_agg" {
                grouping::string_agg_argument_problem(&rows::realization_of(&ast, argument, family))
                    .is_none()
                    && column.delimiter.as_ref().is_some_and(|d| {
                        grouping::string_agg_argument_problem(&rows::realization_of(
                            &ast, d, family,
                        ))
                        .is_none()
                    })
            } else if grouping::FILTERED_FUNCTIONS.contains(&function) {
                let test = column.delimiter.as_ref().unwrap_or(argument);
                grouping::filtered_problem(&ast, function, argument, test, family).is_none()
            } else {
                grouping::argument_problem(function, argument, family, ranked).is_none()
            };
            need(ok, "EMISSION_AGGREGATE_ARGUMENT")?;
            if let Some(delimiter) = &column.delimiter {
                self.scalar(
                    delimiter,
                    get(&arguments, 1)?,
                    Some(producer),
                    Some(r#use),
                    None,
                )?;
            }
            let test = column.delimiter.as_ref();
            need(
                column.repeats.len()
                    == grouping::operand_repeats(family, function, Some(argument), test),
                "EMISSION_AGGREGATE_ARGUMENT",
            )?;
            for (argument, test) in &column.repeats {
                self.scalar(argument, first, Some(producer), Some(r#use), None)?;
                if let Some(test) = test {
                    let address = get(&arguments, 1)?;
                    self.scalar(test, address, Some(producer), Some(r#use), None)?;
                }
            }
            for (order, address) in column.order_by.iter().zip(order_by.iter()) {
                let described = cx.rec(address)?;
                need(
                    str_is(described.get("direction")?, &order.direction)
                        && str_is(described.get("nulls")?, order.nulls.value()),
                    "EMISSION_AGGREGATE_ORDER",
                )?;
                self.scalar(
                    &order.value,
                    addr(described.get("value")?)?,
                    Some(producer),
                    Some(r#use),
                    None,
                )?;
            }
        }
        let argument_realization = column
            .argument
            .as_ref()
            .map(|a| rows::realization_of(&ast, a, family));
        let fraction = (column.delimiter.as_ref().filter(|_| function == "quantile"))
            .map(|fraction| rows::realization_of(&ast, fraction, family));
        need(
            column.argument_cast
                == grouping::argument_cast(family, function, argument_realization.as_deref())
                && column.result_cast
                    == grouping::result_cast(
                        family,
                        function,
                        argument_realization.as_deref(),
                        fraction.as_deref(),
                    ),
            "EMISSION_AGGREGATE_CAST",
        )?;
        let expected_inputs: Vec<PlanRef> = if !arguments.is_empty() {
            let mut inputs = Vec::new();
            for current in [column.argument.as_ref(), column.delimiter.as_ref()]
                .into_iter()
                .flatten()
                .chain(column.extra_arguments.iter())
            {
                inputs.extend(grouping::_input_terminals(current));
            }
            for order in &column.order_by {
                inputs.extend(grouping::_input_terminals(&order.value));
            }
            inputs
        } else {
            (items(cx.rec_at(r#use)?.get("ports")?)?.iter())
                .map(|p| cx.rv(p).map(pr))
                .collect::<R<_>>()?
        };
        let aggregation = body.aggregation.as_ref().map(|s| &s.aggregation);
        let ok = match &column.column.aggregate {
            Some(origin) => {
                origin.kind == "aggregate_result"
                    && aggregation.is_some_and(|a| aggregation_is(&origin.aggregation, a))
                    && matches!(&column.export, OrCompiled::Compiled(p) if ref_is(&origin.result, &p.r#ref))
                    && origin.inputs == expected_inputs
                    && matches!((&origin.aggregate, &column.aggregate), (Some(OrCompiled::Compiled(a)), OrCompiled::Compiled(b)) if Arc::ptr_eq(a, b))
                    && origin.function.as_deref() == Some(function)
            }
            None => false,
        };
        need(ok, "EMISSION_AGGREGATE_ORIGIN")?;
        Ok(())
    }
}

fn parameter_is(
    actual: Option<&parameters::Parameter>,
    expected: &Arc<pietto_plan::_project::project_sql_plan_expressions::CompiledQueryParameter>,
) -> bool {
    matches!(actual, Some(parameters::Parameter::Compiled(p)) if Arc::ptr_eq(p, expected))
}

/// `expected_original.expression.value is None` of a NULL literal's plan value.
fn null_literal_value(value: &CompiledPlanValue) -> R<bool> {
    match value {
        CompiledPlanValue::CompiledLiteral(literal) => Ok(matches!(
            literal.expression.value,
            pietto_project_core::ports::PyValue::None
        )),
        _ => raise("AttributeError"),
    }
}

/// `body.predicate.original.ref is reference`.
fn predicate_original_is(predicate: &ast::RowPredicate, reference: &Ref) -> bool {
    subject_is(&predicate.original, reference)
}

fn aggregation_is(
    actual: &grouping::AggregationObject,
    expected: &grouping::AggregationObject,
) -> bool {
    match (actual, expected) {
        (OrCompiled::Compiled(a), OrCompiled::Compiled(b)) => Arc::ptr_eq(a, b),
        (OrCompiled::Project(a), OrCompiled::Project(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `stage.keys[i] is body.columns[i]`.
fn stage_key_is(key: &grouping::StageKey, column: &RowColumn) -> bool {
    match (key, column) {
        (grouping::StageKey::Key(k), RowColumn::AggregateKey(c)) => Arc::ptr_eq(k, c),
        (grouping::StageKey::Group(k), RowColumn::ResultGroup(c)) => Arc::ptr_eq(k, c),
        _ => false,
    }
}

fn result_export(column: &RC) -> &PortObject {
    match column {
        RC::ResultColumn(c) => &c.export,
        RC::ResultGroupColumn(c) => &c.export,
    }
}

fn result_label(column: &RC) -> &str {
    match column {
        RC::ResultColumn(c) => &c.label,
        RC::ResultGroupColumn(c) => &c.label,
    }
}

fn result_read(column: &RC) -> &Arc<StageColumn> {
    match column {
        RC::ResultColumn(c) => &c.read,
        RC::ResultGroupColumn(c) => &c.read,
    }
}

/// `len(body.columns)` of any unit.
fn unit_width(unit: &Unit) -> usize {
    match unit {
        Unit::Row(u) => u.columns.len(),
        Unit::Result(u) => u.columns.len(),
        Unit::Join(u) => u.columns.len(),
        Unit::Set(u) => u.columns.len(),
        Unit::Values(u) => u.columns.len(),
    }
}

/// `body.columns[index]` as a nested group (None for any other column).
pub(super) fn group_at(unit: &Unit, index: i64) -> R<Option<collecting::GroupColumn>> {
    Ok(match unit {
        Unit::Row(u) => match get(&u.columns, index)? {
            RowColumn::Collect(c) => Some(collecting::GroupColumn::Collect(c.clone())),
            RowColumn::ResultGroup(c) => Some(collecting::GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Result(u) => match get(&u.columns, index)? {
            RC::ResultGroupColumn(c) => Some(collecting::GroupColumn::Result(c.clone())),
            RC::ResultColumn(_) => None,
        },
        Unit::Join(u) => match get(&u.columns, index)? {
            JoinOutput::Group(c) => Some(collecting::GroupColumn::Result(c.clone())),
            _ => None,
        },
        Unit::Set(u) => {
            get(&u.columns, index)?;
            None
        }
        Unit::Values(u) => {
            get(&u.columns, index)?;
            None
        }
    })
}

/// `body.columns[index].column` of a producer body (py 5443).
pub(super) fn stage_column_at(unit: &Unit, index: i64) -> R<Arc<StageColumn>> {
    Ok(match unit {
        Unit::Row(u) => row_column(get(&u.columns, index)?).clone(),
        Unit::Result(u) => match get(&u.columns, index)? {
            RC::ResultColumn(c) => c.column.clone(),
            RC::ResultGroupColumn(c) => c.column.clone(),
        },
        Unit::Join(u) => match get(&u.columns, index)? {
            JoinOutput::Column(c) => c.column.clone(),
            JoinOutput::Group(c) => c.column.clone(),
            JoinOutput::Withheld(_) => return raise("AttributeError"),
        },
        Unit::Set(u) => get(&u.columns, index)?.column.clone(),
        Unit::Values(u) => get(&u.columns, index)?.column.clone(),
    })
}
