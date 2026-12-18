//! `tests/test_semantic_join_existence.py`: the hidden SEMI/ANTI JOIN of an existence filter
//! before a later JOIN refuses foreign roots, roles and prefixes (`project_current_joins`), and
//! an ANY tail capture keeps the single-file inline expansion limit.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentPreMatchInputs;
use pietto_project_core::_project::project_current_joins::{
    _CurrentPrefix, ProjectCurrentBinaryJoin,
};

use crate::forge::{Project, py_panic};

/// `_pietto_project_join.BASE`.
const BASE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\n";

/// `_pietto_project_join._source(predicate)` (an INNER JOIN of `r`).
fn source(predicate: &str) -> String {
    format!(
        "{BASE}query result:\n    from lhs\n    let r = rhs\n    inner join r on {predicate}\n    select:\n        id = lhs.id\n"
    )
}

/// `_existence_source(predicate, kind)`: the JOIN of `r` replaced by an existence filter.
fn existence_source(predicate: &str, kind: &str) -> String {
    let negation = if kind == "anti" { "not " } else { "" };
    source(predicate).replace(
        &format!("    inner join r on {predicate}\n"),
        &format!("    where {negation}any({predicate} for r in r)\n"),
    )
}

/// The later `next_right` JOIN both forge rows append.
fn with_next_right(source: &str) -> String {
    source.replace(
        "    select:\n",
        "    let next_right = rhs\n    inner join next_right on lhs.id == next_right.id\n    select:\n",
    )
}

/// `_completed(root, source)`, parsed into `ast` (two projects a test grafts share one arena).
fn completed_in(
    ast: &mut Ast,
    name: &str,
    main: &str,
) -> (Project, Arc<ProjectConcreteCompletedSemanticResult>) {
    let project = Project::new(name, &[("main.pietto", main)]);
    let parsed = project.parse_into(ast);
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(ast, &semantic).expect("complete project")
    else {
        panic!("not concrete")
    };
    (project, completed)
}

fn joins(completed: &ProjectConcreteCompletedSemanticResult) -> Vec<Arc<ProjectCurrentBinaryJoin>> {
    completed.roots.effective_outputs.current_regions[0]
        .joins
        .clone()
}

/// `dataclasses.replace(join, ...)` over the seven init fields (`__post_init__` is
/// `ProjectCurrentBinaryJoin::new`).
struct Init {
    condition: Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>,
    left_input: Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    right_input: Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    left_fields: Vec<pietto_project_core::_project::project_current_joins::ProjectCurrentFieldInput>,
    starting_allocation: Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    prefix: Option<Arc<_CurrentPrefix>>,
    input_scope: Option<Arc<pietto_project_core::_project::project_current_join_inputs::ProjectCurrentJoinInputScope>>,
}

impl Init {
    fn of(join: &ProjectCurrentBinaryJoin) -> Self {
        Self {
            condition: Arc::clone(&join.condition),
            left_input: Arc::clone(&join.left_input),
            right_input: Arc::clone(&join.right_input),
            left_fields: join.left_fields.clone(),
            starting_allocation: Arc::clone(&join.starting_allocation),
            prefix: join.prefix.clone(),
            input_scope: join.input_scope.clone(),
        }
    }

    fn build(self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        py_panic(|| {
            ProjectCurrentBinaryJoin::new(
                ast,
                self.condition,
                self.left_input,
                self.right_input,
                self.left_fields,
                self.starting_allocation,
                self.prefix,
                self.input_scope,
            );
        })
    }
}

