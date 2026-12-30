//! An asof JOIN of a compiled query, whose SQL the rows routes run, is the emitted one.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_template::{ExecutionTemplate, prepare_live_template};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

use crate::forge::{project, supported};

/// The query `result` of a project of one module as it is emitted.
pub fn emitted(main: &str, contract: &str, family: &str) -> Artifact {
    let root = project(&[
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", main),
        ("contract.json", contract),
    ]);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("context")
    };
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owner, family, policy, false)
    else {
        panic!("an emission outcome")
    };
    let _ = std::fs::remove_dir_all(&root);
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("VERIFIED"))
}

/// The SQL of `emitted`, the same compiled, and its template.
pub fn compiled(main: &str, contract: &str, family: &str) -> (String, Arc<ExecutionTemplate>) {
    let emitted = emitted(main, contract, family);
    let template = prepare_live_template(&emitted, None, None, &supported()).expect("a template");
    let sql = |artifact: &Artifact| {
        String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8")
    };
    assert_eq!(sql(&template.artifact), sql(&emitted));
    (sql(&emitted), template)
}

#[test]
fn a_compiled_asof_join_runs_the_emitted_window() {
    for (family, release, encoding, identifiers, integer, time, decimal) in [
        (
            "postgres",
            "18.6",
            "UTF8",
            "quoted_exact",
            "pg_int8",
            "pg_timestamp",
            "pg_numeric",
        ),
        (
            "mysql",
            "8.4.12",
            "utf8mb4",
            "lower_case_table_names=0",
            "my_bigint",
            "my_datetime",
            "my_decimal",
        ),
    ] {
        let source = |name: &str| {
            format!(
                r#"{{"fields":[{{"column":"id","name":"id","ordinal":0,"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":false,"storage":{{"kind":"{integer}"}}}}}},{{"column":"at","name":"at","ordinal":1,"representation":{{"domain":{{"kind":"timestamp"}},"nullable":true,"storage":{{"fractional_seconds":6,"kind":"{time}"}}}}}},{{"column":"size","name":"size","ordinal":2,"representation":{{"domain":{{"kind":"decimal","precision":12,"scale":2}},"nullable":true,"storage":{{"kind":"{decimal}","precision":12,"scale":2}}}}}}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"{name}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"{name}"}}}}"#
            )
        };
        let contract = format!(
            r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"{encoding}"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"{identifiers}"}}],"format":"pietto.emission-contract.v1","sources":[{},{}],"target":{{"family":"{family}","release":"{release}"}}}}"#,
            source("rows"),
            source("others")
        );
        // The second query reads a relation that MySQL stores. The third has keys of two types, for
        // which MySQL keeps the latest-row test.
        for (earlier, key, window) in [
            ("rows", "id", true),
            ("firsts", "id", true),
            ("rows", "size", family == "postgres"),
        ] {
            for kind in ["left", "inner"] {
                let main = format!(
                    "shape Row:\n    id: Int\n    at: Timestamp | None\n    size: Decimal(12, 2) | None\n    once = unique(id, at)\n    sized = unique(size, at)\nsource rows: Row = {family}.table(\"rows\")\nsource others: Row = {family}.table(\"others\")\ntable firsts:\n    from rows\n    select distinct id, at\nquery result:\n    from {earlier}\n    let o = others\n    asof {kind} join o on {earlier}.id == o.{key} and {earlier}.at >= o.at\n    select id = {earlier}.id, other = o.id\n"
                );
                let (sql, _) = compiled(&main, &contract, family);
                assert_eq!(sql.contains(" OVER ("), window, "{family} {earlier} {key}");
                if earlier == "rows" && key == "id" {
                    let ordered =
                        main.replace("    id: Int\n", "    id: Int\n    row_key = unique(id)\n");
                    let page = format!("{ordered}    order by rows.id desc\n    limit 20\n");
                    let (sql, _) = compiled(&page, &contract, family);
                    let early = family == "mysql" && kind == "inner";
                    assert_eq!(sql.matches(" LIMIT 20").count(), if early { 2 } else { 1 });
                    assert_eq!(sql.contains("MIN("), early);
                    if early {
                        let checked = contract.replace("my_bigint", "my_ubigint");
                        let limit = sql.len() - 1;
                        let tight = contract.replace(
                            r#""environment":["#,
                            &format!(r#""environment":[{{"key":"resource_limits","scope":"statement","value":{{"sql_bytes":{limit}}}}},"#),
                        );
                        // Keep checked reads and the original statement's size budget.
                        for fallback in [checked, tight] {
                            let (sql, _) = compiled(&page, &fallback, family);
                            assert_eq!(sql.matches(" LIMIT 20").count(), 1);
                            assert!(!sql.contains("MIN("));
                        }
                    }
                }
            }
        }
    }
}
