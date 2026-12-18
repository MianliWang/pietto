//! The plan group's forge fixtures (`stage2/lanes/L5-FORGE-INDEX.md` §3): projects built from
//! source text, the selected-plan roots of `tests/_pietto_plan_selected.py` and
//! `tests/_pietto_plan_joins.py`, `_graft` (a copy whose fields are set without any check), list
//! mutators and `assert_py_err!`. Each test binary that forges declares `mod forge;`.
#![allow(dead_code, unused_macros, unused_imports)] // each binary uses a part
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

/// `impl Graft` for each listed struct (every field named: a new field fails to compile here).
macro_rules! graftable {
    ($($ty:path { $($field:ident),* $(,)? })*) => {$(
        impl Graft for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        }
    )*};
}

/// `_graft(value, field=changed, ...)`: a copy of `value` (an `Arc` or a reference) with the
/// fields set and no check run.
macro_rules! graft {
    ($base:expr $(, $field:ident = $value:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut forged = {
            use $crate::forge::Graft as _;
            $base.forge_copy()
        };
        $(forged.$field = $value;)*
        forged
    }};
}

/// `_graft(...)` wrapped in a new `Arc` (most plan records are held as `Arc`s).
macro_rules! graft_arc {
    ($($tokens:tt)*) => { ::std::sync::Arc::new(graft!($($tokens)*)) };
}

/// `dataclasses.replace(value, field=changed, ...)`: `graft!` and then the type's
/// `__post_init__()` (Python's `replace` re-runs it): `Ok(copy)` or its refusal.
macro_rules! replace {
    ($base:expr $(, $field:ident = $value:expr)* $(,)?) => {{
        let forged = graft!($base $(, $field = $value)*);
        forged.__post_init__().map(|()| forged)
    }};
}

/// `with pytest.raises(Class[ | Class...], match=pattern)`: the class (or a subclass) and
/// `re.search(pattern, str(exc))`.
macro_rules! assert_py_err {
    ($result:expr, $($class:ident)|+, $pattern:expr) => {{
        match $result {
            Ok(_) => panic!("did not raise {}", stringify!($($class)|+)),
            Err(error) => {
                use $crate::forge::PyRaised as _;
                let (class, message) = (error.class(), error.message());
                assert!(
                    [$(stringify!($class)),+].iter().any(|e| $crate::forge::catches(e, class)),
                    "raised {class}: {message}"
                );
                assert!(
                    $crate::forge::searches($pattern, message),
                    "{message:?} does not match {:?}",
                    $pattern
                );
            }
        }
    }};
}

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBindings, ProjectSQLPlan, Raised, build_project_sql_bindings, build_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_inspection::{
    inspect_project_sql_bindings, inspect_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLBindingVerification, ProjectSQLPlanVerification, ProjectSQLPlanVerificationIssue,
    verify_project_sql_bindings, verify_project_sql_plan,
};
use pietto_plan::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable as Bindings;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result, with_project_single_match_requests,
};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchRequest, ProjectSingleMatchScope, ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    ProjectIRQueryBlockAnalysisBundle, build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
};

/// Python's default literal policy (`PRESERVE_LITERALS`).
pub const PRESERVE: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::PreserveLiterals;

/// A project directory with `pietto.toml` and `files`, unique per call (the tests run in
/// parallel and share names).
pub fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge_{}_{name}_{call}", std::process::id()));
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("config");
    for (path, text) in files {
        std::fs::write(root.join(path), text).expect("source");
    }
    root
}

/// `_pietto_project_join._completed` into `ast` (one arena per test, as Python has one heap):
/// the parse must succeed; the result is not asserted ok.
pub fn completed(
    ast: &mut Ast,
    name: &str,
    source: &str,
) -> Arc<ProjectConcreteCompletedSemanticResult> {
    completed_files(ast, name, &[("main.pietto", source)])
}

