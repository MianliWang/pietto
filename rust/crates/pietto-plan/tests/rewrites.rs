//! Phase88 88A (J2, J3): v1's R1 certifies each proven `x not in r` site and nothing else; the
//! rewrite records' independent check refuses every mutated certificate, re-reading only the
//! cited refs; the plan observation records only a rewrite that the check accepts.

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
    id_key = unique(id)
source rows: Row = postgres.table(\"rows\")
source others: Row = postgres.table(\"others\")
table r:
    from others
    select:
        v
query result:
    from rows
    where id > 0 and v not in r and +v not in r and 5 not in r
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

/// R1's site classes: (source after the head, sites certified under each literal policy).
const R1_HEAD: &str = "shape Row:
    id: Int
    v: Int | None
    id_key = unique(id)
shape One:
    v: Int | None
source rows: Row = postgres.table(\"rows\")
source others: Row = postgres.table(\"others\")
source ones: One = postgres.table(\"ones\")
table r:
    from others
    select:
        v
table limited:
    from others
    select:
        v
    order by:
        v
    limit 1
table over_limited:
    from limited
    select:
        v
table grouped:
    from others
    group by:
        v
    select:
        v
        n = count()
table grouped_v:
    from grouped
    select:
        v
table distinct_v:
    from others
    select distinct:
        v
table dangerous:
    from others
    where id % v == 0
    select:
        v
table through_dangerous:
    from dangerous
    select:
        v
table computed:
    from others
    select:
        v = id % v
table windowed:
    from others
    select:
        v
        n = row_number() window(order by id)
    qualify n == 1
table over_window:
    from windowed
    select:
        v
table combined:
    union all r, ones
table read_scalar:
    from others
    where v == scalar limited.v
    select:
        v
table simple:
    from r
    select:
        v
table filtered:
    from others
    where id > 0 and v not in r
    select:
        v
";

#[test]
fn r1_certifies_only_proven_sites() {
    let query = |condition: &str| {
        format!("query result:\n    from rows\n    where {condition}\n    select:\n        id\n")
    };
    let correlated = "query result:
    let mine:
        capture rows
        from others
        where others.id == rows.id
        select:
            v
    from rows
    where v not in mine
    select:
        id
";
    let select_item =
        "query result:\n    from rows\n    select:\n        id\n        out = v not in r\n";
    let cases: Vec<(&str, String, [usize; 2])> = vec![
        ("alone", query("v not in r"), [1, 1]),
        ("under and", query("id > 0 and v not in r"), [1, 1]),
        ("both of two", query("v not in r and id not in r"), [2, 2]),
        ("an inline literal", query("5 not in r"), [1, 0]),
        ("a source", query("v not in ones"), [1, 1]),
        ("safe projection chain", query("v not in simple"), [1, 1]),
        (
            "only the inner site is safe",
            query("v not in filtered"),
            [1, 1],
        ),
        ("fallible filter", query("v not in dangerous"), [0, 0]),
        (
            "transitive filter",
            query("v not in through_dangerous"),
            [0, 0],
        ),
        ("fallible projection", query("v not in computed"), [0, 0]),
        ("window with QUALIFY", query("v not in over_window"), [0, 0]),
        ("set operation", query("v not in combined"), [0, 0]),
        (
            "scalar reading LIMIT",
            query("v not in read_scalar"),
            [0, 0],
        ),
        ("under or", query("id > 0 or v not in r"), [0, 0]),
        ("under not", query("not (v in r)"), [0, 0]),
        ("in", query("v in r"), [0, 0]),
        ("r with a LIMIT", query("v not in limited"), [0, 0]),
        ("r reading a LIMIT", query("v not in over_limited"), [0, 0]),
        ("r reading a GROUP BY", query("v not in grouped_v"), [0, 0]),
        ("r distinct", query("v not in distinct_v"), [0, 0]),
        ("x outside catalog v1", query("v + 1 not in r"), [0, 0]),
        ("a correlated r", correlated.to_owned(), [0, 0]),
        ("a SELECT item", select_item.to_owned(), [0, 0]),
    ];
    let mut wrong = Vec::new();
    for (name, query, want) in &cases {
        let roots = forge::roots(&format!("r1_{name}"), &format!("{R1_HEAD}{query}"));
        for (policy, want) in [forge::PRESERVE, BIND_SAFE].into_iter().zip(want) {
            let plan = roots.plan(policy);
            let found = rewrite_project_sql_plan(&roots.ast, &plan, ProjectSQLRewriteRuleSet::V1);
            let checked = check_project_sql_rewrite(&roots.ast, &plan, &found);
            if found.records.len() != *want || checked.is_err() {
                wrong.push(format!(
                    "{name}: {} records, check {checked:?}",
                    found.records.len()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let rules: Vec<_> = (ProjectSQLRewriteRuleSet::V1.registered().iter())
        .map(|registration| registration.rule)
        .collect();
    assert_eq!(
        rules,
        [ProjectSQLRewriteRule::R1, ProjectSQLRewriteRule::R3]
    );
}

#[test]
fn r1_rechecks_negation_and_both_inputs() {
    for (input, condition) in [
        ("rows", "v in r"),
        ("rows", "v not in limited"),
        ("rows", "v not in through_dangerous"),
        ("computed", "v not in r"),
    ] {
        let source = format!(
            "{R1_HEAD}query result:\n    from {input}\n    where {condition}\n    select:\n        v\n"
        );
        let roots = forge::roots("r1_recheck", &source);
        let plan = roots.plan(forge::PRESERVE);
        let filter = plan.filters.last().unwrap();
        let E::ProjectSQLRelationMembership(site) =
            &plan.expressions[usize::try_from(filter.predicate.position).unwrap()]
        else {
            panic!("expected a membership at {condition}")
        };
        let forged = rewrite(vec![ProjectSQLRewriteRecord {
            rule: ProjectSQLRewriteRule::R1,
            rule_set: ProjectSQLRewriteRuleSet::V1,
            occurrences: vec![filter.predicate.clone(), filter.r#ref.clone()],
            evidence: vec![
                Evidence::Effect(site.value.clone(), Op::FieldRead),
                Evidence::Plan(site.r#use.clone()),
            ],
        }]);
        assert_eq!(
            check_project_sql_rewrite(&roots.ast, &plan, &forged),
            Err(No::Premise),
            "{condition}"
        );
    }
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
    // R1's own certificates, `v not in r` and `5 not in r` in plan order, pass the check.
    let certified = rewrite_project_sql_plan(ast, &plan, ProjectSQLRewriteRuleSet::V1);
    let sites: Vec<_> = (certified.records.iter())
        .map(|r| r.occurrences[0].clone())
        .collect();
    assert!(
        sites.len() == 2 && Arc::ptr_eq(&sites[0], &site) && Arc::ptr_eq(&sites[1], &literal_site)
    );
    assert_eq!(check_project_sql_rewrite(ast, &plan, &certified), Ok(()));
    let good = (*certified.records[0]).clone();
    let literal = (*certified.records[1]).clone();
    assert!(
        matches!(&literal.evidence[0], Evidence::Effect(v, Op::InlineLiteral) if Arc::ptr_eq(v, &literal_value))
    );
    // A record of another shape passes every shared check and fails only R1's premises.
    let other_shape = ProjectSQLRewriteRecord {
        occurrences: vec![site.clone(), value.clone()],
        evidence: vec![
            Evidence::Plan(plan.filters[0].r#ref.clone()),
            Evidence::Effect(value.clone(), Op::FieldRead),
        ],
        ..good.clone()
    };
    assert_eq!(
        check_project_sql_rewrite(ast, &plan, &rewrite(vec![other_shape])),
        Err(No::Premise)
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
            No::Premise,
        ),
        (
            "the `and` nodes dropped",
            mutate(&|c| c.occurrences.truncate(2)),
            No::Premise,
        ),
        (
            "an `and` node doubled",
            mutate(&|c| c.occurrences.push(c.occurrences[2].clone())),
            No::Premise,
        ),
        (
            "the filter dropped",
            mutate(&|c| _ = c.occurrences.remove(1)),
            No::Premise,
        ),
        (
            "another membership as the site",
            mutate(&|c| c.occurrences[0] = found[1].0.clone()),
            No::Premise,
        ),
        (
            "another site's value",
            mutate(&|c| c.evidence[0] = Evidence::Effect(literal_value.clone(), Op::InlineLiteral)),
            No::Premise,
        ),
        (
            "another site's block use",
            mutate(&|c| c.evidence[1] = literal.evidence[1].clone()),
            No::Premise,
        ),
        (
            "the evidence swapped",
            mutate(&|c| c.evidence.swap(0, 1)),
            No::Premise,
        ),
        ("no evidence", mutate(&|c| c.evidence.clear()), No::Premise),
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
    // An empty rewrite: the default records under the new root, then the rewrite record.
    let empty = Arc::new(rewrite(vec![]));
    let rewritten = build_project_sql_plan_rewrite_portable(ast, &verification, &empty)
        .expect("the rewritten observation");
    let (old, new) = (&default.document.records, &rewritten.document.records);
    assert_eq!(old[0].kind.as_str(), Some("observation"));
    assert_eq!(new[0].kind.as_str(), Some("rewritten_observation"));
    assert_eq!(new[0].fields[..4], old[0].fields[..]);
    assert_eq!(new[4].kind.as_str(), Some("project_sql_rewrite"));
    assert!(new[1..4] == old[1..4] && new[5..] == old[4..]);

    // A certificate that the check refuses (not R1's shape) is never observed.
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
