//! Mirror of `pietto._project.project_execution_projection` (`src/pietto/_project/project_execution_projection.py`, 124 lines; Pietto 191f0eed).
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

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{
    RowCarryColumn, RowColumn, RowValueColumn, Scan, Unit,
};
use pietto_emit::_project::project_sql_emission_contract::BoundField;
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionRequest, inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_results::{PortObject, ResultColumn};
use pietto_emit::_project::project_sql_emission_rows::{RowValue, StageColumn};
use pietto_emit::py::{
    ResultColumnOrResultGroupColumn as ResultCol, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_result_contract::{Raise, fail};

use crate::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PreparedEmissionOrCompiledPreparedEmission as Request,
};

/// One column `_direct_columns` admits (`RowCarryColumn`, `RowValueColumn` or `ResultColumn`):
/// an element of the inspection's `view.columns`.
#[derive(Clone)]
pub enum DirectColumn {
    Carry(Arc<RowCarryColumn>),
    Value(Arc<RowValueColumn>),
    Result(Arc<ResultColumn>),
}

impl DirectColumn {
    /// `(column.ordinal, column.export, column.label, column.column)`.
    fn parts(&self) -> (i64, &PortObject, &str, &Arc<StageColumn>) {
        match self {
            Self::Carry(c) => (c.ordinal, &c.export, &c.label, &c.column),
            Self::Value(c) => (c.ordinal, &c.export, &c.label, &c.column),
            Self::Result(c) => (c.ordinal, &c.export, &c.label, &c.column),
        }
    }