/// `completed` of a project with several files.
pub fn completed_files(
    ast: &mut Ast,
    name: &str,
    files: &[(&str, &str)],
) -> Arc<ProjectConcreteCompletedSemanticResult> {
    let root = project(name, files);
    let parsed = check_project_parse_only(ast, &StrOrPath::Path(root), None, &BTreeSet::new());
    assert!(parsed.ok(), "{name}: {:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(ast, &semantic).expect("complete project")
    else {
        panic!("{name}: not concrete")
    };
    completed
}

/// `_pietto_plan_joins._requests`: one direct-binary request per join condition.
pub fn requests(
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Vec<Arc<ProjectSingleMatchRequest>> {
    let entries = match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries.clone(),
    };
    (entries.iter())
        .map(|condition| {
            Arc::new(ProjectSingleMatchRequest {
                owner: condition.r#use.owner.clone(),
                r#use: condition.r#use.clone(),
                scope: ProjectSingleMatchScope::DirectBinary,
                unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                condition: None,
                input_pairs: None,
            })
        })
        .collect()
}

/// The verified roots one selected plan is built from (`_pietto_plan_selected._roots`).
pub struct Roots {
    pub ast: Rc<Ast>,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub selected: Arc<ProjectDeclarationOccurrence>,
}

/// `_pietto_plan_selected._roots` (or, `joined`, `_pietto_plan_joins._roots(..., _requests)`) of
/// each source, all in one arena: a graft from one into another is a foreign node, as in Python.
pub fn many(name: &str, sources: &[&str], joined: bool) -> Vec<Roots> {
    match joined {
        true => many_requests(name, sources, &|_, c| requests(c)),
        false => many_requests(name, sources, &|_, _| Vec::new()),
    }
}

/// The request hook of `_pietto_plan_joins._roots(path, source, requests)`.
pub type Requests<'a> = dyn Fn(&Ast, &ProjectConcreteCompletedSemanticResult) -> Vec<Arc<ProjectSingleMatchRequest>>
    + 'a;

/// `_pietto_plan_joins._roots(path, source, requests)` of each source (one arena); no requests
/// leaves the completed result as it is.
pub fn many_requests(name: &str, sources: &[&str], requests: &Requests) -> Vec<Roots> {
    let mut ast = Ast::new();
    let completed: Vec<_> = (sources.iter())
        .map(|source| self::completed(&mut ast, name, source))
        .collect();
    let completed: Vec<_> = (completed.into_iter())
        .map(|c| match requests(&ast, &c) {
            r if r.is_empty() => c,
            r => with_project_single_match_requests(&ast, &c, &r),
        })
        .collect();
    let ast = Rc::new(ast);
    (completed.into_iter())
        .map(|c| Roots::new(ast.clone(), c))
        .collect()
}

/// `_pietto_plan_selected._roots` of a project with several files.
pub fn roots_files(name: &str, files: &[(&str, &str)]) -> Roots {
    let mut ast = Ast::new();
    let completed = completed_files(&mut ast, name, files);
    Roots::new(Rc::new(ast), completed)
}

/// `_pietto_plan_selected._roots`.
pub fn roots(name: &str, source: &str) -> Roots {
    many(name, &[source], false).remove(0)
}

/// `_pietto_plan_joins._roots(path, source, _requests)`.
pub fn joined_roots(name: &str, source: &str) -> Roots {
    many(name, &[source], true).remove(0)
}

impl Roots {
    /// The query-block IR of `completed`, verified, its bundle and the owner named `result`.
    pub fn new(ast: Rc<Ast>, completed: Arc<ProjectConcreteCompletedSemanticResult>) -> Self {
        let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
        let verification = verify_project_query_block_ir(&ir, &ast).expect("verified ir");
        assert!(verification.verified(), "{:?}", verification.issues);
        let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("bundle");
        let mut owners = (ir.owners.iter()).filter(|o| o.identity.declared_name == "result");
        let selected = owners.next().expect("result").clone();
        assert!(owners.next().is_none(), "one result");
        Roots {
            ast,
            completed,
            bundle,
            selected,
        }
    }

    /// `build_project_sql_plan(*roots, literal_policy=policy)`.
    pub fn build(&self, policy: ProjectSQLLiteralPolicy) -> Result<Plan, Raised> {
        build_project_sql_plan(
            &self.ast,
            &self.completed,
            &self.bundle,
            &self.selected,
            policy,
        )
    }

    /// A built plan (not unavailable).
    pub fn plan(&self, policy: ProjectSQLLiteralPolicy) -> Arc<ProjectSQLPlan> {
        let Plan::ProjectSQLPlan(plan) = self.build(policy).expect("plan") else {
            panic!("plan unavailable")
        };
        plan
    }

    /// `verify_project_sql_plan(plan, *roots, literal_policy=policy)`.
    pub fn verify(
        &self,
        plan: &Plan,
        policy: ProjectSQLLiteralPolicy,
    ) -> Result<Arc<ProjectSQLPlanVerification>, Raised> {
        verify_project_sql_plan(
            &self.ast,
            plan,
            &self.completed,
            &self.bundle,
            &self.selected,
            policy,
            None,
        )
    }

    /// `verify_project_sql_plan(plan, *roots, literal_policy=policy).issues`: Python's exact
    /// refusal, for ports whose forgeries more than one check refuses.
    pub fn issues(
        &self,
        plan: ProjectSQLPlan,
        policy: ProjectSQLLiteralPolicy,
    ) -> Vec<ProjectSQLPlanVerificationIssue> {
        let checked = self.verify(&Plan::ProjectSQLPlan(Arc::new(plan)), policy);
        checked.expect("verification").issues.clone()
    }

    /// Whether `plan` verifies under `policy`.
    pub fn verified(&self, plan: ProjectSQLPlan, policy: ProjectSQLLiteralPolicy) -> bool {
        self.verify(&Plan::ProjectSQLPlan(Arc::new(plan)), policy)
            .is_ok_and(|verification| verification.verified())
    }

    /// `checked = verify(forged); assert not checked.verified; with raises(ValueError,
    /// match="VERIFIED"): inspect(checked)`.
    pub fn assert_refused(&self, plan: ProjectSQLPlan, at: &str) {
        let checked = self
            .verify(&Plan::ProjectSQLPlan(Arc::new(plan)), PRESERVE)
            .unwrap_or_else(|error| panic!("{at}: verification raised {error:?}"));
        assert!(!checked.verified(), "{at}: still verifies");
        assert_py_err!(
            inspect_project_sql_plan(&self.ast, &checked),
            ValueError,
            "VERIFIED"
        );
    }
}

impl Roots {
    /// `build_project_sql_bindings(*roots)`, available.
    pub fn bindings(&self) -> Arc<ProjectSQLBindings> {
        let built =
            build_project_sql_bindings(&self.ast, &self.completed, &self.bundle, &self.selected);
        let Bindings::ProjectSQLBindings(bindings) = built.expect("bindings") else {
            panic!("bindings unavailable")
        };
        bindings
    }

    /// `verify_project_sql_bindings(bindings, *roots)`.
    pub fn verify_bindings(
        &self,
        bindings: ProjectSQLBindings,
    ) -> Result<Arc<ProjectSQLBindingVerification>, Raised> {
        verify_project_sql_bindings(
            &self.ast,
            &Bindings::ProjectSQLBindings(Arc::new(bindings)),
            &self.completed,
            &self.bundle,
            &self.selected,
        )
    }

    /// `result = verify_project_sql_bindings(forged, *roots); assert not result.verified;
    /// with raises(ValueError, match="VERIFIED"): inspect_project_sql_bindings(result)`.
    pub fn assert_bindings_refused(&self, bindings: ProjectSQLBindings, at: &str) {
        let checked = (self.verify_bindings(bindings))
            .unwrap_or_else(|error| panic!("{at}: verification raised {error:?}"));
        assert!(!checked.verified(), "{at}: still verifies");
        assert_py_err!(
            inspect_project_sql_bindings(&self.ast, &checked),
            ValueError,
            "VERIFIED"
        );
    }
}

/// A field-by-field copy: the receiver of `_graft` (`copy(value)` then `object.__setattr__`).
pub trait Graft {
    fn forge_copy(&self) -> Self;
}

include!("graftable.rs");

// ---- Stand-ins for Python's ad hoc `ast.Node`/`ast.Expression` subclasses (lane l5orphans).

/// A span for the stand-in nodes (the readers refuse by kind and never read it).
pub fn stand_in_span() -> pietto_ast::ast_nodes::Span {
    pietto_ast::ast_nodes::Span {
        path: None,
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
        occurrence: 0,
    }
}

/// `UnknownExpression(ast.Expression)`: a kind no result reader admits.
pub fn unknown_expression(ast: &mut Ast) -> pietto_ast::ast_nodes::Expr {
    pietto_ast::ast_nodes::Expr::CollectRelationExpr(ast.push(
        pietto_ast::ast_nodes::CollectRelationExpr {
            span: stand_in_span(),
            relation_name: "unknown".to_owned(),
        },
    ))
}

/// `UnknownDefinition(ast.Node)`: the one owner definition outside `_KNOWN_DEFINITIONS` a Rust
/// entry can carry, a relationship template.
pub fn unknown_definition(
    ast: &mut Ast,
) -> pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 {
    let body = unknown_expression(ast);
    pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652::RelationshipTemplate(ast.push(
        pietto_ast::ast_nodes::RelationshipTemplate {
            span: stand_in_span(),
            name: "Unknown".to_owned(),
            parameters: Vec::new(),
            body,
        },
    ))
}

/// `patch.setattr(owner, "definition", definition)` seen through one entry (of the concrete or
/// the query-block entry union, which share these variants): a copy of the entry whose owner is
/// a copy with `definition`.
macro_rules! owner_changed {
    ($Enum:ident, $entry:expr, $definition:expr) => {{
        let definition = $definition;
        macro_rules! owned {
            ($e:expr, $variant:ident) => {{
                let owner = graft_arc!($e.semantic_entry.owner, definition = definition);
                let semantic_entry = graft_arc!($e.semantic_entry, owner = owner);
                $Enum::$variant(graft_arc!($e, semantic_entry = semantic_entry))
            }};
        }
        #[allow(unreachable_patterns)]
        match $entry {
            $Enum::ProjectIRReusedEffectiveOutput(e) => owned!(e, ProjectIRReusedEffectiveOutput),
            $Enum::ProjectIRReboundExistingOutput(e) => owned!(e, ProjectIRReboundExistingOutput),
            $Enum::ProjectIRCompletedQueryBlockOutput(e) => {
                owned!(e, ProjectIRCompletedQueryBlockOutput)
            }
            $Enum::ProjectIRCompletedSetOperationOutput(e) => {
                let root = &e.semantic_entry.root;
                let owner = graft_arc!(root.owner, definition = definition);
                let root = graft_arc!(root, owner = owner);
                let semantic_entry = graft_arc!(e.semantic_entry, root = root);
                $Enum::ProjectIRCompletedSetOperationOutput(graft_arc!(
                    e,
                    semantic_entry = semantic_entry
                ))
            }
            _ => panic!("no owner definition to change on this entry"),
        }
    }};
}

/// [`owner_changed!`] of a concrete entry.
pub fn concrete_owner_changed(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    definition: pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as E;
    owner_changed!(E, entry, definition)
}

/// [`owner_changed!`] of a query-block entry.
pub fn entry_owner_changed(
    entry: &pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    definition: pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
    owner_changed!(E, entry, definition)
}

/// `patch.setattr(owner, "definition", definition)` on the owner of binding `i`: a copy of the
/// plan whose binding `i` holds an entry with the changed owner.
pub fn with_owner_definition(
    plan: &ProjectSQLPlan,
    i: usize,
    definition: pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> ProjectSQLPlan {
    let entry = concrete_owner_changed(&plan.bindings.definitions[i].entry, definition);
    graft!(
        plan,
        bindings = graft_arc!(
            plan.bindings,
            definitions = with_entry(&plan.bindings.definitions, i, |d| graft_arc!(
                d,
                entry = entry.clone()
            ))
        )
    )
}

/// The analysis bundle whose root snapshot holds `entry` at position `i` of its entries.
pub fn with_root_entry(
    bundle: &ProjectIRQueryBlockAnalysisBundle,
    i: usize,
    entry: pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Arc<ProjectIRQueryBlockAnalysisBundle> {
    let root = bundle.root();
    let root = graft_arc!(
        root,
        entries = with_entry(&root.entries, i, |_| entry.clone())
    );
    graft_arc!(
        bundle,
        verification = graft_arc!(bundle.verification, root = root)
    )
}

/// `original[1:]`.
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}

/// `original[:-1]`.
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}

/// `(*original, original[0])`.
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut changed = items.to_vec();
    changed.push(items[0].clone());
    changed
}

