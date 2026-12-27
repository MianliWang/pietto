//! Mirror of `pietto._project.project_result_output` (`src/pietto/_project/project_result_output.py`, 504 lines; Pietto 191f0eed).
//!
//! Exact public outputs of a verified complete emission, without source fiction. The objects
//! above this crate (exec's execution binding and guard preparation) are held by identity as
//! [`Upward`] and reached through the port each of them names (`ExecutionChecks`). A compiled
//! artifact is inspected through pietto-compiled's `verify_compiled_emission`.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::Ast;
use pietto_compiled::ports::CompiledEmissionCheckImpl;
use pietto_emit::_project::project_scalar_meaning::{ScalarMeaningBundle, ScalarMeaningError};
use pietto_emit::_project::project_sql_emission::{
    CompiledEmissionArtifactBase, EmissionArtifactBase,
};
use pietto_emit::_project::project_sql_emission_aggregation::StageKey;
use pietto_emit::_project::project_sql_emission_ast::{
    Producer, RowColumn, SQLSelect, SQLSymbol, Scan, Unit, inline_body, inline_chain,
    statement_units,
};
use pietto_emit::_project::project_sql_emission_contract::{BoundField, BoundSource};
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::project_sql_emission_inspection::{
    EmissionInspection, InspectionArtifact, InspectionColumn, InspectionRequest,
    inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::_project::project_sql_emission_nested::CollectColumn;
use pietto_emit::_project::project_sql_emission_results::PortObject;
use pietto_emit::_project::project_sql_emission_rows::{
    PlanRef, Realization, RowValue, StageColumn, constant_realization, field_realization,
};
use pietto_emit::py::{
    ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification,
    ResultColumnOrResultGroupColumn as R, SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as Constant;
use pietto_project_base::_project::project_verification_scope::{Proven, entry};

use crate::_project::project_result_binding::py_dict_eq;
use crate::_project::project_result_contract::{
    PiettoResultContract, Port, Raise, ResultField, Shape, build_result_contract, fail,
    scalar_fields, verify_result_contract,
};

/// py: `_project/project_result_output.py:47` (the one PostgreSQL carrier of a collected field
/// (S02): a count, then one array per child field in child order, all aligned by the child
/// sequence)
pub const PG_COLUMN_ARRAYS_V1: &str = "pg_column_arrays_v1";

/// An object of a crate above this one (exec's execution binding, guard preparation or
/// projection), compared by identity; it names the port its crate implements.
pub type Upward = Arc<dyn crate::ports::UpwardObject>;

/// `a is b` of two optional upward objects.
pub fn same_upward(a: Option<&Upward>, b: Option<&Upward>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
        _ => false,
    }
}

/// One unit of the selected statement: a SELECT (the statement or a CTE body) or a generated
/// body.
#[derive(Clone)]
pub enum OutputUnit {
    Select(Arc<SQLSelect>),
    Unit(Unit),
}
impl OutputUnit {
    /// Python `is`.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Select(a), Self::Select(b)) => Arc::ptr_eq(a, b),
            (Self::Unit(a), Self::Unit(b)) => a == b,
            _ => false,
        }
    }
}

/// py: `_project/project_result_output.py:51`
pub struct OutputColumn {
    pub original: InspectionColumn,
    pub field: Arc<ResultField>,
    pub ordinal: i64,
    pub label: String,
    /// `original.export` when it is either plan's port; None for any other object (never
    /// `leaf.port`).
    pub export: Option<Port>,
    pub terminal: OutputUnit,
    /// None only for a collected child whose stage column has no realization (refused by
    /// `verify_output`).
    pub realization: Option<Arc<Realization>>,
    pub source_field: Option<Arc<BoundField>>,
}

/// py: `_project/project_result_output.py:63`
/// One collected field and its carrier descriptor, never a scalar output. `original` is the
/// statement's Collect column (or the result body's carried group of it); the statement returns
/// `aliases`: the count, then one array per child in child order; `children` are the collected
/// terminal's own outputs, one per child leaf of `field`.
pub struct NestedOutputColumn {
    pub original: InspectionColumn,
    pub field: Arc<ResultField>,
    pub ordinal: i64,
    pub label: String,
    pub export: Option<Port>,
    pub terminal: OutputUnit,
    pub carrier: String,
    pub aliases: Vec<String>,
    pub children: Vec<Arc<OutputColumn>>,
}

/// `OutputColumn | NestedOutputColumn`: one column of a general output.
#[derive(Clone)]
pub enum Column {
    Output(Arc<OutputColumn>),
    Nested(Arc<NestedOutputColumn>),
}

/// py: `_project/project_result_output.py:84`
pub struct GeneralOutput {
    pub artifact: InspectionArtifact,
    pub contract: Arc<PiettoResultContract>,
    pub binding: Option<Upward>,
    pub units: Vec<OutputUnit>,
    /// An `OutputColumn` per field, a `NestedOutputColumn` for a collected one.
    pub columns: Vec<Column>,
    pub guarded: Option<Upward>,
    /// It passed the complete check beside its own artifact, contract and binding.
    pub proven: Proven,
}

