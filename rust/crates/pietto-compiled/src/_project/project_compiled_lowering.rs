//! Mirror of `pietto._project.project_compiled_lowering` (`src/pietto/_project/project_compiled_lowering.py`, 1471 lines; Pietto 191f0eed).
//!
//! Resolved-input assembly into the original typed dialect carriers/renderers. `_emit_compiled`'s
//! closures are the methods of [`Lowering`], its locals the struct's fields.
// The emission nodes hold plan objects with interior mutability, as pietto-emit's own `Arc`s do.
#![allow(clippy::arc_with_non_send_sync)]

/// py: lines 49 and 55; moved down to `pietto-emit`, whose AST holds them.
pub use pietto_emit::moved::_project::project_compiled_lowering::{CompiledBlock, CompiledSubject};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_emit::_project::project_needed_rows::is_key_name;
use pietto_emit::_project::project_scalar_meaning::{
    CompiledMeaningError, ScalarMeaningBundle, acquire_compiled_scalar_meaning,
};
use pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_aggregation::{
    self as grouping, CompiledAggregateArgument, CompiledArgument,
};
use pietto_emit::_project::project_sql_emission_ast::{
    CompiledSQLQuery, OrCompiled, OriginalRequirement, Producer, RowBody, RowCarryColumn,
    RowColumn, RowJoinUse, RowNamedUse, RowPredicate, RowScan, RowStageUse, RowValueColumn,
    SQLSymbol, Scan, Unit, compiled_original_rule, row_generated_requirements, terminal_plan_ref,
};
use pietto_emit::_project::project_sql_emission_contract::{
    BoundField, BoundSource, CompiledPreparedEmission, Premise, PremiseScope, row_security_role,
};
use pietto_emit::_project::project_sql_emission_joins::{self as joining, JoinOutput};
use pietto_emit::_project::project_sql_emission_nested::{self as collecting, GroupColumn};
use pietto_emit::_project::project_sql_emission_rendering::{Access, render_row_sql};
use pietto_emit::_project::project_sql_emission_results::{
    PortObject, ResultGroupColumn, RowResultBody, build_compiled_result_body,
};
use pietto_emit::_project::project_sql_emission_rows::{
    self as rows, PlanRef, RowOriginal, RowValue, SQLBlockRead, SQLBlockTarget,
    SQLCapturedReference, SQLListOperation, SQLOperation, SQLParameterRead, SQLStageReference,
    StageColumn,
};
use pietto_emit::_project::project_sql_emission_scopes::{
    PortOrCompiled, ScopeDefinition, ScopeUse, Terminal, TerminalBinding,
};
use pietto_emit::_project::project_sql_emission_unnest::{self as unnesting, WithheldPort};
use pietto_emit::_project::project_sql_emission_windows as windowing;
use pietto_emit::py::{
    BoolOrStr, ResultColumnOrResultGroupColumn, SQLRowQueryOrCompiledSQLQuery,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery, StageColumnOrNestedRead,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    self as parameters, Fixed, LiteralOrigin, NativeUse, OriginPort, Original, SQLAnchor,
    SQLLiteral, SQLNull, SQLParameter, SQLUnary, Site, Slot,
};
use pietto_plan::_project::project_sql_plan::{
    CompiledSQLDefinition, CompiledSQLPlan, CompiledSQLPort, CompiledSQLSingleMatch,
    CompiledSQLSource, CompiledSQLUnnest, build_compiled_sql_plan,
};
use pietto_plan::_project::project_sql_plan_expressions::{CompiledPlanValue, ProjectSQLStageKind};
use pietto_plan::_project::project_sql_plan_requirements::build_compiled_requirement_report;
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_plan::py::{
    SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter, SQLNullOrSQLAnchorOrSQLUnary,
};
use pietto_project_base::_project::project_compiled_schema::{
    Address, BLOCK_READ_OPERATORS, COLLECT_OPERATOR, CapturedReads, CompiledError, MAX_RECORDS,
    Record, Records, SchemaError, Value, at, captured_reads, collection_source,
    compiled_grouping_sets, selected_relations,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::{
    CompiledScalarFact, derive_compiled_semantics,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_project_core::ports::{PyValue, Realization};
use pietto_qbir::_project::project_query_block_ir::build_compiled_query_block_ir;
use pietto_semantic::semantic::model::{DecimalPrecisionScale, EffectiveNullability};
use pyvalue::json::Value as Json;

use crate::_project::project_compiled_verification::{canonical, json_of, member};
use crate::ports::ExecArtifactPort;

type R<T> = Result<T, SchemaError>;

fn fail<T>(category: &str) -> R<T> {
    Err(CompiledError::new(category).into())
}

fn py<T>(class: &'static str) -> R<T> {
    Err(SchemaError::Python(class))
}

/// `records[value]`'s address: a `KeyError` unless `value` is an address.
fn addr(value: &Value) -> R<&Address> {
    value.address().ok_or(SchemaError::Python("KeyError"))
}

fn int(value: &Value) -> R<i64> {
    match value {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        _ => py("TypeError"),
    }
}

fn text(value: &Value) -> R<&str> {
    match value {
        Value::Str(s) => Ok(s),
        _ => py("TypeError"),
    }
}

fn items(value: &Value) -> R<&[Value]> {
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// Python truthiness of a record value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Str(s) => !s.is_empty(),
        Value::Path(p) => !p.is_empty(),
        Value::Tuple(t) => !t.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// `value[:1] == ("collection",)`.
fn collection_logical(value: &Value) -> R<bool> {
    match value {
        Value::Tuple(items) => {
            Ok(matches!(items.first(), Some(Value::Str(s)) if s == "collection"))
        }
        Value::Str(_) => Ok(false),
        _ => py("TypeError"),
    }
}

/// `type(column) is not StageColumn` of a `columns_by_ref` entry (None for a withheld port).
fn stage(column: Option<&Arc<StageColumn>>) -> R<&Arc<StageColumn>> {
    match column {
        Some(column) => Ok(column),
        None => fail("COMPILED_UNNEST_WITHHELD"),
    }
}

/// A `columns_by_ref` entry Python reads an attribute of (None raises AttributeError).
fn stage_or_attr(column: Option<&Arc<StageColumn>>) -> R<&Arc<StageColumn>> {
    column.ok_or(SchemaError::Python("AttributeError"))
}

/// `fact.realization`. shortcut: Python passes a None realization on into the node and fails
/// later; every verified scalar fact has one, so None is an AttributeError here.
fn realization(fact: &CompiledScalarFact) -> R<Arc<Realization>> {
    fact.realization
        .clone()
        .ok_or(SchemaError::Python("AttributeError"))
}

fn port_object(port: &PortOrCompiled) -> PortObject {
    match port {
        OrCompiled::Compiled(port) => PortObject::Compiled(port.clone()),
        OrCompiled::Project(port) => PortObject::Port(port.clone()),
    }
}

/// `replace(column, scope=symbol)`.
fn scoped(column: &StageColumn, symbol: Option<Arc<SQLSymbol>>) -> Arc<StageColumn> {
    let mut column = column.clone();
    column.scope = symbol;
    Arc::new(column)
}

/// A new `StageColumn(position, name, terminal, realization)` with an optional realization.
fn fresh(
    position: i64,
    name: &str,
    terminal: PlanRef,
    real: Option<Arc<Realization>>,
) -> StageColumn {
    StageColumn {
        position,
        name: name.to_owned(),
        terminal,
        realization: real,
        field: None,
        source_port: None,
        literal: None,
        scope: None,
        aggregate: None,
        window: None,
        mean: None,
    }
}

/// `AuthoredJoinKind(record.get("kind"))` (ValueError for any other value).
fn join_kind(record: &Record) -> R<AuthoredJoinKind> {
    match record.get("kind")? {
        Value::Str(kind) => {
            AuthoredJoinKind::from_value(kind).ok_or(SchemaError::Python("ValueError"))
        }
        _ => py("ValueError"),
    }
}

fn subject(reference: &Arc<CompiledIRReference>) -> Arc<CompiledSubject> {
    Arc::new(CompiledSubject {
        r#ref: reference.clone(),
    })
}

/// One producer column as `input_columns` and the nested reads dispatch on it.
enum Slot2 {
    Withheld(Arc<WithheldPort>),
    Group(GroupColumn),
    Plain,
}

fn unit_slots(unit: &Unit) -> Vec<Slot2> {
    match unit {
        Unit::Row(u) => (u.columns.iter())
            .map(|c| match c {
                RowColumn::Collect(c) => Slot2::Group(GroupColumn::Collect(c.clone())),
                RowColumn::ResultGroup(c) => Slot2::Group(GroupColumn::Result(c.clone())),
                _ => Slot2::Plain,
            })
            .collect(),
        Unit::Result(u) => (u.columns.iter())
            .map(|c| match c {
                ResultColumnOrResultGroupColumn::ResultGroupColumn(c) => {
                    Slot2::Group(GroupColumn::Result(c.clone()))
                }
                ResultColumnOrResultGroupColumn::ResultColumn(_) => Slot2::Plain,
            })
            .collect(),
        Unit::Join(u) => (u.columns.iter())
            .map(|c| match c {
                JoinOutput::Withheld(w) => Slot2::Withheld(w.clone()),
                JoinOutput::Group(g) => Slot2::Group(GroupColumn::Result(g.clone())),
                JoinOutput::Column(_) => Slot2::Plain,
            })
            .collect(),
        Unit::Set(u) => u.columns.iter().map(|_| Slot2::Plain).collect(),
        Unit::Values(u) => u.columns.iter().map(|_| Slot2::Plain).collect(),
    }
}

/// `body.columns[position]` as the group `nested_read` takes (None for a column that is none).
pub(crate) fn group_at(unit: &Unit, position: usize) -> R<Option<GroupColumn>> {
    match unit_slots(unit).into_iter().nth(position) {
        Some(Slot2::Group(group)) => Ok(Some(group)),
        Some(_) => Ok(None),
        None => py("IndexError"),
    }
}

/// `c.export.ref` of a stage body's column.
fn export_ref(column: &RowColumn) -> PlanRef {
    fn stage_port(port: &grouping::StagePortObject) -> PlanRef {
        match port {
            OrCompiled::Project(p) => p.r#ref.clone().into(),
            OrCompiled::Compiled(p) => p.r#ref.clone().into(),
        }
    }
    match column {
        RowColumn::Carry(c) => c.export.plan_ref(),
        RowColumn::Value(c) => c.export.plan_ref(),
        RowColumn::AggregateKey(c) => stage_port(&c.export),
        RowColumn::AggregateProjection(c) => c.export.r#ref.clone().into(),
        RowColumn::AggregateValue(c) => stage_port(&c.export),
        RowColumn::Window(c) => stage_port(&c.export),
        RowColumn::WindowProjection(c) => c.export.r#ref.clone().into(),
        RowColumn::Collect(c) => c.export.plan_ref(),
        RowColumn::ResultGroup(c) => c.export.plan_ref(),
    }
}

/// `c.label` of a stage body's column.
fn label(column: &RowColumn) -> &str {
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

/// `replace(c.column, name=names[i] if names else c.label)`.
fn named(
    column: &StageColumn,
    names: &[Value],
    i: usize,
    fallback: &str,
) -> R<Option<Arc<StageColumn>>> {
    let mut column = column.clone();
    column.name = if names.is_empty() {
        fallback.to_owned()
    } else {
        text(names.get(i).ok_or(SchemaError::Python("IndexError"))?)?.to_owned()
    };
    Ok(Some(Arc::new(column)))
}

/// `record.get("layout")[1]` when it is a tuple of names (`()` or None names nothing).
fn layout_names(record: &Record) -> R<&[Value]> {
    let layout = items(record.get("layout")?)?;
    Ok(match layout.get(1) {
        Some(Value::Tuple(names)) => names,
        Some(_) => &[],
        None => return py("IndexError"),
    })
}

fn stage_kind(value: &str) -> R<ProjectSQLStageKind> {
    (ProjectSQLStageKind::ALL.iter())
        .copied()
        .find(|k| k.value() == value)
        .ok_or(SchemaError::Python("ValueError"))
}

/// `Address(use.original.ref.kind, use.original.ref.position)` of a native use.
fn original_address(original: &Original) -> Option<Address> {
    use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
    match original.r#ref() {
        OriginalRef::Compiled(r) => Some(Address::new(&r.kind, r.position)),
        OriginalRef::Project(_) => None,
    }
}

/// A JOIN's input context: `(producer address, input alias, the producer's reads)`.
type Context = (Address, Arc<SQLSymbol>, Vec<StageColumnOrNestedRead>);
type Contexts = IndexMap<Address, Context>;
/// A window record's columns by output port, and its stage.
type Windows = (
    IndexMap<Address, Arc<windowing::WindowColumn>>,
    Arc<windowing::WindowStage>,
);
/// A capturing let's outer row: `(outer use, outer producer, outer alias, block use)`.
type Capture = (Address, Address, Arc<SQLSymbol>, Address);

/// A guarded root's `CompiledPendingGuardScope` parts, `(obligations, enforcement)`: pietto-exec
/// owns the scope and `CompiledGuardedArtifact` and wraps the artifact with them (crate-dag 4.2).
pub type GuardScope = (
    Vec<Arc<CompiledSQLSingleMatch>>,
    Vec<Arc<CompiledSQLSingleMatch>>,
);

/// What `emit_compiled` returns: Python's `CompiledEmissionArtifact`, or its
/// `CompiledGuardedArtifact` as the same fields and the scope's parts.
pub type Emitted = (Arc<CompiledEmissionArtifactBase>, Option<GuardScope>);

/// py: `_project/project_compiled_lowering.py:60`. `named` (header values) `None` emits the
/// unbound template. `exec` checks a guarded root's scope.
pub fn emit_compiled(
    root: &Arc<CompiledProjectInput>,
    values: &[PyValue],
    named: Option<&[PyValue]>,
    exec: &impl ExecArtifactPort,
) -> R<Emitted> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_compiled_lowering.emit_compiled",
    );
    // py: `@entry`: join the caller's verification scope, or open one for this call.
    pietto_project_base::_project::project_verification_scope::entry(|| {
        _emit_compiled(root, values, named, exec)
    })
}

/// py: `_project/project_compiled_lowering.py:77`
pub fn _emit_compiled(
    root: &Arc<CompiledProjectInput>,
    values: &[PyValue],
    named: Option<&[PyValue]>,
    exec: &impl ExecArtifactPort,
) -> R<Emitted> {
    let port = pietto_emit::ports::CompletionPortImpl;
    let completed = derive_compiled_semantics(&port, root, values, named)?;
    let ir = build_compiled_query_block_ir(&completed)?;
    let plan = build_compiled_sql_plan(&port, &ir)?;
    let verification = verify_compiled_sql_plan(&port, &plan)?;
    let report = build_compiled_requirement_report(&port, &verification)?;
    let records = &root.description.by_address();
    let entry = at(records, &Value::Address(root.description.query.clone()))?;
    let active = selected_relations(records, entry)?;
    let captured = captured_reads(records)?;
    let target =
        (records.get(&Address::new("target", 0))).ok_or(SchemaError::Python("KeyError"))?;
    let contract = text(target.get("contract")?)?.as_bytes().to_vec();
    let document = json_of(text(target.get("contract")?)?)?;
    let meaning = if (records.values())
        .any(|r| r.address.kind == "field" && r.get("meaning").is_ok_and(|m| !m.is_none()))
    {
        Some(
            acquire_compiled_scalar_meaning(&verification).map_err(|error| match error {
                CompiledMeaningError::Meaning(_) => SchemaError::Python("ScalarMeaningError"),
                CompiledMeaningError::Compiled(error) => error,
            })?,
        )
    } else {
        None
    };
    let family = text(target.get("family")?)?.to_owned();
    let release = text(target.get("release")?)?.to_owned();
    let mut lowering = Lowering {
        records,
        plan: &plan,
        refs: &plan.references,
        facts: (completed.facts.iter())
            .map(|f| ((*f.address).clone(), f.clone()))
            .collect(),
        declarations: (completed.declarations.iter())
            .map(|d| ((*d.address).clone(), d.clone()))
            .collect(),
        definitions: (plan.definitions.iter())
            .map(|d| (Arc::as_ptr(&d.r#ref) as usize, d.clone()))
            .collect(),
        family: family.clone(),
        request: None,
        use_bindings: IndexMap::new(),
        source_by_ref: IndexMap::new(),
        columns_by_ref: HashMap::new(),
        native_by_literal: IndexMap::new(),
        seen_uses: HashMap::new(),
        any_inputs: HashMap::new(),
        list_inputs: IndexMap::new(),
        block_uses: IndexMap::new(),
        collected: HashSet::new(),
        captured,
        bodies: IndexMap::new(),
        inline_bodies: IndexMap::new(),
        inline_units: HashSet::new(),
        again: false,
        scopes: Vec::new(),
        captures: Vec::new(),
        subject_records: IndexSet::new(),
        result_subjects: HashMap::new(),
    };
    let premises = lowering.premises()?;
    let sources = lowering.sources(&active, &document, meaning.as_ref(), &premises)?;
    let access = lowering.access()?;
    lowering.bind_uses(&active)?;
    lowering
        .subject_records
        .extend(plan.references.values().cloned());
    let inputs: Vec<_> = (lowering.use_bindings.values())
        .flat_map(|u| u.bindings.iter())
        .filter_map(|pair| match &pair.input_port {
            OrCompiled::Compiled(port) => Some(port.r#ref.clone()),
            OrCompiled::Project(_) => None,
        })
        .collect();
    lowering.subject_records.extend(inputs);
    // shortcut: `plan.scope` is the plan crate's `py::Object` stand-in, which carries no
    // identity; Python's `subjects` also holds it, which no reader of a compiled request uses.
    let normalized = canonical(&document)?;
    let bindings: Vec<Arc<ScopeUse>> = lowering.use_bindings.values().cloned().collect();
    let request = |subjects: &IndexSet<Arc<CompiledIRReference>>| {
        Arc::new(CompiledPreparedEmission {
            verification: verification.clone(),
            accepted_bytes: contract.clone(),
            normalized_bytes: normalized.clone(),
            family: family.clone(),
            release: release.clone(),
            sources: sources.clone(),
            premises: premises.clone(),
            bindings: bindings.clone(),
            origin_subjects: subjects.clone(),
            access: access.clone(),
            scalar_meaning: meaning.clone(),
            report: Some(report.clone()),
        })
    };
    // Python's request holds a live view of `subject_records`, which a result body extends
    // while it is built; no builder reads it, so the final request is built after the units.
    lowering.request = Some(request(&lowering.subject_records));
    lowering.index_uses()?;
    let units: Vec<&Record> = (records.values().map(Arc::as_ref))
        .filter(|r| {
            matches!(
                r.address.kind.as_str(),
                "row"
                    | "aggregate"
                    | "window"
                    | "result"
                    | "set"
                    | "join"
                    | "values"
                    | "table_function"
            ) && active.contains(&Value::Address(r.address.clone()))
                && r.get("layout").is_ok_and(|l| {
                    l.tuple()
                        .and_then(|t| t.last())
                        .is_some_and(|v| !v.is_none())
                })
        })
        .collect();
    lowering.inline_units = (records.values())
        .filter(|r| {
            matches!(r.address.kind.as_str(), "row" | "result")
                && r.get("layout")
                    .is_ok_and(|l| l.tuple().and_then(|t| t.last()).is_some_and(Value::is_none))
        })
        .map(|r| r.address.clone())
        .collect();
    for (index, record) in units.into_iter().enumerate() {
        let layout = items(record.get("layout")?)?;
        if layout.last() != Some(&Value::Int(index as i64)) {
            return fail("COMPILED_UNIT_ORDER");
        }
        lowering.build(index as i64, record, false)?;
    }
    if (lowering.native_by_literal.iter())
        .any(|(a, uses)| lowering.seen_uses.get(a).copied().unwrap_or(0) != uses.len())
    {
        return fail("COMPILED_PARAMETER_INVENTORY");
    }
    let request = request(&lowering.subject_records);
    let query = Arc::new(CompiledSQLQuery {
        request: request.clone(),
        units: lowering.bodies.values().cloned().collect(),
        nodes: records.len() as i64,
        written: Default::default(),
    });
    let rendered = render_row_sql(
        &Ast::default(),
        &SQLRowQueryOrCompiledSQLQuery::CompiledSQLQuery(query.clone()),
    )
    .map_err(|raised| SchemaError::Python(raised.class))?;
    let policy =
        (records.get(&Address::new("policy", 0))).ok_or(SchemaError::Python("KeyError"))?;
    let guarded = truthy(policy.get("guarded")?);
    if !guarded && (plan.single_matches.iter()).any(|o| o.downstream_enforcement_required) {
        return fail("COMPILED_PENDING_GUARD");
    }
    let scope: Option<GuardScope> = guarded.then(|| {
        let enforcement = (plan.single_matches.iter())
            .filter(|o| o.downstream_enforcement_required)
            .cloned()
            .collect();
        (plan.single_matches.clone(), enforcement)
    });
    let generated_scopes = query.units.len() > 1;
    let original_requirements = (report.entries.iter())
        .map(|entry| {
            Ok(Arc::new(OriginalRequirement {
                entry: OrCompiled::Compiled(entry.clone()),
                rule: compiled_original_rule(&plan, entry, generated_scopes)?.to_owned(),
            }))
        })
        .collect::<R<_>>()?;
    let generated_requirements = row_generated_requirements(
        &Ast::default(),
        &*request,
        &SQLSelectOrSQLRowQueryOrSQLJoinQuery::CompiledSQLQuery(query.clone()),
    );
    let artifact = Arc::new(CompiledEmissionArtifactBase {
        request,
        ast: query,
        rendered,
        original_requirements,
        generated_requirements: generated_requirements.into_iter().map(Arc::new).collect(),
        fixed_values: plan.fixed_envelope.values.clone(),
        parameter_uses: plan.parameter_uses.clone(),
        proven: Default::default(),
    });
    crate::_project::project_compiled_verification::verify_compiled_emission(
        &artifact,
        &artifact.request,
        (scope.as_ref())
            .map(|(obligations, enforcement)| (&obligations[..], &enforcement[..], exec)),
    )?;
    Ok((artifact, scope))
}

/// `_emit_compiled`'s locals; its closures are the methods.
struct Lowering<'a> {
    records: &'a Records,
    plan: &'a Arc<CompiledSQLPlan>,
    refs: &'a IndexMap<Arc<Address>, Arc<CompiledIRReference>>,
    facts: HashMap<Address, Arc<CompiledScalarFact>>,
    declarations: HashMap<Address, Arc<CompiledDeclarationOccurrence>>,
    /// `{d.ref: d for d in plan.definitions}`, by reference identity.
    definitions: HashMap<usize, Arc<CompiledSQLDefinition>>,
    family: String,
    request: Option<Arc<CompiledPreparedEmission>>,
    use_bindings: IndexMap<Address, Arc<ScopeUse>>,
    source_by_ref: IndexMap<Address, Arc<BoundSource>>,
    /// None for a withheld port of a JOIN.
    columns_by_ref: HashMap<Address, Vec<Option<Arc<StageColumn>>>>,
    native_by_literal: IndexMap<Address, Vec<Arc<NativeUse>>>,
    seen_uses: HashMap<Address, usize>,
    any_inputs: HashMap<Address, (Address, Arc<SQLSymbol>)>,
    /// `list_inputs`: the one list operation being built, by its read record.
    list_inputs: IndexMap<Address, Arc<SQLListOperation>>,
    block_uses: IndexMap<Address, &'a Record>,
    collected: HashSet<Address>,
    captured: CapturedReads,
    bodies: IndexMap<Address, Unit>,
    inline_bodies: IndexMap<Address, Unit>,
    inline_units: HashSet<Address>,
    /// Whether the operand being built is a further writing of one that is built.
    again: bool,
    scopes: Vec<(Address, Address, Arc<SQLSymbol>)>,
    captures: Vec<Capture>,
    subject_records: IndexSet<Arc<CompiledIRReference>>,
    /// The references that each result unit adds, which every writing of its let shares.
    result_subjects: HashMap<Address, Vec<Arc<CompiledIRReference>>>,
}

impl<'a> Lowering<'a> {
    fn rec(&self, value: &Value) -> R<&'a Record> {
        at(self.records, value)
    }

    fn rec_at(&self, address: &Address) -> R<&'a Record> {
        (self.records.get(address).map(Arc::as_ref)).ok_or(SchemaError::Python("KeyError"))
    }

    fn r(&self, address: &Address) -> R<Arc<CompiledIRReference>> {
        (self.refs.get(address).cloned()).ok_or(SchemaError::Python("KeyError"))
    }

    fn fact(&self, address: &Address) -> R<Arc<CompiledScalarFact>> {
        (self.facts.get(address).cloned()).ok_or(SchemaError::Python("KeyError"))
    }

    fn definition(&self, address: &Address) -> R<Arc<CompiledSQLDefinition>> {
        let reference = self.r(address)?;
        (self
            .definitions
            .get(&(Arc::as_ptr(&reference) as usize))
            .cloned())
        .ok_or(SchemaError::Python("KeyError"))
    }

    fn port(&self, address: &Address) -> R<Arc<CompiledSQLPort>> {
        (self.plan.ports.get(address).cloned()).ok_or(SchemaError::Python("KeyError"))
    }

    fn request(&self) -> &Arc<CompiledPreparedEmission> {
        self.request.as_ref().expect("built before the units")
    }

    /// `next(s for s in plan.sources if s.ref is refs[address])`.
    fn plan_source(&self, address: &Address) -> R<Option<Arc<CompiledSQLSource>>> {
        let reference = self.r(address)?;
        Ok((self.plan.sources.iter())
            .find(|s| Arc::ptr_eq(&s.r#ref, &reference))
            .cloned())
    }

    /// `ScopeDefinition(definitions[refs[address]], tuple(plan.ports[p] for p in outputs))`.
    fn scope_definition(&self, record: &Record) -> R<Arc<ScopeDefinition>> {
        let original = self.definition(&record.address)?;
        let terminals = (items(record.get("outputs")?)?.iter())
            .map(|p| Ok(Terminal::Compiled(self.port(addr(p)?)?)))
            .collect::<R<Vec<_>>>()?;
        Ok(Arc::new(ScopeDefinition {
            original: OrCompiled::Compiled(original),
            terminals,
        }))
    }

    /// `bodies[a] if a in bodies else inline_bodies[a]`.
    fn body_of(&self, address: &Address) -> R<Unit> {
        (self.bodies.get(address))
            .or_else(|| self.inline_bodies.get(address))
            .cloned()
            .ok_or(SchemaError::Python("KeyError"))
    }

    /// `inline_bodies[a] if a in inline_units else bodies[a]`.
    fn body_of_input(&self, address: &Address) -> R<Unit> {
        if self.inline_units.contains(address) {
            self.inline_bodies.get(address)
        } else {
            self.bodies.get(address)
        }
        .cloned()
        .ok_or(SchemaError::Python("KeyError"))
    }

    fn column_at(&self, producer: &Address, ordinal: i64) -> R<Option<Arc<StageColumn>>> {
        let columns = (self.columns_by_ref.get(producer)).ok_or(SchemaError::Python("KeyError"))?;
        (usize::try_from(ordinal).ok())
            .and_then(|i| columns.get(i))
            .cloned()
            .ok_or(SchemaError::Python("IndexError"))
    }

    fn binding_at(&self, r#use: &Address, ordinal: i64) -> R<Arc<TerminalBinding>> {
        let bindings = &(self.use_bindings.get(r#use))
            .ok_or(SchemaError::Python("KeyError"))?
            .bindings;
        (usize::try_from(ordinal).ok())
            .and_then(|i| bindings.get(i))
            .cloned()
            .ok_or(SchemaError::Python("IndexError"))
    }

    fn use_binding(&self, r#use: &Address) -> R<Arc<ScopeUse>> {
        (self.use_bindings.get(r#use).cloned()).ok_or(SchemaError::Python("KeyError"))
    }

    /// py lines 109-167: the bound sources and their scan columns.
    fn sources(
        &mut self,
        active: &HashSet<Value>,
        document: &Json,
        meaning: Option<&Arc<ScalarMeaningBundle>>,
        premises: &[Arc<Premise>],
    ) -> R<Vec<Arc<BoundSource>>> {
        let source_records: Vec<&'a Record> = (self.records.values().map(Arc::as_ref))
            .filter(|r| {
                r.address.kind == "source" && active.contains(&Value::Address(r.address.clone()))
            })
            .collect();
        let Json::Array(described) = member(document, "sources")? else {
            return py("TypeError");
        };
        if described.len() != source_records.len() {
            return fail("COMPILED_SOURCE_CONTRACT");
        }
        let mut sources = Vec::new();
        for (source_record, described) in source_records.iter().zip(described) {
            let owner = Value::Address(source_record.address.clone());
            let ports = self.records.with("port", "owner", &owner)?;
            let field_refs = items(source_record.get("fields")?)?;
            if field_refs.len() != ports.len() {
                return py("ValueError");
            }
            let mut fields = Vec::new();
            for (field_ref, port) in field_refs.iter().zip(&ports) {
                let record = self.rec(field_ref)?;
                let logical = self.port(&port.address)?.field.clone();
                let decimal = match record.get("decimal")? {
                    Value::None => None,
                    value => match items(value)? {
                        [precision, scale] => Some(Arc::new(DecimalPrecisionScale {
                            precision: int(precision)?,
                            scale: int(scale)?,
                        })),
                        _ => return py("TypeError"),
                    },
                };
                fields.push(Arc::new(BoundField {
                    ordinal: int(record.get("ordinal")?)?,
                    name: text(record.get("label")?)?.to_owned(),
                    column: text(record.get("column")?)?.to_owned(),
                    representation: text(record.get("physical")?)?.as_bytes().to_vec(),
                    field: OrCompiled::Compiled(logical),
                    resolution: None,
                    decimal_expression: None,
                    decimal,
                    enumeration: None,
                    scalar_meaning: meaning.cloned(),
                }));
            }
            let declaration = addr(source_record.get("declaration")?)?;
            let owner =
                (self.declarations.get(declaration)).ok_or(SchemaError::Python("KeyError"))?;
            let source = Arc::new(BoundSource {
                owner: OrCompiled::Compiled(owner.clone()),
                selector: canonical(member(described, "selector")?)?,
                namespace: text(source_record.get("namespace")?)?.to_owned(),
                name: text(source_record.get("name")?)?.to_owned(),
                fields: fields.clone(),
                position: source_record.address.position,
                row_security: row_security_role(
                    premises,
                    |scope| matches!(scope, PremiseScope::CompiledSource(o) if Arc::ptr_eq(o, owner)),
                ),
            });
            sources.push(source.clone());
            let mut columns = Vec::new();
            for (field, port) in fields.iter().zip(&ports) {
                let reference: PlanRef = self.r(&port.address)?.into();
                let mut column = fresh(
                    field.ordinal,
                    &field.column,
                    reference.clone(),
                    self.fact(&port.address)?.realization.clone(),
                );
                column.field = Some(field.clone());
                column.source_port = Some(reference);
                columns.push(Some(Arc::new(column)));
            }
            (self.columns_by_ref).insert(source_record.address.clone(), columns);
            (self.source_by_ref).insert(source_record.address.clone(), source);
        }
        Ok(sources)
    }

    /// The declared indexes and parents of the sources (`access` records).
    fn access(&self) -> R<Vec<Access>> {
        let mut found = Vec::new();
        for record in self.records.values() {
            if record.address.kind != "access" {
                continue;
            }
            let position =
                |of: &Value| -> R<Option<usize>> { Ok(self.source_by_ref.get_index_of(addr(of)?)) };
            let ordinals = |fields: &Value| -> R<Vec<i64>> {
                let fields = items(fields)?.iter();
                fields
                    .map(|field| int(self.rec(field)?.get("ordinal")?))
                    .collect()
            };
            let parent = record.get("parent")?;
            let (parent, known) = if parent.is_none() {
                (None, true)
            } else {
                let at = position(parent)?;
                let matches = ordinals(record.get("matches")?)?;
                (at.map(|at| (at, matches)), at.is_some())
            };
            if let Some(source) = position(record.get("source")?)?
                && known
            {
                let fields = ordinals(record.get("fields")?)?;
                found.push(Access {
                    source,
                    fields,
                    parent,
                });
            }
        }
        Ok(found)
    }

    /// py lines 168-194: each active use's fresh input ports.
    fn bind_uses(&mut self, active: &HashSet<Value>) -> R<()> {
        let mut input_position = 0usize;
        for record in self.records.values() {
            if record.address.kind != "use" || !active.contains(record.get("consumer")?) {
                continue;
            }
            let producer = self.definition(addr(record.get("producer")?)?)?;
            let consumer = self.definition(addr(record.get("consumer")?)?)?;
            let mut bindings = Vec::new();
            for address in items(record.get("ports")?)? {
                let canonical_port = self.port(addr(address)?)?;
                let reference = Arc::new(CompiledIRReference {
                    scope: pietto_project_core::py::Object,
                    kind: "input_port".to_owned(),
                    position: input_position as i64,
                });
                input_position += 1;
                if input_position > MAX_RECORDS {
                    return fail("COMPILED_EXPANSION_LIMIT");
                }
                let local = Arc::new(CompiledSQLPort {
                    r#ref: reference,
                    owner: self.r(&record.address)?,
                    field: canonical_port.field.clone(),
                    identity: canonical_port.identity.clone(),
                    producer_port: Some(canonical_port.r#ref.clone()),
                });
                bindings.push(Arc::new(TerminalBinding {
                    canonical: OrCompiled::Compiled(canonical_port.clone()),
                    terminal: Terminal::Compiled(canonical_port),
                    input_port: OrCompiled::Compiled(local),
                }));
            }
            let definition = |d: Arc<CompiledSQLDefinition>| {
                Arc::new(ScopeDefinition {
                    terminals: d.exports.iter().cloned().map(Terminal::Compiled).collect(),
                    original: OrCompiled::Compiled(d),
                })
            };
            let scope_use = Arc::new(ScopeUse {
                original: OrCompiled::Compiled(subject(&self.r(&record.address)?)),
                producer: definition(producer),
                consumer: definition(consumer),
                bindings,
            });
            (self.use_bindings).insert(record.address.clone(), scope_use);
        }
        Ok(())
    }

    /// py lines 196-212.
    fn premises(&self) -> R<Vec<Arc<Premise>>> {
        let declaration = |value: &Value| {
            (self.declarations.get(addr(value)?).cloned()).ok_or(SchemaError::Python("KeyError"))
        };
        let mut premises = Vec::new();
        for r in self.records.values() {
            if r.address.kind != "premise" {
                continue;
            }
            let scope = match r.get("scope")? {
                Value::Str(s) if s == "statement" => PremiseScope::Statement,
                Value::Tuple(pair) => match pair.as_slice() {
                    [owner, at] => {
                        PremiseScope::CompiledExpression(declaration(owner)?, self.r(addr(at)?)?)
                    }
                    _ => return py("IndexError"),
                },
                other => PremiseScope::CompiledSource(declaration(other)?),
            };
            premises.push(Arc::new(Premise {
                position: int(r.get("position")?)?,
                key: text(r.get("key")?)?.to_owned(),
                scope,
                value: text(r.get("value")?)?.as_bytes().to_vec(),
            }));
        }
        Ok(premises)
    }

    /// py lines 243-249, 410-414 and 519-523: the lookups the builders share.
    fn index_uses(&mut self) -> R<()> {
        for native in &self.plan.parameter_uses {
            let Some(address) = original_address(&native.original) else {
                return py("AttributeError");
            };
            (self.native_by_literal.entry(address).or_default()).push(native.clone());
        }
        for r in self.records.values() {
            if r.address.kind == "expression_block_use" {
                (self.block_uses).insert(addr(r.get("operation")?)?.clone(), r);
            }
        }
        for r in self.block_uses.values() {
            let operation = self.rec(r.get("operation")?)?;
            if (operation.get("operator")?).is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1) {
                self.collected.insert(addr(r.get("producer")?)?.clone());
            }
        }
        Ok(())
    }

    /// The next native use of a literal or parameter read (py lines 340-345 and 358-363).
    fn next_native(&mut self, address: &Address) -> R<Arc<NativeUse>> {
        let position = self.seen_uses.get(address).copied().unwrap_or(0);
        let Some(native) = (self.native_by_literal.get(address))
            .and_then(|u| u.get(position))
            .cloned()
        else {
            return fail("COMPILED_PARAMETER_EXPANSION");
        };
        self.seen_uses.insert(address.clone(), position + 1);
        Ok(native)
    }

    /// py line 251: one scalar value of a body.
    fn scalar(
        &mut self,
        address: &Address,
        r#use: Option<&Address>,
        producer: Option<&Address>,
        join_contexts: Option<&Contexts>,
    ) -> R<RowValue> {
        let record = self.rec_at(address)?;
        let fact = self.fact(address)?;
        let original: CompiledPlanValue =
            (self.plan.expressions.get(address).cloned()).ok_or(SchemaError::Python("KeyError"))?;
        let role = match address.kind.as_str() {
            "read" => Some(text(record.get("role")?)?),
            _ => None,
        };
        if role == Some("any") {
            let local = self.any_inputs.get(addr(record.get("use")?)?).cloned();
            let port = self.rec(record.get("port")?)?;
            let Some((owner, symbol)) =
                local.filter(|(owner, _)| port.get("owner").is_ok_and(|o| addr(o) == Ok(owner)))
            else {
                return fail("COMPILED_ANY_SCOPE");
            };
            let column = self.column_at(&owner, int(port.get("ordinal")?)?)?;
            let column = scoped(stage_or_attr(column.as_ref())?, Some(symbol.clone()));
            return Ok(RowValue::SQLStageReference(Arc::new(SQLStageReference {
                original: RowOriginal::Compiled(original),
                port: self.r(&port.address)?.into(),
                column,
                realization: realization(&fact)?,
                scope: Some(symbol),
            })));
        }
        if role == Some("element") {
            // One child field of the one list operation being built (S06).
            let Some((read_address, operation)) = (self.list_inputs.first())
                .filter(|_| self.list_inputs.len() == 1)
                .map(|(a, o)| (a.clone(), o.clone()))
            else {
                return fail("COMPILED_LIST_ELEMENT");
            };
            let collect =
                collection_source(self.records, self.rec_at(&read_address)?.get("port")?)?;
            let port = self.rec(record.get("port")?)?;
            let found = match collect {
                Some(collect) => {
                    *self.rec(record.get("use")?)?.get("operation")?
                        == Value::Address(collect.address.clone())
                }
                None => false,
            };
            if !found {
                return fail("COMPILED_LIST_ELEMENT");
            }
            return rows::element_reference(
                RowOriginal::Compiled(original),
                Some(&operation),
                int(port.get("ordinal")?)?,
                &fact.value_type.resolved_type.name,
                &rows::nullability(fact.value_type.nullability),
            )
            .or_else(|_| fail("COMPILED_LIST_ELEMENT"));
        }
        if role == Some("capture") {
            return self.captured_read(address, record, &fact, original, join_contexts);
        }
        if role.is_some() {
            let (port, column, scope) = self.stage_read(record, r#use, producer, join_contexts)?;
            return Ok(RowValue::SQLStageReference(Arc::new(SQLStageReference {
                original: RowOriginal::Compiled(original),
                port,
                column,
                realization: realization(&fact)?,
                scope,
            })));
        }
        if address.kind == "parameter_read" {
            let native = self.next_native(address)?;
            return Ok(RowValue::SQLParameterRead(Arc::new(SQLParameterRead {
                original: Original::Compiled(original),
                physical_type: native.physical_type.clone(),
                r#use: native,
                realization: realization(&fact)?,
            })));
        }
        if address.kind == "literal" || address.kind == "null_literal" {
            return self.literal(address, &fact, original);
        }
        let operator = items(record.get("operator")?)?;
        let [role, token] = operator else {
            return py("ValueError");
        };
        let (role, token) = (text(role)?, text(token)?);
        if (role, token) == COLLECT_OPERATOR {
            // A Collect is only a projection row's own column (S09).
            return fail("COMPILED_COLLECT_PLACEMENT");
        }
        if role == "list" {
            return self.list_operation(address, record, &fact, r#use, producer, join_contexts);
        }
        if BLOCK_READ_OPERATORS.contains(&(role, token)) {
            return self.block_read(address, &fact, token, r#use, producer, join_contexts);
        }
        let arguments = items(record.get("operands")?)?;
        let mut built: HashMap<usize, RowValue> = HashMap::new();
        for position in rows::rendered_operand_order(role, arguments.len()) {
            let value = self.scalar(addr(&arguments[position])?, r#use, producer, join_contexts)?;
            built.insert(position, value);
        }
        let mut operands: Vec<RowValue> = (0..arguments.len())
            .map(|p| built.remove(&p).ok_or(SchemaError::Python("KeyError")))
            .collect::<R<_>>()?;
        if matches!(role, "comparison" | "between" | "membership") || token == "same_value" {
            operands = rows::civil_operands(&Ast::default(), &self.family, operands);
        }
        if (role, token) == ("scalar_call", "instant")
            && let Some(time) = operands.first_mut()
        {
            *time = rows::timestamp_text(&Ast::default(), &self.family, time);
        }
        if role == "unary" {
            let operand = match operands.first() {
                Some(RowValue::SQLAnchor(a)) => Some(SQLAnchorOrSQLUnary::SQLAnchor(a.clone())),
                Some(RowValue::SQLUnary(u)) => Some(SQLAnchorOrSQLUnary::SQLUnary(u.clone())),
                _ => None,
            };
            if let Some(operand) = operand {
                return Ok(RowValue::SQLUnary(Arc::new(SQLUnary {
                    original: Original::Compiled(original),
                    operand,
                })));
            }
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
        let Some(identity) = self.plan.expression_identities.get(address).cloned() else {
            return fail("COMPILED_EXPRESSION_IDENTITY");
        };
        let original = RowOriginal::Identity(identity);
        let mut repeats = Vec::new();
        let tag = &fact.value_type.resolved_type.name;
        let (callee, count) = (original.callee_name(), operands.len());
        let form = rows::written_form(&Ast::default(), callee, &operands);
        for (position, again) in
            rows::written_operand_order(&self.family, kind, callee, tag, count, form)
        {
            if again && rows::holds_placeholder(&operands[position]) {
                let argument = addr(&arguments[position])?;
                let outer = std::mem::replace(&mut self.again, true);
                let value = self.scalar(argument, r#use, producer, join_contexts);
                self.again = outer;
                repeats.push(value?);
            }
        }
        Ok(RowValue::SQLOperation(Arc::new(SQLOperation {
            original,
            kind: kind.to_owned(),
            operands,
            repeats,
            realization: realization(&fact)?,
        })))
    }

    /// py line 417: a list operation (S06) over its row's collected field, read as the whole
    /// group of the reading body's input; its body and test read the group's element rows.
    fn list_operation(
        &mut self,
        address: &Address,
        record: &Record,
        fact: &CompiledScalarFact,
        r#use: Option<&Address>,
        producer: Option<&Address>,
        join_contexts: Option<&Contexts>,
    ) -> R<RowValue> {
        let operands = items(record.get("operands")?)?;
        let read_record = self.rec(operands.first().ok_or(SchemaError::Python("IndexError"))?)?;
        let port = self.rec(read_record.get("port")?)?;
        let identity = self.plan.expression_identities.get(address).cloned();
        let value = |a: Option<&Address>| a.map_or(Value::None, |a| Value::Address(a.clone()));
        let Some(identity) = identity.filter(|_| join_contexts.is_none()) else {
            return fail("COMPILED_LIST_SCOPE");
        };
        if *read_record.get("use")? != value(r#use)
            || *port.get("owner")? != value(producer)
            || self
                .scopes
                .last()
                .is_none_or(|scope| Some(&scope.0) != r#use)
        {
            return fail("COMPILED_LIST_SCOPE");
        }
        let position = int(port.get("ordinal")?)?;
        let (Some(producer), Some(r#use)) = (producer, r#use) else {
            return py("KeyError");
        };
        let body = (self
            .bodies
            .get(producer)
            .or_else(|| self.inline_bodies.get(producer)))
        .cloned()
        .ok_or(SchemaError::Python("KeyError"))?;
        let index = usize::try_from(position).or(py("IndexError"))?;
        let binding = (self.use_bindings.get(r#use))
            .ok_or(SchemaError::Python("KeyError"))?
            .bindings
            .get(index)
            .cloned()
            .ok_or(SchemaError::Python("IndexError"))?;
        let scope = self.scopes.last().expect("checked").2.clone();
        let Ok(read) = unnesting::nested_read(
            group_at(&body, index)?.as_ref(),
            position,
            &port_object(&binding.input_port),
            Some(&scope),
        ) else {
            return fail("COMPILED_LIST_READ");
        };
        let operator = items(record.get("operator")?)?;
        let token = text(operator.get(1).ok_or(SchemaError::Python("IndexError"))?)?.to_owned();
        let symbol =
            (token != "len").then(|| SQLSymbol::new(0, identity.r#ref.clone(), rows::LIST_ALIAS));
        let new = |operands: Vec<RowValue>| -> R<Arc<SQLListOperation>> {
            Ok(Arc::new(SQLListOperation {
                original: RowOriginal::Identity(identity.clone()),
                operation: token.clone(),
                port: binding.input_port.r#ref(),
                read: read.clone(),
                symbol: symbol.clone(),
                operands,
                realization: realization(fact)?,
            }))
        };
        let operation: Arc<SQLListOperation> = new(Vec::new())?;
        self.list_inputs
            .insert(read_record.address.clone(), operation);
        let built: R<Vec<RowValue>> = (operands[1..].iter())
            .map(|child| self.scalar(addr(child)?, Some(r#use), Some(producer), None))
            .collect();
        self.list_inputs.shift_remove(&read_record.address);
        Ok(RowValue::SQLListOperation(new(built?)?))
    }

    /// py lines 312-337: a plain read's input port, column and alias (the stage reference
    /// `scalar` builds, without the fact's realization: a nested group's read has none).
    fn stage_read(
        &self,
        record: &Record,
        r#use: Option<&Address>,
        producer: Option<&Address>,
        join_contexts: Option<&Contexts>,
    ) -> R<(PlanRef, Arc<StageColumn>, Option<Arc<SQLSymbol>>)> {
        let port = self.rec(record.get("port")?)?;
        let ordinal = int(port.get("ordinal")?)?;
        let mut r#use = r#use.cloned();
        let mut producer = producer.cloned();
        let mut symbol = None;
        let column = if let Some(contexts) = join_contexts {
            let read_use = addr(record.get("use")?)?;
            let Some((context_producer, context_symbol, columns)) = contexts.get(read_use) else {
                return fail("COMPILED_MATCH_USE");
            };
            r#use = Some(read_use.clone());
            producer = Some(context_producer.clone());
            symbol = Some(context_symbol.clone());
            match usize::try_from(ordinal).ok().and_then(|i| columns.get(i)) {
                Some(StageColumnOrNestedRead::StageColumn(c)) => Some(c.clone()),
                Some(StageColumnOrNestedRead::NestedRead(_)) => None,
                None => return py("IndexError"),
            }
        } else {
            let producer = producer.as_ref().ok_or(SchemaError::Python("KeyError"))?;
            self.column_at(producer, ordinal)?
        };
        if record.get("use")?.address() != r#use.as_ref()
            || port.get("owner")?.address() != producer.as_ref()
        {
            return fail("COMPILED_READ_SCOPE");
        }
        let column = stage(column.as_ref())?.clone();
        let binding = self.binding_at(r#use.as_ref().expect("checked"), ordinal)?;
        Ok((binding.input_port.r#ref(), column, symbol))
    }

    /// py lines 349-374: a literal or NULL literal (a native parameter when bound).
    fn literal(
        &mut self,
        address: &Address,
        fact: &CompiledScalarFact,
        original: CompiledPlanValue,
    ) -> R<RowValue> {
        let reference = original.r#ref().clone();
        let Some(site) = (self.plan.literal_sites.iter())
            .find(|s| Arc::ptr_eq(&s.position.expression, &reference))
            .cloned()
        else {
            return py("StopIteration");
        };
        if address.kind == "null_literal" {
            if self.native_by_literal.contains_key(address) {
                return fail("COMPILED_NULL_NATIVE_USE");
            }
            return Ok(RowValue::SQLNull(Arc::new(SQLNull {
                original: Original::Compiled(original),
                site: Site::Compiled(site),
            })));
        }
        let leaf = if self.native_by_literal.contains_key(address) {
            let native = self.next_native(address)?;
            let Some(fixed) = (self.plan.fixed_envelope.values.iter())
                .find(
                    |f| matches!(&native.slot, Some(Slot::Compiled(s)) if Arc::ptr_eq(s, &f.slot)),
                )
                .cloned()
            else {
                return py("StopIteration");
            };
            SQLLiteralOrSQLParameter::SQLParameter(Arc::new(SQLParameter {
                original: Original::Compiled(original.clone()),
                site: Site::Compiled(site),
                fixed: Fixed::Compiled(fixed),
                r#use: native,
            }))
        } else {
            SQLLiteralOrSQLParameter::SQLLiteral(Arc::new(SQLLiteral {
                original: Original::Compiled(original.clone()),
                site: Site::Compiled(site),
                value: fact.value.clone(),
            }))
        };
        let physical =
            parameters::literal_physical(&self.family, &fact.value_type.resolved_type.name)
                .ok_or(SchemaError::Python("KeyError"))?;
        Ok(RowValue::SQLAnchor(Arc::new(SQLAnchor {
            original: Original::Compiled(original),
            physical_type: physical.to_owned(),
            operand: leaf,
            label: None,
        })))
    }

    /// py lines 288-319: a captured field reads the input row of the body that reads the
    /// inline let, through that body's own use.
    fn captured_read(
        &self,
        address: &Address,
        record: &Record,
        fact: &CompiledScalarFact,
        original: CompiledPlanValue,
        join_contexts: Option<&Contexts>,
    ) -> R<RowValue> {
        let Some((outer_use, outer_producer, outer_symbol, block_use)) = self
            .captures
            .last()
            .cloned()
            .filter(|_| join_contexts.is_none())
        else {
            return fail("COMPILED_CAPTURE_SCOPE");
        };
        let port = self.rec(record.get("port")?)?;
        // The verified attribution: the read lies in the inline units of the read being built
        // and names one record of that read.
        let attribution = self.captured.get(address).cloned().unwrap_or_default();
        let named = match attribution.as_slice() {
            [(read, Some(named))] if *read == Value::Address(block_use) => Some(named.clone()),
            _ => None,
        };
        let Some(named) = named.filter(|_| {
            record.get("use").is_ok_and(|u| addr(u) == Ok(&outer_use))
                && port
                    .get("owner")
                    .is_ok_and(|o| addr(o) == Ok(&outer_producer))
        }) else {
            return fail("COMPILED_CAPTURE_SCOPE");
        };
        let column = self.column_at(&outer_producer, int(port.get("ordinal")?)?)?;
        let (Some(column), Some(real)) = (column, fact.realization.clone()) else {
            return fail("COMPILED_CAPTURE_SCALAR");
        };
        if column.realization.is_none() {
            return fail("COMPILED_CAPTURE_SCALAR");
        }
        Ok(RowValue::SQLCapturedReference(Arc::new(
            SQLCapturedReference {
                original: RowOriginal::Compiled(original),
                capture: OrCompiled::Compiled(subject(&self.r(&named)?)),
                column,
                realization: real,
                scope: outer_symbol,
            },
        )))
    }

    /// py line 466: the executed block read of one already realized producer; a membership
    /// read keeps its left value operand.
    fn block_read(
        &mut self,
        address: &Address,
        fact: &CompiledScalarFact,
        kind: &str,
        r#use: Option<&Address>,
        producer: Option<&Address>,
        join_contexts: Option<&Contexts>,
    ) -> R<RowValue> {
        let described = self.block_uses.get(address).copied();
        let identity = self.plan.expression_identities.get(address).cloned();
        let (Some(described), Some(identity)) = (described, identity) else {
            return fail("COMPILED_BLOCK_READ");
        };
        let children = items(self.rec_at(address)?.get("operands")?)?;
        let mut operands = Vec::new();
        if kind == "in" || kind == "not_in" {
            for child in children {
                operands.push(self.scalar(addr(child)?, r#use, producer, join_contexts)?);
            }
        }
        let producer_address = addr(described.get("producer")?)?.clone();
        let target_subject = subject(&self.r(&described.address)?);
        let symbol = SQLSymbol::new(
            0,
            target_subject.r#ref.clone(),
            format!("e{}", described.address.position),
        );
        let (producer_unit, source) =
            if let Some(source) = self.source_by_ref.get(&producer_address).cloned() {
                let Some(binding) = self.plan_source(&producer_address)? else {
                    return py("StopIteration");
                };
                (
                    Producer::Source(source),
                    Some(OrCompiled::Compiled(binding)),
                )
            } else if let Some(body) = self.bodies.get(&producer_address).cloned() {
                (Producer::Unit(body), None)
            } else if self.inline_units.contains(&producer_address) && !self.scopes.is_empty() {
                // The capturing let renders inside this read: its units are built here,
                // innermost first, over the reading body's input row.
                let (outer_use, outer_producer, outer_symbol) =
                    self.scopes.last().cloned().expect("checked");
                self.lateral(
                    &producer_address,
                    (
                        outer_use,
                        outer_producer,
                        outer_symbol,
                        described.address.clone(),
                    ),
                )?;
                let body = (self.inline_bodies.get(&producer_address).cloned())
                    .ok_or(SchemaError::Python("KeyError"))?;
                (Producer::Unit(body), None)
            } else {
                return fail("COMPILED_BLOCK_READ_PRODUCER");
            };
        let target = Arc::new(SQLBlockTarget {
            r#use: OrCompiled::Compiled(target_subject),
            producer: producer_unit,
            source,
            symbol: symbol.clone(),
        });
        let mut predicate = None;
        if kind == "exists" && !children.is_empty() {
            (self.any_inputs).insert(described.address.clone(), (producer_address, symbol));
            let value = self.scalar(addr(&children[0])?, r#use, producer, join_contexts);
            self.any_inputs.remove(&described.address);
            predicate = Some(value?);
        }
        let column = match described.get("column")? {
            Value::None => None,
            value => Some(int(value)?),
        };
        Ok(RowValue::SQLBlockRead(Arc::new(SQLBlockRead {
            original: RowOriginal::Identity(identity),
            target,
            realization: realization(fact)?,
            kind: kind.to_owned(),
            column,
            operands,
            predicate,
        })))
    }

    /// py line 556.
    fn read_column(
        &mut self,
        address: &Address,
        r#use: &Address,
        producer: &Address,
    ) -> R<Arc<StageColumn>> {
        match self.scalar(address, Some(r#use), Some(producer), None)? {
            RowValue::SQLStageReference(value) => Ok(value.column.clone()),
            _ => fail("COMPILED_REQUIRED_READ"),
        }
    }

    /// py line 592: build a LATERAL right input's inline let, innermost first.
    fn lateral(&mut self, producer_address: &Address, scope: Capture) -> R<()> {
        let mut chain = vec![producer_address.clone()];
        loop {
            let last = Value::Address(chain.last().expect("non-empty").clone());
            let inputs: Vec<&Value> = (self.records.with("use", "consumer", &last)?.iter())
                .map(|r| r.get("producer"))
                .collect::<R<_>>()?;
            let [input] = inputs.as_slice() else {
                return fail("COMPILED_INLINE_USE");
            };
            let input = addr(input)?;
            if !self.inline_units.contains(input) {
                break;
            }
            chain.push(input.clone());
        }
        self.captures.push(scope);
        let mut result = Ok(());
        for (position, unit_address) in chain.iter().rev().enumerate() {
            if !self.again && self.inline_bodies.contains_key(unit_address) {
                result = fail("COMPILED_INLINE_REUSE");
                break;
            }
            result = self
                .rec_at(unit_address)
                .and_then(|record| self.build(position as i64, record, true));
            if result.is_err() {
                break;
            }
        }
        self.captures.pop();
        result
    }

    /// py line 615: rebuild each input occurrence, keeping whole-group carriers distinct.
    fn input_columns(
        &self,
        producer_address: &Address,
        use_address: &Address,
        symbol: &Arc<SQLSymbol>,
    ) -> R<Vec<StageColumnOrNestedRead>> {
        if self.source_by_ref.contains_key(producer_address) {
            let columns = (self.columns_by_ref.get(producer_address))
                .ok_or(SchemaError::Python("KeyError"))?;
            return (columns.iter())
                .map(|c| {
                    Ok(StageColumnOrNestedRead::StageColumn(scoped(
                        stage_or_attr(c.as_ref())?,
                        Some(symbol.clone()),
                    )))
                })
                .collect();
        }
        let producer = self.body_of_input(producer_address)?;
        let bindings = &self.use_binding(use_address)?.bindings;
        let slots = unit_slots(&producer);
        if slots.len() != bindings.len() {
            return py("ValueError");
        }
        let mut result = Vec::new();
        for (position, (slot, binding)) in slots.into_iter().zip(bindings).enumerate() {
            let port = port_object(&binding.input_port);
            match slot {
                Slot2::Withheld(column) => {
                    let Some(read) = &column.read else {
                        return fail("COMPILED_UNNEST_READ");
                    };
                    result.push(StageColumnOrNestedRead::NestedRead(Arc::new(
                        unnesting::NestedRead {
                            position: position as i64,
                            port,
                            scope: Some(symbol.clone()),
                            group: read.group.clone(),
                            count: read.count.clone(),
                            arrays: read.arrays.clone(),
                            children: read.children.clone(),
                        },
                    )));
                }
                Slot2::Group(group) if collecting::original_group(&group).is_some() => {
                    let Ok(read) =
                        unnesting::nested_read(Some(&group), position as i64, &port, Some(symbol))
                    else {
                        return fail("COMPILED_UNNEST_READ");
                    };
                    result.push(StageColumnOrNestedRead::NestedRead(read));
                }
                _ => {
                    let column = self.column_at(producer_address, position as i64)?;
                    result.push(StageColumnOrNestedRead::StageColumn(scoped(
                        stage_or_attr(column.as_ref())?,
                        Some(symbol.clone()),
                    )));
                }
            }
        }
        Ok(result)
    }

    /// py line 838: one unit (`inline` for a capturing let's, built at its read).
    fn build(&mut self, index: i64, record: &'a Record, inline: bool) -> R<()> {
        match record.address.kind.as_str() {
            "join" => self.build_join(index, record),
            "values" | "table_function" => {
                let definition = self.scope_definition(record)?;
                let body = pietto_emit::_project::project_sql_emission_values::build_compiled_unit(
                    self.plan,
                    record,
                    &definition,
                    &self.family,
                )?;
                let names = layout_names(record)?;
                let columns = (body.columns.iter().enumerate())
                    .map(|(i, c)| named(&c.column, names, i, &c.label))
                    .collect::<R<_>>()?;
                (self.columns_by_ref).insert(record.address.clone(), columns);
                (self.bodies).insert(record.address.clone(), Unit::Values(body));
                Ok(())
            }
            "set" => {
                let mut producers = Vec::new();
                for use_address in items(record.get("operands")?)? {
                    let use_address = addr(use_address)?;
                    let producer_address = addr(self.rec_at(use_address)?.get("producer")?)?;
                    let producer = match self.source_by_ref.get(producer_address) {
                        Some(source) => Producer::Source(source.clone()),
                        None => Producer::Unit(
                            (self.bodies.get(producer_address).cloned())
                                .ok_or(SchemaError::Python("KeyError"))?,
                        ),
                    };
                    let columns = (self.columns_by_ref.get(producer_address))
                        .ok_or(SchemaError::Python("KeyError"))?
                        .iter()
                        .map(|c| stage_or_attr(c.as_ref()).cloned())
                        .collect::<R<Vec<_>>>()?;
                    producers.push((
                        producer,
                        self.plan_source(producer_address)?,
                        columns,
                        self.use_binding(use_address)?,
                    ));
                }
                let definition = self.scope_definition(record)?;
                let body = pietto_emit::_project::project_sql_emission_sets::build_compiled_unit(
                    self.plan,
                    record,
                    &definition,
                    &producers,
                )?;
                let names = layout_names(record)?;
                let columns = (body.columns.iter().enumerate())
                    .map(|(i, c)| named(&c.column, names, i, &c.label))
                    .collect::<R<_>>()?;
                (self.columns_by_ref).insert(record.address.clone(), columns);
                (self.bodies).insert(record.address.clone(), Unit::Set(body));
                Ok(())
            }
            _ => self.build_stage(index, record, inline),
        }
    }

    /// py lines 839-995: a JOIN unit.
    fn build_join(&mut self, index: i64, record: &'a Record) -> R<()> {
        let this = Value::Address(record.address.clone());
        let unnests: Vec<&Arc<CompiledSQLUnnest>> = (self.plan.unnests.iter())
            .filter(|item| item.layout.len() == 5 && item.layout[2] == this)
            .collect();
        if unnests.len() > 1 {
            return fail("COMPILED_UNNEST_INVENTORY");
        }
        let unnest = unnests.first().map(|item| (*item).clone());
        let inputs = items(record.get("inputs")?)?;
        let layout = items(record.get("layout")?)?;
        let aliases = items(layout.get(2).ok_or(SchemaError::Python("IndexError"))?)?;
        let mut images = Vec::new();
        let mut contexts: Contexts = IndexMap::new();
        for (ordinal, use_address) in inputs.iter().enumerate() {
            let use_address = addr(use_address)?;
            let producer_address = addr(self.rec_at(use_address)?.get("producer")?)?.clone();
            let alias = text(
                aliases
                    .get(ordinal)
                    .ok_or(SchemaError::Python("IndexError"))?,
            )?;
            let symbol = SQLSymbol::new(ordinal as i64, self.r(use_address)?, alias);
            if self.inline_units.contains(&producer_address) {
                // A capturing let executed LATERAL by the right input reads the left input's
                // row under the left alias; its capture records are read by this right
                // input's use.
                let left = addr(&inputs[0])?;
                let Some((left_producer, left_symbol, _)) =
                    contexts.get(left).filter(|_| ordinal == 1).cloned()
                else {
                    return fail("COMPILED_LATERAL_INPUT");
                };
                self.lateral(
                    &producer_address,
                    (
                        left.clone(),
                        left_producer,
                        left_symbol,
                        use_address.clone(),
                    ),
                )?;
            }
            if let Some(item) = unnest.as_ref().filter(|_| ordinal == 1) {
                // The Unnest's own columns are reconstructed from the left collection before
                // an ON predicate reads them.
                let binding = self.use_binding(use_address)?;
                let (at, left) = self.unnest_left(&inputs[0], &images[0], item, false)?;
                let PlanRef::Compiled(source) = &left.ports[at] else {
                    return py("TypeError");
                };
                let local = OrCompiled::Compiled(Arc::new(CompiledSQLUnnest {
                    r#ref: item.r#ref.clone(),
                    owner: item.owner.clone(),
                    position: item.position,
                    source: source.clone(),
                    fields: item.fields.clone(),
                    outputs: item.outputs.clone(),
                    layout: item.layout.clone(),
                    collect: item.collect.clone(),
                }));
                let terminals: Vec<PlanRef> = (binding.bindings.iter())
                    .map(|b| terminal_plan_ref(&b.terminal))
                    .collect();
                let Ok(producer) =
                    unnesting::realize_unnest(&local, &left, join_kind(record)?, &terminals)
                else {
                    return fail("COMPILED_UNNEST_REALIZATION");
                };
                let producer = Arc::new(unnesting::UnnestRows {
                    unnest: OrCompiled::Compiled(item.clone()),
                    scope: producer.scope.clone(),
                    arrays: producer.arrays.clone(),
                    columns: producer.columns.clone(),
                });
                let reads: Vec<StageColumnOrNestedRead> = (producer.columns.iter())
                    .map(|column| {
                        let mut column = (*column.column).clone();
                        column.scope = Some(symbol.clone());
                        StageColumnOrNestedRead::StageColumn(Arc::new(column))
                    })
                    .collect();
                images.push((
                    Producer::Unnest(producer),
                    None,
                    symbol.clone(),
                    reads.clone(),
                    binding,
                ));
                contexts.insert(use_address.clone(), (producer_address, symbol, reads));
                continue;
            }
            let reads = self.input_columns(&producer_address, use_address, &symbol)?;
            let (producer, source_ref) = match self.source_by_ref.get(&producer_address) {
                Some(source) => (
                    Producer::Source(source.clone()),
                    Some(self.r(&producer_address)?),
                ),
                None => (Producer::Unit(self.body_of_input(&producer_address)?), None),
            };
            images.push((
                producer,
                source_ref,
                symbol.clone(),
                reads.clone(),
                self.use_binding(use_address)?,
            ));
            contexts.insert(use_address.clone(), (producer_address, symbol, reads));
        }
        let predicate = match record.get("predicate")? {
            Value::None => None,
            value => Some(self.scalar(addr(value)?, None, None, Some(&contexts))?),
        };
        let body = match &unnest {
            None => joining::build_compiled_unit(self.plan, record, &images, predicate)?,
            Some(item) => self.unnest_join(index, record, &images, predicate, item)?,
        };
        let mut names = body.cte_columns.iter();
        let columns = (body.columns.iter())
            .map(|column| {
                let column = match column {
                    JoinOutput::Withheld(_) => return Ok(None),
                    JoinOutput::Column(c) => &c.column,
                    JoinOutput::Group(g) => &g.column,
                };
                let name = names.next().ok_or(SchemaError::Python("StopIteration"))?;
                let mut column = (**column).clone();
                column.name = name.name.clone();
                Ok(Some(Arc::new(column)))
            })
            .collect::<R<_>>()?;
        (self.bodies).insert(record.address.clone(), Unit::Join(body));
        (self.columns_by_ref).insert(record.address.clone(), columns);
        Ok(())
    }

    /// The left input of an Unnest JOIN over its image, its nested source read in place (py
    /// lines 896-940 and 669-703): `exact` asks for one source binding (`unnest_join`), else
    /// the first is taken.
    fn unnest_left(
        &self,
        address: &Value,
        image: &joining::CompiledJoinImage,
        item: &Arc<CompiledSQLUnnest>,
        exact: bool,
    ) -> R<(usize, joining::JoinInput)> {
        let (producer, source, symbol, columns, r#use) = image;
        let mut left = joining::JoinInput {
            original: OrCompiled::Compiled(Arc::new(joining::CompiledJoinPart {
                r#ref: self.r(addr(address)?)?,
            })),
            ordinal: 0,
            r#use: Some(r#use.clone()),
            producer: producer.clone(),
            symbol: symbol.clone(),
            columns: columns.clone(),
            ports: (r#use.bindings.iter())
                .map(|b| b.input_port.r#ref())
                .collect(),
            source: source.clone().map(Into::into),
            lost_field: false,
        };
        let source_ref = PlanRef::from(item.source.clone());
        let at: Vec<usize> = (r#use.bindings.iter().enumerate())
            .filter(|(_, b)| b.canonical.r#ref() == source_ref)
            .map(|(i, _)| i)
            .collect();
        let source_port = (self.plan.ports.values()).any(|p| Arc::ptr_eq(&p.r#ref, &item.source));
        let at = match (exact, at.as_slice()) {
            (true, [at]) if source_port => *at,
            (false, [at, ..]) if source_port => *at,
            _ => return fail("COMPILED_UNNEST_SOURCE"),
        };
        let group = match producer {
            Producer::Unit(unit) => group_at(unit, at)?,
            _ => None,
        };
        let Ok(read) = unnesting::nested_read(
            group.as_ref(),
            at as i64,
            &port_object(&r#use.bindings[at].input_port),
            Some(symbol),
        ) else {
            return fail("COMPILED_UNNEST_READ");
        };
        left.columns[at] = StageColumnOrNestedRead::NestedRead(read);
        Ok((at, left))
    }

    /// py line 658: S13's one private lateral Unnest JOIN from compiled records.
    fn unnest_join(
        &self,
        index: i64,
        record: &Record,
        images: &[joining::CompiledJoinImage],
        predicate: Option<RowValue>,
        item: &Arc<CompiledSQLUnnest>,
    ) -> R<Arc<joining::JoinBody>> {
        use pietto_emit::_project::project_sql_emission_ast::{UNNEST_LEAVES, positive_text_width};
        if images.len() != 2 || truthy(record.get("equalities")?) {
            return fail("COMPILED_UNNEST_JOIN");
        }
        let kind = join_kind(record)?;
        if !unnesting::KINDS.contains(&kind) {
            return fail("COMPILED_UNNEST_KIND");
        }
        let inputs = items(record.get("inputs")?)?;
        let [left_address, right_address] = inputs else {
            return py("ValueError");
        };
        let (_, left) = self.unnest_left(left_address, &images[0], item, true)?;
        let right_image = &images[1];
        let producer = match &right_image.0 {
            Producer::Unnest(producer) if matches!(&producer.unnest, OrCompiled::Compiled(u) if Arc::ptr_eq(u, item)) => {
                producer.clone()
            }
            _ => return fail("COMPILED_UNNEST_REALIZATION"),
        };
        if producer.columns.iter().any(|column| {
            let realization = column.column.realization();
            !UNNEST_LEAVES.contains(&realization.tag.as_str())
                || realization.tag == "Text" && !positive_text_width(&realization.domain)
        }) {
            return fail("COMPILED_UNNEST_LEAF");
        }
        let right = joining::JoinInput {
            original: OrCompiled::Compiled(Arc::new(joining::CompiledJoinPart {
                r#ref: self.r(addr(right_address)?)?,
            })),
            ordinal: 1,
            r#use: Some(right_image.4.clone()),
            producer: Producer::Unnest(producer),
            symbol: right_image.2.clone(),
            columns: right_image.3.clone(),
            ports: (right_image.4.bindings.iter())
                .map(|b| b.input_port.r#ref())
                .collect(),
            source: None,
            lost_field: false,
        };
        let subject = Arc::new(joining::CompiledJoinSubject {
            r#ref: self.r(&record.address)?,
            kind,
            on: match record.get("predicate")? {
                Value::None => None,
                on => Some(self.r(addr(on)?)?),
            },
        });
        let rejected = joining::null_rejected_ports(&Ast::default(), kind, &[], predicate.as_ref());
        let ordered: Vec<&StageColumnOrNestedRead> =
            left.columns.iter().chain(&right.columns).collect();
        let carriers: Vec<&PortOrCompiled> = (left.r#use.iter().chain(&right.r#use))
            .flat_map(|u| u.bindings.iter().map(|b| &b.input_port))
            .collect();
        let mut columns = Vec::new();
        for (position, address) in items(record.get("outputs")?)?.iter().enumerate() {
            let address = addr(address)?;
            let port = self.port(address)?;
            let actual = ordered
                .get(position)
                .ok_or(SchemaError::Python("IndexError"))?;
            let actual = match actual {
                StageColumnOrNestedRead::NestedRead(actual) => {
                    let source = self.rec(self.rec_at(address)?.get("source")?)?;
                    let object = PortObject::Compiled(port.clone());
                    columns.push(match source.address.kind.as_str() {
                        "port" => JoinOutput::Withheld(Arc::new(WithheldPort {
                            position: position as i64,
                            port: object,
                            read: Some(actual.clone()),
                        })),
                        "join_value" => JoinOutput::Group(collecting::carry_group(
                            actual,
                            &object,
                            position as i64,
                            false,
                            &object,
                            None,
                        )),
                        _ => return fail("COMPILED_UNNEST_READ"),
                    });
                    continue;
                }
                StageColumnOrNestedRead::StageColumn(actual) => actual,
            };
            let fact = self.fact(address)?;
            let nullable = match fact.value_type.nullability {
                EffectiveNullability::NonNull => BoolOrStr::Bool(false),
                EffectiveNullability::Nullable => BoolOrStr::Bool(true),
                EffectiveNullability::Unknown => BoolOrStr::Str("unknown".to_owned()),
            };
            let carrier = carriers
                .get(position)
                .ok_or(SchemaError::Python("IndexError"))?;
            let expected = joining::resolved_port_realization(
                &fact.value_type.resolved_type.name,
                &nullable,
                actual.realization(),
                true,
                rejected.contains(&carrier.r#ref()),
            );
            let realization =
                (fact.realization.as_ref()).ok_or(SchemaError::Python("AttributeError"))?;
            match expected {
                Ok(expected)
                    if expected.tag == realization.tag
                        && expected.storage == realization.storage
                        && expected.nullable == realization.nullable
                        && expected.domain == realization.domain => {}
                _ => return fail("COMPILED_UNNEST_OUTPUT"),
            }
            let mut terminal = (**actual).clone();
            terminal.position = position as i64;
            terminal.name = port.identity.name.clone();
            terminal.terminal = port.r#ref.clone().into();
            terminal.realization = fact.realization.clone();
            terminal.scope = None;
            let label = format!("c{position}");
            columns.push(JoinOutput::Column(Arc::new(joining::JoinColumn {
                position: position as i64,
                port: OrCompiled::Compiled(port.clone()),
                r#match: OrCompiled::Compiled(carrier.compiled().clone()),
                symbol: SQLSymbol::new(position as i64, port.r#ref.clone(), label.clone()),
                label,
                column: Arc::new(terminal),
                scope: Some(if position < left.ports.len() {
                    left.symbol.clone()
                } else {
                    right.symbol.clone()
                }),
                read: actual.clone(),
            })));
        }
        let cte_columns = (columns.iter())
            .filter_map(|c| match c {
                JoinOutput::Withheld(_) => None,
                JoinOutput::Column(c) => Some((c.port.r#ref(), c.label.clone())),
                JoinOutput::Group(c) => Some((c.port().plan_ref(), c.label.clone())),
            })
            .enumerate()
            .map(|(i, (port, label))| SQLSymbol::new(i as i64, port, label))
            .collect();
        let layout = items(record.get("layout")?)?;
        let name = text(layout.first().ok_or(SchemaError::Python("IndexError"))?)?;
        Ok(Arc::new(joining::JoinBody {
            narrowed: None,
            index,
            inputs: (Arc::new(left), Arc::new(right)),
            equalities: Vec::new(),
            predicate,
            latest: None,
            columns,
            symbol: SQLSymbol::new(index, subject.r#ref.clone(), name),
            cte_columns,
            membership: None,
            sentinel: None,
            join: OrCompiled::Compiled(subject),
        }))
    }

    /// The scan of a stage body over its producer (py lines 1067-1091).
    fn scan(
        &self,
        record: &Record,
        producer: &Address,
        use_ref: &Arc<CompiledIRReference>,
        r#use: &Address,
        block: &Arc<CompiledBlock>,
        scan_symbol: &Arc<SQLSymbol>,
    ) -> R<Scan> {
        if let Some(source) = self.source_by_ref.get(producer).cloned() {
            let Some(binding) = self.plan_source(producer)? else {
                return py("StopIteration");
            };
            return Ok(Scan::Source(Arc::new(RowScan {
                source: OrCompiled::Compiled(binding),
                realization: source,
                r#use: OrCompiled::Compiled(subject(use_ref)),
                symbol: scan_symbol.clone(),
                binding: self.use_binding(r#use)?,
            })));
        }
        if self.rec_at(producer)?.get("owner")? != record.get("owner")? {
            return Ok(Scan::Named(Arc::new(RowNamedUse {
                body: (self.bodies.get(producer).cloned())
                    .ok_or(SchemaError::Python("KeyError"))?,
                r#use: OrCompiled::Compiled(subject(use_ref)),
                symbol: scan_symbol.clone(),
                binding: self.use_binding(r#use)?,
            })));
        }
        if producer.kind == "join" {
            let Some(Unit::Join(body)) = self.bodies.get(producer).cloned() else {
                return py("KeyError");
            };
            return Ok(Scan::Join(Arc::new(RowJoinUse {
                body,
                tail: OrCompiled::Compiled(subject(use_ref)),
                symbol: scan_symbol.clone(),
            })));
        }
        let Unit::Row(body) = self.body_of(producer)? else {
            // shortcut: a stage reads a row body; Python would keep any unit here.
            return py("TypeError");
        };
        Ok(Scan::Stage(Arc::new(RowStageUse {
            body,
            block: OrCompiled::Compiled(block.clone()),
            symbol: scan_symbol.clone(),
        })))
    }

    /// py lines 1102-1112: a window record's columns and stage.
    fn windows(&mut self, record: &'a Record, r#use: &Address, producer: &Address) -> R<Windows> {
        let mut reads = IndexMap::new();
        let use_value = Value::Address(r#use.clone());
        for r in self.records.with("read", "use", &use_value)? {
            // No window reads a collected list, which has no one column: `output` hands it on.
            if collection_logical(self.rec(r.get("port")?)?.get("logical")?)? {
                continue;
            }
            let a = &r.address;
            reads.insert(a.clone(), self.read_column(a, r#use, producer)?);
        }
        let plan = self.plan;
        windowing::build_compiled_stage(plan, record, &reads, &mut |address: &Address| match self
            .scalar(address, Some(r#use), Some(producer), None)?
        {
            RowValue::SQLParameterRead(read) => Ok(read),
            _ => py("TypeError"),
        })
    }

    /// py lines 1118-1173: an aggregate record's lowered arguments, and those of its aggregates in
    /// each further SELECT.
    fn aggregate_arguments(
        &mut self,
        record: &Record,
        r#use: &Address,
        producer: &Address,
        scan_symbol: &Arc<SQLSymbol>,
    ) -> R<(
        Vec<CompiledAggregateArgument>,
        Vec<Vec<CompiledAggregateArgument>>,
    )> {
        let mut arguments: Vec<CompiledAggregateArgument> = Vec::new();
        let mut values = Vec::new();
        for address in items(record.get("outputs")?)? {
            let output = self.rec(address)?;
            let expression = self.rec(output.get("source")?)?;
            if expression.address.kind == "read" && collection_logical(output.get("logical")?)? {
                // A nested GROUP BY key (D73.05) reads its whole group.
                let position = int(self.rec(expression.get("port")?)?.get("ordinal")?)?;
                let producer_body = self.body_of(producer)?;
                let group = group_at(&producer_body, position as usize)?;
                let binding = self.binding_at(r#use, position)?;
                let Ok(read) = unnesting::nested_read(
                    group.as_ref(),
                    position,
                    &port_object(&binding.input_port),
                    Some(scan_symbol),
                ) else {
                    return fail("COMPILED_COLLECT_READ");
                };
                let read = Some(CompiledArgument::Nested(read));
                arguments.push((read, Vec::new(), Vec::new(), Vec::new()));
                continue;
            }
            if expression.address.kind == "read" {
                let value = self.scalar(&expression.address, Some(r#use), Some(producer), None)?;
                let value = Some(CompiledArgument::Value(value));
                arguments.push((value, Vec::new(), Vec::new(), Vec::new()));
                continue;
            }
            if expression.address.kind != "aggregate_value" {
                return fail("COMPILED_AGGREGATE_OUTPUT");
            }
            values.push(expression.clone());
            arguments.push(self.aggregate_operands(expression, r#use, producer)?);
        }
        // MySQL writes each operand again in every further SELECT of the grouping sets.
        let sets = compiled_grouping_sets(self.records, &record.address)?;
        let functions = (values.iter())
            .map(|value| text(value.get("function")?).map(str::to_owned))
            .collect::<R<Vec<_>>>()?;
        let selects = pietto_emit::_project::project_sql_emission_grouping_sets::further_selects(
            &self.family,
            &sets,
            &functions,
        );
        let mut again = Vec::new();
        for _ in 0..selects {
            let operands = (values.iter())
                .map(|value| self.aggregate_operands(value, r#use, producer))
                .collect::<R<Vec<_>>>()?;
            again.push(operands);
        }
        Ok((arguments, again))
    }

    /// The operands of one writing of an aggregate.
    fn aggregate_operands(
        &mut self,
        expression: &Record,
        r#use: &Address,
        producer: &Address,
    ) -> R<CompiledAggregateArgument> {
        let children = items(expression.get("arguments")?)?;
        let order_by = items(expression.get("order_by")?)?;
        let first = match children.first() {
            None => None,
            Some(child) => Some(self.scalar(addr(child)?, Some(r#use), Some(producer), None)?),
        };
        let mut rest = Vec::new();
        for child in children.iter().skip(1) {
            rest.push(self.scalar(addr(child)?, Some(r#use), Some(producer), None)?);
        }
        let function = text(expression.get("function")?)?;
        let writings =
            grouping::operand_repeats(&self.family, function, first.as_ref(), rest.first());
        let mut repeats = Vec::new();
        for _ in 0..writings {
            let mut again = Vec::new();
            for child in children {
                again.push(self.scalar(addr(child)?, Some(r#use), Some(producer), None)?);
            }
            let mut again = again.into_iter();
            repeats.extend(again.next().map(|argument| (argument, again.next())));
        }
        let mut orders = Vec::new();
        for order in order_by {
            let order = self.rec(order)?;
            let value = self.scalar(
                addr(order.get("value")?)?,
                Some(r#use),
                Some(producer),
                None,
            )?;
            let nulls = windowing::compiled_nulls(order.get("nulls")?)
                .ok_or(SchemaError::Python("ValueError"))?;
            orders.push((value, text(order.get("direction")?)?.to_owned(), nulls));
        }
        Ok((first.map(CompiledArgument::Value), rest, orders, repeats))
    }

    /// py line 525: one Collect read: the parent column and its lateral over the let's
    /// realized terminal, which a captured let builds here (Phase71 S09).
    fn collect_column(
        &mut self,
        address: &Address,
        port: &Arc<CompiledSQLPort>,
        position: usize,
        r#final: bool,
    ) -> R<Arc<collecting::CollectColumn>> {
        let described = self.block_uses.get(address).copied();
        let reference = self.r(address)?;
        let item = (self.plan.collects.iter())
            .rfind(|c| Arc::ptr_eq(&c.r#ref, &reference))
            .cloned();
        let (Some(described), Some(item)) = (described, item) else {
            return fail("COMPILED_COLLECT_READ");
        };
        let Some((outer_use, outer_producer, outer_symbol)) = self.scopes.last().cloned() else {
            return fail("COMPILED_COLLECT_READ");
        };
        let producer_address = addr(described.get("producer")?)?.clone();
        let body = if self.inline_units.contains(&producer_address) {
            let scope = (
                outer_use,
                outer_producer,
                outer_symbol,
                described.address.clone(),
            );
            self.lateral(&producer_address, scope)?;
            (self.inline_bodies.get(&producer_address).cloned())
                .ok_or(SchemaError::Python("KeyError"))?
        } else if let Some(body) = self.bodies.get(&producer_address) {
            body.clone()
        } else {
            return fail("COMPILED_COLLECT_PRODUCER");
        };
        let target_subject = subject(&self.r(&described.address)?);
        let symbol = SQLSymbol::new(
            0,
            target_subject.r#ref.clone(),
            format!("e{}", described.address.position),
        );
        let target = Arc::new(SQLBlockTarget {
            r#use: OrCompiled::Compiled(target_subject),
            producer: Producer::Unit(body),
            source: None,
            symbol,
        });
        let port_ref: PlanRef = port.r#ref.clone().into();
        collecting::realize_collect(
            &OrCompiled::Compiled(item),
            &target,
            &PortObject::Compiled(port.clone()),
            position as i64,
            r#final,
            port_ref,
        )
        // The emission's own drift detail, e.g. COMPILED_COLLECT_CHILDREN_DRIFT.
        .or_else(|problem| {
            let detail = problem
                .detail
                .strip_prefix("internal_")
                .unwrap_or(&problem.detail);
            fail(&format!("COMPILED_{}", detail.to_uppercase()))
        })
    }

    /// py lines 1180-1289: one output port of a row, window or result record.
    #[allow(clippy::too_many_arguments)]
    fn output(
        &mut self,
        record: &Record,
        position: usize,
        port_address: &Address,
        r#use: &Address,
        producer: &Address,
        r#final: bool,
        scan_symbol: &Arc<SQLSymbol>,
    ) -> R<RowColumn> {
        let port = self.port(port_address)?;
        let port_record = self.rec_at(port_address)?;
        let expression = addr(port_record.get("source")?)?.clone();
        if expression.kind == "operation"
            && (self.rec_at(&expression)?.get("operator")?)
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
        {
            let column = self.collect_column(&expression, &port, position, r#final)?;
            return Ok(RowColumn::Collect(column));
        }
        if matches!(&*record.address.kind, "row" | "window")
            && self.rec_at(&expression)?.address.kind == "read"
            && collection_logical(port_record.get("logical")?)?
        {
            let source = self.rec(self.rec_at(&expression)?.get("port")?)?;
            let source_position = int(source.get("ordinal")?)?;
            let producer_body = self.body_of(producer)?;
            let binding = self.binding_at(r#use, source_position)?;
            let at = usize::try_from(source_position).unwrap_or(usize::MAX);
            let group = group_at(&producer_body, at)?;
            let Ok(read) = unnesting::nested_read(
                group.as_ref(),
                source_position,
                &port_object(&binding.input_port),
                Some(scan_symbol),
            ) else {
                return fail("COMPILED_COLLECT_READ");
            };
            // A carried nested GROUP BY key is no expression.
            let carried = record.address.kind == "row"
                && matches!(record.get("stage")?, Value::Str(s) if s == "projection")
                && producer.kind != "aggregate";
            let expression = if carried {
                Some(self.r(&expression)?.into())
            } else {
                None
            };
            let port = PortObject::Compiled(port);
            return Ok(RowColumn::ResultGroup(collecting::carry_group(
                &read,
                &port,
                position as i64,
                r#final,
                &port,
                expression,
            )));
        }
        // A collected terminal's port names its let's field, and one of keys has their mark; both
        // render as `c<i>`, as every non-final result column does (S09).
        let label = if self.collected.contains(&record.address) || is_key_name(&port.identity.name)
        {
            format!("c{position}")
        } else {
            port.identity.name.clone()
        };
        // A read of a nested group has no scalar realization: Python passes None on in its
        // stage reference, of which the carried column reads only the port and the column.
        let read = self.rec_at(&expression)?;
        let nested = expression.kind == "read"
            && self.fact(&expression)?.realization.is_none()
            && !matches!(text(read.get("role")?)?, "any" | "element" | "capture");
        let (value, reference) = if nested {
            let (port, column, _) = self.stage_read(read, Some(r#use), Some(producer), None)?;
            (None, Some((port, column)))
        } else {
            let value = self.scalar(&expression, Some(r#use), Some(producer), None)?;
            let reference = match &value {
                RowValue::SQLStageReference(v) => Some((v.port.clone(), v.column.clone())),
                _ => None,
            };
            (Some(value), reference)
        };
        let port_ref: PlanRef = port.r#ref.clone().into();
        let port_realization = self.fact(port_address)?.realization.clone();
        let col_symbol = SQLSymbol::new(position as i64, port_ref.clone(), label.clone());
        if let Some((input_port, read)) = reference {
            let mut column = (*read).clone();
            column.position = position as i64;
            column.name = label.clone();
            column.terminal = port_ref;
            column.realization = port_realization;
            column.scope = None;
            return Ok(RowColumn::Carry(Arc::new(RowCarryColumn {
                ordinal: position as i64,
                export: PortObject::Compiled(port.clone()),
                input_port,
                read,
                symbol: col_symbol,
                label,
                column: Arc::new(column),
            })));
        }
        let value = value.expect("only a stage reference has no value");
        let literal = match &value {
            RowValue::SQLAnchor(a) => Some(SQLNullOrSQLAnchorOrSQLUnary::SQLAnchor(a.clone())),
            RowValue::SQLUnary(u) => Some(SQLNullOrSQLAnchorOrSQLUnary::SQLUnary(u.clone())),
            _ => None,
        };
        let mut column = fresh(position as i64, &label, port_ref, port_realization);
        column.literal = literal.map(|value| {
            Arc::new(LiteralOrigin {
                value,
                export: OriginPort::CompiledSQLPort(port.clone()),
                terminal: OriginPort::CompiledSQLPort(port.clone()),
            })
        });
        let expression_ref = self.r(&expression)?;
        Ok(RowColumn::Value(Arc::new(RowValueColumn {
            ordinal: position as i64,
            export: PortObject::Compiled(port),
            projection: Some(OrCompiled::Compiled(subject(&expression_ref))),
            site: None,
            expression: expression_ref.into(),
            value,
            symbol: col_symbol,
            label,
            column: Arc::new(column),
            link: None,
        })))
    }

    /// py lines 1045-1367: a row, aggregate, window or result unit.
    fn build_stage(&mut self, index: i64, record: &'a Record, inline: bool) -> R<()> {
        let producer = addr(record.get("input")?)?.clone();
        let layout = items(record.get("layout")?)?;
        let [name, native_names, alias, r#final, _position] = layout else {
            return py("ValueError");
        };
        let native_names: &[Value] = match native_names {
            Value::Tuple(names) => names,
            _ => &[],
        };
        let r#final = truthy(r#final);
        let alias = text(alias)?;
        let this = Value::Address(record.address.clone());
        let uses = self.records.with("use", "consumer", &this)?;
        let [use_record] = uses.as_slice() else {
            return fail("COMPILED_UNIT_USE");
        };
        let r#use = use_record.address.clone();
        let kind = match record.address.kind.as_str() {
            "row" => stage_kind(text(record.get("stage")?)?)?,
            "aggregate" => ProjectSQLStageKind::Aggregate,
            "window" => ProjectSQLStageKind::Window,
            _ => ProjectSQLStageKind::Projection,
        };
        let block = Arc::new(CompiledBlock {
            r#ref: self.r(&record.address)?,
            kind,
        });
        let symbol = match name {
            Value::None => None,
            name => Some(SQLSymbol::new(index, block.r#ref.clone(), text(name)?)),
        };
        let use_ref = self.r(&r#use)?;
        let scan_symbol = SQLSymbol::new(index, use_ref.clone(), alias);
        let scan = self.scan(record, &producer, &use_ref, &r#use, &block, &scan_symbol)?;
        (self.scopes).push((r#use.clone(), producer.clone(), scan_symbol.clone()));
        let mut columns: Vec<RowColumn> = Vec::new();
        let mut aggregation = None;
        let mut window_stage = None;
        let mut window_columns = IndexMap::new();
        if record.address.kind == "window" {
            let (built, stage) = self.windows(record, &r#use, &producer)?;
            window_columns = built;
            window_stage = Some(stage);
        }
        if record.address.kind == "aggregate" {
            let (arguments, again) =
                self.aggregate_arguments(record, &r#use, &producer, &scan_symbol)?;
            let (built, stage) =
                grouping::build_compiled_stage(self.plan, record, &arguments, &again)?;
            columns.extend(built);
            aggregation = Some(stage);
        } else {
            for (position, port_address) in items(record.get("outputs")?)?.iter().enumerate() {
                let port_address = addr(port_address)?;
                let output = match window_columns.get(port_address) {
                    Some(output) => RowColumn::Window(output.clone()),
                    None => self.output(
                        record,
                        position,
                        port_address,
                        &r#use,
                        &producer,
                        r#final,
                        &scan_symbol,
                    )?,
                };
                columns.push(output);
            }
        }
        let terminals: Vec<PortObject> = (columns.iter())
            .map(|c| PortObject::Column(c.column().clone()))
            .collect();
        let predicate = match record.address.kind.as_str() {
            "row" => match record.get("predicate")? {
                Value::None => None,
                value => {
                    let at = addr(value)?.clone();
                    let reference = self.r(&at)?;
                    let value = self.scalar(&at, Some(&r#use), Some(&producer), None)?;
                    Some(Arc::new(RowPredicate {
                        original: OrCompiled::Compiled(subject(&reference)),
                        expression: reference.into(),
                        value,
                        guard_copy: false,
                    }))
                }
            },
            _ => None,
        };
        let cte_columns = if native_names.is_empty() {
            Vec::new()
        } else {
            if native_names.len() != columns.len() {
                return py("ValueError");
            }
            (columns.iter().zip(native_names).enumerate())
                .map(|(i, (c, name))| Ok(SQLSymbol::new(i as i64, export_ref(c), text(name)?)))
                .collect::<R<_>>()?
        };
        let definition = self.scope_definition(record)?;
        let body = if record.address.kind == "result" {
            let produced = if inline {
                &self.inline_bodies
            } else {
                &self.bodies
            };
            let Some(producer_body) = produced.get(&producer).cloned() else {
                return fail("COMPILED_RESULT_PRODUCER");
            };
            let mut order_reads = Vec::new();
            for order in items(record.get("ordering")?)? {
                let read = items(order)?
                    .first()
                    .ok_or(SchemaError::Python("ValueError"))?;
                order_reads.push(self.read_column(addr(read)?, &r#use, &producer)?);
            }
            let limit = record.get("limit_literal")?;
            let limit_read = match limit.address().filter(|a| a.kind == "parameter_read") {
                None => None,
                Some(read) => match self.scalar(read, Some(&r#use), Some(&producer), None)? {
                    RowValue::SQLParameterRead(read) => Some(read),
                    _ => return py("TypeError"),
                },
            };
            let Unit::Row(producer_row) = &producer_body else {
                // shortcut: a result reads its projection's row body.
                return py("TypeError");
            };
            let written = self.result_subjects.get(&record.address);
            let (body, extra_subjects) = build_compiled_result_body(
                self.request(),
                &definition,
                record,
                index,
                producer_row,
                &columns,
                &scan_symbol,
                symbol,
                cte_columns,
                &order_reads,
                limit_read,
                written.map_or(&[], Vec::as_slice),
            )?;
            self.subject_records.extend(extra_subjects.iter().cloned());
            (self.result_subjects).insert(record.address.clone(), extra_subjects);
            Unit::Result(Arc::new(self.nested_result(
                body,
                record,
                &producer_body,
            )?))
        } else {
            let laterals = (columns.iter())
                .filter_map(|c| match c {
                    RowColumn::Collect(c) => Some(c.lateral.clone()),
                    _ => None,
                })
                .collect();
            Unit::Row(Arc::new(RowBody {
                definition,
                block: OrCompiled::Compiled(block),
                index,
                scan,
                columns: columns.clone(),
                terminals,
                predicate,
                r#final,
                symbol,
                cte_columns,
                aggregation,
                window: window_stage,
                laterals,
                apart: None,
            }))
        };
        self.scopes.pop();
        if inline {
            self.inline_bodies.insert(record.address.clone(), body);
        } else {
            self.bodies.insert(record.address.clone(), body);
        }
        let published = (columns.iter().enumerate())
            .map(|(i, c)| {
                let mut column = (**c.column()).clone();
                column.position = i as i64;
                column.name = match native_names.get(i) {
                    Some(name) => text(name)?.to_owned(),
                    None if native_names.is_empty() => label(c).to_owned(),
                    None => return py("IndexError"),
                };
                Ok(Some(Arc::new(column)))
            })
            .collect::<R<_>>()?;
        (self.columns_by_ref).insert(record.address.clone(), published);
        Ok(())
    }

    /// py line 1369: a result unit as a Collect needs it (Phase71 S09): a collected terminal
    /// without DISTINCT carries its ordinal, and a parent's result carries each nested group
    /// of its projection whole.
    fn nested_result(
        &self,
        body: RowResultBody,
        record: &Record,
        projection: &Unit,
    ) -> R<RowResultBody> {
        let mut body = body;
        if self.collected.contains(&record.address) && body.distinct.is_none() {
            body.ordinal = collecting::ordinal_terminal(&body);
        }
        let outputs = items(record.get("outputs")?)?;
        if outputs.len() != body.columns.len() {
            return py("ValueError");
        }
        let mut columns = Vec::new();
        for (column, address) in body.columns.iter().zip(outputs) {
            let source = self.rec(self.rec(address)?.get("source")?)?;
            let index = int(self.rec(source.get("port")?)?.get("ordinal")?)?;
            let group = group_at(projection, usize::try_from(index).unwrap_or(usize::MAX))?;
            let origin = group.as_ref().and_then(collecting::original_group);
            let (Some(group), Some(origin)) = (group, origin) else {
                columns.push(column.clone());
                continue;
            };
            let ResultColumnOrResultGroupColumn::ResultColumn(column) = column else {
                // shortcut: the result body builder writes plain result columns only.
                return py("TypeError");
            };
            let names = collecting::field_names(&origin.lateral);
            let position = column.ordinal;
            let labels: Vec<String> = std::iter::once(column.label.clone())
                .chain((0..names.len()).map(|j| {
                    if body.r#final {
                        names[j].clone()
                    } else {
                        format!("c{position}_{j}")
                    }
                }))
                .collect();
            if group.carriers().len() != labels.len() {
                return py("ValueError");
            }
            let carriers = (group.carriers().iter().zip(labels).enumerate())
                .map(|(carrier_index, ((_, stage, subject), label))| {
                    let subject = if carrier_index == 0 {
                        column.export.plan_ref()
                    } else {
                        subject.clone()
                    };
                    (stage.clone(), label, subject)
                })
                .collect();
            columns.push(ResultColumnOrResultGroupColumn::ResultGroupColumn(
                Arc::new(ResultGroupColumn {
                    ordinal: position,
                    export: column.export.clone(),
                    projection_port: column.projection_port.clone(),
                    read: column.read.clone(),
                    output: column.output.clone(),
                    stages: column.stages.clone(),
                    symbol: column.symbol.clone(),
                    label: column.label.clone(),
                    column: column.column.clone(),
                    group: Some(origin),
                    carriers,
                    expression: None,
                }),
            ));
        }
        body.columns = columns;
        Ok(body)
    }
}
