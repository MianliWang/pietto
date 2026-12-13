//! Phase88 88A (J3): the rewrite records' independent check refuses every mutated certificate,
//! re-reading only the cited refs; v1 registers no rule yet, so the rewriter certifies nothing.
//! The plan observation records only a rewrite that the check accepts.

use std::sync::Arc;

use pietto_observe::_project::project_sql_plan_portable_schema::Document;
use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Status, evaluate_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_portable::{
    _Context, _encode_context, PortableRaise, RuntimeIssue, build_project_sql_plan_portable,
    build_project_sql_plan_rewrite_portable,
};
use pietto_plan::_project::project_sql_plan_rewrites::{
    ProjectSQLRewrite, ProjectSQLRewriteEvidence as Evidence, ProjectSQLRewriteRecord,
    ProjectSQLRewriteRefusal as No, ProjectSQLRewriteRule, ProjectSQLRewriteRuleSet,
    check_project_sql_rewrite, cited, effect_operation, rewrite_project_sql_plan,
};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_ir_properties::{
    PROJECT_IR_EFFECT_CATALOG_V1, ProjectIRDeterminismEvidence,
    ProjectIREffectCatalogOperation as Op, ProjectIRErrorBehaviorEvidence,
};

use crate::forge;

const BIND_SAFE: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::BindSafeLiterals;

const SOURCE: &str = "shape Row:
    id: Int
    v: Int | None
