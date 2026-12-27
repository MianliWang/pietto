//! `tests/test_execution_binding.py` (base `c32efdd`): slot and header inventories, bindings
//! forged after acceptance, and the explicit single-match requests a binding re-derives.

use std::collections::HashMap;
use std::sync::Arc;

use pietto_exec::_project::project_execution_binding_verification::{
    _obligations, binding_state, verify_binding, verify_template,
};
use pietto_exec::_project::project_execution_template::{
    _requests, _syntax_image, bind_values, prepare_template,
};
use pietto_exec::py::ArtifactFields;
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue, Slot};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralRole;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result, with_project_single_match_requests,
};

use super::common::{
    bind_any, copy_parameter, copy_request, copy_slot, copy_template, copy_use, literals, named,
    parameterized, proof, text, with_uses,
};
use crate::forge::{
    artifact, bind, copy_binding, int, product_source, rehash, reversed, template, template_with,
};

fn live(
    artifact: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
) -> &pietto_emit::_project::project_sql_emission::EmissionArtifactBase {
    let ArtifactFields::Project(a) = artifact.fields() else {
        panic!("a live artifact")
    };
    a
}

/// tests/test_execution_binding.py::test_exact_inventory
///
/// `{slot: 2}` (a mapping, iterated as its keys) is type-enforced: `bind_values` takes
/// `&[(Arc<ExecutionSlot>, PyValue)]`.
#[test]
fn test_exact_inventory() {
    let predicate = template();
    let other = template();
    let slot = predicate.slots[0].clone();
    for pairs in [
        vec![],
        vec![(slot.clone(), int(2)), (slot.clone(), int(2))],
        vec![(other.slots[0].clone(), int(2))],
        vec![(copy_slot(&slot), int(2))],
    ] {
        assert_py_err!(
            bind_values(&predicate, &pairs, None),
            ["BindingError"],
            "^BINDING_SLOTS$"
        );
    }
}

/// tests/test_execution_binding.py::test_coordinated_values_arguments_and_old_artifact
#[test]
fn test_coordinated_values_arguments_and_old_artifact() {
    let predicate = template();
    let (a, b) = (bind(&predicate, &[2]), bind(&predicate, &[3]));
    for (damaged, code) in [
        (
            replace!(
                copy_binding(&a),
                values = vec![int(3)],
                arguments = vec![int(3)]
            ),
            "LITERAL",
        ),
        (
            replace!(copy_binding(&a), artifact = b.artifact.clone()),
            "LITERAL",
        ),
        (replace!(copy_binding(&a), arguments = vec![]), "STATE"),
        (
            replace!(copy_binding(&a), arguments = vec![PyValue::Bool(true)]),
            "STATE",
        ),
        (
            replace!(
                copy_binding(&a),
                template = Arc::new(copy_template(&predicate))
            ),
            "STATE",
        ),
    ] {
        assert_py_err!(
            verify_binding(&damaged),
            ["BindingError"],
            &format!("^BINDING_{code}$")
        );
    }
    // Even copying a superficially matching state does not change syntax evidence.
    let damaged = rehash(replace!(
        copy_binding(&a),
        values = vec![int(3)],
        arguments = vec![int(3)]
    ));
    assert_py_err!(
        verify_binding(&damaged),
        ["BindingError"],
        "^BINDING_LITERAL$"
    );
}

/// tests/test_execution_binding.py::test_signed_zero_is_not_python_equality
#[test]
fn test_signed_zero_is_not_python_equality() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let source = product_source("postgres").replace("renamed = id", "renamed = 1.0");
    let t = template_with(Some(&source), "postgres", None, None);
    let positive = bind_any(&t, &[PyValue::Float(0.0)]).expect("bind 0.0");
    let negative = bind_any(&t, &[PyValue::Float(-0.0)]).expect("bind -0.0");
    // Python's `==`: 0.0 == -0.0.
    let [PyValue::Float(x)] = positive.arguments[..] else {
        panic!("one Float argument")
    };
    let [PyValue::Float(y)] = negative.arguments[..] else {
        panic!("one Float argument")
    };
    assert!(x == y);
    assert!(binding_state(&positive) != binding_state(&negative));
    let damaged = rehash(replace!(
        copy_binding(&positive),
        values = vec![PyValue::Float(-0.0)],
        arguments = vec![PyValue::Float(-0.0)]
    ));
    assert_py_err!(
        verify_binding(&damaged),
        ["BindingError"],
        "^BINDING_LITERAL$"
    );
}

