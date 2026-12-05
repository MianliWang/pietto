//! Mirror of `pietto._project.project_guard_program` (`src/pietto/_project/project_guard_program.py`, 163 lines; Pietto 191f0eed).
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

use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Producer, SQLSymbol, Unit};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_inspection::{last_columns, unit_columns};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinInput};
use pietto_emit::_project::project_sql_emission_rendering::Subject;
use pietto_emit::_project::project_sql_emission_rows::PlanRef;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::{
    CompiledSQLSingleMatch, CompiledSQLSingleMatchProof, Raised,
};
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLSingleMatch, ProjectSQLSingleMatchProof,
};
use pietto_project_base::_project::project_verification_scope::entry;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchProofKind as Kind;
use pietto_results::_project::project_result_output::{
    Column, GeneralOutput, OutputUnit, export_of, label_of, source_read_columns,
};
use pyvalue::PyStr;

use crate::_project::project_execution::results_raised;
use crate::_project::project_execution_template::ExecutionBinding;
use crate::_project::project_guard_preparation::{
    GuardedPreparation, prepare_guarded_output, verify_preparation,
};
use crate::_project::project_guard_verification::verify_program;
use crate::_project::project_refinement::RefinedQuery;
use crate::_project::project_refinement_rendering::ParameterUse;
use crate::py::{ArtifactFields, PendingGuardScopeOrCompiledPendingGuardScope as Scope};

