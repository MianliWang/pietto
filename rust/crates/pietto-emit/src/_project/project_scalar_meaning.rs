//! Mirror of `pietto._project.project_scalar_meaning` (`src/pietto/_project/project_scalar_meaning.py`, 555 lines; Pietto 191f0eed).
//!
//! The compiled path (`CompiledSQLPlanVerification`) is `_compiled_sources`,
//! `acquire_compiled_scalar_meaning`, `verify_compiled_scalar_meaning` and
//! `_compiled_output_entry`: Python's type dispatch, split by path.
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use pietto_ast::ast_nodes::{Ast, Expr, Id, LiteralValue, TypeExpr};
use pietto_ir::ir::model::SymbolNamespace;
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime};
use pietto_plan::_project::project_sql_plan::CompiledSQLPort;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPort};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_verification::{
    CompiledSQLPlanVerification, ProjectSQLPlanVerification, verify_compiled_sql_plan,
};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOr;
use pietto_project_base::_project::project_compiled_schema::{Address, Record, SchemaError, Value};
use pietto_project_core::_project::model::{ProjectResolvedType, ProjectResolvedTypeKind};
use pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference;
use pietto_project_core::_project::project_completed_semantics::CompiledScalarFact;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence;

use crate::_project::project_sql_emission_aggregation::function_name;
use crate::_project::project_sql_emission_ast::OrCompiled;
use crate::_project::project_sql_emission_rows::value_tag;
use crate::_project::project_sql_emission_scopes::expression_port;
use crate::py::{
    ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification,
    TimestampMeaningOrUUIDMeaning as Law,
};

type Ref = ProjectSQLPlanRef;

/// py: `_project/project_scalar_meaning.py:26` (a `ValueError`; `str(exc)` is the category)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScalarMeaningError {
    pub category: String,
}
impl ScalarMeaningError {
    /// py: line 27
    pub fn new(category: &str) -> Self {
        Self {
            category: category.to_owned(),
        }
    }
}
impl std::fmt::Display for ScalarMeaningError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.category)
    }
}

fn error<T>(category: &str) -> Result<T, ScalarMeaningError> {
    Err(ScalarMeaningError::new(category))
}

/// py: `_project/project_scalar_meaning.py:33`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimestampMeaning {
    pub calendar: String,
    pub resolution: String,
    pub timezone: String,
    pub lower: Vec<i64>,
    pub upper: Vec<i64>,
}
impl Default for TimestampMeaning {
    fn default() -> Self {
        Self {
            calendar: "proleptic_gregorian".into(),
            resolution: "microsecond".into(),
            timezone: "absent".into(),
            lower: vec![1000, 1, 1, 0, 0, 0, 0],
            upper: vec![9999, 12, 31, 23, 59, 59, 499999],
        }
    }
}

/// py: `_project/project_scalar_meaning.py:42`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UUIDMeaning {
    pub byte_order: String,
    pub byte_width: i64,
}
impl Default for UUIDMeaning {
    fn default() -> Self {
        Self {
            byte_order: "big_endian".into(),
            byte_width: 16,
        }
    }
}

/// A source port: the plan's, or the compiled plan's.
pub type SourcePort = OrCompiled<ProjectSQLPort, CompiledSQLPort>;

