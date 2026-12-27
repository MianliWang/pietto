//! `tests/test_plan_fixed_literals.py`: fixed original values through real roots, actual
//! consumers and hostile envelopes.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, CollectRelationExpr, Expr, Id, LiteralExpr, LiteralValue, UnaryExpr,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDemand, ProjectSQLOriginEvidence, ProjectSQLPlan, ProjectSQLPlanRefKind,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLLiteral,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::{
    ProjectSQLLiteralDisposition as Disposition, ProjectSQLLiteralPolicy as P,
    ProjectSQLLiteralReason as Why, ProjectSQLLiteralRole as R, ProjectSQLLiteralTag as Tag,
    classify, literal_nodes,
};
use pietto_plan::_project::project_sql_plan_verification::{
    _literal_schema, verify_fixed_literal_envelope, verify_project_sql_plan,
};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
use pyvalue::PyInt;

use crate::forge::{self, Roots};
use crate::forge_l5fp_plan3::common::{self, Product, replaced, stale};

const BIND: P = P::BindSafeLiterals;

/// `_pietto_plan_literals.BODY`.
const BODY: &str = "    let a = 1\n    let b = 1.0\n    let c = True\n    let d = \"text\"\n    where True and 1 == 1 and 1.0 > 0.0 and \"x\" == \"x\"\n    select:\n        n = -3\n        z = -0.0\n        f = 1.25\n        t = \"é\\n😀\"\n        flag = False\n        huge = 123456789012345678901234567890123456789\n        first = a\n        again = a\n";

/// The module fixture `products`: the row source and the joined source with `BODY`, bound.
fn products() -> Vec<Product> {
    let joined = common::join_source("True and 1 == 1 and 1.0 > 0.0 and \"x\" == \"x\"")
        .replace("    select:\n        id = lhs.id\n", BODY);
    common::products("literals", &[&common::row_source(BODY), &joined], BIND)
}

/// `verify_project_sql_plan(plan, *roots, literal_policy=BIND_SAFE_LITERALS)`.
fn verify(
    roots: &Roots,
    plan: ProjectSQLPlan,
) -> Arc<pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification> {
    roots
        .verify(&Plan::ProjectSQLPlan(Arc::new(plan)), BIND)
        .expect("verification")
}

/// `verify_fixed_literal_envelope(plan, plan.fixed_envelope, BIND_SAFE_LITERALS)`.
fn envelope_ok(roots: &Roots, plan: &ProjectSQLPlan) -> bool {
    verify_fixed_literal_envelope(&roots.ast, plan, &plan.fixed_envelope, BIND)
        .expect("envelope check")
}

/// `_rejected(roots, plan, candidate)`.
fn rejected(product: &Product, candidate: ProjectSQLPlan, at: &str) {
    let roots = &product.roots;
    assert!(
        !envelope_ok(roots, &candidate),
        "{at}: envelope still verifies"
    );
    assert!(
        !verify(roots, graft!(candidate)).verified(),
        "{at}: still verifies"
    );
    let old = verify(roots, graft!(product.plan));
    assert_py_err!(
        inspect_project_sql_plan(&roots.ast, &stale(&old, candidate)),
        ValueError,
        "VERIFIED"
    );
}

/// tests/test_plan_fixed_literals.py::test_bound_mode_keeps_single_match_warning_through_except_membership
#[test]
fn test_bound_mode_keeps_single_match_warning_through_except_membership() {
    let source = common::join_source("True").replace("query result:", "table operand:");
    let mut source = source.replace("        id = lhs.id\n", "        id = 7\n");
    source += "query result:\n    except all:\n        from lhs\n        from operand\n";
    let source = source.replace(
        "        id = 7\n",
        "        id = 7\n        key = lhs.key\n        allow_any = lhs.allow_any\n",
    );
    let roots = forge::joined_roots("bound_single_match", &source);
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(BIND);
    let checked = verify(&roots, graft!(plan));
    assert!(checked.verified(), "{:?}", checked.issues);
    assert!(!plan.single_matches.is_empty());
    assert!(plan.diagnostics().iter().any(|d| d.code == "PIE-S2337"));
    assert!(plan.literal_slots.len() == 2 && !plan.set_bodies.is_empty());
    assert_eq!(plan.set_columns[0].value_inputs.len(), 1);
}

/// tests/test_plan_fixed_literals.py::test_complete_ordered_schema_and_use_inventories
///
/// `mutable` (`list(values)`) is type-enforced: each inventory is a `Vec`.
#[test]
fn test_complete_ordered_schema_and_use_inventories() {
    let products = products();
    let product = &products[0];
    let plan = &product.plan;
    macro_rules! collections {
        ($($collection:ident),*) => {$(
            for corruption in ["empty", "missing", "extra", "duplicate", "reordered"] {
                let values = &plan.$collection;
                let changed = match corruption {
                    "empty" => forge::emptied(values),
                    "missing" => forge::drop_last(values),
                    "extra" => forge::dup_first(values),
                    "duplicate" => {
                        let mut v = vec![values[0].clone()];
                        v.extend(forge::drop_last(values));
                        v
                    }
                    _ => forge::reversed(values),
                };
                let at = format!("{} {corruption}", stringify!($collection));
                rejected(product, graft!(plan, $collection = changed), &at);
            }
        )*};
    }
    collections!(literal_sites, literal_slots, bind_uses);
}