/// `tuple(reversed(original))`.
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}

/// `()`.
pub fn emptied<T>(_items: &[T]) -> Vec<T> {
    Vec::new()
}

/// `original` with items `i` and `j` exchanged.
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut changed = items.to_vec();
    changed.swap(i, j);
    changed
}

/// `(*original[:i], change(original[i]), *original[i + 1:])`.
pub fn with_entry<T: Clone>(items: &[T], i: usize, change: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut changed = items.to_vec();
    changed[i] = change(&items[i]);
    changed
}

/// `getattr(foreign, section)`: another product's inventory.
pub fn graft_from<T: Clone>(other: &[T]) -> Vec<T> {
    other.to_vec()
}

/// A raised Python exception: its class name and `str(exc)`.
pub trait PyRaised {
    fn class(&self) -> &str;
    fn message(&self) -> &str;
}

impl PyRaised for Raised {
    fn class(&self) -> &str {
        self.class
    }
    fn message(&self) -> &str {
        &self.message
    }
}

impl PyRaised for pyvalue::PyError {
    fn class(&self) -> &str {
        self.kind.name()
    }
    fn message(&self) -> &str {
        &self.message
    }
}

/// `re.search(pattern, message)`.
pub fn searches(pattern: &str, message: &str) -> bool {
    regex::Regex::new(pattern)
        .expect("pattern")
        .is_match(message)
}

/// Whether `pytest.raises(expected)` catches `class` (the `ValueError` subclasses included).
pub fn catches(expected: &str, class: &str) -> bool {
    expected == class
        || (expected == "ValueError"
            && [
                "UnicodeEncodeError",
                "UnicodeDecodeError",
                "JSONDecodeError",
            ]
            .contains(&class))
}