/// Each value of a Decimal slot reaches the server as the one text of its number, in the same
/// statement, and a value outside the slot's type does not bind.
#[test]
fn a_decimal_slot_binds_the_text_of_its_number() {
    let number = |text: &str| {
        let parsed = pyvalue::decimal::PyDecimal::from_literal(text);
        let number = parsed.unwrap_or_else(|| panic!("{text}"));
        PyValue::Decimal(DecimalValue::Finite(number))
    };
    for family in ["postgres", "mysql"] {
        let source = product_source(family).replace("renamed = id", "renamed = 0.0001");
        let t = template_with(Some(&source), family, None, None);
        assert_eq!(t.slots[0].original.digits(), Some((4, 4)));
        let sql = &t.artifact.fields().rendered().sql;
        for (value, sent) in [
            (number("0.0001"), "0.0001"),
            (number("-0.99990"), "-0.9999"),
            (number("5E-1"), "0.5"),
            (number("-0.0"), "0"),
            (number("0E+99"), "0"),
            (int(0), "0"),
        ] {
            let bound = bind_any(&t, &[value]).unwrap_or_else(|_| panic!("bind {sent}"));
            assert_eq!(&bound.artifact.fields().rendered().sql, sql);
            let [PyValue::Str(argument)] = &bound.arguments[..] else {
                panic!("one text argument");
            };
            assert_eq!(argument.as_str(), Some(sent));
        }
        for (value, reason) in [
            (
                number("0.00015"),
                "INVALID: slot 0 holds Decimal.4, 4.; the value needs 5 decimal places",
            ),
            (
                number("1"),
                "INVALID: slot 0 holds .*; the value needs 1 digit before the decimal point",
            ),
            (
                int(12),
                "INVALID: slot 0 holds .*; the value needs 2 digits before the decimal point",
            ),
            (PyValue::Bool(true), "VALUE:0:Decimal"),
            (PyValue::Float(0.5), "VALUE:0:Decimal"),
        ] {
            assert_py_err!(
                bind_any(&t, &[value]),
                ["BindingError"],
                &format!("^BINDING_{reason}$")
            );
        }
    }
}

/// tests/test_execution_binding.py::test_structural_limit_and_original_context_are_not_slots
///
/// The `object.__setattr__` of the LIMIT literal's value inside the plan's arena is
/// type-enforced: the arena is an immutable `Arc<Ast>` shared by the artifact. A second pair
/// (Python's `("limit", 3)`, a str where a slot belongs) cannot be a str here either: the pair
/// count refuses first in both.
#[test]
fn test_structural_limit_and_original_context_are_not_slots() {
    let source = product_source("postgres").replace("    select:", "    where id > 1\n    select:")
        + "    order by:\n        id desc\n    limit 2\n";
    let t = template_with(Some(&source), "postgres", None, None);
    let Slot::Project(slot) = &t.slots[0].original else {
        panic!("a live slot")
    };
    assert_eq!(t.slots.len(), 1);
    assert_eq!(slot.site.position.role, ProjectSQLLiteralRole::Where);
    let accepted = bind(&t, &[7]);
    let sql = String::from_utf8(live(&accepted.artifact).rendered.sql.clone()).expect("UTF-8");
    assert!(sql.contains(" LIMIT 2") && sql.contains(" ORDER BY "));
    assert_py_err!(
        bind_values(
            &t,
            &[
                (t.slots[0].clone(), int(7)),
                (copy_slot(&t.slots[0]), int(3))
            ],
            None
        ),
        ["BindingError"],
        "^BINDING_SLOTS$"
    );
    verify_binding(&accepted).expect("accepted");
    let forged = replace!(copy_template(&t), artifact = accepted.artifact.clone());
    assert_py_err!(
        verify_template(&forged),
        ["BindingError"],
        "^BINDING_INVENTORY$"
    );
}

