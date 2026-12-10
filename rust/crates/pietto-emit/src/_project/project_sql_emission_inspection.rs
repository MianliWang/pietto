//! Mirror of `pietto._project.project_sql_emission_inspection` (`src/pietto/_project/project_sql_emission_inspection.py`, 208 lines; Pietto 191f0eed).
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

use crate::_project::project_sql_emission::{
    CompiledEmissionArtifactBase, EmissionArtifact, EmissionArtifactBase,
};
use crate::_project::project_sql_emission_ast::{
    GeneratedRequirement, OriginalRequirement, RowColumn, Unit, query_units,
};
use crate::_project::project_sql_emission_contract::{CompiledPreparedEmission, PreparedEmission};
use crate::_project::project_sql_emission_joins::JoinOutput;
use crate::_project::project_sql_emission_rendering::{RenderingEvent, Subject};
use crate::_project::project_sql_emission_rows::PlanRef;
use crate::_project::project_sql_emission_sets::SetColumn;
use crate::_project::project_sql_emission_values::ValuesOutputColumn;
use crate::_project::project_sql_emission_verification::{
    _verify_base_structure, EmissionVerification, same_subject,
};
use crate::ports::CompiledEmissionCheck;
use pietto_plan::_project::project_sql_emission_parameters::NativeUse;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRefKind;
use pietto_plan::_project::project_sql_plan_source_maps::{
    ProjectSQLSourceAssociation, ProjectSQLSourceMapEntry,
};
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as MapSubject;

/// The request one inspection binds (Python's `PreparedEmission | CompiledPreparedEmission`).
#[derive(Clone)]
pub enum InspectionRequest {
    Project(Arc<PreparedEmission>),
    Compiled(Arc<CompiledPreparedEmission>),
}

/// The exact runtime artifact (`type(artifact) in (EmissionArtifact, CompiledEmissionArtifact)`;
/// a project artifact whose `base()` is None is a subclass and is refused).
#[derive(Clone)]
pub enum InspectionArtifact {
    Project(Arc<dyn EmissionArtifact>),
    Compiled(Arc<CompiledEmissionArtifactBase>),
}

/// One column of the selected statement's last unit (`tuple(units[-1].columns)`), by unit type.
#[derive(Clone)]
pub enum InspectionColumn {
    Select(crate::py::SQLColumnOrSQLLiteralColumn),
    Row(RowColumn),
    Result(crate::py::ResultColumnOrResultGroupColumn),
    Join(JoinOutput),
    Set(Arc<SetColumn>),
    Values(Arc<ValuesOutputColumn>),
}

/// What `ranges_of` looks up: one retained source-map entry, or a subject (an origin ref reads
/// as its entry, as in Python).
#[derive(Clone)]
pub enum InspectionReference {
    Entry(Arc<ProjectSQLSourceMapEntry>),
    Subject(Subject),
}

