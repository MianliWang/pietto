//! Mirror of `pietto._project.project_refinement` (`src/pietto/_project/project_refinement.py`, 527 lines; Pietto 191f0eed).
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

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission_ast::{
    Producer, Unit, ValueRoot, compiled_statement_units, inline_body, row_value_roots,
    statement_units as written_units,
};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::project_sql_emission_rows::{RowValue, SQLBlockRead, value_nodes};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;

use pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    Address, NOW_OPERATOR, Record, Records, Value as CompiledValue, at, compiled_grouping_sets,
    selected_relations,
};
use pietto_semantic::semantic::window_stages::is_measure_part;

use crate::_project::project_execution_binding_verification::verify_binding;
use crate::_project::project_execution_source::{
    RetainedSourceRequirement, requirement_state, verify_requirement,
};
use crate::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, schema_raised,
};
use crate::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact, ValueError,
};

/// py: `_project/project_refinement.py:25`
/// Caller opt-in before any attempt; no mutable chooser or callback.
#[derive(Debug)]
pub struct TieRefinement {
    pub choice: String,
}
impl Default for TieRefinement {
    fn default() -> Self {
        Self {
            choice: "structural_occurrence_ascending".to_owned(),
        }
    }
}
impl PartialEq for TieRefinement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for TieRefinement {}
impl std::hash::Hash for TieRefinement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_refinement.py:32`
pub struct UnitRefinement {
    /// The output unit this refinement lowers (`output.units[address]`).
    pub original: pietto_results::_project::project_result_output::OutputUnit,
    pub address: i64,
    pub rule: String,
    pub dependencies: Vec<i64>,
    pub ctes: Vec<std::sync::Arc<crate::_project::project_refinement_rendering::CTE>>,
    pub terminal: String,
    pub public_names: Vec<String>,
    pub key_names: Vec<String>,
    pub coordinates: Vec<std::sync::Arc<crate::_project::project_refinement_order::Coordinate>>,
    pub order_names: Vec<String>,
    pub order_coordinates:
        Vec<std::sync::Arc<crate::_project::project_refinement_order::Coordinate>>,
    pub orders: Vec<crate::_project::project_refinement_order::KeyOrder>,
    pub capacity: String,
}
impl PartialEq for UnitRefinement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for UnitRefinement {}
impl std::hash::Hash for UnitRefinement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_refinement.py:49`
pub struct RefinedQuery {
    /// The original artifact (never re-rendered).
    pub original: Artifact,
    pub output: std::sync::Arc<pietto_results::_project::project_result_output::GeneralOutput>,
    pub policy: std::sync::Arc<crate::_project::project_refinement::TieRefinement>,
    pub sources:
        Vec<std::sync::Arc<crate::_project::project_execution_source::RetainedSourceRequirement>>,
    pub source_states: Vec<Option<crate::_project::project_execution_source::RequirementState>>,
    pub units: Vec<std::sync::Arc<crate::_project::project_refinement::UnitRefinement>>,
    pub statement: std::sync::Arc<crate::_project::project_refinement_rendering::Statement>,
    pub prefix: String,
    /// `(i, column)` of each output column.
    pub erasure: Vec<(i64, pietto_results::_project::project_result_output::Column)>,
}
impl PartialEq for RefinedQuery {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RefinedQuery {}
impl std::hash::Hash for RefinedQuery {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_refinement.py:62`
/// Private proof that one live caller supplied this R2 refinement.
pub struct LiveR2Witness {
    pub template: Arc<ExecutionTemplate>,
    pub binding: Arc<ExecutionBinding>,
    pub refinement: Arc<RefinedQuery>,
    pub requirements: Vec<Arc<RetainedSourceRequirement>>,
    pub reanchored: bool,
}

/// py: `_project/project_refinement.py:72`
/// The witnesses `prepare_live_r2_refinement` issued and some caller still holds (Python's
/// `WeakSet`, membership by identity): a constructed or copied witness is never in it.
pub static _LIVE_R2_WITNESSES: std::sync::Mutex<Vec<std::sync::Weak<LiveR2Witness>>> =
    std::sync::Mutex::new(Vec::new());

fn issued(witness: &Arc<LiveR2Witness>) -> bool {
    let witnesses = _LIVE_R2_WITNESSES.lock().unwrap_or_else(|e| e.into_inner());
    (witnesses.iter()).any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(witness)))
}

fn issue(witness: &Arc<LiveR2Witness>) {
    let mut witnesses = _LIVE_R2_WITNESSES.lock().unwrap_or_else(|e| e.into_inner());
    witnesses.retain(|w| w.strong_count() > 0);
    witnesses.push(Arc::downgrade(witness));
}

/// py: `_project/project_refinement.py:75`
/// Exact ordered complete collection; repeated uses share their source root.
///
/// # Errors
/// `ValueError` REFINEMENT_SOURCE_*, or `verify_requirement`'s `SourceAdmissionError`.
pub fn verify_sources(
    requirements: &[Arc<RetainedSourceRequirement>],
    sources: &[Arc<BoundSource>],
    family: &str,
) -> Result<(), Raised> {
    if requirements.len() != sources.len() {
        return Err(Raised::value_error("REFINEMENT_SOURCE_CLOSURE"));
    }
    for (requirement, source) in requirements.iter().zip(sources) {
        if !Arc::ptr_eq(&requirement.source, source) {
            return Err(Raised::value_error("REFINEMENT_SOURCE_CORRESPONDENCE"));
        }
        verify_requirement(Some(requirement), sources, family)
            .map_err(|e| Raised::new("SourceAdmissionError", &e.0))?;
    }
    // This set checks live root duplication only; its values never become
    // coordinates, structural addresses, or reopen authority.
    let roots: std::collections::BTreeSet<*const BoundSource> = requirements
        .iter()
        .map(|s| Arc::as_ptr(&s.source))
        .collect();
    if roots.len() != requirements.len() {
        return Err(Raised::value_error("REFINEMENT_DUPLICATE_SOURCE"));
    }
    Ok(())
}

/// py: `_project/project_refinement.py:92`
///
/// # Errors
/// `ValueError` REFINEMENT_POLICY, COMPILED_REFINEMENT_REQUIREMENTS, `verify_sources`',
/// `refuse_block_reads`', `lower`'s and `verify_refinement`'s refusals; `prepare_output`'s.
pub fn prepare_refinement(
    artifact: &Artifact,
    sources: &[Arc<RetainedSourceRequirement>],
    policy: &Arc<TieRefinement>,
    output: Option<Arc<pietto_results::_project::project_result_output::GeneralOutput>>,
    binding: Option<Arc<ExecutionBinding>>,
) -> Result<Arc<RefinedQuery>, Raised> {
    if policy.choice != "structural_occurrence_ascending" {
        return Err(Raised::value_error("REFINEMENT_POLICY"));
    }
    if compiled(artifact).is_some() {
        let expected = compiled_source_requirements(artifact)?;
        if !same_states(&states(sources), &states(&expected)) {
            return Err(Raised::value_error("COMPILED_REFINEMENT_REQUIREMENTS"));
        }
    }
    _prepare_refinement(artifact, sources, policy, output, binding)
}

fn states(
    items: &[Arc<RetainedSourceRequirement>],
) -> Vec<Option<crate::_project::project_execution_source::RequirementState>> {
    items.iter().map(|s| requirement_state(Some(s))).collect()
}

/// Python's `==` of two `requirement_state` tuples: every field but the requirement itself,
/// which Rust's state also carries (the source by identity, the rest by value).
pub(crate) fn same_states(
    a: &[Option<crate::_project::project_execution_source::RequirementState>],
    b: &[Option<crate::_project::project_execution_source::RequirementState>],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (None, None) => true,
            (Some(x), Some(y)) => Arc::ptr_eq(&x.1, &y.1) && x.2 == y.2 && x.3 == y.3 && x.4 == y.4,
            _ => false,
        })
}

/// py: `_project/project_refinement.py:136`
/// The operands of one WHERE value's AND tree, in source order.
pub fn conjuncts(ast: &Ast, value: &RowValue) -> Vec<RowValue> {
    match value {
        RowValue::SQLOperation(op)
            if op.kind == "logical" && op.original.operator(ast) == Some("and") =>
        {
            op.operands.iter().flat_map(|o| conjuncts(ast, o)).collect()
        }
        _ => vec![value.clone()],
    }
}

/// py: `_project/project_refinement.py:149`
/// `(read, negated)` when `value` is a `[not] any(...)` test that R2 refines as it refines a
/// semi or anti JOIN: a correlated `exists` read of a source or relation that R2 reads as an
/// input, whose predicate reads no other block; otherwise None.
pub fn existence_test(value: &RowValue) -> Option<(Arc<SQLBlockRead>, bool)> {
    let negated = matches!(value, RowValue::SQLOperation(op) if op.kind == "not");
    let read = match value {
        RowValue::SQLOperation(op) if negated => op.operands.first()?,
        _ => value,
    };
    let RowValue::SQLBlockRead(read) = read else {
        return None;
    };
    let predicate = read.predicate.as_ref()?;
    let inline = matches!(&read.target.producer, Producer::Unit(unit) if inline_body(unit));
    let nested = (value_nodes(predicate).iter()).any(|n| matches!(n, RowValue::SQLBlockRead(_)));
    (read.kind == "exists" && !inline && !nested).then(|| (read.clone(), negated))
}

/// py: `_project/project_refinement.py:172`
/// The reads of the `[not] any(...)` conjuncts R2 refines in one WHERE.
pub fn existence_reads(ast: &Ast, value: &RowValue) -> Vec<Arc<SQLBlockRead>> {
    (conjuncts(ast, value).iter())
        .filter_map(|conjunct| existence_test(conjunct).map(|found| found.0))
        .collect()
}

/// The relations of the emitted statement in order; none for a single SELECT without them.
pub(crate) fn statement_units(artifact: &Artifact) -> &[Unit] {
    match artifact.fields() {
        ArtifactFields::Project(base) => match &base.ast {
            Q::SQLSelect(_) => &[],
            query => written_units(&base.arena, query),
        },
        ArtifactFields::Compiled(base) => compiled_statement_units(&base.ast),
    }
}

/// py: `_project/project_refinement.py:181`
/// R2 has no proven row coordinates for an expression block read yet, except a `[not] any(...)`
/// conjunct of a WHERE (`existence_test`), which only filters the rows it keeps, as a semi or
/// anti JOIN does. The complete source closure, including every source reached only through
/// such a read, is checked first; the refusal precedes any connection.
pub fn refuse_block_reads(artifact: &Artifact) -> Result<(), ValueError> {
    let empty = Ast::default();
    let units = statement_units(artifact);
    let arena = match artifact.fields() {
        ArtifactFields::Project(base) => &*base.arena,
        // A compiled AST's originals read no project arena.
        ArtifactFields::Compiled(_) => &empty,
    };
    let refined: Vec<Arc<SQLBlockRead>> = (units.iter())
        .filter_map(|unit| match unit {
            Unit::Row(body) => body.predicate.as_ref(),
            _ => None,
        })
        .flat_map(|predicate| existence_reads(arena, &predicate.value))
        .collect();
    let unrefined = (row_value_roots(units).into_iter())
        .flat_map(|root| match root {
            ValueRoot::Value(value) | ValueRoot::Again(value) => value_nodes(&value),
            ValueRoot::Window(_) => Vec::new(),
        })
        .any(|node| {
            matches!(&node, RowValue::SQLBlockRead(read) if !refined.iter().any(|r| Arc::ptr_eq(r, read)))
        });
    if unrefined {
        return Err(ValueError::new("REFINEMENT_EXPRESSION_BLOCK_READ"));
    }
    // A LATERAL JOIN input (a let with capture lines) has no row coordinates.
    if (units.iter()).any(|unit| {
        matches!(unit, Unit::Join(join) if matches!(&join.inputs.1.producer, Producer::Unit(u) if inline_body(u)))
    }) {
        return Err(ValueError::new("REFINEMENT_LATERAL_JOIN"));
    }
    Ok(())
}

/// py: `_project/project_refinement.py:221`
/// Validate the current live template before an R2-only refinement.
///
/// # Errors
/// `verify_binding`'s; `ValueError` PUBLIC_R2_BINDING_TEMPLATE, PUBLIC_R2_COMPILED_ROOT,
/// PUBLIC_R2_RECOVERY_ROOT.
pub fn _live_root(
    template: &Arc<ExecutionTemplate>,
    binding: &ExecutionBinding,
    reanchor: bool,
) -> Result<Artifact, Raised> {
    verify_binding(binding)?;
    let same = Arc::ptr_eq(&binding.template, template);
    if !same && !reanchor {
        return Err(Raised::value_error("PUBLIC_R2_BINDING_TEMPLATE"));
    }
    let (Some(current), Some(stored)) = (compiled(&template.artifact), compiled(&binding.artifact))
    else {
        return Err(Raised::value_error("PUBLIC_R2_COMPILED_ROOT"));
    };
    if reanchor {
        let bundle =
            |r: &CompiledPreparedEmission| r.verification.completed.root.bundle.get().cloned();
        let stored = bundle(&stored);
        if stored.is_none() || bundle(&current) != stored {
            return Err(Raised::value_error("PUBLIC_R2_RECOVERY_ROOT"));
        }
    } else if !same {
        return Err(Raised::value_error("PUBLIC_R2_BINDING_TEMPLATE"));
    }
    Ok(binding.artifact.clone())
}

/// The compiled request of `artifact`, or None for a live one.
fn compiled(artifact: &Artifact) -> Option<Arc<CompiledPreparedEmission>> {
    match artifact.fields() {
        ArtifactFields::Compiled(a) => Some(a.request.clone()),
        ArtifactFields::Project(_) => None,
    }
}

/// `artifact.request.verification.completed.root` (AttributeError for a live artifact).
fn compiled_request(artifact: &Artifact) -> Result<Arc<CompiledPreparedEmission>, Raised> {
    compiled(artifact).ok_or_else(|| {
        Raised::new(
            "AttributeError",
            "'ProjectCompletedSemanticResult' object has no attribute 'root'",
        )
    })
}

/// py: `_project/project_refinement.py:254`
/// Whether the statement groups by a value that its own `let:` computes, or by several grouping
/// sets. R2 does not take these shapes yet (D70.05), so they are refused before any workspace or
/// connection.
///
/// # Errors
/// A missing record or field (`KeyError`, `ValueError`), or a live artifact.
pub fn _computed_group_key(artifact: &Artifact) -> Result<bool, Raised> {
    let request = compiled_request(artifact)?;
    let root = &request.verification.completed.root;
    let records = &root.records;
    let get = |record: &'_ Record, name: &str| record.get(name).cloned().map_err(schema_raised);
    let entry = records
        .get(&root.description.query)
        .ok_or_else(|| Raised::new("KeyError", "a record address"))?;
    for address in selected_relations(records, entry).map_err(schema_raised)? {
        let Some(address) = address.address() else {
            continue;
        };
        if address.kind != "aggregate" {
            continue;
        }
        // A total over a key has no value of it by which a page could name the row.
        let sets = compiled_grouping_sets(records, address).map_err(schema_raised)?;
        if !sets.is_empty() {
            return Ok(true);
        }
        let aggregate =
            at(records, &CompiledValue::Address(address.clone())).map_err(schema_raised)?;
        for key in get(aggregate, "keys")?.tuple().unwrap_or_default() {
            let key = at(records, key).map_err(schema_raised)?;
            let mut port = at(records, &get(key, "port")?).map_err(schema_raised)?;
            // A later `where:` or `let:` stage carries the key on by a read; the value is
            // computed where that read chain ends.
            while get(port, "source")?.kind().map_err(schema_raised)? == "read" {
                let read = at(records, &get(port, "source")?).map_err(schema_raised)?;
                port = at(records, &get(read, "port")?).map_err(schema_raised)?;
            }
            let unit = at(records, &get(port, "owner")?).map_err(schema_raised)?;
            if unit.address.kind == "row"
                && get(unit, "stage")? == CompiledValue::Str("let".to_owned())
                && get(unit, "owner")? == get(aggregate, "owner")?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether an ORDER BY key is computed for the order alone: a value that its projection holds
/// and no output shows. No recovery token has been qualified over such a coordinate.
fn _hidden_order_key(records: &Records) -> Result<bool, Raised> {
    let get = |record: &'_ Record, name: &str| record.get(name).cloned().map_err(schema_raised);
    for (address, record) in records {
        if address.kind != "result" {
            continue;
        }
        let read_port = |read: &CompiledValue| {
            let read = at(records, read).map_err(schema_raised)?;
            get(read, "port")
        };
        let listed = |field: &str| {
            Ok::<_, Raised>(
                get(record, field)?
                    .tuple()
                    .ok_or_else(|| Raised::value_error("COMPILED_RESULT_ORDER"))?
                    .to_vec(),
            )
        };
        let shown = (listed("projection")?.iter())
            .map(read_port)
            .collect::<Result<Vec<_>, _>>()?;
        for entry in listed("ordering")? {
            let Some([read, ..]) = entry.tuple() else {
                return Err(Raised::value_error("COMPILED_RESULT_ORDER"));
            };
            let port = read_port(read)?;
            let source = get(at(records, &port).map_err(schema_raised)?, "source")?;
            if source.kind().map_err(schema_raised)? != "read" && !shown.contains(&port) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether a query of the statement computes its measures in SELECTs of their own: no recovery token
/// has been qualified over rows that several aggregated relations join by their group.
fn _measure_plan(records: &Records) -> Result<bool, Raised> {
    for (address, record) in records {
        if address.kind == "declaration"
            && let CompiledValue::Str(name) = record.get("label").map_err(schema_raised)?
            && is_measure_part(name)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// py: `_project/project_refinement.py:284`
/// The R2 checks of the template's own structure, which read no value; a policy refinement's
/// complete requirements, or None.
///
/// # Errors
/// `ValueError` PUBLIC_R2_* and COMPILED_REFINEMENT_REQUIREMENTS, `verify_sources`' and
/// `compiled_source_requirements`' refusals.
pub fn _live_shape(
    artifact: &Artifact,
    requirements: &[Arc<RetainedSourceRequirement>],
) -> Result<Option<Vec<Arc<RetainedSourceRequirement>>>, Raised> {
    let request = compiled_request(artifact)?;
    let records = &request.verification.completed.root.records;
    if _measure_plan(records)? {
        return Err(Raised::value_error("PUBLIC_R2_MEASURE_PLAN"));
    }
    if pietto_emit::_project::project_sql_emission_paired::compiled_form(records).is_some() {
        // A paired statement opens only as its own form, never refined.
        return Err(Raised::value_error("PUBLIC_R2_PAIRED_FORM"));
    }
    let mut fields = request.sources.iter().flat_map(|source| &source.fields);
    if fields.any(|field| enums::contracted(field).is_some()) {
        // No page reads an `enum` in the order of its declaration.
        return Err(Raised::value_error("PUBLIC_R2_UNQUALIFIED_FORM"));
    }
    if !crate::_project::project_execution_nested::collection_operations(records).is_empty() {
        // A collected child row has no recovery coordinate in Phase71.
        return Err(Raised::value_error("PUBLIC_R2_COLLECTION"));
    }
    if request.family == "mysql" && _compiled_now(artifact)? {
        // MySQL R2 has no qualified statement time yet.
        return Err(Raised::value_error("PUBLIC_R2_STATEMENT_SNAPSHOT"));
    }
    if _computed_group_key(artifact)? {
        return Err(Raised::value_error("PUBLIC_R2_COMPUTED_GROUP_KEY"));
    }
    if _hidden_order_key(records)? {
        return Err(Raised::value_error("PUBLIC_R2_ORDER_KEY"));
    }
    if records.keys().any(|address| address.kind == "values") {
        // A fixed VALUES row has no source position or token column, so no recovery coordinate
        // can identify it, even beside a physical source.
        return Err(Raised::value_error("PUBLIC_R2_VALUES_COORDINATE_BASIS"));
    }
    if records
        .keys()
        .any(|address| address.kind == "table_function")
    {
        // A generated series row has no source position or token column either.
        return Err(Raised::value_error(
            "PUBLIC_R2_TABLE_FUNCTION_COORDINATE_BASIS",
        ));
    }
    let policy =
        at(records, &CompiledValue::Address(Address::new("policy", 0))).map_err(schema_raised)?;
    if *policy.get("refinement").map_err(schema_raised)? != CompiledValue::None {
        let expected = compiled_source_requirements(artifact)?;
        if !same_states(&states(requirements), &states(&expected)) {
            return Err(Raised::value_error("COMPILED_REFINEMENT_REQUIREMENTS"));
        }
        return Ok(Some(expected));
    }
    verify_sources(requirements, &request.sources, &request.family)?;
    Ok(None)
}

/// py: `_project/project_refinement.py:326`
/// Whether the compiled records of `artifact` read `now()`.
///
/// # Errors
/// A live artifact, or an operation record without its operator.
pub fn _compiled_now(artifact: &Artifact) -> Result<bool, Raised> {
    let request = compiled_request(artifact)?;
    let now = CompiledValue::Tuple(vec![
        CompiledValue::Str(NOW_OPERATOR.0.to_owned()),
        CompiledValue::Str(NOW_OPERATOR.1.to_owned()),
    ]);
    for (address, record) in &request.verification.completed.root.records {
        if address.kind == "operation" && *record.get("operator").map_err(schema_raised)? == now {
            return Ok(true);
        }
    }
    Ok(false)
}

/// py: `_project/project_refinement.py:338`
/// `prepare_live_r2_refinement`'s checks for a template without a binding, its shape refusals
/// included; none reads a value.
///
/// # Errors
/// `ValueError` PUBLIC_R2_COMPILED_ROOT, `_live_shape`'s and `refuse_block_reads`' refusals.
pub fn check_live_r2_refinement(
    template: &ExecutionTemplate,
    requirements: &[Arc<RetainedSourceRequirement>],
) -> Result<(), Raised> {
    if compiled(&template.artifact).is_none() {
        return Err(Raised::value_error("PUBLIC_R2_COMPILED_ROOT"));
    }
    _live_shape(&template.artifact, requirements)?;
    refuse_block_reads(&template.artifact).map_err(|e| Raised::value_error(&e.0))
}

/// py: `_project/project_refinement.py:349`
/// Create the sole non-policy compiled refinement authority. `template` is retained by the
/// public live entry; recovery binds the stored copy only after its current caller template and
/// trust records were checked, so it uses the narrow re-anchor case. A policy refinement gives
/// no witness.
///
/// # Errors
/// `_live_root`'s, `_live_shape`'s, `prepare_guarded_output`'s, the refinement's and, on
/// PostgreSQL, `_readable_first_page`'s refusals.
pub fn prepare_live_r2_refinement(
    template: &Arc<ExecutionTemplate>,
    binding: &Arc<ExecutionBinding>,
    requirements: &[Arc<RetainedSourceRequirement>],
    reanchor: bool,
) -> Result<(Arc<RefinedQuery>, Option<Arc<LiveR2Witness>>), Raised> {
    use crate::_project::project_execution::results_raised;
    let artifact = _live_root(template, binding, reanchor)?;
    let expected = _live_shape(&artifact, requirements)?;
    let output = match &binding.guarded {
        Some(guarded) => Some(
            crate::_project::project_guard_preparation::prepare_guarded_output(
                guarded,
                Some(binding.clone()),
            )
            .map_err(results_raised)?,
        ),
        None => None,
    };
    let policy = Arc::new(TieRefinement::default());
    let readable = |value: &RefinedQuery| match value.original.fields().family() {
        "mysql" => Ok(()),
        _ => _readable_first_page(value),
    };
    if let Some(expected) = expected {
        let value =
            prepare_refinement(&artifact, &expected, &policy, output, Some(binding.clone()))?;
        readable(&value)?;
        return Ok((value, None));
    }
    let value = _prepare_refinement(
        &artifact,
        requirements,
        &policy,
        output,
        Some(binding.clone()),
    )?;
    readable(&value)?;
    let witness = Arc::new(LiveR2Witness {
        template: template.clone(),
        binding: binding.clone(),
        refinement: value.clone(),
        requirements: requirements.to_vec(),
        reanchored: reanchor,
    });
    issue(&witness);
    Ok((value, Some(witness)))
}

/// py: `_project/project_refinement.py:387`
/// Any valid statement time renders the same SQL shape as the recorded one.
pub const _TRIAL_CLOCK: &str = "2000-01-01 00:00:00.000000";

/// Python's `except ValueError`: the classes this layer raises that subclass it.
fn is_value_error(class: &str) -> bool {
    [
        "ValueError",
        "SourceAdmissionError",
        "BindingError",
        "ExecutionError",
        "ResultError",
        "ScalarMeaningError",
        "CompiledError",
        "UnicodeDecodeError",
        "UnicodeEncodeError",
    ]
    .contains(&class)
}

/// py: `_project/project_refinement.py:390`
/// Refuse, last in preparation, a query whose first page its server cannot take or writes a value
/// of the query otherwise than the emitted SQL, and a PostgreSQL query whose first page R2 does not
/// read: that page would fail closed after a workspace and a connection, as it still does on MySQL
/// (PL.106). There a form that no native qualification covers is refused before this (D77.67), so
/// its caller asks for it.
///
/// # Errors
/// `reads_now`'s; `ValueError` REFINEMENT_RESOURCE_LIMIT for a page past the limits of its server;
/// REFINEMENT_NATIVE_SQL when the first page does not render, verify or keep the emitted forms with
/// a `ValueError`.
pub fn _readable_first_page(value: &RefinedQuery) -> Result<(), Raised> {
    use crate::_project::project_refinement_forms::same_forms;
    use crate::_project::project_refinement_rendering::render;
    use crate::_project::project_refinement_verification::{page_syntax, reads_now, verify_native};
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_sql::sql::server_limits::{MAX_NESTING, excess, size};
    let mysql = value.original.fields().family() == "mysql";
    // One that the emitted SQL alone holds is a part that no page knows (`same_forms`).
    let now = !mysql && reads_now(value)?;
    let clock = now.then(|| PyValue::Str(pyvalue::PyStr::from(_TRIAL_CLOCK)));
    // Whether the server takes the page.
    let first = || -> Result<bool, Raised> {
        let (statement, controls) = page_syntax(value, None, 1)?;
        let native = render(
            &Arc::new(statement),
            &value.original,
            &controls,
            None,
            clock.as_ref(),
        )?;
        // R2 admits no MySQL source but a view, whose own SELECT stands inside those of the page.
        if excess(&native.sql, mysql).is_some()
            || mysql && size(&native.sql, mysql).nesting >= MAX_NESTING
        {
            return Ok(false);
        }
        verify_native(&native, value, None, Some(1), clock.as_ref())?;
        same_forms(
            &native.statement,
            &value.original,
            &controls,
            clock.as_ref(),
        )?;
        Ok(true)
    };
    match first() {
        Ok(true) => Ok(()),
        Ok(false) => Err(Raised::value_error("REFINEMENT_RESOURCE_LIMIT")),
        Err(raised) if mysql && is_value_error(raised.class) => match raised.message.as_str() {
            "REFINEMENT_EMITTED_FORM" => Err(Raised::value_error("REFINEMENT_NATIVE_SQL")),
            "REFINEMENT_RESOURCE_LIMIT" => Err(raised),
            // A later check or the page itself refuses it.
            _ => Ok(()),
        },
        Err(raised) if is_value_error(raised.class) => {
            Err(Raised::value_error("REFINEMENT_NATIVE_SQL"))
        }
        Err(raised) => Err(raised),
    }
}

/// py: `_project/project_refinement.py:418`
/// The shared checked construction; public callers use the narrow wrappers.
///
/// # Errors
/// `ValueError` REFINEMENT_POLICY, `prepare_output`'s, `verify_sources`', `refuse_block_reads`',
/// `lower`'s and `verify_refinement`'s refusals.
pub fn _prepare_refinement(
    artifact: &Artifact,
    sources: &[Arc<RetainedSourceRequirement>],
    policy: &Arc<TieRefinement>,
    output: Option<Arc<pietto_results::_project::project_result_output::GeneralOutput>>,
    binding: Option<Arc<ExecutionBinding>>,
) -> Result<Arc<RefinedQuery>, Raised> {
    use crate::_project::project_execution::results_raised;
    use crate::_project::project_refinement_lowering::lower;
    use crate::_project::project_refinement_verification::verify_refinement;
    if policy.choice != "structural_occurrence_ascending" {
        return Err(Raised::value_error("REFINEMENT_POLICY"));
    }
    let output = match output {
        Some(output) => output,
        None => pietto_results::_project::project_result_output::prepare_output(
            &artifact.held(),
            binding.map(|b| b as pietto_results::_project::project_result_output::Upward),
        )
        .map_err(results_raised)?,
    };
    let fields = artifact.fields();
    verify_sources(sources, fields.sources(), fields.family())?;
    refuse_block_reads(artifact).map_err(|e| Raised::value_error(&e.0))?;
    let (units, statement, prefix) = lower(&output, sources)?;
    let erasure = output
        .columns
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, c)| (i as i64, c))
        .collect();
    let value = Arc::new(RefinedQuery {
        original: artifact.clone(),
        output,
        policy: policy.clone(),
        sources: sources.to_vec(),
        source_states: states(sources),
        units,
        statement,
        prefix,
        erasure,
    });
    verify_refinement(&value)?;
    Ok(value)
}

/// py: `_project/project_refinement.py:448`
/// Reject constructed, copied, stale and cross-request R2 witnesses.
///
/// # Errors
/// `ValueError` PUBLIC_R2_WITNESS, PUBLIC_R2_WITNESS_CORRESPONDENCE; `verify_binding`'s,
/// `_live_root`'s and `verify_sources`' refusals.
pub fn verify_live_r2_witness(
    witness: &Arc<LiveR2Witness>,
    request: &crate::_project::project_refinement_enumeration::RefinedExecutionRequest,
) -> Result<(), Raised> {
    if !issued(witness) {
        return Err(Raised::value_error("PUBLIC_R2_WITNESS"));
    }
    verify_binding(&witness.binding)?;
    let execution = &request.execution;
    if !(execution.binding.as_ref()).is_some_and(|b| Arc::ptr_eq(b, &witness.binding))
        || !Arc::ptr_eq(&witness.refinement, &request.refinement)
        || !(execution.output.as_ref()).is_some_and(|o| Arc::ptr_eq(o, &witness.refinement.output))
        || !witness.binding.artifact.same(&execution.artifact)
        || witness.refinement.sources != witness.requirements
    {
        return Err(Raised::value_error("PUBLIC_R2_WITNESS_CORRESPONDENCE"));
    }
    _live_root(&witness.template, &witness.binding, witness.reanchored)?;
    let fields = witness.binding.artifact.fields();
    verify_sources(&witness.requirements, fields.sources(), fields.family())
}

/// py: `_project/project_refinement.py:471`
/// Rebind the complete immutable descriptions to this fresh artifact only.
///
/// # Errors
/// `ValueError` COMPILED_REFINEMENT_ROOT/POLICY/SOURCES, `verify_sources`' refusals, a missing
/// record or field.
pub fn compiled_source_requirements(
    artifact: &Artifact,
) -> Result<Vec<Arc<RetainedSourceRequirement>>, Raised> {
    let Some(request) = compiled(artifact) else {
        return Err(Raised::value_error("COMPILED_REFINEMENT_ROOT"));
    };
    let root = &request.verification.completed.root;
    let records = &root.records;
    let get = |record: &'_ Record, name: &str| record.get(name).cloned().map_err(schema_raised);
    let policy =
        at(records, &CompiledValue::Address(Address::new("policy", 0))).map_err(schema_raised)?;
    if get(policy, "refinement")?
        != CompiledValue::Str("structural_occurrence_ascending".to_owned())
    {
        return Err(Raised::value_error("COMPILED_REFINEMENT_POLICY"));
    }
    let entry = records
        .get(&root.description.query)
        .ok_or_else(|| Raised::new("KeyError", "a record address"))?;
    let active = selected_relations(records, entry).map_err(schema_raised)?;
    let sources: Vec<&Address> = (records.of("source").map(|record| &record.address))
        .filter(|a| active.contains(&CompiledValue::Address((*a).clone())))
        .collect();
    if sources.len() != request.sources.len() {
        return Err(Raised::value_error("COMPILED_REFINEMENT_SOURCES"));
    }
    let text = |value: CompiledValue| match value {
        CompiledValue::Str(text) => Ok(text),
        _ => Err(Raised::new("TypeError", "not a str")),
    };
    let mut requirements = Vec::new();
    for address in get(policy, "sources")?.tuple().unwrap_or_default() {
        let r = at(records, address).map_err(schema_raised)?;
        let source = get(r, "source")?;
        let index = (sources.iter())
            .position(|a| source.address() == Some(*a))
            .ok_or_else(|| Raised::new("KeyError", "a source address"))?;
        let registry = get(r, "registry")?;
        let registry = registry.tuple().unwrap_or_default();
        let (Some(namespace), Some(name)) = (registry.first(), registry.get(1)) else {
            return Err(Raised::new("IndexError", "tuple index out of range"));
        };
        requirements.push(Arc::new(RetainedSourceRequirement {
            source: request.sources[index].clone(),
            provider: text(get(r, "provider")?)?,
            version: text(get(r, "version")?)?,
            revision: text(get(r, "revision")?)?,
            registry_namespace: text(namespace.clone())?,
            registry_name: text(name.clone())?,
            definition: text(get(r, "definition")?)?,
            token_columns: (get(r, "tokens")?.tuple().unwrap_or_default().iter())
                .map(|t| text(t.clone()))
                .collect::<Result<_, _>>()?,
            role: text(get(r, "role")?)?,
            provider_guarantee: text(get(r, "guarantee")?)?,
        }));
    }
    verify_sources(&requirements, &request.sources, &request.family)?;
    Ok(requirements)
}

/// py: `_project/project_refinement.py:512`
/// The policy refinement of a compiled artifact, over its own retained requirements.
///
/// # Errors
/// `ValueError` COMPILED_REFINEMENT_GUARD, `prepare_output`'s or `prepare_guarded_output`'s,
/// `compiled_source_requirements`' and `prepare_refinement`'s refusals.
pub fn prepare_compiled_refinement(
    artifact: &Artifact,
    binding: Option<Arc<ExecutionBinding>>,
    guarded: Option<&Arc<crate::_project::project_guard_preparation::GuardedPreparation>>,
) -> Result<Arc<RefinedQuery>, Raised> {
    use crate::_project::project_execution::results_raised;
    pietto_project_base::_project::project_verification_scope::entry(|| {
        let output = match guarded {
            None => pietto_results::_project::project_result_output::prepare_output(
                &artifact.held(),
                (binding.clone())
                    .map(|b| b as pietto_results::_project::project_result_output::Upward),
            ),
            Some(guarded) => {
                if !guarded.artifact.same(artifact) {
                    return Err(Raised::value_error("COMPILED_REFINEMENT_GUARD"));
                }
                crate::_project::project_guard_preparation::prepare_guarded_output(
                    guarded,
                    binding.clone(),
                )
            }
        }
        .map_err(results_raised)?;
        let requirements = compiled_source_requirements(artifact)?;
        prepare_refinement(
            artifact,
            &requirements,
            &Arc::new(TieRefinement::default()),
            Some(output),
            binding,
        )
    })
}