/// tests/test_plan_fixed_literals.py::test_context_role_type_and_source_identity_are_not_payload_equality
///
/// Python replaces a field by the second slot's value, or by `None` when both are the same
/// object: both slots share `definition` and `owner`, so their `None` is type-enforced (an
/// `Arc`, not optional); `ancestry`'s `True` index is an `i64` (the edge itself is forged).
#[test]
fn test_context_role_type_and_source_identity_are_not_payload_equality() {
    let products = products();
    let product = &products[0];
    let plan = &product.plan;
    let site = &plan.literal_slots[0].site;
    let (position, other) = (&site.position, &plan.literal_slots[1].site.position);
    let mut forged = Vec::new();
    macro_rules! required {
        ($($field:ident),*) => {$(
            if other.$field != position.$field {
                forged.push((stringify!($field), graft!(position, $field = other.$field.clone())));
            } else {
                eprintln!("type-enforced: {} = None", stringify!($field));
            }
        )*};
    }
    required!(definition, owner, context, context_ref, literal, evidence);
    macro_rules! optional {
        ($($field:ident),*) => {$(
            let value = match other.$field != position.$field {
                true => other.$field.clone(),
                false => None,
            };
            forged.push((stringify!($field), graft!(position, $field = value)));
        )*};
    }
    optional!(value_type, expression);
    forged.push(("role", graft!(position, role = R::Order)));
    let ancestry = vec![(Expr::LiteralExpr(position.literal), 1)];
    forged.push(("ancestry", graft!(position, ancestry = ancestry)));
    assert!(forged.len() >= 5, "{}", forged.len());
    for (field, changed) in forged {
        let bad = graft_arc!(site, position = Arc::new(changed));
        let candidate = graft!(
            plan,
            literal_sites = replaced(&plan.literal_sites, site, &bad)
        );
        rejected(product, candidate, field);
    }
}

/// tests/test_plan_fixed_literals.py::test_literal_correspondence_and_positive_eligibility
///
/// `span` (`None`) and `ordinal` (`ref.position=True`) are type-enforced:
/// `ProjectSQLLiteralSite.span` is a `Span` and `ProjectSQLPlanRef.position` an `i64`.
#[test]
fn test_literal_correspondence_and_positive_eligibility() {
    let products = products();
    let product = &products[0];
    let plan = &product.plan;
    let slot_site = &plan.literal_slots[0].site;
    let structural = &plan.literal_sites[0];
    let changes = [
        (
            "reason",
            slot_site,
            graft!(slot_site, reason = Some(Why::TypeUnavailable)),
        ),
        (
            "disposition",
            slot_site,
            graft!(slot_site, disposition = Disposition::PreservedWithReason),
        ),
        (
            "structural",
            structural,
            graft!(structural, reason = None, disposition = Disposition::Bound),
        ),
    ];
    for (change, site, bad) in changes {
        let candidate = graft!(
            plan,
            literal_sites = replaced(&plan.literal_sites, site, &Arc::new(bad))
        );
        rejected(product, candidate, change);
    }
}

/// tests/test_plan_fixed_literals.py::test_fixed_envelope_independently_rejects_malformed_or_rebound_values
///
/// `mutable` (`list(values)`) is type-enforced: `ProjectSQLFixedEnvelope.values` is a `Vec`.
#[test]
fn test_fixed_envelope_independently_rejects_malformed_or_rebound_values() {
    let products = products();
    let product = &products[0];
    let (plan, foreign) = (&product.plan, &products[1].plan);
    let envelope = &plan.fixed_envelope;
    let values = &envelope.values;
    let rest = |first| {
        let mut v = vec![Arc::new(first)];
        v.extend(values[1..].iter().cloned());
        v
    };
    let mut duplicate = vec![values[0].clone()];
    duplicate.extend(forge::drop_last(values));
    let changes = [
        ("empty", graft!(envelope, values = Vec::new())),
        ("extra", graft!(envelope, values = forge::dup_first(values))),
        ("duplicate", graft!(envelope, values = duplicate)),
        (
            "reordered",
            graft!(envelope, values = forge::reversed(values)),
        ),
        (
            "wrong_tag",
            graft!(envelope, values = rest(graft!(values[0], tag = Tag::Bool))),
        ),
        (
            "changed_value",
            graft!(
                envelope,
                values = rest(graft!(
                    values[0],
                    value = LiteralValue::Int(PyInt::from(22))
                ))
            ),
        ),
        (
            "foreign_slot",
            graft!(envelope, slots = foreign.literal_slots.clone()),
        ),
        ("policy", graft!(envelope, policy = P::PreserveLiterals)),
        ("scope", graft!(envelope, scope = foreign.scope.clone())),
    ];
    for (corruption, changed) in changes {
        let candidate = graft!(plan, fixed_envelope = Arc::new(changed));
        rejected(product, candidate, corruption);
    }
}