/// tests/test_execution_binding.py::test_native_use_order_count_and_anchors_are_verified
#[test]
fn test_native_use_order_count_and_anchors_are_verified() {
    let source = product_source("postgres")
        .replace("    select:", "    where id > 1 and other > 2\n    select:");
    let accepted = bind(
        &template_with(Some(&source), "postgres", None, None),
        &[3, 4],
    );
    let uses = live(&accepted.artifact).parameter_uses.clone();
    // An exact copy passes every correspondence and differs only in the state's artifact
    // identity (checked last): the forged uses alone refuse as BINDING_ARTIFACT.
    assert_py_err!(
        verify_binding(&replace!(
            copy_binding(&accepted),
            artifact = with_uses(&accepted.artifact, uses.clone())
        )),
        ["BindingError"],
        "^BINDING_STATE$"
    );
    for wrong in [
        reversed(&uses),
        uses[..1].to_vec(),
        vec![
            copy_use(&uses[0], &uses[0].physical_type, 2),
            uses[1].clone(),
        ],
        vec![
            copy_use(&uses[0], "pg_text", uses[0].server_index),
            uses[1].clone(),
        ],
    ] {
        let forged = replace!(
            copy_binding(&accepted),
            artifact = with_uses(&accepted.artifact, wrong)
        );
        assert_py_err!(
            verify_binding(&forged),
            ["BindingError"],
            "^BINDING_ARTIFACT$"
        );
    }
}

/// tests/test_execution_binding.py::test_proofs_rederived_and_unfulfilled_guard_refuses
///
/// `prepare_template(rejected.artifact)` of a missing artifact (`None`) is type-enforced:
/// `prepare_template` takes `&EmissionArtifactOrCompiledEmissionArtifact`.
#[test]
fn test_proofs_rederived_and_unfulfilled_guard_refuses() {
    let (outcome, status, _) = proof("proved");
    assert_eq!(outcome.status, "VERIFIED");
    assert_eq!(status, "VERIFIED");
    let t = prepare_template(&artifact(&outcome)).expect("template");
    let accepted = bind(&t, &[2]);
    let before = &live(&t.artifact).request.verification.completed;
    let after = &live(&accepted.artifact).request.verification.completed;
    assert_eq!(after.single_match_requests.len(), 1);
    let (old, new) = (
        &before.single_matches.entries[0].proofs[0],
        &after.single_matches.entries[0].proofs[0],
    );
    assert!(!Arc::ptr_eq(old, new));
    assert_eq!(old.kind, new.kind);
    let (rejected, status, blockers) = proof("unproved");
    assert!(rejected.artifact.is_none());
    assert_eq!(rejected.status, status);
    let details: Vec<_> = rejected
        .blockers
        .iter()
        .map(|b| b.detail.to_string())
        .collect();
    assert!(
        details
            .iter()
            .any(|d| d == "requirement_enforcement_missing")
    );
    assert_eq!(details, blockers);
}

/// The fresh completed root `bind_values` re-derives: `_syntax_image(parsed, {})`, then empty
/// semantics and completion over the image.
fn fresh(
    arena: &pietto_ast::ast_nodes::Ast,
    original: &Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
) -> (
    pietto_ast::ast_nodes::Ast,
    Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    HashMap<pietto_ast::ast_nodes::NodeId, pietto_ast::ast_nodes::NodeId>,
){
    let attribution = (original.semantic_result.module_attribution_facts.as_ref())
        .expect("module attribution facts");
    let parsed = attribution._authority.parse_result.clone();
    let (mut ast, parsed, image) = _syntax_image(arena, &parsed, &HashMap::new()).expect("image");
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(fresh) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("a concrete completed result")
    };
    (ast, fresh, image)
}

