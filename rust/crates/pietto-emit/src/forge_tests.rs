//! Tests that need the crate's test-only [`seam`](crate::_project::seam).

use crate::_project::seam;

/// The (code, detail) pairs that a DuckDB `select x = <value>` over a Decimal(12, 2) and an Int is
/// BLOCKED with, through the emission of a project on disk; none where it is VERIFIED.
fn duckdb_refusals(case: &str, body: &str) -> Vec<(String, String)> {
    use crate::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
    use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    let exe = std::env::current_exe().expect("test binary");
    let target = exe.ancestors().nth(3).expect("target dir");
    let root = (target.join("tmp")).join(format!("duckdb_decimal_{}_{case}", std::process::id()));
    std::fs::create_dir_all(&root).expect("dir");
    let field = |at: usize, name: &str, storage: &str, domain: &str| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{at},"representation":{{"domain":{{{domain}}},"nullable":false,"storage":{{{storage}}}}}}}"#
        )
    };
    let digits = r#""precision":12,"scale":2"#;
    let contract = format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"UTF8"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"rows","namespace":"arrow"}},"scan":"arrow_registration","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"duckdb","release":"2.0.1"}}}}"#,
        field(
            0,
            "n",
            r#""kind":"arrow_int64""#,
            r#""kind":"int_range","max":"5","min":"0""#
        ),
        field(
            1,
            "cost",
            &format!(r#""kind":"arrow_decimal128",{digits}"#),
            &format!(r#""kind":"decimal",{digits}"#)
        ),
    );
    let main = format!(
        "shape Row:\n    n: Int\n    cost: Decimal(12, 2)\nsource rows: Row = duckdb.arrow(\"rows\")\nquery result:\n    from rows\n{body}"
    );
    for (file, text) in [
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", &main),
        ("contract.json", &contract),
    ] {
        std::fs::write(root.join(file), text).expect("file");
    }
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .unwrap_or_else(|_| panic!("context"));
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let policy =
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals;
    let outcome = _emit_owner(&context, owner, "duckdb", policy, false);
    let _ = std::fs::remove_dir_all(&root);
    match outcome {
        Outcome::DuckDBEmission(outcome, _) => {
            assert_eq!(outcome.status, "VERIFIED");
            Vec::new()
        }
        Outcome::EmissionOutcome(outcome) => {
            assert!(!outcome.blockers.is_empty(), "{:?}", outcome.cli_errors);
            (outcome.blockers.iter())
                .map(|b| (b.code.clone(), b.detail.clone()))
                .collect()
        }
        Outcome::SQLiteEmission(_) | Outcome::Warehouse(_) => panic!("a non-DuckDB emission"),
    }
}

/// `verify_artifact` computes the types of Decimal arithmetic, branches and `round` on its own: a
/// wrong rule of emission, here one digit too many, gives no artifact.
#[test]
fn the_duckdb_verifier_has_its_own_decimal_types() {
    for (number, value) in ["cost * 3", "cost if n > 1 else n", "round(cost, 1)"]
        .into_iter()
        .enumerate()
    {
        for (stage, body) in [
            ("one", format!("    select x = {value}\n")),
            (
                "staged",
                format!("    let y = {value}\n    where y > 1\n    select x = y\n"),
            ),
        ] {
            let case = format!("{number}_{stage}");
            assert_eq!(duckdb_refusals(&case, &body), [], "{value} {stage}");
            seam::WIDER_DECIMAL_RULES.set(true);
            let refused = duckdb_refusals(&case, &body);
            seam::WIDER_DECIMAL_RULES.set(false);
            let mismatch = ("PIE-B1008", "internal_artifact_correspondence");
            assert_eq!(
                refused,
                [(mismatch.0.to_owned(), mismatch.1.to_owned())],
                "{value} {stage}"
            );
        }
    }
}
