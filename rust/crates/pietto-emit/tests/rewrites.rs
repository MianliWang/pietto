//! Phase88 88A (D21, J1, J3): with a rewrite rule set the default emission runs first and its
//! document is the outcome unless it is VERIFIED; v1 registers no rule yet, so a VERIFIED
//! statement keeps its default artifact; a rewritten statement past a contract limit keeps the
//! default document; any other refusal of a rewritten statement is an internal error.
//! `--rewrite-rules v1` drives that path on PostgreSQL.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionOutcome, realize_project_sql, realize_project_sql_rewritten, rewritten_or_default,
};
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, _prepare_emission_context, run_project_emit_sql, serialize_emission,
};
use pietto_emit::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, Preparation, PreparedEmission, prepare_project_sql_emission,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRuleSet;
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
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rewrites_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    for (file, text) in [
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", SOURCE),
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

fn rewriter_calls() -> usize {
    (pietto_plan::forge_counters::calls())
        .get("project_sql_plan_rewrites.rewrite_project_sql_plan")
        .copied()
        .unwrap_or(0)
}

#[test]
fn the_default_emission_runs_first_and_keeps_its_document() {
    // Under a 64-byte SQL limit the default is BLOCKED (PIE-B1007 `sql_byte_limit`); bind-safe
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
            let rewritten =
                realize_project_sql_rewritten(&context.ast, &request, ProjectSQLRewriteRuleSet::V1);
            // Only a statement whose default emission is VERIFIED reaches the rewriter.
            let verified = default.status == "VERIFIED";
            assert_eq!(
                rewriter_calls() - before,
                usize::from(verified),
                "{name} {policy:?}"
            );
            assert_eq!(
                document(&rewritten),
                document(&default),
                "{name} {policy:?}"
            );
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
                blocker("PIE-B1004 parameter_protocol_declaration_missing")
            ),
            ("tight", true, blocker("PIE-B1007 sql_byte_limit")),
            (
                "tight",
                false,
                blocker("PIE-B1004 parameter_protocol_declaration_missing")
            ),
        ]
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
    assert!(refused("PIE-B1008", "plan_ast_correspondence", "BLOCKED"));
    assert!(refused("PIE-B1003", "order", "BLOCKED"));
    assert!(refused("PIE-B1007", "sql_byte_limit", "INPUT_REJECTED"));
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
                let before = rewriter_calls();
                let result = run_project_emit_sql(&arguments).expect("no raised error");
                let calls = rewriter_calls() - before;
                (result.exit_code, result.stdout.clone(), calls)
            };
            let (off, v1) = (run("off", "json"), run("v1", "json"));
            assert_eq!(off.2, 0, "the rewriter ran with the option off");
            // The same document, whatever the default's outcome (JSON has no echo).
            assert_eq!((v1.0, &v1.1), (off.0, &off.1), "{name} {policy}");
            seen.push((name, policy, off.0, v1.2));
            // The text echo follows the default's outcome; only VERIFIED prints it.
            let (text_off, text_v1) = (run("off", "text"), run("v1", "text"));
            let echoed = String::from_utf8(text_v1.1).expect("UTF-8");
            assert_eq!(
                echoed.contains("rewrite_rules: v1\n"),
                off.0 == 0,
                "{name} {policy}"
            );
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
