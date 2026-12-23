//! Phase88 88A (D21, J1, J3): with a rewrite rule set the default emission runs first and its
//! document is the outcome unless it is VERIFIED; then v1's R1 rewrites each proven site
//! (Phase88 S4); a rewritten statement past a contract limit keeps the default document; any
//! other refusal of a rewritten statement is an internal error. `--rewrite-rules v1` drives that
//! path on PostgreSQL.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionOutcome, realize_project_sql, realize_project_sql_rewritten, rewritten_or_default,
};
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, _emit_owner_at, _prepare_emission_context, run_project_emit_sql,
    serialize_emission,
};
use pietto_emit::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, Preparation, PreparedEmission, prepare_project_sql_emission,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_rewrites::{
    ProjectSQLRewrite, ProjectSQLRewriteRuleSet, check_project_sql_rewrite,
    rewrite_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pyvalue::PyStr;

pub const SOURCE: &str = "shape Row:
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
    where id > 0 and v not in r and 5 not in r
    select distinct:
        id
";

/// A PostgreSQL 18.6 contract for `SOURCE`; `environment` adds statement premises.
pub fn contract(environment: &str) -> String {
    let field = |name: &str, ordinal: u8, nullable: bool| {
        format!(
            "{{\"column\":\"{name}\",\"name\":\"{name}\",\"ordinal\":{ordinal},\"representation\":{{\"domain\":{{\"kind\":\"int_range\",\"max\":\"5\",\"min\":\"0\"}},\"nullable\":{nullable},\"storage\":{{\"kind\":\"pg_int4\"}}}}}}"
        )
    };
    let source = |name: &str| {
        format!(
            "{{\"fields\":[{},{}],\"premises\":[{{\"key\":\"row_domain_matches\",\"scope\":\"source\",\"value\":true}},{{\"key\":\"read_only_object\",\"scope\":\"source\",\"value\":true}}],\"relation\":{{\"name\":\"{name}\",\"namespace\":\"public\"}},\"scan\":\"relation_rows\",\"selector\":{{\"kind\":\"source\",\"module\":\"main.pietto\",\"name\":\"{name}\"}}}}",
            field("id", 0, false),
            field("v", 1, true)
        )
    };
    format!(
        "{{\"environment\":[{{\"key\":\"client_encoding\",\"scope\":\"statement\",\"value\":\"UTF8\"}},{{\"key\":\"operator_environment\",\"scope\":\"statement\",\"value\":\"builtin_only\"}},{{\"key\":\"identifier_case\",\"scope\":\"statement\",\"value\":\"quoted_exact\"}}{environment}],\"format\":\"pietto.emission-contract.v1\",\"sources\":[{},{}],\"target\":{{\"family\":\"postgres\",\"release\":\"18.6\"}}}}",
        source("rows"),
        source("others")
    )
}

/// A new project directory of `SOURCE` under `contract`.
pub fn project(name: &str, contract: &str) -> PathBuf {
    project_of(name, SOURCE, contract)
}

/// A new project directory of `source` under `contract`.
pub fn project_of(name: &str, source: &str, contract: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rewrites_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    for (file, text) in [
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", source),
        ("contract.json", contract),
    ] {
        std::fs::write(root.join(file), text).expect("file");
    }
    root
}

/// The emission context of `SOURCE` under `contract` in a new project directory.
pub fn context(name: &str, contract: &str) -> Arc<_EmissionContext> {
    _prepare_emission_context(&project(name, contract), &"contract.json".into())
        .unwrap_or_else(|_| panic!("context"))
}

/// The prepared emission request of the owner `result`, as `_emit_owner` prepares it.
pub fn prepared(
    context: &_EmissionContext,
    policy: ProjectSQLLiteralPolicy,
) -> Arc<PreparedEmission> {
    let ast = &context.ast;
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let plan = build_project_sql_plan(ast, &context.completed, &context.bundle, owner, policy)
        .unwrap_or_else(|raised| panic!("{}", raised.message));
    let checked = verify_project_sql_plan(
        ast,
        &plan,
        &context.completed,
        &context.bundle,
        owner,
        policy,
        None,
    )
    .unwrap_or_else(|raised| panic!("{}", raised.message));
    match prepare_project_sql_emission(ast, &checked, &context.contract_bytes, None, None, false) {
        Preparation::Prepared(request) => request,
        Preparation::Failure(_) => panic!("not prepared"),
    }
}

fn document(outcome: &Arc<EmissionOutcome>) -> Vec<u8> {
    serialize_emission(&Outcome::EmissionOutcome(outcome.clone()))
}

/// R1's form of `SOURCE`'s `v not in r` (Phase88 S4); JSON escapes its quotes.
const R1_FORM: &str = r#"(NOT EXISTS (SELECT 1 FROM "p0" AS "e0" WHERE "e0"."c0" = "s1"."v") AND NOT EXISTS (SELECT 1 FROM "p0" AS "e0" WHERE "e0"."c0" IS NULL) AND ("s1"."v" IS NOT NULL OR NOT EXISTS (SELECT 1 FROM "p0" AS "e0")))"#;

fn rewriter_calls() -> usize {
    (pietto_plan::forge_counters::calls())
        .get("project_sql_plan_rewrites.rewrite_project_sql_plan")
        .copied()
        .unwrap_or(0)
}

#[test]
fn the_default_emission_runs_first_and_keeps_its_document() {
    // Under a 64-byte SQL limit the default is BLOCKED (PIE-B1007 `sql_byte_limit_exceeded`); bind-safe
    // literals without a `parameter_protocol` premise are BLOCKED too (PIE-B1004).
    let tight =
        ",{\"key\":\"resource_limits\",\"scope\":\"statement\",\"value\":{\"sql_bytes\":64}}";
    let mut seen = Vec::new();
    for (name, environment) in [("open", ""), ("tight", tight)] {
        let context = context(name, &contract(environment));
        for policy in [
            ProjectSQLLiteralPolicy::PreserveLiterals,
            ProjectSQLLiteralPolicy::BindSafeLiterals,
        ] {
            let request = prepared(&context, policy);
            let before = rewriter_calls();
            let default = realize_project_sql(&context.ast, &request);
            assert_eq!(
                rewriter_calls(),
                before,
                "the rewriter ran with the option off"
            );
            let rewritten = realize_project_sql_rewritten(
                &context.ast,
                &request,
                default.clone(),
                ProjectSQLRewriteRuleSet::V1,
            );
            // Only a statement whose default emission is VERIFIED reaches the rewriter.
            let verified = default.status == "VERIFIED";
            assert_eq!(
                rewriter_calls() - before,
                usize::from(verified),
                "{name} {policy:?}"
            );
            if verified {
                // R1 rewrites both sites (Phase88 S4); only `sql` and `ranges` differ.
                let text = String::from_utf8(document(&rewritten)).expect("UTF-8");
                let form = R1_FORM.replace('"', "\\\"");
                assert!(
                    rewritten.status == "VERIFIED" && text.contains(&form),
                    "{text}"
                );
                assert_ne!(document(&rewritten), document(&default));
            } else {
                assert_eq!(
                    document(&rewritten),
                    document(&default),
                    "{name} {policy:?}"
                );
            }
            let refused: Vec<_> = (rewritten.blockers.iter())
                .map(|b| format!("{} {}", b.code, b.detail))
                .collect();
            seen.push((
                name,
                policy == ProjectSQLLiteralPolicy::PreserveLiterals,
                refused,
            ));
        }
    }
    let blocker = |text: &str| vec![text.to_owned()];
    assert_eq!(
        seen,
        [
            ("open", true, vec![]),
            (
                "open",
                false,
                blocker("PIE-B1004 parameter_protocol_premise_missing")
            ),
            ("tight", true, blocker("PIE-B1007 sql_byte_limit_exceeded")),
            (
                "tight",
                false,
                blocker("PIE-B1004 parameter_protocol_premise_missing")
            ),
        ]
    );
}

#[test]
#[should_panic(expected = "rewrite certificate refused (Premise)")]
fn the_emitter_rejects_a_forged_certificate_before_rendering() {
    use pietto_ast::ast_nodes::Ast;
    use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
    fn forge(
        ast: &Ast,
        plan: &ProjectSQLPlan,
        rules: ProjectSQLRewriteRuleSet,
    ) -> Arc<ProjectSQLRewrite> {
        let mut rewrite = rewrite_project_sql_plan(ast, plan, rules);
        let record = &mut Arc::get_mut(&mut rewrite).unwrap().records[0];
        Arc::get_mut(record).unwrap().evidence.swap(0, 1);
        rewrite
    }
    let context = context("forged", &contract(""));
    let request = prepared(&context, ProjectSQLLiteralPolicy::PreserveLiterals);
    let default = realize_project_sql(&context.ast, &request);
    let _patch = pietto_emit::_project::forge_hooks::patch(
        "emission.rewrite_project_sql_plan",
        forge as fn(&Ast, &ProjectSQLPlan, ProjectSQLRewriteRuleSet) -> Arc<ProjectSQLRewrite>,
    );
    realize_project_sql_rewritten(
        &context.ast,
        &request,
        default,
        ProjectSQLRewriteRuleSet::V1,
    );
}

#[test]
fn a_rewritten_statement_past_a_limit_keeps_the_default() {
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let open = context("limit_open", &contract(""));
    let request = prepared(&open, policy);
    let default = realize_project_sql(&open.ast, &request);
    let verified = realize_project_sql(&open.ast, &request);
    let tight =
        ",{\"key\":\"resource_limits\",\"scope\":\"statement\",\"value\":{\"sql_bytes\":64}}";
    let closed = context("limit_closed", &contract(tight));
    let over = realize_project_sql(&closed.ast, &prepared(&closed, policy));
    assert_eq!(over.status, "BLOCKED");
    assert!(Arc::ptr_eq(
        &rewritten_or_default(default.clone(), &over),
        &default
    ));
    let kept = rewritten_or_default(default.clone(), &verified);
    assert_eq!(
        (kept.status.as_str(), kept.family.as_deref()),
        ("VERIFIED", Some("postgres"))
    );
    assert_eq!(document(&kept), document(&default));
    // Any other refusal is an internal error with nothing emitted.
    let refused = |code: &str, detail: &str, status: &str| {
        let outcome = EmissionOutcome::failure(
            status,
            vec![],
            vec![Arc::new(Blocker::new(
                code,
                detail,
                BlockerSubject::Other,
                None,
            ))],
            vec![],
            None,
        );
        let default = default.clone();
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rewritten_or_default(default, &outcome)
        }))
        .is_err()
    };
    assert!(refused(
        "PIE-B1008",
        "internal_plan_ast_correspondence",
        "BLOCKED"
    ));
    assert!(refused("PIE-B1003", "order_by_evidence_missing", "BLOCKED"));
    assert!(refused(
        "PIE-B1007",
        "sql_byte_limit_exceeded",
        "INPUT_REJECTED"
    ));
    let empty = EmissionOutcome::failure("BLOCKED", vec![], vec![], vec![], None);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rewritten_or_default(default.clone(), &empty)
        }))
        .is_err()
    );
}

