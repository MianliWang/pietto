//! Phase88 88A R3 (J2, J3): v1 certifies a `select distinct` whose input already holds a key
//! that is unique in every database state, with NULLs equal, over the fields it compares, and
//! cites that key of the DISTINCT's input; a declared or unknown key, a key the selection drops
//! and the DISTINCT's own key never serve. The independent check refuses every mutated
//! certificate, and the plan observation records the cited key.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::sync::Arc;

use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Status, evaluate_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_portable::{
    _Context, _encode_context, build_project_sql_plan_rewrite_portable,
};
use pietto_plan::_project::project_sql_plan_results::ProjectSQLDistinct;
use pietto_plan::_project::project_sql_plan_rewrites::{
    ProjectSQLRewrite, ProjectSQLRewriteEvidence as Evidence, ProjectSQLRewriteRecord,
    ProjectSQLRewriteRefusal as No, ProjectSQLRewriteRule, ProjectSQLRewriteRuleSet,
    check_project_sql_rewrite, distinct_input, distinct_key, rewrite_project_sql_plan,
};
use pietto_plan::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as Properties;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIRFactProvenance as M, ProjectIROutputCandidateKey, ProjectIROutputValueClass,
};
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;

use crate::forge;

const BIND_SAFE: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::BindSafeLiterals;

/// The relations R3's cases read: a declared key (`keyed`), the every-state sources (GROUP BY,
/// DISTINCT, LIMIT 1 and 0, a GLOBAL aggregate), the declared key that hides a GROUP BY key
/// (F1, F3), the one a DISTINCT lifts (F2) and a key that a single match keeps (Unknown).
const HEAD: &str = "shape Keyed:
    id: Int
    v: Int | None
    keyed_id = unique(id)
shape Row:
    id: Int
    v: Int | None
    id_key = unique(id)