macro_rules! identity_debug {
    ($($t:ident),*) => {$(
        impl PartialEq for $t {
            /// Python identity (`eq=False`).
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $t {}
        impl std::hash::Hash for $t {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )*};
}
identity_debug!(OutputColumn, NestedOutputColumn, GeneralOutput);

/// py: `_project/project_result_output.py:95`
pub fn prepare_output(
    artifact: &InspectionArtifact,
    binding: Option<Upward>,
) -> Result<Arc<GeneralOutput>, Raise> {
    entry(|| _prepare_output(artifact, binding, None))
}

fn attribute(name: &str) -> Raise {
    Raise::Other(Raised::new("AttributeError", name))
}

/// The exact artifact's own fields (`artifact.request`, `.ast`, the project arena).
#[derive(Clone, Copy)]
pub(crate) enum Base<'a> {
    Project(&'a EmissionArtifactBase),
    Compiled(&'a Arc<CompiledEmissionArtifactBase>),
}

/// The arena a compiled root's contract reads: none (its evidence has no field definition).
static NO_ARENA: std::sync::LazyLock<Ast> = std::sync::LazyLock::new(Ast::default);

impl<'a> Base<'a> {
    /// The project artifact's arena.
    pub(crate) fn arena(self) -> &'a Ast {
        match self {
            Self::Project(base) => &base.arena,
            Self::Compiled(_) => &NO_ARENA,
        }
    }
    /// `artifact.request`.
    pub(crate) fn request(self) -> InspectionRequest {
        match self {
            Self::Project(base) => InspectionRequest::Project(base.request.clone()),
            Self::Compiled(base) => InspectionRequest::Compiled(base.request.clone()),
        }
    }
    /// `artifact.ast`.
    pub(crate) fn query(self) -> Q {
        match self {
            Self::Project(base) => base.ast.clone(),
            Self::Compiled(base) => Q::CompiledSQLQuery(base.ast.clone()),
        }
    }
    /// `artifact.request.family`.
    pub(crate) fn family(self) -> &'a str {
        match self {
            Self::Project(base) => &base.request.family,
            Self::Compiled(base) => &base.request.family,
        }
    }
    /// `artifact.request.sources`.
    pub(crate) fn sources(self) -> &'a [Arc<BoundSource>] {
        match self {
            Self::Project(base) => &base.request.sources,
            Self::Compiled(base) => &base.request.sources,
        }
    }
}

/// The artifact's own fields (a project subclass without them is refused).
pub(crate) fn base_of(artifact: &InspectionArtifact) -> Result<Base<'_>, Raise> {
    match artifact {
        InspectionArtifact::Project(project) => project
            .fields()
            .map(Base::Project)
            .ok_or_else(|| attribute("an artifact without the base fields")),
        InspectionArtifact::Compiled(compiled) => Ok(Base::Compiled(compiled)),
    }
}

/// `inspect_project_sql_emission(artifact, artifact.request)` (its refusals are ValueErrors; a
/// missing association is a KeyError).
pub(crate) fn inspect(artifact: &InspectionArtifact) -> Result<EmissionInspection, Raise> {
    let request = base_of(artifact)?.request();
    inspect_project_sql_emission(artifact, &request, &CompiledEmissionCheckImpl).map_err(
        |message| {
            let class = if message.starts_with("KeyError") {
                "KeyError"
            } else {
                "ValueError"
            };
            Raise::Other(Raised::new(class, &message))
        },
    )
}

/// py: `_project/project_result_output.py:99`
/// The view's `request` and `columns` (a pending view is structural correspondence only).
pub fn _inspect_output(
    artifact: &InspectionArtifact,
    guarded: Option<&Upward>,
) -> Result<(InspectionRequest, Vec<InspectionColumn>), Raise> {
    match guarded {
        None => inspect(artifact).map(|view| (view.request, view.columns)),
        Some(guarded) => (guarded.checks())
            .inspect_pending(guarded, artifact)
            .map_err(Raise::Other),
    }
}

/// `request.verification` and `request.scalar_meaning` of an inspection.
pub(crate) fn request_facts(
    request: &InspectionRequest,
) -> (Verification, Option<Arc<ScalarMeaningBundle>>) {
    match request {
        InspectionRequest::Project(request) => (
            Verification::ProjectSQLPlanVerification(request.verification.clone()),
            request.scalar_meaning.clone(),
        ),
        InspectionRequest::Compiled(request) => (
            Verification::CompiledSQLPlanVerification(request.verification.clone()),
            request.scalar_meaning.clone(),
        ),
    }
}

/// The statement's units: a SELECT's CTE bodies then itself, or the generated bodies.
fn units_of(arena: &Ast, ast: &Q) -> Vec<OutputUnit> {
    match ast {
        Q::SQLSelect(select) => {
            let select = SQLSelect::written(select);
            (select.ctes.iter().map(|cte| &cte.body))
                .chain([select])
                .map(|body| OutputUnit::Select(body.clone()))
                .collect()
        }
        other => statement_units(arena, other)
            .iter()
            .cloned()
            .map(OutputUnit::Unit)
            .collect(),
    }
}

/// `zip(a, b, strict=True)` past the shorter one: ValueError when the lengths differ.
pub(crate) fn strict(a: usize, b: usize) -> Result<(), Raise> {
    if a == b {
        Ok(())
    } else {
        Err(Raise::Other(Raised::new(
            "ValueError",
            "zip() arguments have different lengths",
        )))
    }
}