#[test]
fn the_option_runs_the_rewriter_only_after_a_verified_postgresql_default() {
    let tight =
        ",{\"key\":\"resource_limits\",\"scope\":\"statement\",\"value\":{\"sql_bytes\":64}}";
    let mut seen = Vec::new();
    for (name, environment) in [("cli_open", ""), ("cli_tight", tight)] {
        let root = project(name, &contract(environment));
        for policy in ["preserve", "bind-safe"] {
            let run = |rules: &str, format: &str| {
                let arguments: Vec<PyStr> = [
                    &format!("--project={}", root.display()),
                    "--module=main.pietto",
                    "--kind=query",
                    "--name=result",
                    "--dialect=postgres",
                    "--emission-contract=contract.json",
                    &format!("--literal-policy={policy}"),
                    &format!("--rewrite-rules={rules}"),
                    &format!("--format={format}"),
                ]
                .into_iter()
                .map(PyStr::from)
                .collect();
                let effects = || {
                    pietto_semantic::forge_counters::calls()
                        .get("project_ir_properties.effect_catalog_v1")
                        .copied()
                        .unwrap_or(0)
                };
                let initial = effects();
                let before = rewriter_calls();
                let result = run_project_emit_sql(&arguments).expect("no raised error");
                let calls = rewriter_calls() - before;
                assert_eq!(effects() > initial, calls > 0, "{name} {policy} {rules}");
                (result.exit_code, result.stdout.clone(), calls)
            };
            let (off, v1) = (run("off", "json"), run("v1", "json"));
            assert_eq!(off.2, 0, "the rewriter ran with the option off");
            let json_form = R1_FORM.replace('"', "\\\"");
            let rewritten = |bytes: &[u8]| String::from_utf8_lossy(bytes).contains(&json_form);
            // The default's document unless the default is VERIFIED, when R1 rewrites both
            // sites (JSON has no echo).
            if off.0 == 0 {
                assert!(
                    v1.0 == 0 && rewritten(&v1.1) && !rewritten(&off.1),
                    "{name} {policy}"
                );
            } else {
                assert_eq!((v1.0, &v1.1), (off.0, &off.1), "{name} {policy}");
            }
            seen.push((name, policy, off.0, v1.2));
            // The text echo follows the default's outcome; only VERIFIED prints it.
            let (text_off, text_v1) = (run("off", "text"), run("v1", "text"));
            let echoed = String::from_utf8(text_v1.1).expect("UTF-8");
            assert_eq!(
                echoed.contains("rewrite_rules: v1\n"),
                off.0 == 0,
                "{name} {policy}"
            );
            if off.0 == 0 {
                assert!(echoed.contains(R1_FORM), "{name} {policy}");
            } else {
                assert_eq!(
                    (
                        text_v1.0,
                        echoed.replacen("rewrite_rules: v1\n", "", 1).into_bytes()
                    ),
                    (text_off.0, text_off.1),
                    "{name} {policy}"
                );
            }
        }
    }
    assert_eq!(
        seen,
        [
            ("cli_open", "preserve", 0, 1),
            ("cli_open", "bind-safe", 1, 0),
            ("cli_tight", "preserve", 1, 0),
            ("cli_tight", "bind-safe", 1, 0),
        ]
    );
}