/// tests/test_plan_fixed_literals.py::test_exact_numeric_tags_and_finite_float
///
/// `("Text", b"text")` is type-enforced: `LiteralValue` has no bytes.
#[test]
fn test_exact_numeric_tags_and_finite_float() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let products = products();
    let Product { roots, plan, .. } = &products[0];
    let cases = [
        (Tag::Int, LiteralValue::Bool(true)),
        (Tag::Int, LiteralValue::Float(1.0)),
        (Tag::Float, LiteralValue::Int(PyInt::from(1))),
        (Tag::Bool, LiteralValue::Int(PyInt::from(1))),
        (Tag::Float, LiteralValue::Float(f64::INFINITY)),
        (Tag::Float, LiteralValue::Float(f64::NAN)),
    ];
    for (tag, value) in cases {
        let values = &plan.fixed_envelope.values;
        let original = values.iter().find(|v| v.tag == tag).expect("tag");
        let bad = graft_arc!(original, value = value.clone());
        let envelope = graft!(
            plan.fixed_envelope,
            values = replaced(values, original, &bad)
        );
        assert!(
            !verify_fixed_literal_envelope(&roots.ast, plan, &envelope, BIND).expect("check"),
            "{tag:?} {value:?}"
        );
    }
}

/// tests/test_plan_fixed_literals.py::test_signed_zero_payload_corruption_does_not_fold_unary_minus
#[test]
fn test_signed_zero_payload_corruption_does_not_fold_unary_minus() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let products = products();
    let product = &products[0];
    let plan = &product.plan;
    let values = &plan.fixed_envelope.values;
    let original = (values.iter())
        .find(|v| {
            v.tag == Tag::Float
                && v.value.binary64() == Some(0.0)
                && v.slot.site.position.role == R::Select
        })
        .expect("a zero");
    assert_eq!(original.value.binary64().map(f64::to_bits), Some(0));
    let bad = graft_arc!(original, value = LiteralValue::Float(-0.0));
    let envelope = graft!(
        plan.fixed_envelope,
        values = replaced(values, original, &bad)
    );
    rejected(
        product,
        graft!(plan, fixed_envelope = Arc::new(envelope)),
        "-0.0",
    );
}

/// tests/test_plan_fixed_literals.py::test_policy_and_envelope_identity_invalidate_old_verification
#[test]
fn test_policy_and_envelope_identity_invalidate_old_verification() {
    let products = products();
    let Product {
        roots,
        plan,
        checked,
        ..
    } = &products[0];
    let preserved = roots.verify(&Plan::ProjectSQLPlan(plan.clone()), forge::PRESERVE);
    assert!(!preserved.expect("verification").verified());
    let copied = graft_arc!(plan.fixed_envelope);
    assert!(verify_fixed_literal_envelope(&roots.ast, plan, &copied, BIND).expect("check"));
    let with_copy = verify_project_sql_plan(
        &roots.ast,
        &Plan::ProjectSQLPlan(plan.clone()),
        &roots.completed,
        &roots.bundle,
        &roots.selected,
        BIND,
        Some(&copied),
    );
    assert!(!with_copy.expect("verification").verified());
    let changed = graft!(plan, fixed_envelope = copied.clone());
    for (at, old) in [
        (
            "policy",
            graft_arc!(checked, literal_policy = P::PreserveLiterals),
        ),
        (
            "envelope",
            graft_arc!(checked, envelope = Some(copied.clone())),
        ),
        ("plan", stale(checked, graft!(changed))),
    ] {
        assert!(
            inspect_project_sql_plan(&roots.ast, &old).is_err(),
            "{at}: inspects"
        );
        assert_py_err!(
            inspect_project_sql_plan(&roots.ast, &old),
            ValueError,
            "VERIFIED"
        );
    }
    let fresh = verify(roots, changed);
    assert!(fresh.verified(), "{:?}", fresh.issues);
    let view = inspect_project_sql_plan(&roots.ast, &fresh).expect("inspect");
    assert!(Arc::ptr_eq(&view.plan.fixed_envelope, &copied));
}