    /// Python `is`.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Carry(a), Self::Carry(b)) => Arc::ptr_eq(a, b),
            (Self::Value(a), Self::Value(b)) => Arc::ptr_eq(a, b),
            (Self::Result(a), Self::Result(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// `a is b` on two port objects.
fn same_port(a: &PortObject, b: &PortObject) -> bool {
    match (a, b) {
        (PortObject::Port(a), PortObject::Port(b)) => Arc::ptr_eq(a, b),
        (PortObject::Result(a), PortObject::Result(b)) => Arc::ptr_eq(a, b),
        (PortObject::Join(a), PortObject::Join(b)) => Arc::ptr_eq(a, b),
        (PortObject::Stage(a), PortObject::Stage(b)) => Arc::ptr_eq(a, b),
        (PortObject::Compiled(a), PortObject::Compiled(b)) => Arc::ptr_eq(a, b),
        (PortObject::CompiledResult(a), PortObject::CompiledResult(b)) => Arc::ptr_eq(a, b),
        (PortObject::Column(a), PortObject::Column(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `field is other`, either possibly None.
fn same_field(a: &Option<Arc<BoundField>>, b: &Option<Arc<BoundField>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/project_execution_projection.py:28`
#[derive(Clone)]
pub struct ExecutionSourceColumn {
    pub original: DirectColumn,
    pub ordinal: i64,
    pub export: PortObject,
    pub label: String,
    pub source_field: Arc<BoundField>,
}
impl PartialEq for ExecutionSourceColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionSourceColumn {}
impl std::hash::Hash for ExecutionSourceColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_execution_projection.py:37`
pub struct ExecutionProjection {
    pub artifact: Artifact,
    pub columns: Vec<Arc<ExecutionSourceColumn>>,
}
impl PartialEq for ExecutionProjection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ExecutionProjection {}
impl std::hash::Hash for ExecutionProjection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `inspect_project_sql_emission(artifact, artifact.request)`; only the exact runtime classes
/// pass (a guarded artifact is refused, Python's ValueError).
fn inspect(artifact: &Artifact) -> Result<(), Raise> {
    let inspected = match artifact {
        Artifact::EmissionArtifact(a) => Some(InspectionArtifact::Project(a.clone())),
        Artifact::CompiledEmissionArtifact(a) => Some(InspectionArtifact::Compiled(a.clone())),
        Artifact::GuardedArtifact(_) | Artifact::CompiledGuardedArtifact(_) => None,
    };
    let Some(inspected) = inspected else {
        return Err(Raised::new(
            "ValueError",
            "Emission inspection requires the exact runtime artifact and its request.",
        )
        .into());
    };
    let request = match artifact.request() {
        Request::PreparedEmission(r) => InspectionRequest::Project(r),
        Request::CompiledPreparedEmission(r) => InspectionRequest::Compiled(r),
    };
    inspect_project_sql_emission(
        &inspected,
        &request,
        &pietto_compiled::ports::CompiledEmissionCheckImpl,
    )
    .map(drop)
    .map_err(|message| match message.strip_prefix("KeyError: ") {
        Some(key) => Raised::new("KeyError", key).into(),
        None => Raised::new("ValueError", &message).into(),
    })
}

/// py: `_project/project_execution_projection.py:42`. The returned columns are `view.columns`
/// (the terminal body's own column objects).
pub fn _direct_columns(artifact: &Artifact) -> Result<Vec<DirectColumn>, Raise> {
    inspect(artifact)?;
    let fields = artifact.fields();
    let query = match fields {
        ArtifactFields::Project(a) => match &a.ast {
            Query::SQLRowQuery(query) => query,
            _ => return fail("EXECUTION_PROJECTION_SHAPE"),
        },
        ArtifactFields::Compiled(_) => return fail("EXECUTION_PROJECTION_SHAPE"),
    };
    let sources = fields.sources();
    let source_fields: Vec<&Arc<BoundField>> = sources.iter().flat_map(|s| &s.fields).collect();
    // The per-column lineage check, in the body's column order.
    let lineage = |stage: &StageColumn, read: &StageColumn| match &stage.field {
        None => fail("EXECUTION_PROJECTION_LINEAGE"),
        Some(field) => {
            if same_field(&read.field, &stage.field)
                && source_fields.iter().any(|f| Arc::ptr_eq(f, field))
                && stage.source_port == read.source_port
                && stage.literal.is_none()
                && stage.aggregate.is_none()
                && stage.window.is_none()
            {
                Ok(())
            } else {
                fail("EXECUTION_PROJECTION_LINEAGE")
            }
        }
    };
    let mut previous: Vec<&Unit> = Vec::new();
    let mut last = Vec::new();
    for body in &query.bodies {
        let staged = |b: &Arc<_>| {
            previous
                .iter()
                .any(|p| matches!(p, Unit::Row(r) if Arc::ptr_eq(r, b)))
        };
        last.clear();
        match body {
            Unit::Row(row) => {
                if row.aggregation.is_some() || row.window.is_some() {
                    return fail("EXECUTION_PROJECTION_SHAPE");
                }
                let scanned = match &row.scan {
                    Scan::Source(scan) => {
                        if !sources.iter().any(|s| Arc::ptr_eq(&scan.realization, s)) {
                            return fail("EXECUTION_PROJECTION_SOURCE");
                        }
                        true
                    }
                    Scan::Stage(scan) => staged(&scan.body),
                    Scan::Named(scan) => previous.iter().any(|p| **p == scan.body),
                    Scan::Result(scan) => staged(&scan.body),
                    Scan::Join(_) | Scan::Input(_) => return fail("EXECUTION_PROJECTION_SHAPE"),
                };
                if !scanned {
                    return fail("EXECUTION_PROJECTION_STAGE");
                }
                for column in &row.columns {
                    let (direct, read) = match column {
                        RowColumn::Value(c) => {
                            let RowValue::SQLStageReference(value) = &c.value else {
                                return fail("EXECUTION_PROJECTION_COMPUTED");
                            };
                            (DirectColumn::Value(c.clone()), &value.column)
                        }
                        RowColumn::Carry(c) => (DirectColumn::Carry(c.clone()), &c.read),
                        _ => return fail("EXECUTION_PROJECTION_SHAPE"),
                    };
                    lineage(direct.parts().3, read)?;
                    last.push(direct);
                }
            }
            Unit::Result(result) => {
                if result.distinct.is_some() {
                    return fail("EXECUTION_PROJECTION_SHAPE");
                }
                if !staged(&result.scan.body) {
                    return fail("EXECUTION_PROJECTION_STAGE");
                }
                for column in &result.columns {
                    let ResultCol::ResultColumn(c) = column else {
                        return fail("EXECUTION_PROJECTION_SHAPE");
                    };
                    lineage(&c.column, &c.read)?;
                    last.push(DirectColumn::Result(c.clone()));
                }
            }
            _ => return fail("EXECUTION_PROJECTION_SHAPE"),
        }
        previous.push(body);
    }
    let terminal = match previous.last() {
        Some(Unit::Row(row)) => row.r#final,
        Some(Unit::Result(result)) => result.r#final,
        _ => false,
    };
    if !terminal {
        return fail("EXECUTION_PROJECTION_TERMINAL");
    }
    Ok(last)
}

/// py: `_project/project_execution_projection.py:91`
pub fn prepare_projection(artifact: &Artifact) -> Result<Arc<ExecutionProjection>, Raise> {
    let columns = _direct_columns(artifact)?;
    let result = Arc::new(ExecutionProjection {
        artifact: artifact.clone(),
        columns: columns
            .into_iter()
            .map(|c| {
                let (ordinal, export, label, stage) = c.parts();
                let column = ExecutionSourceColumn {
                    ordinal,
                    export: export.clone(),
                    label: label.to_owned(),
                    source_field: stage.field.clone().expect("checked by _direct_columns"),
                    original: c.clone(),
                };
                Arc::new(column)
            })
            .collect(),
    });
    verify_projection(&result, artifact)?;
    Ok(result)
}

/// py: `_project/project_execution_projection.py:104`
pub fn verify_projection<'a>(
    projection: &'a ExecutionProjection,
    artifact: &Artifact,
) -> Result<&'a [Arc<ExecutionSourceColumn>], Raise> {
    let columns = _direct_columns(artifact)?;
    if !projection.artifact.same(artifact) || projection.columns.len() != columns.len() {
        return fail("EXECUTION_PROJECTION_ROOT");
    }
    for (supplied, column) in projection.columns.iter().zip(&columns) {
        let (ordinal, export, label, stage) = column.parts();
        if !supplied.original.same(column)
            || !same_port(&supplied.export, export)
            || supplied.ordinal != ordinal
            || supplied.label != label
            || !stage
                .field
                .as_ref()
                .is_some_and(|f| Arc::ptr_eq(&supplied.source_field, f))
        {
            return fail("EXECUTION_PROJECTION_COLUMNS");
        }
    }
    Ok(&projection.columns)
}