source rows: Row = postgres.table(\"rows\")
source others: Row = postgres.table(\"others\")
table r:
    from others
    select:
        v
query result:
    from rows
    where id > 0 and v not in r and v + 1 not in r and 5 not in r
    select distinct:
        id
";

type Ref = Arc<ProjectSQLPlanRef>;

/// The memberships of `plan` in plan order, each with its value's ref.
fn memberships(plan: &ProjectSQLPlan) -> Vec<(Ref, Ref)> {
    (plan.expressions.iter())
        .filter_map(|e| match e {
            E::ProjectSQLRelationMembership(m) => Some((e.r#ref().clone(), m.value.clone())),
            _ => None,
        })
        .collect()
}

fn rewrite(records: Vec<ProjectSQLRewriteRecord>) -> ProjectSQLRewrite {
    ProjectSQLRewrite {
        rule_set: ProjectSQLRewriteRuleSet::V1,
        records: records.into_iter().map(Arc::new).collect(),
    }
}

#[test]
fn catalog_v1_holds_only_deterministic_cannot_error_operations() {
    let operations: Vec<Op> = PROJECT_IR_EFFECT_CATALOG_V1
        .iter()
        .map(|e| e.operation)
        .collect();
    assert_eq!(operations, [Op::FieldRead, Op::InlineLiteral]);
    assert!(PROJECT_IR_EFFECT_CATALOG_V1.iter().all(|entry| {
        entry.determinism == ProjectIRDeterminismEvidence::Deterministic
            && entry.error_behavior == ProjectIRErrorBehaviorEvidence::CannotError
    }));
}

#[test]
fn every_citable_ref_of_a_plan_is_read_at_its_position() {
    let roots = forge::roots("rewrites_cited", SOURCE);
    for policy in [forge::PRESERVE, BIND_SAFE] {
        let plan = roots.plan(policy);
        let refs = (plan.expressions.iter().map(E::r#ref))
            .chain(plan.filters.iter().map(|f| &f.r#ref))
            .chain(plan.expression_block_uses.iter().map(|u| &u.r#ref))
            .chain(plan.distincts.iter().map(|d| &d.r#ref));
        assert!(refs.into_iter().all(|r| cited(&plan, r).is_ok()));
        assert!(!plan.distincts.is_empty() && memberships(&plan).len() == 3);
        // A port is no citable kind.
        assert_eq!(cited(&plan, &plan.source_ports[0].r#ref), Err(No::Foreign));
    }
}

#[test]
fn v1_certifies_nothing_until_a_rule_registers() {
    let roots = forge::roots("rewrites_none", SOURCE);
    for policy in [forge::PRESERVE, BIND_SAFE] {
        let plan = roots.plan(policy);
        let first = rewrite_project_sql_plan(&roots.ast, &plan, ProjectSQLRewriteRuleSet::V1);
        assert!(first.records.is_empty());
        assert_eq!(check_project_sql_rewrite(&roots.ast, &plan, &first), Ok(()));
    }
    assert!(ProjectSQLRewriteRuleSet::V1.registered().is_empty());
}

#[test]
fn the_check_refuses_every_mutated_certificate() {
    let roots = forge::roots("rewrites_mutants", SOURCE);
    let ast = &roots.ast;
    let plan = roots.plan(forge::PRESERVE);
    let other = roots.plan(forge::PRESERVE);
    let bound = roots.plan(BIND_SAFE);
    let found = memberships(&plan);
    let (site, value) = found[0].clone();
    let arith_value = found[1].1.clone();
    let (literal_site, literal_value) = found[2].clone();
    let foreign = memberships(&other)[0].clone();
    let placeholder = memberships(&bound)[2].1.clone();
    assert_eq!(
        effect_operation(&bound.expressions[usize::try_from(placeholder.position).unwrap()]),
        None
    );
    let good = ProjectSQLRewriteRecord {
        rule: ProjectSQLRewriteRule::R1,
        rule_set: ProjectSQLRewriteRuleSet::V1,
        occurrences: vec![site.clone(), value.clone()],
        evidence: vec![
            Evidence::Plan(plan.filters[0].r#ref.clone()),
            Evidence::Effect(value.clone(), Op::FieldRead),
        ],
    };
    // Every shared check passes; the rule is refused only because v1 does not register it.
    assert_eq!(
        check_project_sql_rewrite(ast, &plan, &rewrite(vec![good.clone()])),
        Err(No::Rule)
    );
    let literal = ProjectSQLRewriteRecord {
        occurrences: vec![literal_site.clone()],
        evidence: vec![Evidence::Effect(literal_value.clone(), Op::InlineLiteral)],
        ..good.clone()
    };
    assert_eq!(
        check_project_sql_rewrite(ast, &plan, &rewrite(vec![literal])),
        Err(No::Rule)
    );
    let mutate = |change: &dyn Fn(&mut ProjectSQLRewriteRecord)| {
        let mut record = good.clone();
        change(&mut record);
        check_project_sql_rewrite(ast, &plan, &rewrite(vec![record]))
    };
    let cases: Vec<(&str, Result<(), No>, No)> = vec![
        (
            "no occurrence",
            mutate(&|c| c.occurrences.clear()),
            No::Occurrence,
        ),
        (
            "a foreign site",
            mutate(&|c| c.occurrences[0] = foreign.0.clone()),
            No::Foreign,
        ),
        (
            "a foreign occurrence",
            mutate(&|c| c.occurrences.push(foreign.1.clone())),
            No::Foreign,
        ),
        (
            "an uncitable occurrence",
            mutate(&|c| c.occurrences.push(plan.source_ports[0].r#ref.clone())),
            No::Foreign,
        ),
        (
            "foreign plan evidence",
            mutate(&|c| c.evidence[0] = Evidence::Plan(other.filters[0].r#ref.clone())),
            No::Foreign,
        ),
        (
            "foreign effect evidence",
            mutate(&|c| c.evidence[1] = Evidence::Effect(foreign.1.clone(), Op::FieldRead)),
            No::Foreign,
        ),
        (
            "an effect on a non-expression",
            mutate(&|c| {
                c.evidence[1] = Evidence::Effect(plan.filters[0].r#ref.clone(), Op::FieldRead)
            }),
            No::Foreign,
        ),
        (
            "another operation",
            mutate(&|c| c.evidence[1] = Evidence::Effect(value.clone(), Op::InlineLiteral)),
            No::Effect,
        ),
        (
            "an expression outside the catalog",
            mutate(&|c| c.evidence[1] = Evidence::Effect(arith_value.clone(), Op::FieldRead)),
            No::Effect,
        ),
        (
            "a placeholder",
            {
                let record = ProjectSQLRewriteRecord {
                    occurrences: vec![memberships(&bound)[2].0.clone()],
                    evidence: vec![Evidence::Effect(placeholder.clone(), Op::InlineLiteral)],
                    ..good.clone()
                };
                check_project_sql_rewrite(ast, &bound, &rewrite(vec![record]))
            },
            No::Effect,
        ),
        (
            "another rule",
            mutate(&|c| c.rule = ProjectSQLRewriteRule::R3),
            No::Rule,
        ),
    ];
    let mut wrong = Vec::new();
    for (name, found, want) in &cases {
        if *found != Err(*want) {
            wrong.push(format!("{name}: {found:?}, want {want:?}"));
        }
    }
    // One site rewritten twice, by one rule or two.
    let twice = check_project_sql_rewrite(ast, &plan, &rewrite(vec![good.clone(), good.clone()]));
    if twice != Err(No::Occurrence) {
        wrong.push(format!("the same site twice: {twice:?}"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn the_observation_records_only_a_checked_rewrite() {
    let roots = forge::roots("rewrites_portable", SOURCE);
    let ast = &roots.ast;
    let built = roots.build(forge::PRESERVE).expect("plan");
    let verification = roots.verify(&built, forge::PRESERVE).expect("verification");
    let Plan::ProjectSQLPlan(plan) = &verification.plan else {
        panic!("plan unavailable")
    };
    let default = build_project_sql_plan_portable(ast, &verification, None, None, None)
        .expect("the default observation");
    // v1's empty rewrite: the default records under the new root, then the rewrite record.
    let empty = rewrite_project_sql_plan(ast, plan, ProjectSQLRewriteRuleSet::V1);
    let rewritten = build_project_sql_plan_rewrite_portable(ast, &verification, &empty)
        .expect("the rewritten observation");
    let (old, new) = (&default.document.records, &rewritten.document.records);
    assert_eq!(old[0].kind.as_str(), Some("observation"));
    assert_eq!(new[0].kind.as_str(), Some("rewritten_observation"));
    assert_eq!(new[0].fields[..4], old[0].fields[..]);
    assert_eq!(new[4].kind.as_str(), Some("project_sql_rewrite"));
    assert!(new[1..4] == old[1..4] && new[5..] == old[4..]);

    // A certificate that the check refuses (v1 registers no rule yet) is never observed.
    let (site, value) = memberships(plan)[0].clone();
    let good = ProjectSQLRewriteRecord {
        rule: ProjectSQLRewriteRule::R1,
        rule_set: ProjectSQLRewriteRuleSet::V1,
        occurrences: vec![site, value.clone()],
        evidence: vec![
            Evidence::Plan(plan.filters[0].r#ref.clone()),
            Evidence::Effect(value, Op::FieldRead),
        ],
    };
    let refused = build_project_sql_plan_rewrite_portable(
        ast,
        &verification,
        &Arc::new(rewrite(vec![good.clone()])),
    );
    assert!(
        matches!(refused, Err(PortableRaise::Transport(e)) if e.issue == RuntimeIssue::InvalidRequest)
    );

    // Its encoding past the check, and the pure boundary's reading of it.
    let encode = |records: Vec<ProjectSQLRewriteRecord>| -> Document {
        let context = Arc::new(_Context {
            verification: verification.clone(),
            report: rewritten.context.report.clone(),
            source_map: rewritten.context.source_map.clone(),
            assessment: None,
            rewrite: Some(Arc::new(rewrite(records))),
        });
        _encode_context(ast, &context).expect("encoded").0
    };
    let document = encode(vec![good.clone()]);
    assert_eq!(
        evaluate_project_sql_plan_document(&document).status,
        Status::Ok
    );
    let kinds: Vec<_> = (document.records.iter())
        .filter_map(|r| {
            r.kind
                .as_str()
                .filter(|kind| kind.starts_with("project_sql_rewrite"))
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "project_sql_rewrite",
            "project_sql_rewrite_record",
            "project_sql_rewrite_plan_evidence",
            "project_sql_rewrite_effect_evidence"
        ]
    );
    let mut port = good.clone();
    port.occurrences.push(plan.source_ports[0].r#ref.clone());
    let mut on_filter = good.clone();
    on_filter.evidence[1] = Evidence::Effect(plan.filters[0].r#ref.clone(), Op::FieldRead);
    for (name, records) in [
        ("an uncitable occurrence", vec![port]),
        ("an effect on a non-expression", vec![on_filter]),
        ("one site twice", vec![good.clone(), good]),
    ] {
        let status = evaluate_project_sql_plan_document(&encode(records)).status;
        assert_eq!(status, Status::InvalidRelation, "{name}");
    }
}
