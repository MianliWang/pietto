//! Mirror of `pietto._project.project_sql_plan` (`src/pietto/_project/project_sql_plan.py`, 6023 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key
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

/// A Python exception a plan function raises: its class name and `str(exc)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raised {
    pub class: &'static str,
    pub message: String,
    /// The label of the result column whose value was refused.
    pub column: Option<String>,
}

impl Raised {
    pub fn new(class: &'static str, message: &str) -> Self {
        Self {
            class,
            message: message.to_owned(),
            column: None,
        }
    }

    /// `ValueError(message)`.
    pub fn value_error(message: &str) -> Self {
        Self::new("ValueError", message)
    }
}

/// The most expressions of a plan. A target generates at most 32,768 nodes, and its count starts
/// from the plan: `def` calls in a short project could fill the memory before it. Four times as
/// many leave room for expressions that need no node of their own.
pub const MAX_EXPRESSIONS: usize = 4 * 32_768;

/// The class of the [`Raised`] of a plan past [`MAX_EXPRESSIONS`].
pub const TOO_LARGE: &str = "ProjectSQLPlanTooLarge";

#[cfg(test)]
thread_local! {
    pub(crate) static EXPRESSION_LIMIT: std::cell::Cell<usize> =
        const { std::cell::Cell::new(MAX_EXPRESSIONS) };
}

/// The limit in force: `MAX_EXPRESSIONS` (a test of this crate may lower it).
fn max_expressions() -> usize {
    #[cfg(test)]
    return EXPRESSION_LIMIT.get();
    #[cfg(not(test))]
    MAX_EXPRESSIONS
}

impl From<pyvalue::PyError> for Raised {
    /// A value-layer constructor's exception, unchanged.
    fn from(error: pyvalue::PyError) -> Self {
        Self {
            class: error.kind.name(),
            message: error.message,
            column: None,
        }
    }
}

/// Test-only call counts of the plan constructors: the in-crate ports of Python's
/// "verification never constructs" monkeypatches (`forge_tests.rs`, L5-FORGE-INDEX Q2 (b)).
#[cfg(test)]
pub(crate) mod constructions {
    use std::cell::Cell;
    thread_local! {
        static CALLS: Cell<usize> = const { Cell::new(0) };
    }
    pub(crate) fn hit() {
        CALLS.with(|calls| calls.set(calls.get() + 1));
    }
    pub(crate) fn count() -> usize {
        CALLS.with(Cell::get)
    }
}

/// `owner.definition`'s node identity (Python compares it with `is`).
pub fn owner_definition(
    owner: &pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
) -> pietto_ast::ast_nodes::NodeId {
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    match &owner.definition {
        D::Definition(node) => node.raw(),
        D::ValuesRelationDef(node) => node.raw(),
        D::TableFunctionRelationDef(node) => node.raw(),
        D::UnnestRelationDef(node) => node.raw(),
        D::RelationshipTemplate(node) => node.raw(),
        D::ConstantDef(node) => node.raw(),
        D::ModelDef(node) => node.raw(),
    }
}

/// `zip(..., strict=True)`'s length check, with CPython's message for the first argument that
/// runs out early (or, when the first one does, the first that is longer).
pub fn strict_zip(lengths: &[usize]) -> Result<(), Raised> {
    let Some(&shortest) = lengths.iter().min() else {
        return Ok(());
    };
    let first = lengths.iter().position(|&n| n == shortest).unwrap_or(0);
    let (index, relation) = if first > 0 {
        (first, "shorter")
    } else {
        match lengths.iter().position(|&n| n > shortest) {
            Some(longer) => (longer, "longer"),
            None => return Ok(()),
        }
    };
    let plural = if index == 1 { " " } else { "s 1-" };
    Err(Raised::value_error(&format!(
        "zip() argument {} is {relation} than argument{plural}{index}",
        index + 1
    )))
}

/// `items[position]` of a Python tuple: a negative position counts from the end.
pub fn py_index<T: Clone>(items: &[T], position: i64) -> Result<T, Raised> {
    let len = items.len() as i64;
    let index = if position < 0 {
        position + len
    } else {
        position
    };
    usize::try_from(index)
        .ok()
        .and_then(|i| items.get(i).cloned())
        .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
}

/// `entry.owner` of any concrete query-block entry.
pub fn entry_owner(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence> {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    match entry {
        E::ProjectIRReusedEffectiveOutput(e) => e.owner(),
        E::ProjectIRReboundExistingOutput(e) => e.owner(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e.owner(),
        E::ProjectIRCompletedSetOperationOutput(e) => e.owner(),
        E::ProjectIRCompletedValuesOutput(e) => e.owner(),
    }
}

/// The clause fields `TableDef` and `QueryDef` share (Python reads them off either class).
pub struct SelectDef {
    pub raw: pietto_ast::ast_nodes::NodeId,
    pub join_clauses: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>>,
    pub where_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>>,
    pub group_by_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>>,
    pub satisfying_clause:
        Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>>,
    pub qualify_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>>,
    pub let_clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>>,
    pub select_items: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>>,
}

/// `definition`'s shared clause fields; None for any other definition class.
pub fn select_def(
    ast: &pietto_ast::ast_nodes::Ast,
    definition: &pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> Option<SelectDef> {
    use pietto_project_core::py::TableDefOrQueryDef as R;
    macro_rules! parts {
        ($id:expr) => {{
            let node = ast.get($id);
            SelectDef {
                raw: $id.raw(),
                join_clauses: node.join_clauses.clone(),
                where_clause: node.where_clause,
                group_by_clause: node.group_by_clause,
                satisfying_clause: node.satisfying_clause,
                qualify_clause: node.qualify_clause,
                let_clause: node.let_clause,
                select_items: node.select_items.clone(),
            }
        }};
    }
    Some(
        match crate::_project::project_sql_plan_windows::relation_definition(definition)? {
            R::TableDef(id) => parts!(id),
            R::QueryDef(id) => parts!(id),
        },
    )
}

/// py: `_project/project_sql_plan.py:196`
pub static _KNOWN_DEFINITIONS: &[pietto_ast::ast_nodes::NodeKind] = {
    use pietto_ast::ast_nodes::NodeKind as K;
    &[
        K::TypeDef,
        K::EnumDef,
        K::ShapeDef,
        K::ConstraintDef,
        K::DeriveDef,
        K::SourceDef,
        K::TableDef,
        K::QueryDef,
        K::SetRelationDef,
        K::ValuesRelationDef,
        K::TableFunctionRelationDef,
        K::UnnestRelationDef,
    ]
};

/// py: `_project/project_sql_plan.py:214`
pub fn _one<T: Clone>(values: &[T], label: &str) -> Result<T, Raised> {
    match values {
        [value] => Ok(value.clone()),
        _ => Err(Raised::value_error(&format!(
            "ProjectSQLPlan requires one exact {label}."
        ))),
    }
}

/// `a` and `b` hold the same objects in the same order (Python's identity of a retained tuple).
fn same_items<T>(a: &[std::sync::Arc<T>], b: &[std::sync::Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| std::sync::Arc::ptr_eq(x, y))
}

/// py: `_project/project_sql_plan.py:220`
pub fn _require_roots(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    selected: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry, Raised> {
    use pietto_project_core::_project::model::ProjectSymbolKind;
    use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
    use std::sync::Arc;
    // The exact-type check holds by construction: both roots are typed.
    let root = bundle.root();
    let roots = &completed.roots;
    let effective = &completed.effective_outputs;
    if completed.semantic_result.compilation_mode != ProjectCompilationMode::ExplicitModules
        || !bundle.verification.verified()
        || !bundle.verification.issues.is_empty()
        || !Arc::ptr_eq(&root.completed, completed)
        || !Arc::ptr_eq(&roots.semantic_result, &completed.semantic_result)
        || !Arc::ptr_eq(&roots.verification, &completed.verification)
        || !Arc::ptr_eq(&roots.completion, &completed.completion)
        || !Arc::ptr_eq(&roots.effective_outputs, effective)
        || !Arc::ptr_eq(&root.base_plan, &completed.completion.plan)
        || !Arc::ptr_eq(
            &root.base_plan,
            &completed.verification.root.evaluation.project_plan,
        )
        || !Arc::ptr_eq(&root.join_stage, &completed.verification.root.join_regions)
        || !Arc::ptr_eq(&effective.base, &completed.completion)
        || !same_items(&root.owners, &effective.owners)
        || !same_items(&root.dependencies, &effective.dependencies)
        || !same_items(&root.schedule, &effective.schedule)
    {
        return Err(Raised::value_error(
            "ProjectSQLPlan roots are not continuous.",
        ));
    }
    // These checks inspect retained graph products; they do not resolve semantics.
    root.__post_init__()?;
    check_analysis_bundle(bundle)?;
    if !root.owners.iter().any(|o| Arc::ptr_eq(o, selected)) {
        return Err(Raised::value_error(
            "ProjectSQLPlan selected owner is foreign or absent.",
        ));
    }
    if !matches!(
        selected.identity.declaration_kind,
        ProjectSymbolKind::Table | ProjectSymbolKind::Query
    ) {
        return Err(Raised::value_error(
            "ProjectSQLPlan selection requires TABLE or QUERY.",
        ));
    }
    _one(&root.find_owner(selected), "selected entry")
}

/// The analysis bundle's complete check (`bundle.__post_init__()`, which re-derives the whole
/// project's combined topology and reachability), run at most once for this exact bundle inside one
/// verification scope (PL.50 Q6 A): `_require_roots` runs it for every plan, inspection and
/// emission step, and an emission batch runs it once for all its owners.
///
/// # Errors
/// The check's `ValueError`.
pub fn check_analysis_bundle(
    bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
) -> Result<(), Raised> {
    use pietto_project_base::_project::project_verification_scope::{Subject, once};
    let subject: Subject = bundle.clone();
    once(ANALYSIS_BUNDLE_CHECK, &[subject], || {
        Ok(bundle.__post_init__()?)
    })
}

/// The memoized check of [`check_analysis_bundle`].
pub const ANALYSIS_BUNDLE_CHECK: &str =
    "project_query_block_ir_verification.ProjectIRQueryBlockAnalysisBundle.__post_init__";

/// py: `_project/project_sql_plan.py:265`
pub fn _closure(
    bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    selected: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<Vec<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry>, Raised> {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    // Coordinates index already-owned occurrences; every edge checks object identity.
    let root = bundle.root();
    let owners: HashMap<_OwnerKey, _> = root.owners.iter().map(|o| (_owner_key(o), o)).collect();
    let same =
        |key: &_OwnerKey, owner: &Arc<_>| owners.get(key).is_some_and(|o| Arc::ptr_eq(o, owner));
    let mut incoming: HashMap<_OwnerKey, Vec<_OwnerKey>> =
        owners.keys().map(|k| (*k, Vec::new())).collect();
    for dependency in &root.dependencies {
        let consumer = _owner_key(&dependency.consumer);
        let target = _owner_key(&dependency.target);
        if !same(&consumer, &dependency.consumer) || !same(&target, &dependency.target) {
            return Err(Raised::value_error(
                "ProjectSQLPlan dependency has foreign endpoints.",
            ));
        }
        incoming.get_mut(&consumer).expect("owner key").push(target);
    }
    // An expression block use reads its whole target block, so the target and
    // every source it reaches belong to the statement, never as an input use.
    let mut reads: HashMap<_OwnerKey, Vec<_OwnerKey>> =
        owners.keys().map(|k| (*k, Vec::new())).collect();
    for edge in &root.expression_uses {
        let consumer = _owner_key(&edge.r#use.consumer);
        let target = _owner_key(&edge.r#use.target);
        if !same(&consumer, &edge.r#use.consumer) || !same(&target, &edge.r#use.target) {
            return Err(Raised::value_error(
                "ProjectSQLPlan expression use has foreign endpoints.",
            ));
        }
        reads.get_mut(&consumer).expect("owner key").push(target);
    }
    let mut pending = vec![_owner_key(selected)];
    let entries_by_owner: HashMap<_OwnerKey, _> = root
        .entries
        .iter()
        .map(|e| (_owner_key(&e.owner()), e))
        .collect();
    let mut reached: HashSet<_OwnerKey> = HashSet::new();
    while let Some(key) = pending.pop() {
        if reached.insert(key) {
            let missing = || Raised::new("KeyError", &format!("{key:?}"));
            pending.extend(incoming.get(&key).ok_or_else(missing)?.iter().copied());
            pending.extend(reads.get(&key).ok_or_else(missing)?.iter().copied());
            let entry = entries_by_owner.get(&key).ok_or_else(missing)?;
            for join in crate::_project::project_sql_plan_joins::join_images(entry)? {
                for image in &join.inputs {
                    if let Some(producer) = &image.producer {
                        let producer_key = _owner_key(producer);
                        if !same(&producer_key, producer) {
                            return Err(Raised::value_error(
                                "JOIN evidence closure has a foreign producer.",
                            ));
                        }
                        pending.push(producer_key);
                    }
                }
            }
        }
    }
    Ok(root
        .entries
        .iter()
        .filter(|e| reached.contains(&_owner_key(&e.owner())))
        .cloned()
        .collect())
}

/// Where each table or query among `owners` stands.
#[must_use]
pub fn relation_spans(
    ast: &pietto_ast::ast_nodes::Ast,
    owners: impl IntoIterator<
        Item = std::sync::Arc<
            pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
        >,
    >,
) -> std::collections::HashSet<pietto_ast::ast_nodes::Span> {
    (owners.into_iter().filter(|owner| !owner.block_local()))
        .map(|owner| pietto_semantic::py::span(ast, owner.authored()).clone())
        .collect()
}

/// The [`relation_spans`] that the plan of a statement of `selected` holds, before it is built.
#[must_use]
pub fn planned_relations(
    ast: &pietto_ast::ast_nodes::Ast,
    bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    selected: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Option<std::collections::HashSet<pietto_ast::ast_nodes::Span>> {
    let entries = _closure(bundle, selected).ok()?;
    Some(relation_spans(
        ast,
        entries.iter().map(|entry| entry.owner()),
    ))
}

/// `diagnostics` of the project of `bundle` as the document of one statement lists them: without
/// the warnings inside a table or query whose SQL the statement does not hold, or inside the text
/// of another data rule. `read` says where the relations of its plan stand, and its own rule.
#[must_use]
pub fn statement_diagnostics(
    ast: &pietto_ast::ast_nodes::Ast,
    bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    read: &std::collections::HashSet<pietto_ast::ast_nodes::Span>,
    diagnostics: &[std::sync::Arc<pietto_diag::errors::Diagnostic>],
) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
    use pietto_diag::errors::Severity;
    use std::collections::{BTreeMap, HashMap};
    if (diagnostics.iter()).all(|item| item.severity == Severity::Error) {
        return diagnostics.to_vec();
    }
    // Where each other table, query or rule of a module starts, with its end.
    let mut others: HashMap<_, BTreeMap<(i64, i64), (i64, i64)>> = HashMap::new();
    let root = bundle.root();
    let relations = relation_spans(ast, root.owners.iter().cloned());
    let rules = (root.completed.semantic_result.modules.iter())
        .filter_map(|module| module.parsed_input.as_ref())
        .flat_map(|parsed| &parsed.rule_texts);
    for span in (relations.iter().chain(rules)).filter(|span| !read.contains(*span)) {
        others.entry(span.path.as_deref()).or_default().insert(
            (span.line.into(), span.column.into()),
            (span.end_line.into(), span.end_column.into()),
        );
    }
    let inside = |item: &pietto_diag::errors::Diagnostic| {
        let at = (item.location.line, item.location.column);
        (others.get(&item.location.path.as_ref()))
            .and_then(|others| others.range(..=at).next_back())
            .is_some_and(|(_, end)| at < *end)
    };
    (diagnostics.iter())
        .filter(|item| item.severity == Severity::Error || !inside(item))
        .cloned()
        .collect()
}

/// py: `_project/project_sql_plan.py:317`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLPlanBlockerKind {
    /// `EXPRESSION_EVIDENCE`
    ExpressionEvidence,
    /// `CALL_AUTHORITY`
    CallAuthority,
    /// `SEMANTIC_RESULT_UNSUCCESSFUL`
    SemanticResultUnsuccessful,
    /// `ACTIVE_OUTPUT_UNAVAILABLE`
    ActiveOutputUnavailable,
    /// `STATIC_SOURCE_UNAVAILABLE`
    StaticSourceUnavailable,
    /// `JOIN`
    Join,
    /// `GROUP`
    Group,
    /// `SATISFYING`
    Satisfying,
    /// `WINDOW`
    Window,
    /// `QUALIFY`
    Qualify,
    /// `DISTINCT`
    Distinct,
    /// `ORDER`
    Order,
    /// `LIMIT`
    Limit,
    /// `SET_OPERATION`
    SetOperation,
    /// `IR_STAGE`
    IrStage,
}
impl ProjectSQLPlanBlockerKind {
    pub const ALL: &'static [Self] = &[
        Self::ExpressionEvidence,
        Self::CallAuthority,
        Self::SemanticResultUnsuccessful,
        Self::ActiveOutputUnavailable,
        Self::StaticSourceUnavailable,
        Self::Join,
        Self::Group,
        Self::Satisfying,
        Self::Window,
        Self::Qualify,
        Self::Distinct,
        Self::Order,
        Self::Limit,
        Self::SetOperation,
        Self::IrStage,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExpressionEvidence => "expression_evidence_unavailable",
            Self::CallAuthority => "call_authority_unavailable",
            Self::SemanticResultUnsuccessful => "semantic_result_unsuccessful",
            Self::ActiveOutputUnavailable => "active_output_unavailable",
            Self::StaticSourceUnavailable => "static_source_unavailable",
            Self::Join => "join",
            Self::Group => "group",
            Self::Satisfying => "satisfying",
            Self::Window => "window",
            Self::Qualify => "qualify",
            Self::Distinct => "distinct",
            Self::Order => "order",
            Self::Limit => "limit",
            Self::SetOperation => "set_operation",
            Self::IrStage => "ir_stage",
        }
    }
}
impl PartialOrd for ProjectSQLPlanBlockerKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLPlanBlockerKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan.py:335`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectSQLBlockedStage {
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    JoinOnClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinOnClause>),
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    WhereClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>),
    GroupByClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>),
    SatisfyingClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>),
    NamedWindowDeclaration(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NamedWindowDeclaration>,
    ),
    QualifyClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    DistinctClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DistinctClause>),
    OrderByClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>),
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
    LimitClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>),
    ProjectIRLogicalOperatorOccurrence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence,
        >,
    ),
    ProjectIRQueryBlockOperatorOccurrence(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
        >,
    ),
}

/// py: `_project/project_sql_plan.py:355`
pub struct ProjectSQLPlanBlocker {
    pub position: i64,
    pub kind: crate::_project::project_sql_plan::ProjectSQLPlanBlockerKind,
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub evidence: crate::py::ProjectIRQueryBlockEntryOrProjectCompletionDependencyEtc585651,
    pub site: Option<crate::_project::project_sql_plan::ProjectSQLBlockedStage>,
}
impl PartialEq for ProjectSQLPlanBlocker {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanBlocker {}
impl std::hash::Hash for ProjectSQLPlanBlocker {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:367`
pub fn _operators(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Vec<
    crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
> {
    use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as O;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
    let logical = |operators: &[std::sync::Arc<_>]| {
        operators
            .iter()
            .cloned()
            .map(O::ProjectIRLogicalOperatorOccurrence)
            .collect()
    };
    match entry {
        E::ProjectIRReusedEffectiveOutput(e) => {
            logical(&e.semantic_entry.fragment.logical_stage.operators)
        }
        E::ProjectIRReboundExistingOutput(e) => {
            logical(&e.rebuilt_fragment.logical_stage.operators)
        }
        E::ProjectIRCompletedQueryBlockOutput(e) => e
            .operators
            .iter()
            .cloned()
            .map(O::ProjectIRQueryBlockOperatorOccurrence)
            .collect(),
        _ => Vec::new(),
    }
}

/// An operator's `kind.value` (both kind enums are StrEnums; Python's set tests compare strings).
pub(crate) fn operator_kind(
    operator: &crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
) -> &'static str {
    use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as O;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as Q;
    match operator {
        O::ProjectIRLogicalOperatorOccurrence(o) => o.kind.value(),
        O::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
            Q::ProjectIRLogicalOperatorKind(kind) => kind.value(),
            Q::ProjectIRQueryBlockOperatorExtensionKind(kind) => kind.value(),
        },
    }
}

/// py: `_project/project_sql_plan.py:381`
pub fn _static_connector(
    ast: &pietto_ast::ast_nodes::Ast,
    source: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
) -> Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>> {
    use pietto_ast::ast_nodes::{Expr, LiteralValue, NameOrDotted};
    let Expr::CallExpr(call) = ast.get(source).connector else {
        return None;
    };
    let node = ast.get(call);
    let [Expr::LiteralExpr(literal)] = node.arguments.as_slice() else {
        return None;
    };
    if !matches!(ast.get(*literal).value, LiteralValue::Str(_)) {
        return None;
    }
    let spelling = match node.callee {
        NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
        NameOrDotted::DottedNameExpr(name) => ast.get(name).parts.join("."),
    };
    pietto_semantic::semantic::source_connectors::EXPLICIT_MODULE_CONNECTORS
        .contains(&spelling.as_str())
        .then_some(call)
}

type Site = Option<ProjectSQLBlockedStage>;

/// One blocker as `add` appends it.
fn push_blocker(
    result: &mut Vec<std::sync::Arc<ProjectSQLPlanBlocker>>,
    kind: ProjectSQLPlanBlockerKind,
    owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
    evidence: crate::py::ProjectIRQueryBlockEntryOrProjectCompletionDependencyEtc585651,
    site: Site,
) {
    result.push(std::sync::Arc::new(ProjectSQLPlanBlocker {
        position: result.len() as i64,
        kind,
        owner: owner.clone(),
        evidence,
        site,
    }));
}

/// The exception classes `_blockers` turns into a WINDOW blocker.
fn window_caught(error: &Raised) -> bool {
    matches!(
        error.class,
        "ValueError" | "TypeError" | "AttributeError" | "KeyError" | "IndexError"
    )
}

/// py: `_project/project_sql_plan.py:398`
pub fn _blockers(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    selected: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanBlocker>>, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan::constructions::hit();
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_joins as joining;
    use crate::_project::project_sql_plan_results as results;
    use crate::_project::project_sql_plan_windows as windows;
    use crate::py::ProjectIRQueryBlockEntryOrProjectCompletionDependencyEtc585651 as Evidence;
    use ProjectSQLBlockedStage as S;
    use ProjectSQLPlanBlockerKind as K;
    use pietto_ast::ast_nodes::{Definition as D, Expr, NodeKind as N};
    use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as L;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
    use std::collections::{BTreeSet, HashMap};
    let mut result = Vec::new();
    let orderings = results::order_index(completed)?;
    if !completed.ok {
        push_blocker(
            &mut result,
            K::SemanticResultUnsuccessful,
            selected,
            Evidence::ProjectConcreteCompletedSemanticResult(completed.clone()),
            None,
        );
    }
    let root = bundle.root();
    let mut block_reads: HashMap<usize, BTreeSet<pietto_ast::ast_nodes::NodeId>> = HashMap::new();
    for edge in &root.expression_uses {
        block_reads
            .entry(std::sync::Arc::as_ptr(&edge.r#use.consumer) as usize)
            .or_default()
            .insert(edge.r#use.evidence.read.expression.raw());
    }
    // A captured field read is lowered only through its imaged capture edge.
    let mut captured_reads: HashMap<usize, BTreeSet<pietto_ast::ast_nodes::NodeId>> =
        HashMap::new();
    for captured in &root.captured_fields {
        captured_reads
            .entry(std::sync::Arc::as_ptr(&captured.capture.capture.inner) as usize)
            .or_default()
            .insert(captured.expression.raw());
    }
    let closure = _closure(bundle, selected)?;
    // The relations of the statement whose rows something else than a set operation reads.
    let within: BTreeSet<_OwnerKey> = closure.iter().map(|e| _owner_key(&e.owner())).collect();
    let mut read: BTreeSet<_OwnerKey> = (root.dependencies.iter())
        .filter(|edge| {
            !matches!(
                edge.consumer.definition,
                O::Definition(D::SetRelationDef(_))
            )
        })
        .filter(|edge| within.contains(&_owner_key(&edge.consumer)))
        .map(|edge| _owner_key(&edge.target))
        .collect();
    read.extend(
        (root.expression_uses.iter())
            .filter(|edge| within.contains(&_owner_key(&edge.r#use.consumer)))
            .map(|edge| _owner_key(&edge.r#use.target)),
    );
    read.insert(_owner_key(selected));
    for entry in closure {
        let owner = entry.owner();
        let definition = &owner.definition;
        let evidence = || Evidence::ProjectIRQueryBlockEntry(entry.clone());
        let kind = ast.kind(pietto_project_core::_project::module_catalog::occ_def_raw(
            definition,
        ));
        if !_KNOWN_DEFINITIONS.contains(&kind) {
            push_blocker(&mut result, K::IrStage, &owner, evidence(), None);
            continue;
        }
        let concrete = entry.concrete();
        if concrete.is_none() {
            push_blocker(
                &mut result,
                K::ActiveOutputUnavailable,
                &owner,
                evidence(),
                None,
            );
        }
        match definition {
            O::Definition(D::SourceDef(source)) => {
                if _static_connector(ast, *source).is_none() {
                    push_blocker(
                        &mut result,
                        K::StaticSourceUnavailable,
                        &owner,
                        evidence(),
                        None,
                    );
                }
            }
            O::Definition(D::SetRelationDef(_)) => {
                if !matches!(
                    entry,
                    E::ProjectIRCompletedSetOperationOutput(_) | E::ProjectIRQueryBlockTerminal(_)
                ) {
                    return Err(Raised::value_error(
                        "SET body requires its exact completed SET IR entry",
                    ));
                }
            }
            O::ValuesRelationDef(_) | O::TableFunctionRelationDef(_) | O::UnnestRelationDef(_) => {
                if !matches!(
                    entry,
                    E::ProjectIRCompletedValuesOutput(_) | E::ProjectIRQueryBlockTerminal(_)
                ) {
                    return Err(Raised::value_error(
                        "VALUES body requires its exact completed IR entry",
                    ));
                }
            }
            O::Definition(D::TableDef(_) | D::QueryDef(_)) => {
                let select = select_def(ast, definition).expect("TABLE or QUERY");
                if joining::joined_tail(&entry).is_none() {
                    for clause in &select.join_clauses {
                        push_blocker(
                            &mut result,
                            K::Join,
                            &owner,
                            evidence(),
                            Some(S::JoinClause(*clause)),
                        );
                    }
                } else {
                    for image in joining::join_images(&entry)? {
                        let condition = &image.condition;
                        if condition.expression.is_some()
                            && let Some(blocker) = _match_blocker(ast, condition)?
                        {
                            let site = ast
                                .get(condition.r#use.clause)
                                .on_clause
                                .map(S::JoinOnClause);
                            push_blocker(&mut result, blocker, &owner, evidence(), site);
                        }
                    }
                }
                let aggregate = match &concrete {
                    Some(concrete) => aggregation::authority(ast, completed, concrete)?,
                    None => None,
                };
                if aggregate.is_none() {
                    if let Some(clause) = select.group_by_clause {
                        push_blocker(
                            &mut result,
                            K::Group,
                            &owner,
                            evidence(),
                            Some(S::GroupByClause(clause)),
                        );
                    }
                    if let Some(clause) = select.satisfying_clause {
                        push_blocker(
                            &mut result,
                            K::Satisfying,
                            &owner,
                            evidence(),
                            Some(S::SatisfyingClause(clause)),
                        );
                    }
                }
                let mut window_view = None;
                if let Some(concrete) = &concrete {
                    let mut attempt = || -> Result<(), Raised> {
                        window_view = windows::authority(concrete)?;
                        let Some(view) = &window_view else {
                            return Ok(());
                        };
                        for source in windows::sources(view) {
                            if !windows::ready(ast, &source, concrete, aggregate.as_deref())? {
                                push_blocker(&mut result, K::Window, &owner, evidence(), None);
                            }
                        }
                        if let Some(qualify) = &view.qualify {
                            let clause = select
                                .qualify_clause
                                .expect("QUALIFY evidence has its clause");
                            let references = windows::qualifier_references(ast, qualify)?;
                            let terminals: Vec<Expr> = references
                                .iter()
                                .map(windows::reference_expression)
                                .collect();
                            let nodes = row::scalar_nodes(
                                ast,
                                ast.get(clause).expression,
                                &terminals,
                                &|_| false,
                            )?;
                            let types = windows::qualify_types(qualify)?;
                            const SUPPORTED: &[N] = &[
                                N::LiteralExpr,
                                N::ParameterRefExpr,
                                N::NameExpr,
                                N::DottedNameExpr,
                                N::WindowExpr,
                                N::UnaryExpr,
                                N::BinaryExpr,
                                N::ComparisonExpr,
                                N::IsNullExpr,
                                N::BetweenExpr,
                                N::ConditionalExpr,
                                N::MembershipExpr,
                                N::CastExpr,
                                N::CallExpr,
                            ];
                            if nodes.iter().any(|node| {
                                matches!(node, Expr::CallExpr(call) if _callable_symbol(ast, *call).is_none())
                            }) {
                                push_blocker(&mut result, K::CallAuthority, &owner, evidence(), Some(S::QualifyClause(clause)));
                            } else if nodes.iter().any(|node| {
                                !SUPPORTED.contains(&node.kind())
                                    || types.get(node).is_none_or(|value| value.kind != pietto_semantic::semantic::model::ValueTypeKind::Known)
                            }) {
                                push_blocker(&mut result, K::ExpressionEvidence, &owner, evidence(), Some(S::QualifyClause(clause)));
                            }
                            for reference in &references {
                                windows::qualify_target(
                                    ast,
                                    qualify,
                                    reference,
                                    aggregate.as_deref(),
                                )?;
                            }
                        }
                        Ok(())
                    };
                    match attempt() {
                        Ok(()) => {}
                        Err(error) if window_caught(&error) => {
                            push_blocker(&mut result, K::Window, &owner, evidence(), None);
                        }
                        Err(error) => return Err(error),
                    }
                }
                if let Some(concrete) = &concrete
                    && let Some(unready) = results::unready_site(ast, concrete, &orderings)?
                {
                    let site = match unready {
                        results::UnreadySite::OrderByClause(clause) => S::OrderByClause(clause),
                        results::UnreadySite::OrderItem(item) => S::OrderItem(item),
                    };
                    push_blocker(&mut result, K::Order, &owner, evidence(), Some(site));
                }
                // Capture operator-only stages (e.g. GLOBAL aggregation or inline window).
                for operator in _operators(&entry) {
                    let kind = operator_kind(&operator);
                    if aggregate.is_some()
                        && [L::GroupAggregate.value(), L::ResultFilter.value()].contains(&kind)
                    {
                        continue;
                    }
                    if window_view.is_some() && ["window_evaluation", "qualify"].contains(&kind) {
                        continue;
                    }
                    let passthrough = [
                        L::RelationInput,
                        L::RowFilter,
                        L::FinalProjection,
                        L::RelationOrdering,
                        L::Limit,
                    ]
                    .map(L::value);
                    if !passthrough.contains(&kind) && kind != "distinct" {
                        use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Op;
                        let site = match operator {
                            Op::ProjectIRLogicalOperatorOccurrence(o) => {
                                S::ProjectIRLogicalOperatorOccurrence(o)
                            }
                            Op::ProjectIRQueryBlockOperatorOccurrence(o) => {
                                S::ProjectIRQueryBlockOperatorOccurrence(o)
                            }
                        };
                        push_blocker(&mut result, K::IrStage, &owner, evidence(), Some(site));
                    }
                }
                if let Some(concrete) = &concrete {
                    // Only a set operation gives an output that is only None a type.
                    if read.contains(&_owner_key(&owner)) {
                        let fields = entry_active_output(concrete).field_evidence();
                        for (field, item) in fields.iter().zip(&select.select_items) {
                            if field.is_untyped_none() {
                                let site = Some(S::SelectItem(*item));
                                push_blocker(
                                    &mut result,
                                    K::ExpressionEvidence,
                                    &owner,
                                    evidence(),
                                    site,
                                );
                            }
                        }
                    }
                    let key = std::sync::Arc::as_ptr(&owner) as usize;
                    for (kind, site) in _row_blockers(
                        ast,
                        completed,
                        concrete,
                        &block_reads.get(&key).cloned().unwrap_or_default(),
                        &captured_reads.get(&key).cloned().unwrap_or_default(),
                    )? {
                        push_blocker(&mut result, kind, &owner, evidence(), site);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(result)
}

/// A row value site of `_row_blockers` and `_joined_row_blockers`.
#[derive(Clone, Copy)]
enum RowSite {
    Let(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    Where(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>),
    Select(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
}

impl RowSite {
    fn expression(self, ast: &pietto_ast::ast_nodes::Ast) -> pietto_ast::ast_nodes::Expr {
        match self {
            Self::Let(id) => ast.get(id).expression,
            Self::Where(id) => ast.get(id).expression,
            Self::Select(id) => ast.get(id).expression,
        }
    }

    fn stage(self) -> ProjectSQLBlockedStage {
        match self {
            Self::Let(id) => ProjectSQLBlockedStage::LetBinding(id),
            Self::Where(id) => ProjectSQLBlockedStage::WhereClause(id),
            Self::Select(id) => ProjectSQLBlockedStage::SelectItem(id),
        }
    }
}

/// An ungrouped SELECT item's expression is a window or a Collect read (no row value site).
fn projected_whole(
    ast: &pietto_ast::ast_nodes::Ast,
    item: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
) -> bool {
    matches!(
        ast.get(item).expression,
        pietto_ast::ast_nodes::Expr::WindowExpr(_)
            | pietto_ast::ast_nodes::Expr::CollectRelationExpr(_)
    )
}

const ROW_SUPPORTED: &[pietto_ast::ast_nodes::NodeKind] = {
    use pietto_ast::ast_nodes::NodeKind as N;
    &[
        N::LiteralExpr,
        N::ParameterRefExpr,
        N::NameExpr,
        N::DottedNameExpr,
        N::UnaryExpr,
        N::BinaryExpr,
        N::ComparisonExpr,
        N::IsNullExpr,
        N::BetweenExpr,
        N::ConditionalExpr,
        N::MembershipExpr,
        N::CastExpr,
        N::CallExpr,
    ]
};

fn is_leaf(node: &pietto_ast::ast_nodes::Expr) -> bool {
    matches!(
        node,
        pietto_ast::ast_nodes::Expr::NameExpr(_) | pietto_ast::ast_nodes::Expr::DottedNameExpr(_)
    )
}

fn known(value: &pietto_semantic::semantic::model::ValueType) -> bool {
    value.kind == pietto_semantic::semantic::model::ValueTypeKind::Known
}

/// `_site_block_reads` over the sites the block-read check keeps: every non-LET site and
/// each LET whose expression holds an ANY scope.
fn kept_site_block_reads(
    ast: &pietto_ast::ast_nodes::Ast,
    sites: &[RowSite],
) -> Result<std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId>, Raised> {
    let mut kept = Vec::new();
    for site in sites {
        let expression = site.expression(ast);
        if !matches!(site, RowSite::Let(_))
            || crate::_project::project_sql_plan_expressions::scalar_nodes(
                ast,
                expression,
                &[],
                &|_| false,
            )?
            .iter()
            .any(|n| matches!(n, pietto_ast::ast_nodes::Expr::AnyExpr(_)))
        {
            kept.push(expression);
        }
    }
    _site_block_reads(ast, &kept)
}

/// py: `_project/project_sql_plan.py:580`
pub fn _row_blockers(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    block_reads: &std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId>,
    captured: &std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId>,
) -> Result<Vec<(ProjectSQLPlanBlockerKind, Site)>, Raised> {
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLOrdinaryEvidence as O, ProjectSQLScalarEvidence as E,
    };
    use crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26 as Selected;
    use crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression as Where;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as A;
    use ProjectSQLPlanBlockerKind as K;
    use pietto_ast::ast_nodes::{Expr, NodeKind as N};
    use pietto_project_core::_project::let_scope_facts::ProjectLetScopeFactsStatus as Status;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole as FR,
        ProjectModuleWhereReferenceRole as WR, ProjectNestedCarryReference,
    };
    use pietto_project_core::py::Role;
    use std::collections::BTreeSet;
    use std::sync::Arc;
    let rows = row::row_authority(ast, completed, entry)?;
    let owner = crate::_project::project_sql_plan::entry_owner(entry);
    let definition = &owner.definition;
    let aggregate = aggregation::authority(ast, completed, entry)?;
    let authority = match &rows {
        Some(A::ProjectSQLJoinedRowAuthority(authority)) => {
            let mut result =
                _joined_row_blockers(ast, entry, authority, aggregate.is_some(), block_reads)?;
            result.extend(_aggregate_blockers(
                ast,
                entry,
                rows.as_ref().expect("joined"),
                aggregate.as_ref(),
            )?);
            return Ok(result);
        }
        Some(A::ProjectSQLRowAuthority(authority)) => authority,
        None => return Ok(vec![(K::ExpressionEvidence, None)]),
    };
    let scope = &authority.let_scope;
    if !matches!(scope.status, Status::Absent | Status::Concrete) {
        return Ok(vec![(K::ExpressionEvidence, None)]);
    }
    let definition_raw = pietto_project_core::_project::module_catalog::occ_def_raw(definition);
    let scope_definition = scope.definition.as_ref().map(|d| match d {
        pietto_project_core::py::TableDefOrQueryDef::TableDef(id) => id.raw(),
        pietto_project_core::py::TableDefOrQueryDef::QueryDef(id) => id.raw(),
    });
    if scope_definition != Some(definition_raw)
        || !scope
            .input_schema
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &authority.input_schema))
        || authority
            .lets
            .iter()
            .enumerate()
            .any(|(i, fact)| fact.binding_ordinal != i as i64)
        || authority
            .selections
            .iter()
            .enumerate()
            .any(|(i, fact)| fact.selected_output_ordinal != i as i64)
    {
        return Ok(vec![(K::ExpressionEvidence, None)]);
    }
    let select =
        select_def(ast, definition).ok_or_else(|| Raised::new("AttributeError", "where_clause"))?;
    let mut sites: Vec<(RowSite, Option<E>, Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>)> =
        authority
            .lets
            .iter()
            .map(|f| {
                (
                    RowSite::Let(f.binding),
                    Some(E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f.clone()))),
                    f.references.clone(),
                )
            })
            .collect();
    if let Some(clause) = select.where_clause {
        let evidence = authority.r#where.as_ref().map(|w| {
            E::ProjectSQLOrdinaryEvidence(match w {
                Where::ProjectModuleWhereFact(f) => O::ProjectModuleWhereFact(f.clone()),
                Where::ProjectNoJoinScalarExpression(f) => {
                    O::ProjectNoJoinScalarExpression(f.clone())
                }
            })
        });
        sites.push((
            RowSite::Where(clause),
            evidence,
            authority.where_references.clone(),
        ));
    }
    let ungrouped = aggregate.is_none();
    if ungrouped {
        strict_zip(&[
            authority.selections.len(),
            authority.selected_evidence.len(),
            authority.selected_references.len(),
        ])?;
        for ((f, evidence), references) in authority
            .selections
            .iter()
            .zip(&authority.selected_evidence)
            .zip(&authority.selected_references)
        {
            if projected_whole(ast, f.item) {
                continue;
            }
            let evidence = evidence.as_ref().map(|e| match e {
                Selected::ProjectModuleSelectExpressionFact(f) => {
                    E::ProjectSQLOrdinaryEvidence(O::ProjectModuleSelectExpressionFact(f.clone()))
                }
                Selected::ProjectNoJoinScalarExpression(f) => {
                    E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(f.clone()))
                }
                Selected::ProjectModuleNestedCarryFact(f) => {
                    E::ProjectModuleNestedCarryFact(f.clone())
                }
            });
            sites.push((RowSite::Select(f.item), evidence, references.clone()));
        }
    }
    let mut blockers = Vec::new();
    let mut excluded: BTreeSet<_> = BTreeSet::new();
    for condition in join_condition_entries(completed) {
        if Arc::ptr_eq(&condition.r#use.owner, &owner) {
            excluded.extend(
                existence_values(&E::ProjectJoinCondition(condition.clone()))
                    .iter()
                    .map(|value| value.expression.raw()),
            );
        }
    }
    if ungrouped {
        excluded.extend(_collect_reads(ast, &authority.selections));
    }
    let site_kinds: Vec<RowSite> = sites.iter().map(|(site, _, _)| *site).collect();
    let in_sites = kept_site_block_reads(ast, &site_kinds)?;
    if block_reads
        .iter()
        .any(|read| !excluded.contains(read) && !in_sites.contains(read))
    {
        // A block read outside a WHERE or ungrouped SELECT value is not lowered.
        blockers.push((K::ExpressionEvidence, None));
    }
    let binding_ordinals: std::collections::HashMap<_, _> = authority
        .lets
        .iter()
        .enumerate()
        .map(|(i, f)| (f.binding.raw(), i))
        .collect();
    let selection_ordinals: std::collections::HashMap<_, _> = authority
        .selections
        .iter()
        .enumerate()
        .map(|(i, f)| (f.item.raw(), i))
        .collect();
    let input_fields: Vec<_> = authority.input_schema.fields.values().cloned().collect();
    for (site, evidence, references) in &sites {
        let nested_reads = listed_reads(references);
        let nested = |n: Expr| nested_reads.contains(&n.raw());
        let normalized = match evidence {
            Some(evidence) => _normalized_scalar_expression(ast, site.expression(ast), evidence)?,
            None => site.expression(ast),
        };
        let nodes = row::scalar_nodes(ast, normalized, &[], &nested)?;
        let values_of = |evidence: &Option<E>| match evidence {
            Some(evidence) => existence_values(evidence),
            None => Vec::new(),
        };
        let mut admitted_reads = block_reads.clone();
        for value in values_of(evidence) {
            if block_reads.contains(&value.input.binding.expression(ast).raw()) {
                admitted_reads.insert(value.expression.raw());
            }
        }
        let is_let = matches!(site, RowSite::Let(_));
        if nodes.iter().any(|n| {
            matches!(n, Expr::CallExpr(call) if _callable_symbol(ast, *call).is_none())
                && row::list_parts(ast, *n, &nested).is_none()
        }) {
            blockers.push((K::CallAuthority, Some(site.stage())));
            continue;
        }
        if nodes.iter().any(|n| {
            _BLOCK_READS.contains(&n.kind())
                && ((is_let && n.kind() != N::AnyExpr) || !admitted_reads.contains(&n.raw()))
        }) || nodes
            .iter()
            .any(|n| n.kind() == N::CapturedFieldExpr && (is_let || !captured.contains(&n.raw())))
        {
            // A block read needs its own retained expression block use, a
            // captured field its imaged capture edge, and a row let stays a
            // value of its input row only.
            blockers.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        }
        let Some(evidence) = evidence else {
            blockers.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        };
        if nodes.iter().any(|n| {
            !ROW_SUPPORTED.contains(&n.kind())
                && !_BLOCK_READS.contains(&n.kind())
                && n.kind() != N::CapturedFieldExpr
        }) {
            blockers.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        }
        let (ordinal, role, prefix): (
            usize,
            Role,
            &[pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>],
        ) = match site {
            RowSite::Let(binding) => {
                let ordinal = *binding_ordinals
                    .get(&binding.raw())
                    .ok_or_else(|| Raised::new("KeyError", "binding"))?;
                (
                    ordinal,
                    Role::ProjectModuleFactOccurrenceRole(FR::LetValue),
                    &scope.bindings[..ordinal.min(scope.bindings.len())],
                )
            }
            RowSite::Where(_) => (
                0,
                Role::ProjectModuleWhereReferenceRole(WR::WhereValue),
                &scope.bindings[..],
            ),
            RowSite::Select(item) => (
                *selection_ordinals
                    .get(&item.raw())
                    .ok_or_else(|| Raised::new("KeyError", "item"))?,
                Role::ProjectModuleFactOccurrenceRole(FR::SelectValue),
                &scope.bindings[..],
            ),
        };
        let leaves: Vec<Expr> = outer_scalar_nodes(ast, normalized, &nested)?
            .into_iter()
            .filter(is_leaf)
            .collect();
        let references_valid = leaves.len() == references.len()
            && references
                .iter()
                .zip(&leaves)
                .enumerate()
                .all(|(i, (r, leaf))| {
                    Arc::ptr_eq(&r.owner, &owner)
                        && pietto_project_core::_project::project_scalar_references::_name_expr(
                            &r.expression,
                        )
                        .raw()
                            == leaf.raw()
                        && r.role == role
                        && r.container_ordinal == ordinal as i64
                        && r.dependency_ordinal == i as i64
                        && r.selected_output_candidates.is_empty()
                        && r.let_candidates.iter().all(|b| prefix.contains(b))
                        && match &r.input_field {
                            Some(field) => input_fields.iter().any(|f| Arc::ptr_eq(f, field)),
                            None => r.let_candidates.len() == 1,
                        }
                });
        let mut contextual = match evidence {
            E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f)) => {
                Arc::ptr_eq(&f.owner, &owner) && Arc::ptr_eq(&f.scope_facts, scope)
            }
            E::ProjectModuleNestedCarryFact(f) => {
                Arc::ptr_eq(&f.owner, &owner)
                    && f.namespace.is_none()
                    && matches!(
                        (&f.reference, references.as_slice()),
                        (ProjectNestedCarryReference::ProjectModuleExpressionReferenceFact(a), [b]) if Arc::ptr_eq(a, b)
                    )
            }
            E::ProjectSQLOrdinaryEvidence(O::ProjectModuleWhereFact(f)) => {
                Arc::ptr_eq(&f.owner, &owner)
                    && Arc::ptr_eq(&f.input_schema, &authority.input_schema)
                    && Arc::ptr_eq(&f.let_scope, scope)
            }
            E::ProjectSQLOrdinaryEvidence(O::ProjectModuleSelectExpressionFact(f)) => {
                Arc::ptr_eq(&f.selection.owner, &owner)
                    && f.input_schema
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &authority.input_schema))
                    && Arc::ptr_eq(&f.let_scope, scope)
            }
            E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(f)) => {
                Arc::ptr_eq(&f.owner, &owner)
                    && Arc::ptr_eq(&f.input_schema, &authority.input_schema)
                    && Arc::ptr_eq(&f.let_scope, scope)
            }
            _ => unreachable!("a no-join row site reads module or no-join evidence"),
        };
        let values = crate::_project::project_sql_plan::expression_types(ast, evidence)?;
        if let E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f)) = evidence {
            let name = &ast.get(f.binding).name;
            let same =
                |a: Option<&Arc<pietto_semantic::semantic::model::ValueType>>,
                 b: Option<&Arc<pietto_semantic::semantic::model::ValueType>>| {
                    match (a, b) {
                        (None, None) => true,
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    }
                };
            contextual = contextual
                && f.binding_ordinal == ordinal as i64
                && same(f.value_type.as_ref(), scope.value_types.get(name))
                && values
                    .get(&site.expression(ast))
                    .is_some_and(|v| f.value_type.as_ref().is_some_and(|t| Arc::ptr_eq(v, t)));
        }
        let mut unknown = false;
        for n in &nodes {
            unknown |= match values.get(n) {
                None => true,
                Some(value) => {
                    !known(value)
                        && !_any_null_predicate(ast, *n, evidence)
                        && !_carried(ast, *n, evidence)
                }
            };
        }
        if !contextual
            || !references_valid
            || unknown
            || references
                .iter()
                .any(|r| r.status != ProjectModuleCandidateBucketStatus::Concrete)
        {
            blockers.push((K::ExpressionEvidence, Some(site.stage())));
        }
    }
    blockers.extend(_aggregate_blockers(
        ast,
        entry,
        rows.as_ref().expect("row authority"),
        aggregate.as_ref(),
    )?);
    Ok(blockers)
}

/// `completed.roots.join_conditions.entries`.
fn join_condition_entries(
    completed: &pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
) -> &[std::sync::Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>]
{
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as J;
    match &completed.roots.join_conditions {
        J::ProjectJoinConditionSet(set) => &set.entries,
        J::ProjectJoinConditionCompletion(completion) => &completion.entries,
    }
}

/// `evidence.namespace` of a joined row site's evidence.
fn joined_namespace(
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> Option<
    std::sync::Arc<
        pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace,
    >,
> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    match evidence {
        E::ProjectJoinedLetValue(v) => Some(v.namespace.clone()),
        E::ProjectConcreteJoinedNamespaceExpression(v) => Some(v.namespace.clone()),
        E::ProjectModuleNestedCarryFact(v) => v.namespace.clone(),
        _ => None,
    }
}

/// py: `_project/project_sql_plan.py:792`
pub fn _joined_row_blockers(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    authority: &crate::_project::project_sql_plan_expressions::ProjectSQLJoinedRowAuthority,
    aggregating: bool,
    block_reads: &std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId>,
) -> Result<Vec<(ProjectSQLPlanBlockerKind, Site)>, Raised> {
    use crate::_project::project_sql_plan_aggregation::Reference as R;
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    use crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f as Selected;
    use ProjectSQLPlanBlockerKind as K;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus;
    use pietto_project_core::_project::project_scalar_namespaces::{
        ProjectJoinedNamespaceReferenceResolution as N, ProjectScalarNamespaceStage as Stage,
    };
    use pietto_project_core::_project::project_scalar_references::_name_expr;
    use std::sync::Arc;
    let owner = entry_owner(entry);
    let select = select_def(ast, &owner.definition)
        .ok_or_else(|| Raised::new("AttributeError", "let_clause"))?;
    let bindings = match select.let_clause {
        None => Vec::new(),
        Some(clause) => ast.get(clause).bindings.clone(),
    };
    let namespaces = &authority.namespaces;
    if !Arc::ptr_eq(&authority.binding_environment.ledger.owner, &owner)
        || !Arc::ptr_eq(
            &namespaces.binding_environment,
            &authority.binding_environment,
        )
        || authority.lets.len() != bindings.len()
        || namespaces.binding_namespaces.len() != bindings.len()
        || namespaces.occurrences.len() != bindings.len()
        || authority
            .lets
            .iter()
            .zip(&namespaces.occurrences)
            .zip(&bindings)
            .any(|((value, occurrence), binding)| {
                !Arc::ptr_eq(&value.occurrence, occurrence) || occurrence.binding != *binding
            })
        || authority.selections.len() != select.select_items.len()
        || (!aggregating && authority.selected_evidence.len() != authority.selections.len())
        || (!aggregating && authority.selected_references.len() != authority.selections.len())
        || authority
            .selections
            .iter()
            .zip(&select.select_items)
            .any(|(fact, item)| fact.item != *item)
    {
        return Ok(vec![(K::ExpressionEvidence, None)]);
    }
    if authority.lets.iter().enumerate().any(|(i, value)| {
        let namespace = &value.namespace;
        value.occurrence.source_ordinal != i as i64
            || namespace.binding_ordinal != Some(i as i64)
            || !Arc::ptr_eq(namespace, &namespaces.binding_namespaces[i])
            || namespace.stage != Stage::LetBinding
            || namespace.let_values.len() != i
            || namespace
                .let_values
                .iter()
                .zip(&authority.lets[..i])
                .any(|(a, b)| !Arc::ptr_eq(a, b))
    }) || authority
        .selections
        .iter()
        .enumerate()
        .any(|(i, f)| f.selected_output_ordinal != i as i64)
    {
        return Ok(vec![(K::ExpressionEvidence, None)]);
    }
    let mut sites: Vec<(RowSite, Option<E>, Vec<R>)> = authority
        .lets
        .iter()
        .map(|value| {
            (
                RowSite::Let(value.occurrence.binding),
                Some(E::ProjectJoinedLetValue(value.clone())),
                value
                    .resolutions
                    .iter()
                    .cloned()
                    .map(R::ProjectJoinedNamespaceReferenceResolution)
                    .collect(),
            )
        })
        .collect();
    if let Some(clause) = select.where_clause {
        sites.push((
            RowSite::Where(clause),
            authority
                .r#where
                .clone()
                .map(E::ProjectConcreteJoinedNamespaceExpression),
            authority
                .where_references
                .iter()
                .cloned()
                .map(R::ProjectJoinedNamespaceReferenceResolution)
                .collect(),
        ));
    }
    if !aggregating {
        strict_zip(&[
            authority.selections.len(),
            authority.selected_evidence.len(),
            authority.selected_references.len(),
        ])?;
        for ((fact, evidence), references) in authority
            .selections
            .iter()
            .zip(&authority.selected_evidence)
            .zip(&authority.selected_references)
        {
            if projected_whole(ast, fact.item) {
                continue;
            }
            let evidence = evidence.as_ref().map(|e| match e {
                Selected::ProjectConcreteJoinedNamespaceExpression(v) => {
                    E::ProjectConcreteJoinedNamespaceExpression(v.clone())
                }
                Selected::ProjectModuleNestedCarryFact(v) => {
                    E::ProjectModuleNestedCarryFact(v.clone())
                }
            });
            sites.push((
                RowSite::Select(fact.item),
                evidence,
                references.iter().map(row::joined_reference).collect(),
            ));
        }
    }
    let mut result = Vec::new();
    let mut excluded = std::collections::BTreeSet::new();
    for r#use in &authority.binding_environment.ledger.uses {
        if let Some(on_clause) = ast.get(r#use.clause).on_clause {
            for node in row::scalar_nodes(ast, ast.get(on_clause).expression, &[], &|_| false)? {
                if matches!(node, Expr::AnyExpr(_)) {
                    excluded.insert(node.raw());
                }
            }
        }
    }
    if !aggregating {
        excluded.extend(_collect_reads(ast, &authority.selections));
    }
    let site_kinds: Vec<RowSite> = sites.iter().map(|(site, _, _)| *site).collect();
    let in_sites = kept_site_block_reads(ast, &site_kinds)?;
    if block_reads
        .iter()
        .any(|read| !excluded.contains(read) && !in_sites.contains(read))
    {
        result.push((K::ExpressionEvidence, None));
    }
    for (site, evidence, references) in &sites {
        let Some(evidence) = evidence else {
            result.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        };
        let namespace = joined_namespace(evidence);
        let post_let = &namespaces.post_let;
        if !matches!(evidence, E::ProjectJoinedLetValue(_))
            && namespace.as_ref().is_none_or(|namespace| {
                !Arc::ptr_eq(namespace, post_let)
                    || namespace.stage != Stage::PostLet
                    || namespace.binding_ordinal.is_some()
                    || namespace.let_values.len() != authority.lets.len()
                    || namespace
                        .let_values
                        .iter()
                        .zip(&authority.lets)
                        .any(|(a, b)| !Arc::ptr_eq(a, b))
            })
        {
            result.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        }
        let namespace = namespace.expect("checked above");
        let normalized = _normalized_scalar_expression(ast, site.expression(ast), evidence)?;
        let leaves: Vec<Expr> = outer_scalar_nodes(ast, normalized, &|_| false)?
            .into_iter()
            .filter(is_leaf)
            .collect();
        // Python's `or` chain reads the references only once the environment and count hold.
        let mut keyed = Arc::ptr_eq(
            &namespace.binding_environment,
            &authority.binding_environment,
        ) && leaves.len() == references.len();
        for (reference, leaf) in references.iter().zip(&leaves) {
            if !keyed {
                break;
            }
            keyed = row::reference_expression(ast, reference)?.raw() == leaf.raw()
                && row::reference_key(reference)?.is_some();
        }
        if !keyed {
            result.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        }
        let value_types = joined_value_types(ast, evidence);
        let mut references_valid = true;
        for resolution in references {
            let R::ProjectJoinedNamespaceReferenceResolution(resolution) = resolution else {
                references_valid = false;
                continue;
            };
            let reference = resolution.reference();
            let typed = |target_type: &Arc<pietto_semantic::semantic::model::ValueType>| {
                value_types
                    .get(&_name_expr(&reference.expression))
                    .is_some_and(|t| Arc::ptr_eq(t, target_type))
            };
            let environment = Arc::ptr_eq(
                &reference.environment,
                &namespace.binding_environment.scalar_environment,
            );
            references_valid &= match resolution {
                N::ProjectJoinedLetReferenceResolution(r) => {
                    environment
                        && typed(&r.target.value_type)
                        && Arc::ptr_eq(&r.namespace, &namespace)
                        && namespace
                            .let_values
                            .iter()
                            .any(|v| Arc::ptr_eq(v, &r.target))
                }
                N::ProjectScalarReferenceResolution(r) => match &r.target {
                    None => false,
                    Some(target) => {
                        environment
                            && typed(&target.value_type)
                            && r.status == ProjectModuleCandidateBucketStatus::Concrete
                            && matches!(r.candidates.as_slice(), [c] if Arc::ptr_eq(c, target))
                            && namespace
                                .visible_fields()
                                .iter()
                                .any(|f| Arc::ptr_eq(f, target))
                    }
                },
            };
        }
        if !references_valid {
            result.push((K::ExpressionEvidence, Some(site.stage())));
            continue;
        }
        let reads = match evidence {
            E::ProjectJoinedLetValue(_) => existence_values(evidence)
                .iter()
                .map(|value| value.input.binding.expression(ast).raw())
                .collect(),
            _ => block_reads.clone(),
        };
        let mut kind = _scalar_blocker(ast, normalized, evidence, None, &reads)?;
        if kind == Some(K::ExpressionEvidence)
            && let RowSite::Select(item) = site
            && let [reference] = references.as_slice()
            && pietto_project_core::_project::row_expression_type_facts::admits_nested_carry(
                ast,
                ast.get(*item).expression,
                &crate::_project::project_sql_plan_windows::relation_definition(&owner.definition)
                    .expect("TABLE or QUERY"),
                owner.let_position.is_some(),
            )
        {
            let nested = match reference {
                R::ProjectJoinedNamespaceReferenceResolution(
                    N::ProjectScalarReferenceResolution(r),
                ) => r.target.as_ref().is_some_and(|t| {
                    t.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation
                }),
                R::ProjectJoinedNamespaceReferenceResolution(
                    N::ProjectJoinedLetReferenceResolution(_),
                ) => {
                    return Err(Raised::new(
                        "AttributeError",
                        "'ProjectJoinedLetValue' object has no attribute 'evidence'",
                    ));
                }
                _ => false,
            };
            if nested {
                kind = None;
            }
        }
        if let Some(kind) = kind {
            result.push((kind, Some(site.stage())));
        }
    }
    Ok(result)
}

/// `evidence.value_types` of a joined row site's evidence.
fn joined_value_types(
    ast: &pietto_ast::ast_nodes::Ast,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> indexmap::IndexMap<
    pietto_ast::ast_nodes::Expr,
    std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    match evidence {
        E::ProjectJoinedLetValue(v) => v.value_types.clone(),
        E::ProjectConcreteJoinedNamespaceExpression(v) => v.value_types.clone(),
        E::ProjectModuleNestedCarryFact(v) => v.value_types(ast),
        _ => indexmap::IndexMap::new(),
    }
}

/// py: `_project/project_sql_plan.py:969`
pub fn existence_values(
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> Vec<std::sync::Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>> {
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::ProjectSQLOrdinaryEvidence as O;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    let roots = match evidence {
        E::ProjectJoinCondition(condition) => condition.environment.existence_values.clone(),
        E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(value)) => {
            value.existence_values.clone()
        }
        E::ProjectConcreteJoinedNamespaceExpression(value)
        | E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(value)) => {
            value.existence_values.clone()
        }
        E::ProjectJoinedLetValue(value) => value.existence_values.clone(),
        E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(fact)) => fact
            .scope_facts
            .existence_values
            .iter()
            .filter(|value| value.context == fact.binding.raw())
            .cloned()
            .collect(),
        _ => return Vec::new(),
    };
    let mut values = Vec::new();
    let mut pending: Vec<_> = roots.into_iter().rev().collect();
    while let Some(value) = pending.pop() {
        pending.extend(value.nested.iter().rev().cloned());
        values.push(value);
    }
    values
}

/// py: `_project/project_sql_plan.py:964`
///
/// Expression nodes that read a whole block through an expression block use.
pub static _BLOCK_READS: &[pietto_ast::ast_nodes::NodeKind] = &[
    pietto_ast::ast_nodes::NodeKind::RelationExistsExpr,
    pietto_ast::ast_nodes::NodeKind::RelationScalarExpr,
    pietto_ast::ast_nodes::NodeKind::RelationMembershipExpr,
    pietto_ast::ast_nodes::NodeKind::AnyExpr,
];

/// py: `_project/project_sql_plan.py:999`
///
/// The outer row's scalar occurrences, keeping each local ANY scope atomic; a list operation
/// reads the row only through its collected field, which follows it in place of its body and test.
pub fn outer_scalar_nodes(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    nested: &dyn Fn(pietto_ast::ast_nodes::Expr) -> bool,
) -> Result<Vec<pietto_ast::ast_nodes::Expr>, Raised> {
    use crate::_project::project_sql_plan_expressions as row;
    use pietto_ast::ast_nodes::Expr;
    let values = row::scalar_nodes(ast, expression, &[], nested)?;
    let mut lists = std::collections::HashMap::new();
    for n in &values {
        if let Some(parts) = row::list_parts(ast, *n, nested) {
            lists.insert(n.raw(), parts.1);
        }
    }
    let leaves: Vec<Expr> = values
        .iter()
        .filter(|n| matches!(n, Expr::AnyExpr(_)) || lists.contains_key(&n.raw()))
        .copied()
        .collect();
    let mut result = Vec::new();
    for n in row::scalar_nodes(ast, expression, &leaves, nested)? {
        result.push(n);
        if let Some(read) = lists.get(&n.raw()) {
            result.push(*read);
        }
    }
    Ok(result)
}

/// py: `_project/project_sql_plan.py:1019`
///
/// The node identities of the `references` that read a collected field, which only a list
/// operation reads (S06); Python returns the membership test as a lambda.
pub fn listed_reads(
    references: &[std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>],
) -> std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId> {
    references
        .iter()
        .filter(|r| {
            pietto_project_core::_project::row_expression_type_facts::is_nested_relation_field(
                r.input_field.as_ref(),
            )
        })
        .map(|r| {
            pietto_project_core::_project::project_scalar_references::_name_expr(&r.expression)
                .raw()
        })
        .collect()
}

/// py: `_project/project_sql_plan.py:1030`
pub fn _any_null_predicate(
    ast: &pietto_ast::ast_nodes::Ast,
    node: pietto_ast::ast_nodes::Expr,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> bool {
    matches!(node, pietto_ast::ast_nodes::Expr::LiteralExpr(id)
        if matches!(ast.get(id).value, pietto_ast::ast_nodes::LiteralValue::None))
        && existence_values(evidence)
            .iter()
            .any(|value| value.predicate(ast).raw() == node.raw())
}

/// py: `_project/project_sql_plan.py:1038`
pub fn _carried(
    ast: &pietto_ast::ast_nodes::Ast,
    node: pietto_ast::ast_nodes::Expr,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> bool {
    matches!(evidence,
        crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence::ProjectModuleNestedCarryFact(fact)
            if fact.expression(ast).raw() == node.raw())
}

/// py: `_project/project_sql_plan.py:1045`
pub fn expression_types(
    ast: &pietto_ast::ast_nodes::Ast,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> Result<
    indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    >,
    Raised,
> {
    // shortcut: keyed by node identity; Python's dict keys AST nodes by value (equal spans), never seen to differ.
    let mut values = crate::_project::project_sql_plan_expressions::evidence_types(ast, evidence)?;
    for scope in existence_values(evidence) {
        values.extend(scope.value_types.iter().map(|(k, v)| (*k, v.clone())));
    }
    Ok(values)
}

/// py: `_project/project_sql_plan.py:1052`
///
/// The canonical predicate-use record of one actual SQL expression site.
pub fn predicate_expression(
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> Result<
    Option<std::sync::Arc<pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>>,
    Raised,
>{
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLOrdinaryEvidence as O, ProjectSQLScalarEvidence as E, ProjectSQLSite,
    };
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as Occurrence;
    if let ProjectSQLSite::ProjectSQLMatchSite(site) = site {
        return Ok(site.evidence.environment.predicate_expression.clone());
    }
    Ok(match site.evidence() {
        E::Evidence(A::ProjectAggregateExpressionAnalysis(a)) => a.predicate_expression.clone(),
        E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(_)) => {
            // Only an expression site carries a LET fact, and it names its occurrence.
            let occurrence = match site {
                ProjectSQLSite::ProjectSQLExpressionSite(site) => match site.occurrence {
                    Occurrence::LetBinding(id) => id.raw(),
                    Occurrence::WhereClause(id) => id.raw(),
                    Occurrence::SelectItem(id) => id.raw(),
                    Occurrence::OrderItem(id) => id.raw(),
                },
                _ => return Err(Raised::new("AttributeError", "occurrence")),
            };
            let root = site.r#ref().scope.analysis_bundle.root();
            let matches: Vec<_> =
                pietto_qbir::_project::project_query_block_ir_inspection::_predicate_expressions(
                    &root,
                )?
                .into_iter()
                .filter(|record| {
                    std::sync::Arc::ptr_eq(&record.owner, site.owner())
                        && record.context == occurrence
                })
                .collect();
            if matches.len() > 1 {
                return Err(Raised::value_error(
                    "LET predicate reads require one exact canonical context.",
                ));
            }
            matches.into_iter().next()
        }
        E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(v)) => {
            v.predicate_expression.clone()
        }
        E::ProjectConcreteJoinedNamespaceExpression(v)
        | E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(v)) => {
            v.predicate_expression.clone()
        }
        E::ProjectJoinedLetValue(v) => v.predicate_expression.clone(),
        _ => None,
    })
}

/// `a is b` over two predicate argument bindings.
fn same_binding(
    a: &pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding,
    b: &pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding,
) -> bool {
    use pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding as B;
    use std::sync::Arc;
    match (a, b) {
        (B::ProjectRelationBindingOccurrence(a), B::ProjectRelationBindingOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            B::ProjectResolvedModuleRelationReference(a),
            B::ProjectResolvedModuleRelationReference(b),
        ) => Arc::ptr_eq(a, b),
        (B::ProjectAnyRowBinding(a), B::ProjectAnyRowBinding(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_plan.py:1083`
///
/// Exact visible row bindings in input order, without hidden target compression.
pub fn predicate_bindings(
    ast: &pietto_ast::ast_nodes::Ast,
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> Result<Vec<pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding>, Raised>
{
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLScalarEvidence as E, ProjectSQLSite,
    };
    use pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding as B;
    use pietto_project_core::_project::project_relationship_uses::project_join_binding_visible;
    if let ProjectSQLSite::ProjectSQLMatchSite(site) = site {
        let environment = &site.evidence.environment;
        // `uses[:join_position]` with Python's slice bounds.
        let count = environment.ledger.uses.len() as i64;
        let position = environment.r#use.identity.join_position;
        let end = if position < 0 {
            (count + position).max(0)
        } else {
            position.min(count)
        };
        let prior = &environment.ledger.uses[..end as usize];
        return Ok(environment
            .bindings
            .iter()
            .filter(|binding| project_join_binding_visible(ast, binding, prior))
            .cloned()
            .map(B::ProjectRelationBindingOccurrence)
            .collect());
    }
    let namespace = match site.evidence() {
        E::ProjectConcreteJoinedNamespaceExpression(v)
        | E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(v)) => Some(v.namespace.clone()),
        E::ProjectJoinedLetValue(v) => Some(v.namespace.clone()),
        _ => None,
    };
    if let Some(namespace) = namespace {
        let ledger = &namespace.binding_environment.ledger;
        return Ok(ledger
            .bindings
            .iter()
            .filter(|binding| project_join_binding_visible(ast, binding, &ledger.uses))
            .cloned()
            .map(B::ProjectRelationBindingOccurrence)
            .collect());
    }
    let Some(record) = predicate_expression(site)? else {
        return Ok(Vec::new());
    };
    let bindings: Vec<_> = record
        .argument_bindings
        .iter()
        .flatten()
        .filter(|binding| !matches!(binding, B::ProjectAnyRowBinding(_)))
        .cloned()
        .collect();
    let Some(first) = bindings.first() else {
        return Ok(Vec::new());
    };
    if bindings.iter().any(|binding| !same_binding(binding, first)) {
        return Err(Raised::value_error(
            "Single-input predicate arguments require the same exact FROM occurrence.",
        ));
    }
    Ok(vec![first.clone()])
}

/// py: `_project/project_sql_plan.py:1125`
pub fn _normalized_scalar_expression(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> Result<pietto_ast::ast_nodes::Expr, Raised> {
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::ProjectSQLOrdinaryEvidence as O;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    Ok(match evidence {
        E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(fact)) => {
            let name = &ast.get(fact.binding).name;
            *fact
                .scope_facts
                .binding_expressions
                .get(name)
                .ok_or_else(|| {
                    Raised::new(
                        "KeyError",
                        &pyvalue::repr::repr_str(&pyvalue::PyStr::from(name.as_str())),
                    )
                })?
        }
        E::ProjectJoinedLetValue(value) => value.normalized_expression(),
        E::Evidence(A::ProjectAggregateExpressionAnalysis(analysis))
            if analysis.predicate_expression.is_some() =>
        {
            analysis.effective_argument.ok_or_else(|| {
                Raised::value_error(
                    "Predicate aggregate evidence requires its normalized argument.",
                )
            })?
        }
        E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(value)) => {
            value.normalized_expression(ast)
        }
        E::ProjectConcreteJoinedNamespaceExpression(value)
        | E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(value)) => {
            value.normalized_expression()
        }
        _ => expression,
    })
}

/// py: `_project/project_sql_plan.py:1151`
///
/// Joined argument evidence normalizes the first value. Preserve the authored
/// identities of the delimiter and order keys of `string_agg`, the fraction of
/// `quantile` and the individual fields of a distinct-tuple count.
pub fn _aggregate_child(
    ast: &pietto_ast::ast_nodes::Ast,
    call: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
    child: pietto_ast::ast_nodes::Expr,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> Result<pietto_ast::ast_nodes::Expr, Raised> {
    use crate::_project::project_sql_plan_aggregation::Evidence;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    use pietto_ast::ast_nodes::Expr;
    let name = pietto_semantic::semantic::aggregates::semantic_aggregate_call_name(
        ast,
        Expr::CallExpr(call),
    );
    let arguments = &ast.get(call).arguments;
    let as_written = match (name.as_deref(), arguments.as_slice()) {
        (Some("string_agg"), [first, _]) => {
            child.raw() != first.raw()
                && matches!(
                    evidence,
                    E::ProjectConcreteJoinedNamespaceExpression(_)
                        | E::Evidence(Evidence::ProjectConcreteJoinedNamespaceExpression(_))
                )
        }
        (Some("quantile"), [_, fraction]) => child.raw() == fraction.raw(),
        (Some("count_distinct"), [_, _, ..]) => {
            matches!(child, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
        }
        _ => false,
    };
    if as_written {
        return Ok(child);
    }
    _normalized_scalar_expression(ast, child, evidence)
}

/// py: `_project/project_sql_plan.py:1169`
///
/// Identities of the Collect reads that are whole ungrouped SELECT items: each is the
/// projection of its own export, never a row value site.
pub fn _collect_reads(
    ast: &pietto_ast::ast_nodes::Ast,
    selections: &[std::sync::Arc<
        pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >],
) -> std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId> {
    selections
        .iter()
        .map(|fact| ast.get(fact.item).expression)
        .filter(|expression| {
            matches!(
                expression,
                pietto_ast::ast_nodes::Expr::CollectRelationExpr(_)
            )
        })
        .map(|expression| expression.raw())
        .collect()
}

/// py: `_project/project_sql_plan.py:1179`
///
/// Identities of the block reads written inside the given row value sites (their expressions).
pub fn _site_block_reads(
    ast: &pietto_ast::ast_nodes::Ast,
    sites: &[pietto_ast::ast_nodes::Expr],
) -> Result<std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId>, Raised> {
    let mut result = std::collections::BTreeSet::new();
    for site in sites {
        for node in
            crate::_project::project_sql_plan_expressions::scalar_nodes(ast, *site, &[], &|_| {
                false
            })?
        {
            if _BLOCK_READS.contains(&node.kind()) {
                result.insert(node.raw());
            }
        }
    }
    Ok(result)
}

/// An aggregate's argument evidence as a scalar evidence.
fn argument_scalar_evidence(
    evidence: &crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53,
) -> crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence {
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    use crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53 as V;
    match evidence {
        V::ProjectAggregateExpressionAnalysis(v) => {
            E::Evidence(A::ProjectAggregateExpressionAnalysis(v.clone()))
        }
        V::ProjectConcreteJoinedNamespaceExpression(v) => {
            E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(v.clone()))
        }
    }
}

/// `aggregation.argument_evidence(source) is evidence`.
fn same_argument_evidence(
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> bool {
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    use crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53 as V;
    use std::sync::Arc;
    match (
        crate::_project::project_sql_plan_aggregation::argument_evidence(source),
        evidence,
    ) {
        (
            Some(V::ProjectAggregateExpressionAnalysis(a)),
            E::Evidence(A::ProjectAggregateExpressionAnalysis(b)),
        ) => Arc::ptr_eq(&a, b),
        (
            Some(V::ProjectConcreteJoinedNamespaceExpression(a)),
            E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(b))
            | E::ProjectConcreteJoinedNamespaceExpression(b),
        ) => Arc::ptr_eq(&a, b),
        _ => false,
    }
}

/// The authored arguments and aggregate ORDER BY expressions of one aggregate.
fn authored_children(
    ast: &pietto_ast::ast_nodes::Ast,
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
) -> Result<Vec<pietto_ast::ast_nodes::Expr>, Raised> {
    let call = crate::_project::project_sql_plan_aggregation::aggregate_call(ast, source);
    let mut children = crate::_project::project_sql_plan_aggregation::arguments(ast, source)?;
    children.extend(
        ast.get(call)
            .aggregate_order_by
            .iter()
            .map(|item| ast.get(*item).expression),
    );
    Ok(children)
}

/// py: `_project/project_sql_plan.py:1189`
pub fn _aggregate_blockers(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    rows: &crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority,
    aggregate: Option<
        &std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
        >,
    >,
) -> Result<Vec<(ProjectSQLPlanBlockerKind, Site)>, Raised> {
    use crate::_project::project_sql_plan_aggregation::{self as aggregation, Aggregate, GroupKey};
    use crate::_project::project_sql_plan_expressions as row;
    use crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo as Satisfying;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as A;
    use ProjectSQLBlockedStage as S;
    use ProjectSQLPlanBlockerKind as K;
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    use std::sync::Arc;
    let Some(aggregate) = aggregate else {
        return Ok(Vec::new());
    };
    let owner = entry_owner(entry);
    if !aggregation::retained_members_valid(ast, aggregate, &owner)? {
        return Ok(vec![(K::ExpressionEvidence, None)]);
    }
    let select = select_def(ast, &owner.definition)
        .ok_or_else(|| Raised::new("AttributeError", "group_by_clause"))?;
    let clause = select.group_by_clause;
    let expected_keys = match clause {
        None => Vec::new(),
        Some(clause) => ast.get(clause).items.clone(),
    };
    let key_item = |key: &GroupKey| match key {
        GroupKey::ProjectGroupKeyFact(k) => k.item,
        GroupKey::ProjectComputedGroupKeyFact(k) => k.item,
        GroupKey::ProjectJoinedGroupKeyOccurrence(k) => k.item,
        GroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => k.item,
    };
    let outputs = select
        .select_items
        .iter()
        .filter(|item| !matches!(ast.get(**item).expression, Expr::WindowExpr(_)))
        .count();
    let mut keys_differ = (aggregate.aggregates.is_empty() && aggregate.keys.is_empty())
        || aggregate.keys.len() != expected_keys.len()
        || aggregate.outputs.len() != outputs
        || aggregate.key_references.len() != aggregate.keys.len()
        || aggregate.argument_references.len() != aggregate.aggregates.len()
        || (aggregate.mode == Mode::Grouped) == clause.is_none();
    // Python's `or` chain reads the key references only once every count above holds.
    for ((key, item), refs) in aggregate
        .keys
        .iter()
        .zip(&expected_keys)
        .zip(&aggregate.key_references)
    {
        if keys_differ {
            break;
        }
        keys_differ = key_item(key) != *item
            || match refs.first() {
                None => true,
                Some(first) => {
                    row::reference_expression(ast, first)?.raw() != ast.get(*item).key.raw()
                }
            };
    }
    if keys_differ {
        return Ok(vec![(K::ExpressionEvidence, clause.map(S::GroupByClause))]);
    }
    // A None inside an output that nothing around it types (PIE-S2385).
    let untyped: Vec<_> = (aggregate.outputs.iter())
        .filter_map(aggregation::composition_fact)
        .filter(|fact| {
            !fact
                .expression_value_types
                .values()
                .all(|value| known(value))
        })
        .map(|fact| fact.expression.raw())
        .collect();
    let untyped = (select.select_items.iter())
        .find(|item| untyped.contains(&ast.get(**item).expression.raw()));
    if let Some(item) = untyped {
        return Ok(vec![(K::ExpressionEvidence, Some(S::SelectItem(*item)))]);
    }
    for (source, references) in aggregate
        .aggregates
        .iter()
        .zip(&aggregate.argument_references)
    {
        let item = match source {
            Aggregate::ProjectAggregateExpressionAnalysis(s) => s.item,
            Aggregate::ProjectJoinedAggregateOccurrence(s) => s.item,
        };
        let blocked = Ok(vec![(K::ExpressionEvidence, Some(S::SelectItem(item)))]);
        let call = aggregation::aggregate_call(ast, source);
        let node = ast.get(call);
        let name = pietto_semantic::semantic::aggregates::semantic_aggregate_call_name(
            ast,
            Expr::CallExpr(call),
        );
        let name = name.as_deref();
        let ordered = !node.aggregate_order_by.is_empty();
        if node.arguments.len() > 1
            // The distinct tuples of several fields (`count_distinct_tuple`).
            && !(matches!(name, Some("count_distinct" | "grouping_id")) && !ordered)
            && (!matches!(name, Some("string_agg" | "quantile"))
                || node.arguments.len() != 2
                || ordered != (name == Some("string_agg")))
        {
            return blocked;
        }
        if aggregation::generator_of(ast, Expr::CallExpr(call)).is_some()
            && (aggregation::filtered_function(ast, Expr::CallExpr(call)).is_none()
                || !matches!(name, Some("sum" | "any" | "all"))
                || ordered)
        {
            return blocked;
        }
        match source {
            Aggregate::ProjectAggregateExpressionAnalysis(s) => {
                let A::ProjectSQLRowAuthority(rows) = rows else {
                    return blocked;
                };
                let definition = match &s.definition {
                    pietto_project_core::py::TableDefOrQueryDef::TableDef(id) => id.raw(),
                    pietto_project_core::py::TableDefOrQueryDef::QueryDef(id) => id.raw(),
                };
                if definition != select.raw
                    || !Arc::ptr_eq(&s.input_schema, &rows.input_schema)
                    || !Arc::ptr_eq(&s.let_scope, &rows.let_scope)
                {
                    return blocked;
                }
            }
            Aggregate::ProjectJoinedAggregateOccurrence(s) => {
                if s.selected_output_ordinal < 0 {
                    return blocked;
                }
                let selected = select
                    .select_items
                    .get(s.selected_output_ordinal as usize)
                    .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
                if *selected != s.item {
                    return blocked;
                }
            }
        }
        if !node.arguments.is_empty() {
            let Some(evidence) = aggregation::argument_evidence(source) else {
                return blocked;
            };
            let evidence = argument_scalar_evidence(&evidence);
            let authored = authored_children(ast, source)?;
            for argument in &authored {
                let child = _aggregate_child(ast, call, *argument, &evidence)?;
                if _scalar_blocker(ast, child, &evidence, Some(source), &Default::default())?
                    .is_some()
                {
                    return blocked;
                }
            }
            let mut leaves = Vec::new();
            for argument in &authored {
                let child = _aggregate_child(ast, call, *argument, &evidence)?;
                leaves.extend(
                    row::scalar_nodes(ast, child, &[], &|_| false)?
                        .into_iter()
                        .filter(is_leaf),
                );
            }
            if leaves.len() != references.len() {
                return blocked;
            }
            for (r, n) in references.iter().zip(&leaves) {
                if row::reference_expression(ast, r)?.raw() != n.raw() {
                    return blocked;
                }
            }
        }
    }
    if let Some(clause) = select.satisfying_clause {
        let blocked = Ok(vec![(K::Satisfying, Some(S::SatisfyingClause(clause)))]);
        let Some(satisfying) = &aggregate.satisfying else {
            return blocked;
        };
        if aggregate.mode != Mode::Grouped {
            return blocked;
        }
        let values = match satisfying {
            Satisfying::ProjectJoinedSatisfyingAnalysis(s) => s.value_types.clone(),
            Satisfying::SatisfyingResultPredicateInfo(s) => s.expression_value_types.clone(),
        };
        let mut leaves = Vec::new();
        for r in &aggregate.satisfying_references {
            leaves.push(row::reference_expression(ast, r)?);
        }
        let nodes = row::scalar_nodes(ast, ast.get(clause).expression, &leaves, &|_| false)?;
        let expected: Vec<_> = nodes
            .iter()
            .filter(|n| {
                matches!(
                    n,
                    Expr::NameExpr(_) | Expr::DottedNameExpr(_) | Expr::CallExpr(_)
                )
            })
            .collect();
        // shortcut: `n not in values` keys AST nodes by identity; Python's dict compares them by value.
        if expected.len() != leaves.len()
            || expected
                .iter()
                .zip(&leaves)
                .any(|(a, b)| a.raw() != b.raw())
            || nodes
                .iter()
                .any(|n| values.get(n).is_none_or(|v| !known(v)))
        {
            return Ok(vec![(
                K::ExpressionEvidence,
                Some(S::SatisfyingClause(clause)),
            )]);
        }
    }
    Ok(Vec::new())
}

/// py: `_project/project_sql_plan.py:1312`
pub fn _match_blocker(
    ast: &pietto_ast::ast_nodes::Ast,
    condition: &std::sync::Arc<
        pietto_project_core::_project::project_join_conditions::ProjectJoinCondition,
    >,
) -> Result<Option<ProjectSQLPlanBlockerKind>, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as E;
    use pietto_project_core::_project::project_join_conditions::{
        ProjectJoinConditionState, ProjectJoinReferenceState,
    };
    use pietto_project_core::_project::project_scalar_references::_name_expr;
    use std::sync::Arc;
    let Some(expression) = condition.expression else {
        return Err(Raised::value_error(
            "Unsupported scalar expression: NoneType",
        ));
    };
    let leaves: Vec<_> = outer_scalar_nodes(ast, expression, &|_| false)?
        .into_iter()
        .filter(is_leaf)
        .collect();
    let environment = &condition.environment;
    if !condition.ready
        || condition.state != ProjectJoinConditionState::Ready
        || condition.references.len() != leaves.len()
        || environment
            .fields
            .iter()
            .enumerate()
            .any(|(i, field)| field.position != i as i64)
        || condition
            .references
            .iter()
            .zip(&leaves)
            .enumerate()
            .any(|(i, (reference, leaf))| {
                let Some(target) = &reference.target else {
                    return true;
                };
                reference.position != i as i64
                    || reference.state != ProjectJoinReferenceState::Resolved
                    || _name_expr(&reference.expression).raw() != leaf.raw()
                    || !Arc::ptr_eq(&reference.environment, environment)
                    || !matches!(reference.candidates.as_slice(), [c] if Arc::ptr_eq(c, target))
                    || !condition
                        .value_types
                        .get(leaf)
                        .is_some_and(|t| Arc::ptr_eq(t, &target.value_type))
                    || !environment
                        .fields
                        .iter()
                        .any(|field| Arc::ptr_eq(field, target))
            })
    {
        return Ok(Some(ProjectSQLPlanBlockerKind::ExpressionEvidence));
    }
    let evidence = E::ProjectJoinCondition(condition.clone());
    let reads = existence_values(&evidence)
        .iter()
        .map(|value| value.input.binding.expression(ast).raw())
        .collect();
    _scalar_blocker(ast, expression, &evidence, None, &reads)
}

/// py: `_project/project_sql_plan.py:1354`
pub fn _scalar_blocker(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_ast::ast_nodes::Expr,
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
    aggregate: Option<&crate::_project::project_sql_plan_aggregation::Aggregate>,
    block_reads: &std::collections::BTreeSet<pietto_ast::ast_nodes::NodeId>,
) -> Result<Option<ProjectSQLPlanBlockerKind>, Raised> {
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use ProjectSQLPlanBlockerKind as K;
    use pietto_ast::ast_nodes::Expr;
    let mut reads = block_reads.clone();
    for value in existence_values(evidence) {
        if block_reads.contains(&value.input.binding.expression(ast).raw()) {
            reads.insert(value.expression.raw());
        }
    }
    let nodes =
        crate::_project::project_sql_plan_expressions::scalar_nodes(ast, expression, &[], &|_| {
            false
        })?;
    if aggregate.is_none()
        && nodes.iter().any(
            |node| matches!(node, Expr::CallExpr(call) if _callable_symbol(ast, *call).is_none()),
        )
    {
        return Ok(Some(K::CallAuthority));
    }
    if let Some(aggregate) = aggregate {
        if !same_argument_evidence(aggregate, evidence)
            || aggregation::arguments(ast, aggregate)?.is_empty()
        {
            return Ok(Some(K::ExpressionEvidence));
        }
        let call = aggregation::aggregate_call(ast, aggregate);
        let mut found = false;
        for argument in authored_children(ast, aggregate)? {
            if _aggregate_child(ast, call, argument, evidence)?.raw() == expression.raw() {
                found = true;
                break;
            }
        }
        if !found {
            return Ok(Some(K::ExpressionEvidence));
        }
    }
    let values = expression_types(ast, evidence)?;
    if nodes.iter().any(|node| {
        (!ROW_SUPPORTED.contains(&node.kind())
            && !(_BLOCK_READS.contains(&node.kind()) && reads.contains(&node.raw())))
            || values
                .get(node)
                .is_none_or(|value| !known(value) && !_any_null_predicate(ast, *node, evidence))
    }) {
        return Ok(Some(K::ExpressionEvidence));
    }
    Ok(None)
}

/// py: `_project/project_sql_plan.py:1416`
///
/// The canonical builtin callable identity, never a callee spelling.
pub fn _callable_symbol(
    ast: &pietto_ast::ast_nodes::Ast,
    call: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
) -> Option<std::sync::Arc<pietto_ir::ir::model::SymbolId>> {
    let pietto_ast::ast_nodes::NameOrDotted::NameExpr(name) = ast.get(call).callee else {
        return None;
    };
    let name = &ast.get(name).name;
    pietto_semantic::semantic::catalog::is_builtin_function_name(name).then(|| {
        std::sync::Arc::new(pietto_ir::ir::model::SymbolId {
            namespace: pietto_ir::ir::model::SymbolNamespace::Callable,
            name: name.clone(),
        })
    })
}

/// py: `_project/project_sql_plan.py:1426`
pub struct ProjectSQLPlanUnavailable {
    pub completed: std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub blockers: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanBlocker>>,
    pub plan: (),
}
impl PartialEq for ProjectSQLPlanUnavailable {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanUnavailable {}
impl std::hash::Hash for ProjectSQLPlanUnavailable {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLPlanUnavailable {
    /// py: line 1433 (dataclass init + `__post_init__`)
    pub fn new(
        ast: &pietto_ast::ast_nodes::Ast,
        completed: std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
        analysis_bundle: std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
        selected_owner: std::sync::Arc<
            pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
        >,
    ) -> Result<Self, Raised> {
        _require_roots(&completed, &analysis_bundle, &selected_owner)?;
        let blockers = _blockers(ast, &completed, &analysis_bundle, &selected_owner)?;
        if blockers.is_empty() {
            return Err(Raised::value_error(
                "Unavailable planning requires actual blockers.",
            ));
        }
        Ok(Self {
            completed,
            analysis_bundle,
            selected_owner,
            blockers,
            plan: (),
        })
    }
    /// py: line 1441
    pub fn diagnostics(&self) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
        self.completed.diagnostics.clone()
    }
}

/// py: `_project/project_sql_plan.py:1445`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLPlanRefKind {
    /// `LITERAL_SITE`
    LiteralSite,
    /// `LITERAL_SLOT`
    LiteralSlot,
    /// `FIXED_LITERAL_VALUE`
    FixedLiteralValue,
    /// `BIND_USE`
    BindUse,
    /// `SET_BODY`
    SetBody,
    /// `SET_OPERAND`
    SetOperand,
    /// `SET_INPUT`
    SetInput,
    /// `SET_COLUMN`
    SetColumn,
    /// `VALUES_BODY`
    ValuesBody,
    /// `VALUES_COLUMN`
    ValuesColumn,
    /// `RESULT_BOUNDARY`
    ResultBoundary,
    /// `RESULT_PORT`
    ResultPort,
    /// `DISTINCT`
    Distinct,
    /// `QUOTIENT_FIELD`
    QuotientField,
    /// `ORDER`
    Order,
    /// `ORDER_ITEM`
    OrderItem,
    /// `ORDER_EXPRESSION`
    OrderExpression,
    /// `ORDER_USE`
    OrderUse,
    /// `HIDDEN_ORDER_REQUIREMENT`
    HiddenOrderRequirement,
    /// `RESULT_LIMIT`
    ResultLimit,
    /// `RESULT_EXPORT`
    ResultExport,
    /// `WINDOW`
    Window,
    /// `WINDOW_USE`
    WindowUse,
    /// `WINDOW_ARGUMENT`
    WindowArgument,
    /// `WINDOW_POLICY`
    WindowPolicy,
    /// `WINDOW_PROJECTION`
    WindowProjection,
    /// `AGGREGATION`
    Aggregation,
    /// `GROUP_KEY`
    GroupKey,
    /// `AGGREGATE`
    Aggregate,
    /// `AGGREGATE_PROJECTION`
    AggregateProjection,
    /// `AGGREGATE_RISK`
    AggregateRisk,
    /// `JOIN`
    Join,
    /// `JOIN_INPUT`
    JoinInput,
    /// `JOIN_PORT`
    JoinPort,
    /// `RELATIONSHIP_MATCH`
    RelationshipMatch,
    /// `JOIN_TAIL`
    JoinTail,
    /// `SINGLE_MATCH`
    SingleMatch,
    /// `SINGLE_MATCH_PROOF`
    SingleMatchProof,
    /// `SELECT_BLOCK`
    SelectBlock,
    /// `EXPRESSION_SITE`
    ExpressionSite,
    /// `EXPRESSION`
    Expression,
    /// `OPERAND`
    Operand,
    /// `STAGE_PORT`
    StagePort,
    /// `LET_VALUE`
    LetValue,
    /// `FILTER`
    Filter,
    /// `DEFINITION`
    Definition,
    /// `INPUT_USE`
    InputUse,
    /// `SOURCE_PORT`
    SourcePort,
    /// `INPUT_PORT`
    InputPort,
    /// `EXPORT`
    Export,
    /// `PROJECTION`
    Projection,
    /// `BOUNDARY`
    Boundary,
    /// `EXPRESSION_BLOCK_USE`
    ExpressionBlockUse,
    /// `CAPTURE`
    Capture,
    /// `SYMBOL`
    Symbol,
    /// `ORIGIN`
    Origin,
    /// `DEMAND`
    Demand,
    /// `COLLECT`
    Collect,
    /// `UNNEST`
    Unnest,
}
impl ProjectSQLPlanRefKind {
    pub const ALL: &'static [Self] = &[
        Self::LiteralSite,
        Self::LiteralSlot,
        Self::FixedLiteralValue,
        Self::BindUse,
        Self::SetBody,
        Self::SetOperand,
        Self::SetInput,
        Self::SetColumn,
        Self::ValuesBody,
        Self::ValuesColumn,
        Self::ResultBoundary,
        Self::ResultPort,
        Self::Distinct,
        Self::QuotientField,
        Self::Order,
        Self::OrderItem,
        Self::OrderExpression,
        Self::OrderUse,
        Self::HiddenOrderRequirement,
        Self::ResultLimit,
        Self::ResultExport,
        Self::Window,
        Self::WindowUse,
        Self::WindowArgument,
        Self::WindowPolicy,
        Self::WindowProjection,
        Self::Aggregation,
        Self::GroupKey,
        Self::Aggregate,
        Self::AggregateProjection,
        Self::AggregateRisk,
        Self::Join,
        Self::JoinInput,
        Self::JoinPort,
        Self::RelationshipMatch,
        Self::JoinTail,
        Self::SingleMatch,
        Self::SingleMatchProof,
        Self::SelectBlock,
        Self::ExpressionSite,
        Self::Expression,
        Self::Operand,
        Self::StagePort,
        Self::LetValue,
        Self::Filter,
        Self::Definition,
        Self::InputUse,
        Self::SourcePort,
        Self::InputPort,
        Self::Export,
        Self::Projection,
        Self::Boundary,
        Self::ExpressionBlockUse,
        Self::Capture,
        Self::Symbol,
        Self::Origin,
        Self::Demand,
        Self::Collect,
        Self::Unnest,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LiteralSite => "literal_site",
            Self::LiteralSlot => "literal_slot",
            Self::FixedLiteralValue => "fixed_literal_value",
            Self::BindUse => "bind_use",
            Self::SetBody => "set_body",
            Self::SetOperand => "set_operand",
            Self::SetInput => "set_input",
            Self::SetColumn => "set_column",
            Self::ValuesBody => "values_body",
            Self::ValuesColumn => "values_column",
            Self::ResultBoundary => "result_boundary",
            Self::ResultPort => "result_port",
            Self::Distinct => "distinct",
            Self::QuotientField => "quotient_field",
            Self::Order => "relation_order",
            Self::OrderItem => "order_item",
            Self::OrderExpression => "order_expression",
            Self::OrderUse => "order_use",
            Self::HiddenOrderRequirement => "hidden_order_requirement",
            Self::ResultLimit => "result_limit",
            Self::ResultExport => "result_export",
            Self::Window => "window",
            Self::WindowUse => "window_use",
            Self::WindowArgument => "window_argument",
            Self::WindowPolicy => "window_policy",
            Self::WindowProjection => "window_projection",
            Self::Aggregation => "aggregation",
            Self::GroupKey => "group_key",
            Self::Aggregate => "aggregate",
            Self::AggregateProjection => "aggregate_projection",
            Self::AggregateRisk => "aggregate_risk",
            Self::Join => "join",
            Self::JoinInput => "join_input",
            Self::JoinPort => "join_port",
            Self::RelationshipMatch => "relationship_match",
            Self::JoinTail => "join_tail",
            Self::SingleMatch => "single_match",
            Self::SingleMatchProof => "single_match_proof",
            Self::SelectBlock => "select_block",
            Self::ExpressionSite => "expression_site",
            Self::Expression => "expression",
            Self::Operand => "operand",
            Self::StagePort => "stage_port",
            Self::LetValue => "let_value",
            Self::Filter => "filter",
            Self::Definition => "definition",
            Self::InputUse => "input_use",
            Self::SourcePort => "source_port",
            Self::InputPort => "input_port",
            Self::Export => "export",
            Self::Projection => "projection",
            Self::Boundary => "boundary",
            Self::ExpressionBlockUse => "expression_block_use",
            Self::Capture => "capture",
            Self::Symbol => "symbol",
            Self::Origin => "origin",
            Self::Demand => "demand",
            Self::Collect => "collect",
            Self::Unnest => "unnest",
        }
    }
}
impl PartialOrd for ProjectSQLPlanRefKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLPlanRefKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan.py:1508`
pub struct ProjectSQLPlanScope {
    pub completed: std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
}
impl PartialEq for ProjectSQLPlanScope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanScope {}
impl std::hash::Hash for ProjectSQLPlanScope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1515`
pub struct ProjectSQLPlanRef {
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
    pub kind: crate::_project::project_sql_plan::ProjectSQLPlanRefKind,
    pub position: i64,
}
impl PartialEq for ProjectSQLPlanRef {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanRef {}
impl std::hash::Hash for ProjectSQLPlanRef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1522`
pub struct ProjectSQLPort {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub owner: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub field: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>,
    pub identity: std::sync::Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    pub producer_port: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLPort {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPort {}
impl std::hash::Hash for ProjectSQLPort {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1531`
pub struct ProjectSQLDefinition {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub entry: pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    pub exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
}
impl PartialEq for ProjectSQLDefinition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLDefinition {}
impl std::hash::Hash for ProjectSQLDefinition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1540`
pub struct ProjectSQLSourceBinding {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput,
    >,
    pub module: std::sync::Arc<pietto_project_core::_project::module_carrier::ProjectLogicalModule>,
    pub declaration: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
    pub connector: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
}
impl PartialEq for ProjectSQLSourceBinding {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSourceBinding {}
impl std::hash::Hash for ProjectSQLSourceBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1548`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectSQLInputEdge {
    ProjectIRCrossRelationEdge(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge,
        >,
    ),
    ProjectIRQueryBlockRelationInputEdge(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge,
        >,
    ),
    ProjectIRSetOperandInput(
        std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput>,
    ),
    ProjectIRJoinInputCorrespondence(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
        >,
    ),
}
impl ProjectSQLInputEdge {
    /// `edge.use.output` of any input edge.
    pub fn use_output(
        &self,
    ) -> &std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>
    {
        match self {
            Self::ProjectIRCrossRelationEdge(e) => &e.r#use.output,
            Self::ProjectIRQueryBlockRelationInputEdge(e) => &e.r#use.output,
            Self::ProjectIRSetOperandInput(e) => &e.r#use.output,
            Self::ProjectIRJoinInputCorrespondence(e) => &e.r#use.output,
        }
    }
}

/// py: `_project/project_sql_plan.py:1557`
pub struct ProjectSQLInputUse {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub producer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub consumer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub edge: crate::_project::project_sql_plan::ProjectSQLInputEdge,
    pub dependency: std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>,
    pub binding: std::sync::Arc<pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol>,
    pub origin_path: std::sync::Arc<pietto_project_core::_project::module_attribution::ProjectModuleOriginPath>,
    pub ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
}
impl PartialEq for ProjectSQLInputUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLInputUse {}
impl std::hash::Hash for ProjectSQLInputUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1568`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLBoundaryReason {
    /// `SOURCE_INPUT`
    SourceInput,
    /// `NAMED_INPUT`
    NamedInput,
}
impl ProjectSQLBoundaryReason {
    pub const ALL: &'static [Self] = &[Self::SourceInput, Self::NamedInput];
    pub fn value(self) -> &'static str {
        match self {
            Self::SourceInput => "source_input",
            Self::NamedInput => "named_input",
        }
    }
}
impl PartialOrd for ProjectSQLBoundaryReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLBoundaryReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan.py:1574`
pub struct ProjectSQLBoundary {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLInputUse>,
    pub reason: crate::_project::project_sql_plan::ProjectSQLBoundaryReason,
}
impl PartialEq for ProjectSQLBoundary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBoundary {}
impl std::hash::Hash for ProjectSQLBoundary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1581`
pub struct ProjectSQLExpressionBlockUse {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub producer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub consumer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub edge:
        std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse>,
}
impl PartialEq for ProjectSQLExpressionBlockUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLExpressionBlockUse {}
impl std::hash::Hash for ProjectSQLExpressionBlockUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLExpressionBlockUse {
    /// py: line 1591
    pub fn r#use(
        &self,
    ) -> std::sync::Arc<pietto_project_core::_project::project_completion::ProjectExpressionBlockUse>
    {
        self.edge.r#use.clone()
    }
    /// py: line 1595
    pub fn expression(&self, ast: &pietto_ast::ast_nodes::Ast) -> pietto_ast::ast_nodes::Expr {
        let _ = ast;
        read_expression(self.edge.r#use.evidence.read.expression)
    }
}

/// py: `_project/project_sql_plan.py:1600`
pub struct ProjectSQLCapture {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub inner: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub outer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub read: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub edge: std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse>,
}
impl PartialEq for ProjectSQLCapture {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLCapture {}
impl std::hash::Hash for ProjectSQLCapture {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLCapture {
    /// py: line 1619
    pub fn r#use(
        &self,
    ) -> std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse> {
        self.edge.capture.clone()
    }
}

/// A block read's expression node (`ProjectExpressionBlockUse.expression`).
pub fn read_expression(
    read: pietto_project_core::_project::module_catalog::RelationReadExpression,
) -> pietto_ast::ast_nodes::Expr {
    use pietto_ast::ast_nodes::Expr;
    use pietto_project_core::_project::module_catalog::RelationReadExpression as R;
    match read {
        R::AnyExpr(id) => Expr::AnyExpr(id),
        R::CollectRelationExpr(id) => Expr::CollectRelationExpr(id),
        R::RelationExistsExpr(id) => Expr::RelationExistsExpr(id),
        R::RelationMembershipExpr(id) => Expr::RelationMembershipExpr(id),
        R::RelationScalarExpr(id) => Expr::RelationScalarExpr(id),
    }
}

/// py: `_project/project_sql_plan.py:1623`
pub fn capture_stage_ports(
    edge: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse>,
    ports: &[std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>],
) -> Option<Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>>>
{
    // An unjoined outer body carries its input row first, in input order; a joined body carries
    // each visible field keyed by its joined position.
    use crate::_project::project_sql_plan_expressions::ProjectSQLStagePortKind;
    use crate::_project::project_sql_plan_windows::StageKey as K;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureStage;
    let fields = edge.checkpoint.output.field_evidence();
    let mut found = Vec::new();
    for &position in &edge.fields {
        let index = usize::try_from(position).ok();
        let port = if edge.checkpoint.stage == ProjectIRCaptureStage::Input {
            let port = index.and_then(|i| ports.get(i))?;
            match &port.key {
                K::ProjectRowField(key) if key.name == fields.get(index?)?.name => port,
                _ => return None,
            }
        } else {
            let matches: Vec<_> = ports
                .iter()
                .filter(|item| matches!(&item.key, K::ProjectScalarEnvironmentField(key) if key.position == position))
                .collect();
            let [port] = matches.as_slice() else {
                return None;
            };
            match &port.key {
                K::ProjectScalarEnvironmentField(key)
                    if std::sync::Arc::ptr_eq(&key.evidence, fields.get(index?)?) =>
                {
                    *port
                }
                _ => return None,
            }
        };
        if port.kind != ProjectSQLStagePortKind::Input {
            return None;
        }
        found.push(port.clone());
    }
    Some(found)
}

/// py: `_project/project_sql_plan.py:1664`
pub fn lateral_capture_ports(
    edge: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse>,
    left: &[std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>],
) -> Option<Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>> {
    // The checkpoint row is the JOIN's own output, whose left fields keep the left input's positions.
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinPortKind;
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureStage;
    let fields = edge.checkpoint.output.field_evidence();
    if edge.checkpoint.stage != ProjectIRCaptureStage::Lateral {
        return None;
    }
    let mut found = Vec::new();
    for &position in &edge.fields {
        let index = usize::try_from(position).ok()?;
        let port = left.get(index)?;
        let evidence = match &port.field {
            F::ProjectIROutputFieldOccurrence(field) => &field.evidence,
            F::ProjectIRJoinedRowField(field) => &field.evidence,
        };
        // Python indexes `fields[position]` only after the kind and position checks pass.
        if port.kind != ProjectSQLJoinPortKind::Match
            || port.position != position
            || !std::sync::Arc::ptr_eq(evidence, fields.get(index)?)
        {
            return None;
        }
        found.push(port.r#ref.clone());
    }
    Some(found)
}

/// py: `_project/project_sql_plan.py:1690`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLSymbolNamespace {
    /// `RELATION_USE`
    RelationUse,
    /// `FIELD_PORT`
    FieldPort,
}
impl ProjectSQLSymbolNamespace {
    pub const ALL: &'static [Self] = &[Self::RelationUse, Self::FieldPort];
    pub fn value(self) -> &'static str {
        match self {
            Self::RelationUse => "relation_use",
            Self::FieldPort => "field_port",
        }
    }
}
impl PartialOrd for ProjectSQLSymbolNamespace {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLSymbolNamespace {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan.py:1696`
pub struct ProjectSQLSymbol {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub namespace: crate::_project::project_sql_plan::ProjectSQLSymbolNamespace,
    pub position: i64,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub label: String,
}
impl PartialEq for ProjectSQLSymbol {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSymbol {}
impl std::hash::Hash for ProjectSQLSymbol {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1706`
pub struct ProjectSQLSelectBlock {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub kind: crate::_project::project_sql_plan_expressions::ProjectSQLStageKind,
    pub predecessor: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub selected: pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    pub operators: Vec<crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c>,
    pub boundary: crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail,
}
impl PartialEq for ProjectSQLSelectBlock {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSelectBlock {}
impl std::hash::Hash for ProjectSQLSelectBlock {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1722`
pub struct ProjectSQLProjection {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub input_use: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub source_port: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub input_port: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub export: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub semantic: std::sync::Arc<
        pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
    >,
    pub symbol: Option<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    pub expression: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub site: crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421,
}
impl PartialEq for ProjectSQLProjection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLProjection {}
impl std::hash::Hash for ProjectSQLProjection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1739`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLOriginRole {
    /// `LITERAL_SITE`
    LiteralSite,
    /// `LITERAL_SLOT`
    LiteralSlot,
    /// `FIXED_LITERAL_VALUE`
    FixedLiteralValue,
    /// `BIND_USE`
    BindUse,
    /// `SET_BODY`
    SetBody,
    /// `SET_OPERAND`
    SetOperand,
    /// `SET_INPUT`
    SetInput,
    /// `SET_COLUMN`
    SetColumn,
    /// `VALUES_BODY`
    ValuesBody,
    /// `VALUES_COLUMN`
    ValuesColumn,
    /// `RESULT_BOUNDARY`
    ResultBoundary,
    /// `RESULT_PORT`
    ResultPort,
    /// `DISTINCT`
    Distinct,
    /// `QUOTIENT_FIELD`
    QuotientField,
    /// `ORDER`
    Order,
    /// `ORDER_ITEM`
    OrderItem,
    /// `ORDER_EXPRESSION`
    OrderExpression,
    /// `ORDER_USE`
    OrderUse,
    /// `HIDDEN_ORDER_REQUIREMENT`
    HiddenOrderRequirement,
    /// `RESULT_LIMIT`
    ResultLimit,
    /// `RESULT_EXPORT`
    ResultExport,
    /// `WINDOW`
    Window,
    /// `WINDOW_USE`
    WindowUse,
    /// `WINDOW_ARGUMENT`
    WindowArgument,
    /// `WINDOW_POLICY`
    WindowPolicy,
    /// `WINDOW_PROJECTION`
    WindowProjection,
    /// `AGGREGATION`
    Aggregation,
    /// `GROUP_KEY`
    GroupKey,
    /// `AGGREGATE`
    Aggregate,
    /// `AGGREGATE_PROJECTION`
    AggregateProjection,
    /// `AGGREGATE_RISK`
    AggregateRisk,
    /// `JOIN`
    Join,
    /// `JOIN_INPUT`
    JoinInput,
    /// `JOIN_PORT`
    JoinPort,
    /// `RELATIONSHIP_MATCH`
    RelationshipMatch,
    /// `JOIN_TAIL`
    JoinTail,
    /// `SINGLE_MATCH`
    SingleMatch,
    /// `SINGLE_MATCH_PROOF`
    SingleMatchProof,
    /// `EXPRESSION_SITE`
    ExpressionSite,
    /// `EXPRESSION`
    Expression,
    /// `OPERAND`
    Operand,
    /// `STAGE_PORT`
    StagePort,
    /// `LET_VALUE`
    LetValue,
    /// `FILTER`
    Filter,
    /// `SELECTED_OWNER`
    SelectedOwner,
    /// `DEFINITION`
    Definition,
    /// `SOURCE_DESCRIPTOR`
    SourceDescriptor,
    /// `INPUT_USE`
    InputUse,
    /// `SELECT_BLOCK`
    SelectBlock,
    /// `SOURCE_PORT`
    SourcePort,
    /// `INPUT_PORT`
    InputPort,
    /// `STAGE_EXPORT`
    StageExport,
    /// `PROJECTION`
    Projection,
    /// `EXPORT`
    Export,
    /// `BOUNDARY`
    Boundary,
    /// `EXPRESSION_BLOCK_USE`
    ExpressionBlockUse,
    /// `CAPTURE`
    Capture,
    /// `SYMBOL`
    Symbol,
    /// `DEMAND`
    Demand,
    /// `COLLECT`
    Collect,
    /// `UNNEST`
    Unnest,
}
impl ProjectSQLOriginRole {
    pub const ALL: &'static [Self] = &[
        Self::LiteralSite,
        Self::LiteralSlot,
        Self::FixedLiteralValue,
        Self::BindUse,
        Self::SetBody,
        Self::SetOperand,
        Self::SetInput,
        Self::SetColumn,
        Self::ValuesBody,
        Self::ValuesColumn,
        Self::ResultBoundary,
        Self::ResultPort,
        Self::Distinct,
        Self::QuotientField,
        Self::Order,
        Self::OrderItem,
        Self::OrderExpression,
        Self::OrderUse,
        Self::HiddenOrderRequirement,
        Self::ResultLimit,
        Self::ResultExport,
        Self::Window,
        Self::WindowUse,
        Self::WindowArgument,
        Self::WindowPolicy,
        Self::WindowProjection,
        Self::Aggregation,
        Self::GroupKey,
        Self::Aggregate,
        Self::AggregateProjection,
        Self::AggregateRisk,
        Self::Join,
        Self::JoinInput,
        Self::JoinPort,
        Self::RelationshipMatch,
        Self::JoinTail,
        Self::SingleMatch,
        Self::SingleMatchProof,
        Self::ExpressionSite,
        Self::Expression,
        Self::Operand,
        Self::StagePort,
        Self::LetValue,
        Self::Filter,
        Self::SelectedOwner,
        Self::Definition,
        Self::SourceDescriptor,
        Self::InputUse,
        Self::SelectBlock,
        Self::SourcePort,
        Self::InputPort,
        Self::StageExport,
        Self::Projection,
        Self::Export,
        Self::Boundary,
        Self::ExpressionBlockUse,
        Self::Capture,
        Self::Symbol,
        Self::Demand,
        Self::Collect,
        Self::Unnest,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LiteralSite => "literal_site",
            Self::LiteralSlot => "literal_slot",
            Self::FixedLiteralValue => "fixed_literal_value",
            Self::BindUse => "bind_use",
            Self::SetBody => "set_body",
            Self::SetOperand => "set_operand",
            Self::SetInput => "set_input",
            Self::SetColumn => "set_column",
            Self::ValuesBody => "values_body",
            Self::ValuesColumn => "values_column",
            Self::ResultBoundary => "result_boundary",
            Self::ResultPort => "result_port",
            Self::Distinct => "distinct",
            Self::QuotientField => "quotient_field",
            Self::Order => "relation_order",
            Self::OrderItem => "order_item",
            Self::OrderExpression => "order_expression",
            Self::OrderUse => "order_use",
            Self::HiddenOrderRequirement => "hidden_order_requirement",
            Self::ResultLimit => "result_limit",
            Self::ResultExport => "result_export",
            Self::Window => "window",
            Self::WindowUse => "window_use",
            Self::WindowArgument => "window_argument",
            Self::WindowPolicy => "window_policy",
            Self::WindowProjection => "window_projection",
            Self::Aggregation => "aggregation",
            Self::GroupKey => "group_key",
            Self::Aggregate => "aggregate",
            Self::AggregateProjection => "aggregate_projection",
            Self::AggregateRisk => "aggregate_risk",
            Self::Join => "join",
            Self::JoinInput => "join_input",
            Self::JoinPort => "join_port",
            Self::RelationshipMatch => "relationship_match",
            Self::JoinTail => "join_tail",
            Self::SingleMatch => "single_match",
            Self::SingleMatchProof => "single_match_proof",
            Self::ExpressionSite => "expression_site",
            Self::Expression => "expression",
            Self::Operand => "operand",
            Self::StagePort => "stage_port",
            Self::LetValue => "let_value",
            Self::Filter => "filter",
            Self::SelectedOwner => "selected_owner",
            Self::Definition => "definition",
            Self::SourceDescriptor => "source_descriptor",
            Self::InputUse => "input_use",
            Self::SelectBlock => "select_block",
            Self::SourcePort => "source_port",
            Self::InputPort => "input_port",
            Self::StageExport => "stage_export",
            Self::Projection => "projection",
            Self::Export => "export",
            Self::Boundary => "boundary",
            Self::ExpressionBlockUse => "expression_block_use",
            Self::Capture => "capture",
            Self::Symbol => "symbol",
            Self::Demand => "demand",
            Self::Collect => "collect",
            Self::Unnest => "unnest",
        }
    }
}
impl PartialOrd for ProjectSQLOriginRole {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLOriginRole {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan.py:1803`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLOriginProvenance {
    /// `VALUE`
    Value,
    /// `MEMBERSHIP`
    Membership,
    /// `TYPE_PROOF`
    TypeProof,
    /// `GENERATED_STRUCTURE`
    GeneratedStructure,
}
impl ProjectSQLOriginProvenance {
    pub const ALL: &'static [Self] = &[
        Self::Value,
        Self::Membership,
        Self::TypeProof,
        Self::GeneratedStructure,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Membership => "membership",
            Self::TypeProof => "type_proof",
            Self::GeneratedStructure => "generated_structure",
        }
    }
}
impl PartialOrd for ProjectSQLOriginProvenance {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLOriginProvenance {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan.py:1810`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLCause {
    SetOperationBody(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperationBody>),
    ValuesBody(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesBody>),
    ValuesColumn(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesColumn>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionFromClause(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionFromClause>,
    ),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
    DistinctClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DistinctClause>),
    OrderByClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>),
    LimitClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>),
    JoinOnClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinOnClause>),
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    SetOperand(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperand>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    WhereClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>),
    Expression(pietto_ast::ast_nodes::Expr),
    SatisfyingClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>),
    GroupByItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>),
    CaptureClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CaptureClause>),
    /// Not in Python's annotated union, but a QUALIFY site's origin stores its clause.
    QualifyClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QualifyClause>),
    /// A computed ORDER BY key that the projection holds.
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
}
impl From<crate::py::FromClauseOrJoinClauseOrSetOperand> for ProjectSQLCause {
    fn from(site: crate::py::FromClauseOrJoinClauseOrSetOperand) -> Self {
        use crate::py::FromClauseOrJoinClauseOrSetOperand as S;
        match site {
            S::FromClause(id) => Self::FromClause(id),
            S::JoinClause(id) => Self::JoinClause(id),
            S::SetOperand(id) => Self::SetOperand(id),
        }
    }
}
impl From<crate::py::SourceDefOrTableDefEtc2e8a6a> for ProjectSQLCause {
    fn from(site: crate::py::SourceDefOrTableDefEtc2e8a6a) -> Self {
        use crate::py::SourceDefOrTableDefEtc2e8a6a as S;
        match site {
            S::SourceDef(id) => Self::SourceDef(id),
            S::TableDef(id) => Self::TableDef(id),
            S::QueryDef(id) => Self::QueryDef(id),
            S::SetRelationDef(id) => Self::SetRelationDef(id),
            S::SelectItem(id) => Self::SelectItem(id),
            S::ValuesColumn(id) => Self::ValuesColumn(id),
            S::TableFunctionRelationDef(id) => Self::TableFunctionRelationDef(id),
            S::UnnestRelationDef(id) => Self::UnnestRelationDef(id),
        }
    }
}
impl ProjectSQLCause {
    /// The cause a node is (a result, set or VALUES origin names its cause by node).
    pub fn of(
        ast: &pietto_ast::ast_nodes::Ast,
        raw: pietto_ast::ast_nodes::NodeId,
    ) -> Result<Self, Raised> {
        if let Some(expression) = pietto_ast::ast_nodes::Expr::of(ast, raw) {
            return Ok(Self::Expression(expression));
        }
        macro_rules! cast {
            ($($variant:ident),* $(,)?) => {
                $(if let Some(id) = ast.cast::<pietto_ast::ast_nodes::$variant>(raw) {
                    return Ok(Self::$variant(id));
                })*
            };
        }
        cast!(
            SetOperationBody,
            ValuesBody,
            ValuesColumn,
            ValuesRelationDef,
            TableFunctionFromClause,
            TableFunctionRelationDef,
            UnnestRelationDef,
            DistinctClause,
            OrderByClause,
            LimitClause,
            JoinOnClause,
            SourceDef,
            TableDef,
            QueryDef,
            SetRelationDef,
            FromClause,
            JoinClause,
            SetOperand,
            SelectItem,
            LetBinding,
            WhereClause,
            SatisfyingClause,
            GroupByItem,
            CaptureClause,
            QualifyClause,
            OrderItem,
        );
        Err(Raised::new(
            "TypeError",
            "A plan origin cause must be a known node.",
        ))
    }
    /// An owner's relation definition as a cause (Python's `cast(...)` of `owner.definition`).
    /// shortcut: a non-relation definition raises here; Python's cast stores it unchecked, but
    /// every planned owner passed `_KNOWN_DEFINITIONS` and `_root_inventory` first.
    pub fn definition(
        definition: &pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
    ) -> Result<Self, Raised> {
        use pietto_ast::ast_nodes::Definition as D;
        use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
        Ok(match *definition {
            O::Definition(D::SourceDef(id)) => Self::SourceDef(id),
            O::Definition(D::TableDef(id)) => Self::TableDef(id),
            O::Definition(D::QueryDef(id)) => Self::QueryDef(id),
            O::Definition(D::SetRelationDef(id)) => Self::SetRelationDef(id),
            O::ValuesRelationDef(id) => Self::ValuesRelationDef(id),
            O::TableFunctionRelationDef(id) => Self::TableFunctionRelationDef(id),
            O::UnnestRelationDef(id) => Self::UnnestRelationDef(id),
            _ => {
                return Err(Raised::new(
                    "TypeError",
                    "Only relation definitions are plan causes.",
                ));
            }
        })
    }
}

/// py: `_project/project_sql_plan.py:1838`
#[derive(Clone)]
pub enum ProjectSQLOriginEvidence {
    Witness(crate::_project::project_sql_plan_literals::Witness),
    Witness2(crate::_project::project_sql_plan_sets::Witness),
    Witness3(crate::_project::project_sql_plan_values::Witness),
    Witness4(crate::_project::project_sql_plan_results::Witness),
    Witness5(crate::_project::project_sql_plan_windows::Witness),
    Qualify(crate::_project::project_sql_plan_windows::Qualify),
    Witness6(crate::_project::project_sql_plan_aggregation::Witness),
    Evidence(crate::_project::project_sql_plan_aggregation::Evidence),
    GroupKey(crate::_project::project_sql_plan_aggregation::GroupKey),
    Output(crate::_project::project_sql_plan_aggregation::Output),
    Risk(crate::_project::project_sql_plan_aggregation::Risk),
    ProjectSQLScalarEvidence(crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence),
    ProjectSQLJoinWitness(crate::_project::project_sql_plan_joins::ProjectSQLJoinWitness),
    ProjectDeclarationOccurrence(std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>),
    ProjectIRQueryBlockEntry(pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry),
    ProjectCompletionDependency(std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>),
    ProjectExpressionBlockUse(std::sync::Arc<pietto_project_core::_project::project_completion::ProjectExpressionBlockUse>),
    ProjectCaptureUse(std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse>),
    ProjectModuleSelectFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>),
    ProjectIROutputFieldOccurrence(std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>),
    ProjectModuleLetBindingFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>),
    ProjectModuleWhereFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>),
    ProjectModuleSelectExpressionFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>),
    ProjectNoJoinScalarExpression(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>),
    ValueType(std::sync::Arc<pietto_semantic::semantic::model::ValueType>),
    ProjectRowField(std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>),
    ProjectSQLCollect(std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLCollect>),
    ProjectSQLUnnest(std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLUnnest>),
}

/// py: `_project/project_sql_plan.py:1871`
pub struct ProjectSQLOrigin {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
    pub role: crate::_project::project_sql_plan::ProjectSQLOriginRole,
    pub provenance: crate::_project::project_sql_plan::ProjectSQLOriginProvenance,
    pub owner:
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub cause: crate::_project::project_sql_plan::ProjectSQLCause,
    pub evidence: crate::_project::project_sql_plan::ProjectSQLOriginEvidence,
    pub antecedents: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLOrigin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLOrigin {}
impl std::hash::Hash for ProjectSQLOrigin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1883`
pub struct ProjectSQLSourceRealizationDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSourceBinding>,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLSourceRealizationDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSourceRealizationDemand {}
impl std::hash::Hash for ProjectSQLSourceRealizationDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1891`
pub struct ProjectSQLExportRepresentationDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub field: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>,
    pub logical_type: std::sync::Arc<pietto_project_core::_project::model::ProjectResolvedType>,
    pub nullability: pietto_project_core::_project::model::ProjectRowFieldNullability,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLExportRepresentationDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLExportRepresentationDemand {}
impl std::hash::Hash for ProjectSQLExportRepresentationDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:1900`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLDemand {
    ProjectSQLLiteralDemand(
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralDemand>,
    ),
    ProjectSQLSetDemand(
        std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetDemand>,
    ),
    ProjectSQLValuesDemand(
        std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesDemand>,
    ),
    ProjectSQLResultDemand(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultDemand>,
    ),
    ProjectSQLSourceRealizationDemand(
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSourceRealizationDemand>,
    ),
    ProjectSQLExportRepresentationDemand(
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLExportRepresentationDemand>,
    ),
    ProjectSQLExpressionDemand(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionDemand>,
    ),
    ProjectSQLStageValueDemand(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStageValueDemand>,
    ),
    ProjectSQLFilterDemand(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLFilterDemand>,
    ),
    ProjectSQLScopeDemand(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLScopeDemand>,
    ),
    ProjectSQLJoinDemand(
        std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinDemand>,
    ),
    ProjectSQLAggregateDemand(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemand>,
    ),
    ProjectSQLWindowDemand(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowDemand>,
    ),
    ProjectSQLCollectionDemand(
        std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemand>,
    ),
}

/// py: `_project/project_sql_plan.py:1919`
pub struct ProjectSQLBindings {
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
    pub definitions: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLDefinition>>,
    pub sources: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSourceBinding>>,
    pub input_uses: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLInputUse>>,
    pub source_ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub input_ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub all_exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub boundaries: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLBoundary>>,
    pub expression_block_uses:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>>,
    pub symbols: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    pub origins: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLOrigin>>,
    pub demands: Vec<crate::_project::project_sql_plan::ProjectSQLDemand>,
}
impl PartialEq for ProjectSQLBindings {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBindings {}
impl std::hash::Hash for ProjectSQLBindings {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
/// py: `_project/project_sql_plan.py:1939`
#[derive(Clone)]
pub struct ProjectSQLPlan {
    pub literal_policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    pub parameters: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLQueryParameter>,
    >,
    pub literal_sites:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSite>>,
    pub literal_slots:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot>>,
    pub bind_uses:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLBindUse>>,
    pub fixed_envelope:
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLFixedEnvelope>,
    pub scope: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
    pub bindings: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLBindings>,
    pub sources: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSourceBinding>>,
    pub blocks: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSelectBlock>>,
    pub input_uses: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLInputUse>>,
    pub source_ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub input_ports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub all_exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>>,
    pub projections: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLProjection>>,
    pub boundaries: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLBoundary>>,
    pub expression_block_uses:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>>,
    pub captures: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLCapture>>,
    pub symbols: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>>,
    pub origins: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLOrigin>>,
    pub demands: Vec<crate::_project::project_sql_plan::ProjectSQLDemand>,
    pub expression_sites: Vec<crate::_project::project_sql_plan_expressions::ProjectSQLSite>,
    pub expressions: Vec<crate::_project::project_sql_plan_expressions::ProjectSQLExpression>,
    pub operands: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionOperand>,
    >,
    pub stage_ports:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>>,
    pub let_values:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLLetValue>>,
    pub filters:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLFilter>>,
    pub joins: Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoin>>,
    pub join_inputs:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinInput>>,
    pub join_ports:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>>,
    pub relationship_matches:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch>>,
    pub join_tails:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinTail>>,
    pub single_matches:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatch>>,
    pub single_match_proofs:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatchProof>>,
    pub aggregations:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregation>>,
    pub group_keys:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLGroupKey>>,
    pub aggregates:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregate>>,
    pub aggregate_projections: Vec<
        std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection,
        >,
    >,
    pub aggregate_risks:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateRisk>>,
    pub windows: Vec<std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindow>>,
    pub window_uses:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowUse>>,
    pub window_arguments:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument>>,
    pub window_policies:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy>>,
    pub window_projections:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowProjection>>,
    pub result_boundaries:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultBoundary>>,
    pub result_ports:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultPort>>,
    pub distincts:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLDistinct>>,
    pub quotient_fields:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLQuotientField>>,
    pub orders: Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrder>>,
    pub order_items:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderItem>>,
    pub order_expressions:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderExpression>>,
    pub order_uses:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLOrderUse>>,
    pub hidden_order_requirements: Vec<
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLHiddenOrderRequirement>,
    >,
    pub result_limits:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultLimit>>,
    pub result_exports:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultExport>>,
    pub set_bodies: Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetBody>>,
    pub set_operands:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetOperand>>,
    pub set_inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetInput>>,
    pub set_columns:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetColumn>>,
    pub values_bodies:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesBody>>,
    pub values_columns:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesColumn>>,
    pub collects: Vec<std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLCollect>>,
    pub unnests: Vec<std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLUnnest>>,
}
impl PartialEq for ProjectSQLPlan {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlan {}
impl std::hash::Hash for ProjectSQLPlan {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
/// `owner.definition is generator_owner` for an ANY use's `TableDef | QueryDef` owner.
fn owns_generator(
    owner: &pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    generator_owner: &pietto_semantic::py::TableDefOrQueryDef,
) -> bool {
    use pietto_semantic::py::TableDefOrQueryDef as G;
    owner_definition(owner)
        == match generator_owner {
            G::TableDef(id) => id.raw(),
            G::QueryDef(id) => id.raw(),
        }
}

// Python's closed `__init__` (TypeError) has no Rust twin: only the builders construct these.
impl ProjectSQLPlan {
    /// py: line 2009
    pub fn diagnostics(&self) -> Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>> {
        self.scope.completed.diagnostics.clone()
    }
    /// py: line 2013
    /// The exact authored ANY uses of this plan's retained owner definitions.
    pub fn existence_generators(
        &self,
    ) -> Vec<std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyUseInfo>> {
        let owners: Vec<_> = self
            .bindings
            .definitions
            .iter()
            .map(|d| entry_owner(&d.entry))
            .collect();
        pietto_qbir::_project::project_query_block_ir_inspection::_existence_uses(
            &self.scope.analysis_bundle.root(),
        )
        .into_iter()
        .filter(|r#use| owners.iter().any(|o| owns_generator(o, &r#use.owner)))
        .collect()
    }
    /// py: line 2025
    /// Every retained scalar ANY clone with its explicit original occurrence.
    pub fn scalar_existence_generators(
        &self,
    ) -> Vec<std::sync::Arc<pietto_semantic::semantic::existence_generators::AnyValueInfo>> {
        let owners: Vec<_> = self
            .bindings
            .definitions
            .iter()
            .map(|d| entry_owner(&d.entry))
            .collect();
        let root = self.scope.analysis_bundle.root();
        let mut result = Vec::new();
        for module in &root.completed.semantic_result.modules {
            let Some(parsed) = &module.parsed_input else {
                continue;
            };
            result.extend(
                parsed
                    .existence_values
                    .iter()
                    .filter(|r#use| {
                        owners.iter().any(|o| {
                            o.identity.module_path == module.path && owns_generator(o, &r#use.owner)
                        })
                    })
                    .cloned(),
            );
        }
        result
    }
}

/// py: `_project/project_sql_plan.py:2041`
pub type _OwnerKey = (i64, i64, i64, i64, i64);

/// py: `_project/project_sql_plan.py:2044`
pub fn _owner_key(
    owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> crate::_project::project_sql_plan::_OwnerKey {
    // Coordinates of one relation-body owner; a relation let has its own. A table-function
    // input or an Unnest occurrence shares its body's positions and is told apart by the last two.
    (
        owner.module_position,
        owner.declaration_position,
        owner.let_position.unwrap_or(-1),
        i64::from(owner.table_function.is_some()),
        owner.unnest_position.unwrap_or(-1),
    )
}

/// py: `_project/project_sql_plan.py:2063`
pub fn _dependency_symbol(
    dependency: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectCompletionDependency,
    >,
) -> Result<
    std::sync::Arc<
        pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol,
    >,
    Raised,
>{
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as V;
    let symbol = match &dependency.evidence {
        V::ProjectRelationBindingOccurrence(e) => e.target.clone(),
        V::ProjectResolvedModuleRelationReference(e) => Some(e.target_symbol.clone()),
        V::ProjectResolvedSetOperand(e) => e.target_symbol(),
    };
    match symbol {
        Some(symbol) if std::sync::Arc::ptr_eq(&symbol.target_occurrence, &dependency.target) => {
            Ok(symbol)
        }
        _ => Err(Raised::value_error(
            "Input binding requires an exact resolved target.",
        )),
    }
}

/// py: `_project/project_sql_plan.py:2077`
pub fn _dependency_site(
    dependency: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectCompletionDependency,
    >,
) -> crate::py::FromClauseOrJoinClauseOrSetOperand {
    use crate::py::FromClauseOrJoinClauseOrSetOperand as R;
    use pietto_project_core::py::FromClauseOrJoinClause as F;
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as V;
    match &dependency.evidence {
        V::ProjectRelationBindingOccurrence(e) => match e.site {
            F::FromClause(id) => R::FromClause(id),
            F::JoinClause(id) => R::JoinClause(id),
        },
        V::ProjectResolvedSetOperand(e) => R::SetOperand(e.reference.operand),
        V::ProjectResolvedModuleRelationReference(e) => R::FromClause(e.reference.from_clause),
    }
}

/// py: `_project/project_sql_plan.py:2088`
pub fn _binding_label(
    dependency: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectCompletionDependency,
    >,
) -> Result<String, Raised> {
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as V;
    Ok(match &dependency.evidence {
        V::ProjectRelationBindingOccurrence(e) => e.name.clone(),
        _ => _dependency_symbol(dependency)?.local_name.clone(),
    })
}

/// py: `_project/project_sql_plan.py:2097`
pub type _OriginKey = (pyvalue::PyStr, i64, i64, i64, bool, i64);

/// py: `_project/project_sql_plan.py:2100`
pub fn _origin_index(
    scope: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
) -> Result<
    indexmap::IndexMap<
        crate::_project::project_sql_plan::_OriginKey,
        std::sync::Arc<pietto_project_core::_project::module_attribution::ProjectModuleOriginPath>,
    >,
    Raised,
> {
    // Index existing complete origin paths; no path construction or name lookup.
    let mut result = indexmap::IndexMap::new();
    for origin in &scope.analysis_bundle.root().base_plan.attribution.origins {
        let key = match (&origin.import_occurrence, &origin.local_occurrence) {
            (Some(occurrence), _) => (
                origin.owning_module_path.clone(),
                occurrence.module_statement_position,
                occurrence.item_position,
                -1,
                false,
                -1,
            ),
            (None, Some(occurrence)) => (
                origin.owning_module_path.clone(),
                -1,
                occurrence.declaration_position,
                occurrence.let_position.unwrap_or(-1),
                occurrence.table_function,
                occurrence.unnest_position.unwrap_or(-1),
            ),
            (None, None) => return Err(Raised::new("AssertionError", "")),
        };
        if result.contains_key(&key) {
            return Err(Raised::value_error(
                "Origin occurrence index must not choose a winner.",
            ));
        }
        result.insert(key, origin.clone());
    }
    Ok(result)
}

/// py: `_project/project_sql_plan.py:2136`
pub fn _binding_origin(
    symbol: &std::sync::Arc<pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol>,
    index: &indexmap::IndexMap<
        crate::_project::project_sql_plan::_OriginKey,
        std::sync::Arc<pietto_project_core::_project::module_attribution::ProjectModuleOriginPath>,
    >,
) -> Result<
    std::sync::Arc<pietto_project_core::_project::module_attribution::ProjectModuleOriginPath>,
    Raised,
> {
    let target = &symbol.target_occurrence;
    let key = match &symbol.imported_binding {
        Some(imported) => (
            imported.identity.owning_module_path.clone(),
            imported.request.module_statement_position,
            imported.request.item_position,
            -1,
            false,
            -1,
        ),
        None => (
            symbol.owning_module_path.clone(),
            -1,
            target.declaration_position,
            target.let_position.unwrap_or(-1),
            target.table_function.is_some(),
            target.unnest_position.unwrap_or(-1),
        ),
    };
    match index.get(&key) {
        Some(origin)
            if std::sync::Arc::ptr_eq(&origin.target_occurrence.identity, &target.identity) =>
        {
            Ok(origin.clone())
        }
        _ => Err(Raised::value_error(
            "Resolved binding requires its retained defining origin path.",
        )),
    }
}

/// py: `_project/project_sql_plan.py:2170`
pub fn _root_inventory(
    scope: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
) -> Result<
    (
        Vec<pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry>,
        Vec<
            std::sync::Arc<
                pietto_project_core::_project::project_completion::ProjectCompletionDependency,
            >,
        >,
        Vec<crate::_project::project_sql_plan::ProjectSQLInputEdge>,
    ),
    Raised,
> {
    // Read exact upstream ledgers/active edges, without allocating plan records.
    use crate::_project::project_sql_plan_joins as joining;
    use ProjectSQLInputEdge as Edge;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as V;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
    use std::collections::HashMap;
    use std::sync::Arc;
    let root = scope.analysis_bundle.root();
    let mut reached = HashMap::new();
    for entry in _closure(&scope.analysis_bundle, &scope.selected_owner)? {
        reached.insert(_owner_key(&entry.owner()), entry);
    }
    let entries: Vec<_> = root
        .schedule
        .iter()
        .filter_map(|o| reached.get(&_owner_key(o)))
        .collect();
    let concrete: Vec<C> = entries.iter().filter_map(|e| e.concrete()).collect();
    if entries.len() != reached.len() || concrete.len() != entries.len() {
        return Err(Raised::value_error(
            "Bindings require every exact active upstream entry.",
        ));
    }
    let dependencies: Vec<_> = root
        .dependencies
        .iter()
        .filter(|d| reached.contains_key(&_owner_key(&d.consumer)))
        .cloned()
        .collect();
    let mut historical: HashMap<_OwnerKey, Vec<_>> = HashMap::new();
    for edge in &root.base_plan.cross_relation_edges {
        historical
            .entry(_owner_key(&edge.consumer.semantic_facts().owner))
            .or_default()
            .push(edge.clone());
    }
    let by_owner: HashMap<_OwnerKey, &C> = concrete
        .iter()
        .map(|e| (_owner_key(&entry_owner(e)), e))
        .collect();
    // `dep.__post_init__()` re-runs the checks `ProjectCompletionDependency::new` already ran.
    let mut per_owner: HashMap<_OwnerKey, Vec<_>> = HashMap::new();
    for dep in &dependencies {
        per_owner
            .entry(_owner_key(&dep.consumer))
            .or_default()
            .push(dep.clone());
    }
    let mut images: HashMap<(_OwnerKey, i64), Edge> = HashMap::new();
    for entry in &concrete {
        let owner = entry_owner(entry);
        let key = _owner_key(&owner);
        let deps = per_owner.get(&key).cloned().unwrap_or_default();
        if matches!(owner.definition, O::Definition(D::SourceDef(_))) {
            if !deps.is_empty() {
                return Err(Raised::value_error(
                    "A source definition cannot have relation inputs.",
                ));
            }
            continue;
        }
        let relation_input = match entry {
            C::ProjectIRCompletedValuesOutput(_) => {
                if !deps.is_empty() {
                    return Err(Raised::value_error(
                        "A VALUES definition cannot have relation inputs.",
                    ));
                }
                continue;
            }
            C::ProjectIRReusedEffectiveOutput(e) => {
                let edge = _one(
                    historical.get(&key).map_or(&[][..], |v| v.as_slice()),
                    "historical cross edge",
                )?;
                if deps.len() != 1 || !Arc::ptr_eq(&edge.consumer, &e.semantic_entry.fragment) {
                    return Err(Raised::value_error(
                        "Historical consumer requires one exact cross edge.",
                    ));
                }
                images.insert(
                    (key, deps[0].dependency_ordinal),
                    Edge::ProjectIRCrossRelationEdge(edge),
                );
                continue;
            }
            C::ProjectIRCompletedSetOperationOutput(e) => {
                if deps.len() != e.operands.len() {
                    return Err(Raised::value_error(
                        "Set bindings must retain every operand occurrence.",
                    ));
                }
                for (dep, operand) in deps.iter().zip(&e.operands) {
                    if !matches!(&dep.evidence, V::ProjectResolvedSetOperand(r) if Arc::ptr_eq(r, &operand.source.resolution))
                    {
                        return Err(Raised::value_error(
                            "Set binding lost its original operand resolution.",
                        ));
                    }
                    images.insert(
                        (key, dep.dependency_ordinal),
                        Edge::ProjectIRSetOperandInput(operand.clone()),
                    );
                }
                continue;
            }
            C::ProjectIRReboundExistingOutput(e) => Some(e.relation_input.clone()),
            C::ProjectIRCompletedQueryBlockOutput(e) => e.relation_input.clone(),
        };
        let query_entry = as_entry(entry);
        if let Some(input) = relation_input {
            let producer = deps
                .first()
                .and_then(|d| by_owner.get(&_owner_key(&d.target)));
            if deps.len() != 1
                || !Arc::ptr_eq(&input.dependency, &deps[0])
                || !producer.is_some_and(|p| Arc::ptr_eq(&input.producer, &p.active_properties()))
            {
                return Err(Raised::value_error(
                    "Rebound input must use its active relation edge.",
                ));
            }
            images.insert(
                (key, deps[0].dependency_ordinal),
                Edge::ProjectIRQueryBlockRelationInputEdge(input),
            );
        } else if let Some(tail) = joining::joined_tail(&query_entry) {
            let joined_images = joining::join_images(&query_entry)?;
            let visible_bindings = &tail
                .joined_semantics
                .namespaces
                .binding_environment
                .bindings;
            let external: Vec<_> = joined_images
                .iter()
                .flat_map(|j| j.inputs.iter())
                .filter(|i| i.producer.is_some())
                .cloned()
                .collect();
            let mut selected: Vec<Arc<_>> = Vec::new();
            for dep in &deps {
                let V::ProjectRelationBindingOccurrence(binding) = &dep.evidence else {
                    return Err(Raised::value_error(
                        "JOIN input requires the original binding occurrence.",
                    ));
                };
                let visible: Vec<_> = visible_bindings
                    .iter()
                    .filter(|v| Arc::ptr_eq(&v.binding, binding))
                    .cloned()
                    .collect();
                let visible = _one(&visible, "authored JOIN binding")?;
                let matches: Vec<_> = external
                    .iter()
                    .filter(|image| Arc::ptr_eq(&image.source, &visible.introduction_use))
                    .cloned()
                    .collect();
                let image = _one(&matches, "authored JOIN input image")?;
                if !image
                    .producer
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &dep.target))
                {
                    return Err(Raised::value_error(
                        "JOIN input image has a different named producer.",
                    ));
                }
                selected.push(image.clone());
                images.insert(
                    (key, dep.dependency_ordinal),
                    Edge::ProjectIRJoinInputCorrespondence(image),
                );
            }
            // Every external JOIN input has its authored dependency: no JOIN
            // is a relationship path with hidden hops.
            let chosen = |image: &Arc<_>| selected.iter().any(|item| Arc::ptr_eq(image, item));
            if external.iter().any(|image| !chosen(image)) {
                return Err(Raised::value_error(
                    "Unbound external JOIN input has no authored use.",
                ));
            }
            let ordered: Vec<_> = external.iter().filter(|image| chosen(image)).collect();
            if ordered.len() != selected.len()
                || ordered
                    .iter()
                    .zip(&selected)
                    .any(|(a, b)| !Arc::ptr_eq(a, b))
            {
                return Err(Raised::value_error(
                    "Authored JOIN input images lost their order.",
                ));
            }
        } else {
            return Err(Raised::value_error(
                "Active input correspondence is unavailable.",
            ));
        }
    }
    let mut edges = Vec::new();
    for d in &dependencies {
        let key = (_owner_key(&d.consumer), d.dependency_ordinal);
        edges.push(
            images
                .get(&key)
                .cloned()
                .ok_or_else(|| Raised::new("KeyError", &format!("{key:?}")))?,
        );
    }
    Ok((concrete, dependencies, edges))
}

/// A concrete entry as a query-block entry.
pub fn as_entry(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
    match entry {
        C::ProjectIRReusedEffectiveOutput(e) => E::ProjectIRReusedEffectiveOutput(e.clone()),
        C::ProjectIRReboundExistingOutput(e) => E::ProjectIRReboundExistingOutput(e.clone()),
        C::ProjectIRCompletedQueryBlockOutput(e) => {
            E::ProjectIRCompletedQueryBlockOutput(e.clone())
        }
        C::ProjectIRCompletedSetOperationOutput(e) => {
            E::ProjectIRCompletedSetOperationOutput(e.clone())
        }
        C::ProjectIRCompletedValuesOutput(e) => E::ProjectIRCompletedValuesOutput(e.clone()),
    }
}

/// py: `_project/project_sql_plan.py:2291`
///
/// Every expression block use whose consumer is in the statement closure.
pub fn _expression_inventory(
    scope: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>,
) -> Result<
    Vec<std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse>>,
    Raised,
> {
    let reached: std::collections::HashSet<_OwnerKey> =
        _closure(&scope.analysis_bundle, &scope.selected_owner)?
            .iter()
            .map(|e| _owner_key(&e.owner()))
            .collect();
    Ok(scope
        .analysis_bundle
        .root()
        .expression_uses
        .iter()
        .filter(|edge| reached.contains(&_owner_key(&edge.r#use.consumer)))
        .cloned()
        .collect())
}

/// py: `_project/project_sql_plan.py:2306`
pub fn _field_site(
    ast: &pietto_ast::ast_nodes::Ast,
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    position: i64,
) -> Result<crate::py::SourceDefOrTableDefEtc2e8a6a, Raised> {
    use crate::py::SourceDefOrTableDefEtc2e8a6a as F;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    let owner = entry_owner(entry);
    if let Some(select) = select_def(ast, &owner.definition)
        && select.select_items.len() == entry.active_properties().relational.fields.len()
    {
        return Ok(F::SelectItem(py_index(&select.select_items, position)?));
    }
    Ok(match &owner.definition {
        O::ValuesRelationDef(id) => {
            let columns = &ast.get(ast.get(*id).body).columns;
            F::ValuesColumn(py_index(columns, position)?)
        }
        O::Definition(D::SourceDef(id)) => F::SourceDef(*id),
        O::Definition(D::TableDef(id)) => F::TableDef(*id),
        O::Definition(D::QueryDef(id)) => F::QueryDef(*id),
        O::Definition(D::SetRelationDef(id)) => F::SetRelationDef(*id),
        O::TableFunctionRelationDef(id) => F::TableFunctionRelationDef(*id),
        O::UnnestRelationDef(id) => F::UnnestRelationDef(*id),
        _ => {
            return Err(Raised::value_error(
                "Only relation definitions own exported fields.",
            ));
        }
    })
}

/// py: `_project/project_sql_plan.py:2341`
pub struct ProjectSQLBlockContext {
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLDefinition>,
    pub symbols: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    >,
    pub subjects: indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        crate::py::ProjectSQLInputUseOrProjectSQLPort,
    >,
}
impl PartialEq for ProjectSQLBlockContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBlockContext {}
impl std::hash::Hash for ProjectSQLBlockContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLBlockContext {
    /// py: line 2348
    pub fn lookup(
        &self,
        reference: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    ) -> Result<crate::py::ProjectSQLInputUseOrProjectSQLPort, Raised> {
        use crate::py::ProjectSQLInputUseOrProjectSQLPort as S;
        use std::sync::Arc;
        let Some(symbol) = self.symbols.get(reference).filter(|symbol| {
            Arc::ptr_eq(&symbol.r#ref, reference)
                && Arc::ptr_eq(&symbol.scope, &self.definition.r#ref)
        }) else {
            return Err(Raised::value_error(
                "Symbol does not belong to this block scope.",
            ));
        };
        let Some(subject) = self.subjects.get(&symbol.subject).filter(|subject| {
            let subject_ref = match subject {
                S::ProjectSQLInputUse(u) => &u.r#ref,
                S::ProjectSQLPort(p) => &p.r#ref,
            };
            Arc::ptr_eq(subject_ref, &symbol.subject)
        }) else {
            return Err(Raised::value_error(
                "Symbol subject is not a member of this block scope.",
            ));
        };
        if (symbol.namespace == ProjectSQLSymbolNamespace::RelationUse)
            != matches!(subject, S::ProjectSQLInputUse(_))
        {
            return Err(Raised::value_error(
                "Symbol namespace does not match its subject role.",
            ));
        }
        Ok(subject.clone())
    }
}

/// py: `_project/project_sql_plan.py:2368`
/// `Err(KeyError)` when an input use or symbol names a scope outside the definitions.
pub fn _binding_contexts(
    bindings: &ProjectSQLBindings,
) -> Result<
    indexmap::IndexMap<
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLBlockContext>,
    >,
    Raised,
> {
    use crate::py::ProjectSQLInputUseOrProjectSQLPort as S;
    use indexmap::IndexMap;
    let mut subjects: IndexMap<_, IndexMap<_, _>> = bindings
        .definitions
        .iter()
        .map(|d| {
            let ports = d
                .exports
                .iter()
                .map(|p| (p.r#ref.clone(), S::ProjectSQLPort(p.clone())))
                .collect();
            (d.r#ref.clone(), ports)
        })
        .collect();
    let mut symbols: IndexMap<_, IndexMap<_, _>> = bindings
        .definitions
        .iter()
        .map(|d| (d.r#ref.clone(), IndexMap::new()))
        .collect();
    let key_error = || Raised::new("KeyError", "");
    for r#use in &bindings.input_uses {
        let bucket = subjects.get_mut(&r#use.consumer).ok_or_else(key_error)?;
        bucket.insert(r#use.r#ref.clone(), S::ProjectSQLInputUse(r#use.clone()));
        for port in &r#use.ports {
            bucket.insert(port.r#ref.clone(), S::ProjectSQLPort(port.clone()));
        }
    }
    for symbol in &bindings.symbols {
        symbols
            .get_mut(&symbol.scope)
            .ok_or_else(key_error)?
            .insert(symbol.r#ref.clone(), symbol.clone());
    }
    Ok(bindings
        .definitions
        .iter()
        .map(|d| {
            let context = ProjectSQLBlockContext {
                definition: d.clone(),
                symbols: symbols.get(&d.r#ref).cloned().unwrap_or_default(),
                subjects: subjects.get(&d.r#ref).cloned().unwrap_or_default(),
            };
            (d.r#ref.clone(), std::sync::Arc::new(context))
        })
        .collect())
}

/// The builders' `ref` and `origin` closures: per-kind positions in allocation order, and the
/// origins in allocation order.
pub struct RefAllocator {
    pub scope: std::sync::Arc<ProjectSQLPlanScope>,
    pub counters: std::collections::HashMap<ProjectSQLPlanRefKind, i64>,
    pub origins: Vec<std::sync::Arc<ProjectSQLOrigin>>,
}

impl RefAllocator {
    pub fn next(&mut self, kind: ProjectSQLPlanRefKind) -> std::sync::Arc<ProjectSQLPlanRef> {
        let position = self.counters.entry(kind).or_insert(0);
        let value = std::sync::Arc::new(ProjectSQLPlanRef {
            scope: self.scope.clone(),
            kind,
            position: *position,
        });
        *position += 1;
        value
    }

    pub fn origin(
        &mut self,
        subject: crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
        role: ProjectSQLOriginRole,
        provenance: ProjectSQLOriginProvenance,
        owner: &std::sync::Arc<
            pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
        >,
        cause: ProjectSQLCause,
        evidence: ProjectSQLOriginEvidence,
        antecedents: Vec<std::sync::Arc<ProjectSQLPlanRef>>,
    ) -> std::sync::Arc<ProjectSQLPlanRef> {
        let r#ref = self.next(ProjectSQLPlanRefKind::Origin);
        self.origins.push(std::sync::Arc::new(ProjectSQLOrigin {
            r#ref: r#ref.clone(),
            subject,
            role,
            provenance,
            owner: owner.clone(),
            cause,
            evidence,
            antecedents,
        }));
        r#ref
    }
}

/// `entry.active_output` (every concrete entry's `output` property returns it).
pub fn entry_active_output(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput as O;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    match entry {
        E::ProjectIRReusedEffectiveOutput(e) => {
            O::ProjectIRRelationRowOutput(e.active_output.clone())
        }
        E::ProjectIRReboundExistingOutput(e) => {
            O::ProjectIRRelationRowOutput(e.active_output.clone())
        }
        E::ProjectIRCompletedQueryBlockOutput(e) => {
            O::ProjectIRQueryBlockRowOutput(e.active_output.clone())
        }
        E::ProjectIRCompletedSetOperationOutput(e) => {
            O::ProjectIRQueryBlockRowOutput(e.active_output.clone())
        }
        E::ProjectIRCompletedValuesOutput(e) => {
            O::ProjectIRQueryBlockRowOutput(e.active_output.clone())
        }
    }
}

/// `id(output)` of an active row output (its derived `==` compares values, Python uses `is`).
fn output_id(
    output: &pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput,
) -> usize {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput as O;
    match output {
        O::ProjectIRRelationRowOutput(o) => std::sync::Arc::as_ptr(o) as *const () as usize,
        O::ProjectIRQueryBlockRowOutput(o) => std::sync::Arc::as_ptr(o) as *const () as usize,
    }
}

/// py: `_project/project_sql_plan.py:2393`
/// The real planner's binding seam; binding success never certifies SQL bodies.
pub fn build_project_sql_bindings(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    analysis_bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    selected_owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<crate::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan::constructions::hit();
    use crate::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable as Out;
    use crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
    use ProjectSQLOriginEvidence as Ev;
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use ProjectSQLPlanBlockerKind as B;
    use ProjectSQLPlanRefKind as K;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as V;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
    use std::collections::HashMap;
    use std::sync::Arc;
    _require_roots(completed, analysis_bundle, selected_owner)?;
    let unavailable = || -> Result<Out, Raised> {
        Ok(Out::ProjectSQLPlanUnavailable(Arc::new(
            ProjectSQLPlanUnavailable::new(
                ast,
                completed.clone(),
                analysis_bundle.clone(),
                selected_owner.clone(),
            )?,
        )))
    };
    if _closure(analysis_bundle, selected_owner)?
        .iter()
        .any(|entry| {
            let raw = pietto_project_core::_project::module_catalog::occ_def_raw(
                &entry.owner().definition,
            );
            !_KNOWN_DEFINITIONS.contains(&ast.kind(raw))
        })
    {
        return unavailable();
    }
    if _blockers(ast, completed, analysis_bundle, selected_owner)?
        .iter()
        .any(|b| {
            matches!(
                b.kind,
                B::SemanticResultUnsuccessful
                    | B::ActiveOutputUnavailable
                    | B::StaticSourceUnavailable
            )
        })
    {
        return unavailable();
    }
    let is_source =
        |owner: &pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence| {
            matches!(owner.definition, O::Definition(D::SourceDef(_)))
        };
    let key_error = || Raised::new("KeyError", "");
    let scope = Arc::new(ProjectSQLPlanScope {
        completed: completed.clone(),
        analysis_bundle: analysis_bundle.clone(),
        selected_owner: selected_owner.clone(),
    });
    let (entries, dependencies, edges) = _root_inventory(&scope)?;
    let mut alloc = RefAllocator {
        scope: scope.clone(),
        counters: HashMap::new(),
        origins: Vec::new(),
    };
    let mut definitions: Vec<Arc<ProjectSQLDefinition>> = Vec::new();
    let mut sources: Vec<Arc<ProjectSQLSourceBinding>> = Vec::new();
    for entry in &entries {
        let definition_ref = alloc.next(K::Definition);
        let owner = entry.owner();
        let source_def = match owner.definition {
            O::Definition(D::SourceDef(id)) => Some(id),
            _ => None,
        };
        let identities = pietto_qbir::_project::project_query_block_ir::_active_output_identities(
            &entry_active_output(entry),
        )?;
        let fields = &entry.active_properties().relational.fields;
        let kind = if source_def.is_some() {
            K::SourcePort
        } else {
            K::Export
        };
        let ports = fields
            .iter()
            .zip(&identities)
            .map(|(field, identity)| {
                Arc::new(ProjectSQLPort {
                    r#ref: alloc.next(kind),
                    owner: definition_ref.clone(),
                    field: field.clone(),
                    identity: identity.clone(),
                    producer_port: None,
                })
            })
            .collect();
        strict_zip(&[fields.len(), identities.len()])?;
        definitions.push(Arc::new(ProjectSQLDefinition {
            r#ref: definition_ref.clone(),
            entry: entry.clone(),
            exports: ports,
        }));
        if let Some(source_def) = source_def {
            let connector = _static_connector(ast, source_def);
            let (C::ProjectIRReusedEffectiveOutput(source), Some(connector)) = (entry, connector)
            else {
                return Err(Raised::value_error(
                    "Static source binding lacks exact authority.",
                ));
            };
            let module = py_index(&completed.semantic_result.modules, owner.module_position)?;
            sources.push(Arc::new(ProjectSQLSourceBinding {
                r#ref: definition_ref,
                source: source.clone(),
                module,
                declaration: source_def,
                connector,
            }));
        }
    }
    let by_owner: HashMap<_OwnerKey, Arc<ProjectSQLDefinition>> = definitions
        .iter()
        .map(|d| (_owner_key(&entry_owner(&d.entry)), d.clone()))
        .collect();
    let owned = |key: _OwnerKey| by_owner.get(&key).cloned().ok_or_else(key_error);
    let mut uses: Vec<Arc<ProjectSQLInputUse>> = Vec::new();
    let origin_index = _origin_index(&scope)?;
    for (dependency, edge) in dependencies.iter().zip(&edges) {
        let producer = owned(_owner_key(&dependency.target))?;
        let consumer = owned(_owner_key(&dependency.consumer))?;
        if !Arc::ptr_eq(
            edge.use_output(),
            &producer.entry.active_output_occurrence(),
        ) {
            return Err(Raised::value_error(
                "Binding must consume the actual active producer output.",
            ));
        }
        let use_ref = alloc.next(K::InputUse);
        let ports = producer
            .exports
            .iter()
            .map(|p| {
                Arc::new(ProjectSQLPort {
                    r#ref: alloc.next(K::InputPort),
                    owner: use_ref.clone(),
                    field: p.field.clone(),
                    identity: p.identity.clone(),
                    producer_port: Some(p.r#ref.clone()),
                })
            })
            .collect();
        let binding = _dependency_symbol(dependency)?;
        uses.push(Arc::new(ProjectSQLInputUse {
            r#ref: use_ref,
            producer: producer.r#ref.clone(),
            consumer: consumer.r#ref.clone(),
            edge: edge.clone(),
            dependency: dependency.clone(),
            origin_path: _binding_origin(&binding, &origin_index)?,
            binding,
            ports,
        }));
    }
    strict_zip(&[dependencies.len(), edges.len()])?;
    let mut expression_block_uses: Vec<Arc<ProjectSQLExpressionBlockUse>> = Vec::new();
    for edge in _expression_inventory(&scope)? {
        let producer = owned(_owner_key(&edge.r#use.target))?;
        let consumer = owned(_owner_key(&edge.r#use.consumer))?;
        if edge.producer != as_entry(&producer.entry)
            || edge.consumer != as_entry(&consumer.entry)
            || edge.output.as_ref().map(output_id)
                != Some(output_id(&entry_active_output(&producer.entry)))
        {
            return Err(Raised::value_error(
                "Expression block use must read its active producer.",
            ));
        }
        expression_block_uses.push(Arc::new(ProjectSQLExpressionBlockUse {
            r#ref: alloc.next(K::ExpressionBlockUse),
            producer: producer.r#ref.clone(),
            consumer: consumer.r#ref.clone(),
            edge,
        }));
    }
    let by_ref: HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLDefinition>> = definitions
        .iter()
        .map(|d| (d.r#ref.clone(), d.clone()))
        .collect();
    let definition_of = |r: &Arc<ProjectSQLPlanRef>| by_ref.get(r).cloned().ok_or_else(key_error);
    let mut boundaries: Vec<Arc<ProjectSQLBoundary>> = Vec::new();
    for u in &uses {
        let r#ref = alloc.next(K::Boundary);
        let reason = if is_source(&entry_owner(&definition_of(&u.producer)?.entry)) {
            ProjectSQLBoundaryReason::SourceInput
        } else {
            ProjectSQLBoundaryReason::NamedInput
        };
        boundaries.push(Arc::new(ProjectSQLBoundary {
            r#ref,
            r#use: u.clone(),
            reason,
        }));
    }
    let mut per_consumer: indexmap::IndexMap<Arc<ProjectSQLPlanRef>, Vec<Arc<ProjectSQLInputUse>>> =
        definitions
            .iter()
            .map(|d| (d.r#ref.clone(), Vec::new()))
            .collect();
    for r#use in &uses {
        per_consumer
            .get_mut(&r#use.consumer)
            .ok_or_else(key_error)?
            .push(r#use.clone());
    }
    let mut symbols: Vec<Arc<ProjectSQLSymbol>> = Vec::new();
    for definition in &definitions {
        let local_uses = per_consumer.get(&definition.r#ref).ok_or_else(key_error)?;
        for (i, r#use) in local_uses.iter().enumerate() {
            let r#ref = alloc.next(K::Symbol);
            symbols.push(Arc::new(ProjectSQLSymbol {
                r#ref,
                scope: definition.r#ref.clone(),
                namespace: ProjectSQLSymbolNamespace::RelationUse,
                position: i as i64,
                subject: r#use.r#ref.clone(),
                label: _binding_label(&r#use.dependency)?,
            }));
        }
        let ports = local_uses
            .iter()
            .flat_map(|u| u.ports.iter())
            .chain(&definition.exports);
        for (i, port) in ports.enumerate() {
            symbols.push(Arc::new(ProjectSQLSymbol {
                r#ref: alloc.next(K::Symbol),
                scope: definition.r#ref.clone(),
                namespace: ProjectSQLSymbolNamespace::FieldPort,
                position: i as i64,
                subject: port.r#ref.clone(),
                label: port.identity.name.clone(),
            }));
        }
    }
    let at = |r: &Arc<ProjectSQLPlanRef>| Subject::ProjectSQLPlanRef(r.clone());
    alloc.origin(
        Subject::ProjectSQLPlanScope(scope.clone()),
        R::SelectedOwner,
        P::GeneratedStructure,
        selected_owner,
        ProjectSQLCause::definition(&selected_owner.definition)?,
        Ev::ProjectDeclarationOccurrence(selected_owner.clone()),
        Vec::new(),
    );
    for definition in &definitions {
        let entry = &definition.entry;
        let owner = entry.owner();
        alloc.origin(
            at(&definition.r#ref),
            R::Definition,
            P::GeneratedStructure,
            &owner,
            ProjectSQLCause::definition(&owner.definition)?,
            Ev::ProjectIRQueryBlockEntry(as_entry(entry)),
            Vec::new(),
        );
        for (i, port) in definition.exports.iter().enumerate() {
            alloc.origin(
                at(&port.r#ref),
                if is_source(&owner) {
                    R::SourcePort
                } else {
                    R::StageExport
                },
                P::Value,
                &owner,
                _field_site(ast, entry, i as i64)?.into(),
                Ev::ProjectIROutputFieldOccurrence(port.field.clone()),
                vec![definition.r#ref.clone()],
            );
        }
    }
    for source in &sources {
        let owner = source.source.owner();
        alloc.origin(
            at(&source.r#ref),
            R::SourceDescriptor,
            P::GeneratedStructure,
            &owner,
            ProjectSQLCause::SourceDef(source.declaration),
            Ev::ProjectDeclarationOccurrence(owner.clone()),
            Vec::new(),
        );
    }
    let input_by_ref: HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLInputUse>> =
        uses.iter().map(|u| (u.r#ref.clone(), u.clone())).collect();
    for r#use in &uses {
        let dep = &r#use.dependency;
        let provenance = if matches!(dep.evidence, V::ProjectResolvedModuleRelationReference(_)) {
            P::GeneratedStructure
        } else {
            P::Membership
        };
        alloc.origin(
            at(&r#use.r#ref),
            R::InputUse,
            provenance,
            &dep.consumer,
            _dependency_site(dep).into(),
            Ev::ProjectCompletionDependency(dep.clone()),
            vec![r#use.producer.clone()],
        );
        for port in &r#use.ports {
            let producer_port = port
                .producer_port
                .clone()
                .ok_or_else(|| Raised::new("AssertionError", ""))?;
            alloc.origin(
                at(&port.r#ref),
                R::InputPort,
                P::Value,
                &dep.consumer,
                _dependency_site(dep).into(),
                Ev::ProjectIROutputFieldOccurrence(port.field.clone()),
                vec![r#use.r#ref.clone(), producer_port],
            );
        }
    }
    for boundary in &boundaries {
        let dep = &boundary.r#use.dependency;
        alloc.origin(
            at(&boundary.r#ref),
            R::Boundary,
            P::GeneratedStructure,
            &dep.consumer,
            _dependency_site(dep).into(),
            Ev::ProjectCompletionDependency(dep.clone()),
            vec![boundary.r#use.r#ref.clone()],
        );
    }
    for block_use in &expression_block_uses {
        alloc.origin(
            at(&block_use.r#ref),
            R::ExpressionBlockUse,
            P::GeneratedStructure,
            &block_use.r#use().consumer,
            ProjectSQLCause::Expression(block_use.expression(ast)),
            Ev::ProjectExpressionBlockUse(block_use.r#use()),
            vec![block_use.producer.clone()],
        );
    }
    let ports_by_ref: HashMap<Arc<ProjectSQLPlanRef>, Arc<ProjectSQLPort>> = definitions
        .iter()
        .flat_map(|d| d.exports.iter())
        .chain(uses.iter().flat_map(|u| u.ports.iter()))
        .map(|p| (p.r#ref.clone(), p.clone()))
        .collect();
    for symbol in &symbols {
        let owner = definition_of(&symbol.scope)?.entry.owner();
        let (cause, evidence): (ProjectSQLCause, _) =
            if symbol.namespace == ProjectSQLSymbolNamespace::RelationUse {
                let dep = &input_by_ref
                    .get(&symbol.subject)
                    .ok_or_else(key_error)?
                    .dependency;
                (
                    _dependency_site(dep).into(),
                    Ev::ProjectCompletionDependency(dep.clone()),
                )
            } else {
                let port = ports_by_ref.get(&symbol.subject).ok_or_else(key_error)?;
                let cause = match input_by_ref.get(&port.owner) {
                    Some(u) => _dependency_site(&u.dependency).into(),
                    None => _field_site(
                        ast,
                        &definition_of(&port.owner)?.entry,
                        port.field.field_position,
                    )?
                    .into(),
                };
                (
                    cause,
                    Ev::ProjectIROutputFieldOccurrence(port.field.clone()),
                )
            };
        alloc.origin(
            at(&symbol.r#ref),
            R::Symbol,
            P::GeneratedStructure,
            &owner,
            cause,
            evidence,
            vec![symbol.subject.clone()],
        );
    }
    let mut demands: Vec<ProjectSQLDemand> = Vec::new();
    for source in &sources {
        let demand_ref = alloc.next(K::Demand);
        let owner = source.source.owner();
        let demand_origin = alloc.origin(
            at(&demand_ref),
            R::Demand,
            P::GeneratedStructure,
            &owner,
            ProjectSQLCause::SourceDef(source.declaration),
            Ev::ProjectDeclarationOccurrence(owner.clone()),
            vec![source.r#ref.clone()],
        );
        demands.push(ProjectSQLDemand::ProjectSQLSourceRealizationDemand(
            Arc::new(ProjectSQLSourceRealizationDemand {
                r#ref: demand_ref,
                subject: source.r#ref.clone(),
                source: source.clone(),
                origin: demand_origin,
            }),
        ));
    }
    for definition in &definitions {
        let owner = definition.entry.owner();
        if is_source(&owner) {
            continue;
        }
        for (i, port) in definition.exports.iter().enumerate() {
            // A nested export's representation is its Collect read's COLLECT_EXPORT demand;
            // each child field keeps its producer's.
            if _nested_port(port) {
                continue;
            }
            let demand_ref = alloc.next(K::Demand);
            let demand_origin = alloc.origin(
                at(&demand_ref),
                R::Demand,
                P::TypeProof,
                &owner,
                _field_site(ast, &definition.entry, i as i64)?.into(),
                Ev::ProjectIROutputFieldOccurrence(port.field.clone()),
                vec![port.r#ref.clone()],
            );
            demands.push(ProjectSQLDemand::ProjectSQLExportRepresentationDemand(
                Arc::new(ProjectSQLExportRepresentationDemand {
                    r#ref: demand_ref,
                    subject: port.r#ref.clone(),
                    field: port.field.clone(),
                    logical_type: port.field.evidence.resolved_type.clone(),
                    nullability: port.field.effective_nullability,
                    origin: demand_origin,
                }),
            ));
        }
    }
    let exports_where = |source: bool| -> Vec<Arc<ProjectSQLPort>> {
        definitions
            .iter()
            .filter(|d| is_source(&entry_owner(&d.entry)) == source)
            .flat_map(|d| d.exports.iter().cloned())
            .collect()
    };
    Ok(Out::ProjectSQLBindings(Arc::new(ProjectSQLBindings {
        scope,
        source_ports: exports_where(true),
        input_ports: uses.iter().flat_map(|u| u.ports.iter().cloned()).collect(),
        all_exports: exports_where(false),
        definitions,
        sources,
        input_uses: uses,
        boundaries,
        expression_block_uses,
        symbols,
        origins: alloc.origins,
        demands,
    })))
}

/// py: `_project/project_sql_plan.py:2796`
/// Whether a port carries a nested relation value, not a scalar.
pub fn _nested_port(
    port: &std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>,
) -> bool {
    port.field.evidence.resolved_type.kind
        == pietto_project_core::_project::model::ProjectResolvedTypeKind::NestedRelation
}

/// py: `_project/project_sql_plan.py:2804`
/// Header parameters of the selected entry query; no input may declare any.
pub fn _query_parameters(
    ast: &pietto_ast::ast_nodes::Ast,
    bindings: &crate::_project::project_sql_plan::ProjectSQLBindings,
    selected_owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLQueryParameter>>,
    Raised,
> {
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use std::sync::Arc;
    let parameters_of =
        |owner: &pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence| {
            match owner.definition {
                O::Definition(D::QueryDef(id)) => Some(&ast.get(id).parameters),
                _ => None,
            }
        };
    for definition in &bindings.definitions {
        let owner = entry_owner(&definition.entry);
        if !Arc::ptr_eq(&owner, selected_owner)
            && parameters_of(&owner).is_some_and(|p| !p.is_empty())
        {
            return Err(Raised::value_error(
                "A query with parameters cannot be a relation input.",
            ));
        }
    }
    let Some(parameters) = parameters_of(selected_owner) else {
        return Ok(Vec::new());
    };
    Ok(parameters
        .iter()
        .enumerate()
        .map(|(ordinal, &parameter)| {
            let declared = ast.get(ast.get(parameter).r#type);
            let decimal = pietto_project_core::_project::query_parameters::declared_decimal(
                ast,
                ast.get(parameter).r#type,
            );
            Arc::new(
                crate::_project::project_sql_plan_expressions::ProjectSQLQueryParameter {
                    owner: selected_owner.clone(),
                    ordinal: ordinal as i64,
                    declaration: parameter,
                    tag: declared.name.clone(),
                    value_type: pietto_semantic::semantic::expressions::query_parameter_value_type(
                        &declared.name,
                        declared.nullability,
                        decimal,
                    ),
                    decimal,
                },
            )
        })
        .collect())
}

/// The state `build_project_sql_plan` shares between its closures (`collect`, `stage_port`,
/// `expression`, `join_body`, ...): Python's local lists and indexes, one field each.
mod builder {
    use super::*;
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_aggregation::Reference;
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_joins as joining;
    use crate::_project::project_sql_plan_nested as nested;
    use crate::_project::project_sql_plan_windows as windows;
    use crate::_project::project_sql_plan_windows::StageKey;
    use pietto_ast::ast_nodes::{Ast, Expr, NodeId};
    use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
    use pietto_project_core::_project::project_join_conditions::{
        ProjectJoinConditionField, ProjectJoinConditionReference,
    };
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    pub(super) type Ref = Arc<ProjectSQLPlanRef>;
    pub(super) type Symbols = indexmap::IndexMap<Ref, Arc<ProjectSQLSymbol>>;

    /// `id(obj)` of a shared plan or IR object.
    pub(super) fn address<T: ?Sized>(value: &Arc<T>) -> usize {
        Arc::as_ptr(value) as *const () as usize
    }

    fn key_error() -> Raised {
        Raised::new("KeyError", "")
    }

    fn assertion() -> Raised {
        Raised::new("AssertionError", "")
    }

    /// A block's `local_ports` (`{id(port.key): port}`): a port whose key is the same object as an
    /// earlier one's replaces it in place, as a dict assignment does.
    #[derive(Default, Clone)]
    pub(super) struct LocalPorts(pub(super) Vec<Arc<row::ProjectSQLStagePort>>);

    impl LocalPorts {
        pub(super) fn insert(&mut self, port: Arc<row::ProjectSQLStagePort>) {
            use crate::_project::project_sql_plan_results::same_stage_key;
            match self
                .0
                .iter_mut()
                .find(|p| same_stage_key(&p.key, &port.key))
            {
                Some(slot) => *slot = port,
                None => self.0.push(port),
            }
        }

        /// `local_ports.get(id(key))`, whose `port.key is key` holds by construction.
        pub(super) fn get(&self, key: &StageKey) -> Option<&Arc<row::ProjectSQLStagePort>> {
            use crate::_project::project_sql_plan_results::same_stage_key;
            self.0.iter().find(|p| same_stage_key(&p.key, key))
        }
    }

    /// The key an expression reference resolves its port by: a stage key, or a JOIN ON field.
    pub(super) enum PortKey {
        Stage(StageKey),
        Match(Arc<ProjectJoinConditionField>),
    }

    /// The `local_ports`, `local_symbols` and `stage_context` arguments of `expression`: a SELECT
    /// block's stage ports or a JOIN's pre-match ports.
    pub(super) enum Scope<'s> {
        Stage {
            ports: &'s LocalPorts,
            symbols: &'s Symbols,
            context: &'s row::ProjectSQLStageContext,
        },
        Match {
            ports: &'s [Arc<joining::ProjectSQLJoinPort>],
            symbols: &'s Symbols,
            context: &'s joining::ProjectSQLMatchContext,
        },
    }

    impl Scope<'_> {
        /// `local_ports.get(id(key))` (with its `port.key is key` check): the port's ref.
        fn port(&self, key: &PortKey) -> Option<Ref> {
            use crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf as J;
            match (self, key) {
                (Scope::Stage { ports, .. }, PortKey::Stage(key)) => {
                    ports.get(key).map(|p| p.r#ref.clone())
                }
                (Scope::Match { ports, .. }, PortKey::Match(field)) => ports
                    .iter()
                    .rev()
                    .find(|p| matches!(&p.key, J::ProjectJoinConditionField(f) if Arc::ptr_eq(f, field)))
                    .map(|p| p.r#ref.clone()),
                // A stage key is never a JOIN port's key object, nor a JOIN ON field a stage key.
                _ => None,
            }
        }

        /// `local_symbols[port.ref]`, then `stage_context.lookup(symbol.ref) is port`.
        fn symbol(&self, port: &Ref, outside: &str) -> Result<Arc<ProjectSQLSymbol>, Raised> {
            let (symbol, found) = match self {
                Scope::Stage {
                    symbols, context, ..
                } => {
                    let symbol = symbols.get(port).ok_or_else(key_error)?;
                    (symbol, context.lookup(&symbol.r#ref)?.r#ref.clone())
                }
                Scope::Match {
                    symbols, context, ..
                } => {
                    let symbol = symbols.get(port).ok_or_else(key_error)?;
                    (symbol, context.lookup(&symbol.r#ref)?.r#ref.clone())
                }
            };
            if !Arc::ptr_eq(&found, port) {
                return Err(Raised::value_error(outside));
            }
            Ok(symbol.clone())
        }

        /// `stage_context.ports` as `capture_stage_ports` reads them; a JOIN port is never a
        /// stage input port, so a pre-match scope offers none.
        fn stage_ports(&self) -> &[Arc<row::ProjectSQLStagePort>] {
            match self {
                Scope::Stage { context, .. } => &context.ports,
                Scope::Match { .. } => &[],
            }
        }
    }

    /// One `site.references` entry in the type its site kind carries.
    #[derive(Clone)]
    enum SiteReference {
        Row(Reference),
        Match(Arc<ProjectJoinConditionReference>),
        Window(windows::Reference),
    }

    impl SiteReference {
        /// `row.reference_expression(reference)`.
        fn expression(&self, ast: &Ast) -> Result<Expr, Raised> {
            Ok(match self {
                SiteReference::Row(reference) => row::reference_expression(ast, reference)?,
                SiteReference::Match(reference) => {
                    pietto_project_core::_project::project_scalar_references::_name_expr(
                        &reference.expression,
                    )
                }
                SiteReference::Window(reference) => windows::reference_expression(reference),
            })
        }

        /// `row.reference_key(reference)` as a port key (`None`: no port has it).
        fn key(&self) -> Result<Option<PortKey>, Raised> {
            Ok(match self {
                SiteReference::Row(reference) => row::reference_key(reference)?.map(PortKey::Stage),
                SiteReference::Match(reference) => reference.target.clone().map(PortKey::Match),
                SiteReference::Window(_) => return Err(assertion()),
            })
        }
    }

    fn name_or_dotted(node: Expr) -> Result<crate::py::NameExprOrDottedNameExpr, Raised> {
        use crate::py::NameExprOrDottedNameExpr as N;
        match node {
            Expr::NameExpr(id) => Ok(N::NameExpr(id)),
            Expr::DottedNameExpr(id) => Ok(N::DottedNameExpr(id)),
            _ => Err(assertion()),
        }
    }

    /// `owner.entry.active_output.occurrence`.
    fn active_occurrence(
        entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    ) -> Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
        use pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput as O;
        match entry_active_output(entry) {
            O::ProjectIRRelationRowOutput(o) => o.occurrence.clone(),
            O::ProjectIRQueryBlockRowOutput(o) => o.occurrence.clone(),
        }
    }

    pub(super) struct PlanBuild<'a> {
        pub(super) ast: &'a Ast,
        pub(super) completed: &'a Arc<
            pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
        >,
        pub(super) selected_owner: &'a Arc<ProjectDeclarationOccurrence>,
        pub(super) bindings: Arc<ProjectSQLBindings>,
        pub(super) query_parameters: Vec<Arc<row::ProjectSQLQueryParameter>>,
        pub(super) refs: RefAllocator,
        pub(super) blocks: Vec<Arc<ProjectSQLSelectBlock>>,
        pub(super) projections: Vec<Arc<ProjectSQLProjection>>,
        pub(super) sites: Vec<row::ProjectSQLSite>,
        pub(super) expressions: Vec<row::ProjectSQLExpression>,
        pub(super) operands: Vec<Arc<row::ProjectSQLExpressionOperand>>,
        pub(super) ports: Vec<Arc<row::ProjectSQLStagePort>>,
        pub(super) lets: Vec<Arc<row::ProjectSQLLetValue>>,
        pub(super) filters: Vec<Arc<row::ProjectSQLFilter>>,
        pub(super) symbols: Vec<Arc<ProjectSQLSymbol>>,
        pub(super) demands: Vec<ProjectSQLDemand>,
        pub(super) boundaries: HashMap<Ref, Arc<ProjectSQLBoundary>>,
        pub(super) uses_by_owner: HashMap<Ref, Arc<ProjectSQLInputUse>>,
        pub(super) joins: Vec<Arc<joining::ProjectSQLJoin>>,
        pub(super) join_inputs: Vec<Arc<joining::ProjectSQLJoinInput>>,
        pub(super) join_ports: Vec<Arc<joining::ProjectSQLJoinPort>>,
        pub(super) join_tails: Vec<Arc<joining::ProjectSQLJoinTail>>,
        pub(super) obligations: Vec<Arc<joining::ProjectSQLSingleMatch>>,
        pub(super) proof_images: Vec<Arc<joining::ProjectSQLSingleMatchProof>>,
        pub(super) aggregate_stages: Vec<Arc<aggregation::ProjectSQLAggregation>>,
        pub(super) group_keys: Vec<Arc<aggregation::ProjectSQLGroupKey>>,
        pub(super) aggregate_values: Vec<Arc<aggregation::ProjectSQLAggregate>>,
        pub(super) aggregate_projections: Vec<Arc<aggregation::ProjectSQLAggregateProjection>>,
        pub(super) aggregate_risks: Vec<Arc<aggregation::ProjectSQLAggregateRisk>>,
        pub(super) window_values: Vec<Arc<windows::ProjectSQLWindow>>,
        pub(super) window_uses: Vec<Arc<windows::ProjectSQLWindowUse>>,
        pub(super) window_arguments: Vec<Arc<windows::ProjectSQLWindowArgument>>,
        pub(super) window_policies: Vec<Arc<windows::ProjectSQLWindowPolicy>>,
        pub(super) window_projections: Vec<Arc<windows::ProjectSQLWindowProjection>>,
        /// `{id(d.entry.owner): d}`.
        pub(super) definitions_by_owner: HashMap<usize, Arc<ProjectSQLDefinition>>,
        /// `{id(u.expression): u}`.
        pub(super) block_uses_by_expression: HashMap<NodeId, Arc<ProjectSQLExpressionBlockUse>>,
        /// `{id(u.edge): u}`.
        pub(super) uses_by_image: HashMap<usize, Arc<ProjectSQLInputUse>>,
        pub(super) capture_edges:
            Vec<Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCaptureUse>>,
        pub(super) captured_by_expression:
            HashMap<NodeId, Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRCapturedField>>,
        pub(super) captures: Vec<Arc<ProjectSQLCapture>>,
        /// `{id(image): join}`.
        pub(super) joins_by_image: HashMap<usize, Arc<joining::ProjectSQLJoin>>,
        pub(super) join_ports_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoinPort>>,
        /// `{id(edge): ref}`.
        pub(super) capture_refs: HashMap<usize, Ref>,
        pub(super) collect_refs: HashMap<NodeId, Ref>,
        pub(super) collects: Vec<Arc<nested::ProjectSQLCollect>>,
        pub(super) definitions_by_ref: HashMap<Ref, Arc<ProjectSQLDefinition>>,
        /// `{s.subject: s for s in bindings.symbols}`.
        pub(super) binding_symbols: HashMap<Ref, Arc<ProjectSQLSymbol>>,
        /// `origin_by_subject`: each subject's latest origin.
        pub(super) origin_by_subject: HashMap<Ref, Ref>,
    }

    impl<'a> PlanBuild<'a> {
        /// py: lines 2858-2922 (the builder's locals, before its first closure).
        pub(super) fn new(
            ast: &'a Ast,
            completed: &'a Arc<
                pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult,
            >,
            analysis_bundle: &Arc<
                pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle,
            >,
            selected_owner: &'a Arc<ProjectDeclarationOccurrence>,
            bindings: Arc<ProjectSQLBindings>,
            query_parameters: Vec<Arc<row::ProjectSQLQueryParameter>>,
        ) -> Self {
            use ProjectSQLPlanRefKind as K;
            let mut refs = RefAllocator {
                scope: bindings.scope.clone(),
                counters: HashMap::from([
                    (K::Symbol, bindings.symbols.len() as i64),
                    (K::Origin, bindings.origins.len() as i64),
                    (K::Demand, bindings.demands.len() as i64),
                ]),
                origins: bindings.origins.clone(),
            };
            let definitions_by_owner: HashMap<_, _> = bindings
                .definitions
                .iter()
                .map(|d| (address(&entry_owner(&d.entry)), d.clone()))
                .collect();
            let block_uses_by_expression = bindings
                .expression_block_uses
                .iter()
                .map(|u| (u.expression(ast).raw(), u.clone()))
                .collect();
            let uses_by_image = bindings
                .input_uses
                .iter()
                .filter_map(|u| match &u.edge {
                    ProjectSQLInputEdge::ProjectIRJoinInputCorrespondence(edge) => {
                        Some((address(edge), u.clone()))
                    }
                    _ => None,
                })
                .collect();
            // Every imaged capture of the statement keeps its plan ref in IR order; the record
            // itself is completed at the outer body's read of the let.
            let root = analysis_bundle.root();
            let capture_edges: Vec<_> = root
                .capture_uses
                .iter()
                .filter(|edge| {
                    definitions_by_owner.contains_key(&address(&edge.capture.inner))
                        && definitions_by_owner.contains_key(&address(&edge.capture.outer))
                })
                .cloned()
                .collect();
            let captured_by_expression = root
                .captured_fields
                .iter()
                .filter(|item| {
                    capture_edges
                        .iter()
                        .any(|edge| Arc::ptr_eq(&item.capture, edge))
                })
                .map(|item| (item.expression.raw(), item.clone()))
                .collect();
            let capture_refs = capture_edges
                .iter()
                .map(|edge| (address(edge), refs.next(K::Capture)))
                .collect();
            // Every Collect read of the statement keeps its plan ref in block-use order; the
            // record itself is completed at its parent's PROJECTION block.
            let collect_refs = bindings
                .expression_block_uses
                .iter()
                .filter(|u| matches!(u.expression(ast), Expr::CollectRelationExpr(_)))
                .map(|u| (u.expression(ast).raw(), refs.next(K::Collect)))
                .collect();
            Self {
                ast,
                completed,
                selected_owner,
                query_parameters,
                refs,
                blocks: Vec::new(),
                projections: Vec::new(),
                sites: Vec::new(),
                expressions: Vec::new(),
                operands: Vec::new(),
                ports: Vec::new(),
                lets: Vec::new(),
                filters: Vec::new(),
                symbols: bindings.symbols.clone(),
                demands: bindings.demands.clone(),
                boundaries: bindings
                    .boundaries
                    .iter()
                    .map(|b| (b.r#use.consumer.clone(), b.clone()))
                    .collect(),
                uses_by_owner: bindings
                    .input_uses
                    .iter()
                    .map(|u| (u.consumer.clone(), u.clone()))
                    .collect(),
                joins: Vec::new(),
                join_inputs: Vec::new(),
                join_ports: Vec::new(),
                join_tails: Vec::new(),
                obligations: Vec::new(),
                proof_images: Vec::new(),
                aggregate_stages: Vec::new(),
                group_keys: Vec::new(),
                aggregate_values: Vec::new(),
                aggregate_projections: Vec::new(),
                aggregate_risks: Vec::new(),
                window_values: Vec::new(),
                window_uses: Vec::new(),
                window_arguments: Vec::new(),
                window_policies: Vec::new(),
                window_projections: Vec::new(),
                definitions_by_owner,
                block_uses_by_expression,
                uses_by_image,
                capture_edges,
                captured_by_expression,
                captures: Vec::new(),
                joins_by_image: HashMap::new(),
                join_ports_by_ref: HashMap::new(),
                capture_refs,
                collect_refs,
                collects: Vec::new(),
                definitions_by_ref: bindings
                    .definitions
                    .iter()
                    .map(|d| (d.r#ref.clone(), d.clone()))
                    .collect(),
                origin_by_subject: HashMap::new(),
                binding_symbols: bindings
                    .symbols
                    .iter()
                    .map(|s| (s.subject.clone(), s.clone()))
                    .collect(),
                bindings,
            }
        }

        fn definition_of(
            &self,
            owner: &Arc<ProjectDeclarationOccurrence>,
        ) -> Result<&Arc<ProjectSQLDefinition>, Raised> {
            self.definitions_by_owner
                .get(&address(owner))
                .ok_or_else(key_error)
        }

        /// One `ProjectSQLCapture` per capture edge `edge.checkpoint.read is read` (Python's
        /// three capture loops share this body).
        fn capture_reads(
            &mut self,
            read: usize,
            ports: &[Arc<row::ProjectSQLStagePort>],
            value: &Ref,
            block: &Ref,
        ) -> Result<Vec<Ref>, Raised> {
            use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as C;
            let mut local = Vec::new();
            for edge in self.capture_edges.clone() {
                let checkpoint_read = match &edge.checkpoint.read {
                    C::ProjectIRExpressionBlockUse(u) => address(u),
                    C::ProjectIRJoinInputCorrespondence(u) => address(u),
                };
                if checkpoint_read != read {
                    continue;
                }
                let found = capture_stage_ports(&edge, ports).ok_or_else(|| {
                    Raised::value_error("Capture read lacks its outer row ports.")
                })?;
                let r#ref = self.capture_refs[&address(&edge)].clone();
                self.captures.push(Arc::new(ProjectSQLCapture {
                    r#ref: r#ref.clone(),
                    inner: self.definition_of(&edge.capture.inner)?.r#ref.clone(),
                    outer: self.definition_of(&edge.capture.outer)?.r#ref.clone(),
                    read: value.clone(),
                    block: block.clone(),
                    ports: found.iter().map(|p| p.r#ref.clone()).collect(),
                    edge: edge.clone(),
                }));
                local.push(r#ref);
            }
            Ok(local)
        }

        /// py: line 2924 (`collect`).
        pub(super) fn collect(
            &mut self,
            definition: &Arc<ProjectSQLDefinition>,
            block: &Ref,
            semantic: &Arc<
                pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact,
            >,
            export: &Arc<ProjectSQLPort>,
            stage_context: &row::ProjectSQLStageContext,
        ) -> Result<Arc<nested::ProjectSQLCollect>, Raised> {
            let ast = self.ast;
            let expression = ast.get(semantic.item).expression;
            let r#use = match self.block_uses_by_expression.get(&expression.raw()) {
                Some(u) if Arc::ptr_eq(&u.consumer, &definition.r#ref) => u.clone(),
                _ => {
                    return Err(Raised::value_error(
                        "Collect read lacks its exact expression block use.",
                    ));
                }
            };
            let Expr::CollectRelationExpr(collect) = expression else {
                return Err(Raised::value_error(
                    "A Collect read requires its one read fact.",
                ));
            };
            let fact = nested::collect_read(
                ast,
                self.completed,
                &entry_owner(&definition.entry),
                collect,
            )?;
            let nested_type = export.field.evidence.resolved_type.nested.as_ref();
            if !Arc::ptr_eq(&fact.read, &r#use.edge.r#use.evidence)
                || fact.diagnostic.is_some()
                || !matches!((nested_type, &fact.nested_type), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
            {
                return Err(Raised::value_error(
                    "Collect read lacks its typed read fact.",
                ));
            }
            let value_ref = self.collect_refs[&expression.raw()].clone();
            let local_captures = self.capture_reads(
                address(&r#use.edge),
                &stage_context.ports,
                &value_ref,
                block,
            )?;
            let children = self
                .definitions_by_ref
                .get(&r#use.producer)
                .ok_or_else(key_error)?
                .exports
                .iter()
                .map(|port| port.r#ref.clone())
                .collect();
            Ok(Arc::new(nested::ProjectSQLCollect {
                r#ref: value_ref,
                block: block.clone(),
                export: export.r#ref.clone(),
                r#use: r#use.r#ref.clone(),
                producer: r#use.producer.clone(),
                children,
                captures: local_captures,
                semantic: semantic.clone(),
                fact,
            }))
        }

        /// py: line 2972 (`stage_port`).
        pub(super) fn stage_port(
            &mut self,
            block: &Ref,
            kind: row::ProjectSQLStagePortKind,
            key: StageKey,
            source: Ref,
            evidence: crate::py::ProjectRowFieldOrValueType,
            local_symbols: &mut Symbols,
        ) -> Result<Arc<row::ProjectSQLStagePort>, Raised> {
            use ProjectSQLPlanRefKind as K;
            let port = Arc::new(row::ProjectSQLStagePort {
                r#ref: self.refs.next(K::StagePort),
                block: block.clone(),
                kind,
                key,
                source,
                type_evidence: evidence,
            });
            self.ports.push(port.clone());
            let symbol = Arc::new(ProjectSQLSymbol {
                r#ref: self.refs.next(K::Symbol),
                scope: block.clone(),
                namespace: ProjectSQLSymbolNamespace::FieldPort,
                position: local_symbols.len() as i64,
                subject: port.r#ref.clone(),
                label: row::stage_key_label(self.ast, &port.key)?,
            });
            self.symbols.push(symbol.clone());
            local_symbols.insert(port.r#ref.clone(), symbol);
            Ok(port)
        }

        /// py: line 2994 (`expression`): one plan value per retained tree occurrence of the
        /// site's checked expression, children before none (pre-order), then its operands.
        pub(super) fn expression(
            &mut self,
            site: &row::ProjectSQLSite,
            scope: &Scope<'_>,
        ) -> Result<Ref, Raised> {
            use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as V;
            use ProjectSQLPlanRefKind as K;
            use row::ProjectSQLSite as S;
            let ast = self.ast;
            let source_expression = match site {
                S::ProjectSQLAggregateSite(site) => Some(site.expression),
                S::ProjectSQLMatchSite(site) => site.evidence.expression,
                S::ProjectSQLExpressionSite(_)
                | S::ProjectSQLJoinedSite(_)
                | S::ProjectSQLQualifySite(_) => Some(_normalized_scalar_expression(
                    ast,
                    site_occurrence_expression(ast, site)?,
                    &site.evidence(),
                )?),
            };
            let Some(source_expression) = source_expression else {
                return Err(Raised::value_error(
                    "SQL expression site requires its checked expression.",
                ));
            };
            let aggregate_site = match site {
                S::ProjectSQLAggregateSite(site) => Some(site),
                _ => None,
            };
            let result_site = aggregate_site.is_some_and(|s| {
                matches!(
                    s.role,
                    row::ProjectSQLExpressionRole::Satisfying
                        | row::ProjectSQLExpressionRole::Select
                )
            });
            let qualify_site = match site {
                S::ProjectSQLQualifySite(site) => Some(site),
                _ => None,
            };
            let site_references: Vec<SiteReference> = match site {
                S::ProjectSQLExpressionSite(s) => s
                    .references
                    .iter()
                    .map(|r| {
                        SiteReference::Row(Reference::ProjectModuleExpressionReferenceFact(
                            r.clone(),
                        ))
                    })
                    .collect(),
                S::ProjectSQLJoinedSite(s) => s
                    .references
                    .iter()
                    .map(|r| SiteReference::Row(row::joined_reference(r)))
                    .collect(),
                S::ProjectSQLMatchSite(s) => s
                    .references
                    .iter()
                    .map(|r| SiteReference::Match(r.clone()))
                    .collect(),
                S::ProjectSQLAggregateSite(s) => aggregation::site_references(ast, s)?
                    .into_iter()
                    .map(SiteReference::Row)
                    .collect(),
                S::ProjectSQLQualifySite(s) => s
                    .references
                    .iter()
                    .map(|r| SiteReference::Window(r.clone()))
                    .collect(),
            };
            let expansions = match aggregate_site {
                Some(s) => aggregation::site_expansions(ast, s)?,
                None => indexmap::IndexMap::new(),
            };
            let terminals: Vec<Expr> = if result_site || qualify_site.is_some() {
                site_references
                    .iter()
                    .map(|r| r.expression(ast))
                    .collect::<Result<_, _>>()?
            } else {
                Vec::new()
            };
            let terminal_ids: HashSet<NodeId> = terminals.iter().map(|n| n.raw()).collect();
            // `listed_reads(site.references)`: only module reference facts carry `input_field`.
            let module_facts: Vec<_> = match site {
                S::ProjectSQLExpressionSite(s) => s.references.clone(),
                S::ProjectSQLAggregateSite(s) => s
                    .references
                    .iter()
                    .filter_map(|r| match r {
                        Reference::ProjectModuleExpressionReferenceFact(f) => Some(f.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let listed = listed_reads(&module_facts);
            let nested = |node: Expr| listed.contains(&node.raw());
            let nodes = if expansions.is_empty() {
                row::scalar_nodes(ast, source_expression, &terminals, &nested)?
            } else {
                let mut pending = vec![source_expression];
                let mut nodes = Vec::new();
                let mut seen = HashSet::new();
                while let Some(node) = pending.pop() {
                    let node = *expansions.get(&node).unwrap_or(&node);
                    if !seen.insert(node.raw()) {
                        continue;
                    }
                    nodes.push(node);
                    if !terminal_ids.contains(&node.raw()) {
                        pending.extend(row::scalar_children(ast, node, &nested)?.into_iter().rev());
                    }
                }
                nodes
            };
            let elements = row::element_reads(ast, source_expression, &terminals, &nested)?;
            let mut node_refs: HashMap<NodeId, Ref> = HashMap::new();
            for node in &nodes {
                let r#ref = self.refs.next(K::Expression);
                node_refs.insert(node.raw(), r#ref);
            }
            if node_refs.len() != nodes.len() {
                return Err(Raised::value_error(
                    "One authored expression site must retain distinct tree occurrences.",
                ));
            }
            for (alias, expanded) in &expansions {
                let r#ref = node_refs
                    .get(&expanded.raw())
                    .ok_or_else(key_error)?
                    .clone();
                node_refs.insert(alias.raw(), r#ref);
            }
            let typed = match aggregate_site {
                Some(s) => aggregation::site_types(ast, s),
                None => expression_types(ast, &site.evidence())?,
            };
            let mut references: indexmap::IndexMap<NodeId, SiteReference> =
                indexmap::IndexMap::new();
            for reference in &site_references {
                references.insert(reference.expression(ast)?.raw(), reference.clone());
            }
            let mut any_values: indexmap::IndexMap<
                NodeId,
                Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>,
            > = indexmap::IndexMap::new();
            for value in existence_values(&site.evidence()) {
                any_values.insert(value.expression.raw(), value);
            }
            let mut any_references = HashMap::new();
            let mut any_bindings = HashMap::new();
            for value in any_values.values() {
                for reference in &value.references {
                    any_references.insert(
                        pietto_project_core::_project::project_scalar_references::_name_expr(
                            &reference.expression,
                        )
                        .raw(),
                        reference.clone(),
                    );
                }
            }
            for value in any_values.values() {
                any_bindings.insert(address(&value.input.binding), value.clone());
            }
            let site_block = site_block(site).clone();

            for node in nodes {
                let child_nodes = if terminal_ids.contains(&node.raw()) {
                    Vec::new()
                } else {
                    row::scalar_children(ast, node, &nested)?
                };
                let children: Vec<Ref> = child_nodes
                    .iter()
                    .map(|child| node_refs.get(&child.raw()).cloned().ok_or_else(key_error))
                    .collect::<Result<_, _>>()?;
                let node_ref = node_refs.get(&node.raw()).ok_or_else(key_error)?.clone();
                let value_type = typed.get(&node).ok_or_else(key_error)?.clone();
                let first = |position: usize| py_index(&children, position as i64);
                let value = if let Some((operation, read, body, condition)) =
                    row::list_parts(ast, node, &nested)
                {
                    let reference = match references.get(&read.raw()) {
                        Some(SiteReference::Row(
                            Reference::ProjectModuleExpressionReferenceFact(f),
                        )) if pietto_project_core::_project::project_scalar_references::_name_expr(
                            &f.expression,
                        )
                        .raw() == read.raw() =>
                        {
                            f.clone()
                        }
                        _ => {
                            return Err(Raised::value_error(
                                "A list operation requires its one list read.",
                            ));
                        }
                    };
                    let key = row::reference_key(
                        &Reference::ProjectModuleExpressionReferenceFact(reference.clone()),
                    )?;
                    let port = key
                        .and_then(|key| scope.port(&PortKey::Stage(key)))
                        .ok_or_else(|| {
                            Raised::value_error("A list read is outside its exact stage context.")
                        })?;
                    let symbol =
                        scope.symbol(&port, "A list read is outside its exact SELECT scope.")?;
                    let Expr::CallExpr(call) = node else {
                        return Err(assertion());
                    };
                    let refer = |n: Option<Expr>| -> Result<Option<Ref>, Raised> {
                        n.map(|n| node_refs.get(&n.raw()).cloned().ok_or_else(key_error))
                            .transpose()
                    };
                    V::ProjectSQLListOperation(Arc::new(row::ProjectSQLListOperation {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: call,
                        reference,
                        port,
                        symbol,
                        operation,
                        body: refer(body)?,
                        condition: refer(condition)?,
                    }))
                } else if let Some((owner, name)) = elements.get(&node.raw()) {
                    let listed = row::list_parts(ast, *owner, &nested);
                    let reference = listed.and_then(|l| references.get(&l.1.raw()));
                    let names: Vec<&String> = match reference {
                        Some(SiteReference::Row(
                            Reference::ProjectModuleExpressionReferenceFact(f),
                        )) => f
                            .input_field
                            .as_ref()
                            .and_then(|field| field.resolved_type.nested.as_ref())
                            .map(|n| n.element_fields.iter().map(|c| &c.field.name).collect())
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    if names.iter().filter(|n| **n == name).count() != 1 {
                        return Err(Raised::value_error(
                            "An element read requires its one child field.",
                        ));
                    }
                    let Expr::DottedNameExpr(dotted) = node else {
                        return Err(assertion());
                    };
                    V::ProjectSQLElementReference(Arc::new(row::ProjectSQLElementReference {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: dotted,
                        operation: node_refs.get(&owner.raw()).ok_or_else(key_error)?.clone(),
                        position: names.iter().position(|n| *n == name).unwrap_or(0) as i64,
                    }))
                } else if let Expr::LiteralExpr(literal) = node {
                    V::ProjectSQLLiteral(Arc::new(row::ProjectSQLLiteral {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: literal,
                    }))
                } else if let Expr::ParameterRefExpr(read) = node {
                    let parameter_ref = ast.get(read);
                    let ordinal = usize::try_from(parameter_ref.ordinal).ok();
                    let parameter = match ordinal.and_then(|o| self.query_parameters.get(o)) {
                        Some(p)
                            if pietto_project_core::_project::query_parameters::reads_header(
                                site.owner(),
                                self.selected_owner,
                            ) =>
                        {
                            p.clone()
                        }
                        _ => {
                            return Err(Raised::value_error(
                                "Parameter read is outside its entry query.",
                            ));
                        }
                    };
                    if ast.get(parameter.declaration).name != parameter_ref.name
                        || *value_type != *parameter.value_type
                    {
                        return Err(Raised::value_error(
                            "Parameter read lost its declared type.",
                        ));
                    }
                    V::ProjectSQLParameterRead(Arc::new(row::ProjectSQLParameterRead {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: read,
                        parameter,
                    }))
                } else if let Expr::AnyExpr(any) = node {
                    let checked = match any_values.get(&node.raw()) {
                        Some(c) if c.expression == any && c.diagnostics.is_empty() => c.clone(),
                        _ => {
                            return Err(Raised::value_error(
                                "ANY requires its exact checked value.",
                            ));
                        }
                    };
                    let binding = &checked.input.binding;
                    let use_ = self
                        .block_uses_by_expression
                        .get(&Expr::AnyExpr(binding.expression(ast)).raw())
                        .cloned();
                    let exact = match &use_ {
                        Some(u) => {
                            binding
                                .target()
                                .is_some_and(|t| Arc::ptr_eq(&t, &u.r#use().target))
                                && Arc::ptr_eq(
                                    &u.consumer,
                                    &self.definition_of(site.owner())?.r#ref,
                                )
                        }
                        None => false,
                    };
                    let (Some(use_), true) = (use_, exact) else {
                        return Err(Raised::value_error(
                            "ANY requires its exact scheduled producer edge.",
                        ));
                    };
                    V::ProjectSQLAny(Arc::new(row::ProjectSQLAny {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: any,
                        r#use: use_.r#ref.clone(),
                        predicate: first(0)?,
                        evidence: checked,
                    }))
                } else if matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                    && any_references.contains_key(&node.raw())
                {
                    self.any_reference(
                        site,
                        scope,
                        node,
                        node_ref.clone(),
                        value_type,
                        &any_references[&node.raw()],
                        &any_bindings,
                    )?
                } else if matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                    || terminal_ids.contains(&node.raw())
                {
                    let reference = references.get(&node.raw()).ok_or_else(key_error)?;
                    let key = if let Some(qualify) = qualify_site {
                        let SiteReference::Window(window) = reference else {
                            return Err(assertion());
                        };
                        Some(PortKey::Stage(windows::qualify_target(
                            ast,
                            &qualify.evidence,
                            window,
                            qualify.aggregate.as_deref(),
                        )?))
                    } else if let (true, Some(aggregate)) = (result_site, aggregate_site) {
                        let SiteReference::Row(
                            result @ (Reference::ProjectJoinedSatisfyingAggregateReference(_)
                            | Reference::ProjectJoinedSatisfyingOutputReference(_)
                            | Reference::ProjectRelationClauseDependencyFact(_)
                            | Reference::Expression(_)),
                        ) = reference
                        else {
                            return Err(Raised::value_error(
                                "Satisfying site requires a retained result reference.",
                            ));
                        };
                        Some(PortKey::Stage(StageKey::ResultKey(
                            aggregation::result_key(ast, aggregate, result)?,
                        )))
                    } else {
                        reference.key()?
                    };
                    let port = key.and_then(|key| scope.port(&key)).ok_or_else(|| {
                        Raised::value_error(
                            "Expression reference is outside its exact stage context.",
                        )
                    })?;
                    let symbol = scope.symbol(
                        &port,
                        "Expression symbol is outside its exact SELECT scope.",
                    )?;
                    match (
                        qualify_site,
                        aggregate_site.filter(|_| result_site),
                        reference,
                    ) {
                        (Some(qualify), _, SiteReference::Window(window)) => {
                            V::ProjectSQLWindowReference(Arc::new(
                                windows::ProjectSQLWindowReference {
                                    r#ref: node_ref.clone(),
                                    site: qualify.clone(),
                                    expression: node,
                                    value_type,
                                    reference: window.clone(),
                                    port,
                                    symbol,
                                },
                            ))
                        }
                        (None, Some(aggregate), SiteReference::Row(result)) => {
                            V::ProjectSQLResultReference(Arc::new(
                                aggregation::ProjectSQLResultReference {
                                    r#ref: node_ref.clone(),
                                    site: aggregate.clone(),
                                    expression: node,
                                    value_type,
                                    reference: result.clone(),
                                    port,
                                    symbol,
                                },
                            ))
                        }
                        (
                            None,
                            None,
                            SiteReference::Row(Reference::ProjectModuleExpressionReferenceFact(
                                fact,
                            )),
                        ) => V::ProjectSQLReference(Arc::new(row::ProjectSQLReference {
                            r#ref: node_ref.clone(),
                            site: site.clone(),
                            value_type,
                            expression: name_or_dotted(node)?,
                            reference: fact.clone(),
                            port,
                            symbol,
                        })),
                        (None, None, SiteReference::Match(reference)) => {
                            V::ProjectSQLMatchReference(Arc::new(row::ProjectSQLMatchReference {
                                r#ref: node_ref.clone(),
                                site: site.clone(),
                                value_type,
                                expression: name_or_dotted(node)?,
                                reference: reference.clone(),
                                port,
                                symbol,
                            }))
                        }
                        (
                            None,
                            None,
                            SiteReference::Row(
                                Reference::ProjectJoinedNamespaceReferenceResolution(reference),
                            ),
                        ) => {
                            V::ProjectSQLJoinedReference(Arc::new(row::ProjectSQLJoinedReference {
                                r#ref: node_ref.clone(),
                                site: site.clone(),
                                value_type,
                                expression: name_or_dotted(node)?,
                                reference: reference.clone(),
                                port,
                                symbol,
                            }))
                        }
                        _ => return Err(assertion()),
                    }
                } else if let Expr::CallExpr(call) = node {
                    match aggregate_site {
                        Some(aggregate)
                            if aggregate.role
                                == row::ProjectSQLExpressionRole::AggregateArgument =>
                        {
                            let symbol = _callable_symbol(ast, call).ok_or_else(|| {
                                Raised::value_error(
                                    "Aggregate scalar call lacks canonical authority",
                                )
                            })?;
                            V::ProjectSQLAggregateArgumentCall(Arc::new(
                                aggregation::ProjectSQLAggregateArgumentCall {
                                    r#ref: node_ref.clone(),
                                    site: aggregate.clone(),
                                    expression: call,
                                    value_type,
                                    callee_symbol: symbol,
                                    arguments: children.clone(),
                                },
                            ))
                        }
                        _ => {
                            let symbol = _callable_symbol(ast, call).ok_or_else(|| {
                                Raised::value_error(
                                    "Scalar call lacks canonical callable authority",
                                )
                            })?;
                            V::ProjectSQLScalarCall(Arc::new(row::ProjectSQLScalarCall {
                                r#ref: node_ref.clone(),
                                site: site.clone(),
                                value_type,
                                expression: call,
                                callee_symbol: symbol,
                                arguments: children.clone(),
                            }))
                        }
                    }
                } else if let Expr::UnaryExpr(id) = node {
                    V::ProjectSQLUnary(Arc::new(row::ProjectSQLUnary {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        operand: first(0)?,
                    }))
                } else if let Expr::BinaryExpr(id) = node {
                    V::ProjectSQLBinary(Arc::new(row::ProjectSQLBinary {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        left: first(0)?,
                        right: first(1)?,
                    }))
                } else if let Expr::ComparisonExpr(id) = node {
                    V::ProjectSQLComparison(Arc::new(row::ProjectSQLComparison {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        left: first(0)?,
                        right: first(1)?,
                    }))
                } else if let Expr::IsNullExpr(id) = node {
                    V::ProjectSQLIsNull(Arc::new(row::ProjectSQLIsNull {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        value: first(0)?,
                    }))
                } else if let Expr::BetweenExpr(id) = node {
                    V::ProjectSQLBetween(Arc::new(row::ProjectSQLBetween {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        value: first(0)?,
                        lower: first(1)?,
                        upper: first(2)?,
                    }))
                } else if let Expr::ConditionalExpr(id) = node {
                    V::ProjectSQLConditional(Arc::new(row::ProjectSQLConditional {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        when_true: first(0)?,
                        condition: first(1)?,
                        when_false: first(2)?,
                    }))
                } else if let Expr::MembershipExpr(id) = node {
                    V::ProjectSQLMembership(Arc::new(row::ProjectSQLMembership {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        value: first(0)?,
                        options: children.iter().skip(1).cloned().collect(),
                    }))
                } else if matches!(
                    node,
                    Expr::RelationExistsExpr(_)
                        | Expr::RelationScalarExpr(_)
                        | Expr::RelationMembershipExpr(_)
                ) {
                    let block_use = match self.block_uses_by_expression.get(&node.raw()) {
                        Some(u)
                            if Arc::ptr_eq(
                                &u.consumer,
                                &self.definition_of(site.owner())?.r#ref,
                            ) =>
                        {
                            u.clone()
                        }
                        _ => {
                            return Err(Raised::value_error(
                                "Block read lacks its exact expression block use.",
                            ));
                        }
                    };
                    let value = match node {
                        Expr::RelationExistsExpr(id) => {
                            V::ProjectSQLRelationExists(Arc::new(row::ProjectSQLRelationExists {
                                r#ref: node_ref.clone(),
                                site: site.clone(),
                                value_type,
                                expression: id,
                                r#use: block_use.r#ref.clone(),
                            }))
                        }
                        Expr::RelationScalarExpr(id) => {
                            V::ProjectSQLRelationScalar(Arc::new(row::ProjectSQLRelationScalar {
                                r#ref: node_ref.clone(),
                                site: site.clone(),
                                value_type,
                                expression: id,
                                r#use: block_use.r#ref.clone(),
                            }))
                        }
                        Expr::RelationMembershipExpr(id) => V::ProjectSQLRelationMembership(
                            Arc::new(row::ProjectSQLRelationMembership {
                                r#ref: node_ref.clone(),
                                site: site.clone(),
                                value_type,
                                expression: id,
                                value: first(0)?,
                                r#use: block_use.r#ref.clone(),
                            }),
                        ),
                        _ => return Err(assertion()),
                    };
                    self.capture_reads(
                        address(&block_use.edge),
                        scope.stage_ports(),
                        &node_ref,
                        &site_block,
                    )?;
                    value
                } else if let Expr::CapturedFieldExpr(id) = node {
                    let captured = match self.captured_by_expression.get(&node.raw()) {
                        Some(c)
                            if Arc::ptr_eq(&c.capture.capture.inner, site.owner())
                                && c.capture.capture.ordinal == i64::from(ast.get(id).ordinal) =>
                        {
                            c.clone()
                        }
                        _ => {
                            return Err(Raised::value_error(
                                "Captured field read lacks its capture edge.",
                            ));
                        }
                    };
                    V::ProjectSQLCapturedField(Arc::new(row::ProjectSQLCapturedField {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        capture: self
                            .capture_refs
                            .get(&address(&captured.capture))
                            .ok_or_else(key_error)?
                            .clone(),
                        position: captured.position,
                    }))
                } else if let Expr::CastExpr(id) = node {
                    V::ProjectSQLCast(Arc::new(row::ProjectSQLCast {
                        r#ref: node_ref.clone(),
                        site: site.clone(),
                        value_type,
                        expression: id,
                        value: first(0)?,
                    }))
                } else {
                    return Err(Raised::value_error(
                        "Unsupported contextual expression variant.",
                    ));
                };
                if self.expressions.len() == max_expressions() {
                    return Err(Raised::new(TOO_LARGE, "The plan has too many expressions."));
                }
                self.expressions.push(value);
                for (position, child) in children.into_iter().enumerate() {
                    self.operands
                        .push(Arc::new(row::ProjectSQLExpressionOperand {
                            r#ref: self.refs.next(K::Operand),
                            site: site.clone(),
                            parent: node_ref.clone(),
                            position: position as i64,
                            child,
                        }));
                }
            }
            node_refs
                .get(&source_expression.raw())
                .cloned()
                .ok_or_else(key_error)
        }

        /// The ANY-reference branch of `expression` (py: lines 3176-3225).
        #[allow(clippy::too_many_arguments)]
        fn any_reference(
            &self,
            site: &row::ProjectSQLSite,
            scope: &Scope<'_>,
            node: Expr,
            node_ref: Ref,
            value_type: Arc<pietto_semantic::semantic::model::ValueType>,
            checked: &Arc<pietto_project_core::_project::existence_values::ProjectAnyReference>,
            any_bindings: &HashMap<
                usize,
                Arc<pietto_project_core::_project::existence_values::ProjectAnyValue>,
            >,
        ) -> Result<row::ProjectSQLExpression, Raised> {
            use pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue as T;
            use pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as B;
            use pietto_project_core::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts as A;
            use pietto_project_core::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 as F;
            let ast = self.ast;
            let target = checked.target();
            let mut local_use = None;
            let mut position = None;
            let mut outer_port = None;
            if let Some(T::ProjectAnyField(field)) = &target
                && let B::ProjectAnyRowBinding(binding) = &field.binding
            {
                let scope_value = any_bindings.get(&address(binding));
                let use_ = self
                    .block_uses_by_expression
                    .get(&Expr::AnyExpr(binding.expression(ast)).raw());
                let (Some(scope_value), Some(use_)) = (scope_value, use_) else {
                    return Err(Raised::value_error(
                        "ANY field lost its lexical input occurrence.",
                    ));
                };
                let Some(schema) = &scope_value.input.schema else {
                    return Err(Raised::value_error(
                        "ANY field lost its lexical input occurrence.",
                    ));
                };
                let evidence = field.evidence();
                let candidates: Vec<usize> = schema
                    .fields
                    .values()
                    .enumerate()
                    .filter(|(_, f)| Arc::ptr_eq(f, &evidence))
                    .map(|(i, _)| i)
                    .collect();
                let [candidate] = candidates.as_slice() else {
                    return Err(Raised::value_error(
                        "ANY field requires one exact producer field.",
                    ));
                };
                local_use = Some(use_.r#ref.clone());
                position = Some(*candidate as i64);
            } else {
                let key = match &target {
                    Some(T::ProjectAnyField(field)) => Some(match &field.source_field {
                        F::ProjectRowField(f) => {
                            PortKey::Stage(StageKey::ProjectRowField(f.clone()))
                        }
                        F::ProjectJoinConditionField(f) => PortKey::Match(f.clone()),
                        F::ProjectScalarEnvironmentField(f) => {
                            PortKey::Stage(StageKey::ProjectScalarEnvironmentField(f.clone()))
                        }
                    }),
                    Some(T::ProjectAnyLetValue(value)) => {
                        Some(PortKey::Stage(match &value.authority {
                            A::ProjectJoinedLetValue(joined) => {
                                StageKey::ProjectJoinedLetOccurrence(joined.occurrence.clone())
                            }
                            A::ProjectRelationLetScopeFacts(_) => {
                                StageKey::LetBinding(value.binding)
                            }
                        }))
                    }
                    None => None,
                };
                let port = key.and_then(|key| scope.port(&key)).ok_or_else(|| {
                    Raised::value_error("ANY capture requires its exact current row port.")
                })?;
                outer_port = Some(port);
            }
            let value = row::ProjectSQLAnyReference {
                r#ref: node_ref,
                site: site.clone(),
                value_type,
                expression: name_or_dotted(node)?,
                reference: checked.clone(),
                r#use: local_use,
                position,
                port: outer_port,
            };
            value.__post_init__()?;
            Ok(row::ProjectSQLExpression::ProjectSQLAnyReference(Arc::new(
                value,
            )))
        }

        /// py: line 3520 (`join_body`): the definition's JOIN chain, then its post-JOIN tail.
        pub(super) fn join_body(
            &mut self,
            definition: &Arc<ProjectSQLDefinition>,
            authority: &row::ProjectSQLJoinedRowAuthority,
        ) -> Result<
            (
                Arc<joining::ProjectSQLJoinTail>,
                Vec<(StageKey, Ref, crate::py::ProjectRowFieldOrValueType)>,
            ),
            Raised,
        > {
            use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
            use crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf as J;
            use ProjectSQLPlanRefKind as K;
            use joining::ProjectSQLJoinRows as Rows;
            use pietto_ast::ast_nodes::AuthoredJoinKind as Kind;
            use pietto_project_core::_project::project_scalar_references::ProjectScalarSourceField as Source;
            use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
            let ast = self.ast;
            let entry = &definition.entry;
            let owner = entry_owner(entry);
            let images = joining::join_images(&as_entry(entry))?;
            let mut local_joins: Vec<Arc<joining::ProjectSQLJoin>> = Vec::new();
            let field_name = |field: &F| match field {
                F::ProjectIROutputFieldOccurrence(f) => f.evidence.name.clone(),
                F::ProjectIRJoinedRowField(f) => f.evidence.name.clone(),
            };
            for (position, image) in images.iter().enumerate() {
                let join_ref = self.refs.next(K::Join);
                let mut local_symbols = Symbols::new();
                let mut input_values: Vec<Arc<joining::ProjectSQLJoinInput>> = Vec::new();
                let mut matching_ports: Vec<Arc<joining::ProjectSQLJoinPort>> = Vec::new();
                let keys = joining::condition_field_keys(image)?;
                for (ordinal, source) in image.inputs.iter().enumerate() {
                    let previous = joining::input_predecessor(source, &images[..position])?;
                    let producer = source
                        .producer
                        .as_ref()
                        .map(|p| self.definition_of(p).cloned())
                        .transpose()?;
                    let previous_join = previous
                        .as_ref()
                        .map(|p| {
                            self.joins_by_image
                                .get(&address(p))
                                .cloned()
                                .ok_or_else(key_error)
                        })
                        .transpose()?;
                    let upstream_ports: Vec<(Ref, F)> = if let Some(producer) = &producer {
                        if !Arc::ptr_eq(&source.r#use.output, &active_occurrence(&producer.entry)) {
                            return Err(Raised::value_error(
                                "External JOIN input must use its exact active producer.",
                            ));
                        }
                        producer
                            .exports
                            .iter()
                            .map(|p| {
                                (
                                    p.r#ref.clone(),
                                    F::ProjectIROutputFieldOccurrence(p.field.clone()),
                                )
                            })
                            .collect()
                    } else {
                        let previous_join = previous_join.as_ref().ok_or_else(assertion)?;
                        previous_join
                            .outputs
                            .iter()
                            .map(|p| {
                                let port = self.join_ports_by_ref.get(p).ok_or_else(key_error)?;
                                Ok((port.r#ref.clone(), port.field.clone()))
                            })
                            .collect::<Result<_, Raised>>()?
                    };
                    if upstream_ports.len() != source.source_properties.fields.len() {
                        return Err(Raised::value_error(
                            "JOIN input must preserve every current field image.",
                        ));
                    }
                    let input_ref = self.refs.next(K::JoinInput);
                    let mut local = Vec::new();
                    let input_keys = keys
                        .get(ordinal)
                        .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
                    strict_zip(&[
                        upstream_ports.len(),
                        source.source_properties.fields.len(),
                        input_keys.len(),
                    ])?;
                    for (index, ((port, field), (original, key))) in upstream_ports
                        .iter()
                        .zip(source.source_properties.fields.iter().zip(input_keys))
                        .enumerate()
                    {
                        let key = match key {
                            Some(key) => J::ProjectJoinConditionField(key.clone()),
                            None => match field {
                                F::ProjectIROutputFieldOccurrence(f) => {
                                    J::ProjectIROutputFieldOccurrence(f.clone())
                                }
                                F::ProjectIRJoinedRowField(f) => {
                                    J::ProjectIRJoinedRowField(f.clone())
                                }
                            },
                        };
                        let value = Arc::new(joining::ProjectSQLJoinPort {
                            r#ref: self.refs.next(K::JoinPort),
                            block: join_ref.clone(),
                            kind: joining::ProjectSQLJoinPortKind::Match,
                            position: index as i64,
                            input: Some(input_ref.clone()),
                            source: port.clone(),
                            original: F::ProjectIROutputFieldOccurrence(original.clone()),
                            field: field.clone(),
                            key,
                            nulling: match field {
                                F::ProjectIRJoinedRowField(f) => f.nulling_joins.clone(),
                                F::ProjectIROutputFieldOccurrence(_) => Vec::new(),
                            },
                        });
                        self.join_ports.push(value.clone());
                        local.push(value.clone());
                        matching_ports.push(value.clone());
                        self.join_ports_by_ref
                            .insert(value.r#ref.clone(), value.clone());
                        let symbol = Arc::new(ProjectSQLSymbol {
                            r#ref: self.refs.next(K::Symbol),
                            scope: join_ref.clone(),
                            namespace: ProjectSQLSymbolNamespace::FieldPort,
                            position: local_symbols.len() as i64,
                            subject: value.r#ref.clone(),
                            label: field_name(field),
                        });
                        local_symbols.insert(value.r#ref.clone(), symbol.clone());
                        self.symbols.push(symbol);
                    }
                    let bound_use = self.uses_by_image.get(&address(source));
                    let value = Arc::new(joining::ProjectSQLJoinInput {
                        r#ref: input_ref,
                        join: join_ref.clone(),
                        ordinal: ordinal as i64,
                        source: source.clone(),
                        producer: producer.as_ref().map(|p| p.r#ref.clone()),
                        predecessor: previous_join.as_ref().map(|p| p.r#ref.clone()),
                        binding_use: bound_use.map(|u| u.r#ref.clone()),
                        ports: local.iter().map(|p| p.r#ref.clone()).collect(),
                    });
                    self.join_inputs.push(value.clone());
                    input_values.push(value);
                }
                // A right input that executes a capturing let completes its capture records
                // with this JOIN's left input ports (LATERAL).
                let right = image
                    .inputs
                    .get(1)
                    .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
                for edge in self.capture_edges.clone() {
                    use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
                    if !matches!(&edge.checkpoint.read, R::ProjectIRJoinInputCorrespondence(read) if Arc::ptr_eq(read, right))
                    {
                        continue;
                    }
                    let left: Vec<_> = input_values[0]
                        .ports
                        .iter()
                        .map(|p| self.join_ports_by_ref.get(p).cloned().ok_or_else(key_error))
                        .collect::<Result<_, _>>()?;
                    let found = lateral_capture_ports(&edge, &left).ok_or_else(|| {
                        Raised::value_error("LATERAL capture lacks its left input ports.")
                    })?;
                    self.captures.push(Arc::new(ProjectSQLCapture {
                        r#ref: self.capture_refs[&address(&edge)].clone(),
                        inner: self.definition_of(&edge.capture.inner)?.r#ref.clone(),
                        outer: self.definition_of(&edge.capture.outer)?.r#ref.clone(),
                        read: py_index(&input_values, 1)?.r#ref.clone(),
                        block: join_ref.clone(),
                        ports: found,
                        edge: edge.clone(),
                    }));
                }
                let context = joining::ProjectSQLMatchContext::new(
                    join_ref.clone(),
                    matching_ports.clone(),
                    local_symbols.values().cloned().collect(),
                )?;
                let mut current_site = None;
                let mut on = None;
                let condition = &image.condition;
                if condition.expression.is_some() {
                    let clause = ast
                        .get(condition.r#use.clause)
                        .on_clause
                        .ok_or_else(assertion)?;
                    let match_site = Arc::new(row::ProjectSQLMatchSite {
                        r#ref: self.refs.next(K::ExpressionSite),
                        owner: owner.clone(),
                        block: join_ref.clone(),
                        role: row::ProjectSQLExpressionRole::Match,
                        ordinal: condition.r#use.identity.join_position,
                        occurrence: clause,
                        evidence: condition.clone(),
                        references: condition.references.clone(),
                    });
                    let site = row::ProjectSQLSite::ProjectSQLMatchSite(match_site.clone());
                    self.sites.push(site.clone());
                    on = Some(self.expression(
                        &site,
                        &Scope::Match {
                            ports: &matching_ports,
                            symbols: &local_symbols,
                            context: &context,
                        },
                    )?);
                    current_site = Some(match_site);
                }
                let mut output_ports = Vec::new();
                let fields = &image.output.row_shape.fields;
                let original_fields = &image.source.output.row_shape.fields;
                strict_zip(&[fields.len(), original_fields.len()])?;
                for (index, (field, original)) in fields.iter().zip(original_fields).enumerate() {
                    let value = Arc::new(joining::ProjectSQLJoinPort {
                        r#ref: self.refs.next(K::JoinPort),
                        block: join_ref.clone(),
                        kind: joining::ProjectSQLJoinPortKind::Output,
                        position: index as i64,
                        input: None,
                        source: py_index(&matching_ports, index as i64)?.r#ref.clone(),
                        original: F::ProjectIRJoinedRowField(original.clone()),
                        field: F::ProjectIRJoinedRowField(field.clone()),
                        key: J::ProjectIRJoinedRowField(field.clone()),
                        nulling: field.nulling_joins.clone(),
                    });
                    self.join_ports.push(value.clone());
                    output_ports.push(value.clone());
                    self.join_ports_by_ref
                        .insert(value.r#ref.clone(), value.clone());
                    let symbol = Arc::new(ProjectSQLSymbol {
                        r#ref: self.refs.next(K::Symbol),
                        scope: join_ref.clone(),
                        namespace: ProjectSQLSymbolNamespace::FieldPort,
                        position: local_symbols.len() as i64,
                        subject: value.r#ref.clone(),
                        label: field.evidence.name.clone(),
                    });
                    local_symbols.insert(value.r#ref.clone(), symbol.clone());
                    self.symbols.push(symbol);
                }
                let kind = image.source.r#use.kind(ast);
                let rows = match kind {
                    Kind::Inner => Rows::MatchedPairs,
                    Kind::Left => Rows::LeftPreserved,
                    Kind::Cross => Rows::CartesianPairs,
                    Kind::Right => Rows::RightPreserved,
                    Kind::Full => Rows::BothPreserved,
                    Kind::Semi => Rows::LeftExists,
                    Kind::Anti => Rows::LeftNotExists,
                };
                let C::ProjectIRCompletedQueryBlockOutput(completed_entry) = entry else {
                    return Err(Raised::new("AttributeError", "join_prefix"));
                };
                let properties = if completed_entry.join_prefix.is_none() {
                    image.source_properties.clone()
                } else {
                    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as O;
                    _one(
                        &completed_entry
                            .join_properties
                            .iter()
                            .filter(|p| matches!(&p.relational.output, O::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &image.output)))
                            .map(|p| p.relational.clone())
                            .collect::<Vec<_>>(),
                        "JOIN properties",
                    )?
                };
                let value = Arc::new(joining::ProjectSQLJoin {
                    r#ref: join_ref,
                    definition: definition.r#ref.clone(),
                    position: position as i64,
                    source: image.clone(),
                    kind,
                    rows,
                    inputs: (
                        py_index(&input_values, 0)?.r#ref.clone(),
                        py_index(&input_values, 1)?.r#ref.clone(),
                    ),
                    outputs: output_ports.iter().map(|p| p.r#ref.clone()).collect(),
                    // No authored JOIN matches by relationship equalities.
                    equalities: Vec::new(),
                    on,
                    site: current_site,
                    properties,
                });
                self.joins.push(value.clone());
                local_joins.push(value.clone());
                self.joins_by_image.insert(address(image), value);
            }
            let environment = &authority.binding_environment;
            let final_ = _one(
                &local_joins
                    .iter()
                    .filter(|join| {
                        Arc::ptr_eq(
                            &join.source.source.output,
                            &environment.row_source.final_output,
                        )
                    })
                    .cloned()
                    .collect::<Vec<_>>(),
                "post-JOIN output",
            )?;
            let fields = &environment.visible_fields;
            let sources = &final_.source.source.output.row_shape.fields;
            strict_zip(&[sources.len(), final_.outputs.len()])?;
            let mut images_by_source = HashMap::new();
            for (source, port) in sources.iter().zip(&final_.outputs) {
                images_by_source.insert(
                    address(source),
                    self.join_ports_by_ref
                        .get(port)
                        .ok_or_else(key_error)?
                        .clone(),
                );
            }
            let outputs: Vec<Arc<joining::ProjectSQLJoinPort>> = fields
                .iter()
                .map(|field| match &field.source_field {
                    Source::ProjectIRJoinedRowField(source) => images_by_source
                        .get(&address(source))
                        .cloned()
                        .ok_or_else(key_error),
                    _ => Err(key_error()),
                })
                .collect::<Result<_, _>>()?;
            let tail_source = joining::joined_tail(&as_entry(entry)).ok_or_else(assertion)?;
            let boundary = Arc::new(joining::ProjectSQLJoinTail {
                r#ref: self.refs.next(K::JoinTail),
                definition: definition.r#ref.clone(),
                join: final_.r#ref.clone(),
                source: tail_source,
                fields: fields.clone(),
                ports: outputs.iter().map(|p| p.r#ref.clone()).collect(),
            });
            self.join_tails.push(boundary.clone());
            strict_zip(&[fields.len(), outputs.len()])?;
            let carried = fields
                .iter()
                .zip(&outputs)
                .map(|(field, port)| {
                    (
                        StageKey::ProjectScalarEnvironmentField(field.clone()),
                        port.r#ref.clone(),
                        crate::py::ProjectRowFieldOrValueType::ValueType(field.value_type.clone()),
                    )
                })
                .collect();
            Ok((boundary, carried))
        }
    }

    /// `site.block`.
    fn site_block(site: &row::ProjectSQLSite) -> &Ref {
        use row::ProjectSQLSite as S;
        match site {
            S::ProjectSQLExpressionSite(s) => &s.block,
            S::ProjectSQLJoinedSite(s) => &s.block,
            S::ProjectSQLMatchSite(s) => &s.block,
            S::ProjectSQLAggregateSite(s) => &s.block,
            S::ProjectSQLQualifySite(s) => &s.block,
        }
    }

    /// `site.occurrence.expression` of a row or QUALIFY site (a let's value, a WHERE predicate,
    /// a selected item's expression or the QUALIFY predicate).
    fn site_occurrence_expression(ast: &Ast, site: &row::ProjectSQLSite) -> Result<Expr, Raised> {
        use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
        use row::ProjectSQLSite as S;
        let occurrence = match site {
            S::ProjectSQLExpressionSite(s) => &s.occurrence,
            S::ProjectSQLJoinedSite(s) => &s.occurrence,
            S::ProjectSQLQualifySite(s) => return Ok(ast.get(s.occurrence).expression),
            _ => return Err(assertion()),
        };
        Ok(match occurrence {
            O::LetBinding(id) => ast.get(*id).expression,
            O::WhereClause(id) => ast.get(*id).expression,
            O::SelectItem(id) => ast.get(*id).expression,
            O::OrderItem(id) => ast.get(*id).expression,
        })
    }

    /// The operator's kind when it is a logical operator kind (`operator.kind is K.X` tests).
    fn logical_kind(
        operator: &crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
    ) -> Option<pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind>
    {
        use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as O;
        use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as Q;
        match operator {
            O::ProjectIRLogicalOperatorOccurrence(o) => Some(o.kind),
            O::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
                Q::ProjectIRLogicalOperatorKind(kind) => Some(*kind),
                Q::ProjectIRQueryBlockOperatorExtensionKind(_) => None,
            },
        }
    }

    /// `id(source)` of a window source.
    fn source_id(source: &windows::Source) -> usize {
        use windows::Source as W;
        match source {
            W::ProjectModuleWindowOutputFact(s) => address(s),
            W::ProjectConcreteWindowComputation(s) => address(s),
            W::ProjectNoJoinHiddenWindowComputation(s) => address(s),
        }
    }

    /// `selected.item` of a selected window.
    fn selected_item(selected: &windows::Selected) -> NodeId {
        use windows::Selected as W;
        match selected {
            W::ProjectModuleWindowOutputFact(s) => s.item.raw(),
            W::ProjectSelectedWindowResultBinding(s) => s.item.raw(),
        }
    }

    /// `windows.analysis(source)`'s validated specification and resolved named use.
    fn analysis_specification(
        analysis: &windows::Analysis,
    ) -> (
        Arc<pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification>,
        Option<Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowUse>>,
    ) {
        use windows::Analysis as A;
        match analysis {
            A::WindowExpressionAnalysis(a) => (
                a.validated_specification.clone(),
                a.resolved_named_use.clone(),
            ),
            A::AggregateWindowAnalysis(a) => (
                a.validated_specification.clone(),
                a.resolved_named_use.clone(),
            ),
            A::WindowComputationAnalysis(a) => (
                a.validated_specification.clone(),
                a.resolved_named_use.clone(),
            ),
            A::AggregateWindowComputation(a) => (
                a.validated_specification.clone(),
                a.resolved_named_use.clone(),
            ),
        }
    }

    /// The SELECT item an aggregate occurrence belongs to (`source.item`).
    fn aggregate_item(source: &aggregation::Aggregate) -> crate::py::SelectItemOrSatisfyingClause {
        use aggregation::Aggregate as A;
        crate::py::SelectItemOrSatisfyingClause::SelectItem(match source {
            A::ProjectAggregateExpressionAnalysis(a) => a.item,
            A::ProjectJoinedAggregateOccurrence(a) => a.item,
        })
    }

    /// One row-site's evidence and references, by authority kind (the `site` closure's
    /// `evidence` and `references` arguments).
    enum RowEvidence {
        Row(
            row::ProjectSQLScalarEvidence,
            Vec<Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>>,
        ),
        Joined(
            crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155,
            Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>,
        ),
    }

    fn joined_resolutions(
        resolutions: &[pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution],
    ) -> Vec<crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29>
{
        use crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 as J;
        resolutions
            .iter()
            .map(|r| J::ProjectJoinedNamespaceReferenceResolution(r.clone()))
            .collect()
    }

    impl<'a> PlanBuild<'a> {
        /// py: line 3835 (`site`): an ordinary or joined row expression site of one block.
        fn row_site(
            &mut self,
            authority: &crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority,
            owner: &Arc<ProjectDeclarationOccurrence>,
            block: &Ref,
            role: row::ProjectSQLExpressionRole,
            index: i64,
            occurrence: crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
            evidence: RowEvidence,
        ) -> Result<row::ProjectSQLSite, Raised> {
            use crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 as J;
            use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as A;
            let r#ref = self.refs.next(ProjectSQLPlanRefKind::ExpressionSite);
            let site = match (authority, evidence) {
                (A::ProjectSQLJoinedRowAuthority(_), RowEvidence::Joined(evidence, references)) => {
                    let namespace = match &evidence {
                        J::ProjectJoinedLetValue(v) => v.namespace.clone(),
                        J::ProjectConcreteJoinedNamespaceExpression(v) => v.namespace.clone(),
                        // shortcut: a joined carry fact always keeps its namespace; None would be a broken fact.
                        J::ProjectModuleNestedCarryFact(v) => {
                            v.namespace.clone().ok_or_else(assertion)?
                        }
                    };
                    row::ProjectSQLSite::ProjectSQLJoinedSite(Arc::new(row::ProjectSQLJoinedSite {
                        r#ref,
                        owner: owner.clone(),
                        block: block.clone(),
                        role,
                        ordinal: index,
                        occurrence,
                        namespace,
                        evidence,
                        references,
                    }))
                }
                (A::ProjectSQLRowAuthority(context), RowEvidence::Row(evidence, references)) => {
                    let bindings = &context.let_scope.bindings;
                    let let_prefix = if role == row::ProjectSQLExpressionRole::Let {
                        bindings[..(index.max(0) as usize).min(bindings.len())].to_vec()
                    } else {
                        bindings.clone()
                    };
                    row::ProjectSQLSite::ProjectSQLExpressionSite(Arc::new(
                        row::ProjectSQLExpressionSite {
                            r#ref,
                            owner: owner.clone(),
                            block: block.clone(),
                            role,
                            ordinal: index,
                            occurrence,
                            input_schema: context.input_schema.clone(),
                            let_scope: context.let_scope.clone(),
                            let_prefix,
                            evidence,
                            references,
                        },
                    ))
                }
                _ => return Err(assertion()),
            };
            self.sites.push(site.clone());
            Ok(site)
        }

        /// py: lines 3758-4508: one TABLE/QUERY definition's ordered SELECT blocks.
        pub(super) fn definition_body(
            &mut self,
            definition: &Arc<ProjectSQLDefinition>,
            orderings: &crate::_project::project_sql_plan_results::OrderIndex,
        ) -> Result<(), Raised> {
            use crate::_project::project_sql_plan_results as results;
            use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
            use crate::py::ProjectRowFieldOrValueType as Evidence;
            use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as A;
            use ProjectSQLPlanRefKind as K;
            use row::{
                ProjectSQLExpressionRole as Role, ProjectSQLStageKind as Stage,
                ProjectSQLStagePortKind as PortKind,
            };
            let ast = self.ast;
            let entry = &definition.entry;
            let owner = entry_owner(entry);
            // Source, set, VALUES, table-function and UNNEST bodies have no SELECT blocks; the
            // bindings admit only known definitions.
            let Some(authored) = select_def(ast, &owner.definition) else {
                return Ok(());
            };
            let authority =
                row::row_authority(ast, self.completed, entry)?.ok_or_else(assertion)?;
            let aggregate = aggregation::authority(ast, self.completed, entry)?;
            let window_view = windows::authority(entry)?;
            let window_by_item: HashMap<NodeId, windows::Selected> = window_view
                .iter()
                .flat_map(|view| view.selected.iter())
                .map(|selected| (selected_item(selected), selected.clone()))
                .collect();
            let mut windows_by_source: HashMap<usize, Arc<windows::ProjectSQLWindow>> =
                HashMap::new();
            let mut aggregate_ref: Option<Ref> = None;
            let mut aggregate_outgoing: Vec<Arc<row::ProjectSQLStagePort>> = Vec::new();
            let mut window_outgoing: Vec<Arc<row::ProjectSQLStagePort>> = Vec::new();
            let (boundary, mut carried, input_use, original_ports, mut predecessor) =
                match &authority {
                    A::ProjectSQLJoinedRowAuthority(joined) => {
                        let (boundary, carried) = self.join_body(definition, joined)?;
                        let predecessor = boundary.join.clone();
                        (
                            crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLJoinTail(
                                boundary,
                            ),
                            carried,
                            None,
                            HashMap::new(),
                            predecessor,
                        )
                    }
                    A::ProjectSQLRowAuthority(context) => {
                        let input_use = self
                            .uses_by_owner
                            .get(&definition.r#ref)
                            .ok_or_else(key_error)?
                            .clone();
                        let boundary = self
                            .boundaries
                            .get(&definition.r#ref)
                            .ok_or_else(key_error)?
                            .clone();
                        let input_keys = row::input_keys(entry, context, &input_use.ports)?;
                        strict_zip(&[input_keys.len(), input_use.ports.len()])?;
                        let original_ports: HashMap<usize, Arc<ProjectSQLPort>> = input_keys
                            .iter()
                            .zip(&input_use.ports)
                            .map(|(key, port)| (address(key), port.clone()))
                            .collect();
                        let carried = input_keys
                            .iter()
                            .zip(&input_use.ports)
                            .map(|(key, port)| {
                                (
                                    StageKey::ProjectRowField(key.clone()),
                                    port.r#ref.clone(),
                                    Evidence::ProjectRowField(port.field.evidence.clone()),
                                )
                            })
                            .collect();
                        let predecessor = input_use.r#ref.clone();
                        (
                            crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLBoundary(
                                boundary,
                            ),
                            carried,
                            Some(input_use),
                            original_ports,
                            predecessor,
                        )
                    }
                };
            let let_count = match &authority {
                A::ProjectSQLRowAuthority(a) => a.lets.len(),
                A::ProjectSQLJoinedRowAuthority(a) => a.lets.len(),
            };
            let mut stages: Vec<(Stage, usize)> = (0..let_count).map(|i| (Stage::Let, i)).collect();
            if authored.where_clause.is_some() {
                stages.push((Stage::Where, 0));
            }
            if let Some(aggregate) = &aggregate {
                stages.push((Stage::Aggregate, 0));
                if aggregate.satisfying.is_some() {
                    stages.push((Stage::Satisfying, 0));
                }
            }
            if let Some(view) = &window_view {
                stages.push((Stage::Window, 0));
                if view.qualify.is_some() {
                    stages.push((Stage::Qualify, 0));
                }
            }
            stages.push((Stage::Projection, 0));
            for (position, (kind, ordinal)) in stages.into_iter().enumerate() {
                let block_ref = self.refs.next(K::SelectBlock);
                let mut local_symbols = Symbols::new();
                let mut local_inputs = Vec::new();
                for (key, source, evidence) in &carried {
                    local_inputs.push(self.stage_port(
                        &block_ref,
                        PortKind::Input,
                        key.clone(),
                        source.clone(),
                        evidence.clone(),
                        &mut local_symbols,
                    )?);
                }
                let mut local_ports = LocalPorts::default();
                for port in &local_inputs {
                    local_ports.insert(port.clone());
                }
                let stage_context = row::ProjectSQLStageContext::new(
                    block_ref.clone(),
                    local_inputs.clone(),
                    local_symbols.values().cloned().collect(),
                )?;
                let mut produced = None;
                let mut current_site = None;
                match kind {
                    Stage::Let => {
                        let (occurrence, evidence) = match &authority {
                            A::ProjectSQLJoinedRowAuthority(a) => {
                                let fact = &a.lets[ordinal];
                                (
                                    O::LetBinding(fact.occurrence.binding),
                                    RowEvidence::Joined(
                                        crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectJoinedLetValue(fact.clone()),
                                        joined_resolutions(&fact.resolutions),
                                    ),
                                )
                            }
                            A::ProjectSQLRowAuthority(a) => {
                                let fact = &a.lets[ordinal];
                                (
                                    O::LetBinding(fact.binding),
                                    RowEvidence::Row(
                                        row::ProjectSQLScalarEvidence::ProjectSQLOrdinaryEvidence(
                                            row::ProjectSQLOrdinaryEvidence::ProjectModuleLetBindingFact(fact.clone()),
                                        ),
                                        fact.references.clone(),
                                    ),
                                )
                            }
                        };
                        let site = self.row_site(
                            &authority,
                            &owner,
                            &block_ref,
                            Role::Let,
                            ordinal as i64,
                            occurrence,
                            evidence,
                        )?;
                        produced = Some(self.expression(
                            &site,
                            &Scope::Stage {
                                ports: &local_ports,
                                symbols: &local_symbols,
                                context: &stage_context,
                            },
                        )?);
                        current_site = Some(site);
                    }
                    Stage::Where => {
                        let clause = authored.where_clause.ok_or_else(assertion)?;
                        let evidence = match &authority {
                            A::ProjectSQLJoinedRowAuthority(a) => RowEvidence::Joined(
                                crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectConcreteJoinedNamespaceExpression(
                                    a.r#where.clone().ok_or_else(assertion)?,
                                ),
                                joined_resolutions(&a.where_references),
                            ),
                            A::ProjectSQLRowAuthority(a) => {
                                use crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression as W;
                                use row::ProjectSQLOrdinaryEvidence as E;
                                RowEvidence::Row(
                                    row::ProjectSQLScalarEvidence::ProjectSQLOrdinaryEvidence(
                                        match a.r#where.clone().ok_or_else(assertion)? {
                                            W::ProjectModuleWhereFact(f) => E::ProjectModuleWhereFact(f),
                                            W::ProjectNoJoinScalarExpression(f) => E::ProjectNoJoinScalarExpression(f),
                                        },
                                    ),
                                    a.where_references.clone(),
                                )
                            }
                        };
                        let site = self.row_site(
                            &authority,
                            &owner,
                            &block_ref,
                            Role::Where,
                            0,
                            O::WhereClause(clause),
                            evidence,
                        )?;
                        let predicate = self.expression(
                            &site,
                            &Scope::Stage {
                                ports: &local_ports,
                                symbols: &local_symbols,
                                context: &stage_context,
                            },
                        )?;
                        self.push_filter(
                            &site,
                            predicate,
                            pietto_project_core::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS.clone(),
                        )?;
                        current_site = Some(site);
                    }
                    Stage::Aggregate => {
                        let aggregate = aggregate.as_ref().ok_or_else(assertion)?;
                        let this_ref = self.refs.next(K::Aggregation);
                        aggregate_ref = Some(this_ref.clone());
                        aggregate_outgoing = Vec::new();
                        let mut local_keys = Vec::new();
                        let mut local_aggregates = Vec::new();
                        strict_zip(&[aggregate.keys.len(), aggregate.key_references.len()])?;
                        for (index, (key, references)) in aggregate
                            .keys
                            .iter()
                            .zip(&aggregate.key_references)
                            .enumerate()
                        {
                            let reference = py_index(references, 0)?;
                            let target = row::reference_key(&reference)?;
                            let input_port = target
                                .as_ref()
                                .and_then(|target| local_ports.get(target))
                                .cloned()
                                .ok_or_else(|| {
                                    Raised::value_error(
                                        "Group key is outside the exact pre-aggregate input",
                                    )
                                })?;
                            let key_ref = self.refs.next(K::GroupKey);
                            let value_type = match key {
                                aggregation::GroupKey::ProjectGroupKeyFact(k) => {
                                    Evidence::ProjectRowField(k.input_field.clone())
                                }
                                aggregation::GroupKey::ProjectComputedGroupKeyFact(k) => {
                                    Evidence::ValueType(k.value_type.clone())
                                }
                                aggregation::GroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                                    Evidence::ValueType(k.value_type.clone())
                                }
                                aggregation::GroupKey::ProjectJoinedComputedGroupKeyOccurrence(
                                    k,
                                ) => Evidence::ValueType(k.value_type.clone()),
                            };
                            let output_port = self.stage_port(
                                &block_ref,
                                PortKind::Export,
                                StageKey::ResultKey(aggregation::ResultKey::GroupKey(key.clone())),
                                key_ref.clone(),
                                value_type,
                                &mut local_symbols,
                            )?;
                            #[cfg(test)]
                            crate::_project::project_sql_plan_requirements::calls::hit(
                                "plan.aggregate_records",
                            );
                            self.group_keys
                                .push(Arc::new(aggregation::ProjectSQLGroupKey {
                                    r#ref: key_ref.clone(),
                                    aggregation: this_ref.clone(),
                                    position: index as i64,
                                    source: key.clone(),
                                    reference,
                                    input: input_port.r#ref.clone(),
                                    result: output_port.r#ref.clone(),
                                }));
                            local_keys.push(key_ref);
                            aggregate_outgoing.push(output_port);
                        }
                        let mut aggregate_site_ordinal = 0;
                        strict_zip(&[
                            aggregate.aggregates.len(),
                            aggregate.argument_references.len(),
                        ])?;
                        for (index, (source, references)) in aggregate
                            .aggregates
                            .iter()
                            .zip(&aggregate.argument_references)
                            .enumerate()
                        {
                            let call = aggregation::aggregate_call(ast, source);
                            let mut arguments = Vec::new();
                            let mut order_by = Vec::new();
                            let argument_count = aggregation::arguments(ast, source)?.len();
                            let mut reference_position = 0;
                            for (child_position, child) in
                                authored_children(ast, source)?.into_iter().enumerate()
                            {
                                let evidence =
                                    aggregation::argument_evidence(source).ok_or_else(assertion)?;
                                let normalized_child = _aggregate_child(
                                    ast,
                                    call,
                                    child,
                                    &argument_scalar_evidence(&evidence),
                                )?;
                                let leaves: Vec<Expr> =
                                    row::scalar_nodes(ast, normalized_child, &[], &|_| false)?
                                        .into_iter()
                                        .filter(|node| {
                                            matches!(
                                                node,
                                                Expr::NameExpr(_) | Expr::DottedNameExpr(_)
                                            )
                                        })
                                        .collect();
                                let end = (reference_position + leaves.len()).min(references.len());
                                let child_references =
                                    &references[reference_position.min(end)..end];
                                let mut drift = child_references.len() != leaves.len();
                                if !drift {
                                    for (reference, leaf) in child_references.iter().zip(&leaves) {
                                        if row::reference_expression(ast, reference)?.raw()
                                            != leaf.raw()
                                        {
                                            drift = true;
                                            break;
                                        }
                                    }
                                }
                                if drift {
                                    return Err(Raised::value_error(
                                        "Aggregate child references drift.",
                                    ));
                                }
                                reference_position += leaves.len();
                                let site = Arc::new(aggregation::ProjectSQLAggregateSite {
                                    r#ref: self.refs.next(K::ExpressionSite),
                                    owner: owner.clone(),
                                    block: block_ref.clone(),
                                    role: Role::AggregateArgument,
                                    ordinal: aggregate_site_ordinal,
                                    occurrence: aggregate_item(source),
                                    expression: normalized_child,
                                    aggregation: this_ref.clone(),
                                    authority: aggregate.clone(),
                                    evidence: match evidence {
                                        crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53::ProjectAggregateExpressionAnalysis(v) => aggregation::Evidence::ProjectAggregateExpressionAnalysis(v),
                                        crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53::ProjectConcreteJoinedNamespaceExpression(v) => aggregation::Evidence::ProjectConcreteJoinedNamespaceExpression(v),
                                    },
                                    references: child_references.to_vec(),
                                });
                                let site = row::ProjectSQLSite::ProjectSQLAggregateSite(site);
                                self.sites.push(site.clone());
                                aggregate_site_ordinal += 1;
                                let child_ref = self.expression(
                                    &site,
                                    &Scope::Stage {
                                        ports: &local_ports,
                                        symbols: &local_symbols,
                                        context: &stage_context,
                                    },
                                )?;
                                if child_position < argument_count {
                                    arguments.push(child_ref);
                                } else {
                                    order_by.push(child_ref);
                                }
                                current_site = Some(site);
                            }
                            if reference_position != references.len() {
                                return Err(Raised::value_error(
                                    "Aggregate references have no authored child.",
                                ));
                            }
                            let value_ref = self.refs.next(K::Aggregate);
                            let value_type = aggregation::result_type(source);
                            let result_key = match aggregation::aggregate_key(ast, source) {
                                crate::py::SelectItemOrCallExpr::SelectItem(item) => {
                                    aggregation::ResultKey::SelectItem(item)
                                }
                                crate::py::SelectItemOrCallExpr::CallExpr(call) => {
                                    aggregation::ResultKey::CallExpr(call)
                                }
                            };
                            let output_port = self.stage_port(
                                &block_ref,
                                PortKind::Export,
                                StageKey::ResultKey(result_key),
                                value_ref.clone(),
                                Evidence::ValueType(value_type.clone()),
                                &mut local_symbols,
                            )?;
                            #[cfg(test)]
                            crate::_project::project_sql_plan_requirements::calls::hit(
                                "plan.aggregate_records",
                            );
                            self.aggregate_values.push(Arc::new(
                                aggregation::ProjectSQLAggregate {
                                    r#ref: value_ref.clone(),
                                    aggregation: this_ref.clone(),
                                    position: index as i64,
                                    source: source.clone(),
                                    arguments,
                                    order_by,
                                    result: output_port.r#ref.clone(),
                                    value_type,
                                },
                            ));
                            local_aggregates.push(value_ref);
                            aggregate_outgoing.push(output_port);
                        }
                        #[cfg(test)]
                        crate::_project::project_sql_plan_requirements::calls::hit(
                            "plan.aggregate_records",
                        );
                        let (sets, empty_input) =
                            aggregation::sets_and_empty_input(ast, authored.group_by_clause);
                        self.aggregate_stages
                            .push(Arc::new(aggregation::ProjectSQLAggregation {
                                r#ref: this_ref.clone(),
                                block: block_ref.clone(),
                                definition: definition.r#ref.clone(),
                                authority: aggregate.clone(),
                                mode: aggregate.mode,
                                keys: local_keys,
                                aggregates: local_aggregates,
                                inputs: local_inputs.iter().map(|p| p.r#ref.clone()).collect(),
                                results: aggregate_outgoing
                                    .iter()
                                    .map(|p| p.r#ref.clone())
                                    .collect(),
                                empty_input,
                                sets,
                            }));
                        for source in &aggregate.risks {
                            #[cfg(test)]
                            crate::_project::project_sql_plan_requirements::calls::hit(
                                "plan.aggregate_records",
                            );
                            self.aggregate_risks.push(Arc::new(
                                aggregation::ProjectSQLAggregateRisk {
                                    r#ref: self.refs.next(K::AggregateRisk),
                                    aggregation: this_ref.clone(),
                                    source: source.clone(),
                                },
                            ));
                        }
                    }
                    Stage::Satisfying => {
                        let aggregate = aggregate.as_ref().ok_or_else(assertion)?;
                        let (Some(satisfying), Some(this_ref), Some(clause)) = (
                            &aggregate.satisfying,
                            &aggregate_ref,
                            authored.satisfying_clause,
                        ) else {
                            return Err(assertion());
                        };
                        use crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo as Sat;
                        let site = row::ProjectSQLSite::ProjectSQLAggregateSite(Arc::new(
                            aggregation::ProjectSQLAggregateSite {
                                r#ref: self.refs.next(K::ExpressionSite),
                                owner: owner.clone(),
                                block: block_ref.clone(),
                                role: Role::Satisfying,
                                ordinal: 0,
                                occurrence:
                                    crate::py::SelectItemOrSatisfyingClause::SatisfyingClause(
                                        clause,
                                    ),
                                expression: ast.get(clause).expression,
                                aggregation: this_ref.clone(),
                                authority: aggregate.clone(),
                                evidence: match satisfying {
                                    Sat::ProjectJoinedSatisfyingAnalysis(v) => {
                                        aggregation::Evidence::ProjectJoinedSatisfyingAnalysis(
                                            v.clone(),
                                        )
                                    }
                                    Sat::SatisfyingResultPredicateInfo(v) => {
                                        aggregation::Evidence::SatisfyingResultPredicateInfo(
                                            v.clone(),
                                        )
                                    }
                                },
                                references: aggregate.satisfying_references.clone(),
                            },
                        ));
                        self.sites.push(site.clone());
                        let predicate = self.expression(
                            &site,
                            &Scope::Stage {
                                ports: &local_ports,
                                symbols: &local_symbols,
                                context: &stage_context,
                            },
                        )?;
                        self.push_filter(
                            &site,
                            predicate,
                            aggregation::satisfying_effects(aggregate),
                        )?;
                        current_site = Some(site);
                    }
                    Stage::Window => {
                        let view = window_view.as_ref().ok_or_else(assertion)?;
                        window_outgoing = Vec::new();
                        for port in &local_inputs {
                            window_outgoing.push(self.stage_port(
                                &block_ref,
                                PortKind::Export,
                                port.key.clone(),
                                port.r#ref.clone(),
                                port.type_evidence.clone(),
                                &mut local_symbols,
                            )?);
                        }
                        let selected_sources: HashMap<usize, windows::Selected> = view
                            .selected
                            .iter()
                            .map(|item| (source_id(&windows::selected_source(item)), item.clone()))
                            .collect();
                        for (index, source) in windows::sources(view).into_iter().enumerate() {
                            let value = self.window(
                                definition,
                                entry,
                                &block_ref,
                                index,
                                source,
                                view,
                                aggregate.as_deref(),
                                &local_ports,
                                &local_inputs,
                                &selected_sources,
                                &mut local_symbols,
                            )?;
                            window_outgoing.push(value.1);
                            windows_by_source.insert(source_id(&value.0.source), value.0);
                        }
                    }
                    Stage::Qualify => {
                        let view = window_view.as_ref().ok_or_else(assertion)?;
                        let (Some(qualify), Some(clause)) =
                            (&view.qualify, authored.qualify_clause)
                        else {
                            return Err(assertion());
                        };
                        let r#ref = self.refs.next(K::ExpressionSite);
                        let site = row::ProjectSQLSite::ProjectSQLQualifySite(Arc::new(
                            windows::ProjectSQLQualifySite {
                                r#ref,
                                owner: owner.clone(),
                                block: block_ref.clone(),
                                role: Role::Qualify,
                                ordinal: 0,
                                occurrence: clause,
                                evidence: qualify.clone(),
                                aggregate: aggregate.clone(),
                                references: windows::qualifier_references(ast, qualify)?,
                            },
                        ));
                        self.sites.push(site.clone());
                        let predicate = self.expression(
                            &site,
                            &Scope::Stage {
                                ports: &local_ports,
                                symbols: &local_symbols,
                                context: &stage_context,
                            },
                        )?;
                        let filter_ref = self.refs.next(K::Filter);
                        self.filters.push(Arc::new(row::ProjectSQLFilter {
                            r#ref: filter_ref,
                            site: filter_site(&site)?,
                            predicate,
                            retention_effects: windows::qualify_effects(qualify)?,
                        }));
                        current_site = Some(site);
                    }
                    Stage::Projection => {
                        let mut aggregate_position = 0;
                        let selections = match &authority {
                            A::ProjectSQLRowAuthority(a) => &a.selections,
                            A::ProjectSQLJoinedRowAuthority(a) => &a.selections,
                        };
                        strict_zip(&[selections.len(), definition.exports.len()])?;
                        for (index, (semantic, export)) in
                            selections.iter().zip(&definition.exports).enumerate()
                        {
                            if let Some(selected_window) = window_by_item.get(&semantic.item.raw())
                            {
                                let source = windows::selected_source(selected_window);
                                let value = windows_by_source
                                    .get(&source_id(&source))
                                    .ok_or_else(key_error)?
                                    .clone();
                                let input_port = local_ports
                                    .get(&StageKey::Source(source))
                                    .ok_or_else(key_error)?
                                    .clone();
                                self.window_projections.push(Arc::new(
                                    windows::ProjectSQLWindowProjection {
                                        r#ref: self.refs.next(K::WindowProjection),
                                        window: value.r#ref.clone(),
                                        block: block_ref.clone(),
                                        semantic: semantic.clone(),
                                        source: selected_window.clone(),
                                        input: input_port.r#ref.clone(),
                                        export: export.r#ref.clone(),
                                    },
                                ));
                            } else if matches!(
                                ast.get(semantic.item).expression,
                                Expr::CollectRelationExpr(_)
                            ) {
                                // PIE-S2803 admits a Collect read in ungrouped SELECTs only.
                                if aggregate.is_some() {
                                    return Err(Raised::value_error(
                                        "A Collect read is no grouped value.",
                                    ));
                                }
                                let value = self.collect(
                                    definition,
                                    &block_ref,
                                    semantic,
                                    export,
                                    &stage_context,
                                )?;
                                self.collects.push(value);
                            } else if let Some(aggregate) = &aggregate {
                                let this_ref = aggregate_ref.clone().ok_or_else(assertion)?;
                                let source = py_index(&aggregate.outputs, aggregate_position)?;
                                let key = py_index(&aggregate.output_keys, aggregate_position)?;
                                aggregate_position += 1;
                                if let Some(composition) = aggregation::composition_fact(&source) {
                                    let site = row::ProjectSQLSite::ProjectSQLAggregateSite(Arc::new(aggregation::ProjectSQLAggregateSite {
                                        r#ref: self.refs.next(K::ExpressionSite),
                                        owner: owner.clone(),
                                        block: block_ref.clone(),
                                        role: Role::Select,
                                        ordinal: index as i64,
                                        occurrence: crate::py::SelectItemOrSatisfyingClause::SelectItem(semantic.item),
                                        expression: composition.expression,
                                        aggregation: this_ref.clone(),
                                        authority: aggregate.clone(),
                                        evidence: aggregation::Evidence::ProjectAggregateCompositionResultFact(composition.clone()),
                                        references: aggregation::composition_references(ast, &composition)
                                            .into_iter()
                                            .map(Reference::Expression)
                                            .collect(),
                                    }));
                                    self.sites.push(site.clone());
                                    let root_expression = self.expression(
                                        &site,
                                        &Scope::Stage {
                                            ports: &local_ports,
                                            symbols: &local_symbols,
                                            context: &stage_context,
                                        },
                                    )?;
                                    self.push_projection(
                                        &block_ref,
                                        input_use.as_ref(),
                                        None,
                                        export,
                                        semantic,
                                        root_expression,
                                        &site,
                                    )?;
                                    current_site = Some(site);
                                    continue;
                                }
                                let key = StageKey::ResultKey(key);
                                let input_port = match local_ports.get(&key) {
                                    Some(port)
                                        if Arc::ptr_eq(
                                            &stage_context.lookup(&port.r#ref)?,
                                            port,
                                        ) =>
                                    {
                                        port.clone()
                                    }
                                    _ => {
                                        return Err(Raised::value_error(
                                            "Aggregate projection lost its exact result port",
                                        ));
                                    }
                                };
                                #[cfg(test)]
                                crate::_project::project_sql_plan_requirements::calls::hit(
                                    "plan.aggregate_records",
                                );
                                self.aggregate_projections.push(Arc::new(
                                    aggregation::ProjectSQLAggregateProjection {
                                        r#ref: self.refs.next(K::AggregateProjection),
                                        block: block_ref.clone(),
                                        aggregation: this_ref,
                                        semantic: semantic.clone(),
                                        source,
                                        input: input_port.r#ref.clone(),
                                        export: export.r#ref.clone(),
                                    },
                                ));
                            } else {
                                let (evidence, direct) = match &authority {
                                    A::ProjectSQLRowAuthority(a) => {
                                        use crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26 as V;
                                        use row::{
                                            ProjectSQLOrdinaryEvidence as Ord,
                                            ProjectSQLScalarEvidence as E,
                                        };
                                        let references = a
                                            .selected_references
                                            .get(index)
                                            .ok_or_else(|| {
                                                Raised::new(
                                                    "IndexError",
                                                    "tuple index out of range",
                                                )
                                            })?
                                            .clone();
                                        let evidence = match a
                                            .selected_evidence
                                            .get(index)
                                            .ok_or_else(|| {
                                                Raised::new(
                                                    "IndexError",
                                                    "tuple index out of range",
                                                )
                                            })? {
                                            Some(V::ProjectModuleSelectExpressionFact(f)) => {
                                                E::ProjectSQLOrdinaryEvidence(
                                                    Ord::ProjectModuleSelectExpressionFact(
                                                        f.clone(),
                                                    ),
                                                )
                                            }
                                            Some(V::ProjectNoJoinScalarExpression(f)) => {
                                                E::ProjectSQLOrdinaryEvidence(
                                                    Ord::ProjectNoJoinScalarExpression(f.clone()),
                                                )
                                            }
                                            Some(V::ProjectModuleNestedCarryFact(f)) => {
                                                E::ProjectModuleNestedCarryFact(f.clone())
                                            }
                                            // shortcut: a retained ordinary SELECT always has its checked evidence.
                                            None => {
                                                return Err(Raised::new(
                                                    "AttributeError",
                                                    "'NoneType' object has no attribute 'expression'",
                                                ));
                                            }
                                        };
                                        let direct = match (
                                            ast.get(semantic.item).expression,
                                            references.as_slice(),
                                        ) {
                                            (
                                                Expr::NameExpr(_) | Expr::DottedNameExpr(_),
                                                [reference],
                                            ) => reference
                                                .input_field
                                                .as_ref()
                                                .and_then(|field| {
                                                    original_ports.get(&address(field))
                                                })
                                                .cloned(),
                                            _ => None,
                                        };
                                        (RowEvidence::Row(evidence, references), direct)
                                    }
                                    A::ProjectSQLJoinedRowAuthority(a) => {
                                        use crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f as V;
                                        use crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 as J;
                                        let references = a
                                            .selected_references
                                            .get(index)
                                            .ok_or_else(|| {
                                                Raised::new(
                                                    "IndexError",
                                                    "tuple index out of range",
                                                )
                                            })?
                                            .clone();
                                        let evidence = match a
                                            .selected_evidence
                                            .get(index)
                                            .ok_or_else(|| {
                                                Raised::new(
                                                    "IndexError",
                                                    "tuple index out of range",
                                                )
                                            })? {
                                            Some(V::ProjectConcreteJoinedNamespaceExpression(
                                                v,
                                            )) => J::ProjectConcreteJoinedNamespaceExpression(
                                                v.clone(),
                                            ),
                                            Some(V::ProjectModuleNestedCarryFact(v)) => {
                                                J::ProjectModuleNestedCarryFact(v.clone())
                                            }
                                            // shortcut: a retained joined SELECT always has its checked evidence.
                                            None => {
                                                return Err(Raised::new(
                                                    "AttributeError",
                                                    "'NoneType' object has no attribute 'namespace'",
                                                ));
                                            }
                                        };
                                        (RowEvidence::Joined(evidence, references), None)
                                    }
                                };
                                let site = self.row_site(
                                    &authority,
                                    &owner,
                                    &block_ref,
                                    Role::Select,
                                    index as i64,
                                    O::SelectItem(semantic.item),
                                    evidence,
                                )?;
                                let root_expression = self.expression(
                                    &site,
                                    &Scope::Stage {
                                        ports: &local_ports,
                                        symbols: &local_symbols,
                                        context: &stage_context,
                                    },
                                )?;
                                self.push_projection(
                                    &block_ref,
                                    input_use.as_ref(),
                                    direct.as_ref(),
                                    export,
                                    semantic,
                                    root_expression,
                                    &site,
                                )?;
                                current_site = Some(site);
                            }
                        }
                        for (index, item, evidence) in
                            results::projected_keys(ast, entry, orderings)?
                        {
                            let site = self.row_site(
                                &authority,
                                &owner,
                                &block_ref,
                                Role::Order,
                                index as i64,
                                O::OrderItem(item.item),
                                match evidence {
                                    results::KeyEvidence::Row(evidence, references) => {
                                        RowEvidence::Row(evidence, references)
                                    }
                                    results::KeyEvidence::Joined(evidence) => RowEvidence::Joined(
                                        crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectConcreteJoinedNamespaceExpression(evidence.clone()),
                                        joined_resolutions(&evidence.resolutions),
                                    ),
                                },
                            )?;
                            self.expression(
                                &site,
                                &Scope::Stage {
                                    ports: &local_ports,
                                    symbols: &local_symbols,
                                    context: &stage_context,
                                },
                            )?;
                        }
                    }
                }
                let exports = if kind == Stage::Projection {
                    definition.exports.iter().map(|p| p.r#ref.clone()).collect()
                } else {
                    let mut outgoing = match kind {
                        Stage::Aggregate => aggregate_outgoing.clone(),
                        Stage::Window => window_outgoing.clone(),
                        _ => {
                            let mut outgoing = Vec::new();
                            for p in &local_inputs {
                                outgoing.push(self.stage_port(
                                    &block_ref,
                                    PortKind::Export,
                                    p.key.clone(),
                                    p.r#ref.clone(),
                                    p.type_evidence.clone(),
                                    &mut local_symbols,
                                )?);
                            }
                            outgoing
                        }
                    };
                    if kind == Stage::Let {
                        let (Some(produced), Some(current_site)) = (&produced, &current_site)
                        else {
                            return Err(assertion());
                        };
                        let (key, value_type) = match &authority {
                            A::ProjectSQLJoinedRowAuthority(a) => {
                                let fact = &a.lets[ordinal];
                                (
                                    StageKey::ProjectJoinedLetOccurrence(fact.occurrence.clone()),
                                    fact.value_type.clone(),
                                )
                            }
                            A::ProjectSQLRowAuthority(a) => {
                                let fact = &a.lets[ordinal];
                                (
                                    StageKey::LetBinding(fact.binding),
                                    fact.value_type.clone().ok_or_else(assertion)?,
                                )
                            }
                        };
                        let port = self.stage_port(
                            &block_ref,
                            PortKind::Export,
                            key,
                            produced.clone(),
                            Evidence::ValueType(value_type),
                            &mut local_symbols,
                        )?;
                        outgoing.push(port.clone());
                        let site = match current_site {
                            row::ProjectSQLSite::ProjectSQLExpressionSite(s) => crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite::ProjectSQLExpressionSite(s.clone()),
                            row::ProjectSQLSite::ProjectSQLJoinedSite(s) => crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite::ProjectSQLJoinedSite(s.clone()),
                            _ => return Err(assertion()),
                        };
                        self.lets.push(Arc::new(row::ProjectSQLLetValue {
                            r#ref: self.refs.next(K::LetValue),
                            site,
                            expression: produced.clone(),
                            port: port.r#ref.clone(),
                        }));
                    }
                    carried = outgoing
                        .iter()
                        .map(|p| (p.key.clone(), p.r#ref.clone(), p.type_evidence.clone()))
                        .collect();
                    outgoing.iter().map(|p| p.r#ref.clone()).collect()
                };
                use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as L;
                let operators = _operators(&as_entry(entry))
                    .into_iter()
                    .filter(|operator| {
                        let logical = logical_kind(operator);
                        (position == 0 && logical == Some(L::RelationInput))
                            || (kind == Stage::Where && logical == Some(L::RowFilter))
                            || (kind == Stage::Aggregate && logical == Some(L::GroupAggregate))
                            || (kind == Stage::Satisfying && logical == Some(L::ResultFilter))
                            || (kind == Stage::Window
                                && operator_kind(operator) == "window_evaluation")
                            || (kind == Stage::Qualify && operator_kind(operator) == "qualify")
                            || (kind == Stage::Projection && logical == Some(L::FinalProjection))
                    })
                    .collect();
                self.blocks.push(Arc::new(ProjectSQLSelectBlock {
                    r#ref: block_ref.clone(),
                    definition: definition.r#ref.clone(),
                    position: position as i64,
                    kind,
                    predecessor: predecessor.clone(),
                    inputs: local_inputs.iter().map(|p| p.r#ref.clone()).collect(),
                    exports,
                    selected: entry.clone(),
                    operators,
                    boundary: boundary.clone(),
                }));
                predecessor = block_ref;
            }
            Ok(())
        }

        /// `filters.append(ProjectSQLFilter(ref=ref(K.FILTER), ...))` after its predicate.
        fn push_filter(
            &mut self,
            site: &row::ProjectSQLSite,
            predicate: Ref,
            retention_effects: Vec<Arc<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>>,
        ) -> Result<(), Raised> {
            let r#ref = self.refs.next(ProjectSQLPlanRefKind::Filter);
            self.filters.push(Arc::new(row::ProjectSQLFilter {
                r#ref,
                site: filter_site(site)?,
                predicate,
                retention_effects,
            }));
            Ok(())
        }

        /// `projections.append(ProjectSQLProjection(ref=ref(K.PROJECTION), ...))`.
        #[allow(clippy::too_many_arguments)]
        fn push_projection(
            &mut self,
            block: &Ref,
            input_use: Option<&Arc<ProjectSQLInputUse>>,
            direct: Option<&Arc<ProjectSQLPort>>,
            export: &Arc<ProjectSQLPort>,
            semantic: &Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
            expression: Ref,
            site: &row::ProjectSQLSite,
        ) -> Result<(), Raised> {
            use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as P;
            let site = match site {
                row::ProjectSQLSite::ProjectSQLExpressionSite(s) => {
                    P::ProjectSQLExpressionSite(s.clone())
                }
                row::ProjectSQLSite::ProjectSQLJoinedSite(s) => P::ProjectSQLJoinedSite(s.clone()),
                row::ProjectSQLSite::ProjectSQLAggregateSite(s) => {
                    P::ProjectSQLAggregateSite(s.clone())
                }
                _ => return Err(assertion()),
            };
            let symbol = direct
                .map(|d| {
                    self.binding_symbols
                        .get(&d.r#ref)
                        .cloned()
                        .ok_or_else(key_error)
                })
                .transpose()?;
            self.projections.push(Arc::new(ProjectSQLProjection {
                r#ref: self.refs.next(ProjectSQLPlanRefKind::Projection),
                block: block.clone(),
                input_use: input_use.map(|u| u.r#ref.clone()),
                source_port: direct.and_then(|d| d.producer_port.clone()),
                input_port: direct.map(|d| d.r#ref.clone()),
                export: export.r#ref.clone(),
                semantic: semantic.clone(),
                symbol,
                expression,
                site,
            }));
            Ok(())
        }

        /// py: lines 4105-4229: one window of a WINDOW block (its uses, arguments, policy and
        /// result port).
        #[allow(clippy::too_many_arguments)]
        fn window(
            &mut self,
            definition: &Arc<ProjectSQLDefinition>,
            entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
            block_ref: &Ref,
            index: usize,
            source: windows::Source,
            view: &windows::ProjectSQLWindowAuthority,
            aggregate: Option<&aggregation::ProjectSQLAggregationAuthority>,
            local_ports: &LocalPorts,
            local_inputs: &[Arc<row::ProjectSQLStagePort>],
            selected_sources: &HashMap<usize, windows::Selected>,
            local_symbols: &mut Symbols,
        ) -> Result<
            (
                Arc<windows::ProjectSQLWindow>,
                Arc<row::ProjectSQLStagePort>,
            ),
            Raised,
        > {
            use crate::py::WindowInputBindingOrProjectJoinedWindowInputBinding as Binding;
            use ProjectSQLPlanRefKind as K;
            use pietto_project_core::_project::window_semantics::WindowDependencyRole;
            use pietto_project_core::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as Target;
            use windows::InputUse as U;
            let ast = self.ast;
            let window_ref = self.refs.next(K::Window);
            let window_context = windows::input_context(ast, &source)?;
            let mut uses: Vec<Arc<windows::ProjectSQLWindowUse>> = Vec::new();
            for original in windows::input_uses(ast, &source)? {
                let key = windows::input_target(ast, &source, &original, aggregate)?;
                let port = match &key {
                    None => None,
                    Some(key) => Some(local_ports.get(key).cloned().ok_or_else(|| {
                        Raised::value_error("Window input is outside its pre-window stage")
                    })?),
                };
                let (binding, role, position, role_position, expression) = match &original {
                    U::ProjectWindowDependencyOccurrence(o) => {
                        let binding = if o.role == WindowDependencyRole::RelationInput {
                            None
                        } else {
                            let Target::ProjectJoinedWindowInputBinding(target) = &o.target else {
                                return Err(assertion());
                            };
                            Some(Binding::ProjectJoinedWindowInputBinding(target.clone()))
                        };
                        (
                            binding,
                            o.role,
                            o.global_ordinal,
                            o.role_ordinal,
                            Some(o.expression),
                        )
                    }
                    U::WindowDependencyOccurrence(o) => (
                        o.binding.clone().map(Binding::WindowInputBinding),
                        o.role,
                        o.global_ordinal,
                        o.role_ordinal,
                        o.expression,
                    ),
                    U::ProjectNoJoinHiddenWindowInputUse(o) => (
                        o.binding.clone().map(Binding::WindowInputBinding),
                        o.role,
                        o.global_ordinal,
                        o.role_ordinal,
                        Some(o.expression),
                    ),
                };
                let expression = expression.ok_or_else(assertion)?;
                let r#ref = self.refs.next(K::WindowUse);
                let value = Arc::new(windows::ProjectSQLWindowUse {
                    r#ref,
                    window: window_ref.clone(),
                    value_type: windows::use_type(&source, &original)?,
                    source: original,
                    role,
                    position,
                    role_position,
                    expression,
                    input: port.map(|p| p.r#ref.clone()),
                    binding,
                });
                self.window_uses.push(value.clone());
                uses.push(value);
            }
            let effective = windows::effective(&source)?;
            let mut arguments = Vec::new();
            for (argument_position, &argument) in ast
                .get(ast.get(effective).call)
                .arguments
                .iter()
                .enumerate()
            {
                let matching: Vec<_> = uses
                    .iter()
                    .filter(|u| u.expression.raw() == argument.raw())
                    .cloned()
                    .collect();
                let parameter = match argument {
                    Expr::ParameterRefExpr(read) => {
                        Some(row::read_parameter(ast, &self.query_parameters, read)?)
                    }
                    _ => None,
                };
                let r#ref = self.refs.next(K::WindowArgument);
                let value = Arc::new(windows::ProjectSQLWindowArgument {
                    r#ref,
                    window: window_ref.clone(),
                    position: argument_position as i64,
                    role: windows::argument_role(ast, &source, argument_position as i64)?,
                    expression: argument,
                    value_type: windows::argument_type(&source, argument_position as i64)?,
                    r#use: if matching.is_empty() {
                        None
                    } else {
                        Some(_one(&matching, "window argument input")?.r#ref.clone())
                    },
                    parameter,
                });
                arguments.push(value.r#ref.clone());
                self.window_arguments.push(value);
            }
            let components = windows::components(&source)?;
            let (ir_operator, ir_policy, ir_effect) = windows::ir_evidence(&source, entry)?;
            let policy_ref = self.refs.next(K::WindowPolicy);
            let (specification, named_use) = analysis_specification(&windows::analysis(&source)?);
            let mut frame_parameters = Vec::new();
            for offset in windows::frame_offsets(ast, &specification) {
                frame_parameters.extend(row::ProjectSQLCountRead::of(
                    ast,
                    &self.query_parameters,
                    &policy_ref,
                    &entry_owner(entry),
                    offset,
                )?);
            }
            let policy = Arc::new(windows::ProjectSQLWindowPolicy {
                r#ref: policy_ref,
                window: window_ref.clone(),
                specification,
                partitions: components.partitions.clone(),
                orders: components.orders.clone(),
                modifiers: components.modifiers.clone(),
                named_use,
                namespace: view.named.clone(),
                ranking: components.ranking,
                distribution: components.distribution,
                bucket_count: components.bucket_count.clone(),
                navigation: components.navigation.clone(),
                frame_value: components.frame_value.clone(),
                ir_operator,
                ir_policy,
                ir_effect,
                frame_parameters,
            });
            self.window_policies.push(policy.clone());
            let result_type = windows::result_type(&source)?;
            let result_port = self.stage_port(
                block_ref,
                row::ProjectSQLStagePortKind::Export,
                StageKey::Source(source.clone()),
                window_ref.clone(),
                crate::py::ProjectRowFieldOrValueType::ValueType(result_type.clone()),
                local_symbols,
            )?;
            let value = Arc::new(windows::ProjectSQLWindow {
                r#ref: window_ref,
                block: block_ref.clone(),
                definition: definition.r#ref.clone(),
                position: index as i64,
                selected: selected_sources.get(&source_id(&source)).cloned(),
                authored: windows::authored(&source)?,
                effective,
                function: Arc::new(ast.get(effective).identity.clone()),
                context: window_context,
                inputs: local_inputs.iter().map(|p| p.r#ref.clone()).collect(),
                uses: uses.iter().map(|u| u.r#ref.clone()).collect(),
                arguments,
                result: result_port.r#ref.clone(),
                value_type: result_type,
                policy: policy.r#ref.clone(),
                source,
            });
            self.window_values.push(value.clone());
            Ok((value, result_port))
        }
    }

    /// A filter's site (`ProjectSQLFilter.site`): every site kind but a JOIN ON site.
    fn filter_site(
        site: &row::ProjectSQLSite,
    ) -> Result<crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2, Raised> {
        use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as F;
        use row::ProjectSQLSite as S;
        Ok(match site {
            S::ProjectSQLExpressionSite(s) => F::ProjectSQLExpressionSite(s.clone()),
            S::ProjectSQLJoinedSite(s) => F::ProjectSQLJoinedSite(s.clone()),
            S::ProjectSQLAggregateSite(s) => F::ProjectSQLAggregateSite(s.clone()),
            S::ProjectSQLQualifySite(s) => F::ProjectSQLQualifySite(s.clone()),
            S::ProjectSQLMatchSite(_) => return Err(assertion()),
        })
    }

    /// `id(entry)` of a concrete entry (the shared object its variant holds).
    fn concrete_id(
        entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    ) -> usize {
        use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
        match entry {
            C::ProjectIRReusedEffectiveOutput(e) => address(e),
            C::ProjectIRReboundExistingOutput(e) => address(e),
            C::ProjectIRCompletedQueryBlockOutput(e) => address(e),
            C::ProjectIRCompletedSetOperationOutput(e) => address(e),
            C::ProjectIRCompletedValuesOutput(e) => address(e),
        }
    }

    impl PlanBuild<'_> {
        /// py: line 4509 (`retained_join`).
        fn retained_join(
            &self,
            boundary: &Arc<
                pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin,
            >,
        ) -> Result<Arc<joining::ProjectSQLJoin>, Raised> {
            // `j.source.source is boundary` never holds: a semantic JOIN is no composed image.
            _one(
                &self
                    .joins
                    .iter()
                    .filter(|j| Arc::ptr_eq(&j.source, boundary))
                    .cloned()
                    .collect::<Vec<_>>(),
                "retained matching boundary",
            )
        }

        /// py: lines 4517-4584: every applicable single-match obligation with its proof tree
        /// (pre-order, children in authored order).
        pub(super) fn obligations(
            &mut self,
            analysis_bundle: &Arc<
                pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle,
            >,
        ) -> Result<(), Raised> {
            use ProjectSQLPlanRefKind as K;
            let root = analysis_bundle.root();
            for retained in &root.requirements {
                let Some(owner_entry) = &retained.owner_entry else {
                    continue;
                };
                let Some(definition) = self
                    .definitions_by_owner
                    .get(&address(&owner_entry.owner()))
                    .cloned()
                else {
                    continue;
                };
                if owner_entry.concrete().map(|c| concrete_id(&c))
                    != Some(concrete_id(&definition.entry))
                {
                    return Err(Raised::value_error(
                        "Applicable obligation lost its exact owner entry.",
                    ));
                }
                let obligation_ref = self.refs.next(K::SingleMatch);
                let boundaries_for_request = retained
                    .boundaries
                    .iter()
                    .map(|boundary| self.retained_join(boundary))
                    .collect::<Result<Vec<_>, _>>()?;
                type Node = (
                    Vec<usize>,
                    Option<Vec<usize>>,
                    Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage>,
                );
                let mut proof_nodes: Vec<Node> = Vec::new();
                let mut pending: Vec<Node> = retained
                    .proofs
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, source)| (vec![i], None, source.clone()))
                    .collect();
                while let Some((path, parent_path, source)) = pending.pop() {
                    for (i, child) in source.children.iter().enumerate().rev() {
                        let mut child_path = path.clone();
                        child_path.push(i);
                        pending.push((child_path, Some(path.clone()), child.clone()));
                    }
                    proof_nodes.push((path, parent_path, source));
                }
                let mut proof_refs: HashMap<Vec<usize>, Ref> = HashMap::new();
                for (path, _, _) in &proof_nodes {
                    let r#ref = self.refs.next(K::SingleMatchProof);
                    proof_refs.insert(path.clone(), r#ref);
                }
                for (path, parent_path, source) in &proof_nodes {
                    let joins = source
                        .boundaries
                        .iter()
                        .map(|boundary| Ok(self.retained_join(boundary)?.r#ref.clone()))
                        .collect::<Result<_, Raised>>()?;
                    let producers = source
                        .producers
                        .iter()
                        .map(|producer| {
                            Ok(self
                                .definitions_by_owner
                                .get(&address(&producer.owner()))
                                .ok_or_else(key_error)?
                                .r#ref
                                .clone())
                        })
                        .collect::<Result<_, Raised>>()?;
                    let children = (0..source.children.len())
                        .map(|i| {
                            let mut child_path = path.clone();
                            child_path.push(i);
                            proof_refs[&child_path].clone()
                        })
                        .collect();
                    self.proof_images
                        .push(Arc::new(joining::ProjectSQLSingleMatchProof {
                            r#ref: proof_refs[path].clone(),
                            obligation: obligation_ref.clone(),
                            parent: parent_path.as_ref().map(|p| proof_refs[p].clone()),
                            source: source.clone(),
                            joins,
                            producers,
                            children,
                        }));
                }
                let assessment = &retained.assessment;
                self.obligations
                    .push(Arc::new(joining::ProjectSQLSingleMatch {
                        r#ref: obligation_ref,
                        source: retained.clone(),
                        request: assessment.request.clone(),
                        assessment: assessment.clone(),
                        joins: boundaries_for_request
                            .iter()
                            .map(|j| j.r#ref.clone())
                            .collect(),
                        input_pairs: boundaries_for_request
                            .iter()
                            .map(|j| j.inputs.clone())
                            .collect(),
                        proofs: (0..retained.proofs.len())
                            .map(|i| proof_refs[&vec![i]].clone())
                            .collect(),
                        diagnostic: assessment.diagnostic.clone(),
                        downstream_enforcement_required: assessment.downstream_enforcement_required,
                    }));
            }
            Ok(())
        }
    }

    /// `owner.definition.from_clause` of a TABLE/QUERY owner (`cast(TableDef | QueryDef, ...)`).
    fn from_clause(
        ast: &Ast,
        owner: &ProjectDeclarationOccurrence,
    ) -> Result<ProjectSQLCause, Raised> {
        use pietto_project_core::py::TableDefOrQueryDef as R;
        match windows::relation_definition(&owner.definition) {
            Some(R::TableDef(id)) => Ok(ProjectSQLCause::FromClause(ast.get(id).from_clause)),
            Some(R::QueryDef(id)) => Ok(ProjectSQLCause::FromClause(ast.get(id).from_clause)),
            None => Err(Raised::new("AttributeError", "from_clause")),
        }
    }

    /// `site.occurrence` as an origin cause.
    fn site_cause(site: &row::ProjectSQLSite) -> ProjectSQLCause {
        use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
        use crate::py::SelectItemOrSatisfyingClause as A;
        use row::ProjectSQLSite as S;
        let row_occurrence = |occurrence: &O| match occurrence {
            O::LetBinding(id) => ProjectSQLCause::LetBinding(*id),
            O::WhereClause(id) => ProjectSQLCause::WhereClause(*id),
            O::SelectItem(id) => ProjectSQLCause::SelectItem(*id),
            O::OrderItem(id) => ProjectSQLCause::OrderItem(*id),
        };
        match site {
            S::ProjectSQLExpressionSite(s) => row_occurrence(&s.occurrence),
            S::ProjectSQLJoinedSite(s) => row_occurrence(&s.occurrence),
            S::ProjectSQLMatchSite(s) => ProjectSQLCause::JoinOnClause(s.occurrence),
            S::ProjectSQLAggregateSite(s) => match s.occurrence {
                A::SelectItem(id) => ProjectSQLCause::SelectItem(id),
                A::SatisfyingClause(id) => ProjectSQLCause::SatisfyingClause(id),
            },
            S::ProjectSQLQualifySite(s) => ProjectSQLCause::QualifyClause(s.occurrence),
        }
    }

    /// A filter's site as the site union.
    fn filter_row_site(
        site: &crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
    ) -> row::ProjectSQLSite {
        use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as F;
        use row::ProjectSQLSite as S;
        match site {
            F::ProjectSQLExpressionSite(s) => S::ProjectSQLExpressionSite(s.clone()),
            F::ProjectSQLJoinedSite(s) => S::ProjectSQLJoinedSite(s.clone()),
            F::ProjectSQLAggregateSite(s) => S::ProjectSQLAggregateSite(s.clone()),
            F::ProjectSQLQualifySite(s) => S::ProjectSQLQualifySite(s.clone()),
        }
    }

    /// A stage port's type evidence as origin evidence.
    fn type_evidence(evidence: &crate::py::ProjectRowFieldOrValueType) -> ProjectSQLOriginEvidence {
        use crate::py::ProjectRowFieldOrValueType as T;
        match evidence {
            T::ProjectRowField(field) => ProjectSQLOriginEvidence::ProjectRowField(field.clone()),
            T::ValueType(value) => ProjectSQLOriginEvidence::ValueType(value.clone()),
        }
    }

    impl PlanBuild<'_> {
        /// py: line 4592 (`origin`): one origin record, indexed by its subject.
        #[allow(clippy::too_many_arguments)]
        fn origin(
            &mut self,
            subject: &Ref,
            role: ProjectSQLOriginRole,
            provenance: ProjectSQLOriginProvenance,
            owner: &Arc<ProjectDeclarationOccurrence>,
            cause: ProjectSQLCause,
            evidence: ProjectSQLOriginEvidence,
            antecedents: Vec<Ref>,
        ) -> Ref {
            let r#ref = self.refs.origin(
                crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(
                    subject.clone(),
                ),
                role,
                provenance,
                owner,
                cause,
                evidence,
                antecedents,
            );
            self.origin_by_subject
                .insert(subject.clone(), r#ref.clone());
            r#ref
        }

        /// `origin_by_subject[subject]`.
        fn origin_of(&self, subject: &Ref) -> Result<Ref, Raised> {
            self.origin_by_subject
                .get(subject)
                .cloned()
                .ok_or_else(key_error)
        }

        /// One witness origin and its demand origin (the witness loops' shared tail).
        #[allow(clippy::too_many_arguments)]
        fn witness_origins(
            &mut self,
            subject: &Ref,
            role: ProjectSQLOriginRole,
            provenance: ProjectSQLOriginProvenance,
            owner: &Arc<ProjectDeclarationOccurrence>,
            cause: ProjectSQLCause,
            evidence: ProjectSQLOriginEvidence,
            antecedents: Vec<Ref>,
        ) -> (Ref, Ref) {
            let original = self.origin(
                subject,
                role,
                provenance,
                owner,
                cause.clone(),
                evidence.clone(),
                antecedents,
            );
            let demand_ref = self.refs.next(ProjectSQLPlanRefKind::Demand);
            let demand_origin = self.origin(
                &demand_ref,
                ProjectSQLOriginRole::Demand,
                provenance,
                owner,
                cause,
                evidence,
                vec![original],
            );
            (demand_ref, demand_origin)
        }

        /// py: lines 4585-5149: origins and demands of every record the definition loop and
        /// the obligations built.
        pub(super) fn origins(&mut self) -> Result<(), Raised> {
            use ProjectSQLOriginEvidence as E;
            use ProjectSQLOriginProvenance as P;
            use ProjectSQLOriginRole as R;
            use ProjectSQLPlanRefKind as K;
            let ast = self.ast;
            let block_by_ref: HashMap<Ref, Arc<ProjectSQLSelectBlock>> = self
                .blocks
                .iter()
                .map(|b| (b.r#ref.clone(), b.clone()))
                .collect();
            let expression_by_ref: HashMap<Ref, row::ProjectSQLExpression> = self
                .expressions
                .iter()
                .map(|e| (e.r#ref().clone(), e.clone()))
                .collect();
            let port_by_ref: HashMap<Ref, Arc<row::ProjectSQLStagePort>> = self
                .ports
                .iter()
                .map(|p| (p.r#ref.clone(), p.clone()))
                .collect();
            let export_by_ref: HashMap<Ref, Arc<ProjectSQLPort>> = self
                .bindings
                .all_exports
                .iter()
                .map(|p| (p.r#ref.clone(), p.clone()))
                .collect();
            let join_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoin>> = self
                .joins
                .iter()
                .map(|j| (j.r#ref.clone(), j.clone()))
                .collect();
            let block_of = |r: &Ref| block_by_ref.get(r).cloned().ok_or_else(key_error);
            let selected_owner = |b: &Arc<ProjectSQLSelectBlock>| entry_owner(&b.selected);
            let export_of = |r: &Ref| export_by_ref.get(r).cloned().ok_or_else(key_error);
            let expression_of = |r: &Ref| expression_by_ref.get(r).cloned().ok_or_else(key_error);
            let join_of = |r: &Ref| join_by_ref.get(r).cloned().ok_or_else(key_error);

            for block in self.blocks.clone() {
                let owner = selected_owner(&block);
                let mut antecedents = vec![block.predecessor.clone()];
                if let crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLJoinTail(tail) =
                    &block.boundary
                {
                    antecedents.push(tail.r#ref.clone());
                }
                self.origin(
                    &block.r#ref,
                    R::SelectBlock,
                    P::GeneratedStructure,
                    &owner,
                    ProjectSQLCause::definition(&owner.definition)?,
                    E::ProjectIRQueryBlockEntry(as_entry(&block.selected)),
                    antecedents,
                );
            }
            for port in self.ports.clone() {
                let owner = selected_owner(&block_of(&port.block)?);
                let cause = match &port.key {
                    StageKey::ProjectJoinedLetOccurrence(occurrence) => {
                        ProjectSQLCause::LetBinding(occurrence.binding)
                    }
                    StageKey::LetBinding(binding) => ProjectSQLCause::LetBinding(*binding),
                    _ => from_clause(ast, &owner)?,
                };
                self.origin(
                    &port.r#ref,
                    R::StagePort,
                    P::Value,
                    &owner,
                    cause,
                    type_evidence(&port.type_evidence),
                    vec![port.source.clone()],
                );
            }
            for site in self.sites.clone() {
                let antecedents = match &site {
                    row::ProjectSQLSite::ProjectSQLMatchSite(s) => {
                        let join = join_of(&s.block)?;
                        vec![join.inputs.0.clone(), join.inputs.1.clone()]
                    }
                    _ => vec![site_block(&site).clone()],
                };
                self.origin(
                    site.r#ref(),
                    R::ExpressionSite,
                    P::TypeProof,
                    site.owner(),
                    site_cause(&site),
                    E::ProjectSQLScalarEvidence(site.evidence()),
                    antecedents,
                );
            }
            for value in self.expressions.clone() {
                use row::ProjectSQLExpression as V;
                let dependencies = match &value {
                    V::ProjectSQLAnyReference(v) => match (&v.r#use, &v.port) {
                        (Some(u), _) => vec![u.clone()],
                        (None, Some(p)) => vec![p.clone()],
                        (None, None) => Vec::new(),
                    },
                    V::ProjectSQLReference(v) => vec![v.port.clone()],
                    V::ProjectSQLJoinedReference(v) => vec![v.port.clone()],
                    V::ProjectSQLMatchReference(v) => vec![v.port.clone()],
                    V::ProjectSQLResultReference(v) => vec![v.port.clone()],
                    V::ProjectSQLWindowReference(v) => vec![v.port.clone()],
                    V::ProjectSQLAny(v) => vec![v.r#use.clone()],
                    V::ProjectSQLRelationExists(v) => vec![v.r#use.clone()],
                    V::ProjectSQLRelationScalar(v) => vec![v.r#use.clone()],
                    V::ProjectSQLRelationMembership(v) => vec![v.r#use.clone()],
                    V::ProjectSQLCapturedField(v) => vec![v.capture.clone()],
                    _ => Vec::new(),
                };
                let site = value.site();
                let mut antecedents = vec![site.r#ref().clone()];
                antecedents.extend(dependencies);
                self.origin(
                    value.r#ref(),
                    R::Expression,
                    P::Value,
                    site.owner(),
                    ProjectSQLCause::Expression(value.expression()),
                    E::ValueType(value.value_type().clone()),
                    antecedents,
                );
            }
            if self.captures.len() != self.capture_edges.len() {
                return Err(Raised::value_error(
                    "Every imaged capture needs its single outer read.",
                ));
            }
            let mut captures = self.captures.clone();
            captures.sort_by_key(|item| item.r#ref.position);
            for capture in captures {
                let capture_use = capture.r#use();
                let mut antecedents = vec![capture.read.clone()];
                antecedents.extend(capture.ports.iter().cloned());
                self.origin(
                    &capture.r#ref,
                    R::Capture,
                    P::GeneratedStructure,
                    &capture_use.inner,
                    ProjectSQLCause::CaptureClause(capture_use.clause(ast)),
                    E::ProjectCaptureUse(capture_use.clone()),
                    antecedents,
                );
            }
            for operand in self.operands.clone() {
                let parent = expression_of(&operand.parent)?;
                let child = expression_of(&operand.child)?;
                self.origin(
                    &operand.r#ref,
                    R::Operand,
                    P::Value,
                    operand.site.owner(),
                    ProjectSQLCause::Expression(parent.expression()),
                    E::ValueType(child.value_type().clone()),
                    vec![operand.parent.clone(), operand.child.clone()],
                );
            }
            for value in self.lets.clone() {
                use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as L;
                let site = match &value.site {
                    L::ProjectSQLExpressionSite(s) => {
                        row::ProjectSQLSite::ProjectSQLExpressionSite(s.clone())
                    }
                    L::ProjectSQLJoinedSite(s) => {
                        row::ProjectSQLSite::ProjectSQLJoinedSite(s.clone())
                    }
                };
                self.origin(
                    &value.r#ref,
                    R::LetValue,
                    P::Value,
                    site.owner(),
                    site_cause(&site),
                    E::ProjectSQLScalarEvidence(site.evidence()),
                    vec![value.expression.clone(), value.port.clone()],
                );
            }
            for item in self.filters.clone() {
                let site = filter_row_site(&item.site);
                self.origin(
                    &item.r#ref,
                    R::Filter,
                    P::Membership,
                    site.owner(),
                    site_cause(&site),
                    E::ProjectSQLScalarEvidence(site.evidence()),
                    vec![site_block(&site).clone(), item.predicate.clone()],
                );
            }
            for projection in self.projections.clone() {
                use crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as Q;
                let owner = match &projection.site {
                    Q::ProjectSQLExpressionSite(s) => s.owner.clone(),
                    Q::ProjectSQLJoinedSite(s) => s.owner.clone(),
                    Q::ProjectSQLAggregateSite(s) => s.owner.clone(),
                };
                let item = ProjectSQLCause::SelectItem(projection.semantic.item);
                self.origin(
                    &projection.r#ref,
                    R::Projection,
                    P::Value,
                    &owner,
                    item.clone(),
                    E::ProjectModuleSelectFact(projection.semantic.clone()),
                    vec![projection.expression.clone()],
                );
                let export = export_of(&projection.export)?;
                self.origin(
                    &export.r#ref,
                    R::Export,
                    P::Value,
                    &owner,
                    item,
                    E::ProjectIROutputFieldOccurrence(export.field.clone()),
                    vec![projection.r#ref.clone()],
                );
            }
            let first_symbol = self.bindings.symbols.len();
            let new_symbols = self.symbols[first_symbol.min(self.symbols.len())..].to_vec();
            for symbol in new_symbols {
                let Some(port) = port_by_ref.get(&symbol.subject) else {
                    continue;
                };
                let owner = selected_owner(&block_of(&port.block)?);
                self.origin(
                    &symbol.r#ref,
                    R::Symbol,
                    P::GeneratedStructure,
                    &owner,
                    ProjectSQLCause::definition(&owner.definition)?,
                    type_evidence(&port.type_evidence),
                    vec![port.r#ref.clone()],
                );
            }

            let mut children_by_parent: HashMap<
                Ref,
                Vec<Arc<pietto_semantic::semantic::model::ValueType>>,
            > = self
                .expressions
                .iter()
                .map(|e| (e.r#ref().clone(), Vec::new()))
                .collect();
            for operand in &self.operands {
                let child = expression_of(&operand.child)?.value_type().clone();
                children_by_parent
                    .get_mut(&operand.parent)
                    .ok_or_else(key_error)?
                    .push(child);
            }
            for value in self.expressions.clone() {
                let demand_ref = self.refs.next(K::Demand);
                let site = value.site();
                let antecedent = self.origin_of(value.r#ref())?;
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    P::TypeProof,
                    site.owner(),
                    ProjectSQLCause::Expression(value.expression()),
                    E::ValueType(value.value_type().clone()),
                    vec![antecedent],
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLExpressionDemand(Arc::new(
                        row::ProjectSQLExpressionDemand {
                            r#ref: demand_ref,
                            subject: value.r#ref().clone(),
                            site,
                            expression: value.expression(),
                            value_type: value.value_type().clone(),
                            operand_types: children_by_parent[value.r#ref()].clone(),
                            origin: demand_origin,
                        },
                    )));
            }
            for port in self.ports.clone() {
                let owner = selected_owner(&block_of(&port.block)?);
                let demand_ref = self.refs.next(K::Demand);
                let antecedent = self.origin_of(&port.r#ref)?;
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    P::TypeProof,
                    &owner,
                    ProjectSQLCause::definition(&owner.definition)?,
                    type_evidence(&port.type_evidence),
                    vec![antecedent],
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLStageValueDemand(Arc::new(
                        row::ProjectSQLStageValueDemand {
                            r#ref: demand_ref,
                            subject: port.r#ref.clone(),
                            block: port.block.clone(),
                            type_evidence: port.type_evidence.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
            for item in self.filters.clone() {
                let value_type = expression_of(&item.predicate)?.value_type().clone();
                let site = filter_row_site(&item.site);
                let demand_ref = self.refs.next(K::Demand);
                let antecedent = self.origin_of(&item.r#ref)?;
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    P::Membership,
                    site.owner(),
                    site_cause(&site),
                    E::ProjectSQLScalarEvidence(site.evidence()),
                    vec![antecedent],
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLFilterDemand(Arc::new(
                        row::ProjectSQLFilterDemand {
                            r#ref: demand_ref,
                            subject: item.r#ref.clone(),
                            site: item.site.clone(),
                            value_type,
                            retention_effects: item.retention_effects.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
            for block in self.blocks.clone() {
                let owner = selected_owner(&block);
                let demand_ref = self.refs.next(K::Demand);
                let antecedent = self.origin_of(&block.r#ref)?;
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    P::GeneratedStructure,
                    &owner,
                    ProjectSQLCause::definition(&owner.definition)?,
                    E::ProjectIRQueryBlockEntry(as_entry(&block.selected)),
                    vec![antecedent],
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLScopeDemand(Arc::new(
                        row::ProjectSQLScopeDemand {
                            r#ref: demand_ref,
                            subject: block.r#ref.clone(),
                            predecessor: block.predecessor.clone(),
                            inputs: block.inputs.clone(),
                            exports: block.exports.clone(),
                            origin: demand_origin,
                        },
                    )));
            }
            self.join_origins(&join_by_ref)?;
            self.aggregate_origins(&block_by_ref, &export_by_ref)?;
            self.window_origins(&block_by_ref, &export_by_ref)?;
            Ok(())
        }

        /// py: lines 4855-4970: JOIN witnesses (joins, inputs, ports, tails, obligations,
        /// proofs), their demands, then the JOIN port symbols.
        fn join_origins(
            &mut self,
            join_by_ref: &HashMap<Ref, Arc<joining::ProjectSQLJoin>>,
        ) -> Result<(), Raised> {
            use ProjectSQLOriginProvenance as P;
            use ProjectSQLOriginRole as R;
            use joining::{ProjectSQLJoinDemandKind as D, ProjectSQLJoinWitness as W};
            let ast = self.ast;
            let join_of = |r: &Ref| join_by_ref.get(r).cloned().ok_or_else(key_error);
            let obligation_by_ref: HashMap<Ref, Arc<joining::ProjectSQLSingleMatch>> = self
                .obligations
                .iter()
                .map(|o| (o.r#ref.clone(), o.clone()))
                .collect();
            let join_owner = |join: &joining::ProjectSQLJoin| {
                let r#use = &join.source.condition.r#use;
                (
                    r#use.owner.clone(),
                    ProjectSQLCause::JoinClause(r#use.clause),
                )
            };
            let mut witnesses: Vec<W> = Vec::new();
            witnesses.extend(self.joins.iter().cloned().map(W::ProjectSQLJoin));
            witnesses.extend(self.join_inputs.iter().cloned().map(W::ProjectSQLJoinInput));
            witnesses.extend(self.join_ports.iter().cloned().map(W::ProjectSQLJoinPort));
            witnesses.extend(self.join_tails.iter().cloned().map(W::ProjectSQLJoinTail));
            witnesses.extend(
                self.obligations
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLSingleMatch),
            );
            witnesses.extend(
                self.proof_images
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLSingleMatchProof),
            );
            for witness in witnesses {
                let (subject, kind, role, provenance, (owner, cause), antecedents) = match &witness
                {
                    W::ProjectSQLJoin(w) => {
                        let mut antecedents = vec![w.inputs.0.clone(), w.inputs.1.clone()];
                        antecedents.extend(w.equalities.iter().cloned());
                        antecedents.extend(w.on.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::JoinRows,
                            R::Join,
                            P::Membership,
                            join_owner(w),
                            antecedents,
                        )
                    }
                    W::ProjectSQLJoinInput(w) => {
                        let join = join_of(&w.join)?;
                        let antecedent = w
                            .producer
                            .clone()
                            .or_else(|| w.predecessor.clone())
                            .ok_or_else(assertion)?;
                        (
                            w.r#ref.clone(),
                            D::MatchInput,
                            R::JoinInput,
                            P::Membership,
                            join_owner(&join),
                            vec![antecedent],
                        )
                    }
                    W::ProjectSQLJoinPort(w) => {
                        let matching = w.kind == joining::ProjectSQLJoinPortKind::Match;
                        let join = join_of(&w.block)?;
                        let antecedents = if matching {
                            vec![w.source.clone(), w.input.clone().ok_or_else(assertion)?]
                        } else {
                            vec![w.source.clone(), w.block.clone()]
                        };
                        (
                            w.r#ref.clone(),
                            if matching {
                                D::MatchField
                            } else {
                                D::OutputField
                            },
                            R::JoinPort,
                            if matching { P::Membership } else { P::Value },
                            join_owner(&join),
                            antecedents,
                        )
                    }
                    W::ProjectSQLJoinTail(w) => {
                        let owner = join_of(&w.join)?.source.condition.r#use.owner.clone();
                        let cause = ProjectSQLCause::definition(&owner.definition)?;
                        let mut antecedents = vec![w.join.clone()];
                        antecedents.extend(w.ports.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::PostMatchScope,
                            R::JoinTail,
                            P::GeneratedStructure,
                            (owner, cause),
                            antecedents,
                        )
                    }
                    W::ProjectSQLSingleMatch(w) => {
                        let mut antecedents = w.joins.clone();
                        antecedents.extend(w.proofs.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::SingleMatch,
                            R::SingleMatch,
                            P::TypeProof,
                            (
                                w.request.owner.clone(),
                                ProjectSQLCause::JoinClause(w.request.r#use.clause),
                            ),
                            antecedents,
                        )
                    }
                    W::ProjectSQLSingleMatchProof(w) => {
                        let obligation = obligation_by_ref
                            .get(&w.obligation)
                            .cloned()
                            .ok_or_else(key_error)?;
                        let mut antecedents = w.joins.clone();
                        antecedents.extend(w.producers.iter().cloned());
                        antecedents.extend(w.children.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::ProofContext,
                            R::SingleMatchProof,
                            P::TypeProof,
                            (
                                obligation.request.owner.clone(),
                                ProjectSQLCause::JoinClause(obligation.request.r#use.clause),
                            ),
                            antecedents,
                        )
                    }
                    W::ProjectSQLRelationshipMatch(_) => return Err(assertion()),
                };
                let evidence = ProjectSQLOriginEvidence::ProjectSQLJoinWitness(witness.clone());
                let (demand_ref, demand_origin) = self.witness_origins(
                    &subject,
                    role,
                    provenance,
                    &owner,
                    cause,
                    evidence,
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLJoinDemand(Arc::new(
                        joining::ProjectSQLJoinDemand {
                            r#ref: demand_ref,
                            subject,
                            kind,
                            witness,
                            origin: demand_origin,
                        },
                    )));
            }
            let first_symbol = self.bindings.symbols.len();
            let new_symbols = self.symbols[first_symbol.min(self.symbols.len())..].to_vec();
            for symbol in new_symbols {
                let Some(port) = self.join_ports_by_ref.get(&symbol.subject).cloned() else {
                    continue;
                };
                let join = join_of(&port.block)?;
                let (owner, cause) = join_owner(&join);
                self.origin(
                    &symbol.r#ref,
                    R::Symbol,
                    P::GeneratedStructure,
                    &owner,
                    cause,
                    ProjectSQLOriginEvidence::ProjectSQLJoinWitness(W::ProjectSQLJoinPort(
                        port.clone(),
                    )),
                    vec![port.r#ref.clone()],
                );
            }
            let _ = ast;
            Ok(())
        }

        /// py: lines 4972-5062: aggregation witnesses and their demands (and the exports their
        /// result projections feed).
        fn aggregate_origins(
            &mut self,
            block_by_ref: &HashMap<Ref, Arc<ProjectSQLSelectBlock>>,
            export_by_ref: &HashMap<Ref, Arc<ProjectSQLPort>>,
        ) -> Result<(), Raised> {
            use ProjectSQLOriginProvenance as P;
            use ProjectSQLOriginRole as R;
            use aggregation::{ProjectSQLAggregateDemandKind as D, Witness as W};
            let aggregate_by_ref: HashMap<Ref, Arc<aggregation::ProjectSQLAggregation>> = self
                .aggregate_stages
                .iter()
                .map(|a| (a.r#ref.clone(), a.clone()))
                .collect();
            let mut witnesses: Vec<W> = Vec::new();
            witnesses.extend(
                self.aggregate_stages
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLAggregation),
            );
            witnesses.extend(self.group_keys.iter().cloned().map(W::ProjectSQLGroupKey));
            witnesses.extend(
                self.aggregate_values
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLAggregate),
            );
            witnesses.extend(
                self.aggregate_projections
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLAggregateProjection),
            );
            witnesses.extend(
                self.aggregate_risks
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLAggregateRisk),
            );
            for witness in witnesses {
                let stage = match &witness {
                    W::ProjectSQLAggregation(w) => w.clone(),
                    W::ProjectSQLGroupKey(w) => aggregate_by_ref
                        .get(&w.aggregation)
                        .cloned()
                        .ok_or_else(key_error)?,
                    W::ProjectSQLAggregate(w) => aggregate_by_ref
                        .get(&w.aggregation)
                        .cloned()
                        .ok_or_else(key_error)?,
                    W::ProjectSQLAggregateProjection(w) => aggregate_by_ref
                        .get(&w.aggregation)
                        .cloned()
                        .ok_or_else(key_error)?,
                    W::ProjectSQLAggregateRisk(w) => aggregate_by_ref
                        .get(&w.aggregation)
                        .cloned()
                        .ok_or_else(key_error)?,
                };
                let block = block_by_ref
                    .get(&stage.block)
                    .cloned()
                    .ok_or_else(key_error)?;
                let owner = entry_owner(&block.selected);
                let (subject, kind, role, provenance, cause, antecedents) = match &witness {
                    W::ProjectSQLAggregation(w) => (
                        w.r#ref.clone(),
                        D::GroupingAndEmptyInput,
                        R::Aggregation,
                        P::Membership,
                        ProjectSQLCause::definition(&owner.definition)?,
                        vec![w.block.clone()],
                    ),
                    W::ProjectSQLGroupKey(w) => (
                        w.r#ref.clone(),
                        D::GroupComparison,
                        R::GroupKey,
                        P::Value,
                        ProjectSQLCause::GroupByItem(group_key_item(&w.source)),
                        vec![w.aggregation.clone(), w.input.clone()],
                    ),
                    W::ProjectSQLAggregate(w) => {
                        let mut antecedents = vec![w.aggregation.clone()];
                        antecedents.extend(w.arguments.iter().cloned());
                        antecedents.extend(w.order_by.iter().cloned());
                        let crate::py::SelectItemOrSatisfyingClause::SelectItem(item) =
                            aggregate_item(&w.source)
                        else {
                            return Err(assertion());
                        };
                        (
                            w.r#ref.clone(),
                            D::AggregateOperation,
                            R::Aggregate,
                            P::Value,
                            ProjectSQLCause::SelectItem(item),
                            antecedents,
                        )
                    }
                    W::ProjectSQLAggregateProjection(w) => (
                        w.r#ref.clone(),
                        D::ResultProjection,
                        R::AggregateProjection,
                        P::Value,
                        ProjectSQLCause::SelectItem(w.semantic.item),
                        vec![w.aggregation.clone(), w.input.clone()],
                    ),
                    W::ProjectSQLAggregateRisk(w) => (
                        w.r#ref.clone(),
                        D::RetainedRisk,
                        R::AggregateRisk,
                        P::TypeProof,
                        ProjectSQLCause::definition(&owner.definition)?,
                        vec![w.aggregation.clone()],
                    ),
                };
                let evidence = ProjectSQLOriginEvidence::Witness6(witness.clone());
                let (demand_ref, demand_origin) = self.witness_origins(
                    &subject,
                    role,
                    provenance,
                    &owner,
                    cause,
                    evidence,
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLAggregateDemand(Arc::new(
                        aggregation::ProjectSQLAggregateDemand {
                            r#ref: demand_ref,
                            kind,
                            witness: witness.clone(),
                            subject: subject.clone(),
                            origin: demand_origin,
                        },
                    )));
                if let W::ProjectSQLAggregateProjection(w) = &witness {
                    let export = export_by_ref
                        .get(&w.export)
                        .cloned()
                        .ok_or_else(key_error)?;
                    self.origin(
                        &export.r#ref,
                        R::Export,
                        P::Value,
                        &owner,
                        ProjectSQLCause::SelectItem(w.semantic.item),
                        ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(
                            export.field.clone(),
                        ),
                        vec![w.r#ref.clone()],
                    );
                }
            }
            Ok(())
        }

        /// py: lines 5064-5149: window witnesses and their demands (and the exports their
        /// projections feed).
        fn window_origins(
            &mut self,
            block_by_ref: &HashMap<Ref, Arc<ProjectSQLSelectBlock>>,
            export_by_ref: &HashMap<Ref, Arc<ProjectSQLPort>>,
        ) -> Result<(), Raised> {
            use ProjectSQLOriginProvenance as P;
            use ProjectSQLOriginRole as R;
            use pietto_ast::ast_nodes::Expr;
            use windows::{ProjectSQLWindowDemandKind as D, Witness as W};
            let window_by_ref: HashMap<Ref, Arc<windows::ProjectSQLWindow>> = self
                .window_values
                .iter()
                .map(|w| (w.r#ref.clone(), w.clone()))
                .collect();
            let mut witnesses: Vec<W> = Vec::new();
            witnesses.extend(self.window_values.iter().cloned().map(W::ProjectSQLWindow));
            witnesses.extend(self.window_uses.iter().cloned().map(W::ProjectSQLWindowUse));
            witnesses.extend(
                self.window_arguments
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLWindowArgument),
            );
            witnesses.extend(
                self.window_policies
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLWindowPolicy),
            );
            witnesses.extend(
                self.window_projections
                    .iter()
                    .cloned()
                    .map(W::ProjectSQLWindowProjection),
            );
            for witness in witnesses {
                let window = |r: &Ref| window_by_ref.get(r).cloned().ok_or_else(key_error);
                let value = match &witness {
                    W::ProjectSQLWindow(w) => w.clone(),
                    W::ProjectSQLWindowUse(w) => window(&w.window)?,
                    W::ProjectSQLWindowArgument(w) => window(&w.window)?,
                    W::ProjectSQLWindowPolicy(w) => window(&w.window)?,
                    W::ProjectSQLWindowProjection(w) => window(&w.window)?,
                };
                let owner = entry_owner(
                    &block_by_ref
                        .get(&value.block)
                        .ok_or_else(key_error)?
                        .selected,
                );
                let (subject, kind, role, provenance, cause, antecedents) = match &witness {
                    W::ProjectSQLWindow(w) => {
                        let mut antecedents = vec![w.block.clone()];
                        antecedents.extend(w.inputs.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::InputBagAndResult,
                            R::Window,
                            P::Membership,
                            ProjectSQLCause::Expression(Expr::WindowExpr(w.authored)),
                            antecedents,
                        )
                    }
                    W::ProjectSQLWindowUse(w) => {
                        let mut antecedents = vec![w.window.clone()];
                        antecedents.extend(w.input.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::InputUse,
                            R::WindowUse,
                            P::Value,
                            ProjectSQLCause::Expression(w.expression),
                            antecedents,
                        )
                    }
                    W::ProjectSQLWindowArgument(w) => {
                        let mut antecedents = vec![w.window.clone()];
                        antecedents.extend(w.r#use.iter().cloned());
                        (
                            w.r#ref.clone(),
                            D::Argument,
                            R::WindowArgument,
                            P::Value,
                            ProjectSQLCause::Expression(w.expression),
                            antecedents,
                        )
                    }
                    W::ProjectSQLWindowPolicy(w) => (
                        w.r#ref.clone(),
                        D::Policy,
                        R::WindowPolicy,
                        P::TypeProof,
                        ProjectSQLCause::Expression(Expr::WindowExpr(value.authored)),
                        vec![w.window.clone()],
                    ),
                    W::ProjectSQLWindowProjection(w) => (
                        w.r#ref.clone(),
                        D::Projection,
                        R::WindowProjection,
                        P::Value,
                        ProjectSQLCause::SelectItem(w.semantic.item),
                        vec![w.window.clone(), w.input.clone()],
                    ),
                };
                let evidence = ProjectSQLOriginEvidence::Witness5(witness.clone());
                let (demand_ref, demand_origin) = self.witness_origins(
                    &subject,
                    role,
                    provenance,
                    &owner,
                    cause,
                    evidence,
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLWindowDemand(Arc::new(
                        windows::ProjectSQLWindowDemand {
                            r#ref: demand_ref,
                            subject: subject.clone(),
                            kind,
                            witness: witness.clone(),
                            origin: demand_origin,
                        },
                    )));
                if let W::ProjectSQLWindowProjection(w) = &witness {
                    let export = export_by_ref
                        .get(&w.export)
                        .cloned()
                        .ok_or_else(key_error)?;
                    self.origin(
                        &w.export,
                        R::Export,
                        P::Value,
                        &owner,
                        ProjectSQLCause::SelectItem(w.semantic.item),
                        ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(
                            export.field.clone(),
                        ),
                        vec![w.r#ref.clone()],
                    );
                }
            }
            Ok(())
        }
    }

    /// `key.item` of a group key.
    fn group_key_item(
        key: &aggregation::GroupKey,
    ) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem> {
        use aggregation::GroupKey as G;
        match key {
            G::ProjectGroupKeyFact(k) => k.item,
            G::ProjectComputedGroupKeyFact(k) => k.item,
            G::ProjectJoinedGroupKeyOccurrence(k) => k.item,
            G::ProjectJoinedComputedGroupKeyOccurrence(k) => k.item,
        }
    }

    /// `ProjectSQLOriginRole(ref.kind.value)`.
    fn role_of(kind: ProjectSQLPlanRefKind) -> Result<ProjectSQLOriginRole, Raised> {
        ProjectSQLOriginRole::ALL
            .iter()
            .copied()
            .find(|role| role.value() == kind.value())
            .ok_or_else(|| {
                Raised::value_error(&format!(
                    "'{}' is not a valid ProjectSQLOriginRole",
                    kind.value()
                ))
            })
    }

    /// A join port's field `evidence`.
    fn port_evidence(
        port: &joining::ProjectSQLJoinPort,
    ) -> &pietto_project_core::_project::model::ProjectRowField {
        use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
        match &port.field {
            F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
            F::ProjectIRJoinedRowField(f) => &f.evidence,
        }
    }

    impl PlanBuild<'_> {
        /// One witness origin and one demand origin per demand kind (sets, VALUES).
        #[allow(clippy::too_many_arguments)]
        fn kind_origins<T>(
            &mut self,
            subject: &Ref,
            provenance: ProjectSQLOriginProvenance,
            owner: &Arc<ProjectDeclarationOccurrence>,
            cause: ProjectSQLCause,
            evidence: ProjectSQLOriginEvidence,
            antecedents: Vec<Ref>,
            kinds: Vec<T>,
        ) -> Result<Vec<(T, Ref, Ref)>, Raised> {
            let original = self.origin(
                subject,
                role_of(subject.kind)?,
                provenance,
                owner,
                cause.clone(),
                evidence.clone(),
                antecedents,
            );
            let mut demands = Vec::new();
            for kind in kinds {
                let demand_ref = self.refs.next(ProjectSQLPlanRefKind::Demand);
                let demand_origin = self.origin(
                    &demand_ref,
                    ProjectSQLOriginRole::Demand,
                    ProjectSQLOriginProvenance::TypeProof,
                    owner,
                    cause.clone(),
                    evidence.clone(),
                    vec![original.clone()],
                );
                demands.push((kind, demand_ref, demand_origin));
            }
            Ok(demands)
        }

        /// py: lines 5150-5475: the plan record, its Unnests, result/set/VALUES/nested/literal
        /// collections and their origins and demands.
        pub(super) fn assemble(
            mut self,
            literal_policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
        ) -> Result<ProjectSQLPlan, Raised> {
            use crate::_project::project_sql_plan_literals as literals;
            use crate::_project::project_sql_plan_results as results;
            use crate::_project::project_sql_plan_sets as sets;
            use crate::_project::project_sql_plan_values as valuesplan;
            use crate::py::ProjectSQLCollectOrProjectSQLUnnest as CU;
            use ProjectSQLOriginEvidence as E;
            use ProjectSQLOriginProvenance as P;
            use ProjectSQLOriginRole as R;
            use ProjectSQLPlanRefKind as K;
            use nested::ProjectSQLCollectionDemandKind as CK;
            let ast = self.ast;
            let bindings = self.bindings.clone();
            let selected = _one(
                &bindings
                    .definitions
                    .iter()
                    .filter(|d| Arc::ptr_eq(&entry_owner(&d.entry), self.selected_owner))
                    .cloned()
                    .collect::<Vec<_>>(),
                "selected SQL definition",
            )?;
            let mut captures = self.captures.clone();
            captures.sort_by_key(|item| item.r#ref.position);
            let mut collects = self.collects.clone();
            collects.sort_by_key(|item| item.r#ref.position);
            let mut plan = ProjectSQLPlan {
                literal_policy,
                parameters: self.query_parameters.clone(),
                literal_sites: Vec::new(),
                literal_slots: Vec::new(),
                bind_uses: Vec::new(),
                fixed_envelope: Arc::new(literals::ProjectSQLFixedEnvelope {
                    scope: bindings.scope.clone(),
                    policy: literal_policy,
                    slots: Vec::new(),
                    values: Vec::new(),
                }),
                scope: bindings.scope.clone(),
                bindings: bindings.clone(),
                sources: bindings.sources.clone(),
                blocks: self.blocks.clone(),
                input_uses: bindings.input_uses.clone(),
                source_ports: bindings.source_ports.clone(),
                input_ports: bindings.input_ports.clone(),
                all_exports: bindings.all_exports.clone(),
                exports: selected.exports.clone(),
                projections: self.projections.clone(),
                boundaries: bindings.boundaries.clone(),
                expression_block_uses: bindings.expression_block_uses.clone(),
                captures,
                symbols: self.symbols.clone(),
                origins: self.refs.origins.clone(),
                demands: self.demands.clone(),
                expression_sites: self.sites.clone(),
                expressions: self.expressions.clone(),
                operands: self.operands.clone(),
                stage_ports: self.ports.clone(),
                let_values: self.lets.clone(),
                filters: self.filters.clone(),
                joins: self.joins.clone(),
                join_inputs: self.join_inputs.clone(),
                join_ports: self.join_ports.clone(),
                relationship_matches: Vec::new(),
                join_tails: self.join_tails.clone(),
                single_matches: self.obligations.clone(),
                single_match_proofs: self.proof_images.clone(),
                aggregations: self.aggregate_stages.clone(),
                group_keys: self.group_keys.clone(),
                aggregates: self.aggregate_values.clone(),
                aggregate_projections: self.aggregate_projections.clone(),
                aggregate_risks: self.aggregate_risks.clone(),
                windows: self.window_values.clone(),
                window_uses: self.window_uses.clone(),
                window_arguments: self.window_arguments.clone(),
                window_policies: self.window_policies.clone(),
                window_projections: self.window_projections.clone(),
                result_boundaries: Vec::new(),
                result_ports: Vec::new(),
                distincts: Vec::new(),
                quotient_fields: Vec::new(),
                orders: Vec::new(),
                order_items: Vec::new(),
                order_expressions: Vec::new(),
                order_uses: Vec::new(),
                hidden_order_requirements: Vec::new(),
                result_limits: Vec::new(),
                result_exports: Vec::new(),
                set_bodies: Vec::new(),
                set_operands: Vec::new(),
                set_inputs: Vec::new(),
                set_columns: Vec::new(),
                values_bodies: Vec::new(),
                values_columns: Vec::new(),
                collects,
                unnests: Vec::new(),
            };
            if self.collects.len() != self.collect_refs.len() {
                return Err(Raised::value_error(
                    "Every Collect read needs its one SELECT item.",
                ));
            }
            // The right input of an Unnest JOIN reads the element rows of a nested field of its
            // left row; that field's Collect read is found by lineage.
            let join_inputs_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoinInput>> = self
                .join_inputs
                .iter()
                .map(|v| (v.r#ref.clone(), v.clone()))
                .collect();
            let mut unnests = Vec::new();
            for join in plan.joins.clone() {
                let left = join_inputs_by_ref
                    .get(&join.inputs.0)
                    .cloned()
                    .ok_or_else(key_error)?;
                let right = join_inputs_by_ref
                    .get(&join.inputs.1)
                    .cloned()
                    .ok_or_else(key_error)?;
                let producer = right
                    .producer
                    .as_ref()
                    .map(|p| {
                        self.definitions_by_ref
                            .get(p)
                            .cloned()
                            .ok_or_else(key_error)
                    })
                    .transpose()?;
                let Some(producer) = producer else {
                    continue;
                };
                let producer_owner = entry_owner(&producer.entry);
                if producer_owner.unnest.is_none() {
                    continue;
                }
                let semantic = nested::unnest_occurrence(self.completed, &producer_owner)?;
                let left_fields = &join.source.source.left_fields;
                strict_zip(&[left.ports.len(), left_fields.len()])?;
                let mut candidates = Vec::new();
                for (port, (binding, _)) in left.ports.iter().zip(left_fields) {
                    let Some(binding) = binding else {
                        continue;
                    };
                    if Some(binding.identity.binding_position) != semantic.source_binding_position {
                        continue;
                    }
                    let image = self.join_ports_by_ref.get(port).ok_or_else(key_error)?;
                    let field = port_evidence(image);
                    let same = match (&field.resolved_type.nested, &semantic.nested_type) {
                        (None, None) => true,
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    // One relation may hand the same collection on under two names.
                    if same
                        && semantic
                            .source_field
                            .as_ref()
                            .is_some_and(|f| f.name == field.name)
                    {
                        candidates.push(port.clone());
                    }
                }
                let source = _one(&candidates, "Unnest source port")?;
                let r#ref = self.refs.next(K::Unnest);
                let collect = nested::collect_of(&plan, &source)?.r#ref.clone();
                unnests.push(Arc::new(nested::ProjectSQLUnnest {
                    r#ref,
                    join: join.r#ref.clone(),
                    input: right.r#ref.clone(),
                    definition: producer.r#ref.clone(),
                    source,
                    collect,
                    outputs: join
                        .outputs
                        .iter()
                        .skip(left.ports.len())
                        .cloned()
                        .collect(),
                    semantic,
                }));
            }
            plan.unnests = unnests;
            let collections = results::build(ast, &plan, &mut self.refs)?;
            plan.result_boundaries = collections.result_boundaries.clone();
            plan.result_ports = collections.result_ports.clone();
            plan.distincts = collections.distincts.clone();
            plan.quotient_fields = collections.quotient_fields.clone();
            plan.orders = collections.orders.clone();
            plan.order_items = collections.order_items.clone();
            plan.order_expressions = collections.order_expressions.clone();
            plan.order_uses = collections.order_uses.clone();
            plan.hidden_order_requirements = collections.hidden_order_requirements.clone();
            plan.result_limits = collections.result_limits.clone();
            plan.result_exports = collections.result_exports.clone();
            plan.set_bodies = collections.set_bodies.clone();
            plan.set_operands = collections.set_operands.clone();
            plan.set_inputs = collections.set_inputs.clone();
            plan.set_columns = collections.set_columns.clone();
            plan.values_bodies = collections.values_bodies.clone();
            plan.values_columns = collections.values_columns.clone();
            let result_context = results::origin_context(&plan);
            let owners_by_definition: HashMap<Ref, Arc<ProjectDeclarationOccurrence>> = bindings
                .definitions
                .iter()
                .map(|d| (d.r#ref.clone(), entry_owner(&d.entry)))
                .collect();
            let owner_of = |r: &Ref| owners_by_definition.get(r).cloned().ok_or_else(key_error);
            let mut result_witnesses: Vec<(Ref, results::Witness)> = Vec::new();
            macro_rules! witnesses {
                ($($field:ident => $variant:ident),* $(,)?) => {
                    $(result_witnesses.extend(
                        plan.$field.iter().map(|w| (w.r#ref.clone(), results::Witness::$variant(w.clone()))),
                    );)*
                };
            }
            witnesses!(
                result_boundaries => ProjectSQLResultBoundary,
                result_ports => ProjectSQLResultPort,
                distincts => ProjectSQLDistinct,
                quotient_fields => ProjectSQLQuotientField,
                orders => ProjectSQLOrder,
                order_items => ProjectSQLOrderItem,
                order_expressions => ProjectSQLOrderExpression,
                order_uses => ProjectSQLOrderUse,
                hidden_order_requirements => ProjectSQLHiddenOrderRequirement,
                result_limits => ProjectSQLResultLimit,
                result_exports => ProjectSQLResultExport,
            );
            for (subject, witness) in result_witnesses {
                let (definition_ref, cause, antecedents, kind, provenance) =
                    results::origin_parts(&witness, &result_context)?;
                let owner = owner_of(&definition_ref)?;
                let (demand_ref, demand_origin) = self.witness_origins(
                    &subject,
                    role_of(subject.kind)?,
                    provenance,
                    &owner,
                    ProjectSQLCause::of(ast, cause)?,
                    E::Witness4(witness.clone()),
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLResultDemand(Arc::new(
                        results::ProjectSQLResultDemand {
                            r#ref: demand_ref,
                            subject,
                            kind,
                            witness,
                            origin: demand_origin,
                        },
                    )));
            }
            let set_context = sets::origin_context(&plan);
            let mut set_witnesses: Vec<(Ref, sets::Witness)> = Vec::new();
            set_witnesses.extend(
                plan.set_bodies
                    .iter()
                    .map(|w| (w.r#ref.clone(), sets::Witness::ProjectSQLSetBody(w.clone()))),
            );
            set_witnesses.extend(plan.set_operands.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    sets::Witness::ProjectSQLSetOperand(w.clone()),
                )
            }));
            set_witnesses.extend(plan.set_inputs.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    sets::Witness::ProjectSQLSetInput(w.clone()),
                )
            }));
            set_witnesses.extend(plan.set_columns.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    sets::Witness::ProjectSQLSetColumn(w.clone()),
                )
            }));
            for (subject, witness) in set_witnesses {
                let (definition_ref, cause, antecedents, provenance, kinds) =
                    sets::origin_parts(ast, &witness, &set_context)?;
                let owner = owner_of(&definition_ref)?;
                for (kind, demand_ref, demand_origin) in self.kind_origins(
                    &subject,
                    provenance,
                    &owner,
                    ProjectSQLCause::of(ast, cause)?,
                    E::Witness2(witness.clone()),
                    antecedents,
                    kinds,
                )? {
                    self.demands
                        .push(ProjectSQLDemand::ProjectSQLSetDemand(Arc::new(
                            sets::ProjectSQLSetDemand {
                                r#ref: demand_ref,
                                subject: subject.clone(),
                                kind,
                                witness: witness.clone(),
                                origin: demand_origin,
                            },
                        )));
                }
            }
            let values_context: HashMap<Ref, Arc<valuesplan::ProjectSQLValuesBody>> = plan
                .values_bodies
                .iter()
                .map(|b| (b.r#ref.clone(), b.clone()))
                .collect();
            let mut values_witnesses: Vec<(Ref, valuesplan::Witness)> = Vec::new();
            values_witnesses.extend(plan.values_bodies.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    valuesplan::Witness::ProjectSQLValuesBody(w.clone()),
                )
            }));
            values_witnesses.extend(plan.values_columns.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    valuesplan::Witness::ProjectSQLValuesColumn(w.clone()),
                )
            }));
            for (subject, witness) in values_witnesses {
                let (definition_ref, cause, antecedents, provenance, kinds) =
                    valuesplan::origin_parts(ast, &witness, &values_context)?;
                let owner = owner_of(&definition_ref)?;
                for (kind, demand_ref, demand_origin) in self.kind_origins(
                    &subject,
                    provenance,
                    &owner,
                    ProjectSQLCause::of(ast, cause)?,
                    E::Witness3(witness.clone()),
                    antecedents,
                    kinds,
                )? {
                    self.demands
                        .push(ProjectSQLDemand::ProjectSQLValuesDemand(Arc::new(
                            valuesplan::ProjectSQLValuesDemand {
                                r#ref: demand_ref,
                                subject: subject.clone(),
                                kind,
                                witness: witness.clone(),
                                origin: demand_origin,
                            },
                        )));
                }
            }
            let block_by_ref: HashMap<Ref, Arc<ProjectSQLSelectBlock>> = plan
                .blocks
                .iter()
                .map(|b| (b.r#ref.clone(), b.clone()))
                .collect();
            let export_by_ref: HashMap<Ref, Arc<ProjectSQLPort>> = bindings
                .all_exports
                .iter()
                .map(|p| (p.r#ref.clone(), p.clone()))
                .collect();
            for value in plan.collects.clone() {
                let block = block_by_ref.get(&value.block).ok_or_else(key_error)?;
                let owner = owner_of(&block.definition)?;
                let cause = ProjectSQLCause::SelectItem(value.semantic.item);
                let witness = CU::ProjectSQLCollect(value.clone());
                let (antecedents, kinds) = nested::origin_parts(&witness);
                let original = self.origin(
                    &value.r#ref,
                    R::Collect,
                    P::Membership,
                    &owner,
                    cause.clone(),
                    E::ProjectSQLCollect(value.clone()),
                    antecedents,
                );
                let export = export_by_ref.get(&value.export).ok_or_else(key_error)?;
                let export_origin = self.origin(
                    &value.export,
                    R::Export,
                    P::Value,
                    &owner,
                    cause.clone(),
                    E::ProjectIROutputFieldOccurrence(export.field.clone()),
                    vec![value.r#ref.clone()],
                );
                let limit = nested::collect_limit(&plan, &value)?;
                let mut ordered = vec![
                    original.clone(),
                    self.origin_of(&nested::collect_order(&plan, &value)?.r#ref)?,
                ];
                if let Some(limit) = &limit {
                    ordered.push(self.origin_of(&limit.r#ref)?);
                }
                for (kind, subject, provenance) in kinds {
                    let antecedents = match kind {
                        CK::Collect => vec![original.clone()],
                        CK::CollectOrder => ordered.clone(),
                        CK::CollectExport => vec![export_origin.clone()],
                        _ => return Err(key_error()),
                    };
                    let demand_ref = self.refs.next(K::Demand);
                    let demand_origin = self.origin(
                        &demand_ref,
                        R::Demand,
                        provenance,
                        &owner,
                        cause.clone(),
                        E::ProjectSQLCollect(value.clone()),
                        antecedents,
                    );
                    self.demands
                        .push(ProjectSQLDemand::ProjectSQLCollectionDemand(Arc::new(
                            nested::ProjectSQLCollectionDemand {
                                r#ref: demand_ref,
                                subject,
                                kind,
                                witness: witness.clone(),
                                origin: demand_origin,
                            },
                        )));
                }
            }
            for projection in nested::carried_projections(&plan) {
                use crate::py::ProjectSQLProjectionOrProjectSQLAggregateProjection as C;
                let (export, item) = match &projection {
                    C::ProjectSQLProjection(p) => (p.export.clone(), p.semantic.item),
                    C::ProjectSQLAggregateProjection(p) => (p.export.clone(), p.semantic.item),
                };
                let value = nested::collect_of(&plan, &export)?;
                let demand_ref = self.refs.next(K::Demand);
                let antecedent = self.origin_of(&export)?;
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    P::TypeProof,
                    &nested::carried_owner(&projection),
                    ProjectSQLCause::SelectItem(item),
                    E::ProjectSQLCollect(value.clone()),
                    vec![antecedent],
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLCollectionDemand(Arc::new(
                        nested::ProjectSQLCollectionDemand {
                            r#ref: demand_ref,
                            subject: export,
                            kind: CK::CollectExport,
                            witness: CU::ProjectSQLCollect(value),
                            origin: demand_origin,
                        },
                    )));
            }
            let join_by_ref: HashMap<Ref, Arc<joining::ProjectSQLJoin>> = plan
                .joins
                .iter()
                .map(|j| (j.r#ref.clone(), j.clone()))
                .collect();
            for value in plan.unnests.clone() {
                let join = join_by_ref.get(&value.join).ok_or_else(key_error)?;
                let r#use = &join.source.condition.r#use;
                let (owner, cause) = (
                    r#use.owner.clone(),
                    ProjectSQLCause::JoinClause(r#use.clause),
                );
                let witness = CU::ProjectSQLUnnest(value.clone());
                let (antecedents, kinds) = nested::origin_parts(&witness);
                let original = self.origin(
                    &value.r#ref,
                    R::Unnest,
                    P::Membership,
                    &owner,
                    cause.clone(),
                    E::ProjectSQLUnnest(value.clone()),
                    antecedents,
                );
                let source = vec![original.clone(), self.origin_of(&value.collect)?];
                for (kind, subject, provenance) in kinds {
                    let antecedents = match kind {
                        CK::UnnestRows => vec![original.clone()],
                        CK::UnnestSource => source.clone(),
                        _ => return Err(key_error()),
                    };
                    let demand_ref = self.refs.next(K::Demand);
                    let demand_origin = self.origin(
                        &demand_ref,
                        R::Demand,
                        provenance,
                        &owner,
                        cause.clone(),
                        E::ProjectSQLUnnest(value.clone()),
                        antecedents,
                    );
                    self.demands
                        .push(ProjectSQLDemand::ProjectSQLCollectionDemand(Arc::new(
                            nested::ProjectSQLCollectionDemand {
                                r#ref: demand_ref,
                                subject,
                                kind,
                                witness: witness.clone(),
                                origin: demand_origin,
                            },
                        )));
                }
            }
            plan.origins = self.refs.origins.clone();
            plan.demands = self.demands.clone();
            let built = {
                let refs = &mut self.refs;
                literals::build(ast, &plan, literal_policy, &mut |kind| refs.next(kind))?
            };
            plan.literal_policy = built.literal_policy;
            plan.literal_sites = built.literal_sites;
            plan.literal_slots = built.literal_slots;
            plan.bind_uses = built.bind_uses;
            plan.fixed_envelope = built.fixed_envelope;
            plan.expressions = built.expressions;
            let mut literal_witnesses: Vec<(Ref, literals::Witness)> = Vec::new();
            literal_witnesses.extend(plan.literal_sites.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    literals::Witness::ProjectSQLLiteralSite(w.clone()),
                )
            }));
            literal_witnesses.extend(plan.literal_slots.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    literals::Witness::ProjectSQLLiteralSlot(w.clone()),
                )
            }));
            literal_witnesses.extend(plan.fixed_envelope.values.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    literals::Witness::ProjectSQLFixedLiteralValue(w.clone()),
                )
            }));
            literal_witnesses.extend(plan.bind_uses.iter().map(|w| {
                (
                    w.r#ref.clone(),
                    literals::Witness::ProjectSQLBindUse(w.clone()),
                )
            }));
            for (subject, witness) in literal_witnesses {
                let (literal_site, antecedents, provenance) = literals::origin_parts(&witness);
                self.origin(
                    &subject,
                    role_of(subject.kind)?,
                    provenance,
                    &literal_site.position.owner,
                    ProjectSQLCause::Expression(Expr::LiteralExpr(literal_site.position.literal)),
                    E::Witness(witness),
                    antecedents,
                );
            }
            let contexts = literals::context_index(&plan);
            strict_zip(&[plan.bind_uses.len(), plan.fixed_envelope.values.len()])?;
            for (r#use, value) in plan.bind_uses.iter().zip(&plan.fixed_envelope.values) {
                let demand_ref = self.refs.next(K::Demand);
                let literal_site = &r#use.slot.site;
                let antecedents = vec![
                    self.origin_of(&r#use.r#ref)?,
                    self.origin_of(&r#use.slot.r#ref)?,
                    self.origin_of(&value.r#ref)?,
                ];
                let demand_origin = self.origin(
                    &demand_ref,
                    R::Demand,
                    P::TypeProof,
                    &literal_site.position.owner,
                    ProjectSQLCause::Expression(Expr::LiteralExpr(literal_site.position.literal)),
                    E::Witness(literals::Witness::ProjectSQLBindUse(r#use.clone())),
                    antecedents,
                );
                self.demands
                    .push(ProjectSQLDemand::ProjectSQLLiteralDemand(Arc::new(
                        literals::ProjectSQLLiteralDemand {
                            r#ref: demand_ref,
                            subject: r#use.r#ref.clone(),
                            r#use: r#use.clone(),
                            value: value.clone(),
                            contexts: literals::demand_contexts(literal_site, &contexts)?,
                            requirements: literals::ProjectSQLLiteralRequirement::ALL.to_vec(),
                            origin: demand_origin,
                        },
                    )));
            }
            plan.origins = self.refs.origins.clone();
            plan.demands = self.demands.clone();
            Ok(plan)
        }
    }
}

/// py: `_project/project_sql_plan.py:2834`
///
/// The literal policy's exact-type check (TypeError) is the Rust type itself.
pub fn build_project_sql_plan(
    ast: &pietto_ast::ast_nodes::Ast,
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    analysis_bundle: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    selected_owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
    literal_policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
) -> Result<crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable, Raised> {
    #[cfg(test)]
    crate::_project::project_sql_plan::constructions::hit();
    use crate::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable as B;
    use crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Out;
    use std::sync::Arc;
    _require_roots(completed, analysis_bundle, selected_owner)?;
    if !_blockers(ast, completed, analysis_bundle, selected_owner)?.is_empty() {
        return Ok(Out::ProjectSQLPlanUnavailable(Arc::new(
            ProjectSQLPlanUnavailable::new(
                ast,
                completed.clone(),
                analysis_bundle.clone(),
                selected_owner.clone(),
            )?,
        )));
    }
    let bindings =
        match build_project_sql_bindings(ast, completed, analysis_bundle, selected_owner)? {
            B::ProjectSQLPlanUnavailable(unavailable) => {
                return Ok(Out::ProjectSQLPlanUnavailable(unavailable));
            }
            B::ProjectSQLBindings(bindings) => bindings,
        };
    let query_parameters = _query_parameters(ast, &bindings, selected_owner)?;
    let mut state = builder::PlanBuild::new(
        ast,
        completed,
        analysis_bundle,
        selected_owner,
        bindings.clone(),
        query_parameters,
    );
    let orderings = crate::_project::project_sql_plan_results::order_index(completed)?;
    for definition in &bindings.definitions {
        state.definition_body(definition, &orderings)?;
    }
    state.obligations(analysis_bundle)?;
    state.origins()?;
    Ok(Out::ProjectSQLPlan(Arc::new(
        state.assemble(literal_policy)?,
    )))
}

/// py: `_project/project_sql_plan.py:5476`
#[derive(Debug)]
pub struct CompiledPortIdentity {
    pub name: String,
}
impl PartialEq for CompiledPortIdentity {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledPortIdentity {}
impl std::hash::Hash for CompiledPortIdentity {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5481`
#[derive(Debug)]
pub struct CompiledSQLPort {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub owner: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub field: std::sync::Arc<pietto_qbir::_project::project_query_block_ir::CompiledIRField>,
    pub identity: std::sync::Arc<crate::_project::project_sql_plan::CompiledPortIdentity>,
    pub producer_port: Option<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
}
impl PartialEq for CompiledSQLPort {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLPort {}
impl std::hash::Hash for CompiledSQLPort {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledSQLPort {
    /// py: line 5490
    pub fn nulling(
        &self,
    ) -> &[std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>] {
        &self.field.fact.nulling
    }
}

/// py: `_project/project_sql_plan.py:5495`
pub struct CompiledSQLDefinition {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub entry: std::sync::Arc<pietto_qbir::_project::project_query_block_ir::CompiledIROperator>,
    pub exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLPort>>,
}
impl PartialEq for CompiledSQLDefinition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLDefinition {}
impl std::hash::Hash for CompiledSQLDefinition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5502`
pub struct CompiledSQLSource {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub source: std::sync::Arc<pietto_qbir::_project::project_query_block_ir::CompiledIROperator>,
}
impl PartialEq for CompiledSQLSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLSource {}
impl std::hash::Hash for CompiledSQLSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5508`
#[derive(Debug)]
pub struct CompiledLiteralPosition {
    pub owner: crate::py::Object,
    pub role: crate::_project::project_sql_plan_literals::ProjectSQLLiteralRole,
    pub literal:
        std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledExpressionPrimitive>,
    pub expression: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub ancestry: pietto_project_base::_project::project_compiled_schema::Value,
}
impl PartialEq for CompiledLiteralPosition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledLiteralPosition {}
impl std::hash::Hash for CompiledLiteralPosition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5517`
#[derive(Debug)]
pub struct CompiledLiteralSite {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub position: std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralPosition>,
    pub disposition: crate::_project::project_sql_plan_literals::ProjectSQLLiteralDisposition,
    pub reason: Option<crate::_project::project_sql_plan_literals::ProjectSQLLiteralReason>,
}
impl PartialEq for CompiledLiteralSite {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledLiteralSite {}
impl std::hash::Hash for CompiledLiteralSite {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5525`
#[derive(Debug)]
pub struct CompiledLiteralSlot {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub site: std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSite>,
    pub tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
    /// As `ProjectSQLLiteralSlot::decimal`.
    pub decimal: Option<(i64, i64)>,
}
impl PartialEq for CompiledLiteralSlot {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledLiteralSlot {}
impl std::hash::Hash for CompiledLiteralSlot {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5532`
#[derive(Debug)]
pub struct CompiledBindUse {
    pub slot: std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>,
    pub expression: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
}
impl PartialEq for CompiledBindUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledBindUse {}
impl std::hash::Hash for CompiledBindUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5538`
#[derive(Debug)]
pub struct CompiledFixedValue {
    pub slot: std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>,
    pub tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
    pub value: crate::_project::project_sql_emission_parameters::PyValue,
}
impl PartialEq for CompiledFixedValue {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledFixedValue {}
impl std::hash::Hash for CompiledFixedValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5545`
#[derive(Debug)]
pub struct CompiledFixedEnvelope {
    pub values: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledFixedValue>>,
}
impl PartialEq for CompiledFixedEnvelope {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledFixedEnvelope {}
impl std::hash::Hash for CompiledFixedEnvelope {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5550`
#[derive(Debug)]
pub struct CompiledExpressionSyntax {
    pub operator: Option<String>,
    pub negated: bool,
}
impl PartialEq for CompiledExpressionSyntax {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledExpressionSyntax {}
impl std::hash::Hash for CompiledExpressionSyntax {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5558`
#[derive(Debug)]
pub struct CompiledExpressionIdentity {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub value_type: std::sync::Arc<pietto_semantic::semantic::model::ValueType>,
    pub expression: std::sync::Arc<crate::_project::project_sql_plan::CompiledExpressionSyntax>,
    pub callee_symbol: Option<std::sync::Arc<pietto_ir::ir::model::SymbolId>>,
}
impl PartialEq for CompiledExpressionIdentity {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledExpressionIdentity {}
impl std::hash::Hash for CompiledExpressionIdentity {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5568`
#[derive(Debug)]
pub struct CompiledSQLSingleMatch {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub request: std::sync::Arc<
        pietto_project_core::_project::project_single_match::CompiledSingleMatchRequest,
    >,
    pub assessment: std::sync::Arc<
        pietto_project_core::_project::project_single_match::CompiledSingleMatchAssessment,
    >,
    pub joins: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub input_pairs: Vec<
        Vec<
            std::sync::Arc<
                pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
            >,
        >,
    >,
    pub proofs: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub downstream_enforcement_required: bool,
}
impl PartialEq for CompiledSQLSingleMatch {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLSingleMatch {}
impl std::hash::Hash for CompiledSQLSingleMatch {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5579`
#[derive(Debug)]
pub struct CompiledSQLSingleMatchProof {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub obligation: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub parent: Option<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub source: std::sync::Arc<
        pietto_project_core::_project::project_single_match::CompiledSingleMatchProof,
    >,
    pub joins: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub children: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
}
impl PartialEq for CompiledSQLSingleMatchProof {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLSingleMatchProof {}
impl std::hash::Hash for CompiledSQLSingleMatchProof {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5589`
pub struct CompiledSQLAggregateRisk {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub aggregation: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub source: pietto_project_core::_project::project_joined_aggregation::CompiledAggregateRisk,
}
impl PartialEq for CompiledSQLAggregateRisk {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLAggregateRisk {}
impl std::hash::Hash for CompiledSQLAggregateRisk {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5596`
#[derive(Debug)]
pub struct CompiledSQLCollect {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub block: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub export: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub r#use: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub producer: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub children: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub captures: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
}
impl PartialEq for CompiledSQLCollect {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLCollect {}
impl std::hash::Hash for CompiledSQLCollect {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan.py:5614`
#[derive(Debug)]
pub struct CompiledSQLUnnest {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub owner: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub position: i64,
    pub source: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub fields: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub outputs: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub layout: Vec<pietto_project_base::_project::project_compiled_schema::Value>,
    pub collect: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
}
impl PartialEq for CompiledSQLUnnest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLUnnest {}
impl std::hash::Hash for CompiledSQLUnnest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `refs` of `compiled_collects`/`compiled_unnests`: each record address's compiled reference.
/// A compiled root's records (`ir.completed.root.records`).
pub type CompiledRecords = indexmap::IndexMap<
    std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Record>,
>;

pub type CompiledRefs = indexmap::IndexMap<
    std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
>;

/// `refs[value]`: a `KeyError` unless `value` is a referenced address.
fn compiled_ref(
    refs: &CompiledRefs,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<
    std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value
        .address()
        .and_then(|address| refs.get(address))
        .cloned()
        .ok_or(SchemaError::Python("KeyError"))
}

/// py: `_project/project_sql_plan.py:5632`
/// The Collect reads of a compiled description, in operation order.
pub fn compiled_collects(
    records: &pietto_project_base::_project::project_compiled_schema::Records,
    refs: &CompiledRefs,
) -> Result<
    Vec<std::sync::Arc<CompiledSQLCollect>>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, CompiledError, Value,
    };
    let mut result = Vec::new();
    for record in records.values() {
        if record.address.kind != "operation"
            || !record
                .get("operator")?
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
        {
            continue;
        }
        let address = Value::Address(record.address.clone());
        let uses = records.with("expression_block_use", "operation", &address)?;
        let ports: Vec<_> = (records.with("port", "source", &address)?.iter())
            .map(|r| Value::Address(r.address.clone()))
            .collect();
        let ([r#use], [port]) = (uses.as_slice(), ports.as_slice()) else {
            return Err(CompiledError::new("COMPILED_PLAN_COLLECT").into());
        };
        let use_address = Value::Address(r#use.address.clone());
        let producer = r#use.get("producer")?;
        let children = (records.with("port", "owner", producer)?.iter())
            .map(|r| compiled_ref(refs, &Value::Address(r.address.clone())))
            .collect::<Result<_, _>>()?;
        let captures = (records.with("capture_use", "read", &use_address)?.iter())
            .map(|r| compiled_ref(refs, &Value::Address(r.address.clone())))
            .collect::<Result<_, _>>()?;
        result.push(std::sync::Arc::new(CompiledSQLCollect {
            r#ref: compiled_ref(refs, &address)?,
            block: compiled_ref(refs, r#use.get("consumer")?)?,
            export: compiled_ref(refs, port)?,
            r#use: compiled_ref(refs, &use_address)?,
            producer: compiled_ref(refs, producer)?,
            children,
            captures,
        }));
    }
    Ok(result)
}

/// py: `_project/project_sql_plan.py:5683`
/// Read the v6 private Unnest records without choosing a JOIN by name.
pub fn compiled_unnests(
    records: &pietto_project_base::_project::project_compiled_schema::Records,
    refs: &CompiledRefs,
) -> Result<
    Vec<std::sync::Arc<CompiledSQLUnnest>>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{
        CompiledError, SchemaError, Value, collection_source,
    };
    let invalid = || SchemaError::from(CompiledError::new("COMPILED_PLAN_UNNEST"));
    let mut result = Vec::new();
    for record in records.values() {
        if record.address.kind != "unnest" {
            continue;
        }
        let [owner, position, source, fields, outputs, layout] = record.values.as_slice() else {
            return Err(SchemaError::Python("ValueError"));
        };
        let (
            Value::Int(position),
            Value::Tuple(fields),
            Value::Tuple(outputs),
            Value::Tuple(layout),
        ) = (position, fields, outputs, layout)
        else {
            return Err(invalid());
        };
        let collect = collection_source(records, source)?.ok_or_else(invalid)?;
        result.push(std::sync::Arc::new(CompiledSQLUnnest {
            r#ref: compiled_ref(refs, &Value::Address(record.address.clone()))?,
            owner: compiled_ref(refs, owner)?,
            position: *position,
            source: compiled_ref(refs, source)?,
            fields: fields
                .iter()
                .map(|value| compiled_ref(refs, value))
                .collect::<Result<_, _>>()?,
            outputs: outputs
                .iter()
                .map(|value| compiled_ref(refs, value))
                .collect::<Result<_, _>>()?,
            layout: layout.clone(),
            collect: compiled_ref(refs, &Value::Address(collect.address.clone()))?,
        }));
    }
    Ok(result)
}

/// py: `_project/project_sql_plan.py:5718`
pub struct CompiledSQLPlan {
    /// It passed the complete check.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
    pub ir: std::sync::Arc<pietto_qbir::_project::project_query_block_ir::CompiledQueryBlockIR>,
    pub scope: crate::py::Object,
    pub references: indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub definitions: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLDefinition>>,
    pub sources: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLSource>>,
    pub ports: indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLPort>,
    >,
    pub exports: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLPort>>,
    pub expressions: indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        crate::_project::project_sql_plan_expressions::CompiledPlanValue,
    >,
    pub expression_identities: indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<crate::_project::project_sql_plan::CompiledExpressionIdentity>,
    >,
    pub literal_policy: crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
    pub literal_sites: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSite>>,
    pub literal_slots: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>>,
    pub fixed_envelope: std::sync::Arc<crate::_project::project_sql_plan::CompiledFixedEnvelope>,
    pub parameter_uses:
        Vec<std::sync::Arc<crate::_project::project_sql_emission_parameters::NativeUse>>,
    pub single_matches:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatch>>,
    pub single_match_proofs:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatchProof>>,
    pub all_single_matches:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatch>>,
    pub all_single_match_proofs:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatchProof>>,
    pub aggregate_evidence: Vec<
        std::sync::Arc<
            pietto_project_core::_project::project_joined_aggregation::CompiledAggregateEvidence,
        >,
    >,
    pub aggregate_risks:
        Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLAggregateRisk>>,
    pub window_policies:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_windows::CompiledWindowPolicy>>,
    pub semantic_references:
        crate::_project::project_sql_plan_requirements::CompiledSemanticReferences,
    pub parameters:
        Vec<std::sync::Arc<crate::_project::project_sql_plan_expressions::CompiledQueryParameter>>,
    pub collects: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLCollect>>,
    pub unnests: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLUnnest>>,
}
impl PartialEq for CompiledSQLPlan {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLPlan {}
impl std::hash::Hash for CompiledSQLPlan {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `Enum(value)` of a StrEnum read from a record (`ValueError` for any other value).
fn compiled_member<T: Copy>(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
    all: &[T],
    name: fn(T) -> &'static str,
) -> Result<T, pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
    match value {
        Value::Str(text) => all.iter().copied().find(|m| name(*m) == text),
        _ => None,
    }
    .ok_or(SchemaError::Python("ValueError"))
}

/// py: `_project/project_sql_plan.py:5748`
/// Plan the resolved branch; no source-only planning roots are manufactured.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_…")` (or a lower layer's) for a description the plan cannot
/// image, or the Python exception class a malformed record graph raises.
/// `port` is the completion port the compiled IR verifier reads (emit's `CompletionPortImpl`).
pub fn build_compiled_sql_plan(
    port: &dyn pietto_project_core::ports::CompletionPort,
    ir: &std::sync::Arc<pietto_qbir::_project::project_query_block_ir::CompiledQueryBlockIR>,
) -> Result<
    std::sync::Arc<CompiledSQLPlan>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use crate::_project::project_sql_emission_parameters::{
        Original, PHYSICAL, allocate_uses, parameter_physical, physical,
    };
    use crate::_project::project_sql_plan_expressions::{
        CompiledBoundLiteral, CompiledExpressionPrimitive, CompiledLiteral, CompiledParameterRead,
        CompiledPlanValue, CompiledPlanValueBase, CompiledQueryParameter,
    };
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralDisposition, ProjectSQLLiteralPolicy, ProjectSQLLiteralReason,
        ProjectSQLLiteralRole, ProjectSQLLiteralTag,
    };
    use pietto_project_base::_project::project_compiled_schema::{
        Address, CompiledError, SchemaError, Value, selected_relations,
    };
    use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
    use std::sync::Arc;
    type Map<K, V> = indexmap::IndexMap<K, V>;
    let key_error = || SchemaError::Python("KeyError");
    let type_error = || SchemaError::Python("TypeError");
    let at = |value: &Value| value.address().cloned().ok_or_else(key_error);

    pietto_qbir::_project::project_query_block_ir_verification::verify_compiled_query_block_ir(
        port, ir,
    )?;
    let (completed, refs) = (&ir.completed, &ir.references);
    let records = &completed.root.records;
    let reference = |address: &Address| refs.get(address).cloned().ok_or_else(key_error);
    let query = &completed.root.description.query;
    let active = selected_relations(records, records.get(query).ok_or_else(key_error)?)?;
    let is_active = |r: &CompiledIRReference| {
        active.contains(&Value::Address(Address::new(&r.kind, r.position)))
    };
    let facts: Map<&Address, _> = completed.facts.iter().map(|f| (&*f.address, f)).collect();
    let declarations: std::collections::HashSet<&Address> =
        completed.declarations.iter().map(|d| &*d.address).collect();
    let mut ports: Map<Arc<Address>, Arc<CompiledSQLPort>> = Map::new();
    for operator in &ir.operators {
        for f in &operator.fields {
            let address = Address::new(&f.r#ref.kind, f.r#ref.position);
            ports.insert(
                Arc::new(address),
                Arc::new(CompiledSQLPort {
                    r#ref: f.r#ref.clone(),
                    owner: operator.r#ref.clone(),
                    field: f.clone(),
                    identity: Arc::new(CompiledPortIdentity {
                        name: f.evidence.name.clone(),
                    }),
                    producer_port: None,
                }),
            );
        }
    }
    let definitions = ir
        .operators
        .iter()
        .map(|o| {
            Arc::new(CompiledSQLDefinition {
                r#ref: o.r#ref.clone(),
                entry: o.clone(),
                exports: o
                    .fields
                    .iter()
                    .map(|f| ports[&Address::new(&f.r#ref.kind, f.r#ref.position)].clone())
                    .collect(),
            })
        })
        .collect();
    let sources = ir
        .operators
        .iter()
        .filter(|o| {
            o.kind == "source" && active.contains(&Value::Address(o.record.address.clone()))
        })
        .map(|o| {
            Arc::new(CompiledSQLSource {
                r#ref: o.r#ref.clone(),
                source: o.clone(),
            })
        })
        .collect();
    let mut primitives: Map<Arc<Address>, Arc<CompiledExpressionPrimitive>> = Map::new();
    for (address, fact) in &facts {
        if matches!(address.kind.as_str(), "literal" | "operation" | "read") {
            primitives.insert(
                fact.address.clone(),
                Arc::new(CompiledExpressionPrimitive {
                    value: fact.value.clone(),
                    operator: fact.operator.as_ref().map(|(_, token)| token.clone()),
                    negated: fact
                        .operator
                        .as_ref()
                        .is_some_and(|(r, t)| r == "null_test" && t == "is_not_null"),
                }),
            );
        }
    }
    for address in records.keys() {
        if matches!(address.kind.as_str(), "null_literal" | "parameter_read") {
            primitives.insert(
                address.clone(),
                Arc::new(CompiledExpressionPrimitive {
                    value: crate::_project::project_sql_emission_parameters::PyValue::None,
                    operator: None,
                    negated: false,
                }),
            );
        }
    }
    // shortcut: checked records hold typed parameter fields; any other value is a TypeError here
    // where Python would build the parameter and fail later.
    let mut query_parameters: Map<Address, Arc<CompiledQueryParameter>> = Map::new();
    for r in records.values().filter(|r| r.address.kind == "parameter") {
        let (Value::Int(ordinal), Value::Str(label), Value::Str(tag), Value::Bool(nullable)) = (
            r.get("ordinal")?,
            r.get("label")?,
            r.get("tag")?,
            r.get("nullable")?,
        ) else {
            return Err(type_error());
        };
        let decimal = match r.get("decimal")? {
            Value::None => None,
            Value::Tuple(pair) => match pair.as_slice() {
                [Value::Int(precision), Value::Int(scale)] => Some((*precision, *scale)),
                _ => return Err(type_error()),
            },
            _ => return Err(type_error()),
        };
        query_parameters.insert(
            r.address.clone(),
            Arc::new(CompiledQueryParameter {
                ordinal: *ordinal,
                label: label.clone(),
                tag: tag.clone(),
                nullable: *nullable,
                decimal,
            }),
        );
    }
    let mut identities: Map<Arc<Address>, Arc<CompiledExpressionIdentity>> = Map::new();
    for (address, fact) in &facts {
        let (true, Some((role, token))) = (address.kind == "operation", &fact.operator) else {
            continue;
        };
        identities.insert(
            fact.address.clone(),
            Arc::new(CompiledExpressionIdentity {
                r#ref: reference(address)?,
                value_type: fact.value_type.clone(),
                expression: Arc::new(CompiledExpressionSyntax {
                    operator: Some(token.clone()),
                    negated: matches!(
                        (role.as_str(), token.as_str()),
                        ("membership", "not_in") | ("null_test", "is_not_null")
                    ),
                }),
                callee_symbol: (role == "scalar_call").then(|| {
                    Arc::new(pietto_ir::ir::model::SymbolId {
                        namespace: pietto_ir::ir::model::SymbolNamespace::Callable,
                        name: token.clone(),
                    })
                }),
            }),
        );
    }
    let mut sites: Map<Address, Arc<CompiledLiteralSite>> = Map::new();
    for record in records.values().filter(|r| r.address.kind == "site") {
        let site = Value::Address(record.address.clone());
        let literals_here = [
            records.with("literal", "site", &site)?,
            records.with("null_literal", "site", &site)?,
        ]
        .concat();
        let [literal] = literals_here.as_slice() else {
            return Err(CompiledError::new("COMPILED_PLAN_SITE").into());
        };
        let r#ref = reference(&record.address)?;
        if !declarations.contains(&at(record.get("owner")?)?) {
            return Err(key_error());
        }
        let position = CompiledLiteralPosition {
            // shortcut: the declaration occurrence is looked up (KeyError) but not kept; no
            // reader of a compiled literal position reads its owner.
            owner: crate::py::Object,
            role: compiled_member(
                record.get("role")?,
                ProjectSQLLiteralRole::ALL,
                ProjectSQLLiteralRole::value,
            )?,
            literal: primitives
                .get(&literal.address)
                .cloned()
                .ok_or_else(key_error)?,
            expression: reference(&literal.address)?,
            ancestry: record.get("ancestry")?.clone(),
        };
        let disposition = compiled_member(
            record.get("disposition")?,
            ProjectSQLLiteralDisposition::ALL,
            ProjectSQLLiteralDisposition::value,
        )?;
        let reason = match record.get("reason")? {
            Value::None => None,
            reason => Some(compiled_member(
                reason,
                ProjectSQLLiteralReason::ALL,
                ProjectSQLLiteralReason::value,
            )?),
        };
        sites.insert(
            record.address.clone(),
            Arc::new(CompiledLiteralSite {
                r#ref,
                position: Arc::new(position),
                disposition,
                reason,
            }),
        );
    }
    let mut slots: Map<Address, Arc<CompiledLiteralSlot>> = Map::new();
    let mut literal_slots: Map<Value, Arc<CompiledLiteralSlot>> = Map::new();
    for record in records.values().filter(|r| r.address.kind == "slot") {
        let slot = Arc::new(CompiledLiteralSlot {
            r#ref: reference(&record.address)?,
            site: sites
                .get(&at(record.get("site")?)?)
                .cloned()
                .ok_or_else(key_error)?,
            tag: compiled_member(
                record.get("tag")?,
                ProjectSQLLiteralTag::ALL,
                ProjectSQLLiteralTag::value,
            )?,
            decimal:
                pietto_project_core::_project::project_completed_semantics::compiled_slot_digits(
                    records, record,
                )?,
        });
        slots.insert(record.address.clone(), slot.clone());
        literal_slots.insert(record.get("literal")?.clone(), slot);
    }
    let mut expressions: Map<Arc<Address>, CompiledPlanValue> = Map::new();
    for (address, primitive) in &primitives {
        let fact = facts.get(&**address).ok_or_else(key_error)?;
        let r#ref = reference(address)?;
        let value_type = fact.value_type.clone();
        let expression = primitive.clone();
        let operands = fact
            .operands
            .iter()
            .map(|a| reference(a))
            .collect::<Result<Vec<_>, _>>()?;
        let value = if let Some(slot) = literal_slots.get(&Value::Address((**address).clone())) {
            CompiledPlanValue::CompiledBoundLiteral(Arc::new(CompiledBoundLiteral {
                r#ref: r#ref.clone(),
                value_type,
                expression,
                operands,
                r#use: Arc::new(CompiledBindUse {
                    slot: slot.clone(),
                    expression: r#ref,
                }),
            }))
        } else if address.kind == "parameter_read" {
            let declared = records
                .get(&**address)
                .ok_or_else(key_error)?
                .get("parameter")?;
            CompiledPlanValue::CompiledParameterRead(Arc::new(CompiledParameterRead {
                r#ref,
                value_type,
                expression,
                operands,
                parameter: query_parameters
                    .get(&at(declared)?)
                    .cloned()
                    .ok_or_else(key_error)?,
            }))
        } else if matches!(address.kind.as_str(), "literal" | "null_literal") {
            CompiledPlanValue::CompiledLiteral(Arc::new(CompiledLiteral {
                r#ref,
                value_type,
                expression,
                operands,
            }))
        } else {
            CompiledPlanValue::CompiledPlanValueBase(Arc::new(CompiledPlanValueBase {
                r#ref,
                value_type,
                expression,
                operands,
            }))
        };
        expressions.insert(address.clone(), value);
    }
    let family = records
        .get(&Address::new("target", 0))
        .ok_or_else(key_error)?
        .get("family")?;
    // `PHYSICAL[family]`: a non-str or unknown family is a KeyError in the loop and allocate_uses'
    // ValueError without one.
    let family = match family {
        Value::Str(name) => name.as_str(),
        _ => "",
    };
    let known_family = PHYSICAL.iter().any(|(name, _)| *name == family);
    let native_records: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "native_use")
        .collect();
    let mut occurrences: Vec<(Original, Option<&str>)> = Vec::new();
    for record in &native_records {
        let owner = records
            .get(&at(record.get("slot")?)?)
            .ok_or_else(key_error)?;
        if owner.address.kind == "parameter_read" {
            let read = expressions.get(&owner.address).ok_or_else(key_error)?;
            let CompiledPlanValue::CompiledParameterRead(parameter_read) = read else {
                return Err(SchemaError::Python("AttributeError"));
            };
            if !known_family {
                return Err(key_error());
            }
            occurrences.push((
                Original::Compiled(read.clone()),
                parameter_physical(family, &parameter_read.parameter.tag),
            ));
            continue;
        }
        let expression = expressions
            .get(&at(owner.get("literal")?)?)
            .ok_or_else(key_error)?;
        let Value::Str(tag) = owner.get("tag")? else {
            return Err(key_error());
        };
        let carrier = physical(family, tag).ok_or_else(key_error)?;
        occurrences.push((Original::Compiled(expression.clone()), Some(carrier)));
    }
    let native = allocate_uses(
        &pietto_ast::ast_nodes::Ast::new(),
        family,
        &occurrences,
        occurrences.len() as i64,
    )
    .map_err(|error| SchemaError::Python(error.class))?;
    for (actual, described) in native.iter().zip(&native_records) {
        if Value::Int(actual.ordinal) != *described.get("ordinal")?
            || Value::Int(actual.server_index) != *described.get("index")?
            || Value::str(&actual.physical_type) != *described.get("physical")?
        {
            return Err(CompiledError::new("COMPILED_PLAN_USES").into());
        }
    }
    let envelope = Arc::new(CompiledFixedEnvelope {
        values: slots
            .values()
            .map(|slot| {
                Arc::new(CompiledFixedValue {
                    slot: slot.clone(),
                    tag: slot.tag,
                    value: slot.site.position.literal.value.clone(),
                })
            })
            .collect(),
    });
    let scope_ref = |kind: &str, position: usize| {
        Arc::new(CompiledIRReference {
            scope: pietto_project_core::py::Object,
            kind: kind.to_owned(),
            position: position as i64,
        })
    };
    let mut obligations: Vec<Arc<CompiledSQLSingleMatch>> = Vec::new();
    let mut proof_images: Vec<Arc<CompiledSQLSingleMatchProof>> = Vec::new();
    let block: Arc<dyn pietto_project_core::ports::CompiledIrBlock> = ir.clone();
    for (position, assessment) in
        pietto_project_core::_project::project_single_match::assess_compiled_requests(&*block)?
            .into_iter()
            .enumerate()
    {
        let obligation_ref = scope_ref("single_match", position);
        // Pre-order: each proof node with its path and its parent's path.
        let mut proof_nodes = Vec::new();
        let mut pending: Vec<(Vec<usize>, Option<Vec<usize>>, _)> = assessment
            .proofs
            .iter()
            .enumerate()
            .rev()
            .map(|(i, proof)| (vec![i], None, proof.clone()))
            .collect();
        while let Some((path, parent, proof)) = pending.pop() {
            pending.extend(proof.children.iter().enumerate().rev().map(|(i, child)| {
                let mut child_path = path.clone();
                child_path.push(i);
                (child_path, Some(path.clone()), child.clone())
            }));
            proof_nodes.push((path, parent, proof));
        }
        let proof_refs: std::collections::HashMap<Vec<usize>, Arc<CompiledIRReference>> =
            proof_nodes
                .iter()
                .enumerate()
                .map(|(i, (path, _, _))| {
                    (
                        path.clone(),
                        scope_ref("single_match_proof", proof_images.len() + i),
                    )
                })
                .collect();
        for (path, parent, proof) in &proof_nodes {
            proof_images.push(Arc::new(CompiledSQLSingleMatchProof {
                r#ref: proof_refs[path].clone(),
                obligation: obligation_ref.clone(),
                parent: parent.as_ref().map(|p| proof_refs[p].clone()),
                source: proof.clone(),
                joins: proof
                    .boundaries
                    .iter()
                    .map(&reference)
                    .collect::<Result<_, _>>()?,
                children: (0..proof.children.len())
                    .map(|i| {
                        let mut child = path.clone();
                        child.push(i);
                        proof_refs[&child].clone()
                    })
                    .collect(),
            }));
        }
        let input_pairs = assessment
            .input_pairs
            .iter()
            .map(|pair| {
                pair.tuple()
                    .ok_or_else(type_error)?
                    .iter()
                    .map(|a| reference(&at(a)?))
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<_, _>>()?;
        obligations.push(Arc::new(CompiledSQLSingleMatch {
            r#ref: obligation_ref,
            request: assessment.request.clone(),
            joins: assessment
                .joins
                .iter()
                .map(&reference)
                .collect::<Result<_, _>>()?,
            input_pairs,
            proofs: (0..assessment.proofs.len())
                .map(|i| proof_refs[&vec![i]].clone())
                .collect(),
            downstream_enforcement_required: assessment.downstream_enforcement_required(),
            assessment,
        }));
    }
    let aggregate_evidence =
        pietto_project_core::_project::project_joined_aggregation::build_compiled_aggregate_evidence(
            &block,
        )?;
    let mut aggregate_risks = Vec::new();
    for evidence in &aggregate_evidence {
        for risk in evidence.risks() {
            aggregate_risks.push(Arc::new(CompiledSQLAggregateRisk {
                r#ref: scope_ref("aggregate_risk", aggregate_risks.len()),
                aggregation: evidence.stage.r#ref().clone(),
                source: risk,
            }));
        }
    }
    let entry = records.get(query).ok_or_else(key_error)?;
    let exports = entry
        .get("exports")?
        .tuple()
        .ok_or_else(type_error)?
        .iter()
        .map(|p| ports.get(&at(p)?).cloned().ok_or_else(key_error))
        .collect::<Result<_, _>>()?;
    let literal_policy = compiled_member(
        records
            .get(&Address::new("policy", 0))
            .ok_or_else(key_error)?
            .get("literal_policy")?,
        ProjectSQLLiteralPolicy::ALL,
        ProjectSQLLiteralPolicy::value,
    )?;
    let window_policies = crate::_project::project_sql_plan_windows::compiled_window_policies(
        records,
        refs,
        &primitives,
    )?;
    let semantic_references =
        crate::_project::project_sql_plan_requirements::compiled_semantic_references(
            &crate::py::Object,
            records,
        )?;
    let collects = compiled_collects(records, refs)?;
    let unnests = compiled_unnests(records, refs)?;
    Ok(Arc::new(CompiledSQLPlan {
        proven: Default::default(),
        ir: ir.clone(),
        scope: crate::py::Object,
        references: refs.clone(),
        definitions,
        sources,
        exports,
        ports,
        expressions,
        expression_identities: identities,
        literal_policy,
        literal_sites: sites.into_values().collect(),
        literal_slots: slots.into_values().collect(),
        fixed_envelope: envelope,
        parameter_uses: native,
        single_matches: obligations
            .iter()
            .filter(|o| o.joins.iter().any(|j| is_active(j)))
            .cloned()
            .collect(),
        single_match_proofs: proof_images
            .iter()
            .filter(|p| p.joins.iter().any(|j| is_active(j)))
            .cloned()
            .collect(),
        all_single_matches: obligations,
        all_single_match_proofs: proof_images,
        aggregate_evidence,
        aggregate_risks,
        window_policies,
        semantic_references,
        parameters: query_parameters.into_values().collect(),
        collects,
        unnests,
    }))
}

#[cfg(test)]
mod compiled_reader_tests {
    use super::*;
    use pietto_project_base::_project::project_compiled_schema::{Address, Record, Records, Value};
    use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
    use std::sync::Arc;

    fn at(kind: &str, position: i64) -> Address {
        Address {
            kind: kind.to_owned(),
            position,
        }
    }

    #[test]
    fn collect_and_unnest_records_read_their_exact_neighbours() {
        let a = |kind: &str, position| Value::Address(at(kind, position));
        let s = |text: &str| Value::Str(text.to_owned());
        let rows = [
            (
                at("operation", 0),
                vec![
                    Value::Tuple(vec![s("collect"), s("collect")]),
                    Value::Tuple(vec![]),
                    Value::None,
                    Value::None,
                ],
            ),
            (
                at("expression_block_use", 0),
                vec![a("operation", 0), a("block", 0), a("block", 1), Value::None],
            ),
            (
                at("port", 0),
                vec![
                    a("block", 0),
                    Value::Int(0),
                    s("items"),
                    a("operation", 0),
                    Value::None,
                ],
            ),
            (
                at("port", 1),
                vec![
                    a("block", 1),
                    Value::Int(0),
                    s("x"),
                    Value::None,
                    Value::None,
                ],
            ),
            (
                at("capture_use", 0),
                vec![
                    a("expression_block_use", 0),
                    Value::Int(0),
                    Value::Tuple(vec![]),
                ],
            ),
            (
                at("unnest", 0),
                vec![
                    a("block", 0),
                    Value::Int(3),
                    a("port", 0),
                    Value::Tuple(vec![a("port", 1)]),
                    Value::Tuple(vec![]),
                    Value::Tuple(vec![]),
                ],
            ),
        ];
        let records: Records = rows
            .iter()
            .map(|(address, values)| {
                (
                    address.clone(),
                    Record {
                        address: address.clone(),
                        values: values.clone(),
                    },
                )
            })
            .collect();
        let mut refs = CompiledRefs::new();
        for address in rows
            .iter()
            .map(|(a, _)| a.clone())
            .chain([at("block", 0), at("block", 1)])
        {
            let value = Arc::new(CompiledIRReference {
                scope: pietto_project_core::py::Object,
                kind: address.kind.clone(),
                position: address.position,
            });
            refs.insert(Arc::new(address), value);
        }
        let name = |r: &Arc<CompiledIRReference>| format!("{}{}", r.kind, r.position);
        let collects = compiled_collects(&records, &refs).unwrap();
        let [collect] = collects.as_slice() else {
            panic!("one collect")
        };
        assert_eq!(
            [
                &collect.r#ref,
                &collect.block,
                &collect.export,
                &collect.r#use,
                &collect.producer
            ]
            .map(name),
            [
                "operation0",
                "block0",
                "port0",
                "expression_block_use0",
                "block1"
            ]
        );
        assert_eq!(
            collect.children.iter().map(name).collect::<Vec<_>>(),
            ["port1"]
        );
        assert_eq!(
            collect.captures.iter().map(name).collect::<Vec<_>>(),
            ["capture_use0"]
        );
        let unnests = compiled_unnests(&records, &refs).unwrap();
        let [unnest] = unnests.as_slice() else {
            panic!("one unnest")
        };
        assert_eq!(
            (unnest.position, name(&unnest.collect), name(&unnest.source)),
            (3, "operation0".to_owned(), "port0".to_owned())
        );
        assert_eq!(
            unnest.fields.iter().map(name).collect::<Vec<_>>(),
            ["port1"]
        );
    }
}