/// tests/test_semantic_join_existence.py::test_foreign_roots_roles_prefix_and_forged_positive_are_rejected
///
/// `replace(first.properties, relational=...)` and `replace(first, field_inputs=...)` (Python:
/// `init=False` fields) are type-enforced: neither is a parameter of
/// `ProjectCurrentBinaryJoin::new`, and `properties` is a `OnceLock` set at construction.
#[test]
fn test_foreign_roots_roles_prefix_and_forged_positive_are_rejected() {
    for kind in ["semi", "anti"] {
        let main = with_next_right(&existence_source("lhs.id == r.id", kind));
        let mut ast = Ast::new();
        let (_local_project, local) = completed_in(&mut ast, &format!("exist_local_{kind}"), &main);
        let (_foreign_project, foreign) =
            completed_in(&mut ast, &format!("exist_foreign_{kind}"), &main);
        let region = Arc::clone(&local.roots.effective_outputs.current_regions[0]);
        let [first, second] = &region.joins[..] else {
            panic!("two JOINs")
        };
        let other = &joins(&foreign)[0];
        Init::of(first)
            .build(&ast)
            .expect("the unchanged rebuild is valid");
        let changes: [&dyn Fn(&mut Init); 5] = [
            &|init| init.condition = Arc::clone(&other.condition),
            &|init| init.right_input = Arc::clone(&other.right_input),
            &|init| init.left_input = Arc::clone(&other.left_input),
            &|init| init.starting_allocation = Arc::clone(&other.starting_allocation),
            &|init| init.left_input = Arc::clone(&first.right_input),
        ];
        for change in changes {
            let mut init = Init::of(first);
            change(&mut init);
            assert_py_err!(init.build(&ast), TypeError | ValueError);
        }
        assert!(second.prefix.is_some());
        let mut init = Init::of(second);
        init.left_fields.reverse();
        assert_py_err!(init.build(&ast), ValueError, "prefix");
        let scope = region.input_scope.clone().expect("an input scope");
        assert_py_err!(
            py_panic(|| ProjectCurrentPreMatchInputs::new(
                &ast,
                scope,
                Arc::clone(&second.r#use),
                vec![Arc::clone(&other.condition)],
                Vec::new(),
            )),
            ValueError,
            "prefix"
        );
        let mut init = Init::of(second);
        init.starting_allocation = Arc::clone(&first.starting_allocation);
        assert_py_err!(init.build(&ast), ValueError, "prefix");
    }
}

/// tests/test_semantic_join_existence.py::test_prefix_cannot_graft_consumed_right_role_with_identical_field_evidence
#[test]
fn test_prefix_cannot_graft_consumed_right_role_with_identical_field_evidence() {
    for kind in ["semi", "anti"] {
        let main = with_next_right(
            &existence_source("lhs.id == r.id", kind).replace("let r = rhs", "let r = lhs"),
        );
        let mut ast = Ast::new();
        let (_project, completed) = completed_in(&mut ast, &format!("exist_role_{kind}"), &main);
        assert!(completed.ok, "{:?}", completed.diagnostics);
        let joins = joins(&completed);
        let [first, second] = &joins[..] else {
            panic!("two JOINs")
        };
        let prefix = second.prefix.as_ref().expect("a prefix");
        assert!(Arc::ptr_eq(&first.left_input, &first.right_input));
        let origins = (prefix.origins.iter())
            .map(|(_, field)| (Some(Arc::clone(&first.r#use.target_binding)), field.clone()))
            .collect();
        assert_py_err!(
            py_panic(|| _CurrentPrefix::new(
                Arc::clone(&prefix.condition),
                Arc::clone(&prefix.join),
                Arc::clone(&prefix.properties),
                origins,
                Arc::clone(&prefix.allocation),
            )),
            ValueError,
            "field-role"
        );
    }
}

/// tests/test_semantic_join_existence.py::test_any_tail_let_capture_keeps_existing_inline_expansion_limit
///
/// Inject (stub): Python lowers `let_bindings._MAX_INLINE_NODES` to 2; Rust's limit is a
/// `const` with no seam. The same refusal from a real input over the real limit (100,000
/// nodes): a doubling let chain the ANY tail captures. Expected codes, location and message
/// are the 0.2.3 oracle's (`stage2/prep/l5fp-pcore3/any_limit_oracle.py`).
#[test]
fn test_any_tail_let_capture_keeps_existing_inline_expansion_limit() {
    const ANY_SOURCE: &str = "shape Order:\n    id: Int\n    customer_id: Int | None\nshape Customer:\n    id: Int\n    floor: Int\n    active: Bool | None\nsource orders: Order = postgres.table(\"shop.orders\")\nsource customers: Customer = postgres.table(\"shop.customers\")\nrelationship OrderCustomer(order: Order, customer: Customer):\n    order.customer_id == customer.id and customer.active\n";
    let lets: String = std::iter::once("    let a0 = orders.id + 1\n".to_owned())
        .chain((1..=16).map(|i| format!("    let a{i} = a{} + a{}\n", i - 1, i - 1)))
        .collect();
    let body = format!(
        "query q:\n    from orders\n{lets}    where any(buyer.id > a16 for buyer in customers)\n    select:\n        id = orders.id\n"
    );
    let path = pyvalue::PyStr::from("any.pietto");
    let parsed = pietto_syntax::parser_api::parse_source(
        &format!("{ANY_SOURCE}{body}"),
        Some(pietto_diag::errors::StrOrPath::Str(&path)),
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let result =
        pietto_semantic::semantic::analyzer::analyze(&mut ast, parsed.ast.expect("a script"), None);
    let found: Vec<_> = (result.diagnostics.iter())
        .map(|d| {
            (
                d.code.as_str(),
                d.location.line,
                d.location.column,
                d.message.as_str().expect("UTF-8"),
            )
        })
        .collect();
    assert_eq!(
        found,
        [(
            "PIE-S2328",
            31,
            15,
            "Expression exceeds the single-file let inline expansion limit of 100000 expression nodes after inlining the let bindings it reads (first at let binding a15)"
        )]
    );
}
