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
    let root = bundle.root();
    if root.completed.listed || (diagnostics.iter()).all(|item| item.severity == Severity::Error) {
        return diagnostics.to_vec();
    }
    // Where each other table, query or rule of a module starts, with its end.
    let mut others: HashMap<_, BTreeMap<(i64, i64), (i64, i64)>> = HashMap::new();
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

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan.py:317`
    ProjectSQLPlanBlockerKind {
        /// `EXPRESSION_EVIDENCE`
        ExpressionEvidence = "expression_evidence_unavailable",
        /// `CALL_AUTHORITY`
        CallAuthority = "call_authority_unavailable",
        /// `SEMANTIC_RESULT_UNSUCCESSFUL`
        SemanticResultUnsuccessful = "semantic_result_unsuccessful",
        /// `ACTIVE_OUTPUT_UNAVAILABLE`
        ActiveOutputUnavailable = "active_output_unavailable",
        /// `STATIC_SOURCE_UNAVAILABLE`
        StaticSourceUnavailable = "static_source_unavailable",
        /// `JOIN`
        Join = "join",
        /// `GROUP`
        Group = "group",
        /// `SATISFYING`
        Satisfying = "satisfying",
        /// `WINDOW`
        Window = "window",
        /// `QUALIFY`
        Qualify = "qualify",
        /// `DISTINCT`
        Distinct = "distinct",
        /// `ORDER`
        Order = "order",
        /// `LIMIT`
        Limit = "limit",
        /// `SET_OPERATION`
        SetOperation = "set_operation",
        /// `IR_STAGE`
        IrStage = "ir_stage",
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
pyvalue::identity_eq!(ProjectSQLPlanBlocker);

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

mod records;
pub use records::{
    ProjectSQLBindings, ProjectSQLBoundary, ProjectSQLBoundaryReason, ProjectSQLCapture,
    ProjectSQLCause, ProjectSQLDefinition, ProjectSQLDemand, ProjectSQLExportRepresentationDemand,
    ProjectSQLExpressionBlockUse, ProjectSQLInputEdge, ProjectSQLInputUse, ProjectSQLOrigin,
    ProjectSQLOriginEvidence, ProjectSQLOriginProvenance, ProjectSQLOriginRole, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPlanRefKind, ProjectSQLPlanScope, ProjectSQLPlanUnavailable,
    ProjectSQLPort, ProjectSQLProjection, ProjectSQLSelectBlock, ProjectSQLSourceBinding,
    ProjectSQLSourceRealizationDemand, ProjectSQLSymbol, ProjectSQLSymbolNamespace,
    capture_stage_ports, lateral_capture_ports, read_expression,
};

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
pyvalue::identity_eq!(ProjectSQLBlockContext);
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
mod builder;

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
pyvalue::identity_eq!(CompiledPortIdentity);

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
pyvalue::identity_eq!(CompiledSQLPort);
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
pyvalue::identity_eq!(CompiledSQLDefinition);

/// py: `_project/project_sql_plan.py:5502`
pub struct CompiledSQLSource {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub source: std::sync::Arc<pietto_qbir::_project::project_query_block_ir::CompiledIROperator>,
}
pyvalue::identity_eq!(CompiledSQLSource);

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
pyvalue::identity_eq!(CompiledLiteralPosition);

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
pyvalue::identity_eq!(CompiledLiteralSite);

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
pyvalue::identity_eq!(CompiledLiteralSlot);

/// py: `_project/project_sql_plan.py:5532`
#[derive(Debug)]
pub struct CompiledBindUse {
    pub slot: std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>,
    pub expression: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
}
pyvalue::identity_eq!(CompiledBindUse);

/// py: `_project/project_sql_plan.py:5538`
#[derive(Debug)]
pub struct CompiledFixedValue {
    pub slot: std::sync::Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>,
    pub tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
    pub value: crate::_project::project_sql_emission_parameters::PyValue,
}
pyvalue::identity_eq!(CompiledFixedValue);

/// py: `_project/project_sql_plan.py:5545`
#[derive(Debug)]
pub struct CompiledFixedEnvelope {
    pub values: Vec<std::sync::Arc<crate::_project::project_sql_plan::CompiledFixedValue>>,
}
pyvalue::identity_eq!(CompiledFixedEnvelope);

/// py: `_project/project_sql_plan.py:5550`
#[derive(Debug)]
pub struct CompiledExpressionSyntax {
    pub operator: Option<String>,
    pub negated: bool,
}
pyvalue::identity_eq!(CompiledExpressionSyntax);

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
pyvalue::identity_eq!(CompiledExpressionIdentity);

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
pyvalue::identity_eq!(CompiledSQLSingleMatch);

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
pyvalue::identity_eq!(CompiledSQLSingleMatchProof);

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
pyvalue::identity_eq!(CompiledSQLAggregateRisk);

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
pyvalue::identity_eq!(CompiledSQLCollect);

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
pyvalue::identity_eq!(CompiledSQLUnnest);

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
pyvalue::identity_eq!(CompiledSQLPlan);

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