/// tests/test_execution_binding.py::test_repeated_request_object_retains_alias_and_cardinality
#[test]
fn test_repeated_request_object_retains_alias_and_cardinality() {
    let (outcome, _, _) = proof("proved");
    let artifact = artifact(&outcome);
    let a = live(&artifact);
    let original = &a.request.verification.completed;
    let [request] = &original.single_match_requests[..] else {
        panic!("one request")
    };
    let original =
        with_project_single_match_requests(&a.arena, original, &[request.clone(), request.clone()]);
    let (ast, fresh, image) = fresh(&a.arena, &original);
    let mapped = _requests(&a.arena, &ast, &original, &fresh, &image).expect("mapped");
    assert_eq!(mapped.single_match_requests.len(), 2);
    assert!(Arc::ptr_eq(
        &mapped.single_match_requests[0],
        &mapped.single_match_requests[1]
    ));
    _obligations(&a.arena, &original, &ast, &mapped, &image).expect("obligations");
    let split = with_project_single_match_requests(
        &ast,
        &fresh,
        &[
            mapped.single_match_requests[0].clone(),
            copy_request(&mapped.single_match_requests[1]),
        ],
    );
    assert_py_err!(
        _obligations(&a.arena, &original, &ast, &split, &image),
        ["BindingError"],
        "^BINDING_OBLIGATION_ALIAS$"
    );
}

/// tests/test_execution_binding.py::test_unselected_retained_request_is_not_dropped
#[test]
fn test_unselected_retained_request_is_not_dropped() {
    let (outcome, status, _) = proof("retained");
    assert_eq!(
        (outcome.status.as_str(), status.as_str()),
        ("VERIFIED", "VERIFIED")
    );
    let t = prepare_template(&artifact(&outcome)).expect("template");
    let accepted = bind(&t, &[2]);
    let before = &live(&t.artifact).request.verification.completed;
    let after_artifact = live(&accepted.artifact);
    let after = &after_artifact.request.verification.completed;
    assert_eq!(before.single_match_requests.len(), 2);
    assert_eq!(after.single_match_requests.len(), 2);
    let names: Vec<_> = (after.single_match_requests.iter())
        .map(|r| occ_def_name(&after_artifact.arena, &r.owner.definition))
        .collect();
    assert_eq!(names, [Some("result"), Some("unused")]);
    verify_binding(&accepted).expect("accepted");
}

/// tests/test_execution_binding.py::test_the_header_is_bound_completely_by_its_own_parameters
///
/// `{low: 1, label: "x"}` (a mapping, iterated as its keys) is type-enforced: `bind_values`
/// takes `Option<&[(Arc<ExecutionParameter>, PyValue)]>`.
#[test]
fn test_the_header_is_bound_completely_by_its_own_parameters() {
    let t = parameterized("postgres", "preserve");
    let other = parameterized("postgres", "preserve");
    let (low, label) = (t.parameters[0].clone(), t.parameters[1].clone());
    let cases: Vec<Option<Vec<_>>> = vec![
        None,
        Some(vec![]),
        Some(vec![(low.clone(), int(1))]),
        Some(vec![(label.clone(), text("x")), (low.clone(), int(1))]),
        Some(vec![
            (low.clone(), int(1)),
            (label.clone(), text("x")),
            (label.clone(), text("x")),
        ]),
        Some(vec![
            (other.parameters[0].clone(), int(1)),
            (label.clone(), text("x")),
        ]),
        Some(vec![
            (copy_parameter(&low), int(1)),
            (label.clone(), text("x")),
        ]),
    ];
    for named in cases {
        assert_py_err!(
            bind_values(&t, &[], named.as_deref()),
            ["BindingError"],
            "^BINDING_PARAMETERS$"
        );
    }
}