#[test]
fn the_recursion_limit_reads_the_default_alone_before_the_rewriter() {
    // p88-v3 V3-1: the default realization is measured alone; past the limit its recursion
    // document is the outcome and the rewriter never runs; within it, R1 rewrites.
    use pietto_emit::frames::{RECURSION_LIMIT, measure};
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let context = context("recursion", &contract(""));
    let request = prepared(&context, policy);
    let (default, deepest) = measure(0, || realize_project_sql(&context.ast, &request));
    let (_, rewritten) = measure(0, || {
        realize_project_sql_rewritten(
            &context.ast,
            &request,
            default,
            ProjectSQLRewriteRuleSet::V1,
        )
    });
    // R1's form enters no frame of its own, so the rewritten realization is as deep.
    assert_eq!(rewritten, deepest);
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let run = |frames: i64, rules: &str| {
        let before = rewriter_calls();
        let outcome = _emit_owner_at(frames, &context, owner, "postgres", policy, rules, false);
        let text = String::from_utf8(serialize_emission(&outcome)).expect("UTF-8");
        (text, rewriter_calls() - before)
    };
    let over = RECURSION_LIMIT - deepest + 1;
    let (off, v1) = (run(over, "off"), run(over, "v1"));
    assert!(off.0.contains("PIE-S2006"), "{}", off.0);
    assert_eq!((v1, off.1), ((off.0.clone(), 0), 0));
    let (off, v1) = (run(over - 1, "off"), run(over - 1, "v1"));
    let form = R1_FORM.replace('"', "\\\"");
    assert!(
        off.0.contains("\"VERIFIED\"") && !off.0.contains(&form),
        "{}",
        off.0
    );
    assert!(v1.0.contains(&form) && v1.1 == 1, "{}", v1.0);
}