/// py: `_project/project_sql_emission_inspection.py:27`
pub struct SQLRange {
    pub position: i64,
    pub kind: String,
    pub role: String,
    pub subject: Subject,
    pub start: i64,
    pub end: i64,
    pub event: Arc<RenderingEvent>,
    /// Each origin with its source associations (`associations[entry.ref]`).
    pub origins: Vec<(
        Arc<ProjectSQLSourceMapEntry>,
        Vec<Arc<ProjectSQLSourceAssociation>>,
    )>,
}
impl PartialEq for SQLRange {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLRange {}
impl std::fmt::Debug for SQLRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl std::hash::Hash for SQLRange {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SQLRange {
    /// py: line 46
    pub fn __repr__(&self) -> String {
        format!(
            "SQLRange(position={}, kind={}, role={}, start={}, end={}, origins=<{}>)",
            self.position,
            pyvalue::repr::repr_str(&pyvalue::PyStr::from(self.kind.as_str())),
            pyvalue::repr::repr_str(&pyvalue::PyStr::from(self.role.as_str())),
            self.start,
            self.end,
            self.origins.len()
        )
    }
}

/// py: `_project/project_sql_emission_inspection.py:55`. The requirement tuples are the
/// artifact's own (`original_requirements()`, `generated_requirements()`).
pub struct EmissionInspection {
    pub artifact: InspectionArtifact,
    pub request: InspectionRequest,
    pub verification: Arc<EmissionVerification>,
    pub sql: Vec<u8>,
    pub ranges: Vec<Arc<SQLRange>>,
    pub columns: Vec<InspectionColumn>,
    pub parameter_uses: Vec<(Arc<NativeUse>, Arc<SQLRange>)>,
}
impl PartialEq for EmissionInspection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for EmissionInspection {}
impl std::hash::Hash for EmissionInspection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl std::fmt::Debug for EmissionInspection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}

/// `_offset`: an offset within `[0, length]` (`Err` is the `ValueError` message).
fn offset(length: usize, value: i64, name: &str) -> Result<i64, String> {
    if value < 0 || value > length as i64 {
        return Err(format!("{name} must be an int within [0, len(sql)]."));
    }
    Ok(value)
}

/// `at`: every range with `start <= offset < end`; `len(sql)` has no hit.
fn ranges_at(
    length: usize,
    ranges: &[Arc<SQLRange>],
    at: i64,
) -> Result<Vec<Arc<SQLRange>>, String> {
    let point = offset(length, at, "offset")?;
    Ok(ranges
        .iter()
        .filter(|r| r.start <= point && point < r.end)
        .cloned()
        .collect())
}

/// `overlapping`: every range overlapping the nonempty half-open byte interval.
fn ranges_overlapping(
    length: usize,
    ranges: &[Arc<SQLRange>],
    start: i64,
    end: i64,
) -> Result<Vec<Arc<SQLRange>>, String> {
    let low = offset(length, start, "start")?;
    let high = offset(length, end, "end")?;
    if high < low {
        return Err("Interval ends before its start.".to_owned());
    }
    if high == low {
        return Ok(Vec::new());
    }
    Ok(ranges
        .iter()
        .filter(|r| r.start < high && low < r.end)
        .cloned()
        .collect())
}

impl EmissionInspection {
    /// py: line 73
    pub fn __repr__(&self) -> String {
        format!(
            "EmissionInspection(artifact=..., request=..., sql=<{} bytes>, ranges=<{}>, \
             original_requirements=<{}>, generated_requirements=<{}>, columns=<{}>, \
             parameter_uses=<{}>)",
            self.sql.len(),
            self.ranges.len(),
            self.original_requirements().len(),
            self.generated_requirements().len(),
            self.columns.len(),
            self.parameter_uses.len()
        )
    }
    /// `artifact.original_requirements`.
    pub fn original_requirements(&self) -> Vec<&OriginalRequirement> {
        match &self.artifact {
            InspectionArtifact::Project(artifact) => artifact
                .base()
                .map(|base| base.original_requirements.iter().collect())
                .unwrap_or_default(),
            InspectionArtifact::Compiled(artifact) => artifact
                .original_requirements
                .iter()
                .map(|r| &**r)
                .collect(),
        }
    }
    /// `artifact.generated_requirements`.
    pub fn generated_requirements(&self) -> Vec<&GeneratedRequirement> {
        match &self.artifact {
            InspectionArtifact::Project(artifact) => artifact
                .base()
                .map(|base| base.generated_requirements.iter().collect())
                .unwrap_or_default(),
            InspectionArtifact::Compiled(artifact) => artifact
                .generated_requirements
                .iter()
                .map(|r| &**r)
                .collect(),
        }
    }
    /// py: line 83: `Err` is the `ValueError` message.
    pub fn _offset(&self, value: i64, name: &str) -> Result<i64, String> {
        offset(self.sql.len(), value, name)
    }
    /// py: line 88: every range with `start <= offset < end`; `len(sql)` has no hit.
    pub fn at(&self, offset: i64) -> Result<Vec<Arc<SQLRange>>, String> {
        ranges_at(self.sql.len(), &self.ranges, offset)
    }
    /// py: line 93: every range overlapping the nonempty half-open byte interval.
    pub fn overlapping(&self, start: i64, end: i64) -> Result<Vec<Arc<SQLRange>>, String> {
        ranges_overlapping(self.sql.len(), &self.ranges, start, end)
    }
    /// py: line 103: all ranges of one exact retained subject, or of one retained origin. A
    /// subject that emitted nothing yields none; a reference that is not the retained object
    /// itself is foreign and is rejected (`Err` is the `ValueError` message).
    pub fn ranges_of(&self, reference: &InspectionReference) -> Result<Vec<Arc<SQLRange>>, String> {
        let of_subject = |subject: &Subject| -> Vec<Arc<SQLRange>> {
            self.ranges
                .iter()
                .filter(|r| same_subject(&r.subject, subject))
                .cloned()
                .collect()
        };
        let request = match &self.request {
            InspectionRequest::Compiled(request) => {
                // The plan scope and every compiled ref are its retained subjects (by identity).
                let subject = match reference {
                    InspectionReference::Subject(subject) => subject,
                    InspectionReference::Entry(_) => {
                        return Err("Reference is not a retained compiled subject.".to_owned());
                    }
                };
                let known = match subject {
                    Subject::Ref(PlanRef::Compiled(r)) => {
                        request.origin_subjects.iter().any(|k| Arc::ptr_eq(k, r))
                    }
                    Subject::CompiledScope => true,
                    _ => false,
                };
                if !known {
                    return Err("Reference is not a retained compiled subject.".to_owned());
                }
                return Ok(of_subject(subject));
            }
            InspectionRequest::Project(request) => request,
        };
        let indexes = &request.source_map.source_map.indexes;
        let entry = match reference {
            InspectionReference::Entry(entry) => {
                if !indexes
                    .origins
                    .get(&entry.r#ref())
                    .is_some_and(|found| Arc::ptr_eq(found, entry))
                {
                    return Err("Origin is not a retained source-map entry.".to_owned());
                }
                entry.clone()
            }
            InspectionReference::Subject(Subject::Ref(PlanRef::Project(origin)))
                if origin.kind == ProjectSQLPlanRefKind::Origin =>
            {
                match indexes.origins.get(origin) {
                    Some(entry) => entry.clone(),
                    None => return Err("Reference is not a retained origin.".to_owned()),
                }
            }
            InspectionReference::Subject(subject) => {
                let key = match subject {
                    Subject::Scope(scope) => Some(MapSubject::ProjectSQLPlanScope(scope.clone())),
                    Subject::Ref(PlanRef::Project(r)) => {
                        Some(MapSubject::ProjectSQLPlanRef(r.clone()))
                    }
                    _ => None,
                };
                let known = key.is_some_and(|key| indexes.subjects.contains_key(&key));
                if !known
                    && !self
                        .ranges
                        .iter()
                        .any(|r| same_subject(&r.subject, subject))
                {
                    return Err("Reference is not a retained emission subject.".to_owned());
                }
                return Ok(of_subject(subject));
            }
        };
        Ok(self
            .ranges
            .iter()
            .filter(|r| r.event.origins.iter().any(|e| Arc::ptr_eq(e, &entry)))
            .cloned()
            .collect())
    }
}

/// py: `_project/project_sql_emission_inspection.py:150`: bind one runtime artifact to its
/// prepared request after complete verification (`Err` is the `ValueError` message). `check`
/// is the compiled emission check (port `CompiledEmissionCheck`, pietto-compiled).
pub fn inspect_project_sql_emission(
    artifact: &InspectionArtifact,
    request: &InspectionRequest,
    check: &dyn CompiledEmissionCheck,
) -> Result<EmissionInspection, String> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let refused = || {
            "Emission inspection requires the exact runtime artifact and its request.".to_owned()
        };
        let (checked, ranges, parameter_uses, sql, columns) = match (artifact, request) {
            (InspectionArtifact::Project(artifact), InspectionRequest::Project(request)) => {
                let base = match artifact.base() {
                    Some(base) if Arc::ptr_eq(&base.request, request) => base,
                    _ => return Err(refused()),
                };
                let (checked, ranges, uses) = inspect_base(base, request)?;
                let columns = last_columns(&base.ast);
                (checked, ranges, uses, base.rendered.sql.clone(), columns)
            }
            (InspectionArtifact::Compiled(artifact), InspectionRequest::Compiled(request)) => {
                if !Arc::ptr_eq(&artifact.request, request) {
                    return Err(refused());
                }
                // py `_verify_emission_structure`: CompiledError and the ValueError, TypeError,
                // AttributeError, KeyError and IndexError families become this one issue.
                // shortcut: another class (an uncaught defect in Python) does too.
                let checked = EmissionVerification {
                    issues: match check.verify_compiled_emission(artifact, request) {
                        Ok(()) => Vec::new(),
                        Err(_) => vec!["compiled_artifact_correspondence".to_owned()],
                    },
                };
                verified(&checked)?;
                // A compiled request has no source map: any origin is a KeyError.
                let (ranges, uses) =
                    ranges_of(&artifact.rendered, &artifact.parameter_uses, |_| {
                        Err("KeyError: an origin without associations".to_owned())
                    })?;
                let query = crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::CompiledSQLQuery(
                    artifact.ast.clone(),
                );
                let columns = last_columns(&query);
                (
                    checked,
                    ranges,
                    uses,
                    artifact.rendered.sql.clone(),
                    columns,
                )
            }
            _ => return Err(refused()),
        };
        Ok(EmissionInspection {
            artifact: artifact.clone(),
            request: request.clone(),
            verification: Arc::new(checked),
            sql,
            ranges,
            columns,
            parameter_uses,
        })
    })
}