source keyed: Keyed = postgres.table(\"keyed\")
source rows: Row = postgres.table(\"rows\")
table by_v:
    from rows
    group by:
        v
    select:
        v
        n = count()
table by_v2:
    from keyed
    group by:
        v
    select:
        v
        n = count()
table distinct_v:
    from rows
    select distinct:
        v
table first:
    from rows
    select:
        id
        v
    order by:
        id
    limit 1
table nothing:
    from rows
    select:
        id
    limit 0
table total:
    from rows
    select:
        n = count()
table by_both:
    from keyed
    group by:
        id
        v
    select:
        id
        v
        n = count()
table ids:
    from keyed
    select distinct:
        id
table matched:
    from keyed
    let g = by_v
    inner join g on keyed.v == g.v
    select:
        id = keyed.id
        n = g.n
";

/// R3's site classes: (name, the selected query's body, sites certified).
const CASES: &[(&str, &str, usize)] = &[
    (
        "a GROUP BY key",
        "from by_v\nselect distinct:\n    v\n    n",
        1,
    ),
    (
        "a GROUP BY key alone",
        "from by_v\nselect distinct:\n    v",
        1,
    ),
    (
        "a GROUP BY in the same block",
        "from rows\ngroup by:\n    v\nselect distinct:\n    v\n    n = count()",
        1,
    ),
    (
        "with ORDER BY and LIMIT",
        "from by_v\nselect distinct:\n    v\n    n\norder by:\n    v\nlimit 3",
        1,
    ),
    (
        "a DISTINCT below",
        "from distinct_v\nselect distinct:\n    v",
        1,
    ),
    ("LIMIT 1", "from first\nselect distinct:\n    v", 1),
    ("LIMIT 0", "from nothing\nselect distinct:\n    id", 1),
    (
        "a pair of every-state keys",
        "from by_v\nlet d = distinct_v\ninner join d on by_v.n > d.v\nselect distinct:\n    a = by_v.v\n    b = d.v",
        1,
    ),
    (
        "a declared key a DISTINCT lifts (F2)",
        "from ids\nselect distinct:\n    id",
        1,
    ),
    (
        "nullable LEFT JOIN pair",
        "from by_v\nlet d = by_v2\nleft join d on by_v.n == d.n\nselect distinct:\n    a = by_v.v\n    b = d.v",
        0,
    ),
    (
        "nullable FULL JOIN pair",
        "from by_v\nlet d = by_v2\nfull join d on by_v.n == d.n\nselect distinct:\n    a = by_v.v\n    b = d.v",
        0,
    ),
    // No key reaches the DISTINCT: a GLOBAL aggregate gets none upstream.
    (
        "a GLOBAL aggregate",
        "from total\nselect distinct:\n    n",
        0,
    ),
    (
        "a violated declared key (F3)",
        "from by_both\nselect distinct:\n    id",
        0,
    ),
    (
        "a GROUP BY key hidden behind a declared one (F1)",
        "from by_both\nselect distinct:\n    id\n    v",
        0,
    ),
    (
        "a declared source key",
        "from keyed\nselect distinct:\n    id",
        0,
    ),
    (
        "an unknown key",
        "from matched\nselect distinct:\n    id\n    n",
        0,
    ),
    (
        "a key the selection drops",
        "from by_v\nselect distinct:\n    n",
        0,
    ),
    (
        "only the DISTINCT's own key",
        "from rows\nselect distinct:\n    id\n    v",
        0,
    ),
];

/// A project of `HEAD` whose `result` query has `body`.
fn roots(name: &str, body: &str) -> forge::Roots {
    let body: String = body.lines().map(|line| format!("    {line}\n")).collect();
    forge::roots(
        &format!("r3_{name}"),
        &format!("{HEAD}query result:\n{body}"),
    )
}

/// The selected query's own DISTINCT, the last in plan order.
fn last(plan: &ProjectSQLPlan) -> &Arc<ProjectSQLDistinct> {
    plan.distincts.last().expect("a DISTINCT")
}

fn rewrite(records: Vec<ProjectSQLRewriteRecord>) -> ProjectSQLRewrite {
    ProjectSQLRewrite {
        rule_set: ProjectSQLRewriteRuleSet::V1,
        records: records.into_iter().map(Arc::new).collect(),
    }
}

fn r3(
    occurrences: Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>>,
    evidence: Vec<Evidence>,
) -> ProjectSQLRewriteRecord {
    ProjectSQLRewriteRecord {
        rule: ProjectSQLRewriteRule::R3,
        rule_set: ProjectSQLRewriteRuleSet::V1,
        occurrences,
        evidence,
    }
}

/// The DISTINCT's own output keys: its result boundary's properties.
fn own_keys(
    plan: &ProjectSQLPlan,
    distinct: &ProjectSQLDistinct,
) -> Vec<Arc<ProjectIROutputCandidateKey>> {
    let boundary = &plan.result_boundaries[usize::try_from(distinct.boundary.position).unwrap()];
    assert!(Arc::ptr_eq(&boundary.r#ref, &distinct.boundary));
    let Properties::ProjectIRQueryBlockResultProperties(properties) = &boundary.properties else {
        panic!("a query block's result properties")
    };
    properties.relational.keys.clone()
}

#[test]
fn r3_certifies_only_distincts_over_an_every_state_key() {
    let mut wrong = Vec::new();
    for (name, body, want) in CASES {
        let roots = roots(name, body);
        for policy in [forge::PRESERVE, BIND_SAFE] {
            let plan = roots.plan(policy);
            let found = rewrite_project_sql_plan(&roots.ast, &plan, ProjectSQLRewriteRuleSet::V1);
            let checked = check_project_sql_rewrite(&roots.ast, &plan, &found);
            // Every site is the selected query's DISTINCT: the lets' DISTINCTs read no key.
            let sites_last = (found.records.iter())
                .all(|record| Arc::ptr_eq(&record.occurrences[0], &last(&plan).r#ref));
            if found.records.len() != *want || checked.is_err() || !sites_last {
                wrong.push(format!(
                    "{name}: {} records, check {checked:?}",
                    found.records.len()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn r3_cites_a_strict_every_state_key_of_the_distinct_input() {
    for (name, body, want) in CASES.iter().filter(|(_, _, want)| *want == 1) {
        let roots = roots(name, body);
        let plan = roots.plan(forge::PRESERVE);
        let found = rewrite_project_sql_plan(&roots.ast, &plan, ProjectSQLRewriteRuleSet::V1);
        assert_eq!(found.records.len(), *want, "{name}");
        let record = &found.records[0];
        let distinct = last(&plan);
        let [Evidence::Key(cited, position, key)] = record.evidence.as_slice() else {
            panic!("{name}: one key evidence")
        };
        assert!(Arc::ptr_eq(cited, &distinct.r#ref), "{name}");
        let input = distinct_input(&plan, distinct).expect("the DISTINCT's input");
        assert!(Arc::ptr_eq(&input.keys[*position], key), "{name}");
        assert_eq!(
            (key.provenance, key.strength),
            (M::EveryState, ProjectRowUniquenessStrength::Strict),
            "{name}"
        );
        // The DISTINCT compares every field of its input, in order.
        assert_eq!(input.fields.len(), distinct.fields.len(), "{name}");
        // Never the key the DISTINCT gives: its own output keys are not its input's.
        for own in own_keys(&plan, distinct) {
            assert!(!input.keys.iter().any(|k| Arc::ptr_eq(k, &own)), "{name}");
        }
    }
}

#[test]
fn a_valid_key_cannot_authorize_skipping_a_fallible_projection() {
    let roots = roots(
        "fallible_limit",
        "from by_v\nselect distinct:\n    v\n    y = 1 % v\norder by v\nlimit 1",
    );
    let plan = roots.plan(forge::PRESERVE);
    let site = last(&plan);
    let input = distinct_input(&plan, site).unwrap();
    let (position, key) = input
        .keys
        .iter()
        .enumerate()
        .find(|(_, key)| distinct_key(input, site, key))
        .expect("the GROUP BY key is still unique");
    let forged = r3(
        vec![site.r#ref.clone()],
        vec![Evidence::Key(site.r#ref.clone(), position, key.clone())],
    );
    assert_eq!(
        check_project_sql_rewrite(&roots.ast, &plan, &rewrite(vec![forged])),
        Err(No::Premise)
    );
}

#[test]
fn the_check_refuses_every_mutated_r3_certificate() {
    let ast_of = |roots: &forge::Roots| roots.ast.clone();
    // F2's case holds two DISTINCTs: `ids` over a declared key, then the query's over its lift.
    let lifted = roots("mutants_lifted", "from ids\nselect distinct:\n    id");
    let ast = ast_of(&lifted);
    let plan = lifted.plan(forge::PRESERVE);
    let other = lifted.plan(forge::PRESERVE);
    let found = rewrite_project_sql_plan(&ast, &plan, ProjectSQLRewriteRuleSet::V1);
    let good = (*found.records[0]).clone();
    assert_eq!(
        check_project_sql_rewrite(&ast, &plan, &rewrite(vec![good.clone()])),
        Ok(())
    );
    let [inner, outer] = plan.distincts.as_slice() else {
        panic!("two DISTINCTs")
    };
    let inner_input = distinct_input(&plan, inner).expect("input");
    let declared = (inner_input
        .keys
        .iter()
        .position(|k| k.provenance == M::Declared))
    .expect("the declared key of `ids`' input");
    let outer_input = distinct_input(&plan, outer).expect("input");
    let own = own_keys(&plan, outer);
    let unknown_roots = roots(
        "mutants_unknown",
        "from matched\nselect distinct:\n    id\n    n",
    );
    let unknown_plan = unknown_roots.plan(forge::PRESERVE);
    let unknown_distinct = last(&unknown_plan);
    let unknown_input = distinct_input(&unknown_plan, unknown_distinct).expect("input");
    let unknown = (unknown_input
        .keys
        .iter()
        .position(|k| k.provenance == M::Unknown))
    .expect("the unknown key of `matched`");
    assert_eq!(
        check_project_sql_rewrite(
            &unknown_roots.ast,
            &unknown_plan,
            &rewrite(vec![r3(
                vec![unknown_distinct.r#ref.clone()],
                vec![Evidence::Key(
                    unknown_distinct.r#ref.clone(),
                    unknown,
                    unknown_input.keys[unknown].clone()
                )],
            )])
        ),
        Err(No::Provenance),
        "an unknown marker"
    );
    let mutate = |change: &dyn Fn(&mut ProjectSQLRewriteRecord)| {
        let mut record = good.clone();
        change(&mut record);
        check_project_sql_rewrite(&ast, &plan, &rewrite(vec![record]))
    };
    let key = |r: &Arc<_>, position: usize, key: &Arc<ProjectIROutputCandidateKey>| {
        Evidence::Key(Arc::clone(r), position, key.clone())
    };
    let cases: Vec<(&str, Result<(), No>, No)> = vec![
        (
            "a declared marker",
            mutate(&|c| {
                c.occurrences[0] = inner.r#ref.clone();
                c.evidence[0] = key(&inner.r#ref, declared, &inner_input.keys[declared]);
            }),
            No::Provenance,
        ),
        (
            "the removed DISTINCT's own key",
            mutate(&|c| c.evidence[0] = key(&outer.r#ref, 0, &own[0])),
            No::Foreign,
        ),
        (
            "another DISTINCT's input key",
            mutate(&|c| c.evidence[0] = key(&outer.r#ref, declared, &inner_input.keys[declared])),
            No::Foreign,
        ),
        (
            "a key at another position",
            mutate(&|c| {
                c.evidence[0] = key(&outer.r#ref, outer_input.keys.len(), &outer_input.keys[0])
            }),
            No::Foreign,
        ),
        (
            "a foreign DISTINCT",
            mutate(&|c| {
                let foreign = &last(&other).r#ref;
                c.evidence[0] = key(
                    foreign,
                    0,
                    &distinct_input(&other, last(&other)).unwrap().keys[0],
                );
            }),
            No::Foreign,
        ),
        (
            "a key cited for another site",
            mutate(&|c| {
                c.occurrences[0] = inner.r#ref.clone();
            }),
            No::Premise,
        ),
        ("no evidence", mutate(&|c| c.evidence.clear()), No::Premise),
        (
            "two evidences",
            mutate(&|c| c.evidence.push(c.evidence[0].clone())),
            No::Premise,
        ),
        (
            "a site that is no DISTINCT",
            mutate(&|c| c.occurrences[0] = plan.expressions[0].r#ref().clone()),
            No::Premise,
        ),
        (
            "another rule",
            mutate(&|c| c.rule = ProjectSQLRewriteRule::R1),
            No::Premise,
        ),
        (
            "one site twice",
            {
                let twice = rewrite(vec![good.clone(), good.clone()]);
                check_project_sql_rewrite(&ast, &plan, &twice)
            },
            No::Occurrence,
        ),
    ];
    let wrong: Vec<_> = (cases.iter())
        .filter(|(_, found, want)| *found != Err(*want))
        .map(|(name, found, want)| format!("{name}: {found:?}, want {want:?}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_key_over_a_field_the_distinct_does_not_compare_is_refused() {
    let roots = roots("coverage", "from by_v\nselect distinct:\n    v\n    n");
    let plan = roots.plan(forge::PRESERVE);
    let distinct = last(&plan);
    let input = distinct_input(&plan, distinct).expect("input");
    let key = &input.keys[0];
    assert!(distinct_key(input, distinct, key));
    // The same key over a field past the two that the DISTINCT compares.
    let mut far = (*key.determinants[0].members[0]).clone();
    far.field_position = 2;
    let uncovered = ProjectIROutputCandidateKey {
        relied: Default::default(),
        output: key.output.clone(),
        determinants: vec![ProjectIROutputValueClass::new(
            &key.output,
            vec![Arc::new(far)],
        )],
        strength: key.strength,
        supports: key.supports.clone(),
        alternative: key.alternative,
        provenance: key.provenance,
    };
    assert!(!distinct_key(input, distinct, &uncovered));
    let lax = ProjectIROutputCandidateKey {
        relied: Default::default(),
        output: key.output.clone(),
        determinants: key.determinants.clone(),
        strength: ProjectRowUniquenessStrength::Lax,
        supports: key.supports.clone(),
        alternative: key.alternative,
        provenance: key.provenance,
    };
    assert!(
        !distinct_key(input, distinct, &lax),
        "a key with NULLs distinct"
    );
}

#[test]
fn the_observation_records_r3_key_evidence() {
    let roots = roots("observed", "from by_v\nselect distinct:\n    v\n    n");
    let ast = &roots.ast;
    let built = roots.build(forge::PRESERVE).expect("plan");
    let verification = roots.verify(&built, forge::PRESERVE).expect("verification");
    let Plan::ProjectSQLPlan(plan) = &verification.plan else {
        panic!("plan unavailable")
    };
    let found = rewrite_project_sql_plan(ast, plan, ProjectSQLRewriteRuleSet::V1);
    let observed = build_project_sql_plan_rewrite_portable(ast, &verification, &found)
        .expect("the rewritten observation");
    let document = &observed.document;
    assert_eq!(
        evaluate_project_sql_plan_document(document).status,
        Status::Ok
    );
    let kinds: Vec<_> = (document.records.iter())
        .filter_map(|r| (r.kind.as_str()).filter(|kind| kind.starts_with("project_sql_rewrite")))
        .collect();
    assert_eq!(
        kinds,
        [
            "project_sql_rewrite",
            "project_sql_rewrite_record",
            "project_sql_rewrite_key_evidence"
        ]
    );
    // A key evidence whose DISTINCT field cites another kind is refused at the boundary.
    let good = (*found.records[0]).clone();
    let Evidence::Key(_, position, key) = &good.evidence[0] else {
        panic!("a key evidence")
    };
    let mut wrong = good.clone();
    wrong.evidence[0] = Evidence::Key(plan.expressions[0].r#ref().clone(), *position, key.clone());
    let context = Arc::new(_Context {
        verification: verification.clone(),
        report: observed.context.report.clone(),
        source_map: observed.context.source_map.clone(),
        assessment: None,
        rewrite: Some(Arc::new(rewrite(vec![wrong]))),
    });
    let document = _encode_context(ast, &context).expect("encoded").0;
    assert_eq!(
        evaluate_project_sql_plan_document(&document).status,
        Status::InvalidRelation
    );
}
