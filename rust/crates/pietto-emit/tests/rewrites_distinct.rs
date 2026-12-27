//! Phase88 88A R3 (J2, J3): with `--rewrite-rules v1` a PostgreSQL `select distinct` over input
//! that a key already makes distinct in every database state is a plain SELECT, and nothing
//! else moves: the JSON document differs from `off`'s only in its `sql` and that SQL's `ranges`;
//! a statement without such a site, or one the default blocks, keeps `off`'s bytes. The
//! emission verifier reads the records: R3's form verifies only where a checked record names
//! it, and a record the check refuses is PIE-B1008 `rewritten_site_correspondence`.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    _realize_prepared_sql, EmissionArtifactBase, EmissionOutcome,
};
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, _emit_owner_at, _prepare_emission_context, EMIT_OWNER_FRAMES,
    run_project_emit_sql,
};
use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
use pietto_emit::_project::project_sql_emission_rendering::RenderedSQL;
use pietto_emit::_project::project_sql_emission_verification::verify_row_bytes;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_rewrites::{
    ProjectSQLRewrite, ProjectSQLRewriteEvidence as Evidence, ProjectSQLRewriteRecord,
    ProjectSQLRewriteRule, ProjectSQLRewriteRuleSet, distinct_input, rewrite_project_sql_plan,
};
use pietto_plan::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage as Properties;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// R3's cases as queries of one project over `crate::rewrites::contract`'s two sources:
/// `others` with a declared key, `rows` without.
const SOURCE: &str = "shape Keyed:
    id: Int
    v: Int | None
    keyed_id = unique(id)
shape Row:
    id: Int
    v: Int | None
    id_key = unique(id)
