//! The cross-check of each verified plan with its statement's authored column lineage (Q16b): a
//! plan that lost an origin of a value, or an origin of rows only, on every target.

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;

use pietto_argparse::Version;
use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission_cli::{
    _prepare_emission_context, run_project_emit_sql_at,
};
use pietto_emit::_project::project_sql_emission_lineage::{OriginsHook, lineage_agrees};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLOrigin, ProjectSQLOriginRole as Role, ProjectSQLPlan, build_project_sql_plan,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOr;
use pyvalue::PyStr;

use crate::export_cases::{INT8, ITEMS, SHAPE, TEXT, project, rows, scratch, source};

thread_local! {
    /// The role whose origins the plan loses.
    static LOST: Cell<Option<Role>> = const { Cell::new(None) };
}

fn without_the_lost(plan: &ProjectSQLPlan) -> Vec<Arc<ProjectSQLOrigin>> {
    let lost = LOST.get();
    (plan.origins.iter())
        .filter(|origin| Some(origin.role) != lost)
        .cloned()
        .collect()
}

const STATEMENTS: &str = r#"
shape Other:
    id: Int
    name: Text
    other_key = unique(id)

source others: Other = postgres.table("app.others")

table base:
    from rows
    let next = id + 1
    where id > 0
    select:
        id
        next
        name

query joined:
    from base
    let other = others
    inner join other on base.id == other.id
    group by other.name
    select:
        label = other.name
        total = sum(base.next)
    having total > 1
    order by total desc

query placed:
    from rows
    select:
        id
        earlier = lag(id, 1) window(partition by name order by id)

table picked:
    from others
    select distinct:
        id

table ours:
    from rows
    select:
        id

query either:
    union all:
        from ours
        from picked

query only_ours:
    except all:
        from ours
        from picked

query nearest:
    let best:
        capture rows
        from others
        where others.id == rows.id
        select:
            name
        order by name
        limit 1
    from rows
    where id in picked
    select:
        id
        best = scalar best.name
    order by id
    limit 5

query seen:
    from rows
    let o = others
    select:
        id
        found = any(o.id == rows.id for o in o)

query gathered:
    let names:
        from others
        select:
            name
        order by name
    from rows
    select:
        id
        all_names = collect names

query counted:
    from gathered
    select:
        n = len(gathered.all_names)
        short = sum(1 for o in gathered.all_names if o.name != "")

query beside:
    let best:
        capture rows
        capture other
        from others
        where others.id == other.id
        select:
            own = rows.name
            theirs = other.name
        order by others.id
        limit 1
    from rows
    let other = others
    inner join other on rows.id == other.id
    let one = best
    left join one on True
    select:
        id = rows.id
        own = one.own
        theirs = one.theirs

query within:
    let mine:
        capture other
        capture rows
        from others
        where others.id == other.id
        select:
            own = rows.name
        order by others.id
        limit 1
    let best:
        capture rows
        capture other
        from others
        where others.id == rows.id
        select:
            theirs = other.name
        order by others.id
        limit 1
    let ids:
        capture other
        from others
        where others.id > other.id
        select:
            id = other.id
    let pairs:
        capture rows
        capture other
        from others
        where others.id > other.id
        select:
            own = rows.id
            theirs = other.name
        order by others.id
    from rows
    let other = others
    inner join other on rows.id == other.id
    select:
        id = rows.id
        own = scalar mine.own
        theirs = scalar best.theirs
        listed = rows.id in ids
        gathered = collect pairs
"#;

/// Every plan agrees with its statement's lineage, and stops agreeing once it loses the origins
/// of one of the roles its values pass through; the origins of rows decide nothing.
#[test]
fn a_plan_without_an_origin_of_a_value_disagrees() {
    let others = [("id", "id", INT8), ("name", "name", TEXT)];
    let root = project(
        &[("m.pietto", format!("{SHAPE}{STATEMENTS}"))],
        &[
            rows("m.pietto", ITEMS),
            source("m.pietto", "others", ("app", "others"), &others),
        ],
    );
    let context = _prepare_emission_context(&root, &PyStr::from("contract.json"))
        .unwrap_or_else(|refused| panic!("{:?}", refused.diagnostics));
    let mut found = Vec::new();
    for owner in &context.owners {
        let name = &owner.identity.declared_name;
        let Ok(PlanOr::ProjectSQLPlan(plan)) = build_project_sql_plan(
            &context.ast,
            &context.completed,
            &context.bundle,
            owner,
            PreserveLiterals,
        ) else {
            panic!("no plan of {name}")
        };
        let agrees = |lost: Option<Role>| {
            LOST.set(lost);
            lineage_agrees(&context, owner, &plan, &without_the_lost(&plan)) == Some(true)
        };
        assert!(agrees(None), "{name}");
        let roles: Vec<&str> = (Role::ALL.iter())
            .filter(|role| !agrees(Some(**role)))
            .map(|role| role.value())
            .collect();
        found.push(format!("{name}: {}", roles.join(" ")));
    }
    let reads = "expression stage_port source_port input_port projection export";
    let set = "set_input set_column result_port expression stage_port source_port input_port stage_export projection";
    assert_eq!(
        found,
        [
            "base: expression operand stage_port source_port input_port projection export".to_owned(),
            "joined: group_key aggregate aggregate_projection join_port expression operand stage_port source_port input_port projection export".to_owned(),
            format!("placed: window window_use window_argument window_projection {reads}"),
            format!("picked: {reads}"),
            format!("ours: {reads}"),
            format!("either: {set}"),
            format!("only_ours: {set}"),
            format!("nearest: {reads} expression_block_use"),
            "seen: expression operand stage_port source_port input_port projection export expression_block_use".to_owned(),
            format!("gathered: {reads} collect"),
            format!("counted: {reads} collect"),
            "beside: join_port expression stage_port source_port projection export capture".to_owned(),
            "within: join_port expression operand stage_port source_port projection export expression_block_use capture collect".to_owned(),
        ]
    );
}

