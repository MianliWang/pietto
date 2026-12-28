//! Mirror of `pietto._project.project_sql_emission` (`src/pietto/_project/project_sql_emission.py`, 1322 lines; Pietto 191f0eed).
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

use std::borrow::Cow;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr, Id, LiteralExpr, LiteralValue, Span};
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable;
use pietto_project_core::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use pietto_project_core::_project::project_once::{model_reads, query_members};
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle;
use pietto_semantic::semantic::member_reads::{MeasureRead, QueryReads};
use pyvalue::json::{Key, Value};
use pyvalue::{PyError, PyInt, PyStr};

use crate::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, CODES, InputError, MAX_SQL_BYTES, Preparation, PreparedEmission,
    ResourceLimits, canonical, canonical_bytes, prepare_project_sql_emission,
};
use std::collections::HashMap;

use crate::_project::project_sql_emission_aggregation::{
    AggregateOrigin, AggregateProjectionColumn,
};
use crate::_project::project_sql_emission_ast::{
    GeneratedRequirement, OrCompiled, OriginalRequirement, Producer, RowBody, RowColumn, SQLSymbol,
    Subject as AstSubject, Unit, ValueItem, query_units, statement_units, terminal_ref,
};
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_nested::CollectLateral;
use crate::_project::project_sql_emission_results::{PortObject, ResultStage};
use crate::_project::project_sql_emission_rows::{
    self as rows, PlanRef, Realization, RowValue, StageColumn,
};
use crate::_project::project_sql_emission_sets::SetBody;
use crate::_project::project_sql_emission_suggestions::blocker_suggestion;
use crate::_project::project_sql_emission_values::ValuesBody;
use crate::_project::project_sql_emission_windows::{WindowOrigin, WindowProjectionColumn};
use pietto_plan::_project::project_sql_emission_parameters::{
    Fixed, LiteralOrigin, NativeUse, OriginPort, Original, OriginalRef, Parameter, PyValue, Site,
    Slot, ValueNode, leaf_digits, representation, tag_of, value_nodes, wire_value,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlan, ProjectSQLPlanRef as Ref, planned_relations, relation_spans,
    statement_diagnostics,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_literals::{
    ProjectSQLFixedLiteralValue, ProjectSQLLiteralSlot,
};
use pietto_plan::_project::project_sql_plan_nested::ProjectSQLCollect;

pub(super) mod advice;

/// py: `_project/project_sql_emission.py:70`
pub const FORMAT: &str = "pietto.sql-emission.v1";

/// py: `_project/project_sql_emission.py:73`
pub const PARAMETERIZED_FORMAT: &str = "pietto.sql-emission.v2";

/// py: `_project/project_sql_emission.py:74`
pub const REPR_SCALAR_LIMIT: usize = 32;

/// py: `_project/project_sql_emission.py:77`: a status bounded before it is escaped (a Rust
/// status is always a `str`, so Python's `"?"` for another type never occurs).
pub fn _repr_scalar(value: &str) -> String {
    if value.chars().count() > REPR_SCALAR_LIMIT {
        let head: String = value.chars().take(REPR_SCALAR_LIMIT).collect();
        return pyvalue::repr::repr_str(&PyStr::from(head + "..."));
    }
    pyvalue::repr::repr_str(&PyStr::from(value))
}

/// py: `_project/project_sql_emission.py:87` (a Rust collection is always the exact tuple).
pub fn _repr_count<T>(value: &[T]) -> usize {
    value.len()
}

/// The methods of [`EmissionArtifact`], apart from its `Send + Sync`: for a vtable rustc proves
/// a trait's own supertraits with its new trait solver, which takes four minutes over the project
/// record graph; a trait without methods has no such check (engineering lesson BT-1).
pub trait EmissionArtifactMethods {
    /// py: line 103. A subclass that keeps its own fields (exec's `GuardedArtifact`) gives its
    /// own; this default is the base summary's shape with no counts.
    fn __repr__(&self) -> String {
        "EmissionArtifact(request=..., ast=..., rendered=...)".to_owned()
    }
    /// `artifact.rendered`.
    ///
    /// shortcut: a subclass that has not typed its fields yet (exec's `GuardedArtifact`)
    /// raises AttributeError here; implement it with the field.
    fn rendered(&self) -> &Arc<crate::_project::project_sql_emission_rendering::RenderedSQL> {
        panic!("AttributeError: rendered")
    }
    /// `type(artifact) is EmissionArtifact`: the base class's own instance.
    fn base(&self) -> Option<&EmissionArtifactBase> {
        None
    }
    /// The base fields read as attributes (`artifact.request`, `.ast`, ...): the base class's
    /// own instance or a subclass that keeps them (exec's `GuardedArtifact`).
    fn fields(&self) -> Option<&EmissionArtifactBase> {
        self.base()
    }
}
/// py: `_project/project_sql_emission.py:94`
pub trait EmissionArtifact: EmissionArtifactMethods + Send + Sync {}
/// The base class's own instances; `arena` is the project arena its plan nodes live in.
pub struct EmissionArtifactBase {
    pub arena: Arc<Ast>,
    pub request: std::sync::Arc<crate::_project::project_sql_emission_contract::PreparedEmission>,
    pub ast: crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    pub rendered: std::sync::Arc<crate::_project::project_sql_emission_rendering::RenderedSQL>,
    pub original_requirements: Vec<OriginalRequirement>,
    pub generated_requirements: Vec<GeneratedRequirement>,
    pub fixed_values: Vec<
        std::sync::Arc<
            pietto_plan::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue,
        >,
    >,
    pub parameter_uses:
        Vec<std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::NativeUse>>,
    /// Set once `_verify_base_structure` found nothing against its own request.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
impl EmissionArtifact for EmissionArtifactBase {}
impl EmissionArtifactMethods for EmissionArtifactBase {
    fn __repr__(&self) -> String {
        format!(
            "EmissionArtifact(request=..., ast=..., rendered=..., original_requirements=<{}>, \
             generated_requirements=<{}>, fixed_values=<{}>, parameter_uses=<{}>)",
            self.original_requirements.len(),
            self.generated_requirements.len(),
            self.fixed_values.len(),
            self.parameter_uses.len(),
        )
    }
    fn rendered(&self) -> &Arc<crate::_project::project_sql_emission_rendering::RenderedSQL> {
        &self.rendered
    }
    fn base(&self) -> Option<&EmissionArtifactBase> {
        Some(self)
    }
}

/// py: `_project/project_sql_emission.py:116`
pub struct EmissionOutcome {
    pub status: String,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub artifact:
        Option<std::sync::Arc<dyn crate::_project::project_sql_emission::EmissionArtifact>>,
    pub blockers: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Blocker>>,
    pub cli_errors: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::InputError>>,
    pub family: Option<String>,
    /// The public document, where the check of its size wrote it.
    pub written: std::sync::OnceLock<Vec<u8>>,
    /// Set where rule set `v2` changed the program that the statement is of.
    pub changed: std::sync::OnceLock<()>,
}
impl PartialEq for EmissionOutcome {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for EmissionOutcome {}
impl std::hash::Hash for EmissionOutcome {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl EmissionOutcome {
    /// py: line 124
    pub fn __repr__(&self) -> String {
        format!(
            "EmissionOutcome(status={}, diagnostics=<{}>, artifact={}, blockers=<{}>, cli_errors=<{}>)",
            _repr_scalar(&self.status),
            _repr_count(&self.diagnostics),
            if self.artifact.is_some() {
                "present"
            } else {
                "none"
            },
            _repr_count(&self.blockers),
            _repr_count(&self.cli_errors),
        )
    }

    /// `EmissionOutcome(status, diagnostics, blockers=.., cli_errors=.., family=..)`, without a
    /// blocker that only follows from another one: that of a check of Pietto's own records beside
    /// one with a public word, and one without a place beside its like with a place.
    pub fn failure(
        status: &str,
        diagnostics: Vec<Arc<Diagnostic>>,
        mut blockers: Vec<Arc<Blocker>>,
        cli_errors: Vec<Arc<InputError>>,
        family: Option<String>,
    ) -> Self {
        let internal = |blocker: &Blocker| blocker.detail.starts_with("internal_");
        if !blockers.iter().all(|blocker| internal(blocker)) {
            blockers.retain(|blocker| !internal(blocker));
        }
        let mut kept: Vec<Arc<Blocker>> = Vec::with_capacity(blockers.len());
        for blocker in &blockers {
            let placed = |other: &&Arc<Blocker>| {
                other.location.is_some()
                    && (&other.code, &other.detail) == (&blocker.code, &blocker.detail)
                    && _ref(&other.subject) == _ref(&blocker.subject)
            };
            let blocker = match blocker.location {
                None => blockers.iter().find(placed).unwrap_or(blocker),
                Some(_) => blocker,
            };
            if !kept.iter().any(|other| Arc::ptr_eq(other, blocker)) {
                kept.push(Arc::clone(blocker));
            }
        }
        Self {
            status: status.to_owned(),
            diagnostics,
            artifact: None,
            blockers: kept,
            cli_errors,
            family,
            written: Default::default(),
            changed: Default::default(),
        }
    }
}

/// py: `_project/project_sql_emission.py:136`
pub fn emit_project_sql(
    ast: &Arc<Ast>,
    verification: &Arc<ProjectSQLPlanVerification>,
    contract_bytes: &[u8],
    target_request: Option<
        Arc<pietto_plan::_project::project_sql_plan_target_assessment::ProjectSQLTargetRequest>,
    >,
    scalar_meaning: Option<Arc<crate::_project::project_scalar_meaning::ScalarMeaningBundle>>,
) -> Arc<EmissionOutcome> {
    match prepare_project_sql_emission(
        ast,
        verification,
        contract_bytes,
        target_request,
        scalar_meaning,
        false,
    ) {
        Preparation::Failure(request) => Arc::new(EmissionOutcome::failure(
            if request.errors.is_empty() {
                "BLOCKED"
            } else {
                "INPUT_REJECTED"
            },
            request.diagnostics.clone(),
            request.blockers.clone(),
            request.errors.clone(),
            request.family.clone(),
        )),
        Preparation::Prepared(request) => realize_project_sql(ast, &request),
    }
}

/// py: `_project/project_sql_emission.py:156`
pub fn realize_project_sql(
    ast: &Arc<Ast>,
    request: &Arc<PreparedEmission>,
) -> Arc<EmissionOutcome> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission.realize_project_sql",
    );
    let _frame = crate::frames::enter("realize_project_sql");
    use crate::_project::project_sql_emission_ast::structure_limited;
    use crate::_project::project_sql_emission_verification::prepared_current;
    let current = prepared_current(ast, request)
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    if !current {
        return Arc::new(EmissionOutcome::failure(
            "INPUT_REJECTED",
            vec![],
            vec![],
            vec![Arc::new(InputError {
                kind: "emission_selector".into(),
                message: "Invalid prepared emission roots.".into(),
                path: None,
            })],
            None,
        ));
    }
    // Main's derivation lifts no such limit, and its refusal would hide the limit.
    let limited = |outcome: &EmissionOutcome| {
        matches!(&outcome.blockers[..], [blocker]
            if STATEMENT_LIMITS.contains(&blocker.detail.as_str()))
    };
    // Keep the existing blocker precedence of the narrower physical cells.
    let emit = |request: &Arc<PreparedEmission>| {
        crate::_project::project_sql_emission_rows::as_main_if_refused(
            request,
            || {
                let mut same_tests = false;
                let outcome = realize_prepared(ast, request, &mut same_tests);
                (outcome, same_tests)
            },
            |(outcome, _)| outcome.status == "BLOCKED" && !limited(outcome),
            |(outcome, _)| structure_limited(&outcome.blockers),
        )
    };
    let (mut outcome, same_tests) = emit(request);
    if request.early && limited(&outcome) && !same_tests {
        // The tests that the SQL makes earlier than the query can take it past such a limit.
        outcome = emit(&Arc::new(PreparedEmission {
            early: false,
            ..(**request).clone()
        }))
        .0;
    }
    Arc::new(EmissionOutcome {
        status: outcome.status.clone(),
        diagnostics: outcome.diagnostics.clone(),
        artifact: outcome.artifact.clone(),
        blockers: outcome.blockers.clone(),
        cli_errors: outcome.cli_errors.clone(),
        family: Some(request.family.clone()),
        written: outcome.written.clone(),
        changed: outcome.changed.clone(),
    })
}

/// `--rewrite-rules` on a PostgreSQL statement (Phase88 88A, D21): `default` is the default
/// emission's outcome (`realize_project_sql` of `request`, realized first), whose document is the
/// outcome unless it is VERIFIED; only then the rewriter, the independent check of its
/// certificates and the rewritten statement's emission, whose verifiers read the records. A
/// refused certificate is an internal error with nothing emitted, never a fallback.
pub fn realize_project_sql_rewritten(
    ast: &Arc<Ast>,
    request: &Arc<PreparedEmission>,
    default: Arc<EmissionOutcome>,
    rule_set: pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRuleSet,
) -> Arc<EmissionOutcome> {
    use pietto_plan::_project::project_sql_plan_rewrites::{
        check_project_sql_rewrite, rewrite_project_sql_plan,
    };
    if default.status != "VERIFIED" {
        return default;
    }
    let plan = request
        .plan()
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    #[cfg(feature = "forge-hooks")]
    let rewrite_project_sql_plan = {
        use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
        use pietto_plan::_project::project_sql_plan_rewrites::{
            ProjectSQLRewrite, ProjectSQLRewriteRuleSet,
        };
        crate::_project::forge_hooks::hook::<
            fn(&Ast, &ProjectSQLPlan, ProjectSQLRewriteRuleSet) -> Arc<ProjectSQLRewrite>,
        >("emission.rewrite_project_sql_plan")
        .unwrap_or(rewrite_project_sql_plan)
    };
    let rewrite = rewrite_project_sql_plan(ast, &plan, rule_set);
    if rewrite.records.is_empty() {
        return default;
    }
    if let Err(refusal) = check_project_sql_rewrite(ast, &plan, &rewrite) {
        panic!("RuntimeError: rewrite certificate refused ({refusal:?})");
    }
    let rewritten = Arc::new(PreparedEmission {
        rewrite: Some(rewrite),
        ..(**request).clone()
    });
    // The default's own path, so a statement that verifies only as main is rewritten as main.
    rewritten_or_default(default, &realize_project_sql(ast, &rewritten))
}

/// A rewritten statement's outcome: VERIFIED, or the default document when the rewritten
/// statement passes a contract limit (PIE-B1007: SQL bytes, generated structure or artifact
/// bytes), so the outcome stays the default's; any other refusal is an internal error.
pub fn rewritten_or_default(
    default: Arc<EmissionOutcome>,
    rewritten: &EmissionOutcome,
) -> Arc<EmissionOutcome> {
    match rewritten.status.as_str() {
        "VERIFIED" => Arc::new(EmissionOutcome {
            status: rewritten.status.clone(),
            diagnostics: rewritten.diagnostics.clone(),
            artifact: rewritten.artifact.clone(),
            blockers: vec![],
            cli_errors: vec![],
            family: default.family.clone(),
            written: Default::default(),
            changed: Default::default(),
        }),
        "BLOCKED"
            if !rewritten.blockers.is_empty()
                && rewritten.blockers.iter().all(|b| b.code == "PIE-B1007") =>
        {
            default
        }
        status => {
            let refused: Vec<_> = (rewritten.blockers.iter())
                .map(|b| format!("{} {}", b.code, b.detail))
                .collect();
            panic!("RuntimeError: rewritten emission refused ({status}: {refused:?})")
        }
    }
}

/// A refused emission: `EmissionOutcome("BLOCKED", diagnostics, blockers=...)`.
fn blocked(diagnostics: &[Arc<Diagnostic>], blockers: Vec<Arc<Blocker>>) -> Arc<EmissionOutcome> {
    Arc::new(EmissionOutcome::failure(
        "BLOCKED",
        diagnostics.to_vec(),
        blockers,
        vec![],
        None,
    ))
}

/// `(Blocker(code, detail),)`.
fn one(code: &str, detail: &str) -> Vec<Arc<Blocker>> {
    vec![Arc::new(Blocker::new(
        code,
        detail,
        BlockerSubject::Other,
        None,
    ))]
}

/// The size limit that the texts of the plan's Text literals pass by themselves. A read of a
/// constant shares its text up to the plan; the SQL tree copies it for each read, which could
/// take gigabytes before the SQL is measured.
pub(crate) fn literal_text_excess(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    limits: &ResourceLimits,
) -> Option<&'static str> {
    let size = |literal: Id<LiteralExpr>| match &ast.get(literal).value {
        LiteralValue::Str(text) => text.len() as i64,
        _ => 0,
    };
    let (mut written, mut bound) = (0, 0);
    for expression in &plan.expressions {
        match expression {
            ProjectSQLExpression::ProjectSQLLiteral(e) => written += size(e.expression),
            ProjectSQLExpression::ProjectSQLBoundLiteral(e) => bound += size(e.expression),
            _ => {}
        }
    }
    // The plan holds a window's literal arguments apart, and none of them is ever bound.
    for argument in &plan.window_arguments {
        if let Expr::LiteralExpr(literal) = argument.expression {
            written += size(literal);
        }
    }
    if written > limits.sql_bytes {
        Some("sql_byte_limit_exceeded")
    } else if bound > limits.artifact_bytes {
        Some("artifact_byte_limit_exceeded")
    } else {
        None
    }
}

/// A malformed tree cannot produce a partial artifact or be treated as
/// a size refusal eligible for a rewrite fallback.
fn render_failure(
    diagnostics: &[Arc<Diagnostic>],
    error: &pietto_plan::_project::project_sql_plan::Raised,
) -> Arc<EmissionOutcome> {
    use crate::_project::project_sql_emission_rendering::{SQLCopyLimit, SQLSizeLimit};
    if error.class == SQLSizeLimit::CLASS {
        blocked(diagnostics, one("PIE-B1007", "sql_byte_limit_exceeded"))
    } else if error.class == SQLCopyLimit::CLASS {
        blocked(
            diagnostics,
            one("PIE-B1007", "relation_copy_limit_exceeded"),
        )
    } else {
        blocked(
            diagnostics,
            one("PIE-B1008", "internal_plan_ast_correspondence"),
        )
    }
}

/// The limits that refuse a finished statement: the byte limits, then [`server_limit_blocker`]'s.
const STATEMENT_LIMITS: &[&str] = &[
    "sql_byte_limit_exceeded",
    "artifact_byte_limit_exceeded",
    "merged_expression_limit_exceeded",
    "select_nesting_limit_exceeded",
    "relation_copy_limit_exceeded",
    "window_count_limit_exceeded",
];

/// The blocker of a statement that its server cannot take, whatever its shape.
fn server_limit_blocker(family: &str, sql: &[u8]) -> Option<Arc<Blocker>> {
    use pietto_sql::sql::server_limits::{Excess, excess};
    let (code, detail) = match excess(sql, family == "mysql")? {
        Excess::Nodes => ("PIE-B1007", "merged_expression_limit_exceeded"),
        Excess::Nesting => ("PIE-B1007", "select_nesting_limit_exceeded"),
        Excess::Copies | Excess::Reads => ("PIE-B1007", "relation_copy_limit_exceeded"),
        Excess::Windows => ("PIE-B1005", "window_count_limit_exceeded"),
    };
    Some(Arc::new(Blocker::new(
        code,
        detail,
        BlockerSubject::Other,
        None,
    )))
}

/// The verified tail both realizations share: the limits of the target's server, the artifact's
/// own verification, then the public document's byte limit.
fn verified_outcome(
    request: &Arc<PreparedEmission>,
    diagnostics: &[Arc<Diagnostic>],
    artifact: EmissionArtifactBase,
) -> Arc<EmissionOutcome> {
    use crate::_project::project_sql_emission_ast::resource_limits;
    use crate::_project::project_sql_emission_verification::verify_project_sql_emission;
    if let Some(blocker) = server_limit_blocker(&request.family, &artifact.rendered.sql) {
        return blocked(diagnostics, vec![blocker]);
    }
    // The document holds the text of a bound literal once for each slot, and so for each call of
    // the `def` that writes it.
    let bound = artifact
        .fixed_values
        .iter()
        .map(|value| match &value.value {
            pietto_ast::ast_nodes::LiteralValue::Str(text) => text.len(),
            _ => 0,
        });
    if i64::try_from(bound.sum::<usize>()).unwrap_or(i64::MAX)
        > resource_limits(request).artifact_bytes
    {
        return blocked(
            diagnostics,
            one("PIE-B1007", "artifact_byte_limit_exceeded"),
        );
    }
    let artifact: Arc<dyn EmissionArtifact> = Arc::new(artifact);
    #[cfg(feature = "forge-hooks")]
    let verify_project_sql_emission = crate::_project::forge_hooks::hook::<
        fn(
            &Arc<dyn EmissionArtifact>,
            &Arc<PreparedEmission>,
        ) -> crate::_project::project_sql_emission_verification::EmissionVerification,
    >("emission.verify_project_sql_emission")
    .unwrap_or(verify_project_sql_emission);
    let checked = verify_project_sql_emission(&artifact, request);
    if !checked.verified() {
        return blocked(
            diagnostics,
            checked
                .issues
                .iter()
                .map(|issue| {
                    Arc::new(Blocker::new(
                        "PIE-B1008",
                        &format!("internal_{issue}"),
                        BlockerSubject::Other,
                        None,
                    ))
                })
                .collect(),
        );
    }
    let mut outcome = EmissionOutcome {
        status: "VERIFIED".to_owned(),
        diagnostics: diagnostics.to_vec(),
        artifact: Some(artifact),
        blockers: vec![],
        cli_errors: vec![],
        family: None,
        written: Default::default(),
        changed: Default::default(),
    };
    // The public document names every selected source, so a source path that is not UTF-8 fails
    // `canonical` here (Python's `UnicodeEncodeError`); the outcome stays VERIFIED and the CLI's
    // `_emit_owner` rejects it with project_path, as Python's `except UnicodeEncodeError` does.
    // shortcut: execution's guard preparation then proceeds where Python raises; port that raise
    // if an execution test names a source file that is not UTF-8.
    if let Ok(document) = canonical(&_public_document(&outcome)) {
        if i64::try_from(document.len() + 1).unwrap_or(i64::MAX)
            > resource_limits(request).artifact_bytes
        {
            return blocked(
                diagnostics,
                one("PIE-B1007", "artifact_byte_limit_exceeded"),
            );
        }
        outcome.written = document.into();
    }
    Arc::new(outcome)
}

/// py: `_project/project_sql_emission.py:187`
pub fn _realize_prepared_sql(
    ast: &Arc<Ast>,
    request: &Arc<PreparedEmission>,
) -> Arc<EmissionOutcome> {
    realize_prepared(ast, request, &mut false)
}

fn realize_prepared(
    ast: &Arc<Ast>,
    request: &Arc<PreparedEmission>,
    same_tests: &mut bool,
) -> Arc<EmissionOutcome> {
    let _frame = crate::frames::enter("_realize_prepared_sql");
    use crate::_project::project_sql_emission_ast::{
        build_requirements, build_sql_ast, emission_blockers, projection_chain_shape,
        resource_limits,
    };
    use crate::_project::project_sql_emission_rendering::render_sql;
    use crate::_project::project_sql_emission_verification::verify_sql_ast;
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q};
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
    let diagnostics = &request.verification.completed.diagnostics;
    let limits = resource_limits(request);
    // The plan holds the texts of outputs that the statement leaves out, too: here they count against
    // the most that `sql_bytes` can be, and the SQL itself against the contract's.
    let most = ResourceLimits {
        sql_bytes: MAX_SQL_BYTES,
        ..limits
    };
    if let Some(detail) =
        (request.plan().ok()).and_then(|plan| literal_text_excess(ast, &plan, &most))
    {
        return blocked(diagnostics, one("PIE-B1007", detail));
    }
    // Test seam: Python's tests patch the names this module imported.
    #[cfg(feature = "forge-hooks")]
    let emission_blockers = crate::_project::forge_hooks::hook::<
        fn(&Ast, &Arc<PreparedEmission>, Option<&dyn Fn(&PreparedEmission)>) -> Vec<Arc<Blocker>>,
    >("emission.emission_blockers")
    .unwrap_or(emission_blockers);
    let blockers = emission_blockers(ast, request, None);
    if !blockers.is_empty() {
        return blocked(diagnostics, blockers);
    }
    let Ok(plan) = request.plan() else {
        return blocked(
            diagnostics,
            one("PIE-B1008", "internal_plan_ast_correspondence"),
        );
    };
    if !projection_chain_shape(ast, &plan) {
        return _realize_row_query(ast, request, diagnostics, same_tests);
    }
    let select = build_sql_ast(ast, request);
    let query = Q::SQLSelect(select.clone());
    if !verify_sql_ast(ast, request, &query, None) {
        return blocked(
            diagnostics,
            one("PIE-B1008", "internal_plan_ast_correspondence"),
        );
    }
    let rendered = match render_sql(ast, &select) {
        Ok(rendered) => rendered,
        Err(error) => return render_failure(diagnostics, &error),
    };
    let (original, generated) = build_requirements(ast, request, &select);
    let uses = select
        .ctes
        .iter()
        .map(|cte| &cte.body)
        .chain(std::iter::once(&select))
        .flat_map(|body| &body.columns)
        .filter_map(|column| match column {
            C::SQLLiteralColumn(column) => column.value.as_ref(),
            C::SQLColumn(_) => None,
        })
        .flat_map(value_nodes)
        .filter_map(|node| match node {
            ValueNode::SQLParameter(node) => Some(node.r#use.clone()),
            _ => None,
        })
        .collect();
    let artifact = EmissionArtifactBase {
        arena: ast.clone(),
        request: request.clone(),
        ast: query,
        rendered,
        original_requirements: original,
        generated_requirements: generated,
        fixed_values: plan.fixed_envelope.values.clone(),
        parameter_uses: uses,
        proven: Default::default(),
    };
    verified_outcome(request, diagnostics, artifact)
}

/// py: `_project/project_sql_emission.py:245`
fn _realize_row_query(
    ast: &Arc<Ast>,
    request: &Arc<PreparedEmission>,
    diagnostics: &[Arc<Diagnostic>],
    same_tests: &mut bool,
) -> Arc<EmissionOutcome> {
    let _frame = crate::frames::enter("_realize_row_query");
    use crate::_project::project_sql_emission_ast::{
        build_row_requirements, plan_problem, query_units, realize_rows, row_parameter_leaves,
        statement_units,
    };
    use crate::_project::project_sql_emission_rendering::{
        MYSQL_STORED_READ_TWICE, mysql_repeated_read, mysql_set_readers, nests_too_deep,
        render_join_sql, render_row_sql,
    };
    use crate::_project::project_sql_emission_verification::verify_row_query;
    use crate::py::{
        SQLRowQueryOrCompiledSQLQuery as R, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    let realization = realize_rows(ast, request);
    let Some(query) = realization.query() else {
        let problems = realization.problems();
        return blocked(
            diagnostics,
            if problems.is_empty() {
                one("PIE-B1008", "internal_row_lowering_unavailable")
            } else {
                problems.to_vec()
            },
        );
    };
    if request.family == "mysql" && nests_too_deep(query_units(&query)) {
        return blocked(
            diagnostics,
            one("PIE-B1007", "select_nesting_limit_exceeded"),
        );
    }
    #[cfg(feature = "forge-hooks")]
    let verify_row_query = crate::_project::forge_hooks::hook::<
        fn(
            &Ast,
            &Arc<PreparedEmission>,
            &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
            Option<&dyn crate::ports::GuardPort>,
        ) -> bool,
    >("emission.verify_row_query")
    .unwrap_or(verify_row_query);
    if !verify_row_query(ast, request, &query, None) {
        return blocked(
            diagnostics,
            one("PIE-B1008", "internal_plan_ast_correspondence"),
        );
    }
    // Only the original derivation can rule out a different result on retry.
    if request.family == "mysql" && request.early && !rows::another_profile() {
        super::project_sql_emission_ast::prepare_statement(ast, &query, same_tests);
    }
    let rendered = match &query {
        Q::SQLJoinQuery(join) => render_join_sql(ast, join),
        Q::SQLRowQuery(row) => render_row_sql(ast, &R::SQLRowQuery(row.clone())),
        Q::SQLSelect(_) | Q::CompiledSQLQuery(_) => {
            return blocked(
                diagnostics,
                one("PIE-B1008", "internal_plan_ast_correspondence"),
            );
        }
    };
    let rendered = match rendered {
        Ok(rendered) => rendered,
        Err(error) => return render_failure(diagnostics, &error),
    };
    // MySQL's own INTERSECT or EXCEPT that the statement reads more than once is refused before
    // the artifact's verification, which refuses it too; a fieldless stage keeps its own refusal.
    let fieldless = realization.fieldless();
    // Test seam: the verifier's own refusal stands without this one.
    #[cfg(feature = "forge-hooks")]
    let mysql_repeated_read = crate::_project::forge_hooks::hook::<
        fn(
            &[Unit],
            &crate::_project::project_sql_emission_rendering::RenderedSQL,
        ) -> Option<(
            Unit,
            Option<Arc<crate::_project::project_sql_emission_joins::JoinBody>>,
        )>,
    >("emission.mysql_repeated_read")
    .unwrap_or(mysql_repeated_read);
    let repeated = (request.family == "mysql" && fieldless.is_empty())
        .then(|| mysql_repeated_read(statement_units(ast, &query), &rendered))
        .flatten();
    if let Some((unit, join)) = repeated {
        let site = |join: &crate::_project::project_sql_emission_joins::JoinBody| match &join.join {
            OrCompiled::Project(join) => {
                (join.site.as_ref()).map(|site| ast.get(site.occurrence).span.clone())
            }
            OrCompiled::Compiled(_) => None,
        };
        // The relation's declaration: at the JOIN that reads it, or alone.
        let plan = request.plan().ok();
        let declared = (plan.as_ref()).and_then(|plan| unit_declaration(ast, plan, &unit));
        let readers = mysql_set_readers(statement_units(ast, &query), &rendered, &unit);
        let measure =
            (plan.as_ref()).and_then(|plan| measure_that_repeats(ast, request, plan, &readers));
        if let Some(mut problem) = measure {
            problem.related.push(declared);
            return blocked(diagnostics, vec![Arc::new(problem)]);
        }
        let location = join.as_deref().and_then(site);
        let related = location.as_ref().and(declared.clone());
        let mut problem = plan_problem(
            "PIE-B1003",
            MYSQL_STORED_READ_TWICE,
            &unit.block_ref(),
            location.or(declared),
        );
        if let Some(problem) = Arc::get_mut(&mut problem) {
            problem.related.extend(related.map(Some));
        }
        return blocked(diagnostics, vec![problem]);
    }
    let (original, generated) = build_row_requirements(ast, request, &query);
    let Ok(plan) = request.plan() else {
        return blocked(
            diagnostics,
            one("PIE-B1008", "internal_plan_ast_correspondence"),
        );
    };
    let uses = row_parameter_leaves(query_units(&query))
        .iter()
        .map(|leaf| leaf.r#use().clone())
        .collect();
    let artifact = EmissionArtifactBase {
        arena: ast.clone(),
        request: request.clone(),
        ast: query,
        rendered,
        original_requirements: original,
        generated_requirements: generated,
        fixed_values: plan.fixed_envelope.values.clone(),
        parameter_uses: uses,
        proven: Default::default(),
    };
    let outcome = verified_outcome(request, diagnostics, artifact);
    if outcome.status == "VERIFIED" && !fieldless.is_empty() {
        // Refused only where main verified, so a refused statement keeps main's.
        return blocked(diagnostics, fieldless.to_vec());
    }
    outcome
}

/// The refusal of `read`, a measure that needs a SELECT of its own in a statement that cannot have it.
pub(crate) fn measure_apart(read: &MeasureRead, family: Option<&str>) -> Blocker {
    let (code, detail) = ("PIE-B1003", "measure_plan_not_admitted");
    let mut blocker = Blocker::new(code, detail, BlockerSubject::Other, Some(read.site.clone()));
    let action = blocker_suggestion(code, detail, family);
    blocker.suggestion = Some(format!("{}: {action}", read.text));
    blocker
}

/// [`measure_apart`] where all the relations that `readers` compute are SELECTs of one query's plan.
fn measure_that_repeats(
    ast: &Ast,
    request: &PreparedEmission,
    plan: &ProjectSQLPlan,
    readers: &[Unit],
) -> Option<Blocker> {
    let owners: Option<Vec<_>> = (readers.iter())
        .map(|unit| unit_owner(plan, unit))
        .collect();
    let owners = owners?;
    let completion = &request.verification.completed.effective_outputs.base;
    let reads = model_reads(completion, owners.first()?);
    let written = |query: &&QueryReads| {
        (owners.iter()).all(|own| {
            let at = pietto_semantic::py::span(ast, occ_def_raw(&own.definition));
            query.is_of(&own.identity.declared_name, at)
        })
    };
    let read = reads.queries.iter().find(written)?.first_split()?;
    Some(measure_apart(read, Some(&request.family)))
}

/// The relation that a unit computes.
fn unit_owner(plan: &ProjectSQLPlan, unit: &Unit) -> Option<Arc<ProjectDeclarationOccurrence>> {
    let definition = match unit {
        Unit::Row(body) => &body.definition.original,
        Unit::Result(body) => &body.definition.original,
        Unit::Set(body) => &body.definition.original,
        Unit::Values(body) => &body.definition.original,
        Unit::Join(body) => {
            let OrCompiled::Project(join) = &body.join else {
                return None;
            };
            let definition = (plan.bindings.definitions.iter())
                .find(|definition| Arc::ptr_eq(&definition.r#ref, &join.definition))?;
            &OrCompiled::Project(definition.clone())
        }
    };
    let OrCompiled::Project(definition) = definition else {
        return None;
    };
    Some(definition.entry.owner())
}

/// The source declaration of the relation that a unit computes.
fn unit_declaration(ast: &Ast, plan: &ProjectSQLPlan, unit: &Unit) -> Option<Span> {
    let owner = unit_owner(plan, unit)?;
    ast.node(occ_def_raw(&owner.definition)).span().cloned()
}

fn string(text: impl Into<PyStr>) -> Value {
    Value::Str(text.into())
}

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn optional<T>(value: Option<T>, make: impl FnOnce(T) -> Value) -> Value {
    value.map_or(Value::Null, make)
}

/// One `request.sources` record: the module, its text's digest and size, and each constant that
/// `--set` gave a value, when one did. None for an overlay, whose text is no file's.
pub(crate) fn source_record(
    source: &pietto_project_core::_project::trusted_source::ProjectSource,
) -> Option<Value> {
    use pietto_project_core::_project::trusted_source::ProjectSource;
    let ProjectSource::ProjectTrustedSourceSnapshot(snapshot) = source else {
        return None;
    };
    let string = |text: &str| Value::Str(PyStr::from(text));
    let mut record = vec![
        ("module", Value::Str(snapshot.path())),
        ("sha256", string(&snapshot.sha256)),
        ("byte_count", Value::Int(snapshot.byte_count.into())),
    ];
    if !snapshot.constants.is_empty() {
        let constants = snapshot.constants.iter();
        let constants = constants
            .map(|(name, value)| object(vec![("name", string(name)), ("value", string(value))]))
            .collect();
        record.push(("constants", Value::Array(constants)));
    }
    Some(object(record))
}

/// A dict literal, keys in source order (`canonical` sorts them).
pub(crate) fn object(items: Vec<(&str, Value)>) -> Value {
    Value::Object(
        items
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// py: `_project/project_sql_emission.py:303`: a blocker subject's reference.
pub fn _ref(value: &BlockerSubject) -> Value {
    match value {
        BlockerSubject::Premise(premise) => object(vec![
            ("kind", string("premise")),
            ("position", int(premise.position)),
        ]),
        BlockerSubject::Positioned { kind, position } => {
            object(vec![("kind", string(kind)), ("position", int(*position))])
        }
        BlockerSubject::Other => object(vec![
            ("kind", string("selected_plan")),
            ("position", int(0)),
        ]),
    }
}

/// py: `_project/project_sql_emission.py:311`
pub fn _location(value: Option<&Span>) -> Value {
    optional(value, |span| {
        object(vec![
            ("path", optional(span.path.as_deref(), string)),
            ("line", int(i64::from(span.line))),
            ("column", int(i64::from(span.column))),
            ("end_line", int(i64::from(span.end_line))),
            ("end_column", int(i64::from(span.end_column))),
        ])
    })
}

/// [`statement_diagnostics`] of `found`, for the statement whose plan `checked` holds.
pub fn checked_diagnostics(
    ast: &Ast,
    checked: &ProjectSQLPlanVerification,
    found: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let bundle = &checked.analysis_bundle;
    match &checked.plan {
        ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) => {
            let read = plan.bindings.definitions.iter();
            let read = relation_spans(ast, read.map(|item| item.entry.owner()));
            statement_diagnostics(ast, bundle, &read, found)
        }
        ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlanUnavailable(_) => {
            unplanned_diagnostics(ast, bundle, &checked.selected_owner, found)
        }
    }
}

/// [`statement_diagnostics`] of `found`, for a statement of `owner` without a plan: with the
/// warnings of the relations that its plan would hold.
pub fn unplanned_diagnostics(
    ast: &Ast,
    bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    found: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    match planned_relations(ast, bundle, owner) {
        Some(read) => statement_diagnostics(ast, bundle, &read, found),
        None => found.to_vec(),
    }
}

/// The diagnostics in the document of the statement that `checked` proves.
pub fn statement_diagnostic_values(ast: &Ast, checked: &ProjectSQLPlanVerification) -> Value {
    let found = checked_diagnostics(ast, checked, &checked.completed.diagnostics);
    Value::Array(found.iter().map(|item| diagnostic_value(item)).collect())
}

/// `dataclasses.asdict` of a diagnostic.
pub fn diagnostic_value(diagnostic: &Diagnostic) -> Value {
    let location = &diagnostic.location;
    object(vec![
        ("code", string(&diagnostic.code)),
        ("severity", string(diagnostic.severity.value())),
        ("message", string(&diagnostic.message)),
        (
            "location",
            object(vec![
                ("path", optional(location.path.as_ref(), string)),
                ("line", int(location.line)),
                ("column", int(location.column)),
                ("end_line", optional(location.end_line, int)),
                ("end_column", optional(location.end_column, int)),
            ]),
        ),
        (
            "suggestion",
            optional(diagnostic.suggestion.as_ref(), string),
        ),
    ])
}

/// `dataclasses.asdict` of an input error.
pub fn input_error_value(error: &InputError) -> Value {
    object(vec![
        ("kind", string(&error.kind)),
        ("message", string(&error.message)),
        ("path", optional(error.path.as_ref(), string)),
    ])
}

/// `CODES[code]` (KeyError: a defect; serialization checks every code first).
pub(crate) fn reason(code: &str) -> &'static str {
    CODES
        .iter()
        .find(|(key, _)| *key == code)
        .map(|(_, reason)| *reason)
        .unwrap_or_else(|| panic!("KeyError: {code:?}"))
}

/// py: `_project/project_sql_emission.py:320`: two producers may refuse the same subject at
/// the same place for the same reason; the document lists each blocker once, at its first
/// position.
pub fn _failure(outcome: &EmissionOutcome) -> Value {
    failure_value(
        &outcome.status,
        &outcome.diagnostics,
        &outcome.blockers,
        &outcome.cli_errors,
        |code, detail| blocker_suggestion(code, detail, outcome.family.as_deref()),
    )
}

/// The failure document of every route; each adapter gives its own `suggest`ion.
pub fn failure_value(
    status: &str,
    diagnostics: &[Arc<Diagnostic>],
    blockers: &[Arc<Blocker>],
    cli_errors: &[Arc<InputError>],
    suggest: impl Fn(&str, &str) -> String,
) -> Value {
    let mut items: IndexMap<Vec<u8>, Value> = IndexMap::new();
    for blocker in blockers {
        let item = object(vec![
            ("code", string(&blocker.code)),
            ("reason", string(reason(&blocker.code))),
            (
                "suggestion",
                string(
                    blocker
                        .suggestion
                        .as_deref()
                        .map_or_else(|| suggest(&blocker.code, &blocker.detail), str::to_owned),
                ),
            ),
            (
                "subject",
                object(vec![
                    ("reference", _ref(&blocker.subject)),
                    ("detail", string(&blocker.detail)),
                ]),
            ),
            ("location", _location(blocker.location.as_ref())),
            (
                "related",
                Value::Array(
                    blocker
                        .related
                        .iter()
                        .map(|location| _location(location.as_ref()))
                        .collect(),
                ),
            ),
        ]);
        items.entry(canonical_bytes(&item)).or_insert(item);
    }
    object(vec![
        ("format", string(FORMAT)),
        ("status", string(status)),
        ("artifact", Value::Null),
        ("blockers", Value::Array(items.into_values().collect())),
        (
            "diagnostics",
            Value::Array(diagnostics.iter().map(|d| diagnostic_value(d)).collect()),
        ),
        (
            "cli_errors",
            Value::Array(cli_errors.iter().map(|e| input_error_value(e)).collect()),
        ),
    ])
}

/// `_ref(x.ref)` of a project plan ref.
fn refv(reference: &Ref) -> Value {
    object(vec![
        ("kind", string(reference.kind.value())),
        ("position", int(reference.position)),
    ])
}

/// `_ref(x)` of a row-path ref (project or compiled).
fn plan_refv(reference: &PlanRef) -> Value {
    match reference {
        PlanRef::Project(reference) => refv(reference),
        PlanRef::Compiled(reference) => object(vec![
            ("kind", string(&reference.kind)),
            ("position", int(reference.position)),
        ]),
    }
}

/// `_ref(original.ref)`.
fn original_refv(reference: &OriginalRef) -> Value {
    match reference {
        OriginalRef::Project(reference) => refv(reference),
        OriginalRef::Compiled(reference) => object(vec![
            ("kind", string(&reference.kind)),
            ("position", int(reference.position)),
        ]),
    }
}

/// `_ref(port.ref)` of a literal origin's export or terminal.
fn origin_port_refv(port: &OriginPort) -> Value {
    match port {
        OriginPort::ProjectSQLPort(p) => refv(&p.r#ref),
        OriginPort::ProjectSQLResultPort(p) => refv(&p.r#ref),
        OriginPort::ProjectSQLStagePort(p) => refv(&p.r#ref),
        OriginPort::CompiledSQLPort(p) => object(vec![
            ("kind", string(&p.r#ref.kind)),
            ("position", int(p.r#ref.position)),
        ]),
    }
}

/// `_ref(event.subject)`: a plan scope has no kind and position.
fn subject_refv(subject: &crate::_project::project_sql_emission_rendering::Subject) -> Value {
    use crate::_project::project_sql_emission_rendering::Subject as S;
    match subject {
        S::Ref(reference) => plan_refv(reference),
        S::Scope(_) | S::CompiledScope => object(vec![
            ("kind", string("selected_plan")),
            ("position", int(0)),
        ]),
    }
}

/// `_ref(item.subject)` of a generated requirement: only a plan ref has a kind and position.
fn requirement_refv(subject: &AstSubject) -> Value {
    match subject {
        AstSubject::Ref(reference) => plan_refv(reference),
        _ => object(vec![
            ("kind", string("selected_plan")),
            ("position", int(0)),
        ]),
    }
}

/// `json.dumps` of a Python scalar (`json.loads` of the document gives it back).
fn py_json(value: &PyValue) -> Value {
    match value {
        PyValue::None => Value::Null,
        PyValue::Bool(b) => Value::Bool(*b),
        PyValue::Int(i) => Value::Int(i.clone()),
        PyValue::Float(f) => Value::Float(*f),
        PyValue::Str(s) => Value::Str(s.clone()),
        other => panic!("TypeError: Object of type {other:?} is not JSON serializable"),
    }
}

/// A `Realization`'s `storage` or `domain` dict.
fn dict_value(items: &IndexMap<String, Value>) -> Value {
    Value::Object(
        items
            .iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key.as_str())), value.clone()))
            .collect(),
    )
}

/// `realization.nullable` (a bool, or Python's string sentinel).
fn nullable_value(nullable: &crate::py::BoolOrStr) -> Value {
    match nullable {
        crate::py::BoolOrStr::Bool(b) => Value::Bool(*b),
        crate::py::BoolOrStr::Str(s) => string(s),
    }
}

/// `{**target, key: value}` on a dict literal: replace in place, else append.
fn set(target: &mut Value, key: &str, value: Value) {
    let Value::Object(items) = target else {
        panic!("a dict literal")
    };
    match items
        .iter_mut()
        .find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some(key)))
    {
        Some(item) => item.1 = value,
        None => items.push((Key::Str(PyStr::from(key)), value)),
    }
}

/// `dict[key]` of a dict literal built here.
fn get<'v>(value: &'v Value, key: &str) -> &'v Value {
    let Value::Object(items) = value else {
        panic!("a dict literal")
    };
    &items
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some(key)))
        .unwrap_or_else(|| panic!("KeyError: {key:?}"))
        .1
}

/// `realization.domain["precision"]` and `["scale"]` of a Decimal, else None.
fn decimal_parameters(realization: &Realization) -> Value {
    if realization.tag != "Decimal" {
        return Value::Null;
    }
    let at = |key: &str| {
        realization
            .domain
            .get(key)
            .cloned()
            .unwrap_or_else(|| panic!("KeyError: {key:?}"))
    };
    object(vec![("precision", at("precision")), ("scale", at("scale"))])
}

/// A column as the statement's last SELECT shows it: an `enum` as the text of its label.
fn as_shown(realization: &Realization) -> Cow<'_, Realization> {
    if realization.tag != enums::TAG {
        return Cow::Borrowed(realization);
    }
    let family = match enums::native(Some(realization)) {
        true => "postgres",
        false => "mysql",
    };
    let shown = enums::shown(&Arc::new(realization.clone()), family);
    Cow::Owned(Arc::unwrap_or_clone(shown))
}

/// The `logical_type`, `nullable` and `representation` of one realized column.
fn realized(realization: &Realization) -> [(&'static str, Value); 3] {
    let realization = as_shown(realization);
    [
        ("logical_type", _logical_type(&realization)),
        ("nullable", nullable_value(&realization.nullable)),
        (
            "representation",
            object(vec![
                ("storage", dict_value(&realization.storage)),
                ("nullable", nullable_value(&realization.nullable)),
                ("domain", dict_value(&realization.domain)),
            ]),
        ),
    ]
}

/// `{slot: i for i, slot in enumerate(request.plan.literal_slots)}`.
type Slots = HashMap<*const ProjectSQLLiteralSlot, i64>;

/// `slots[slot]` (KeyError: a defect).
fn slot_index(slots: &Slots, slot: &Slot) -> i64 {
    let Slot::Project(slot) = slot else {
        panic!("KeyError: a compiled slot")
    };
    *slots
        .get(&Arc::as_ptr(slot))
        .unwrap_or_else(|| panic!("KeyError: slot"))
}

/// The `literal_origin` of a fixed literal transported to a column.
fn literal_origin(ast: &Ast, origin: &LiteralOrigin, slots: &Slots) -> Value {
    let _ = ast;
    let nodes = value_nodes(&origin.value);
    let leaf = nodes
        .last()
        .expect("IndexError: a literal chain has a leaf");
    let (leaf_ref, site, slot) = match leaf {
        ValueNode::SQLParameter(leaf) => (
            leaf.original.r#ref(),
            site_refv(&leaf.site),
            int(slot_index(
                slots,
                &match &leaf.fixed {
                    Fixed::Project(fixed) => Slot::Project(fixed.slot.clone()),
                    Fixed::Compiled(fixed) => Slot::Compiled(fixed.slot.clone()),
                },
            )),
        ),
        ValueNode::SQLNull(leaf) => (leaf.original.r#ref(), site_refv(&leaf.site), Value::Null),
        ValueNode::SQLLiteral(leaf) => (leaf.original.r#ref(), site_refv(&leaf.site), Value::Null),
        _ => panic!("AttributeError: a literal chain ends in a leaf with a site"),
    };
    object(vec![
        (
            "expression",
            original_refv(&chain_original(&origin.value).r#ref()),
        ),
        ("leaf", original_refv(&leaf_ref)),
        ("site", site),
        ("slot", slot),
        ("export", origin_port_refv(&origin.export)),
        ("terminal", origin_port_refv(&origin.terminal)),
    ])
}

/// `_ref(leaf.site.ref)`.
fn site_refv(site: &Site) -> Value {
    match site {
        Site::Project(site) => refv(&site.r#ref),
        Site::Compiled(site) => object(vec![
            ("kind", string(&site.r#ref.kind)),
            ("position", int(site.r#ref.position)),
        ]),
    }
}

/// A Decimal's precision and scale.
fn digits_object((precision, scale): (i64, i64)) -> Value {
    object(vec![("precision", int(precision)), ("scale", int(scale))])
}

/// The digits of a Decimal literal, else None.
fn literal_parameters(value: &pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary) -> Value {
    optional(
        value_nodes(value).last().and_then(leaf_digits),
        digits_object,
    )
}

/// `value.original` of a literal chain's root.
fn chain_original(value: &pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary) -> &Original {
    use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as V;
    match value {
        V::SQLNull(v) => &v.original,
        V::SQLAnchor(v) => &v.original,
        V::SQLUnary(v) => &v.original,
    }
}

/// py: `_project/project_sql_emission.py:349`
pub fn _public_document(outcome: &EmissionOutcome) -> Value {
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q};
    let artifact = outcome
        .artifact
        .as_ref()
        .and_then(|artifact| artifact.base())
        .expect("AssertionError: a VERIFIED outcome holds its artifact");
    let (request, ast) = (&artifact.request, &*artifact.arena);
    let plan = request
        .plan()
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    let slots: Slots = plan
        .literal_slots
        .iter()
        .enumerate()
        .map(|(i, slot)| (Arc::as_ptr(slot), i as i64))
        .collect();
    let select = match &artifact.ast {
        Q::SQLSelect(select) => select,
        query => {
            let columns = _row_columns(ast, query, &slots);
            return _document(ast, artifact, request, columns, &slots);
        }
    };
    let mut columns = Vec::new();
    for column in &select.columns {
        match column {
            C::SQLLiteralColumn(column) => {
                let origin = &column.origin;
                let producer = &column.producer;
                columns.push(object(vec![
                    ("ordinal", int(column.ordinal)),
                    ("label", string(&column.label)),
                    (
                        "logical_type",
                        object(vec![
                            ("kind", string("builtin")),
                            (
                                "name",
                                optional(tag_of(ast, chain_original(&origin.value)), string),
                            ),
                            ("parameters", literal_parameters(&origin.value)),
                        ]),
                    ),
                    ("nullable", Value::Bool(false)),
                    (
                        "representation",
                        representation(ast, &origin.value, &request.family).unwrap_or_else(
                            |raised| panic!("{}: {}", raised.class, raised.message),
                        ),
                    ),
                    (
                        "correspondence",
                        object(vec![
                            ("literal_origin", literal_origin(ast, origin, &slots)),
                            ("expression", refv(&column.projection.expression)),
                            (
                                "input_port",
                                optional(producer.as_ref(), |p| refv(&p.input_port.r#ref)),
                            ),
                            (
                                "producer",
                                optional(producer.as_ref(), |p| {
                                    object(vec![
                                        ("export", refv(&p.canonical.r#ref)),
                                        ("terminal", refv(terminal_ref(&p.terminal))),
                                    ])
                                }),
                            ),
                            ("export", refv(&column.export.r#ref)),
                            ("projection", refv(&column.projection.r#ref)),
                            ("sql_symbol", int(column.symbol.position)),
                        ]),
                    ),
                ]));
            }
            C::SQLColumn(column) => {
                let field = &column.source_field;
                let logical = &field.field.evidence.resolved_type;
                let mut representation =
                    crate::_project::project_sqlite_emission::json_value(&field.representation);
                // The storage that the statement gives, as for a column of any other shape.
                let read = rows::field_realization(field);
                if let Some(read) = &read
                    && matches!(read.tag.as_str(), "Text" | "Timestamp" | "Instant")
                    && let Value::Object(members) = &mut representation
                    && let Some((_, storage)) = (members.iter_mut()).find(
                        |(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some("storage")),
                    )
                {
                    *storage = dict_value(&read.storage);
                }
                let [logical, nullable, representation] = match &read {
                    Some(label) if label.tag == enums::TAG => realized(label),
                    _ => {
                        let parameters = optional(field.decimal.as_ref(), |d| {
                            object(vec![
                                ("precision", int(d.precision)),
                                ("scale", int(d.scale)),
                            ])
                        });
                        let logical = object(vec![
                            ("kind", string(logical.kind.value())),
                            ("name", string(&logical.name)),
                            ("parameters", parameters),
                        ]);
                        [
                            ("logical_type", logical),
                            ("nullable", get(&representation, "nullable").clone()),
                            ("representation", representation),
                        ]
                    }
                };
                columns.push(object(vec![
                    ("ordinal", int(column.ordinal)),
                    ("label", string(&column.label)),
                    logical,
                    nullable,
                    representation,
                    (
                        "correspondence",
                        object(vec![
                            (
                                "source",
                                crate::_project::project_sqlite_emission::json_value(
                                    &column.origin.realization.selector,
                                ),
                            ),
                            ("field", int(field.ordinal)),
                            ("source_port", refv(&column.source_port.r#ref)),
                            ("input_port", refv(&column.input_port.r#ref)),
                            ("export", refv(&column.export.r#ref)),
                            ("projection", refv(&column.projection.r#ref)),
                            ("sql_symbol", int(column.symbol.position)),
                        ]),
                    ),
                ]));
            }
        }
    }
    _document(ast, artifact, request, columns, &slots)
}

/// py: `_project/project_sql_emission.py:437`: one terminal column's exact image through every
/// result boundary.
pub fn _result_origin(
    output: &PortObject,
    projection_port: &PortObject,
    stages: &[Arc<ResultStage>],
) -> Value {
    object(vec![
        ("terminal", plan_refv(&output.plan_ref())),
        ("projection_port", plan_refv(&projection_port.plan_ref())),
        (
            "stages",
            Value::Array(
                stages
                    .iter()
                    .map(|stage| {
                        object(vec![
                            ("kind", string(stage.boundary.kind.value())),
                            ("boundary", refv(&stage.boundary.r#ref)),
                            ("input_port", plan_refv(&stage.input_port.plan_ref())),
                            ("output_port", plan_refv(&stage.output_port.plan_ref())),
                            (
                                "quotient_field",
                                optional(stage.quotient_field.as_ref(), |f| refv(&f.r#ref)),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

/// py: `_project/project_sql_emission.py:458`: public description of a final SET unit's
/// SET-owned output columns.
pub fn _set_columns(unit: &SetBody) -> Vec<Value> {
    unit.columns
        .iter()
        .map(|column| {
            let position = usize::try_from(column.ordinal).expect("an ordinal");
            let [logical, nullable, representation] = realized(&column.realization);
            object(vec![
                ("ordinal", int(column.ordinal)),
                ("label", string(&column.label)),
                logical,
                nullable,
                representation,
                (
                    "correspondence",
                    object(vec![
                        (
                            "set_origin",
                            object(vec![
                                ("body", refv(&unit.body.r#ref)),
                                ("column", refv(&column.source.r#ref)),
                                ("kind", string(unit.kind.value())),
                                ("quantifier", string(unit.quantifier.value())),
                                ("fold", string(&unit.body.fold)),
                                (
                                    "operands",
                                    Value::Array(
                                        unit.operands
                                            .iter()
                                            .map(|operand| {
                                                let input = &operand.inputs[position];
                                                object(vec![
                                                    ("operand", refv(&operand.operand.r#ref)),
                                                    ("input", refv(&input.r#ref)),
                                                    (
                                                        "terminal",
                                                        refv(match &input.terminal {
                                                            pietto_plan::py::ProjectSQLPortOrProjectSQLResultPort::ProjectSQLPort(p) => &p.r#ref,
                                                            pietto_plan::py::ProjectSQLPortOrProjectSQLResultPort::ProjectSQLResultPort(p) => &p.r#ref,
                                                        }),
                                                    ),
                                                ])
                                            })
                                            .collect(),
                                    ),
                                ),
                                ("terminal", refv(terminal_ref(&column.output))),
                            ]),
                        ),
                        ("export", refv(&column.export.r#ref)),
                        ("sql_symbol", int(column.symbol.position)),
                    ]),
                ),
            ])
        })
        .collect()
}

/// py: `_project/project_sql_emission.py:510`: public description of a final VALUES unit's
/// declared output columns.
pub fn _values_columns(unit: &ValuesBody) -> Vec<Value> {
    unit.columns
        .iter()
        .map(|column| {
            let [logical, nullable, representation] = realized(&column.realization);
            object(vec![
                ("ordinal", int(column.ordinal)),
                ("label", string(&column.label)),
                logical,
                nullable,
                representation,
                (
                    "correspondence",
                    object(vec![
                        ("export", refv(&column.export.r#ref)),
                        ("sql_symbol", int(column.symbol.position)),
                    ]),
                ),
            ])
        })
        .collect()
}

/// py: `_project/project_sql_emission.py:536`: public output description for one stage
/// pipeline's final SELECT columns.
pub fn _row_columns(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    slots: &Slots,
) -> Vec<Value> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    let units = query_units(query);
    match units.last().expect("IndexError: a query has a body") {
        Unit::Set(body) => _set_columns(body),
        Unit::Values(body) => _values_columns(body),
        Unit::Result(body) => {
            // The terminal is the result body; each column keeps the description of the
            // projection column it carries and adds its result-stage image.
            let described =
                _stage_columns(ast, query, &body.scan.body, slots, Some(body.columns.len()));
            assert_eq!(
                described.len(),
                body.columns.len(),
                "ValueError: zip() strict"
            );
            body.columns
                .iter()
                .zip(described)
                .map(|(column, mut inner)| {
                    let (ordinal, label, export, symbol, origin) = match column {
                        R::ResultColumn(c) => (
                            c.ordinal,
                            &c.label,
                            &c.export,
                            &c.symbol,
                            _result_origin(&c.output, &c.projection_port, &c.stages),
                        ),
                        R::ResultGroupColumn(c) => (
                            c.ordinal,
                            &c.label,
                            &c.export,
                            &c.symbol,
                            _result_origin(&c.output, &c.projection_port, &c.stages),
                        ),
                    };
                    let mut correspondence = get(&inner, "correspondence").clone();
                    set(&mut correspondence, "result_origin", origin);
                    set(&mut correspondence, "export", plan_refv(&export.plan_ref()));
                    set(&mut correspondence, "sql_symbol", int(symbol.position));
                    set(&mut inner, "ordinal", int(ordinal));
                    set(&mut inner, "label", string(label));
                    set(&mut inner, "correspondence", correspondence);
                    inner
                })
                .collect()
        }
        Unit::Row(body) => _stage_columns(ast, query, body, slots, None),
        Unit::Join(_) => panic!("AttributeError: 'JoinBody' object has no attribute 'block'"),
    }
}

/// py: `_project/project_sql_emission.py:569`: public description of one stage body's own
/// SELECT columns; `count` limits it to the visible prefix of a closed projection stage (its
/// hidden ORDER helper columns are never public output).
pub fn _stage_columns(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    body: &RowBody,
    slots: &Slots,
    count: Option<usize>,
) -> Vec<Value> {
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let request = match query {
        Q::SQLRowQuery(q) => &q.request,
        Q::SQLJoinQuery(q) => &q.request,
        Q::SQLSelect(q) => &q.request,
        Q::CompiledSQLQuery(_) => unreachable!("a project artifact's AST"),
    };
    let plan = request
        .plan()
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    // Each source port names its own declared source, so a joined column reports the relation
    // it actually reads instead of whichever source happened to be first.
    let mut selector_of: HashMap<*const Ref, Value> = HashMap::new();
    for source in &plan.sources {
        let bound: Vec<_> = request
            .sources
            .iter()
            .filter(|item| Arc::ptr_eq(&item.owner, &source.source.owner()))
            .collect();
        if bound.len() != 1 {
            continue;
        }
        let declared = crate::_project::project_sqlite_emission::json_value(&bound[0].selector);
        for port in &plan.source_ports {
            if Arc::ptr_eq(&port.owner, &source.r#ref) {
                selector_of.insert(Arc::as_ptr(&port.r#ref), declared.clone());
            }
        }
    }
    let mut result = Vec::new();
    // A nested group spans 1+F physical columns of the statement's result.
    let mut physical = 0i64;
    let visible = count.map_or(body.columns.len(), |count| count.min(body.columns.len()));
    for column in &body.columns[..visible] {
        match column {
            RowColumn::Collect(c) => {
                result.push(_collect_column(
                    c.ordinal, &c.label, &c.export, &c.collect, &c.lateral, &c.symbol, physical,
                ));
                physical += c.carriers.len() as i64;
                continue;
            }
            RowColumn::ResultGroup(c) => {
                result.push(_collect_column(
                    c.ordinal,
                    &c.label,
                    &c.export,
                    c.collect(),
                    c.lateral(),
                    &c.symbol,
                    physical,
                ));
                physical += c.carriers.len() as i64;
                continue;
            }
            _ => {}
        }
        physical += 1;
        let image = column.column();
        let realization = image
            .realization
            .as_ref()
            .expect("AttributeError: a scalar column has a realization");
        let column = match column {
            RowColumn::AggregateProjection(c) => {
                result.push(_aggregate_column(ast, c, image, realization, slots));
                continue;
            }
            RowColumn::WindowProjection(c) => {
                result.push(_window_column(c, image, realization));
                continue;
            }
            RowColumn::Value(c) => c,
            _ => panic!("AttributeError: a visible stage column is a value column"),
        };
        let link = &column.link;
        let mut correspondence = object(vec![
            ("expression", plan_refv(&column.expression)),
            (
                "input_port",
                optional(link.as_ref(), |l| refv(&l.input_port.r#ref)),
            ),
            (
                "producer",
                optional(link.as_ref(), |l| {
                    object(vec![
                        ("export", refv(&l.canonical.r#ref)),
                        ("terminal", refv(terminal_ref(&l.terminal))),
                    ])
                }),
            ),
            ("export", plan_refv(&column.export.plan_ref())),
            (
                "projection",
                match column
                    .projection
                    .as_ref()
                    .expect("AttributeError: 'NoneType' object has no attribute 'ref'")
                {
                    OrCompiled::Project(p) => refv(&p.r#ref),
                    OrCompiled::Compiled(p) => plan_refv(&p.r#ref.clone().into()),
                },
            ),
            ("sql_symbol", int(column.symbol.position)),
        ]);
        if let Some(aggregate) = &image.aggregate {
            set(
                &mut correspondence,
                "aggregate_transport",
                _aggregate_provenance(aggregate),
            );
        }
        if let Some(window) = &image.window {
            set(
                &mut correspondence,
                "window_transport",
                _window_provenance(window),
            );
        }
        if let Some(origin) = &image.literal {
            set(
                &mut correspondence,
                "literal_origin",
                literal_origin(ast, origin, slots),
            );
        } else {
            let value = &column.value;
            let site = column
                .site
                .as_ref()
                .expect("AttributeError: 'NoneType' object has no attribute 'ref'");
            let (site_ref, role) = value_site(site);
            set(
                &mut correspondence,
                "computed_origin",
                object(vec![
                    (
                        "kind",
                        string(if matches!(value, RowValue::SQLStageReference(_)) {
                            "reference"
                        } else {
                            rows::requirement_kind(value)
                        }),
                    ),
                    ("expression", refv(rows::root_expression(value).r#ref())),
                    ("site", refv(site_ref)),
                    ("role", string(role)),
                    ("stage", refv(&body.block.project().r#ref)),
                    ("export", plan_refv(&column.export.plan_ref())),
                    ("terminal", plan_refv(&image.terminal)),
                    (
                        "operands",
                        Value::Array(rows::operand_refs(value).iter().map(|r| refv(r)).collect()),
                    ),
                    (
                        "source",
                        match &image.field {
                            None => Value::Null,
                            Some(_) => {
                                let port = image
                                    .source_port
                                    .as_ref()
                                    .and_then(PlanRef::project)
                                    .expect("KeyError: None");
                                selector_of
                                    .get(&Arc::as_ptr(port))
                                    .cloned()
                                    .unwrap_or_else(|| panic!("KeyError: source port"))
                            }
                        },
                    ),
                    ("field", optional(image.field.as_ref(), |f| int(f.ordinal))),
                    (
                        "source_port",
                        optional(image.source_port.as_ref(), plan_refv),
                    ),
                ]),
            );
        }
        let [logical, nullable, representation] = realized(realization);
        result.push(object(vec![
            ("ordinal", int(column.ordinal)),
            ("label", string(&column.label)),
            logical,
            nullable,
            representation,
            ("correspondence", correspondence),
        ]));
    }
    result
}

/// `column.site`: the expression site of the value a column realizes.
fn value_site(item: &ValueItem) -> (&Arc<Ref>, &'static str) {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as L;
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as P;
    match item {
        ValueItem::Projection(projection) => match &projection.site {
            P::ProjectSQLExpressionSite(s) => (&s.r#ref, s.role.value()),
            P::ProjectSQLJoinedSite(s) => (&s.r#ref, s.role.value()),
            P::ProjectSQLAggregateSite(s) => (&s.r#ref, s.role.value()),
        },
        ValueItem::Let(value) => match &value.site {
            L::ProjectSQLExpressionSite(s) => (&s.r#ref, s.role.value()),
            L::ProjectSQLJoinedSite(s) => (&s.r#ref, s.role.value()),
        },
        ValueItem::OrderKey(site) => (site.r#ref(), "order"),
    }
}

/// py: `_project/project_sql_emission.py:694`
pub fn _logical_type(realization: &Realization) -> Value {
    object(vec![
        ("kind", string("builtin")),
        ("name", string(&realization.tag)),
        ("parameters", decimal_parameters(realization)),
    ])
}

/// py: `_project/project_sql_emission.py:707`: one nested column (Q1 (a)): a `collection` of
/// the collected let's child fields, carried as `pg_column_arrays_v1` physical columns from
/// 1-based statement column `physical + 1`: the count, then one array per child.
pub fn _collect_column(
    ordinal: i64,
    label: &str,
    export: &PortObject,
    collect: &ProjectSQLCollect,
    lateral: &CollectLateral,
    symbol: &SQLSymbol,
    physical: i64,
) -> Value {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    use pietto_project_core::_project::model::ProjectRowFieldNullability;
    let Producer::Unit(Unit::Result(terminal)) = &lateral.target.producer else {
        panic!("AttributeError: a Collect reads a result body")
    };
    let children: Vec<(&str, &Arc<Realization>)> = terminal
        .columns
        .iter()
        .map(|child| {
            let (export, column) = match child {
                R::ResultColumn(c) => (&c.export, &c.column),
                R::ResultGroupColumn(c) => (&c.export, &c.column),
            };
            (
                export.name(),
                column
                    .realization
                    .as_ref()
                    .expect("AttributeError: a collected child has a realization"),
            )
        })
        .collect();
    let PortObject::Port(port) = export else {
        panic!("AttributeError: a nested column's export has a field")
    };
    let nullable = port.field.effective_nullability != ProjectRowFieldNullability::NonNull;
    let mut carriers = vec![object(vec![
        ("role", string("count")),
        ("sql_symbol", int(physical + 1)),
    ])];
    for (index, (_, realization)) in children.iter().enumerate() {
        carriers.push(object(vec![
            ("role", string("field")),
            ("child", int(index as i64)),
            ("storage", dict_value(&realization.storage)),
            ("sql_symbol", int(physical + 2 + index as i64)),
        ]));
    }
    object(vec![
        ("ordinal", int(ordinal)),
        ("label", string(label)),
        (
            "logical_type",
            object(vec![
                ("kind", string("collection")),
                ("name", Value::Null),
                ("parameters", Value::Null),
                (
                    "element",
                    Value::Array(
                        children
                            .iter()
                            .enumerate()
                            .map(|(index, (name, realization))| {
                                object(vec![
                                    ("ordinal", int(index as i64)),
                                    ("label", string(*name)),
                                    ("logical_type", _logical_type(&as_shown(realization))),
                                    ("nullable", nullable_value(&realization.nullable)),
                                ])
                            })
                            .collect(),
                    ),
                ),
            ]),
        ),
        ("nullable", Value::Bool(nullable)),
        (
            "representation",
            object(vec![
                ("carrier", string("pg_column_arrays_v1")),
                ("columns", Value::Array(carriers)),
            ]),
        ),
        (
            "correspondence",
            object(vec![
                ("collect", refv(&collect.r#ref)),
                ("use", refv(&collect.r#use)),
                ("producer", refv(&collect.producer)),
                (
                    "children",
                    Value::Array(collect.children.iter().map(|c| refv(c)).collect()),
                ),
                ("export", plan_refv(&export.plan_ref())),
                ("sql_symbol", int(symbol.position)),
            ]),
        ),
    ])
}

/// py: `_project/project_sql_emission.py:760`: one grouped determinant or aggregate result, as
/// its retained identity.
pub fn _aggregate_provenance(origin: &AggregateOrigin) -> Value {
    let stage = &origin.aggregation;
    let aggregate = &origin.aggregate;
    object(vec![
        ("role", string(&origin.kind)),
        ("mode", string(stage.mode.value())),
        ("empty_input", string(stage.empty_input.value())),
        ("aggregation", refv(&stage.r#ref)),
        ("stage", refv(&stage.block)),
        ("function", optional(origin.function.as_deref(), string)),
        (
            "determinant",
            optional(origin.key.as_ref(), |k| refv(&k.r#ref)),
        ),
        (
            "aggregate",
            optional(aggregate.as_ref(), |a| refv(&a.r#ref)),
        ),
        (
            "arguments",
            Value::Array(
                aggregate
                    .iter()
                    .flat_map(|a| a.arguments.iter().map(|r| refv(r)))
                    .collect(),
            ),
        ),
        (
            "inputs",
            Value::Array(origin.inputs.iter().map(plan_refv).collect()),
        ),
        ("result", plan_refv(&origin.result)),
    ])
}

/// py: `_project/project_sql_emission.py:781`: one window occurrence result, as its retained
/// identity.
pub fn _window_provenance(origin: &WindowOrigin) -> Value {
    let window = &origin.window;
    object(vec![
        ("role", string(&origin.kind)),
        ("function", optional(origin.function.as_deref(), string)),
        ("selected", Value::Bool(origin.selected)),
        ("window", refv(&window.r#ref)),
        ("stage", refv(&window.block)),
        ("definition", refv(&window.definition)),
        ("policy", refv(&window.policy)),
        (
            "arguments",
            Value::Array(window.arguments.iter().map(|r| refv(r)).collect()),
        ),
        (
            "uses",
            Value::Array(window.uses.iter().map(|r| refv(r)).collect()),
        ),
        (
            "inputs",
            Value::Array(origin.inputs.iter().map(plan_refv).collect()),
        ),
        ("result", plan_refv(&origin.result)),
    ])
}

/// py: `_project/project_sql_emission.py:800`: one canonical visible window output's complete
/// public description.
pub fn _window_column(
    column: &WindowProjectionColumn,
    image: &StageColumn,
    realization: &Realization,
) -> Value {
    let origin = image
        .window
        .as_ref()
        .expect("AssertionError: a window column has a window origin");
    let [logical, nullable, representation] = realized(realization);
    object(vec![
        ("ordinal", int(column.ordinal)),
        ("label", string(&column.label)),
        logical,
        nullable,
        representation,
        (
            "correspondence",
            object(vec![
                ("window_origin", _window_provenance(origin)),
                ("input_port", refv(&column.input_port)),
                ("export", refv(&column.export.r#ref)),
                ("projection", refv(&column.projection.r#ref)),
                ("sql_symbol", int(column.symbol.position)),
            ]),
        ),
    ])
}

/// py: `_project/project_sql_emission.py:834`: one canonical visible aggregate output's
/// complete public description.
pub fn _aggregate_column(
    ast: &Ast,
    column: &AggregateProjectionColumn,
    image: &StageColumn,
    realization: &Realization,
    slots: &Slots,
) -> Value {
    let origin = image
        .aggregate
        .as_ref()
        .expect("AssertionError: an aggregate column has an aggregate origin");
    let mut correspondence = object(vec![
        ("aggregate_origin", _aggregate_provenance(origin)),
        ("input_port", refv(&column.input_port)),
        ("export", refv(&column.export.r#ref)),
        ("projection", refv(&column.projection.r#ref)),
        ("sql_symbol", int(column.symbol.position)),
    ]);
    if let Some(literal) = &image.literal {
        // A constant-valued determinant keeps the producing literal's own origin; grouping by
        // its value never turns it into a fresh constant here.
        set(
            &mut correspondence,
            "literal_origin",
            literal_origin(ast, literal, slots),
        );
    }
    let [logical, nullable, representation] = realized(realization);
    object(vec![
        ("ordinal", int(column.ordinal)),
        ("label", string(&column.label)),
        logical,
        nullable,
        representation,
        ("correspondence", correspondence),
    ])
}

/// py: `_project/project_sql_emission.py:886`: project exact Collect bindings already retained
/// by verified R23 subjects (keyed by the Collect's ref).
pub fn _collect_evidence(artifact: &EmissionArtifactBase) -> IndexMap<*const Ref, Value> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    type Binding = (Arc<Ref>, Arc<Ref>, Arc<Ref>, Vec<Arc<Ref>>);
    let mut bindings: IndexMap<*const Ref, Binding> = IndexMap::new();
    let mut occurrences: HashMap<*const Ref, usize> = HashMap::new();
    let mut expected: HashMap<*const Ref, usize> = HashMap::new();
    for item in &artifact.generated_requirements {
        if item.kind == "collect_lateral" {
            let AstSubject::Ref(PlanRef::Project(subject)) = &item.subject else {
                panic!("ValueError: Collect evidence inventory differs from its requirements.")
            };
            *expected.entry(Arc::as_ptr(subject)).or_default() += 1;
        }
        let AstSubject::Lateral(lateral) = &item.subject else {
            continue;
        };
        if item.kind != "read_only_select_bytes" {
            continue;
        }
        let (collect, target) = (&lateral.collect, &lateral.target);
        let Producer::Unit(Unit::Result(producer)) = &target.producer else {
            panic!("ValueError: Collect evidence requires its complete result terminal.")
        };
        let exports: Vec<Arc<Ref>> = producer
            .columns
            .iter()
            .map(|column| match column {
                R::ResultColumn(c) => c.export.r#ref().clone(),
                R::ResultGroupColumn(c) => c.export.r#ref().clone(),
            })
            .collect();
        let binding: Binding = (
            target.r#use.r#ref.clone(),
            producer.definition.original.r#ref.clone(),
            producer.block().r#ref.clone(),
            exports,
        );
        if !Arc::ptr_eq(&binding.0, &collect.r#use)
            || binding.3.len() != collect.children.len()
            || binding
                .3
                .iter()
                .zip(&collect.children)
                .any(|(actual, child)| !Arc::ptr_eq(actual, child))
        {
            panic!("ValueError: Collect evidence lost its exact use or children.");
        }
        let key = Arc::as_ptr(&collect.r#ref);
        match bindings.get(&key) {
            Some(prior) => {
                if !Arc::ptr_eq(&prior.0, &binding.0)
                    || !Arc::ptr_eq(&prior.1, &binding.1)
                    || !Arc::ptr_eq(&prior.2, &binding.2)
                    || prior
                        .3
                        .iter()
                        .zip(&binding.3)
                        .any(|(a, b)| !Arc::ptr_eq(a, b))
                {
                    panic!("ValueError: Collect evidence has conflicting occurrences.");
                }
            }
            None => {
                bindings.insert(key, binding);
            }
        }
        *occurrences.entry(key).or_default() += 1;
    }
    if occurrences != expected {
        panic!("ValueError: Collect evidence inventory differs from its requirements.");
    }
    bindings
        .into_iter()
        .map(|(key, (r#use, producer, terminal, children))| {
            (
                key,
                Value::Array(vec![object(vec![
                    ("use", refv(&r#use)),
                    ("producer", refv(&producer)),
                    ("terminal", refv(&terminal)),
                    (
                        "children",
                        Value::Array(children.iter().map(|c| refv(c)).collect()),
                    ),
                ])]),
            )
        })
        .collect()
}

/// The generated requirement kinds whose subject is its own plan ref.
const REF_SUBJECT_KINDS: &[&str] = &[
    "cte_definition",
    "terminal_column",
    "named_use",
    "immediate_terminal",
    "stage_use",
    "stage_terminal",
    "value_projection",
    "carry_projection",
    "computed_projection",
    "predicate_root",
    "join",
    "join_input",
    "join_output",
    "join_use",
    "join_terminal",
    "relationship_equality",
    "match_condition",
    "full_condition",
    "null_extension",
    "membership",
    "correlation",
    "sentinel",
    "group_key",
    "aggregate",
    "result_projection",
    "satisfying_root",
    "reference",
    "arithmetic",
    "comparison",
    "null_test",
    "logical",
    "literal",
    "parameter",
    "query_parameter",
    "type_anchor",
    "unary",
    "distinct_quotient",
    "quotient_field_comparison",
    "relation_ordering",
    "order_item",
    "order_null_posture",
    "static_limit",
    "inner_result_boundary",
    "result_terminal_column",
    "complete_right_terminal",
    "set_operation",
    "set_operand",
    "set_column",
    "set_row_equivalence",
    "values_rows",
    "values_column",
    "table_function",
    "collect_lateral",
    "collect_count",
    "collect_array",
    "collect_ordinal",
];

/// `item.subject` as the plan ref a requirement kind's evidence reads (AttributeError: a
/// defect).
fn subject_ref(subject: &AstSubject) -> &Arc<Ref> {
    match subject {
        AstSubject::Ref(PlanRef::Project(reference)) => reference,
        _ => panic!("AttributeError: the requirement subject is not a plan ref"),
    }
}

/// An evidence list built by a family's `requirement_evidence`.
fn evidence_list(items: Vec<IndexMap<String, Value>>) -> Vec<Value> {
    items
        .into_iter()
        .map(|item| {
            Value::Object(
                item.into_iter()
                    .map(|(key, value)| (Key::Str(PyStr::from(key.as_str())), value))
                    .collect(),
            )
        })
        .collect()
}

/// py: `_project/project_sql_emission.py:942`
pub fn _document(
    ast: &Ast,
    artifact: &EmissionArtifactBase,
    request: &PreparedEmission,
    columns: Vec<Value>,
    slots: &Slots,
) -> Value {
    use crate::_project::project_sql_emission_results as resulting;
    use crate::_project::project_sql_emission_sets as setting;
    use crate::_project::project_sql_emission_values as valuing;
    use crate::_project::project_sqlite_emission::{
        _location as source_location, json_value, member_get,
    };
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pietto_project_core::_project::module_catalog::occ_def_name;
    let plan = request
        .plan()
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    let checked = &request.verification;
    let semantic = &checked.completed.semantic_result;
    let owner = &checked.selected_owner;
    let indexes = &request.source_map.source_map.indexes;
    let mut ranges = Vec::new();
    for event in artifact
        .rendered
        .events
        .iter()
        .chain(&artifact.rendered.expression_ranges)
    {
        let origins = event
            .origins
            .iter()
            .map(|entry| {
                let associations = indexes
                    .associations
                    .get(&entry.r#ref())
                    .unwrap_or_else(|| panic!("KeyError: source map entry"));
                object(vec![
                    ("position", int(entry.position)),
                    ("role", string(entry.original.role.value())),
                    (
                        "sources",
                        Value::Array(
                            associations
                                .iter()
                                .map(|a| {
                                    object(vec![
                                        ("path", string(a.site.source.display_path())),
                                        ("kind", string(a.kind.value())),
                                        ("location", source_location(&a.site.location)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect();
        ranges.push(object(vec![
            ("start", int(event.start)),
            ("end", int(event.end)),
            ("kind", string(&event.kind)),
            ("role", string(&event.role)),
            ("subject", subject_refv(&event.subject)),
            ("origins", Value::Array(origins)),
        ]));
    }
    let mut requirements = Vec::new();
    for (i, item) in artifact.original_requirements.iter().enumerate() {
        let demand = &request.assessment.assessment.demands[i];
        requirements.push(object(vec![
            ("denominator", string("original")),
            ("ordinal", int(i as i64)),
            ("kind", string(item.entry.family.value())),
            ("subject", refv(&item.entry.subject)),
            ("rule", string(&item.rule)),
            ("disposition", string("checked_rule")),
            ("premises", Value::Array(Vec::new())),
            (
                "evidence",
                Value::Array(
                    demand
                        .aspects
                        .iter()
                        .map(|aspect| {
                            Value::Array(
                                aspect.outcomes.iter().map(|s| string(s.value())).collect(),
                            )
                        })
                        .collect(),
                ),
            ),
        ]));
    }
    let collect_evidence = _collect_evidence(artifact);
    let units = match &artifact.ast {
        Q::SQLSelect(_) => &[][..],
        query => statement_units(&artifact.arena, query),
    };
    for (i, item) in artifact.generated_requirements.iter().enumerate() {
        let kind = item.kind.as_str();
        let mut evidence = Vec::new();
        if matches!(
            kind,
            "literal"
                | "unary"
                | "reference"
                | "arithmetic"
                | "comparison"
                | "between"
                | "scalar_call"
                | "logical"
                | "null_test"
        ) {
            let position =
                usize::try_from(subject_ref(&item.subject).position).expect("a position");
            let expression = &plan.expressions[position];
            evidence = vec![match kind {
                "literal" => {
                    let original = Original::Expression(expression.clone());
                    let tag = tag_of(ast, &original);
                    let literal = match expression {
                        E::ProjectSQLLiteral(l) => l.expression,
                        E::ProjectSQLBoundLiteral(l) => l.expression,
                        _ => panic!("AttributeError: a literal requirement names a literal"),
                    };
                    let value = PyValue::from(&ast.get(literal).value.typed(tag.unwrap_or("")));
                    object(vec![
                        ("tag", optional(tag, string)),
                        ("value", py_json(&wire_value(tag.unwrap_or(""), &value))),
                    ])
                }
                "reference" => {
                    let (site, block) = expression_site(expression);
                    object(vec![("site", refv(&site)), ("context", refv(&block))])
                }
                "null_test" => {
                    let E::ProjectSQLIsNull(test) = expression else {
                        panic!("AttributeError: a null_test requirement names a null test")
                    };
                    object(vec![(
                        "operator",
                        string(if ast.get(test.expression).negated {
                            "is not null"
                        } else {
                            "is null"
                        }),
                    )])
                }
                "between" => object(vec![("operator", string("between"))]),
                "scalar_call" => {
                    // py reads `expression.callee_symbol`: both call nodes carry one.
                    let callee = match expression {
                        E::ProjectSQLScalarCall(call) => &call.callee_symbol,
                        E::ProjectSQLAggregateArgumentCall(call) => &call.callee_symbol,
                        _ => panic!("AttributeError: a scalar_call requirement names a call"),
                    };
                    object(vec![
                        ("callable", string(&callee.name)),
                        ("namespace", string(callee.namespace.value())),
                    ])
                }
                _ => object(vec![(
                    "operator",
                    string(expression_operator(ast, expression)),
                )]),
            }];
        } else if kind == "collect_lateral" {
            let key = Arc::as_ptr(subject_ref(&item.subject));
            evidence = match collect_evidence.get(&key) {
                Some(Value::Array(items)) => items.clone(),
                _ => panic!("KeyError: collect evidence"),
            };
        } else if kind == "query_parameter" {
            let subject = subject_ref(&item.subject);
            let position = usize::try_from(subject.position).expect("a position");
            let read: Vec<_> = match subject.kind.value() {
                "window_argument" => (plan.window_arguments[position].parameter.iter()).collect(),
                "window_policy" => (plan.window_policies[position].frame_parameters.iter())
                    .map(|read| &read.parameter)
                    .collect(),
                "result_limit" => (plan.result_limits[position].parameter.iter())
                    .map(|read| &read.parameter)
                    .collect(),
                _ => match &plan.expressions[position] {
                    E::ProjectSQLParameterRead(read) => vec![&read.parameter],
                    _ => Vec::new(),
                },
            };
            assert!(
                !read.is_empty(),
                "a query_parameter requirement names a read"
            );
            evidence = (read.into_iter())
                .map(|parameter| object(vec![("parameter", int(parameter.ordinal))]))
                .collect();
        } else if matches!(
            kind,
            "distinct_quotient"
                | "relation_ordering"
                | "order_item"
                | "order_null_posture"
                | "static_limit"
        ) {
            evidence = evidence_list(resulting::requirement_evidence(
                units,
                kind,
                subject_ref(&item.subject),
            ));
        } else if matches!(kind, "set_operation" | "set_row_equivalence" | "set_column") {
            evidence = evidence_list(setting::requirement_evidence(
                units,
                kind,
                subject_ref(&item.subject),
            ));
        } else if matches!(kind, "values_rows" | "values_column" | "table_function") {
            evidence = evidence_list(valuing::requirement_evidence(
                units,
                kind,
                subject_ref(&item.subject),
            ));
        }
        // How the target itself may fail this operation, in place of a static proof.
        evidence.extend(item.evidence.iter().filter_map(|token| {
            let key = match token.as_str() {
                rows::TARGET_CHECKED_SIGNED64_DIVISION => return None,
                rows::TARGET_CHECKED_BINARY64_DIVISION => "division_by_zero",
                rows::TARGET_CHECKED_BINARY64_UNDERFLOW => "underflow",
                rows::TARGET_CHECKED_TEXT_PACKET => "limit_exceeded",
                _ => "overflow",
            };
            Some(object(vec![(key, string(token))]))
        }));
        requirements.push(object(vec![
            ("denominator", string("generated")),
            ("ordinal", int(i as i64)),
            ("kind", string(kind)),
            (
                "subject",
                if REF_SUBJECT_KINDS.contains(&kind) {
                    requirement_refv(&item.subject)
                } else {
                    object(vec![("kind", string(kind)), ("position", int(i as i64))])
                },
            ),
            ("rule", string(&item.rule)),
            ("disposition", string("checked_rule")),
            (
                "premises",
                Value::Array(item.premises.iter().map(|p| int(p.position)).collect()),
            ),
            ("evidence", Value::Array(evidence)),
        ]));
    }
    let contract = json_value(&request.normalized_bytes);
    let module = &semantic.modules[usize::try_from(owner.module_position).expect("a position")];
    let sources = semantic
        .trusted_source_snapshots
        .iter()
        .map(|snapshot| {
            source_record(snapshot)
                .unwrap_or_else(|| panic!("AttributeError: an overlay snapshot has no sha256"))
        })
        .collect();
    let parameterized = !plan.parameters.is_empty();
    let tokens: Vec<_> = artifact
        .rendered
        .events
        .iter()
        .filter(|event| event.kind == "parameter")
        .collect();
    assert_eq!(
        artifact.parameter_uses.len(),
        tokens.len(),
        "ValueError: zip() strict"
    );
    let parameter_uses = artifact
        .parameter_uses
        .iter()
        .zip(tokens)
        .map(|(r#use, token)| {
            let mut entry = vec![("use", int(r#use.ordinal))];
            entry.extend(_use_owner(r#use, slots, parameterized));
            entry.extend([
                ("server_index", int(r#use.server_index)),
                ("physical_type", string(&r#use.physical_type)),
                (
                    "range",
                    object(vec![("start", int(token.start)), ("end", int(token.end))]),
                ),
            ]);
            object(entry)
        })
        .collect();
    let mut document = vec![
        (
            "format",
            string(if parameterized {
                PARAMETERIZED_FORMAT
            } else {
                FORMAT
            }),
        ),
        ("status", string("VERIFIED")),
        (
            "target",
            object(vec![
                ("family", string(&request.family)),
                ("release", string(&request.release)),
                (
                    "environment",
                    member_get(&contract, "environment")
                        .unwrap_or_else(|| panic!("KeyError: 'environment'"))
                        .clone(),
                ),
            ]),
        ),
        (
            "request",
            object(vec![
                (
                    "owner",
                    object(vec![
                        ("module", string(&module.path)),
                        ("kind", string(owner.identity.declaration_kind.value())),
                        (
                            "name",
                            optional(occ_def_name(ast, &owner.definition), string),
                        ),
                    ]),
                ),
                ("sources", Value::Array(sources)),
                ("contract", contract),
                ("literal_policy", string(checked.literal_policy.value())),
            ]),
        ),
        (
            "sql",
            string(std::str::from_utf8(&artifact.rendered.sql).expect("UnicodeDecodeError")),
        ),
        (
            "fixed_values",
            Value::Array(
                artifact
                    .fixed_values
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        let digits = Slot::Project(value.slot.clone()).digits();
                        let mut entry = vec![
                            ("slot", int(i as i64)),
                            ("reference", refv(&value.slot.r#ref)),
                            ("site", refv(&value.slot.site.r#ref)),
                            ("tag", string(value.tag.value())),
                            (
                                "value",
                                py_json(&wire_value(value.tag.value(), &fixed_value(value))),
                            ),
                        ];
                        entry.extend(digits.map(|digits| ("parameters", digits_object(digits))));
                        object(entry)
                    })
                    .collect(),
            ),
        ),
        ("parameter_uses", Value::Array(parameter_uses)),
        ("columns", Value::Array(columns)),
        ("ranges", Value::Array(ranges)),
        ("requirements", Value::Array(requirements)),
        (
            "diagnostics",
            statement_diagnostic_values(ast, &request.verification),
        ),
    ];
    document.extend(query_members(ast, &checked.completed, owner));
    if !parameterized {
        return object(document);
    }
    let mut reads: IndexMap<i64, Vec<Original>> = IndexMap::new();
    for expression in &plan.expressions {
        if let E::ProjectSQLParameterRead(read) = expression {
            reads
                .entry(read.parameter.ordinal)
                .or_default()
                .push(Original::Expression(expression.clone()));
        }
    }
    for argument in &plan.window_arguments {
        if let Some(parameter) = &argument.parameter {
            reads
                .entry(parameter.ordinal)
                .or_default()
                .push(Original::WindowArgument(argument.clone()));
        }
    }
    let counts = (plan.window_policies.iter())
        .flat_map(|policy| &policy.frame_parameters)
        .chain((plan.result_limits.iter()).filter_map(|limit| limit.parameter.as_ref()));
    for read in counts {
        reads
            .entry(read.parameter.ordinal)
            .or_default()
            .push(Original::Count(read.clone()));
    }
    document.push((
        "parameters",
        Value::Array(
            plan.parameters
                .iter()
                .map(|parameter| {
                    object(vec![
                        ("parameter", int(parameter.ordinal)),
                        ("name", string(&ast.get(parameter.declaration).name)),
                        ("tag", string(&parameter.tag)),
                        (
                            "nullable",
                            Value::Bool(parameter.value_type.nullability.value() == "nullable"),
                        ),
                        (
                            "reads",
                            Value::Array(
                                reads
                                    .get(&parameter.ordinal)
                                    .map(|found| {
                                        found.iter().map(|r| original_refv(&r.r#ref())).collect()
                                    })
                                    .unwrap_or_default(),
                            ),
                        ),
                    ])
                })
                .collect(),
        ),
    ));
    document.push((
        "binding_obligations",
        Value::Array(binding_obligations(ast, artifact, &plan, &reads)),
    ));
    object(document)
}

/// `fixed.value` of a fixed literal value.
fn fixed_value(value: &ProjectSQLFixedLiteralValue) -> PyValue {
    (&value.value).into()
}

/// `expression.site.ref` and `expression.site.block` of a reference expression.
fn expression_site(
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> (Arc<Ref>, Arc<Ref>) {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    let site = expression.site();
    let block = match &site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
        S::ProjectSQLMatchSite(s) => &s.block,
        S::ProjectSQLAggregateSite(s) => &s.block,
        S::ProjectSQLQualifySite(s) => &s.block,
    }
    .clone();
    (site.r#ref().clone(), block)
}

/// `expression.expression.operator` of an operation expression (AttributeError otherwise).
fn expression_operator<'a>(
    ast: &'a Ast,
    expression: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> &'a str {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    match expression {
        E::ProjectSQLUnary(u) => &ast.get(u.expression).operator,
        E::ProjectSQLBinary(b) => &ast.get(b.expression).operator,
        E::ProjectSQLComparison(c) => &ast.get(c.expression).operator,
        _ => panic!("AttributeError: the expression has no operator"),
    }
}

/// The `binding_obligations` of a parameterized query (py: `_document`'s tail).
fn binding_obligations(
    ast: &Ast,
    artifact: &EmissionArtifactBase,
    plan: &ProjectSQLPlan,
    reads: &IndexMap<i64, Vec<Original>>,
) -> Vec<Value> {
    use crate::_project::project_sql_emission_ast::{Obligation, row_binding_obligations};
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence as Owner;
    use pietto_project_core::_project::query_parameters::parameter_ordinals;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    // A projection chain renders no operation, so it has no obligation.
    let obligations = match &artifact.ast {
        Q::SQLSelect(_) => Vec::new(),
        query => row_binding_obligations(query_units(query)),
    };
    let entry = &plan.parameters[0].owner;
    let owners: HashMap<*const Ref, Arc<Owner>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (Arc::as_ptr(&d.r#ref), d.entry.owner()))
        .collect();
    let window_owners: HashMap<*const Ref, &Arc<Owner>> = plan
        .windows
        .iter()
        .map(|w| {
            let owner = owners
                .get(&Arc::as_ptr(&w.definition))
                .unwrap_or_else(|| panic!("KeyError: window definition"));
            (Arc::as_ptr(&w.r#ref), owner)
        })
        .collect();
    // The block of a read or operation; a window argument has its window's.
    let owner_of = |value: &Original| -> Arc<Owner> {
        match value {
            Original::WindowArgument(argument) => (*window_owners
                .get(&Arc::as_ptr(&argument.window))
                .unwrap_or_else(|| panic!("KeyError: window")))
            .clone(),
            Original::Count(read) => read.owner.clone(),
            Original::Expression(expression) => expression.site().owner().clone(),
            Original::Compiled(_) => panic!("AttributeError: a compiled original"),
        }
    };
    // A relation let reaches a later block as a stage column, so an operation may depend on
    // any parameter a relation let reads (an over-approximation).
    let in_lets: std::collections::BTreeSet<i64> = reads
        .iter()
        .filter(|(_, found)| {
            found
                .iter()
                .any(|read| !Arc::ptr_eq(&owner_of(read), entry))
        })
        .map(|(ordinal, _)| *ordinal)
        .collect();
    obligations
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let (original, realization) = match node {
                Obligation::Read(read) => (read.original.clone(), &read.realization),
                Obligation::Operation(operation) => (
                    Original::Expression((*operation.original).clone()),
                    &operation.realization,
                ),
            };
            let owner = owner_of(&original);
            let O::Definition(D::QueryDef(definition)) = &owner.definition else {
                panic!("AttributeError: a header parameter's owner is a query")
            };
            let root = match &original {
                Original::Expression(expression) => expression.expression().raw(),
                Original::WindowArgument(argument) => argument.expression.raw(),
                Original::Count(read) => read.expression.raw(),
                Original::Compiled(_) => unreachable!("owner_of refused it"),
            };
            // A `let:` binding reaches its readers as a stage column, never as a placeholder,
            // so dependence is read from the authored expression of the subject's own block; a
            // count checks only the one parameter its bare read names.
            let mut parameters = parameter_ordinals(ast, *definition, root);
            if matches!(original, Original::Expression(_)) {
                parameters.extend(in_lets.iter().copied());
            }
            object(vec![
                ("obligation", int(i as i64)),
                ("kind", optional(realization.obligation.as_deref(), string)),
                ("subject", original_refv(&original.r#ref())),
                (
                    "parameters",
                    Value::Array(parameters.into_iter().map(int).collect()),
                ),
            ])
        })
        .collect()
}

/// py: `_project/project_sql_emission.py:1256`: v1 names a slot; v2 names a closed owner, a
/// slot or a header parameter.
pub fn _use_owner(
    r#use: &NativeUse,
    slots: &Slots,
    parameterized: bool,
) -> Vec<(&'static str, Value)> {
    let slot = || {
        int(slot_index(
            slots,
            r#use.slot.as_ref().expect("KeyError: None"),
        ))
    };
    if !parameterized {
        return vec![("slot", slot())];
    }
    if let Some(parameter) = &r#use.parameter {
        let ordinal = match parameter {
            Parameter::Project(p) => p.ordinal,
            Parameter::Compiled(p) => p.ordinal,
        };
        return vec![(
            "owner",
            object(vec![
                ("kind", string("parameter")),
                ("parameter", int(ordinal)),
            ]),
        )];
    }
    vec![(
        "owner",
        object(vec![("kind", string("slot")), ("slot", slot())]),
    )]
}

/// `outcome.diagnostics is artifact.request.verification.completed.diagnostics`: the outcome
/// carries the request's own diagnostics (a copy of the same `Arc`s in the same order).
fn same_diagnostics(found: &[Arc<Diagnostic>], expected: &[Arc<Diagnostic>]) -> bool {
    found.len() == expected.len() && found.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// py: `_project/project_sql_emission.py:1265`
///
/// # Errors
/// Python's `UnicodeEncodeError` for a failure whose text is not UTF-8 (one
/// `_normalized_failure` did not normalize, such as a usage message that joins raw argv).
pub fn serialize_project_sql_emission(outcome: &Arc<EmissionOutcome>) -> Result<Vec<u8>, PyError> {
    serialize_with_verification(outcome).map(|(data, _)| data)
}

/// Whether the document still verifies after the artifact and byte-limit checks.
pub(super) fn serialize_with_verification(
    outcome: &Arc<EmissionOutcome>,
) -> Result<(Vec<u8>, bool), PyError> {
    use crate::_project::project_sql_emission_ast::resource_limits;
    use crate::_project::project_sql_emission_verification::verify_project_sql_emission;
    let replaced;
    let mut outcome = outcome;
    if outcome.status == "VERIFIED" {
        let artifact = outcome
            .artifact
            .as_ref()
            .and_then(|a| a.base().map(|b| (a, b)));
        let accepted = artifact.is_some_and(|(artifact, base)| {
            outcome.blockers.is_empty()
                && outcome.cli_errors.is_empty()
                && same_diagnostics(
                    &outcome.diagnostics,
                    &base.request.verification.completed.diagnostics,
                )
                && verify_project_sql_emission(artifact, &base.request).verified()
        });
        let blocker = match artifact {
            Some((_, base)) if accepted => {
                let mut data = (outcome.written.get().cloned())
                    .unwrap_or_else(|| canonical_bytes(&_public_document(outcome)));
                data.push(b'\n');
                if i64::try_from(data.len()).unwrap_or(i64::MAX)
                    <= resource_limits(&base.request).artifact_bytes
                {
                    return Ok((data, true));
                }
                one("PIE-B1007", "artifact_byte_limit_exceeded")
            }
            _ => one("PIE-B1008", "internal_artifact_correspondence"),
        };
        replaced = Arc::new(EmissionOutcome::failure(
            "BLOCKED",
            outcome.diagnostics.clone(),
            blocker,
            vec![],
            outcome.family.clone(),
        ));
        outcome = &replaced;
    }
    let blocked_without_cause = outcome.status == "BLOCKED"
        && outcome.blockers.is_empty()
        && !outcome
            .diagnostics
            .iter()
            .any(|d| d.severity.value() == "error");
    if !matches!(outcome.status.as_str(), "INPUT_REJECTED" | "BLOCKED")
        || outcome.artifact.is_some()
        || (outcome.status == "INPUT_REJECTED") != !outcome.cli_errors.is_empty()
        || blocked_without_cause
        || outcome
            .blockers
            .iter()
            .any(|b| !CODES.iter().any(|(code, _)| *code == b.code))
    {
        // Python's ValueError, which no caller catches: a defect, not an outcome.
        panic!("Invalid emission failure branch.");
    }
    let mut data = canonical(&_failure(outcome))?;
    data.push(b'\n');
    Ok((data, false))
}

/// py: `_project/project_sql_emission.py:1310`
pub trait CompiledEmissionArtifact: Send + Sync {
    /// py: line 1321
    fn __repr__(&self) -> String {
        "CompiledEmissionArtifact(request=..., ast=..., rendered=...)".to_owned()
    }
}
/// The base class's own instances.
#[derive(Clone)]
pub struct CompiledEmissionArtifactBase {
    pub request:
        std::sync::Arc<crate::_project::project_sql_emission_contract::CompiledPreparedEmission>,
    pub ast: std::sync::Arc<crate::_project::project_sql_emission_ast::CompiledSQLQuery>,
    pub rendered: std::sync::Arc<crate::_project::project_sql_emission_rendering::RenderedSQL>,
    pub original_requirements:
        Vec<std::sync::Arc<crate::_project::project_sql_emission_ast::OriginalRequirement>>,
    pub generated_requirements:
        Vec<std::sync::Arc<crate::_project::project_sql_emission_ast::GeneratedRequirement>>,
    pub fixed_values:
        Vec<std::sync::Arc<pietto_plan::_project::project_sql_plan::CompiledFixedValue>>,
    pub parameter_uses:
        Vec<std::sync::Arc<pietto_plan::_project::project_sql_emission_parameters::NativeUse>>,
    /// Its complete check passed (without a guard).
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
impl CompiledEmissionArtifact for CompiledEmissionArtifactBase {}