/// tests/test_plan_fixed_literals.py::test_no_literal_fallback_or_missing_representation_requirements
#[test]
fn test_no_literal_fallback_or_missing_representation_requirements() {
    let products = products();
    let product = &products[0];
    let Product {
        roots,
        plan,
        checked,
        ..
    } = product;
    let index = (plan.expressions.iter())
        .position(|e| matches!(e, ProjectSQLExpression::ProjectSQLBoundLiteral(_)))
        .expect("a bound literal");
    let ProjectSQLExpression::ProjectSQLBoundLiteral(original) = &plan.expressions[index] else {
        unreachable!()
    };
    let restored = ProjectSQLExpression::ProjectSQLLiteral(Arc::new(ProjectSQLLiteral {
        r#ref: original.r#ref.clone(),
        site: original.site.clone(),
        expression: original.expression,
        value_type: original.value_type.clone(),
    }));
    let expressions = forge::with_entry(&plan.expressions, index, |_| restored);
    rejected(
        product,
        graft!(plan, expressions = expressions),
        "restored literal",
    );
    let ProjectSQLDemand::ProjectSQLLiteralDemand(last) = plan.demands.last().expect("demand")
    else {
        panic!("the last demand is not a literal demand")
    };
    let last_index = plan.demands.len() - 1;
    let with_last = |demand| {
        forge::with_entry(&plan.demands, last_index, |_| {
            ProjectSQLDemand::ProjectSQLLiteralDemand(Arc::new(demand))
        })
    };
    let changes = [
        (
            "no literal demands",
            graft!(
                plan,
                demands = (plan.demands.iter())
                    .filter(|d| !matches!(d, ProjectSQLDemand::ProjectSQLLiteralDemand(_)))
                    .cloned()
                    .collect()
            ),
        ),
        (
            "contexts",
            graft!(
                plan,
                demands = with_last(graft!(last, contexts = Vec::new()))
            ),
        ),
        (
            "requirements",
            graft!(
                plan,
                demands = with_last(graft!(last, requirements = Vec::new()))
            ),
        ),
        (
            "origins",
            graft!(plan, origins = forge::drop_last(&plan.origins)),
        ),
    ];
    for (at, bad) in changes {
        assert!(
            !verify(roots, graft!(bad)).verified(),
            "{at}: still verifies"
        );
        assert_py_err!(
            inspect_project_sql_plan(&roots.ast, &stale(checked, bad)),
            ValueError,
            "VERIFIED"
        );
    }
}

/// tests/test_plan_fixed_literals.py::test_unknown_extraction_evidence_preserves_without_forging_plan_evidence
#[test]
fn test_unknown_extraction_evidence_preserves_without_forging_plan_evidence() {
    let products = products();
    let Product { roots, plan, .. } = &products[0];
    let position = &plan.literal_slots[0].site.position;
    let ast = &roots.ast;
    let classified = |p| classify(ast, &p, BIND).expect("classify");
    assert_eq!(
        classified(graft!(position, value_type = None)),
        Some(Why::TypeUnavailable)
    );
    assert_eq!(
        classified(graft!(position, role = R::Unknown)),
        Some(Why::UnknownContext)
    );
    let value_type = position.value_type.as_ref().expect("value type");
    let unknown = pietto_semantic::semantic::model::ValueType {
        kind: ValueTypeKind::Unknown,
        ..(**value_type).clone()
    };
    let mut alias = (**value_type).clone();
    alias.resolved_type = Arc::new(pietto_semantic::semantic::model::ResolvedType {
        kind: TypeKind::TypeAlias,
        ..(*value_type.resolved_type).clone()
    });
    for (changed, expected) in [(unknown, Why::TypeUnavailable), (alias, Why::NonBuiltin)] {
        let changed = graft!(position, value_type = Some(Arc::new(changed)));
        assert_eq!(classified(changed), Some(expected));
    }
    assert!(envelope_ok(roots, plan));
}

/// tests/test_plan_fixed_literals.py::test_consumed_type_arguments_are_structural_source_positions
#[test]
fn test_consumed_type_arguments_are_structural_source_positions() {
    for alias in [false, true] {
        let mut source = common::row_source("    select:\n        key\n").replace(
            "key: Int | None",
            if alias {
                "key: Money | None"
            } else {
                "key: Decimal(12, 2) | None"
            },
        );
        if alias {
            source = "type Money = Decimal(12, 2)\n".to_owned() + &source;
        }
        source = "shape Unused:\n    other: Decimal(18, 4)\n".to_owned() + &source;
        let product = common::product(forge::roots("type_arguments", &source), BIND);
        let Product { roots, plan, .. } = &product;
        let ast = &roots.ast;
        let sites: Vec<_> = (plan.literal_sites.iter())
            .filter(|s| s.position.role == R::Type)
            .collect();
        let values: Vec<_> = (sites.iter())
            .map(|s| ast.get(s.position.literal).value.clone())
            .collect();
        let expected = [
            LiteralValue::Int(PyInt::from(12)),
            LiteralValue::Int(PyInt::from(2)),
        ];
        assert_eq!(format!("{values:?}"), format!("{expected:?}"));
        for s in &sites {
            assert!(
                s.reason == Some(Why::Specialized)
                    && s.position.expression.is_none()
                    && s.position.value_type.is_none()
            );
            let owner = &s.position.owner.identity.declared_name;
            assert_eq!(owner, if alias { "Money" } else { "Row" });
        }
        assert!(plan.literal_slots.is_empty());
        let bad = graft!(
            plan,
            literal_sites = (plan.literal_sites.iter())
                .filter(|s| s.position.role != R::Type)
                .cloned()
                .collect()
        );
        assert!(!envelope_ok(roots, &bad), "alias={alias}");
    }
}

