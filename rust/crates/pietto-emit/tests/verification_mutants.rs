//! The row verifiers' False branch against the oracle (queue Q9): for the first case of every
//! corpus `project/<group>` (both families), every VERIFIED row or JOIN emission of every owner,
//! `verify_row_bytes` of the rendered SQL and of one-byte mutants, and
//! `verify_row_generated_requirements` of the generated denominator and of one-item mutants
//! (dropped, duplicated, swapped with the next). Fixture: `tools/emit3/dump_verification_mutants.py`
//! (oracle 191f0eed), which also holds the mutant positions this file rebuilds.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::GeneratedRequirement;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_rendering::RenderedSQL;
use pietto_emit::_project::project_sql_emission_verification::{
    verify_row_bytes, verify_row_generated_requirements,
};
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(pairs) if pairs.iter().any(|(key, _)| *key == Key::Str(PyStr::from(name))))
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> usize {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn bools(value: &Value) -> Vec<bool> {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
        .iter()
        .map(|item| matches!(item, Value::Bool(true)))
        .collect()
}

/// At most `count` evenly spaced positions in `0..length` (the dump's `positions`).
fn positions(length: usize, count: usize) -> Vec<usize> {
    let step = (length / count).max(1);
    (0..length).step_by(step).take(count).collect()
}

fn byte_mutants(sql: &[u8]) -> Vec<Vec<u8>> {
    let mut mutants: Vec<Vec<u8>> = positions(sql.len(), 16)
        .into_iter()
        .map(|p| {
            let mut mutant = sql.to_vec();
            mutant[p] ^= 1;
            mutant
        })
        .collect();
    for p in positions(sql.len(), 4) {
        let mut mutant = sql.to_vec();
        mutant.remove(p);
        mutants.push(mutant);
    }
    mutants
}

/// The same requirement object again (Python keeps one object twice).
fn again(item: &GeneratedRequirement) -> GeneratedRequirement {
    GeneratedRequirement {
        kind: item.kind.clone(),
        subject: item.subject.clone(),
        rule: item.rule.clone(),
        premises: item.premises.clone(),
        evidence: item.evidence.clone(),
    }
}

fn generated_mutants(items: &[GeneratedRequirement]) -> Vec<Vec<GeneratedRequirement>> {
    let copy = |range: &[GeneratedRequirement]| range.iter().map(again).collect::<Vec<_>>();
    let at = positions(items.len(), 6);
    let mut mutants = Vec::new();
    for &i in &at {
        let mut mutant = copy(&items[..i]);
        mutant.extend(copy(&items[i + 1..]));
        mutants.push(mutant);
    }
    for &i in &at {
        let mut mutant = copy(&items[..=i]);
        mutant.extend(copy(&items[i..]));
        mutants.push(mutant);
    }
    for &i in at.iter().filter(|&&i| i + 1 < items.len()) {
        let mut mutant = copy(items);
        mutant.swap(i, i + 1);
        mutants.push(mutant);
    }
    mutants
}

#[test]
fn row_verifiers_refuse_the_oracle_mutants() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verification_mutants.jsonl");
    let data = std::fs::read_to_string(&path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verification_mutants");
    let _ = std::fs::remove_dir_all(&base);
    let (mut artifacts, mut verdicts, mut failures) = (0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if has(&record, "role") {
            continue;
        }
        let project = s(get(&record, "project"));
        let root = base.join(number.to_string());
        let Value::Object(files) = get(&record, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let family = s(get(&record, "family"));
        let policy = match s(get(&record, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            failures.push(format!("{project}: no emission context"));
            continue;
        };
        let Value::Array(expected) = get(&record, "artifacts") else {
            panic!("artifacts")
        };
        for item in expected {
            artifacts += 1;
            let owner = int(get(item, "owner"));
            let outcome = _emit_owner(&context, &context.owners[owner], &family, policy, false);
            let Outcome::EmissionOutcome(outcome) = outcome else {
                failures.push(format!("{project} owner {owner}: not an emission outcome"));
                continue;
            };
            let Some(base) = outcome.artifact.as_ref().and_then(|a| a.base()) else {
                failures.push(format!("{project} owner {owner}: {}", outcome.status));
                continue;
            };
            assert!(matches!(base.ast, Q::SQLRowQuery(_) | Q::SQLJoinQuery(_)));
            let ast = &*base.arena;
            let rendered = &base.rendered;
            let mut found = vec![verify_row_bytes(ast, &base.ast, rendered).expect("verdict")];
            for sql in byte_mutants(&rendered.sql) {
                let mutant = RenderedSQL {
                    ast: base.ast.clone(),
                    sql,
                    events: rendered.events.clone(),
                    expression_ranges: rendered.expression_ranges.clone(),
                };
                found.push(verify_row_bytes(ast, &base.ast, &mutant).expect("verdict"));
            }
            let want = bools(get(item, "bytes"));
            if found != want {
                failures.push(format!(
                    "{project} owner {owner} bytes:\n  want {want:?}\n  got  {found:?}"
                ));
            }
            verdicts += found.len();
            let generated = &base.generated_requirements;
            let request = Arc::clone(&base.request);
            let mut found = Vec::new();
            for items in std::iter::once(generated.iter().map(again).collect())
                .chain(generated_mutants(generated))
            {
                let verdict = verify_row_generated_requirements(ast, &request, &base.ast, &items);
                found.push(verdict.unwrap_or(false));
            }
            let want = bools(get(item, "requirements"));
            if found != want {
                failures.push(format!(
                    "{project} owner {owner} requirements:\n  want {want:?}\n  got  {found:?}"
                ));
            }
            verdicts += found.len();
        }
    }
    eprintln!(
        "verification_mutants: {artifacts} artifacts, {verdicts} verdicts, {} different",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Phase88 88A (J3): the emission verifier's rewritten-site role over the rows with
/// `"role": "rewritten_site"` (kept by hand): the owner's statement emitted again from its
/// request carrying each rewrite of `cases`: no records, and R1's own certificates (its form at
/// both sites) verify; every forged record is refused by the role.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn rewritten_site_role_admits_r1_and_refuses_every_forged_record() {
    use pietto_emit::_project::project_sql_emission::_realize_prepared_sql;
    use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
    use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pietto_plan::_project::project_sql_plan_rewrites::{
        ProjectSQLRewrite, ProjectSQLRewriteEvidence as Evidence, ProjectSQLRewriteRecord,
        ProjectSQLRewriteRule as Rule, ProjectSQLRewriteRuleSet, rewrite_project_sql_plan,
    };
    use pietto_project_core::_project::project_ir_properties::ProjectIREffectCatalogOperation;
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verification_mutants.jsonl");
    let data = std::fs::read_to_string(&path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verification_mutants_rewritten");
    let _ = std::fs::remove_dir_all(&base);
    let mut rows = 0;
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if !has(&record, "role") || s(get(&record, "role")) != "rewritten_site" {
            continue;
        }
        rows += 1;
        let root = base.join(number.to_string());
        let Value::Object(files) = get(&record, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let policy = match s(get(&record, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let context = _prepare_emission_context(&root, &"contract.json".into())
            .unwrap_or_else(|_| panic!("no emission context"));
        let owner = (context.owners.iter())
            .find(|owner| owner.identity.declared_name == s(get(&record, "owner")).as_str())
            .expect("owner");
        let emit = || match _emit_owner(&context, owner, &s(get(&record, "family")), policy, false)
        {
            Outcome::EmissionOutcome(outcome) => outcome,
            _ => panic!("not an emission outcome"),
        };
        let (outcome, foreign) = (emit(), emit());
        let artifact = outcome
            .artifact
            .as_ref()
            .and_then(|a| a.base())
            .expect("VERIFIED");
        let plan = artifact.request.plan().expect("plan");
        let foreign_plan = (foreign.artifact.as_ref().and_then(|a| a.base()))
            .expect("VERIFIED")
            .request
            .plan()
            .expect("plan");
        let membership = |plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan| {
            (plan.expressions.iter())
                .find_map(|e| match e {
                    E::ProjectSQLRelationMembership(m) => {
                        Some((e.r#ref().clone(), m.value.clone()))
                    }
                    _ => None,
                })
                .expect("a membership")
        };
        let (site, value) = membership(&plan);
        let record_at = |rule: Rule, occurrences: Vec<Arc<ProjectSQLPlanRef>>, evidence| {
            ProjectSQLRewriteRecord {
                rule,
                rule_set: ProjectSQLRewriteRuleSet::V1,
                occurrences,
                evidence,
            }
        };
        let cases: Vec<Vec<ProjectSQLRewriteRecord>> = vec![
            vec![],
            (rewrite_project_sql_plan(&context.ast, &plan, ProjectSQLRewriteRuleSet::V1).records)
                .iter()
                .map(|record| (**record).clone())
                .collect(),
            vec![record_at(
                Rule::R1,
                vec![site.clone(), value.clone()],
                vec![
                    Evidence::Plan(plan.filters[0].r#ref.clone()),
                    Evidence::Effect(value.clone(), ProjectIREffectCatalogOperation::FieldRead),
                ],
            )],
            vec![record_at(
                Rule::R3,
                vec![plan.distincts[0].r#ref.clone()],
                vec![],
            )],
            vec![record_at(
                Rule::R1,
                vec![membership(&foreign_plan).0],
                vec![],
            )],
            vec![record_at(Rule::R1, vec![], vec![])],
        ];
        let Value::Array(names) = get(&record, "cases") else {
            panic!("cases")
        };
        assert_eq!(names.len(), cases.len(), "one name per forged rewrite");
        let mut found = Vec::new();
        for records in cases {
            let request = Arc::new(PreparedEmission {
                rewrite: Some(Arc::new(ProjectSQLRewrite {
                    rule_set: ProjectSQLRewriteRuleSet::V1,
                    records: records.into_iter().map(Arc::new).collect(),
                })),
                ..(*artifact.request).clone()
            });
            // The rewritten statement's emission: the request's records reach its verifiers.
            let outcome = _realize_prepared_sql(&context.ast, &request);
            let refused: Vec<_> = (outcome.blockers.iter())
                .map(|b| (b.code.as_str(), b.detail.as_str()))
                .collect();
            let verified = outcome.status == "VERIFIED";
            assert!(
                verified || refused == [("PIE-B1008", "rewritten_site_correspondence")],
                "{refused:?}"
            );
            found.push(verified);
        }
        assert_eq!(
            found,
            bools(get(&record, "verified")),
            "{}",
            s(get(&record, "project"))
        );
    }
    assert_eq!(rows, 1, "the rewritten-site rows");
}