/// py: `_project/project_result_output.py:107`
pub fn _prepare_output(
    artifact: &InspectionArtifact,
    binding: Option<Upward>,
    guarded: Option<Upward>,
) -> Result<Arc<GeneralOutput>, Raise> {
    // A pending output is structural correspondence, never SQL execution permission.
    let (request, view_columns) = _inspect_output(artifact, guarded.as_ref())?;
    let base = base_of(artifact)?;
    let ast: &Ast = base.arena();
    let (checked, meaning) = request_facts(&request);
    let contract = build_result_contract(ast, &checked, meaning.as_ref())?;
    let units = units_of(ast, &base.query());
    if guarded.is_some() {
        scalar_fields(&contract)?;
    }
    let family = base.family();
    let terminal = units.last().expect("a statement has a unit");
    let mut columns = Vec::new();
    for (original, leaf) in view_columns.iter().zip(&contract.shape.fields) {
        if let Shape::Nested(_) = leaf.shape {
            columns.push(Column::Nested(Arc::new(_nested_column(
                original, leaf, terminal,
            )?)));
            continue;
        }
        let (realized, source) = match original {
            InspectionColumn::Select(C::SQLColumn(column)) => (
                field_realization(&column.source_field),
                Some(column.source_field.clone()),
            ),
            InspectionColumn::Select(C::SQLLiteralColumn(column)) => {
                // A named literal reads its retained producer's actual value.
                let value = column.value.as_ref().unwrap_or(&column.origin.value);
                (
                    Some(constant_realization(ast, &row_value(value), family)?),
                    None,
                )
            }
            other => {
                let column = column_of(other)?;
                (column.realization.clone(), column.field.clone())
            }
        };
        if realized.is_none() {
            return fail("OUTPUT_REALIZATION");
        }
        columns.push(Column::Output(Arc::new(OutputColumn {
            original: original.clone(),
            field: leaf.clone(),
            ordinal: ordinal_of(original)?,
            label: label_of(original)?.to_owned(),
            export: export_of(original)?,
            terminal: terminal.clone(),
            realization: realized.map(|realized| enums::shown(&realized, family)),
            source_field: source,
        })));
    }
    strict(view_columns.len(), contract.shape.fields.len())?;
    // A Timestamp or UUID value carries its meaning only from a source field or, for a
    // Timestamp, from the statement clock of `now()`; a program with no such field builds its
    // contract without refusing one.
    for column in &columns {
        let leaves: Vec<&Arc<OutputColumn>> = match column {
            Column::Output(c) => vec![c],
            Column::Nested(c) => c.children.iter().collect(),
        };
        for c in leaves {
            let tag = &c
                .realization
                .as_ref()
                .ok_or_else(|| attribute("'NoneType' object has no attribute 'tag'"))?
                .tag;
            if (tag == "Timestamp" || tag == "UUID") && c.field.meaning.is_none() {
                return Err(ScalarMeaningError::new("MEANING_OUTPUT").into());
            }
        }
    }
    let output = Arc::new(GeneralOutput {
        artifact: artifact.clone(),
        contract: contract.clone(),
        binding: binding.clone(),
        units,
        columns,
        guarded,
        proven: Default::default(),
    });
    verify_output(&output, artifact, &contract, binding.as_ref())?;
    Ok(output)
}

/// The row value of a retained literal.
fn row_value(value: &Constant) -> RowValue {
    match value {
        Constant::SQLNull(node) => RowValue::SQLNull(node.clone()),
        Constant::SQLAnchor(node) => RowValue::SQLAnchor(node.clone()),
        Constant::SQLUnary(node) => RowValue::SQLUnary(node.clone()),
    }
}

/// `original.ordinal`.
pub(crate) fn ordinal_of(column: &InspectionColumn) -> Result<i64, Raise> {
    use InspectionColumn as I;
    Ok(match column {
        I::Select(C::SQLColumn(c)) => c.ordinal,
        I::Select(C::SQLLiteralColumn(c)) => c.ordinal,
        I::Row(row) => match row {
            RowColumn::Carry(c) => c.ordinal,
            RowColumn::Value(c) => c.ordinal,
            RowColumn::AggregateKey(c) => c.ordinal,
            RowColumn::AggregateProjection(c) => c.ordinal,
            RowColumn::AggregateValue(c) => c.ordinal,
            RowColumn::Window(c) => c.ordinal,
            RowColumn::WindowProjection(c) => c.ordinal,
            RowColumn::Collect(c) => c.ordinal,
            RowColumn::ResultGroup(c) => c.ordinal,
        },
        I::Result(R::ResultColumn(c)) => c.ordinal,
        I::Result(R::ResultGroupColumn(c)) | I::Join(JoinOutput::Group(c)) => c.ordinal,
        I::Join(JoinOutput::Column(_)) => {
            return Err(attribute("'JoinColumn' object has no attribute 'ordinal'"));
        }
        I::Join(JoinOutput::Withheld(_)) => {
            return Err(attribute(
                "'WithheldPort' object has no attribute 'ordinal'",
            ));
        }
        I::Set(c) => c.ordinal,
        I::Values(c) => c.ordinal,
    })
}

/// `original.label`.
pub fn label_of(column: &InspectionColumn) -> Result<&str, Raise> {
    use InspectionColumn as I;
    Ok(match column {
        I::Select(C::SQLColumn(c)) => &c.label,
        I::Select(C::SQLLiteralColumn(c)) => &c.label,
        I::Row(row) => match row {
            RowColumn::Carry(c) => &c.label,
            RowColumn::Value(c) => &c.label,
            RowColumn::AggregateKey(c) => &c.label,
            RowColumn::AggregateProjection(c) => &c.label,
            RowColumn::AggregateValue(c) => &c.label,
            RowColumn::Window(c) => &c.label,
            RowColumn::WindowProjection(c) => &c.label,
            RowColumn::Collect(c) => &c.label,
            RowColumn::ResultGroup(c) => &c.label,
        },
        I::Result(R::ResultColumn(c)) => &c.label,
        I::Result(R::ResultGroupColumn(c)) | I::Join(JoinOutput::Group(c)) => &c.label,
        I::Join(JoinOutput::Column(c)) => &c.label,
        I::Join(JoinOutput::Withheld(_)) => {
            return Err(attribute("'WithheldPort' object has no attribute 'label'"));
        }
        I::Set(c) => &c.label,
        I::Values(c) => &c.label,
    })
}