/// tests/test_plan_fixed_literals.py::test_literal_traversal_materializes_only_real_leaf_ancestries
#[test]
fn test_literal_traversal_materializes_only_real_leaf_ancestries() {
    let products = products();
    let Product { roots, plan, .. } = &products[0];
    let leaf = plan.literal_slots[0].site.position.literal;
    let mut ast: Ast = (*roots.ast).clone();
    let span = ast.get(leaf).span.clone();
    let mut expression = Expr::LiteralExpr(leaf);
    for _ in 0..1500 {
        expression = Expr::UnaryExpr(ast.push(UnaryExpr {
            span: span.clone(),
            operator: "+".to_owned(),
            operand: expression,
        }));
    }
    let found = literal_nodes(&ast, expression, &[]).expect("traversal");
    assert_eq!(found.len(), 1);
    let (actual, ancestry) = &found[0];
    assert!(*actual == leaf && ancestry.len() == 1500);
    assert!(ancestry[0].0 == expression && ancestry.iter().all(|(_, i)| *i == 0));
}

/// tests/test_plan_fixed_literals.py::test_all_literal_inventories_cannot_be_erased_together
#[test]
fn test_all_literal_inventories_cannot_be_erased_together() {
    let products = products();
    let product = &products[0];
    let plan = &product.plan;
    let bad = graft!(
        plan,
        literal_sites = Vec::new(),
        literal_slots = Vec::new(),
        bind_uses = Vec::new(),
        fixed_envelope = graft_arc!(plan.fixed_envelope, slots = Vec::new(), values = Vec::new()),
        demands = (plan.demands.iter())
            .filter(|d| !matches!(d, ProjectSQLDemand::ProjectSQLLiteralDemand(_)))
            .cloned()
            .collect(),
        origins = (plan.origins.iter())
            // the literal `Witness`: site, slot, fixed value or bind use
            .filter(|o| !matches!(o.evidence, ProjectSQLOriginEvidence::Witness(_)))
            .cloned()
            .collect(),
    );
    rejected(product, bad, "erased");
}

/// tests/test_plan_fixed_literals.py::test_standalone_envelope_requires_exact_binding_scope
#[test]
fn test_standalone_envelope_requires_exact_binding_scope() {
    let products = products();
    let Product { roots, plan, .. } = &products[0];
    let foreign = &products[1].plan;
    let bad = graft!(
        plan,
        bindings = graft_arc!(plan.bindings, scope = foreign.scope.clone())
    );
    assert!(!envelope_ok(roots, &bad));
}