source others: Keyed = postgres.table(\"others\")
source rows: Row = postgres.table(\"rows\")
table by_v:
    from rows
    group by:
        v
    select:
        v
        n = count()
table by_v2:
    from others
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
    from others
    group by:
        id
        v
    select:
        id
        v
        n = count()
table ids:
    from others
    select distinct:
        id
query left_nullable:
    from by_v
    let d = by_v2
    left join d on by_v.n == d.n
    select distinct:
        a = by_v.v
        b = d.v
query full_nullable:
    from by_v
    let d = by_v2
    full join d on by_v.n == d.n
    select distinct:
        a = by_v.v
        b = d.v
query grouped:
    from by_v
    select distinct:
        v
        n
query same_block:
    from rows
    group by:
        v
    select distinct:
        v
        n = count()
query ordered:
    from by_v
    select distinct:
        v
        n
    order by:
        v
    limit 3
query below:
    from distinct_v
    select distinct:
        v
query limit_one:
    from first
    select distinct:
        v
query limit_zero:
    from nothing
    select distinct:
        id
query lifted:
    from ids
    select distinct:
        id
query global:
    from total
    select distinct:
        n
query violated:
    from by_both
    select distinct:
        id
query hidden:
    from by_both
    select distinct:
        id
        v
query declared:
    from others
    select distinct:
        id
query dropped:
    from by_v
    select distinct:
        n
query own:
    from rows
    select distinct:
        id
        v
";

/// (query, R3 rewrites its final DISTINCT).
const CASES: &[(&str, bool)] = &[
    ("grouped", true),
    ("same_block", true),
    ("ordered", true),
    ("below", true),
    ("limit_one", true),
    ("limit_zero", true),
    ("lifted", true),
    ("left_nullable", false),
    ("full_nullable", false),
    ("global", false),
    ("violated", false),
    ("hidden", false),
    ("declared", false),
    ("dropped", false),
    ("own", false),
];

/// A new project directory of `SOURCE` under `contract`.
fn project(name: &str, contract: &str) -> PathBuf {
    crate::rewrites::project_of(&format!("distinct_{name}"), SOURCE, contract)
}

/// `pietto emit-sql` of query `name`: (exit code, stdout).
fn emit(
    root: &std::path::Path,
    name: &str,
    policy: &str,
    rules: &str,
    format: &str,
) -> (i64, String) {
    let arguments: Vec<PyStr> = [
        &format!("--project={}", root.display()),
        "--module=main.pietto",
        "--kind=query",
        &format!("--name={name}"),
        "--dialect=postgres",
        "--emission-contract=contract.json",
        &format!("--literal-policy={policy}"),
        &format!("--rewrite-rules={rules}"),
        &format!("--format={format}"),
    ]
    .into_iter()
    .map(PyStr::from)
    .collect();
    let result = run_project_emit_sql(&arguments).expect("no raised error");
    let stdout = String::from_utf8(result.stdout.clone()).expect("UTF-8");
    (result.exit_code, stdout)
}

fn members(document: &str) -> Vec<(String, Value)> {
    let Value::Object(pairs) = loads(&PyStr::from(document), &mut Hooks::default()).expect("JSON")
    else {
        panic!("a JSON object")
    };
    (pairs.into_iter())
        .map(|(key, value)| {
            let Key::Str(key) = key else { panic!("a key") };
            (key.as_str().expect("UTF-8").to_owned(), value)
        })
        .collect()
}

fn text(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// `sql` with its last `SELECT DISTINCT ` written `SELECT `: R3's form at the final DISTINCT.
fn plain(sql: &str) -> String {
    let at = sql.rfind("SELECT DISTINCT ").expect("a DISTINCT");
    format!(
        "{}SELECT {}",
        &sql[..at],
        &sql[at + "SELECT DISTINCT ".len()..]
    )
}

#[test]
fn r3_drops_only_a_proven_distinct_and_moves_only_its_sql() {
    let root = project("cases", &crate::rewrites::contract(""));
    let mut wrong = Vec::new();
    for (name, rewritten) in CASES {
        for policy in ["preserve", "bind-safe"] {
            let (off, v1) = (
                emit(&root, name, policy, "off", "json"),
                emit(&root, name, policy, "v1", "json"),
            );
            if off.0 != 0 || v1.0 != 0 {
                wrong.push(format!("{name} {policy}: exits {} and {}", off.0, v1.0));
                continue;
            }
            if !rewritten {
                if v1 != off {
                    wrong.push(format!("{name} {policy}: a document without a site moved"));
                }
                continue;
            }
            let (off, v1) = (members(&off.1), members(&v1.1));
            let get = |document: &[(String, Value)], member: &str| {
                (document.iter().find(|(key, _)| key == member))
                    .map(|(_, value)| value.clone())
                    .expect(member)
            };
            let moved: Vec<_> = (off.iter().zip(&v1))
                .filter(|(a, b)| a != b)
                .map(|(a, _)| a.0.clone())
                .collect();
            let (sql_off, sql_v1) = (text(&get(&off, "sql")), text(&get(&v1, "sql")));
            if moved != ["ranges", "sql"] || off.len() != v1.len() || sql_v1 != plain(&sql_off) {
                wrong.push(format!("{name} {policy}: moved {moved:?}\n  {sql_v1}"));
            }
            // The removed token's one range goes; every later range moves back by its bytes.
            let (Value::Array(ranges_off), Value::Array(ranges_v1)) =
                (get(&off, "ranges"), get(&v1, "ranges"))
            else {
                panic!("ranges")
            };
            if ranges_v1.len() + 1 != ranges_off.len() {
                wrong.push(format!("{name} {policy}: {} ranges", ranges_v1.len()));
            }
        }
        // Text: the echo line once VERIFIED, and the rewritten SQL.
        let (text_off, text_v1) = (
            emit(&root, name, "preserve", "off", "text").1,
            emit(&root, name, "preserve", "v1", "text").1,
        );
        let sql_v1 = text(
            &(members(&emit(&root, name, "preserve", "v1", "json").1).into_iter())
                .find(|(key, _)| key == "sql")
                .expect("sql")
                .1,
        );
        if !text_v1.contains("rewrite_rules: v1\n")
            || !text_v1.lines().any(|line| line == sql_v1)
            || (!rewritten && text_v1.replacen("rewrite_rules: v1\n", "", 1) != text_off)
        {
            wrong.push(format!("{name}: text"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn r3_keeps_the_default_document_of_a_blocked_statement() {
    // A 64-byte SQL limit blocks every case by default (PIE-B1007), R3's sites included.
    let tight =
        ",{\"key\":\"resource_limits\",\"scope\":\"statement\",\"value\":{\"sql_bytes\":64}}";
    let root = project("blocked", &crate::rewrites::contract(tight));
    for (name, _) in CASES {
        for format in ["json", "text"] {
            let (off, v1) = (
                emit(&root, name, "preserve", "off", format),
                emit(&root, name, "preserve", "v1", format),
            );
            assert_eq!(off.0, 1, "{name} {format}: BLOCKED by default");
            // Text prints the blockers on stderr.
            assert!(
                format == "text" || off.1.contains("PIE-B1007"),
                "{name} {format}"
            );
            assert_eq!(v1, off, "{name} {format}");
        }
    }
}

/// The default and v1 emissions of query `name`, each with its artifact.
fn emissions(
    root: &std::path::Path,
    name: &str,
) -> (
    Arc<_EmissionContext>,
    Arc<EmissionOutcome>,
    Arc<EmissionOutcome>,
) {
    let context = _prepare_emission_context(root, &"contract.json".into())
        .unwrap_or_else(|_| panic!("no emission context"));
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == name)
        .expect("owner")
        .clone();
    let emit = |rules: &str| match _emit_owner_at(
        EMIT_OWNER_FRAMES,
        &context,
        &owner,
        "postgres",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        rules,
        false,
    ) {
        Outcome::EmissionOutcome(outcome) => outcome,
        _ => panic!("not an emission outcome"),
    };
    let (off, v1) = (emit("off"), emit("v1"));
    (context, off, v1)
}

fn base(outcome: &EmissionOutcome) -> &EmissionArtifactBase {
    (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("VERIFIED")
}

#[test]
fn the_emission_verifier_reads_the_records() {
    let root = project("verifier", &crate::rewrites::contract(""));
    let (_context, off, v1) = emissions(&root, "grouped");
    let (default, rewritten) = (base(&off), base(&v1));
    assert!(default.request.rewrite.is_none());
    assert_eq!(
        rewritten.request.rewrite.as_ref().map(|r| r.records.len()),
        Some(1)
    );
    let ast = &*rewritten.arena;
    let with_sql = |rendered: &RenderedSQL, sql: Vec<u8>| RenderedSQL {
        ast: rendered.ast.clone(),
        sql,
        events: rendered.events.clone(),
        expression_ranges: rendered.expression_ranges.clone(),
    };
    let verdict = |artifact: &EmissionArtifactBase, rendered: &RenderedSQL| {
        verify_row_bytes(ast, &artifact.ast, rendered).expect("verdict")
    };
    // Each artifact verifies its own bytes.
    assert!(verdict(default, &default.rendered));
    assert!(verdict(rewritten, &rewritten.rendered));
    // The default's bytes under the records, and the rewritten bytes without them: refused.
    assert!(!verdict(rewritten, &default.rendered));
    assert!(!verdict(default, &rewritten.rendered));
    // R3's form is the default's bytes without the final DISTINCT; written back into the
    // rewritten statement, or dropped from the default one, it is refused.
    let sql = |artifact: &EmissionArtifactBase| {
        String::from_utf8(artifact.rendered.sql.clone()).expect("UTF-8")
    };
    assert_eq!(sql(rewritten), plain(&sql(default)));
    assert!(!verdict(
        rewritten,
        &with_sql(&rewritten.rendered, sql(default).into_bytes())
    ));
    assert!(!verdict(
        default,
        &with_sql(&default.rendered, sql(rewritten).into_bytes())
    ));
}

#[test]
fn the_rewritten_site_role_refuses_every_unproven_r3_record() {
    let root = project("role", &crate::rewrites::contract(""));
    let (context, off, _) = emissions(&root, "lifted");
    let (_, other, _) = emissions(&root, "lifted");
    let default = base(&off);
    let plan = default.request.plan().expect("plan");
    let foreign_plan = base(&other).request.plan().expect("plan");
    let [inner, outer] = plan.distincts.as_slice() else {
        panic!("`ids`' DISTINCT and the query's")
    };
    let rewriter = rewrite_project_sql_plan(&context.ast, &plan, ProjectSQLRewriteRuleSet::V1);
    let [proven] = rewriter.records.as_slice() else {
        panic!("one R3 record")
    };
    assert!(Arc::ptr_eq(&proven.occurrences[0], &outer.r#ref));
    let inner_input = distinct_input(&plan, inner).expect("input");
    let boundary = &plan.result_boundaries[usize::try_from(outer.boundary.position).unwrap()];
    let Properties::ProjectIRQueryBlockResultProperties(own) = &boundary.properties else {
        panic!("result properties")
    };
    let record = |site: &Arc<_>, evidence: Vec<Evidence>| ProjectSQLRewriteRecord {
        rule: ProjectSQLRewriteRule::R3,
        rule_set: ProjectSQLRewriteRuleSet::V1,
        occurrences: vec![Arc::clone(site)],
        evidence,
    };
    let foreign = foreign_plan.distincts.last().expect("a DISTINCT");
    let foreign_key = distinct_input(&foreign_plan, foreign).expect("input").keys[0].clone();
    let cases: Vec<(&str, Vec<ProjectSQLRewriteRecord>, bool)> = vec![
        ("no record", vec![], true),
        ("the rewriter's record", vec![(**proven).clone()], true),
        (
            "a declared key",
            vec![record(
                &inner.r#ref,
                vec![Evidence::Key(
                    inner.r#ref.clone(),
                    0,
                    inner_input.keys[0].clone(),
                )],
            )],
            false,
        ),
        ("no evidence", vec![record(&outer.r#ref, vec![])], false),
        (
            "the DISTINCT's own key",
            vec![record(
                &outer.r#ref,
                vec![Evidence::Key(
                    outer.r#ref.clone(),
                    0,
                    own.relational.keys[0].clone(),
                )],
            )],
            false,
        ),
        (
            "a foreign site",
            vec![record(
                &foreign.r#ref,
                vec![Evidence::Key(foreign.r#ref.clone(), 0, foreign_key)],
            )],
            false,
        ),
    ];
    for (name, records, verified) in cases {
        let request = Arc::new(PreparedEmission {
            rewrite: Some(Arc::new(ProjectSQLRewrite {
                rule_set: ProjectSQLRewriteRuleSet::V1,
                records: records.into_iter().map(Arc::new).collect(),
            })),
            ..(*default.request).clone()
        });
        let outcome = _realize_prepared_sql(&context.ast, &request);
        let refused: Vec<_> = (outcome.blockers.iter())
            .map(|b| (b.code.as_str(), b.detail.as_str()))
            .collect();
        assert_eq!(
            outcome.status == "VERIFIED",
            verified,
            "{name}: {refused:?}"
        );
        if !verified {
            assert_eq!(
                refused,
                [("PIE-B1008", "internal_rewritten_site_correspondence")],
                "{name}"
            );
        }
    }
}