fn port(object: &PortObject) -> Option<Port> {
    match object {
        PortObject::Port(port) => Some(Port::Project(port.clone())),
        PortObject::Compiled(port) => Some(Port::Compiled(port.clone())),
        _ => None,
    }
}

/// `original.export` as either plan's port (None: another object, which is never a leaf's
/// port).
pub fn export_of(column: &InspectionColumn) -> Result<Option<Port>, Raise> {
    use InspectionColumn as I;
    Ok(match column {
        I::Select(C::SQLColumn(c)) => Some(Port::Project(c.export.clone())),
        I::Select(C::SQLLiteralColumn(c)) => Some(Port::Project(c.export.clone())),
        I::Row(row) => match row {
            RowColumn::Carry(c) => port(&c.export),
            RowColumn::Value(c) => port(&c.export),
            // A stage port is never a project port.
            RowColumn::AggregateKey(_) | RowColumn::AggregateValue(_) | RowColumn::Window(_) => {
                None
            }
            RowColumn::AggregateProjection(c) => Some(Port::Project(c.export.clone())),
            RowColumn::WindowProjection(c) => Some(Port::Project(c.export.clone())),
            RowColumn::Collect(c) => port(&c.export),
            RowColumn::ResultGroup(c) => port(&c.export),
        },
        I::Result(R::ResultColumn(c)) => port(&c.export),
        I::Result(R::ResultGroupColumn(c)) | I::Join(JoinOutput::Group(c)) => port(&c.export),
        I::Join(JoinOutput::Column(_)) => {
            return Err(attribute("'JoinColumn' object has no attribute 'export'"));
        }
        I::Join(JoinOutput::Withheld(_)) => {
            return Err(attribute("'WithheldPort' object has no attribute 'export'"));
        }
        I::Set(c) => Some(c.export.clone()),
        I::Values(c) => Some(c.export.clone()),
    })
}

/// `original.column`: the stage column an output publishes.
pub fn column_of(column: &InspectionColumn) -> Result<&Arc<StageColumn>, Raise> {
    use InspectionColumn as I;
    Ok(match column {
        I::Select(_) => {
            return Err(attribute("'SQLColumn' object has no attribute 'column'"));
        }
        I::Row(row) => row.column(),
        I::Result(R::ResultColumn(c)) => &c.column,
        I::Result(R::ResultGroupColumn(c)) | I::Join(JoinOutput::Group(c)) => &c.column,
        I::Join(JoinOutput::Column(c)) => &c.column,
        I::Join(JoinOutput::Withheld(_)) => {
            return Err(attribute("'WithheldPort' object has no attribute 'column'"));
        }
        I::Set(c) => &c.column,
        I::Values(c) => &c.column,
    })
}

/// `original.carriers` of a group-carrying column.
fn carriers_of(column: &InspectionColumn) -> Result<&[(String, String, PlanRef)], Raise> {
    use InspectionColumn as I;
    match column {
        I::Row(RowColumn::Collect(c)) => Ok(&c.carriers),
        I::Row(RowColumn::ResultGroup(c))
        | I::Result(R::ResultGroupColumn(c))
        | I::Join(JoinOutput::Group(c)) => Ok(&c.carriers),
        _ => Err(attribute("object has no attribute 'carriers'")),
    }
}