/// `entry.declared`: the field's `TypeExpr` (plan path) or its compiled field record.
#[derive(Clone)]
pub enum Declared {
    TypeExpr(Id<TypeExpr>),
    Record(Arc<Record>),
}
impl Declared {
    /// Python `is`.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::TypeExpr(a), Self::TypeExpr(b)) => a == b,
            (Self::Record(a), Self::Record(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// `entry.resolution`: the one module type resolution (plan path) or the port's compiled fact.
#[derive(Clone)]
pub enum Resolution {
    Module(Arc<ProjectResolvedModuleTypeReference>),
    Fact(Arc<CompiledScalarFact>),
}
impl Resolution {
    /// Python `is`.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Module(a), Self::Module(b)) => Arc::ptr_eq(a, b),
            (Self::Fact(a), Self::Fact(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// py: `_project/project_scalar_meaning.py:48`
pub struct ScalarMeaningEntry {
    pub ordinal: i64,
    pub source_port: SourcePort,
    pub declared: Declared,
    pub canonical: Arc<ProjectResolvedType>,
    pub resolution: Resolution,
    pub law: Law,
}
impl PartialEq for ScalarMeaningEntry {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ScalarMeaningEntry {}
impl std::hash::Hash for ScalarMeaningEntry {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl std::fmt::Debug for ScalarMeaningEntry {
    /// The dataclass repr: `source_port`, `declared`, `canonical`, `resolution` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScalarMeaningEntry")
            .field("ordinal", &self.ordinal)
            .field("law", &self.law)
            .finish()
    }
}

/// py: `_project/project_scalar_meaning.py:58`
pub struct ScalarMeaningBundle {
    pub verification: Verification,
    pub entries: Vec<Arc<ScalarMeaningEntry>>,
}
impl PartialEq for ScalarMeaningBundle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ScalarMeaningBundle {}
impl std::hash::Hash for ScalarMeaningBundle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_scalar_meaning.py:66`
#[derive(Debug)]
pub struct StatementClockMeaning {
    pub law: Arc<TimestampMeaning>,
}
impl PartialEq for StatementClockMeaning {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for StatementClockMeaning {}
impl std::hash::Hash for StatementClockMeaning {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_scalar_meaning.py:74`
pub static STATEMENT_CLOCK: LazyLock<Arc<StatementClockMeaning>> = LazyLock::new(|| {
    Arc::new(StatementClockMeaning {
        law: Arc::new(TimestampMeaning::default()),
    })
});

const fn naive(year: i32, month: u32, day: u32, time: [u32; 4]) -> Datetime {
    Datetime {
        date: Date { year, month, day },
        hour: time[0],
        minute: time[1],
        second: time[2],
        microsecond: time[3],
        utcoffset: None,
    }
}

/// py: `_project/project_scalar_meaning.py:77`
pub const TIMESTAMP_LOWER: Datetime = naive(1000, 1, 1, [0, 0, 0, 0]);

/// py: `_project/project_scalar_meaning.py:78`
pub const TIMESTAMP_UPPER: Datetime = naive(9999, 12, 31, [23, 59, 59, 499999]);

/// py: `_project/project_scalar_meaning.py:79`
pub const EPOCH: Datetime = naive(1970, 1, 1, [0, 0, 0, 0]);

/// Days from 1970-01-01 to a proleptic Gregorian date (Hinnant's `days_from_civil`).
const fn days_from_civil(date: Date) -> i64 {
    let y = date.year as i64 - (date.month <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = date.month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + date.day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// py: `_project/project_scalar_meaning.py:82`
/// Naive datetimes only: every caller checks `tzinfo is None` first (Python's naive/aware
/// subtraction would raise TypeError).
pub const fn civil_ticks(value: &Datetime) -> i64 {
    let seconds = days_from_civil(value.date) * 86_400
        + value.hour as i64 * 3_600
        + value.minute as i64 * 60
        + value.second as i64;
    seconds * 1_000_000 + value.microsecond as i64
}

/// py: `_project/project_scalar_meaning.py:87`
pub const MIN_TIMESTAMP_TICKS: i64 = civil_ticks(&TIMESTAMP_LOWER);

/// py: `_project/project_scalar_meaning.py:88`
pub const MAX_TIMESTAMP_TICKS: i64 = civil_ticks(&TIMESTAMP_UPPER);

/// py: `_project/project_scalar_meaning.py:91`
/// The field types Python checks (`type(v) is str`, tuples of ints) hold by construction here.
pub fn verify_law(law: &Law, kind: &str) -> Result<(), ScalarMeaningError> {
    let valid = match (law, kind) {
        (Law::TimestampMeaning(law), "Timestamp") => **law == TimestampMeaning::default(),
        (Law::UUIDMeaning(law), "UUID") => **law == UUIDMeaning::default(),
        _ => false,
    };
    if valid { Ok(()) } else { error("MEANING_LAW") }
}

/// One `_sources` row: `(port, declared, canonical, resolution)`.
pub type Source = (SourcePort, Declared, Arc<ProjectResolvedType>, Resolution);

/// A compiled-path failure: the meaning law's own, or one the compiled plan's verifier and
/// record reads raise through (Python lets them escape `_sources`).
#[derive(Debug)]
pub enum CompiledMeaningError {
    Meaning(ScalarMeaningError),
    Compiled(SchemaError),
}
impl From<ScalarMeaningError> for CompiledMeaningError {
    fn from(error: ScalarMeaningError) -> Self {
        Self::Meaning(error)
    }
}
impl From<SchemaError> for CompiledMeaningError {
    fn from(error: SchemaError) -> Self {
        Self::Compiled(error)
    }
}

/// The entries `acquire_scalar_meaning` builds over `_sources` rows.
fn entries(sources: Vec<Source>) -> Vec<Arc<ScalarMeaningEntry>> {
    sources
        .into_iter()
        .enumerate()
        .map(|(i, (port, declared, canonical, resolution))| {
            let law = if canonical.name == "Timestamp" {
                Law::TimestampMeaning(Arc::new(TimestampMeaning::default()))
            } else {
                Law::UUIDMeaning(Arc::new(UUIDMeaning::default()))
            };
            Arc::new(ScalarMeaningEntry {
                ordinal: i as i64,
                source_port: port,
                declared,
                canonical,
                resolution,
                law,
            })
        })
        .collect()
}

/// `verify_scalar_meaning`'s entry loop over fresh `_sources` rows.
fn verify_entries(
    bundle: &ScalarMeaningBundle,
    sources: &[Source],
) -> Result<(), ScalarMeaningError> {
    if bundle.entries.len() != sources.len() {
        return error("MEANING_FIELDS");
    }
    for (ordinal, (entry, (port, declared, canonical, resolution))) in
        bundle.entries.iter().zip(sources).enumerate()
    {
        if entry.ordinal != ordinal as i64
            || entry.source_port != *port
            || !entry.declared.same(declared)
            || !Arc::ptr_eq(&entry.canonical, canonical)
            || !entry.resolution.same(resolution)
        {
            return error("MEANING_FIELDS");
        }
        verify_law(&entry.law, &canonical.name)?;
    }
    Ok(())
}

fn is_meaning_builtin(canonical: &ProjectResolvedType) -> bool {
    canonical.kind == ProjectResolvedTypeKind::Builtin
        && matches!(canonical.name.as_str(), "Timestamp" | "UUID")
}

/// The classes `_sources` catches from `inspect_project_sql_plan`.
const INSPECTION_CAUGHT: [&str; 5] = [
    "ValueError",
    "TypeError",
    "AttributeError",
    "IndexError",
    "KeyError",
];

/// py: `_project/project_scalar_meaning.py:117` (the plan path)
pub fn _sources(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Vec<Source>, ScalarMeaningError> {
    let PlanOr::ProjectSQLPlan(plan) = &verification.plan else {
        return error("MEANING_ROOT");
    };
    if let Err(raised) = inspect_project_sql_plan(ast, verification) {
        if !INSPECTION_CAUGHT.contains(&raised.class) {
            panic!("{}: {}", raised.class, raised.message);
        }
        return error("MEANING_ROOT");
    }
    let types = &verification
        .completed
        .semantic_result
        .module_type_source_resolutions;
    let mut result = Vec::new();
    for port in &plan.source_ports {
        let evidence = &port.field.evidence;
        let canonical = &evidence.resolved_type;
        if !is_meaning_builtin(canonical) {
            continue;
        }
        let declared = evidence.field_def.map(|field| ast.get(field).type_expr);
        let matches: Vec<_> = match (declared, types) {
            (Some(declared), Some(types)) => types
                .environments
                .iter()
                .flat_map(|env| env.find_type_expr(ast, declared))
                .collect(),
            _ => Vec::new(),
        };
        let Some(declared) = declared else {
            return error("MEANING_FIELDS");
        };
        let [resolution] = matches.as_slice() else {
            return error("MEANING_FIELDS");
        };
        // An explicit microsecond precision states exactly the law already
        // carried by a Timestamp. No other arguments supply that evidence.
        let declaration = ast.get(declared);
        let explicit_microseconds = canonical.name == "Timestamp"
            && declaration.name == "Timestamp"
            && matches!(declaration.arguments.as_slice(), [argument]
                if ast.get(*argument).name.is_none()
                && matches!(ast.get(*argument).value, Expr::LiteralExpr(id)
                    if matches!(&ast.get(id).value, LiteralValue::Int(digits)
                        if digits.decimal_unlimited() == "6")));
        if resolution.reference.type_expr != declared
            || resolution.direct_kind != ProjectResolvedTypeKind::Builtin
            || resolution.canonical_kind != canonical.kind
            || resolution.canonical_name != canonical.name
            || !resolution.alias_chain.is_empty()
            || !declaration.arguments.is_empty() && !explicit_microseconds
        {
            return error("MEANING_FIELDS");
        }
        result.push((
            port.clone().into(),
            Declared::TypeExpr(declared),
            canonical.clone(),
            Resolution::Module(resolution.clone()),
        ));
    }
    Ok(result)
}

/// py: `_project/project_scalar_meaning.py:182`
pub fn acquire_scalar_meaning(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ScalarMeaningBundle>, ScalarMeaningError> {
    let sources = _sources(ast, verification)?;
    let bundle = Arc::new(ScalarMeaningBundle {
        verification: Verification::ProjectSQLPlanVerification(verification.clone()),
        entries: entries(sources),
    });
    verify_scalar_meaning(ast, &bundle, verification)?;
    Ok(bundle)
}

/// py: `_project/project_scalar_meaning.py:117` (the compiled path)
pub fn _compiled_sources(
    verification: &Arc<CompiledSQLPlanVerification>,
) -> Result<Vec<Source>, CompiledMeaningError> {
    let plan = &verification.plan;
    verify_compiled_sql_plan(&crate::ports::CompletionPortImpl, plan)?;
    let records = &plan.ir.completed.root.records;
    let at = |address: &Address| records.get(address).ok_or(SchemaError::Python("KeyError"));
    let mut result: Vec<Source> = Vec::new();
    for source in &plan.sources {
        let source_record = at(&Address::new(&source.r#ref.kind, source.r#ref.position))?;
        for port in plan.ports.values() {
            if !Arc::ptr_eq(&port.owner, &source.r#ref) {
                continue;
            }
            let canonical = &port.field.evidence.resolved_type;
            if !matches!(canonical.name.as_str(), "Timestamp" | "UUID") {
                continue;
            }
            let position = usize::try_from(port.field.field_position)
                .map_err(|_| SchemaError::Python("IndexError"))?;
            let field = crate::_project::project_sql_emission_aggregation::_py_index(
                source_record.get("fields")?,
                position,
            )?;
            let record =
                crate::_project::project_sql_emission_aggregation::_py_at(records, &field)?;
            if !matches!(record.get("meaning")?, Value::Str(m) if *m == canonical.name) {
                return Err(ScalarMeaningError::new("MEANING_FIELDS").into());
            }
            result.push((
                OrCompiled::Compiled(port.clone()),
                Declared::Record(record.clone()),
                canonical.clone(),
                Resolution::Fact(port.field.fact.clone()),
            ));
        }
    }
    Ok(result)
}

/// py: `_project/project_scalar_meaning.py:182` (the compiled path)
pub fn acquire_compiled_scalar_meaning(
    verification: &Arc<CompiledSQLPlanVerification>,
) -> Result<Arc<ScalarMeaningBundle>, CompiledMeaningError> {
    let sources = _compiled_sources(verification)?;
    let bundle = Arc::new(ScalarMeaningBundle {
        verification: Verification::CompiledSQLPlanVerification(verification.clone()),
        entries: entries(sources),
    });
    verify_compiled_scalar_meaning(&bundle, verification)?;
    Ok(bundle)
}

/// py: `_project/project_scalar_meaning.py:214` (the compiled path)
pub fn verify_compiled_scalar_meaning(
    bundle: &ScalarMeaningBundle,
    verification: &Arc<CompiledSQLPlanVerification>,
) -> Result<(), CompiledMeaningError> {
    match &bundle.verification {
        Verification::CompiledSQLPlanVerification(held) if Arc::ptr_eq(held, verification) => {}
        _ => return Err(ScalarMeaningError::new("MEANING_ROOT").into()),
    }
    let sources = _compiled_sources(verification)?;
    Ok(verify_entries(bundle, &sources)?)
}

/// py: `_project/project_scalar_meaning.py:202`
/// Derive the closed builtin law without accepting caller authority. Python re-raises any
/// category but MEANING_FIELDS (uncaught by every caller): a panic here.
pub fn intrinsic_scalar_meaning(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Option<Arc<ScalarMeaningBundle>> {
    match acquire_scalar_meaning(ast, verification) {
        Ok(bundle) => (!bundle.entries.is_empty()).then_some(bundle),
        Err(exc) if exc.category == "MEANING_FIELDS" => None,
        Err(exc) => panic!("ScalarMeaningError: {exc}"),
    }
}

/// py: `_project/project_scalar_meaning.py:214`
pub fn verify_scalar_meaning(
    ast: &Ast,
    bundle: &Arc<ScalarMeaningBundle>,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<(), ScalarMeaningError> {
    match &bundle.verification {
        Verification::ProjectSQLPlanVerification(held) if Arc::ptr_eq(held, verification) => {}
        _ => return error("MEANING_ROOT"),
    }
    let sources = _sources(ast, verification)?;
    verify_entries(bundle, &sources)
}

/// py: `_project/project_scalar_meaning.py:239`
pub fn _source_entry(
    bundle: Option<&ScalarMeaningBundle>,
    field: &Arc<ProjectIROutputFieldOccurrence>,
) -> Result<Option<Arc<ScalarMeaningEntry>>, ScalarMeaningError> {
    let Some(bundle) = bundle else {
        return Ok(None);
    };
    let matches: Vec<_> = bundle
        .entries
        .iter()
        .filter(|e| (e.source_port.as_project()).is_some_and(|p| Arc::ptr_eq(&p.field, field)))
        .collect();
    if matches.len() > 1 {
        return error("MEANING_FIELDS");
    }
    Ok(matches.first().map(|e| (*e).clone()))
}

/// py: `_project/project_scalar_meaning.py:250`
pub const _CARRIERS: &[&str] = &[
    "aggregations",
    "blocks",
    "demands",
    "join_inputs",
    "join_ports",
    "join_tails",
    "joins",
    "origins",
    "stage_ports",
    "symbols",
    "windows",
];

/// py: `_project/project_scalar_meaning.py:267`
/// The ports some plan record reads, with every port that carries them.
pub fn _read_refs(plan: &ProjectSQLPlan) -> HashSet<Arc<Ref>> {
    let carried: HashMap<&Arc<Ref>, &Arc<Ref>> = (plan.stage_ports.iter())
        .map(|port| (&port.r#ref, &port.source))
        .chain(
            plan.join_ports
                .iter()
                .map(|port| (&port.r#ref, &port.source)),
        )
        .collect();
    let mut pending = Vec::new();
    record_refs(plan, &mut pending);
    let mut read = HashSet::new();
    while let Some(r) = pending.pop() {
        if read.insert(r.clone())
            && let Some(source) = carried.get(&r)
        {
            pending.push((*source).clone());
        }
    }
    read
}

/// py: `_project/project_scalar_meaning.py:290`
/// Accept only source-identified Q3 carriers through existing row operations.
pub fn operations_admitted(bundle: &ScalarMeaningBundle, family: &str) -> bool {
    // Python's expression loop then tests `kind.kind is not ProjectResolvedTypeKind.BUILTIN`
    // on `expression.value_type.resolved_type`, a semantic `ResolvedType` whose `kind` is a
    // `TypeKind` member: never that member, so every expression is skipped (probed on the
    // oracle, S_set_domains/timestamp_union_all) and the loop never refuses.
    bundle_plan(bundle).is_some_and(|plan| refused_join(plan, family).is_none())
}

fn bundle_plan(
    bundle: &ScalarMeaningBundle,
) -> Option<&pietto_plan::_project::project_sql_plan::ProjectSQLPlan> {
    let Verification::ProjectSQLPlanVerification(verification) = &bundle.verification else {
        return None;
    };
    match &verification.plan {
        PlanOr::ProjectSQLPlan(plan) => Some(plan),
        _ => None,
    }
}

/// The JOIN of `bundle`'s plan that `operations_admitted` refuses, if any.
pub fn refused_join_of<'a>(
    bundle: &'a ScalarMeaningBundle,
    family: &str,
) -> Option<&'a Arc<pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin>> {
    refused_join(bundle_plan(bundle)?, family)
}

/// The first JOIN whose rows `operations_admitted` refuses: a FULL JOIN of a MySQL recovery, or
/// the SEMI or ANTI JOIN of a `where any(...)` or `not any(...)` filter before a JOIN, in a
/// statement that reads a Timestamp or UUID through a JOIN.
fn refused_join<'a>(
    plan: &'a pietto_plan::_project::project_sql_plan::ProjectSQLPlan,
    family: &str,
) -> Option<&'a Arc<pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin>> {
    use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
    // D76.02 E1: a port the relation never reads does not close a FULL JOIN. The rule
    // names Timestamp and UUID, the types with a source meaning; a Date has none to carry.
    let read = _read_refs(plan);
    let temporal_join_ports = plan.join_ports.iter().any(|port| {
        read.contains(&port.r#ref)
            && is_meaning_builtin(&join_field_evidence(&port.field).resolved_type)
    });
    if !temporal_join_ports {
        return None;
    }
    plan.joins.iter().find(|join| match join.kind {
        Kind::Cross | Kind::Inner | Kind::Left | Kind::Right => false,
        _ if !super::project_sql_emission_rows::extended_expressions(family) => true,
        // PostgreSQL's FULL JOIN, and each arm of a proved MySQL one, reads the very same
        // identified columns as an admitted LEFT or RIGHT JOIN.
        Kind::Full => false,
        // A filter that no JOIN follows is a test of the WHERE, which the query below a window
        // inside a larger value holds as a JOIN (`window_stages::tests_as_joins`).
        Kind::Semi | Kind::Anti => plan.joins.iter().any(|later| {
            later.definition == join.definition
                && later.position > join.position
                && !matches!(later.kind, Kind::Semi | Kind::Anti)
        }),
    })
}

/// The way past the JOIN that `refused_join` refuses; each way keeps the rows of the query as
/// written. A SEMI or ANTI JOIN is an `any(...)` filter before a JOIN.
pub fn refused_join_way(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    join: &pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin,
) -> String {
    use super::project_sql_emission_joins as joining;
    use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite as Site;
    let beside = |rewritten| {
        (join.site.as_ref()).map_or("", |on| joining::beside_blocks(plan, &on.owner, rewritten))
    };
    let (refused, way) = match join.kind {
        Kind::Full => {
            let way = joining::full_as_union(ast, join);
            ("FULL JOIN", format!("Write it {way}{}", beside(None)))
        }
        _ => {
            // A row that a later RIGHT or FULL JOIN adds never met the filter.
            let outer_follows = plan.joins.iter().any(|later| {
                later.definition == join.definition
                    && later.position > join.position
                    && matches!(later.kind, Kind::Right | Kind::Full)
            });
            // What moves: the filter, and the JOINs before it where the way takes them along.
            let reads_parameter = plan.expressions.iter().any(|read| {
                matches!(read, ProjectSQLExpression::ProjectSQLParameterRead(_))
                    && matches!(read.site(), Site::ProjectSQLMatchSite(site)
                    if plan.joins.iter().any(|moved| {
                        moved.definition == join.definition
                            && (moved.position == join.position
                                || outer_follows && moved.position < join.position)
                            && moved.site.as_ref().is_some_and(|on| Arc::ptr_eq(on, &site))
                    }))
            });
            let way = if reads_parameter {
                joining::parameter_filter_way(join) + beside(Some(join))
            } else if outer_follows {
                "Move it, with any JOIN before it, to an earlier query that this one reads with `from`."
                    .to_owned()
            } else {
                "Write it in the `where` after the last JOIN, which gives the same rows.".to_owned()
            };
            ("filter before a JOIN", way)
        }
    };
    format!(
        "This {refused} is refused because the statement reads a Timestamp or UUID column through \
         a JOIN. {way}"
    )
}

/// What a traced output takes its meaning from: the clock, the conversion of an Instant to a zone's
/// civil time, one source entry, one UUID header parameter identified by declaration ordinal, or,
/// for a Timestamp header parameter and for a value computed from several of these, the one law of
/// their type.
#[derive(Debug, Clone)]
pub enum Meaning {
    Clock,
    Converted,
    UuidParameter(i64),
    Entry(Arc<ScalarMeaningEntry>),
    Computed(Law),
}
impl Meaning {
    /// Python `is`.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Clock, Self::Clock) | (Self::Converted, Self::Converted) => true,
            (Self::UuidParameter(a), Self::UuidParameter(b)) => a == b,
            (Self::Entry(a), Self::Entry(b)) => Arc::ptr_eq(a, b),
            (Self::Computed(a), Self::Computed(b)) => a == b,
            _ => false,
        }
    }

    pub fn law(&self) -> Law {
        match self {
            Self::Clock | Self::Converted => Law::TimestampMeaning(STATEMENT_CLOCK.law.clone()),
            Self::UuidParameter(_) => Law::UUIDMeaning(Arc::default()),
            Self::Entry(entry) => entry.law.clone(),
            Self::Computed(law) => law.clone(),
        }
    }
}

/// py: `_project/project_scalar_meaning.py:353`
/// The meaning of a traced output: that of the one thing it reaches, or the law that all of them
/// share. An incomplete trace, or one that reaches nothing, is refused under a bundle (strict)
/// and has none without one.
pub fn _resolved(
    found: &[Meaning],
    complete: bool,
    kind: &str,
    strict: bool,
) -> Result<Option<Meaning>, ScalarMeaningError> {
    let mut unique: Vec<&Meaning> = Vec::new();
    for item in found {
        if !unique.iter().any(|seen| seen.same(item)) {
            unique.push(item);
        }
    }
    let Some(first) = unique.first().filter(|_| complete) else {
        return if strict {
            error("MEANING_OUTPUT")
        } else {
            Ok(None)
        };
    };
    for meaning in &unique {
        verify_law(&meaning.law(), kind)?;
    }
    Ok(Some(if unique.len() == 1 {
        (*first).clone()
    } else {
        Meaning::Computed(first.law())
    }))
}

/// A node of the output trace: a plan ref, the statement clock or a conversion.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Node {
    Clock,
    Converted,
    Ref(Arc<Ref>),
}

/// `port.field.evidence` of a join port's field union.
fn join_field_evidence(
    field: &pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField,
) -> &Arc<pietto_project_core::_project::model::ProjectRowField> {
    use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    match field {
        F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
        F::ProjectIRJoinedRowField(f) => &f.evidence,
    }
}

/// py: `_project/project_scalar_meaning.py:370` (the plan path: `checked.plan` is `plan`)
pub fn _output_entry(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    bundle: Option<&ScalarMeaningBundle>,
    port: &ProjectSQLPort,
) -> Result<Option<Meaning>, ScalarMeaningError> {
    let kind = &port.field.evidence.resolved_type;
    if !is_meaning_builtin(kind) {
        return Ok(None);
    }
    let kind = kind.name.as_str();
    let strict = bundle.is_some();
    let mut ends: HashMap<Node, Meaning> = HashMap::from([
        (Node::Clock, Meaning::Clock),
        (Node::Converted, Meaning::Converted),
    ]);
    for e in bundle.iter().flat_map(|b| &b.entries) {
        ends.insert(
            Node::Ref(e.source_port.r#ref.clone()),
            Meaning::Entry(e.clone()),
        );
    }
    let mut edges: HashMap<Arc<Ref>, Vec<Node>> = HashMap::new();
    let mut add = |target: &Arc<Ref>, source: Option<Node>| {
        let Some(source) = source else {
            return;
        };
        let targets = edges.entry(target.clone()).or_default();
        if !targets.contains(&source) {
            targets.push(source);
        }
    };
    let node = |r: &Arc<Ref>| Some(Node::Ref(r.clone()));

    for input_port in &plan.input_ports {
        add(
            &input_port.r#ref,
            input_port.producer_port.as_ref().and_then(node),
        );
    }
    for stage_port in &plan.stage_ports {
        add(&stage_port.r#ref, node(&stage_port.source));
    }
    for join_port in &plan.join_ports {
        add(&join_port.r#ref, node(&join_port.source));
    }
    for unnest in &plan.unnests {
        let matches: Vec<_> = plan
            .collects
            .iter()
            .filter(|c| Arc::ptr_eq(&c.r#ref, &unnest.collect))
            .collect();
        let definitions: Vec<_> = plan
            .bindings
            .definitions
            .iter()
            .filter(|d| Arc::ptr_eq(&d.r#ref, &unnest.definition))
            .collect();
        // A verified plan never fails these unnest checks; without a bundle the guard of
        // _prepare_output owns the refusal, so a generic leaf stays None.
        let ([collect], [definition]) = (matches.as_slice(), definitions.as_slice()) else {
            return _resolved(&[], false, kind, strict);
        };
        let children: Vec<_> = collect
            .children
            .iter()
            .flat_map(|child| {
                plan.all_exports
                    .iter()
                    .filter(move |p| Arc::ptr_eq(&p.r#ref, child))
            })
            .collect();
        let outputs: Vec<_> = unnest
            .outputs
            .iter()
            .flat_map(|output| {
                plan.join_ports
                    .iter()
                    .filter(move |p| Arc::ptr_eq(&p.r#ref, output))
            })
            .collect();
        let n = unnest.outputs.len();
        if n == 0
            || definition.exports.is_empty()
            || definition.exports.len() != n
            || collect.children.len() != n
            || children.len() != n
            || outputs.len() != n
            || outputs.iter().zip(&definition.exports).zip(&children).any(
                |((output, export), child)| {
                    !Arc::ptr_eq(join_field_evidence(&output.field), &export.field.evidence)
                        || !Arc::ptr_eq(&export.field.evidence, &child.field.evidence)
                },
            )
        {
            return _resolved(&[], false, kind, strict);
        }
        for (export, child) in definition.exports.iter().zip(&collect.children) {
            add(&export.r#ref, node(child));
        }
    }
    for key in &plan.group_keys {
        add(&key.r#ref, node(&key.input));
    }
    for projection in &plan.projections {
        let mut source = projection
            .source_port
            .as_ref()
            .or(projection.input_port.as_ref())
            .and_then(node);
        if source.is_none() {
            // Truncation and a bucket clear parts of one civil timestamp, and add_months and a
            // Duration move it. What else they read gives no timestamp origin, even when nested.
            let mut reference = &projection.expression;
            for _ in 0..plan.expressions.len() {
                let Some(expression) = plan.expressions.get(reference.position as usize) else {
                    return error("MEANING_OUTPUT");
                };
                if let ProjectSQLExpression::ProjectSQLParameterRead(read) = expression
                    && kind == "UUID"
                    && read.parameter.tag == "UUID"
                    && let [input] = plan.sources.as_slice()
                    && crate::_project::project_sql_emission_contract::source_family(ast, input)
                        == Some("mysql")
                    && plan
                        .parameters
                        .get(read.parameter.ordinal as usize)
                        .is_some_and(|p| Arc::ptr_eq(p, &read.parameter))
                    && Arc::ptr_eq(reference, &read.r#ref)
                {
                    let parameter = Node::Ref(read.r#ref.clone());
                    ends.insert(
                        parameter.clone(),
                        Meaning::UuidParameter(read.parameter.ordinal),
                    );
                    source = Some(parameter);
                } else if let ProjectSQLExpression::ProjectSQLScalarCall(call) = expression
                    && call.callee_symbol.namespace == SymbolNamespace::Callable
                {
                    match (call.callee_symbol.name.as_str(), call.arguments.as_slice()) {
                        ("now", []) => source = Some(Node::Clock),
                        // The civil time of an Instant, whatever gave the Instant.
                        ("local", [_, _]) => source = Some(Node::Converted),
                        ("date_trunc", [_, temporal])
                        | ("add_months", [temporal, _])
                        | ("date_bin", [_, temporal, ..])
                            if kind == "Timestamp" =>
                        {
                            reference = temporal;
                            continue;
                        }
                        _ => {}
                    }
                } else if let ProjectSQLExpression::ProjectSQLBinary(moved) = expression
                    && kind == "Timestamp"
                {
                    let civil = [&moved.left, &moved.right].into_iter().find(|operand| {
                        (plan.expressions.get(operand.position as usize))
                            .and_then(value_tag)
                            .is_some_and(|tag| tag == kind)
                    });
                    if let Some(temporal) = civil {
                        reference = temporal;
                        continue;
                    }
                } else {
                    source = expression_port(expression).and_then(node);
                }
                break;
            }
        }
        add(&projection.r#ref, source.clone());
        add(&projection.export, source);
    }
    for projection in &plan.aggregate_projections {
        add(&projection.r#ref, node(&projection.input));
        add(&projection.export, node(&projection.input));
    }
    // MIN and MAX keep the exact value of their one direct argument.
    for aggregate in &plan.aggregates {
        if matches!(
            function_name(ast, &aggregate.source).as_deref(),
            Some("min" | "max")
        ) && aggregate.arguments.len() == 1
        {
            let argument = &plan.expressions[aggregate.arguments[0].position as usize];
            add(&aggregate.r#ref, expression_port(argument).and_then(node));
        }
    }
    for result_port in &plan.result_ports {
        add(&result_port.r#ref, node(&result_port.source));
    }
    for export in &plan.result_exports {
        add(&export.canonical.r#ref, node(&export.port));
    }
    let mut pending = vec![Node::Ref(port.r#ref.clone())];
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(current.clone()) {
            continue;
        }
        if let Some(entry) = ends.get(&current) {
            found.push(entry.clone());
            continue;
        }
        let next_values = match &current {
            Node::Ref(r) => edges.get(r).filter(|v| !v.is_empty()),
            Node::Clock | Node::Converted => None,
        };
        let Some(next_values) = next_values else {
            return _resolved(&found, false, kind, strict);
        };
        pending.extend(next_values.iter().cloned());
    }
    _resolved(&found, true, kind, strict)
}

/// py: `_project/project_scalar_meaning.py:498`
/// Resolve meaning through exact compiled value edges, preserving source identity.
pub fn _compiled_output_entry(
    checked: &CompiledSQLPlanVerification,
    bundle: Option<&ScalarMeaningBundle>,
    port: &CompiledSQLPort,
) -> Result<Option<Meaning>, CompiledMeaningError> {
    Ok(compiled_output_origin(checked, bundle, port)?.0)
}

/// The resolved source and whether the query computes the value: a parameter, an expression, a
/// scalar read, a set operation, or a navigation or frame value function. Only the value edge counts, never a partition or sort key.
pub fn compiled_output_origin(
    checked: &CompiledSQLPlanVerification,
    bundle: Option<&ScalarMeaningBundle>,
    port: &CompiledSQLPort,
) -> Result<(Option<Meaning>, bool), CompiledMeaningError> {
    use crate::_project::project_sql_emission_aggregation::{_py_at, _py_iter};
    use pietto_project_base::_project::project_compiled_schema::{
        NOW_OPERATOR, scalar_read_port, unnest_field_source,
    };
    let records = &checked.plan.ir.completed.root.records;
    let kind = port.field.evidence.resolved_type.name.as_str();
    if !matches!(kind, "Timestamp" | "UUID") {
        return Ok((None, false));
    }
    let strict = bundle.is_some();
    // shortcut: a plan-path entry in a compiled bundle has no record address; `_sources` never
    // builds one.
    let sources: HashMap<Address, &Arc<ScalarMeaningEntry>> = bundle
        .iter()
        .flat_map(|bundle| &bundle.entries)
        .filter_map(|e| match &e.source_port {
            OrCompiled::Compiled(p) => Some((Address::new(&p.r#ref.kind, p.r#ref.position), e)),
            OrCompiled::Project(_) => None,
        })
        .collect();
    let named = |tag: &Value| matches!(tag, Value::Str(tag) if tag == kind);
    // Whether a value has the type of the output.
    let alike = |value: &Value| -> Result<bool, SchemaError> {
        let mut record = _py_at(records, value)?;
        if record.address.kind == "parameter_read" {
            record = _py_at(records, record.get("parameter")?)?;
        } else if record.address.kind == "read" {
            record = _py_at(records, record.get("port")?)?;
        }
        Ok(match record.address.kind.as_str() {
            "null_literal" => false,
            "literal" | "parameter" => named(record.get("tag")?),
            // An `any` has no type of its own there: it is a test.
            _ => (record.get("logical").ok())
                .and_then(Value::tuple)
                .and_then(<[Value]>::first)
                .is_some_and(named),
        })
    };
    let mut computed = false;
    let mut pending = vec![Value::Address(Address::new(
        &port.r#ref.kind,
        port.r#ref.position,
    ))];
    let mut seen = HashSet::new();
    let mut found: Vec<Meaning> = Vec::new();
    while let Some(address) = pending.pop() {
        if !seen.insert(address.clone()) {
            continue;
        }
        if let Some(entry) = address.address().and_then(|a| sources.get(a)) {
            found.push(Meaning::Entry((*entry).clone()));
            continue;
        }
        let record = _py_at(records, &address)?;
        let at = record.address.kind.as_str();
        if matches!(at, "literal" | "null_literal") {
            // A written value takes the meaning of what stands beside it, and has none alone.
        } else if at == "parameter_read" {
            let parameter = _py_at(records, record.get("parameter")?)?;
            if parameter.address.kind != "parameter" || !named(parameter.get("tag")?) {
                return Err(ScalarMeaningError::new("MEANING_OUTPUT").into());
            }
            computed = true;
            found.push(if kind == "UUID" {
                Meaning::UuidParameter(parameter.address.position)
            } else {
                Meaning::Computed(Law::TimestampMeaning(STATEMENT_CLOCK.law.clone()))
            });
        } else if at == "operation"
            && record
                .get("operator")?
                .is_pair(NOW_OPERATOR.0, NOW_OPERATOR.1)
        {
            found.push(Meaning::Clock);
        } else if at == "operation" && record.get("operator")?.is_pair("scalar_call", "local") {
            found.push(Meaning::Converted);
        } else if at == "operation"
            && let Some(read) = scalar_read_port(records, &address)?
        {
            computed = true;
            pending.push(Value::Address(read));
        } else if let Some(read) = match at {
            "operation" => Some("operands"),
            "aggregate_value" => Some("arguments"),
            "set_value" => Some("inputs"),
            _ => None,
        } {
            // What has the type of the output is chosen, cut to a unit or moved; the rest says how.
            computed |= matches!(at, "operation" | "set_value");
            let before = pending.len();
            for operand in _py_iter(record.get(read)?)? {
                if alike(&operand)? {
                    pending.push(operand);
                }
            }
            if pending.len() == before {
                return Ok((_resolved(&found, false, kind, strict)?, false));
            }
        } else if at == "port" {
            pending.push(record.get("source")?.clone());
        } else if at == "read" {
            pending.push(record.get("port")?.clone());
        } else if at == "join_value" {
            pending.push(record.get("input")?.clone());
        } else if at == "window_value" {
            for pair in _py_iter(record.get("arguments")?)? {
                let [role, argument] = <[Value; 2]>::try_from(_py_iter(&pair)?)
                    .map_err(|_| SchemaError::Python("ValueError"))?;
                if matches!(role, Value::Str(role) if role == "value") {
                    use crate::_project::project_sql_emission_windows::{FRAME_VALUE, NAVIGATION};
                    if let Value::Str(function) = record.get("function")?
                        && (NAVIGATION.contains(&function.as_str())
                            || FRAME_VALUE.contains(&function.as_str()))
                    {
                        computed = true;
                    }
                    pending.push(argument);
                }
            }
        } else if at == "field" {
            let source = match unnest_field_source(records, record) {
                Ok(source) => source,
                Err(SchemaError::Compiled(_) | SchemaError::Python("KeyError" | "TypeError")) => {
                    if strict {
                        return Err(ScalarMeaningError::new("MEANING_OUTPUT").into());
                    }
                    None
                }
                Err(other) => return Err(other.into()),
            };
            let Some(source) = source else {
                return Ok((_resolved(&found, false, kind, strict)?, false));
            };
            pending.push(Value::Address(source));
        } else {
            return Ok((_resolved(&found, false, kind, strict)?, false));
        }
    }
    Ok((_resolved(&found, true, kind, strict)?, computed))
}

/// Every ref a plan record outside `_CARRIERS` holds in a field (a tuple field counts its
/// items), as `_read_refs` reflects them.
#[rustfmt::skip]
fn record_refs(plan: &ProjectSQLPlan, pending: &mut Vec<Arc<Ref>>) {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite;
// Generated once from pietto-plan's structs and maintained with them since: a new ref-typed
// field of a plan record needs its push here.
// not a ref field: ProjectSQLAny.expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>
// not a ref field: ProjectSQLAny.evidence: std::sync::Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>
// not a ref field: ProjectSQLAnyReference.reference: std::sync::Arc<pietto_project_core::_project::existence_values::ProjectAnyReference>
// not a ref field: ProjectSQLSingleMatch.input_pairs: Vec<( std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>, std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>)>
// not a ref field: ProjectSQLOrderItem.determination: Option<Vec<crate::py::Any>>
// not a ref field: ProjectSQLHiddenOrderRequirement.determinants: Vec<(std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass>, Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>)>
// not a ref field: ProjectSQLHiddenOrderRequirement.input_images: Vec<(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput>, std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>)>
    for record in &plan.literal_sites {
        pending.push(record.r#ref.clone());
    }
    for record in &plan.literal_slots {
        pending.push(record.r#ref.clone());
    }
    for record in &plan.bind_uses {
        pending.push(record.r#ref.clone());
        pending.push(record.expression.clone());
    }
    for record in &plan.sources {
        pending.push(record.r#ref.clone());
    }
    for record in &plan.input_uses {
        pending.push(record.r#ref.clone());
        pending.push(record.producer.clone());
        pending.push(record.consumer.clone());
    }
    for record in &plan.source_ports {
        pending.push(record.r#ref.clone());
        pending.push(record.owner.clone());
        pending.extend(record.producer_port.iter().cloned());
    }
    for record in &plan.input_ports {
        pending.push(record.r#ref.clone());
        pending.push(record.owner.clone());
        pending.extend(record.producer_port.iter().cloned());
    }
    for record in &plan.all_exports {
        pending.push(record.r#ref.clone());
        pending.push(record.owner.clone());
        pending.extend(record.producer_port.iter().cloned());
    }
    for record in &plan.exports {
        pending.push(record.r#ref.clone());
        pending.push(record.owner.clone());
        pending.extend(record.producer_port.iter().cloned());
    }
    for record in &plan.projections {
        pending.push(record.r#ref.clone());
        pending.push(record.block.clone());
        pending.extend(record.input_use.iter().cloned());
        pending.extend(record.source_port.iter().cloned());
        pending.extend(record.input_port.iter().cloned());
        pending.push(record.export.clone());
        pending.push(record.expression.clone());
    }
    for record in &plan.boundaries {
        pending.push(record.r#ref.clone());
    }
    for record in &plan.expression_block_uses {
        pending.push(record.r#ref.clone());
        pending.push(record.producer.clone());
        pending.push(record.consumer.clone());
    }
    for record in &plan.captures {
        pending.push(record.r#ref.clone());
        pending.push(record.inner.clone());
        pending.push(record.outer.clone());
        pending.push(record.read.clone());
        pending.push(record.block.clone());
        // The fields that the block reads, not every column of the captured row.
        let read: HashSet<i64> = (plan.expressions.iter())
            .filter_map(|item| match item {
                ProjectSQLExpression::ProjectSQLCapturedField(field)
                    if field.capture == record.r#ref =>
                {
                    Some(field.position)
                }
                _ => None,
            })
            .collect();
        pending.extend(
            (record.edge.fields.iter().zip(&record.ports))
                .filter(|(position, _)| read.contains(position))
                .map(|(_, port)| port.clone()),
        );
    }
    for record in &plan.expression_sites {
        match record {
            ProjectSQLSite::ProjectSQLExpressionSite(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.block.clone());
            }
            ProjectSQLSite::ProjectSQLJoinedSite(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.block.clone());
            }
            ProjectSQLSite::ProjectSQLMatchSite(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.block.clone());
            }
            ProjectSQLSite::ProjectSQLAggregateSite(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.block.clone());
                pending.push(record.aggregation.clone());
            }
            ProjectSQLSite::ProjectSQLQualifySite(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.block.clone());
            }
        }
    }
    for record in &plan.expressions {
        match record {
            ProjectSQLExpression::ProjectSQLLiteral(record) => {
                pending.push(record.r#ref.clone());
            }
            ProjectSQLExpression::ProjectSQLBoundLiteral(record) => {
                pending.push(record.r#ref.clone());
            }
            ProjectSQLExpression::ProjectSQLParameterRead(record) => {
                pending.push(record.r#ref.clone());
            }
            ProjectSQLExpression::ProjectSQLReference(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.port.clone());
            }
            ProjectSQLExpression::ProjectSQLJoinedReference(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.port.clone());
            }
            ProjectSQLExpression::ProjectSQLMatchReference(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.port.clone());
            }
            ProjectSQLExpression::ProjectSQLUnary(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.operand.clone());
            }
            ProjectSQLExpression::ProjectSQLBinary(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.left.clone());
                pending.push(record.right.clone());
            }
            ProjectSQLExpression::ProjectSQLComparison(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.left.clone());
                pending.push(record.right.clone());
            }
            ProjectSQLExpression::ProjectSQLIsNull(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.value.clone());
            }
            ProjectSQLExpression::ProjectSQLBetween(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.value.clone());
                pending.push(record.lower.clone());
                pending.push(record.upper.clone());
            }
            ProjectSQLExpression::ProjectSQLConditional(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.when_true.clone());
                pending.push(record.condition.clone());
                pending.push(record.when_false.clone());
            }
            ProjectSQLExpression::ProjectSQLMembership(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.value.clone());
                pending.extend(record.options.iter().cloned());
            }
            ProjectSQLExpression::ProjectSQLAny(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.r#use.clone());
                pending.push(record.predicate.clone());
            }
            ProjectSQLExpression::ProjectSQLAnyReference(record) => {
                pending.push(record.r#ref.clone());
                pending.extend(record.r#use.iter().cloned());
                pending.extend(record.port.iter().cloned());
            }
            ProjectSQLExpression::ProjectSQLRelationExists(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.r#use.clone());
            }
            ProjectSQLExpression::ProjectSQLRelationScalar(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.r#use.clone());
            }
            ProjectSQLExpression::ProjectSQLRelationMembership(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.value.clone());
                pending.push(record.r#use.clone());
            }
            ProjectSQLExpression::ProjectSQLCapturedField(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.capture.clone());
            }
            ProjectSQLExpression::ProjectSQLCast(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.value.clone());
            }
            ProjectSQLExpression::ProjectSQLScalarCall(record) => {
                pending.push(record.r#ref.clone());
                pending.extend(record.arguments.iter().cloned());
            }
            ProjectSQLExpression::ProjectSQLListOperation(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.port.clone());
                pending.extend(record.body.iter().cloned());
                pending.extend(record.condition.iter().cloned());
            }
            ProjectSQLExpression::ProjectSQLElementReference(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.operation.clone());
            }
            ProjectSQLExpression::ProjectSQLResultReference(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.port.clone());
            }
            ProjectSQLExpression::ProjectSQLWindowReference(record) => {
                pending.push(record.r#ref.clone());
                pending.push(record.port.clone());
            }
            ProjectSQLExpression::ProjectSQLAggregateArgumentCall(record) => {
                pending.push(record.r#ref.clone());
                pending.extend(record.arguments.iter().cloned());
            }
        }
    }
    for record in &plan.operands {
        pending.push(record.r#ref.clone());
        pending.push(record.parent.clone());
        pending.push(record.child.clone());
    }
    for record in &plan.let_values {
        pending.push(record.r#ref.clone());
        pending.push(record.expression.clone());
        pending.push(record.port.clone());
    }
    for record in &plan.filters {
        pending.push(record.r#ref.clone());
        pending.push(record.predicate.clone());
    }
    for record in &plan.relationship_matches {
        pending.push(record.r#ref.clone());
        pending.push(record.join.clone());
        pending.push(record.left.clone());
        pending.push(record.right.clone());
        pending.extend([record.authored_operands.0.clone(), record.authored_operands.1.clone()]);
    }
    for record in &plan.single_matches {
        pending.push(record.r#ref.clone());
        pending.extend(record.joins.iter().cloned());
        pending.extend(record.proofs.iter().cloned());
    }
    for record in &plan.single_match_proofs {
        pending.push(record.r#ref.clone());
        pending.push(record.obligation.clone());
        pending.extend(record.parent.iter().cloned());
        pending.extend(record.joins.iter().cloned());
        pending.extend(record.producers.iter().cloned());
        pending.extend(record.children.iter().cloned());
    }
    for record in &plan.group_keys {
        pending.push(record.r#ref.clone());
        pending.push(record.aggregation.clone());
        pending.push(record.input.clone());
        pending.push(record.result.clone());
    }
    for record in &plan.aggregates {
        pending.push(record.r#ref.clone());
        pending.push(record.aggregation.clone());
        pending.extend(record.arguments.iter().cloned());
        pending.extend(record.order_by.iter().cloned());
        pending.push(record.result.clone());
    }
    for record in &plan.aggregate_projections {
        pending.push(record.r#ref.clone());
        pending.push(record.block.clone());
        pending.push(record.aggregation.clone());
        pending.push(record.input.clone());
        pending.push(record.export.clone());
    }
    for record in &plan.aggregate_risks {
        pending.push(record.r#ref.clone());
        pending.push(record.aggregation.clone());
    }
    for record in &plan.window_uses {
        pending.push(record.r#ref.clone());
        pending.push(record.window.clone());
        pending.extend(record.input.iter().cloned());
    }
    for record in &plan.window_arguments {
        pending.push(record.r#ref.clone());
        pending.push(record.window.clone());
        pending.extend(record.r#use.iter().cloned());
    }
    for record in &plan.window_policies {
        pending.push(record.r#ref.clone());
        pending.push(record.window.clone());
    }
    for record in &plan.window_projections {
        pending.push(record.r#ref.clone());
        pending.push(record.window.clone());
        pending.push(record.block.clone());
        pending.push(record.input.clone());
        pending.push(record.export.clone());
    }
    for record in &plan.result_boundaries {
        pending.push(record.r#ref.clone());
        pending.push(record.definition.clone());
        pending.push(record.predecessor.clone());
        pending.extend(record.inputs.iter().cloned());
        pending.extend(record.outputs.iter().cloned());
    }
    for record in &plan.result_ports {
        pending.push(record.r#ref.clone());
        pending.push(record.definition.clone());
        pending.push(record.boundary.clone());
        pending.push(record.source.clone());
    }
    for record in &plan.distincts {
        pending.push(record.r#ref.clone());
        pending.push(record.boundary.clone());
        pending.extend(record.fields.iter().cloned());
    }
    for record in &plan.quotient_fields {
        pending.push(record.r#ref.clone());
        pending.push(record.distinct.clone());
        pending.push(record.input.clone());
        pending.push(record.output.clone());
    }
    for record in &plan.orders {
        pending.push(record.r#ref.clone());
        pending.push(record.boundary.clone());
        pending.extend(record.items.iter().cloned());
    }
    for record in &plan.order_items {
        pending.push(record.r#ref.clone());
        pending.push(record.ordering.clone());
        pending.extend(record.uses.iter().cloned());
        pending.push(record.expression.clone());
        pending.push(record.value.clone());
    }
    for record in &plan.order_expressions {
        pending.push(record.r#ref.clone());
        pending.push(record.item.clone());
        pending.extend(record.operands.iter().cloned());
        pending.extend(record.r#use.iter().cloned());
    }
    for record in &plan.order_uses {
        pending.push(record.r#ref.clone());
        pending.push(record.item.clone());
        pending.push(record.scope.clone());
        pending.extend(record.ports.iter().cloned());
        pending.extend(record.requirement.iter().cloned());
    }
    for record in &plan.hidden_order_requirements {
        pending.push(record.r#ref.clone());
        pending.push(record.item.clone());
        pending.push(record.scope.clone());
    }
    for record in &plan.result_limits {
        pending.push(record.r#ref.clone());
        pending.push(record.boundary.clone());
    }
    for record in &plan.result_exports {
        pending.push(record.r#ref.clone());
        pending.push(record.definition.clone());
        pending.push(record.port.clone());
    }
    for record in &plan.set_bodies {
        pending.push(record.r#ref.clone());
        pending.push(record.definition.clone());
        pending.extend(record.operands.iter().cloned());
        pending.extend(record.columns.iter().cloned());
        pending.extend(record.outputs.iter().cloned());
    }
    for record in &plan.set_operands {
        pending.push(record.r#ref.clone());
        pending.push(record.body.clone());
        pending.push(record.producer.clone());
        pending.extend(record.fields.iter().cloned());
    }
    for record in &plan.set_inputs {
        pending.push(record.r#ref.clone());
        pending.push(record.operand.clone());
    }
    for record in &plan.set_columns {
        pending.push(record.r#ref.clone());
        pending.push(record.body.clone());
        pending.extend(record.inputs.iter().cloned());
        pending.extend(record.value_inputs.iter().cloned());
        pending.push(record.output.clone());
    }
    for record in &plan.values_bodies {
        pending.push(record.r#ref.clone());
        pending.push(record.definition.clone());
        pending.extend(record.columns.iter().cloned());
        pending.extend(record.outputs.iter().cloned());
    }
    for record in &plan.values_columns {
        pending.push(record.r#ref.clone());
        pending.push(record.body.clone());
        pending.push(record.output.clone());
    }
    for record in &plan.collects {
        pending.push(record.r#ref.clone());
        pending.push(record.block.clone());
        pending.push(record.export.clone());
        pending.push(record.r#use.clone());
        pending.push(record.producer.clone());
        pending.extend(record.children.iter().cloned());
        pending.extend(record.captures.iter().cloned());
    }
    for record in &plan.unnests {
        pending.push(record.r#ref.clone());
        pending.push(record.join.clone());
        pending.push(record.input.clone());
        pending.push(record.definition.clone());
        pending.push(record.source.clone());
        pending.push(record.collect.clone());
        pending.extend(record.outputs.iter().cloned());
    }
}