/// A single-match obligation of either plan (Python reads the same fields of both classes).
#[derive(Clone)]
pub enum Obligation {
    Project(Arc<ProjectSQLSingleMatch>),
    Compiled(Arc<CompiledSQLSingleMatch>),
}
impl Obligation {
    /// `obligation.ref`.
    pub fn r#ref(&self) -> PlanRef {
        match self {
            Self::Project(o) => PlanRef::Project(o.r#ref.clone()),
            Self::Compiled(o) => PlanRef::Compiled(o.r#ref.clone()),
        }
    }
    /// `obligation.joins`.
    pub fn joins(&self) -> Vec<PlanRef> {
        match self {
            Self::Project(o) => o.joins.iter().cloned().map(PlanRef::Project).collect(),
            Self::Compiled(o) => o.joins.iter().cloned().map(PlanRef::Compiled).collect(),
        }
    }
    /// `obligation.input_pairs`.
    pub fn input_pairs(&self) -> Vec<Vec<PlanRef>> {
        match self {
            Self::Project(o) => (o.input_pairs.iter())
                .map(|(a, b)| vec![PlanRef::Project(a.clone()), PlanRef::Project(b.clone())])
                .collect(),
            Self::Compiled(o) => (o.input_pairs.iter())
                .map(|pair| pair.iter().cloned().map(PlanRef::Compiled).collect())
                .collect(),
        }
    }
    /// Python `is`.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => Arc::ptr_eq(a, b),
            (Self::Compiled(a), Self::Compiled(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// A single-match proof of either plan.
#[derive(Clone)]
pub enum Proof {
    Project(Arc<ProjectSQLSingleMatchProof>),
    Compiled(Arc<CompiledSQLSingleMatchProof>),
}

/// py: `_project/project_guard_program.py:18`
/// One original match subject: the obligation, its request and boundary positions, and the JOIN
/// unit of that boundary with its own input pair.
pub struct GuardSubject {
    pub obligation: Obligation,
    pub request_position: i64,
    pub boundary_position: i64,
    pub unit: Arc<JoinBody>,
    pub inputs: (Arc<JoinInput>, Arc<JoinInput>),
}
impl std::fmt::Debug for GuardSubject {
    /// The dataclass repr (`obligation`, `unit` and `inputs` are `repr=False`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "GuardSubject(request_position={}, boundary_position={})",
            self.request_position, self.boundary_position
        )
    }
}
impl PartialEq for GuardSubject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardSubject {}
impl std::hash::Hash for GuardSubject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_program.py:27`
pub struct GuardProgram {
    pub preparation: Arc<GuardedPreparation>,
    pub output: Arc<GeneralOutput>,
    pub refinement: Option<Arc<RefinedQuery>>,
    pub subjects: Vec<Arc<GuardSubject>>,
    pub prefix: String,
    pub source_reads: Vec<Vec<String>>,
}
impl PartialEq for GuardProgram {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardProgram {}
impl std::hash::Hash for GuardProgram {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_program.py:37`
#[derive(Debug)]
pub struct GuardControl {
    pub kind: String,
    pub value: i64,
}
impl PartialEq for GuardControl {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardControl {}
impl std::hash::Hash for GuardControl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_program.py:43`
pub struct GuardStatement {
    pub program: Arc<GuardProgram>,
    pub kind: String,
    pub subjects: Vec<Arc<GuardSubject>>,
    pub controls: Vec<Arc<GuardControl>>,
}
impl PartialEq for GuardStatement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for GuardStatement {}
impl std::hash::Hash for GuardStatement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_guard_program.py:51`
/// A guard placeholder use: the refinement renderer's `ParameterUse` fields (an original use's
/// owner, or a `GuardControl` for the `guard` domain). Python's distinct class only keeps the
/// refinement recognizer from reading guard uses, which Rust's two native types already do.
pub type GuardParameterUse = ParameterUse;

/// py: `_project/project_guard_program.py:60`
pub struct NativeGuardStatement {
    pub statement: Arc<GuardStatement>,
    pub sql: Vec<u8>,
    pub uses: Vec<Arc<GuardParameterUse>>,
    pub arguments: Vec<PyValue>,
}
impl PartialEq for NativeGuardStatement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeGuardStatement {}
impl std::hash::Hash for NativeGuardStatement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `raise ValueError(category)`.
pub(crate) fn value_error(category: &str) -> Raised {
    Raised::new("ValueError", category)
}

/// `(x,) = items`: the one member, or Python's unpacking ValueError.
pub(crate) fn one<T: Clone>(items: &[T]) -> Result<T, Raised> {
    match items {
        [item] => Ok(item.clone()),
        [] => Err(value_error(
            "not enough values to unpack (expected 1, got 0)",
        )),
        _ => Err(value_error("too many values to unpack (expected 1)")),
    }
}

fn attribute(message: &str) -> Raised {
    Raised::new("AttributeError", message)
}

/// `(ref,) = tuple(s.ref for s in request.plan.sources if s.source.owner is source.owner)`.
pub(crate) fn source_ref(
    fields: ArtifactFields<'_>,
    source: &BoundSource,
) -> Result<PlanRef, Raised> {
    let refs: Vec<_> = match fields {
        ArtifactFields::Project(a) => (a.request.plan()?.sources.iter())
            .filter(|s| source.owner.is(&s.source.owner()))
            .map(|s| PlanRef::Project(s.r#ref.clone()))
            .collect(),
        ArtifactFields::Compiled(a) => (a.request.plan().sources.iter())
            .filter(|s| {
                matches!(&source.owner, OrCompiled::Compiled(o) if Arc::ptr_eq(o, &s.source.owner))
            })
            .map(|s| PlanRef::Compiled(s.r#ref.clone()))
            .collect(),
    };
    one(&refs)
}

/// The CTE name and columns of a non-final original unit: the select's own CTE, else the
/// unit's symbol and CTE columns.
pub(crate) fn unit_cte(
    ast: &Q,
    position: usize,
    unit: &OutputUnit,
) -> Result<(String, Vec<String>), Raised> {
    let names = |symbols: &[Arc<SQLSymbol>]| symbols.iter().map(|s| s.name.clone()).collect();
    if let Q::SQLSelect(select) = ast {
        let cte = (select.ctes.get(position))
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        return Ok((cte.symbol.name.clone(), names(&cte.columns)));
    }
    match unit {
        OutputUnit::Unit(unit) => {
            let symbol = (unit.symbol())
                .ok_or_else(|| attribute("'NoneType' object has no attribute 'name'"))?;
            Ok((symbol.name.clone(), names(unit.cte_columns())))
        }
        OutputUnit::Select(_) => Err(attribute("'SQLSelect' object has no attribute 'symbol'")),
    }
}

/// `{c.export.ref: public[i] for i, c in enumerate(unit.columns)}` of the final unit.
/// shortcut: a column whose export is not a project port is left out (Python reads its `ref`
/// anyway); no guarded final unit has one.
pub(crate) fn final_labels(
    unit: &OutputUnit,
    public: &[String],
) -> Result<Vec<(Subject, String)>, Raised> {
    let columns = match unit {
        OutputUnit::Select(select) => last_columns(&Q::SQLSelect(select.clone())),
        OutputUnit::Unit(unit) => unit_columns(unit),
    };
    let mut labels = Vec::new();
    for (i, column) in columns.iter().enumerate() {
        if let Some(port) = export_of(column).map_err(results_raised)? {
            let label = (public.get(i))
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
            labels.push((Subject::from(&port.r#ref()), label.clone()));
        }
    }
    Ok(labels)
}

/// `producer.symbol.name` of a JOIN input's non-source producer.
pub(crate) fn producer_name(producer: &Producer) -> Result<String, Raised> {
    match producer {
        Producer::Unit(unit) => (unit.symbol())
            .map(|s| s.name.clone())
            .ok_or_else(|| attribute("'NoneType' object has no attribute 'name'")),
        Producer::Source(_) => Err(attribute("'BoundSource' object has no attribute 'symbol'")),
        Producer::Unnest(_) => Err(attribute("'UnnestRows' object has no attribute 'symbol'")),
    }
}

/// `equality.left_scope.name` (a scope-less side is Python's AttributeError).
pub(crate) fn scope_name(scope: &Option<Arc<SQLSymbol>>) -> Result<String, Raised> {
    (scope.as_ref())
        .map(|s| s.name.clone())
        .ok_or_else(|| attribute("'NoneType' object has no attribute 'name'"))
}

/// `column.label` of an output column.
pub(crate) fn column_label(column: &Column) -> &str {
    match column {
        Column::Output(c) => &c.label,
        Column::Nested(c) => &c.label,
    }
}

/// The scope's obligations (Python's `verify_preparation` result).
pub(crate) fn obligations_of(preparation: &GuardedPreparation) -> Vec<Obligation> {
    match &preparation.scope {
        Scope::PendingGuardScope(scope) => (scope.obligations.iter().cloned())
            .map(Obligation::Project)
            .collect(),
        Scope::CompiledPendingGuardScope(scope) => (scope.obligations.iter().cloned())
            .map(Obligation::Compiled)
            .collect(),
    }
}

/// `u.join.ref is reference` of a JOIN unit.
pub(crate) fn joins_at(unit: &JoinBody, reference: &PlanRef) -> bool {
    let at = match &unit.join {
        OrCompiled::Project(join) => PlanRef::Project(join.r#ref.clone()),
        OrCompiled::Compiled(join) => PlanRef::Compiled(join.r#ref.clone()),
    };
    at == *reference
}

/// `tuple(u for u in output.units if type(u) is JoinBody and u.join.ref is reference)`.
pub(crate) fn boundary_units(output: &GeneralOutput, reference: &PlanRef) -> Vec<Arc<JoinBody>> {
    (output.units.iter())
        .filter_map(|unit| match unit {
            OutputUnit::Unit(Unit::Join(join)) if joins_at(join, reference) => Some(join.clone()),
            _ => None,
        })
        .collect()
}

/// The names a private guard prefix must not capture: source columns, every unit's column
/// labels and every unit's symbol name (casefolded on MySQL).
pub(crate) fn reserved_names(
    fields: ArtifactFields<'_>,
    output: &GeneralOutput,
) -> Result<Vec<String>, Raised> {
    let mut names: Vec<String> = (fields.sources().iter())
        .flat_map(|source| source.fields.iter().map(|field| field.column.clone()))
        .collect();
    for unit in &output.units {
        let columns = match unit {
            OutputUnit::Select(select) => last_columns(&Q::SQLSelect(select.clone())),
            OutputUnit::Unit(unit) => unit_columns(unit),
        };
        for column in &columns {
            names.push(label_of(column).map_err(results_raised)?.to_owned());
        }
    }
    for unit in &output.units {
        if let OutputUnit::Unit(unit) = unit
            && let Some(symbol) = unit.symbol()
        {
            names.push(symbol.name.clone());
        }
    }
    if fields.family() == "mysql" {
        for name in &mut names {
            *name = pyvalue::unicode::casefold(&PyStr::from(name.as_str()))
                .as_str()
                .unwrap_or_default()
                .to_owned();
        }
    }
    Ok(names)
}

/// py: `_project/project_guard_program.py:68`
pub fn prepare_program(
    preparation: &Arc<GuardedPreparation>,
    binding: Option<Arc<ExecutionBinding>>,
    refinement: Option<Arc<RefinedQuery>>,
) -> Result<Arc<GuardProgram>, Raised> {
    entry(|| {
        verify_preparation(preparation)?;
        let obligations = obligations_of(preparation);
        let output = match &refinement {
            None => prepare_guarded_output(preparation, binding).map_err(results_raised)?,
            Some(refinement) => refinement.output.clone(),
        };
        let mut subjects = Vec::new();
        for (i, obligation) in obligations.iter().enumerate() {
            for (j, reference) in obligation.joins().iter().enumerate() {
                let matches = boundary_units(&output, reference);
                if matches.len() != 1 {
                    return Err(value_error("GUARD_MATCHING_BOUNDARY"));
                }
                let unit = matches[0].clone();
                subjects.push(Arc::new(GuardSubject {
                    obligation: obligation.clone(),
                    request_position: i as i64,
                    boundary_position: j as i64,
                    inputs: unit.inputs.clone(),
                    unit,
                }));
            }
        }
        let reserved = reserved_names(preparation.artifact.fields(), &output)?;
        let (mut prefix, mut suffix) = ("__pietto_guard_".to_owned(), 0);
        while reserved.iter().any(|name| name.starts_with(&prefix)) {
            suffix += 1;
            prefix = format!("__pietto_guard_{suffix}_");
        }
        let source_reads = source_read_columns(&output).map_err(results_raised)?;
        let program = Arc::new(GuardProgram {
            preparation: preparation.clone(),
            output,
            refinement,
            subjects,
            prefix,
            source_reads,
        });
        verify_program(&program)?;
        Ok(program)
    })
}

/// py: `_project/project_guard_program.py:115`
/// Syntax construction is not live permission to omit any other subject: the owning runtime must
/// separately prove its complete disposition vector.
pub fn statement_for(
    program: &Arc<GuardProgram>,
    kind: &str,
    subjects: Option<Vec<Arc<GuardSubject>>>,
) -> Result<Arc<GuardStatement>, Raised> {
    entry(|| {
        verify_program(program)?;
        if !["guard", "combined", "data"].contains(&kind) {
            return Err(value_error("GUARD_STATEMENT_KIND"));
        }
        let selected = match subjects {
            Some(subjects) => subjects,
            None => (program.subjects.iter())
                .filter(|subject| pure_static_proofs(program, subject).is_empty())
                .cloned()
                .collect(),
        };
        if (selected.iter())
            .any(|subject| !program.subjects.iter().any(|s| Arc::ptr_eq(s, subject)))
        {
            return Err(value_error("GUARD_STATEMENT_SUBJECT"));
        }
        let control = |kind: &str| {
            Arc::new(GuardControl {
                kind: kind.to_owned(),
                value: 1,
            })
        };
        Ok(Arc::new(GuardStatement {
            program: program.clone(),
            kind: kind.to_owned(),
            subjects: selected,
            controls: vec![control("witness_limit"), control("second_match_offset")],
        }))
    })
}

/// py: `_project/project_guard_program.py:139`
/// Only upstream-verified source-independent bounds need no native evidence.
pub fn pure_static_proofs(program: &GuardProgram, subject: &GuardSubject) -> Vec<Proof> {
    let proofs: Vec<(Proof, PlanRef, Vec<PlanRef>)> = match program.preparation.artifact.fields() {
        ArtifactFields::Project(a) => (a.request.plan())
            .unwrap_or_else(|error| panic!("{}: {}", error.class, error.message))
            .single_match_proofs
            .iter()
            .map(|p| {
                let joins = p.joins.iter().cloned().map(PlanRef::Project).collect();
                (
                    Proof::Project(p.clone()),
                    PlanRef::Project(p.obligation.clone()),
                    joins,
                )
            })
            .collect(),
        ArtifactFields::Compiled(a) => (a.request.plan().single_match_proofs.iter())
            .map(|p| {
                let joins = p.joins.iter().cloned().map(PlanRef::Compiled).collect();
                (
                    Proof::Compiled(p.clone()),
                    PlanRef::Compiled(p.obligation.clone()),
                    joins,
                )
            })
            .collect(),
    };
    let obligation = subject.obligation.r#ref();
    (proofs.into_iter())
        .filter(|(proof, of, joins)| {
            *of == obligation
                && joins.iter().any(|join| joins_at(&subject.unit, join))
                && matches!(proof_kind(proof), Kind::RightLimit | Kind::RightGlobal)
        })
        .map(|(proof, _, _)| proof)
        .collect()
}

/// py: `_project/project_guard_program.py:156`
pub fn proof_kind(proof: &Proof) -> Kind {
    match proof {
        Proof::Project(proof) => proof.source.source.kind,
        Proof::Compiled(proof) => proof.source.kind,
    }
}