/// tests/test_execution_binding.py::test_a_forged_parameter_binding_is_refused
#[test]
fn test_a_forged_parameter_binding_is_refused() {
    let t = parameterized("postgres", "preserve");
    let accepted = bind_values(&t, &[], Some(&named(&t, &[int(1), text("x")]))).expect("accepted");
    let other = bind_values(&t, &[], Some(&named(&t, &[int(2), text("x")]))).expect("other");
    for forged in [
        replace!(
            copy_binding(&accepted),
            parameters = vec![int(2), text("x")]
        ),
        replace!(copy_binding(&accepted), arguments = other.arguments.clone()),
        replace!(copy_binding(&accepted), artifact = other.artifact.clone()),
        replace!(copy_binding(&accepted), artifact = t.artifact.clone()),
    ] {
        assert_py_err!(verify_binding(&forged), ["BindingError"]);
    }
    // A verified statement of another template never stands in for this one.
    let bound = parameterized("postgres", "bind");
    let foreign = bind_values(
        &bound,
        &literals(&bound),
        Some(&named(&bound, &[int(1), text("x")])),
    )
    .expect("foreign");
    assert_py_err!(
        verify_binding(&replace!(
            copy_binding(&accepted),
            artifact = foreign.artifact.clone()
        )),
        ["BindingError"],
        "^BINDING_TEMPLATE_BYTES$"
    );
}

/// `_pietto_plan_joins._path_source(all_unique=...)`: `lhs` joins `rhs` as `mid`, then `lhs`
/// again as `r` through `mid`.
fn path_source(all_unique: bool) -> String {
    let key = |unique: bool| if unique { "    key = unique(id)\n" } else { "" };
    format!(
        "shape LeftRow:\n    id: Int\n{}shape RightRow:\n    id: Int\n{}source lhs: LeftRow = postgres.table(\"lhs\")\nsource rhs: RightRow = postgres.table(\"rhs\")\nrelationship Link(l: LeftRow, r: RightRow):\n    l.id == r.id\nquery result:\n    from lhs\n    let mid = rhs\n    inner join mid on Link(lhs, mid)\n    let r = lhs\n    inner join r on Link(r, mid)\n    select:\n        id = lhs.id\n",
        key(all_unique),
        key(true),
    )
}