/// `if not checked.verified: raise ValueError(...)`.
fn verified(checked: &EmissionVerification) -> Result<(), String> {
    if checked.verified() {
        return Ok(());
    }
    Err(format!(
        "Emission inspection requires a verified artifact: {}",
        checked.issues.join(", ")
    ))
}

/// The project branch of `inspect_project_sql_emission` over an exact artifact's fields: its
/// verification, ranges and parameter uses (`Err` is the `ValueError` message).
fn inspect_base(
    base: &EmissionArtifactBase,
    request_arc: &Arc<PreparedEmission>,
) -> Result<
    (
        EmissionVerification,
        Vec<Arc<SQLRange>>,
        Vec<(Arc<NativeUse>, Arc<SQLRange>)>,
    ),
    String,
> {
    let checked = EmissionVerification {
        issues: _verify_base_structure(Some(base), request_arc, None)
            .into_iter()
            .map(str::to_owned)
            .collect(),
    };
    // Test seam: Python's tests patch the `verify_project_sql_emission` this module imported.
    #[cfg(feature = "forge-hooks")]
    let checked = match crate::_project::forge_hooks::hook::<
        fn(&EmissionArtifactBase, &Arc<PreparedEmission>) -> EmissionVerification,
    >("inspection.verify_project_sql_emission")
    {
        Some(replaced) => replaced(base, request_arc),
        None => checked,
    };
    verified(&checked)?;
    let associations = &request_arc.source_map.source_map.indexes.associations;
    let (ranges, parameter_uses) = ranges_of(&base.rendered, &base.parameter_uses, |entry| {
        (associations.get(&entry.r#ref()).cloned())
            .ok_or_else(|| "KeyError: an origin without associations".to_owned())
    })?;
    Ok((checked, ranges, parameter_uses))
}

/// The ranges of an artifact's rendered events and its parameter uses zipped with the
/// `parameter` ranges; `associate` is `associations[entry.ref]`.
fn ranges_of(
    rendered: &crate::_project::project_sql_emission_rendering::RenderedSQL,
    uses: &[Arc<NativeUse>],
    associate: impl Fn(
        &Arc<ProjectSQLSourceMapEntry>,
    ) -> Result<Vec<Arc<ProjectSQLSourceAssociation>>, String>,
) -> Result<(Vec<Arc<SQLRange>>, Vec<(Arc<NativeUse>, Arc<SQLRange>)>), String> {
    let mut ranges = Vec::new();
    for (position, event) in rendered
        .events
        .iter()
        .chain(&rendered.expression_ranges)
        .enumerate()
    {
        let mut origins = Vec::new();
        for entry in &event.origins {
            origins.push((entry.clone(), associate(entry)?));
        }
        ranges.push(Arc::new(SQLRange {
            position: position as i64,
            kind: event.kind.clone(),
            role: event.role.clone(),
            subject: event.subject.clone(),
            start: event.start,
            end: event.end,
            event: event.clone(),
            origins,
        }));
    }
    let tokens: Vec<&Arc<SQLRange>> = ranges.iter().filter(|r| r.kind == "parameter").collect();
    if tokens.len() != uses.len() {
        return Err("zip() arguments have different lengths".to_owned());
    }
    let parameter_uses: Vec<_> = (uses.iter().cloned())
        .zip(tokens.into_iter().cloned())
        .collect();
    Ok((ranges, parameter_uses))
}

/// `inspect_project_sql_emission(artifact, artifact.request).columns` of an exact project
/// artifact held by reference (exec's `ExecArtifactPort::inspect`; `Err` is the `ValueError`
/// message).
pub fn inspect_project_columns(
    base: &EmissionArtifactBase,
) -> Result<Vec<InspectionColumn>, String> {
    pietto_project_base::_project::project_verification_scope::entry(|| {
        inspect_base(base, &base.request)?;
        Ok(last_columns(&base.ast))
    })
}

/// `tuple(units[-1].columns)` of `getattr(ast, "units", None) or getattr(ast, "bodies", None)
/// or (ast,)`.
pub fn last_columns(
    ast: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
) -> Vec<InspectionColumn> {
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    if let Q::SQLSelect(select) = ast {
        return select
            .columns
            .iter()
            .cloned()
            .map(InspectionColumn::Select)
            .collect();
    }
    query_units(ast)
        .last()
        .map(unit_columns)
        .unwrap_or_default()
}

/// `tuple(unit.columns)` of one generated unit, by unit type.
pub fn unit_columns(unit: &Unit) -> Vec<InspectionColumn> {
    match unit {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_project::project_sql_emission_rendering::RenderingEvent;

    fn subject() -> crate::_project::project_sql_emission_rendering::Subject {
        use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
        crate::_project::project_sql_emission_rendering::Subject::Ref(
            crate::_project::project_sql_emission_rows::PlanRef::Compiled(Arc::new(
                CompiledIRReference {
                    scope: pietto_project_core::py::Object,
                    kind: "result".to_owned(),
                    position: 0,
                },
            )),
        )
    }

    fn range(position: i64, start: i64, end: i64) -> Arc<SQLRange> {
        let event = Arc::new(RenderingEvent {
            kind: "token".to_owned(),
            role: "keyword".to_owned(),
            subject: subject(),
            start,
            end,
            origins: Vec::new(),
        });
        Arc::new(SQLRange {
            position,
            kind: "token".to_owned(),
            role: "it's".to_owned(),
            subject: subject(),
            start,
            end,
            event,
            origins: Vec::new(),
        })
    }

    #[test]
    fn queries_scan_ranges_as_python_does() {
        let sql = b"SELECT 1";
        let ranges = vec![range(0, 0, 6), range(1, 7, 8), range(2, 0, 8)];
        let positions =
            |found: Vec<Arc<SQLRange>>| found.iter().map(|r| r.position).collect::<Vec<_>>();
        let at = |offset| ranges_at(sql.len(), &ranges, offset);
        let overlapping = |start, end| ranges_overlapping(sql.len(), &ranges, start, end);
        assert_eq!(positions(at(0).unwrap()), [0, 2]);
        assert_eq!(positions(at(6).unwrap()), [2]);
        assert_eq!(positions(at(8).unwrap()), Vec::<i64>::new());
        assert_eq!(
            at(9).unwrap_err(),
            "offset must be an int within [0, len(sql)]."
        );
        assert_eq!(positions(overlapping(5, 7).unwrap()), [0, 2]);
        assert_eq!(positions(overlapping(7, 7).unwrap()), Vec::<i64>::new());
        assert_eq!(
            overlapping(7, 6).unwrap_err(),
            "Interval ends before its start."
        );
        assert_eq!(
            overlapping(-1, 6).unwrap_err(),
            "start must be an int within [0, len(sql)]."
        );
        assert_eq!(
            ranges[1].__repr__(),
            "SQLRange(position=1, kind='token', role=\"it's\", start=7, end=8, origins=<0>)"
        );
    }
}