/// One statement with three R1 sites (one an inline literal, a placeholder under bind-safe
/// literals) and an R3 site over a GROUP BY's every-state key.
const SITES: &str = "shape Row:
    id: Int
    v: Int | None
source rows: Row = postgres.table(\"rows\")
source others: Row = postgres.table(\"others\")
table r:
    from others
    select:
        v
table by_v:
    from rows
    group by:
        v
    select:
        v
        n = count()
query result:
    from by_v
    where v not in r and 5 not in r and n not in r
    select distinct:
        v
        n
";

#[test]
fn rewritten_bytes_do_not_depend_on_the_order_of_the_sites() {
    // J4 (Phase88 S6): the rewriter's applications are bounded by the plan's site count (each
    // a membership or a DISTINCT of the plan, at most once), a counted law and never a time
    // limit; and the document is the same when the renderer and both emission verifiers read
    // the checked records in reversed order, as a reversed visit of the sites would give them.
    // Bind-safe literals need a parameter protocol to verify (PIE-B1004 otherwise).
    let protocol =
        ",{\"key\":\"parameter_protocol\",\"scope\":\"statement\",\"value\":\"postgres_extended\"}";
    let root = project_of("order", SITES, &contract(protocol));
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .unwrap_or_else(|_| panic!("context"));
    for (policy, applications) in [
        (ProjectSQLLiteralPolicy::PreserveLiterals, 4),
        (ProjectSQLLiteralPolicy::BindSafeLiterals, 3),
    ] {
        let request = prepared(&context, policy);
        let plan = request
            .plan()
            .unwrap_or_else(|raised| panic!("{}", raised.message));
        let found = rewrite_project_sql_plan(&context.ast, &plan, ProjectSQLRewriteRuleSet::V1);
        let sites = (plan.expressions.iter())
            .filter(|e| matches!(e, ProjectSQLExpression::ProjectSQLRelationMembership(_)))
            .count()
            + plan.distincts.len();
        assert_eq!(found.records.len(), applications, "{policy:?}");
        assert!(applications <= sites, "{policy:?}: {sites} sites");
        let reversed = Arc::new(ProjectSQLRewrite {
            rule_set: found.rule_set,
            records: found.records.iter().rev().cloned().collect(),
        });
        assert_eq!(
            check_project_sql_rewrite(&context.ast, &plan, &reversed),
            Ok(())
        );
        let default = realize_project_sql(&context.ast, &request);
        let forward = realize_project_sql_rewritten(
            &context.ast,
            &request,
            default.clone(),
            ProjectSQLRewriteRuleSet::V1,
        );
        let backward = rewritten_or_default(
            default.clone(),
            &realize_project_sql(
                &context.ast,
                &Arc::new(PreparedEmission {
                    rewrite: Some(reversed),
                    ..(*request).clone()
                }),
            ),
        );
        assert_eq!(forward.status, "VERIFIED", "{policy:?}");
        assert_ne!(document(&forward), document(&default), "{policy:?}");
        assert_eq!(document(&backward), document(&forward), "{policy:?}");
    }
}