/// tests/test_execution_binding.py::test_two_join_request_correspondence
#[test]
fn test_two_join_request_correspondence() {
    use pietto_project::_project::check::check_project_parse_only;
    use pietto_project::py::StrOrPath;
    use pietto_project_core::_project::project_single_match::{
        ProjectSingleMatchRequest, ProjectSingleMatchScope, ProjectSingleMatchUnit,
    };
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as C;
    for all_unique in [false, true] {
        // `_roots(tmp_path, _path_source(all_unique=), _path_requests)`: one request
        // `(owner=, use=)` per JOIN condition.
        let root = crate::forge::project(&[("main.pietto", &path_source(all_unique))]);
        let mut arena = pietto_ast::ast_nodes::Ast::new();
        let parsed = check_project_parse_only(
            &mut arena,
            &StrOrPath::Path(root),
            None,
            &Default::default(),
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let semantic = build_empty_project_semantic_result(&mut arena, &parsed).expect("semantic");
        let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
            build_project_completed_semantic_result(&mut arena, &semantic)
                .expect("complete project")
        else {
            panic!("a concrete completed result")
        };
        let conditions = match &completed.roots.join_conditions {
            C::ProjectJoinConditionSet(set) => set.entries.clone(),
            C::ProjectJoinConditionCompletion(set) => set.entries.clone(),
        };
        let requests: Vec<_> = (conditions.iter())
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
            .collect();
        let original = with_project_single_match_requests(&arena, &completed, &requests);
        // A non-unique second target keeps its own unfulfilled direct request.
        let (ast, fresh, nodes) = fresh(&arena, &original);
        let mapped = _requests(&arena, &ast, &original, &fresh, &nodes).expect("mapped");
        _obligations(&arena, &original, &ast, &mapped, &nodes).expect("obligations");
        let scopes: Vec<_> = (mapped.single_match_requests.iter())
            .map(|r| r.scope)
            .collect();
        assert_eq!(scopes, [ProjectSingleMatchScope::DirectBinary; 2]);
        let states = |c: &ProjectConcreteCompletedSemanticResult| -> Vec<_> {
            (c.single_matches.entries.iter()).map(|a| a.state).collect()
        };
        assert_eq!(states(&mapped), states(&original));
        let [first, second] = &mapped.single_match_requests[..] else {
            panic!("two requests")
        };
        assert!(!Arc::ptr_eq(&first.r#use, &second.r#use));
        assert_ne!(first.r#use.clause.raw(), second.r#use.clause.raw());
        for (before, after) in original
            .single_match_requests
            .iter()
            .zip(&mapped.single_match_requests)
        {
            assert_eq!(after.r#use.clause.raw(), nodes[&before.r#use.clause.raw()]);
        }
        let swapped = with_project_single_match_requests(
            &ast,
            &fresh,
            &reversed(&mapped.single_match_requests),
        );
        assert_py_err!(
            _obligations(&arena, &original, &ast, &swapped, &nodes),
            ["BindingError"],
            "^BINDING_OBLIGATIONS$"
        );
    }
}

/// tests/test_execution_binding.py::test_an_unregistered_binding_obligation_kind_never_binds
///
/// inject (stub): `monkeypatch.setattr(checking, "BINDING_CHECKS", {})` is pietto-exec's
/// `forge-hooks` seam `checking.BINDING_CHECKS`.
#[test]
fn test_an_unregistered_binding_obligation_kind_never_binds() {
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_exec::_project::project_execution_binding_verification::BindingCheck;
    let t = parameterized("postgres", "preserve");
    let values = named(&t, &[int(1), text("x")]);
    let accepted = bind_values(&t, &[], Some(&values)).expect("accepted");
    let _empty = patch::<&'static [(&'static str, BindingCheck)]>("checking.BINDING_CHECKS", &[]);
    // The binder names a check of its own result that no value fails.
    assert_py_err!(
        bind_values(&t, &[], Some(&values)),
        ["BindingError"],
        "^BINDING_OBLIGATION_KIND$"
    );
    assert_py_err!(
        verify_binding(&accepted),
        ["BindingError"],
        "^BINDING_OBLIGATION_KIND$"
    );
}

/// tests/test_execution_binding.py::test_a_window_count_check_reads_the_one_interval_table
///
/// inject (stub): the narrowed `windowing.STRUCTURAL_COUNT_INTERVAL` and the `BINDING_CHECKS`
/// without `structural_count_interval` are pietto-exec's `forge-hooks` seams of the same names.
#[test]
fn test_a_window_count_check_reads_the_one_interval_table() {
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission_windows::STRUCTURAL_COUNT_INTERVAL;
    use pietto_exec::_project::project_execution_binding_verification::{
        BINDING_CHECKS, BindingCheck,
    };
    use pietto_exec::_project::project_execution_template::prepare_live_template;
    let doc = super::common::document();
    let item = super::common::get(&doc, "windows/postgres");
    let s = |key| super::common::s(super::common::get(item, key));
    let outcome = crate::forge::emission(
        &s("source"),
        &s("contract"),
        super::common::policy(super::common::get(item, "policy")),
    );
    let t = prepare_live_template(&artifact(&outcome), None, None, &crate::forge::supported())
        .expect("template");
    let accepted =
        bind_values(&t, &[], Some(&named(&t, &[int(5), int(5), int(5)]))).expect("accepted");
    verify_binding(&accepted).expect("verified");
    let narrowed: Vec<_> = (STRUCTURAL_COUNT_INTERVAL.iter())
        .map(|&(key, interval)| {
            (
                key,
                if key == ("postgres", "bucket") {
                    (1, 4)
                } else {
                    interval
                },
            )
        })
        .collect();
    {
        let _narrowed = patch::<&'static [((&'static str, &'static str), (i64, i64))]>(
            "windowing.STRUCTURAL_COUNT_INTERVAL",
            Vec::leak(narrowed),
        );
        assert_py_err!(
            verify_binding(&accepted),
            ["BindingError"],
            "^BINDING_OBLIGATION$"
        );
    }
    let checks: Vec<_> = (BINDING_CHECKS.iter())
        .filter(|(kind, _)| *kind != "structural_count_interval")
        .copied()
        .collect();
    let _checks = patch::<&'static [(&'static str, BindingCheck)]>(
        "checking.BINDING_CHECKS",
        Vec::leak(checks),
    );
    assert_py_err!(
        verify_binding(&accepted),
        ["BindingError"],
        "^BINDING_OBLIGATION_KIND$"
    );
}