/// tests/test_plan_fixed_literals.py::test_exact_slot_and_actual_use_associations
#[test]
fn test_exact_slot_and_actual_use_associations() {
    let products = products();
    let product = &products[0];
    let (plan, foreign) = (&product.plan, &products[1].plan);
    let (slot, r#use) = (&plan.literal_slots[0], &plan.bind_uses[0]);
    let slots = [
        (
            "slot_type",
            graft!(slot, value_type = Arc::new((*slot.value_type).clone())),
        ),
        ("slot_tag", graft!(slot, tag = Tag::Text)),
        (
            "slot_site",
            graft!(slot, site = plan.literal_slots[1].site.clone()),
        ),
        (
            "slot_scope",
            graft!(
                slot,
                r#ref = graft_arc!(slot.r#ref, scope = foreign.scope.clone())
            ),
        ),
    ];
    for (what, changed) in slots {
        let changed = forge::with_entry(&plan.literal_slots, 0, |_| Arc::new(changed));
        rejected(product, graft!(plan, literal_slots = changed), what);
    }
    let uses = [
        (
            "use_slot",
            graft!(r#use, slot = plan.literal_slots[1].clone()),
        ),
        (
            "use_expression",
            graft!(r#use, expression = plan.bind_uses[1].expression.clone()),
        ),
        (
            "use_role",
            graft!(
                r#use,
                r#ref = graft_arc!(r#use.r#ref, kind = ProjectSQLPlanRefKind::Expression)
            ),
        ),
    ];
    for (what, changed) in uses {
        let changed = forge::with_entry(&plan.bind_uses, 0, |_| Arc::new(changed));
        rejected(product, graft!(plan, bind_uses = changed), what);
    }
}

/// tests/test_plan_fixed_literals.py::test_payload_shapes_are_closed_primitives
///
/// `[1]`, `{"value": 1}` and `(1,)` are type-enforced: `LiteralValue` holds no container.
#[test]
fn test_payload_shapes_are_closed_primitives() {
    let products = products();
    let product = &products[0];
    let plan = &product.plan;
    let values = &plan.fixed_envelope.values;
    let changed = forge::with_entry(values, 0, |v| {
        graft_arc!(v, value = LiteralValue::Str("1".into()))
    });
    let bad = graft!(
        plan,
        fixed_envelope = graft_arc!(plan.fixed_envelope, values = changed)
    );
    rejected(product, bad, "\"1\"");
}

/// tests/test_plan_fixed_literals.py::test_exact_refs_and_immutable_source_bearing_inspection
///
/// The `setattr(value, "ref", None)` half is type-enforced: the records are shared through
/// `Arc` (no `&mut`) and `ref` is not optional.
#[test]
fn test_exact_refs_and_immutable_source_bearing_inspection() {
    let products = products();
    let Product { plan, view, .. } = &products[0];
    let foreign = &products[1].plan;
    for r#ref in [
        &plan.literal_sites[0].r#ref,
        &foreign.literal_slots[0].r#ref,
        &plan.exports[0].r#ref,
    ] {
        assert_py_err!(view.fixed_value(r#ref), ValueError, "");
    }
    assert_py_err!(
        view.literal_site(&plan.literal_slots[0].r#ref),
        ValueError,
        ""
    );
    assert_py_err!(
        view.literal_value(&plan.literal_slots[0].r#ref),
        ValueError,
        ""
    );
    let unary = (plan.expressions.iter())
        .find_map(|e| match e {
            ProjectSQLExpression::ProjectSQLUnary(u) => Some(u.r#ref.clone()),
            _ => None,
        })
        .expect("a unary");
    assert_py_err!(view.literal_value(&unary), ValueError, "");
}

/// tests/test_plan_fixed_literals.py::test_unknown_literal_traversal_fails_closed
///
/// Python's ad hoc `ast.Expression` subclass has no Rust twin (`Expr` is closed); a
/// `CollectRelationExpr` is the one expression outside `_KNOWN_EXPRESSIONS`.
#[test]
fn test_unknown_literal_traversal_fails_closed() {
    let (mut ast, span) = unknown_arena();
    let unknown = unknown_expression(&mut ast, span);
    assert_py_err!(
        literal_nodes(&ast, unknown, &[]),
        ValueError,
        "Unsupported literal expression"
    );
}

/// A fresh arena and one span.
fn unknown_arena() -> (Ast, pietto_ast::ast_nodes::Span) {
    let span = pietto_ast::ast_nodes::Span {
        path: None,
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
        occurrence: 0,
    };
    (Ast::new(), span)
}

/// The closed AST's stand-in for Python's `UnknownExpression(ast.Expression)`.
fn unknown_expression(ast: &mut Ast, span: pietto_ast::ast_nodes::Span) -> Expr {
    Expr::CollectRelationExpr(ast.push(CollectRelationExpr {
        span,
        relation_name: "unknown".to_owned(),
    }))
}

/// tests/test_plan_fixed_literals.py::test_unknown_literal_ancestry_fails_before_policy_exit
///
/// Python's `SimpleNamespace(ancestry=...)` stands in for a position; Rust grafts the
/// ancestry of a real position (classify reads the ancestry first).
#[test]
fn test_unknown_literal_ancestry_fails_before_policy_exit() {
    let products = products();
    let Product { roots, plan, .. } = &products[0];
    let mut ast: Ast = (*roots.ast).clone();
    let span = ast
        .get(plan.literal_slots[0].site.position.literal)
        .span
        .clone();
    let unknown = unknown_expression(&mut ast, span);
    let position = graft!(
        plan.literal_slots[0].site.position,
        ancestry = vec![(unknown, 0)]
    );
    assert_py_err!(
        classify(&ast, &position, P::PreserveLiterals),
        ValueError,
        "Unsupported literal expression context"
    );
}

/// tests/test_plan_fixed_literals.py::test_unknown_literal_schema_ancestry_fails_closed
#[test]
fn test_unknown_literal_schema_ancestry_fails_closed() {
    let products = products();
    let Product { roots, plan, .. } = &products[0];
    assert!(_literal_schema(&roots.ast, plan, BIND).expect("schema"));
    let mut ast: Ast = (*roots.ast).clone();
    let site = &plan.literal_slots[0].site;
    let span = ast.get(site.position.literal).span.clone();
    let unknown = unknown_expression(&mut ast, span);
    let bad = graft_arc!(
        site,
        position = graft_arc!(site.position, ancestry = vec![(unknown, 0)])
    );
    let candidate = graft!(
        plan,
        literal_sites = replaced(&plan.literal_sites, site, &bad)
    );
    assert!(!_literal_schema(&ast, &candidate, BIND).expect("schema"));
}

/// tests/test_plan_fixed_literals.py::test_verification_and_inspection_never_allocate_classify_or_infer
///
/// (Lane l5orphans.) Python replaced the producers and classifiers with functions that fail
/// if called; here this thread's `pietto_semantic::forge_counters` must see no new call of the
/// counted ones (`infer_row_expression`, `analyze_window_expression`,
/// `build_project_query_block_ir`, `scalar_nodes`, `scalar_children`) across the envelope
/// verifier, the plan verifier and inspection. The plan builders and the literal classifier
/// count under `cfg(test)` only: `test_plan_verification_and_inspection_do_not_rebuild_semantics`
/// (in-crate) holds the builders' count still across the same verifier and inspection.
#[test]
fn test_verification_and_inspection_never_allocate_classify_or_infer() {
    let products = products();
    let Product {
        roots,
        plan,
        checked,
        ..
    } = &products[0];
    let before = pietto_semantic::forge_counters::calls();
    assert!(
        pietto_plan::_project::project_sql_plan_verification::verify_fixed_literal_envelope(
            &roots.ast,
            plan,
            &plan.fixed_envelope,
            BIND
        )
        .expect("envelope")
    );
    assert!(verify(roots, graft!(plan)).verified());
    let view = inspect_project_sql_plan(&roots.ast, checked).expect("view");
    assert!(
        view.literal_slots()
            .iter()
            .zip(&plan.literal_slots)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
    let after = pietto_semantic::forge_counters::calls();
    for name in [
        "semantic.expressions.infer_row_expression",
        "semantic.window_analysis.analyze_window_expression",
        "project_query_block_ir.build_project_query_block_ir",
        "project_sql_plan_expressions.scalar_nodes",
        "project_sql_plan_expressions.scalar_children",
    ] {
        assert_eq!(after.get(name), before.get(name), "{name}");
    }
}

/// A Decimal slot has the type of its digits where it is part of a value and none where a
/// comparison reads it, and a number that a Decimal type counts, or whose operation SQL can write
/// twice, has no slot; the verifier refuses each other answer.
#[test]
fn test_decimal_slots_have_the_type_of_their_place() {
    let body = "    where key + 0.25 > 1.50 and id * 0.5 in (0.125, 7)\n    select:\n        id\n        a = -2.50\n        b = 1 - 0.5 * id\n        c = id / 1.5\n        d = (id if flag else 3) + 0.75\n";
    let products = common::products("decimal_literals", &[&common::row_source(body)], BIND);
    let product = &products[0];
    let plan = &product.plan;
    let written = |value: &LiteralValue| match value {
        LiteralValue::Int(value) => Some(value.decimal_unlimited()),
        LiteralValue::Decimal(value) => Some(value.format_f()),
        _ => None,
    };
    let slots: Vec<_> = (plan.fixed_envelope.values.iter())
        .filter_map(|value| Some((written(&value.value)?, value.slot.decimal)))
        .collect();
    let expected = [
        ("0.25", Some((2, 2))),
        ("1.50", None),
        ("0.5", Some((1, 1))),
        ("0.125", None),
        ("7", None),
        ("2.50", Some((3, 2))),
        ("0.5", Some((1, 1))),
        ("3", None),
        ("0.75", Some((2, 2))),
    ];
    assert_eq!(
        slots,
        expected.map(|(value, digits)| (value.to_owned(), digits))
    );
    let reasons: Vec<_> = (plan.literal_sites.iter())
        .filter_map(|site| {
            let value = written(&product.roots.ast.get(site.position.literal).value)?;
            site.reason.map(|reason| (value, reason))
        })
        .collect();
    let expected = [("1", Why::CountedDigits), ("1.5", Why::RepeatedOperand)];
    assert_eq!(
        reasons,
        expected.map(|(value, why)| (value.to_owned(), why))
    );

    for (at, forged) in [
        (0, None),
        (0, Some((3, 2))),
        (1, Some((3, 2))),
        (1, Some((65, 30))),
        (4, Some((1, 0))),
    ] {
        let slot = &plan.literal_slots[at];
        let changed = forge::with_entry(&plan.literal_slots, at, |_| {
            graft_arc!(slot, decimal = forged)
        });
        rejected(product, graft!(plan, literal_slots = changed), "decimal");
    }
    for (why, other) in [
        (Why::CountedDigits, Why::RepeatedOperand),
        (Why::RepeatedOperand, Why::CountedDigits),
        (Why::RepeatedOperand, Why::NonBuiltin),
    ] {
        let site = (plan.literal_sites.iter())
            .find(|site| site.reason == Some(why))
            .expect("site");
        let bad = graft_arc!(site, reason = Some(other));
        let sites = replaced(&plan.literal_sites, site, &bad);
        rejected(product, graft!(plan, literal_sites = sites), "reason");
    }
}

/// PostgreSQL and MySQL SQL tests each bound of a chain by itself where one of them is a Float and
/// the other is exact, so its value stands twice and holds no slot.
#[test]
fn test_a_literal_in_the_value_of_two_tests_has_no_slot() {
    let body = "    where 0.25 <= (3.5 if flag else id) <= Float(id) and 0.75 <= (4.5 if flag else id) <= 9\n    select id\n";
    let products = common::products("two_tests", &[&common::row_source(body)], BIND);
    let product = &products[0];
    // The first is the name of the table.
    let sites = &product.plan.literal_sites;
    let reasons: Vec<_> = (sites.iter().skip(1))
        .map(|site| {
            let value = match &product.roots.ast.get(site.position.literal).value {
                LiteralValue::Int(value) => value.decimal_unlimited(),
                LiteralValue::Decimal(value) => value.format_f(),
                _ => String::new(),
            };
            (value, site.reason)
        })
        .collect();
    let expected = [
        ("3.5", Some(Why::RepeatedOperand)),
        ("0.25", None),
        ("4.5", None),
        ("0.75", None),
        ("9", None),
    ];
    assert_eq!(
        reasons,
        expected.map(|(value, why)| (value.to_owned(), why))
    );
    let bad = graft_arc!(&sites[1], reason = None, disposition = Disposition::Bound);
    let sites = replaced(sites, &sites[1], &bad);
    rejected(product, graft!(product.plan, literal_sites = sites), "slot");
}

/// A literal that the query reads more than once, or whose number an operator reads through a
/// constant `let` or Pietto computes with, has no slot, and the verifier refuses a slot or another
/// reason for it.
#[test]
fn test_a_literal_that_is_read_twice_has_no_slot() {
    let body = "    let k = 2\n    where key > k and 1 < 5 < id\n    select:\n        id\n        a = max(id, 3)\n        b = k\n        c = id + 7\n        d = id * (4 + 6)\n        e = max(id, 8 + 9)\n";
    let products = common::products("repeated_literals", &[&common::row_source(body)], BIND);
    let product = &products[0];
    let plan = &product.plan;
    let written = |literal: Id<LiteralExpr>| match &product.roots.ast.get(literal).value {
        LiteralValue::Int(value) => Some(value.decimal_unlimited()),
        _ => None,
    };
    let reasons: Vec<_> = (plan.literal_sites.iter())
        .filter_map(|site| Some((written(site.position.literal)?, site.reason)))
        .collect();
    let expected = [
        ("2", Some(Why::Specialized)),
        ("2", Some(Why::Specialized)),
        ("1", None),
        ("5", Some(Why::RepeatedOperand)),
        ("5", Some(Why::RepeatedOperand)),
        ("3", Some(Why::RepeatedOperand)),
        ("3", Some(Why::RepeatedOperand)),
        ("7", None),
        ("10", Some(Why::Specialized)),
        ("17", Some(Why::Specialized)),
        ("17", Some(Why::Specialized)),
        ("17", Some(Why::Specialized)),
        ("17", Some(Why::Specialized)),
    ];
    assert_eq!(
        reasons,
        expected.map(|(value, why)| (value.to_owned(), why))
    );
    for (why, other) in [
        (Why::Specialized, Why::RepeatedOperand),
        (Why::RepeatedOperand, Why::Specialized),
        (Why::RepeatedOperand, Why::CallArgument),
    ] {
        for site in (plan.literal_sites.iter()).filter(|site| site.reason == Some(why)) {
            let bad = graft_arc!(site, reason = Some(other));
            let sites = replaced(&plan.literal_sites, site, &bad);
            rejected(product, graft!(plan, literal_sites = sites), "reason");
            let bad = graft_arc!(site, reason = None, disposition = Disposition::Bound);
            let sites = replaced(&plan.literal_sites, site, &bad);
            rejected(product, graft!(plan, literal_sites = sites), "slot");
        }
    }
}

/// Each call of a `def` has a slot for a literal of the body, but none has where one read of the
/// literal stays in the text, and the verifier refuses a slot or another reason for it.
#[test]
fn test_a_def_literal_has_no_slot_where_one_read_has_none() {
    let body = "    where add(id) > 9\n    select:\n        id\n        a = max(add(id), 5)\n        b = less(id)\n        c = less(id)\n";
    let defs = "def add(v: Int) -> Int: return v + 3\n\ndef less(v: Int) -> Int: return v - 4\n\n";
    let source = format!("{defs}{}", common::row_source(body));
    let products = common::products("def_literals", &[&source], BIND);
    let product = &products[0];
    let plan = &product.plan;
    let sites = |number: i64| {
        let found = plan.literal_sites.iter().filter(move |site| {
            let value = &product.roots.ast.get(site.position.literal).value;
            matches!(value, LiteralValue::Int(value) if *value == number.into())
        });
        found.collect::<Vec<_>>()
    };
    for (number, count, why) in [
        (3, 3, Some(Why::RepeatedOperand)),
        (4, 2, None),
        (5, 2, Some(Why::RepeatedOperand)),
        (9, 1, None),
    ] {
        let sites = sites(number);
        assert_eq!(sites.len(), count, "{number}");
        assert!(sites.iter().all(|site| site.reason == why), "{number}");
    }
    for site in sites(3) {
        let bad = graft_arc!(site, reason = None, disposition = Disposition::Bound);
        let sites = replaced(&plan.literal_sites, site, &bad);
        rejected(product, graft!(plan, literal_sites = sites), "slot");
    }
    for site in sites(4) {
        let (reason, disposition) = (Some(Why::RepeatedOperand), Disposition::PreservedWithReason);
        let bad = graft_arc!(site, reason = reason, disposition = disposition);
        let sites = replaced(&plan.literal_sites, site, &bad);
        rejected(product, graft!(plan, literal_sites = sites), "reason");
    }
}

/// A window writes its default as one number, with the sign or the `Float` around it, so the
/// constant has no slot in another read. No target writes a `Float` default yet.
#[test]
fn test_a_constant_of_a_window_default_has_no_slot() {
    for (edge, field, default) in [
        ("Float = 0.5", "ratio", "-edge"),
        ("Int = 7", "id", "Float(edge)"),
    ] {
        let body = format!(
            "    where {field} > edge\n    select:\n        id\n        \
             a = lag(ratio, 1, {default}) window(order by id)\n"
        );
        let rows = common::row_source(&body).replace("flag: Bool | None", "ratio: Float");
        let source = format!("edge: {edge}\n\n{rows}");
        let products = common::products("window_default", &[&source], BIND);
        let sites = products[0].plan.literal_sites.iter();
        let reasons: Vec<_> = sites.map(|site| site.reason).collect();
        let kept = Some(Why::Specialized);
        // The name of the source, the comparison, and the offset and the default of `lag`.
        let expected = [kept, Some(Why::RepeatedOperand), kept, kept];
        assert_eq!(reasons, expected, "{default}");
    }
}