/// Python `a is b` on two inspection columns.
pub(crate) fn same_column(a: &InspectionColumn, b: &InspectionColumn) -> bool {
    use InspectionColumn as I;
    match (a, b) {
        (I::Select(C::SQLColumn(a)), I::Select(C::SQLColumn(b))) => Arc::ptr_eq(a, b),
        (I::Select(C::SQLLiteralColumn(a)), I::Select(C::SQLLiteralColumn(b))) => Arc::ptr_eq(a, b),
        (I::Row(a), I::Row(b)) => a == b,
        (I::Result(R::ResultColumn(a)), I::Result(R::ResultColumn(b))) => Arc::ptr_eq(a, b),
        (
            I::Result(R::ResultGroupColumn(a)) | I::Join(JoinOutput::Group(a)),
            I::Result(R::ResultGroupColumn(b)) | I::Join(JoinOutput::Group(b)),
        ) => Arc::ptr_eq(a, b),
        (I::Join(JoinOutput::Column(a)), I::Join(JoinOutput::Column(b))) => Arc::ptr_eq(a, b),
        (I::Join(JoinOutput::Withheld(a)), I::Join(JoinOutput::Withheld(b))) => Arc::ptr_eq(a, b),
        (I::Set(a), I::Set(b)) => Arc::ptr_eq(a, b),
        (I::Values(a), I::Values(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `a is b` on two optional objects.
pub(crate) fn same_option<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `port.ref` of either plan's port.
fn port_ref(port: &Port) -> PlanRef {
    match port {
        Port::Project(port) => port.r#ref.clone().into(),
        Port::Compiled(port) => port.r#ref.clone().into(),
    }
}

/// `export is port`.
pub(crate) fn is_port(export: &Option<Port>, port: &Port) -> bool {
    export.as_ref() == Some(port)
}

/// py: `_project/project_result_output.py:174`
/// The Collect column a final statement column carries, or None.
pub fn _group(original: &InspectionColumn) -> Option<Arc<CollectColumn>> {
    use InspectionColumn as I;
    match original {
        I::Row(RowColumn::Collect(c)) => Some(c.clone()),
        I::Row(RowColumn::ResultGroup(g))
        | I::Result(R::ResultGroupColumn(g))
        | I::Join(JoinOutput::Group(g)) => g.group.clone(),
        _ => None,
    }
}

/// `body.columns` of a collected terminal (its producer).
pub fn producer_columns(producer: &Producer) -> Result<(Unit, Vec<InspectionColumn>), Raise> {
    let Producer::Unit(unit) = producer else {
        // shortcut: a source or Unnest producer's columns are not read here; the emission
        // verifier never retains one as a Collect target. Upgrade if one ever reaches it.
        return Err(attribute("a collected terminal that is not a body"));
    };
    let columns = match unit {
        Unit::Row(u) => u
            .columns
            .iter()
            .cloned()
            .map(InspectionColumn::Row)
            .collect(),
        Unit::Result(u) => u
            .columns
            .iter()
            .cloned()
            .map(InspectionColumn::Result)
            .collect(),
        Unit::Join(u) => u
            .columns
            .iter()
            .cloned()
            .map(InspectionColumn::Join)
            .collect(),
        Unit::Set(u) => u
            .columns
            .iter()
            .cloned()
            .map(InspectionColumn::Set)
            .collect(),
        Unit::Values(u) => u
            .columns
            .iter()
            .cloned()
            .map(InspectionColumn::Values)
            .collect(),
    };
    Ok((unit.clone(), columns))
}

fn nested_fields(leaf: &ResultField) -> &[Arc<ResultField>] {
    match &leaf.shape {
        Shape::Nested(shape) => &shape.fields,
        Shape::Scalar(_) => &[],
    }
}

/// py: `_project/project_result_output.py:179`
pub fn _nested_column(
    original: &InspectionColumn,
    leaf: &Arc<ResultField>,
    terminal: &OutputUnit,
) -> Result<NestedOutputColumn, Raise> {
    let Some(group) = _group(original) else {
        return fail("OUTPUT_COLUMNS");
    };
    let (body, columns) = producer_columns(&group.lateral.target.producer)?;
    let leaves = nested_fields(leaf);
    if columns.len() != leaves.len() {
        return fail("OUTPUT_CARRIER");
    }
    let ordinal = ordinal_of(original)?;
    let label = label_of(original)?.to_owned();
    let export = export_of(original)?;
    let aliases = carriers_of(original)?
        .iter()
        .map(|carrier| carrier.1.clone())
        .collect();
    let mut children = Vec::new();
    for (k, (column, child)) in columns.iter().zip(leaves).enumerate() {
        let export = export_of(column)?;
        let stage = column_of(column)?;
        children.push(Arc::new(OutputColumn {
            original: column.clone(),
            field: child.clone(),
            ordinal: k as i64,
            label: child.label.clone(),
            export,
            terminal: OutputUnit::Unit(body.clone()),
            realization: stage.realization.clone(),
            source_field: stage.field.clone(),
        }));
    }
    Ok(NestedOutputColumn {
        original: original.clone(),
        field: leaf.clone(),
        ordinal,
        label,
        export,
        terminal: terminal.clone(),
        carrier: PG_COLUMN_ARRAYS_V1.to_owned(),
        aliases,
        children,
    })
}

/// py: `_project/project_result_output.py:214`
pub fn verify_output(
    output: &GeneralOutput,
    artifact: &InspectionArtifact,
    contract: &Arc<PiettoResultContract>,
    binding: Option<&Upward>,
) -> Result<Vec<Column>, Raise> {
    if !same_artifact(&output.artifact, artifact)
        || !Arc::ptr_eq(&output.contract, contract)
        || !same_upward(output.binding.as_ref(), binding)
    {
        return fail("OUTPUT_ROOT");
    }
    (output.proven).once("project_result_output._verify_output", || {
        entry(|| _verify_output(output))
    })?;
    Ok(output.columns.clone())
}

/// Python `a is b` on two runtime artifacts.
pub(crate) fn same_artifact(a: &InspectionArtifact, b: &InspectionArtifact) -> bool {
    match (a, b) {
        (InspectionArtifact::Project(a), InspectionArtifact::Project(b)) => {
            std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
        }
        (InspectionArtifact::Compiled(a), InspectionArtifact::Compiled(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

fn _verify_output(output: &GeneralOutput) -> Result<(), Raise> {
    let (artifact, contract) = (&output.artifact, &output.contract);
    if output.guarded.is_some() {
        // A guarded program reads scalar leaves only until S12/S20 open it.
        scalar_fields(contract)?;
    }
    if let Some(binding) = &output.binding {
        let own = (binding.checks())
            .verify_binding(binding, artifact, output.guarded.as_ref())
            .map_err(Raise::Other)?;
        if !own {
            return fail("OUTPUT_BINDING");
        }
    }
    // This upstream verifier independently re-derives all concrete realizations, including
    // hidden computations and both complete SEMI/ANTI input terminals.
    let (request, view_columns) = _inspect_output(artifact, output.guarded.as_ref())?;
    let base = base_of(artifact)?;
    let ast: &Ast = base.arena();
    let (checked, meaning) = request_facts(&request);
    verify_result_contract(ast, contract, &checked)?;
    if !same_option(&contract.scalar_meaning, &meaning) {
        return fail("OUTPUT_MEANING");
    }
    let leaves = &contract.shape.fields;
    let expected_units = units_of(ast, &base.query());
    if output.units.len() != expected_units.len()
        || output
            .units
            .iter()
            .zip(&expected_units)
            .any(|(a, b)| !a.same(b))
        || output.columns.len() != leaves.len()
        || view_columns.len() != output.columns.len()
    {
        return fail("OUTPUT_INVENTORY");
    }
    let family = base.family();
    let last = expected_units.last().expect("a statement has a unit");
    for (ordinal, ((supplied, original), leaf)) in output
        .columns
        .iter()
        .zip(&view_columns)
        .zip(leaves)
        .enumerate()
    {
        let ordinal = ordinal as i64;
        let (s_original, s_field, s_export, s_ordinal, s_label, s_terminal) =
            match (supplied, &leaf.shape) {
                (Column::Nested(c), Shape::Nested(_)) => (
                    &c.original,
                    &c.field,
                    &c.export,
                    c.ordinal,
                    &c.label,
                    &c.terminal,
                ),
                (Column::Output(c), Shape::Scalar(_)) => (
                    &c.original,
                    &c.field,
                    &c.export,
                    c.ordinal,
                    &c.label,
                    &c.terminal,
                ),
                _ => return fail("OUTPUT_COLUMNS"),
            };
        if !same_column(s_original, original)
            || !Arc::ptr_eq(s_field, leaf)
            || !is_port(s_export, &leaf.port)
            || !is_port(&export_of(original)?, &leaf.port)
            || s_ordinal != ordinal
            || ordinal_of(original)? != ordinal
            || *s_label != leaf.label
            || label_of(original)? != leaf.label
            || !s_terminal.same(last)
        {
            return fail("OUTPUT_COLUMNS");
        }
        let supplied = match supplied {
            Column::Nested(nested) => {
                _verify_nested(nested, original, leaf, family)?;
                continue;
            }
            Column::Output(supplied) => supplied,
        };
        use InspectionColumn as I;
        let (expected, source) = match original {
            I::Select(C::SQLColumn(column)) => (
                field_realization(&column.source_field),
                Some(column.source_field.clone()),
            ),
            I::Select(C::SQLLiteralColumn(column)) => {
                let value = column.value.as_ref().unwrap_or(&column.origin.value);
                (
                    Some(constant_realization(ast, &row_value(value), family)?),
                    None,
                )
            }
            I::Row(
                RowColumn::Value(_)
                | RowColumn::Carry(_)
                | RowColumn::AggregateProjection(_)
                | RowColumn::WindowProjection(_),
            )
            | I::Result(R::ResultColumn(_))
            | I::Set(_)
            | I::Values(_) => {
                let column = column_of(original)?;
                let real = &column.realization;
                let label = real.as_deref().is_some_and(|real| real.tag == enums::TAG);
                if !label && !same_option(&supplied.realization, real) {
                    return fail("OUTPUT_REALIZATION");
                }
                (real.clone(), column.field.clone())
            }
            _ => return fail("OUTPUT_COLUMNS"),
        };
        let (Some(real), Some(expected)) = (&supplied.realization, &expected) else {
            return fail("OUTPUT_REALIZATION");
        };
        let expected = enums::shown(expected, family);
        if real.tag != expected.tag
            || !py_dict_eq(&real.storage, &expected.storage)
            || !py_dict_eq(&real.domain, &expected.domain)
            || real.nullable != expected.nullable
            || !same_option(&supplied.source_field, &source)
        {
            return fail("OUTPUT_REALIZATION");
        }
    }
    Ok(())
}

/// py: `_project/project_result_output.py:321`
/// The carrier descriptor of one collected field, re-derived from the statement's own Collect
/// column and its collected terminal.
pub fn _verify_nested(
    supplied: &NestedOutputColumn,
    original: &InspectionColumn,
    leaf: &ResultField,
    family: &str,
) -> Result<(), Raise> {
    let Shape::Nested(shape) = &leaf.shape else {
        unreachable!("verify_output passes a collected leaf")
    };
    let group = match _group(original) {
        Some(group) if group.collect == shape.collect => group,
        _ => return fail("OUTPUT_COLUMNS"),
    };
    let leaves = &shape.fields;
    let carriers = carriers_of(original)?;
    let children = group.collect.child_refs();
    if family != "postgres"
        || supplied.carrier != PG_COLUMN_ARRAYS_V1
        || carriers.len() != 1 + leaves.len()
        || carriers[0].2 != port_ref(&leaf.port)
        || children.len() != leaves.len()
        || carriers[1..]
            .iter()
            .zip(&children)
            .any(|(carrier, child)| carrier.2 != *child)
        || supplied
            .aliases
            .iter()
            .ne(carriers.iter().map(|carrier| &carrier.1))
        || supplied.children.len() != leaves.len()
    {
        return fail("OUTPUT_CARRIER");
    }
    let (body, columns) = producer_columns(&group.lateral.target.producer)?;
    if columns.len() != leaves.len() {
        return fail("OUTPUT_CARRIER");
    }
    let body = OutputUnit::Unit(body);
    for (k, ((child, column), child_leaf)) in supplied
        .children
        .iter()
        .zip(&columns)
        .zip(leaves)
        .enumerate()
    {
        let InspectionColumn::Result(R::ResultColumn(result)) = column else {
            return fail("OUTPUT_COLUMNS");
        };
        if !same_column(&child.original, column)
            || !Arc::ptr_eq(&child.field, child_leaf)
            || !is_port(&child.export, &child_leaf.port)
            || !is_port(&port(&result.export), &child_leaf.port)
            || child.ordinal != k as i64
            || child.label != child_leaf.label
            || !child.terminal.same(&body)
        {
            return fail("OUTPUT_COLUMNS");
        }
        if child.realization.is_none()
            || !same_option(&child.realization, &result.column.realization)
            || !same_option(&child.source_field, &result.column.field)
        {
            return fail("OUTPUT_REALIZATION");
        }
    }
    Ok(())
}

/// py: `_project/project_result_output.py:375`
/// Physical columns actually read by the verified original statement, per request source in
/// source order. This is an observation of original typed references, not a resolver: a
/// refinement must not acquire unused source-column privileges by projecting every declared
/// field into its private source relation.
pub fn source_read_columns(output: &GeneralOutput) -> Result<Vec<Vec<String>>, Raise> {
    // R2 and guard source closures read scalar outputs only (S12/S20).
    scalar_fields(&output.contract)?;
    let read = statement_read_columns(output)?;
    let collects = |unit: &OutputUnit| match unit {
        OutputUnit::Unit(Unit::Row(body)) => (body.columns.iter())
            .any(|column| matches!(column, RowColumn::Collect(_) | RowColumn::ResultGroup(_))),
        _ => false,
    };
    if output.units.iter().any(collects) {
        return fail("OUTPUT_SOURCE_READ_COLUMN");
    }
    Ok(read)
}

/// [`source_read_columns`] of any output, a collected one too.
pub fn statement_read_columns(output: &GeneralOutput) -> Result<Vec<Vec<String>>, Raise> {
    verify_output(
        output,
        &output.artifact,
        &output.contract,
        output.binding.as_ref(),
    )?;
    let sources = base_of(&output.artifact)?.sources();
    // `needed` is keyed by source identity: a repeated source shares its first entry.
    let key = |source: &Arc<BoundSource>| sources.iter().position(|s| Arc::ptr_eq(s, source));
    let mut needed: Vec<IndexSet<String>> = vec![IndexSet::new(); sources.len()];
    // A body with the scopes that are open around it: the ones that an inlined body may name.
    let mut pending: Vec<_> = (output.units.iter())
        .map(|unit| (unit.clone(), HashMap::new()))
        .collect();
    while let Some((unit, scopes)) = pending.pop() {
        // alias -> the source it reads (None: a scanned relation that is not a request source)
        let mut reads = Reads {
            scopes,
            needed: &mut needed,
            key: &key,
            inlined: &mut pending,
        };
        let unit = &unit;
        match unit {
            OutputUnit::Unit(Unit::Join(u)) => {
                for item in [&u.inputs.0, &u.inputs.1] {
                    if let Producer::Source(source) = &item.producer
                        && let Some(k) = key(source)
                    {
                        reads.scopes.insert(item.symbol.name.clone(), Some(k));
                    }
                }
                for item in [&u.inputs.0, &u.inputs.1] {
                    reads.inline(&item.producer);
                }
            }
            OutputUnit::Unit(Unit::Set(u)) => {
                for item in &u.operands {
                    if let Producer::Source(source) = &item.producer
                        && let Some(k) = key(source)
                    {
                        reads.needed[k].extend(item.columns.iter().map(|c| c.name.clone()));
                    }
                }
                continue;
            }
            // VALUES reads no physical column, and a result body those of the body it scans.
            OutputUnit::Unit(Unit::Values(_) | Unit::Result(_)) => continue,
            OutputUnit::Select(select) => {
                if let SQLScanOrSQLNamedUse::SQLScan(scan) = &select.scan {
                    reads
                        .scopes
                        .insert(scan.symbol.name.clone(), key(&scan.realization));
                }
            }
            OutputUnit::Unit(Unit::Row(u)) => {
                if let Scan::Source(scan) = &u.scan {
                    reads
                        .scopes
                        .insert(scan.symbol.name.clone(), key(&scan.realization));
                }
            }
        }
        // A row body over a relation still reads a source through a block read.
        if reads.scopes.is_empty() && !matches!(unit, OutputUnit::Unit(Unit::Row(_))) {
            continue;
        }
        let body = match unit {
            OutputUnit::Unit(Unit::Join(u)) => {
                for column in &u.columns {
                    let (scope, read) = match column {
                        JoinOutput::Column(c) => (c.scope.as_ref(), &c.read),
                        JoinOutput::Group(c) => (c.scope(), &c.read),
                        // The SQL of the join leaves the column out.
                        JoinOutput::Withheld(_) => continue,
                    };
                    reads.read(&symbol_name(scope)?, &read.name)?;
                }
                for equal in &u.equalities {
                    reads.read(&symbol_name(equal.left_scope.as_ref())?, &equal.left.name)?;
                    reads.read(&symbol_name(equal.right_scope.as_ref())?, &equal.right.name)?;
                }
                if let Some(predicate) = &u.predicate {
                    reads.expression(predicate, "")?;
                }
                continue;
            }
            OutputUnit::Select(select) => {
                let alias = match &select.scan {
                    SQLScanOrSQLNamedUse::SQLScan(scan) => &scan.symbol.name,
                    SQLScanOrSQLNamedUse::SQLNamedUse(named) => &named.symbol.name,
                };
                for column in &select.columns {
                    if let C::SQLColumn(column) = column {
                        reads.read(alias, &column.symbol.name)?;
                    }
                }
                continue;
            }
            OutputUnit::Unit(Unit::Row(body)) => body,
            _ => return fail("OUTPUT_SOURCE_READ_UNIT"),
        };
        let alias = body.scan.symbol().name.clone();
        for column in &body.columns {
            match column {
                RowColumn::Carry(c) => reads.read(&alias, &c.read.name)?,
                RowColumn::AggregateKey(c) => reads.read(&alias, &c.read.name)?,
                RowColumn::AggregateProjection(c) => reads.read(&alias, &c.read.name)?,
                RowColumn::WindowProjection(c) => reads.read(&alias, &c.read.name)?,
                RowColumn::Value(c) => reads.expression(&c.value, &alias)?,
                RowColumn::AggregateValue(c) => {
                    for value in c
                        .argument
                        .iter()
                        .chain(&c.delimiter)
                        .chain(&c.extra_arguments)
                    {
                        reads.expression(value, &alias)?;
                    }
                    for order in &c.order_by {
                        reads.expression(&order.value, &alias)?;
                    }
                }
                RowColumn::Window(c) => {
                    for argument in &c.arguments {
                        if let Some(read) = &argument.read {
                            reads.read(&alias, &read.name)?;
                        }
                    }
                    for (_, part) in &c.specification.partitions {
                        reads.read(&alias, &part.name)?;
                    }
                    for order in &c.specification.orders {
                        reads.read(&alias, &order.read.name)?;
                    }
                }
                RowColumn::Collect(c) => reads.inline(&c.lateral.target.producer),
                RowColumn::ResultGroup(_) => {}
            }
        }
        // The WINDOW clause names its columns, whether or not a window that stays uses them.
        for definition in body.window.iter().flat_map(|stage| &stage.definitions) {
            let specification = &definition.specification;
            for (_, part) in &specification.partitions {
                reads.read(&alias, &part.name)?;
            }
            for order in &specification.orders {
                reads.read(&alias, &order.read.name)?;
            }
        }
        if let Some(predicate) = &body.predicate {
            reads.expression(&predicate.value, &alias)?;
        }
        if let Some(aggregation) = &body.aggregation {
            for stage_key in &aggregation.keys {
                let read = match stage_key {
                    StageKey::Key(c) => &c.read,
                    StageKey::Group(c) => &c.read,
                };
                reads.read(&alias, &read.name)?;
            }
        }
    }
    let mut result = Vec::new();
    for source in sources {
        let wanted = &needed[key(source).expect("a request source")];
        let mut columns: Vec<String> = Vec::new();
        for field in &source.fields {
            if wanted.contains(&field.column) && !columns.contains(&field.column) {
                columns.push(field.column.clone());
            }
        }
        if columns.len() != wanted.len() {
            return fail("OUTPUT_SOURCE_READ_INVENTORY");
        }
        result.push(columns);
    }
    Ok(result)
}

/// `scope.name` (AttributeError on a None scope).
fn symbol_name(scope: Option<&Arc<SQLSymbol>>) -> Result<String, Raise> {
    scope
        .map(|symbol| symbol.name.clone())
        .ok_or_else(|| attribute("'NoneType' object has no attribute 'name'"))
}

type Scopes = HashMap<String, Option<usize>>;

/// One unit's source reads: its scopes, the shared per-source column sets and the bodies still to
/// read.
struct Reads<'a, K: Fn(&Arc<BoundSource>) -> Option<usize>> {
    scopes: Scopes,
    needed: &'a mut Vec<IndexSet<String>>,
    key: &'a K,
    inlined: &'a mut Vec<(OutputUnit, Scopes)>,
}
impl<K: Fn(&Arc<BoundSource>) -> Option<usize>> Reads<'_, K> {
    /// `read(scope, name)`: a column of a scoped source (KeyError for a scanned relation that is
    /// not a request source).
    fn read(&mut self, scope: &str, name: &str) -> Result<(), Raise> {
        match self.scopes.get(scope) {
            None => Ok(()),
            Some(Some(k)) => {
                self.needed[*k].insert(name.to_owned());
                Ok(())
            }
            Some(None) => Err(Raise::Other(Raised::new("KeyError", "a scanned relation"))),
        }
    }

    /// The bodies of `producer` that the unit holds inline, which the statement does not list.
    fn inline(&mut self, producer: &Producer) {
        if let Producer::Unit(unit) = producer
            && inline_body(unit)
        {
            let bodies = inline_chain(unit).into_iter().map(OutputUnit::Unit);
            (self.inlined).extend(bodies.map(|body| (body, self.scopes.clone())));
        }
    }

    fn expression(&mut self, value: &RowValue, alias: &str) -> Result<(), Raise> {
        match value {
            RowValue::SQLStageReference(value) => {
                let scope = value.scope.as_ref().map_or(alias, |s| s.name.as_str());
                self.read(scope, &value.column.name)
            }
            RowValue::SQLOperation(value) => {
                for operand in &value.operands {
                    self.expression(operand, alias)?;
                }
                Ok(())
            }
            RowValue::SQLBlockRead(value) => {
                // Its operands and an `any` predicate read columns as a JOIN's ON does,
                // including the read source's own under its alias.
                if let Producer::Source(source) = &value.target.producer
                    && let Some(k) = (self.key)(source)
                {
                    self.scopes
                        .insert(value.target.symbol.name.clone(), Some(k));
                }
                self.inline(&value.target.producer);
                for operand in &value.operands {
                    self.expression(operand, alias)?;
                }
                if let Some(predicate) = &value.predicate {
                    self.expression(predicate, alias)?;
                }
                Ok(())
            }
            // An inlined body reads a column of a body around it.
            RowValue::SQLCapturedReference(value) => {
                self.read(&value.scope.name, &value.column.name)
            }
            RowValue::SQLListOperation(value) => {
                for operand in &value.operands {
                    self.expression(operand, alias)?;
                }
                Ok(())
            }
            RowValue::SQLNull(_)
            | RowValue::SQLAnchor(_)
            | RowValue::SQLUnary(_)
            | RowValue::SQLParameterRead(_) => Ok(()),
        }
    }
}