/// The document of `pietto emit-sql --project` on each target, and its suggestion.
#[test]
fn every_target_refuses_a_plan_that_differs_from_its_lineage() {
    for (family, release, locator, relation, scan, storage, environment) in [
        (
            "postgres",
            "18.6",
            r#"postgres.table("app.t")"#,
            "app",
            "relation_rows",
            "pg_int8",
            &[
                ("client_encoding", "UTF8"),
                ("operator_environment", "builtin_only"),
                ("identifier_case", "quoted_exact"),
                ("parameter_protocol", "postgres_extended"),
            ][..],
        ),
        (
            "mysql",
            "8.4.12",
            r#"mysql.table("app.t")"#,
            "app",
            "relation_rows",
            "my_bigint",
            &[
                ("client_encoding", "utf8mb4"),
                ("operator_environment", "builtin_only"),
                ("identifier_case", "lower_case_table_names=0"),
                ("parameter_protocol", "mysql_prepared"),
            ],
        ),
        (
            "duckdb",
            "2.0.1",
            r#"duckdb.arrow("t")"#,
            "arrow",
            "arrow_registration",
            "arrow_int64",
            &[
                ("client_encoding", "UTF8"),
                ("operator_environment", "builtin_only"),
                ("parameter_protocol", "duckdb_prepared"),
            ],
        ),
        (
            "sqlite",
            "3.53.1",
            r#"sqlite.table("t")"#,
            "main",
            "relation_rows",
            "sqlite_integer",
            &[
                ("client_encoding", "UTF-8"),
                ("operator_environment", "builtin_only"),
                ("parameter_protocol", "sqlite_prepared"),
            ],
        ),
    ] {
        let root = scratch();
        let write = |file: &str, text: String| std::fs::write(root.join(file), text).expect(file);
        write(
            "pietto.toml",
            "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n".to_owned(),
        );
        write(
            "m.pietto",
            format!(
                "shape Row:\n    id: Int\n\nsource rows: Row = {locator}\n\nquery q:\n    from rows\n    select:\n        n = id\n"
            ),
        );
        let premises: Vec<String> = environment
            .iter()
            .map(|(key, value)| {
                format!(r#"{{"key":"{key}","scope":"statement","value":"{value}"}}"#)
            })
            .collect();
        write(
            "contract.json",
            format!(
                r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"{family}","release":"{release}"}},"sources":[{{"selector":{{"module":"m.pietto","kind":"source","name":"rows"}},"relation":{{"namespace":"{relation}","name":"t"}},"scan":"{scan}","fields":[{{"ordinal":0,"name":"id","column":"id","representation":{{"storage":{{"kind":"{storage}"}},"nullable":false,"domain":{{"kind":"int_range","min":"1","max":"9"}}}}}}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}],"environment":[{}]}}"#,
                premises.join(",")
            ),
        );
        LOST.set(None);
        let _patch = patch::<OriginsHook>("lineage.origins", without_the_lost);
        let (exit, document) = emit(&root, family);
        assert_eq!(exit, 0, "{family}: {document}");
        LOST.set(Some(Role::SourcePort));
        let (exit, document) = emit(&root, family);
        assert_eq!(exit, 1, "{family}: {document}");
        for part in [
            r#""status":"BLOCKED""#,
            r#""code":"PIE-B1008""#,
            r#""detail":"internal_lineage_mismatch""#,
            r#""line":6"#,
            "report this code and the whole detail",
        ] {
            assert!(document.contains(part), "{family}: {part} in {document}");
        }
    }
}

fn emit(root: &Path, family: &str) -> (i64, String) {
    let argv = [
        &format!("--project={}", root.display()),
        "--module=m.pietto",
        "--kind=query",
        "--name=q",
        &format!("--dialect={family}"),
        "--emission-contract=contract.json",
        "--format=json",
    ]
    .map(PyStr::from);
    let found = run_project_emit_sql_at(&argv, 80, Version::ANCHOR).expect("UTF-8 paths");
    (
        found.exit_code,
        String::from_utf8(found.stdout.clone()).expect("UTF-8"),
    )
}
