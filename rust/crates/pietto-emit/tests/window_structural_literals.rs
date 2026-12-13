//! fzp2-l5: `ntile`, `lag`, `lead` and `nth_value` structural literals at and beyond i64 in a
//! project, `emit-sql --project . --all --format text`. At i64::MAX MySQL renders the literal's
//! exact Python int, as 0.2.3 does (it saturated before), and PostgreSQL refuses each one outside
//! int4 (BLOCKED, on stderr). Beyond i64 the project refuses each call before any emission, as a
//! single file does (PIE-S2104; 0.2.5 rendered it on MySQL).
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;

fn contract(family: &str, release: &str, storage: &str, environment: [(&str, &str); 3]) -> String {
    let environment = environment
        .map(|(key, value)| format!(r#"{{"key":"{key}","scope":"statement","value":"{value}"}}"#))
        .join(",");
    format!(
        r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"{family}","release":"{release}"}},"sources":[{{"scan":"relation_rows","selector":{{"module":"main.pietto","kind":"source","name":"rows"}},"relation":{{"namespace":"public","name":"rows"}},"fields":[{{"ordinal":0,"name":"id","column":"id","representation":{{"storage":{{"kind":"{storage}"}},"nullable":false,"domain":{{"kind":"int_range","min":"-9223372036854775808","max":"9223372036854775807"}}}}}}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}],"environment":[{environment}]}}"#
    )
}

#[test]
fn window_structural_literals_render_exactly_or_refuse() {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("window_structural_literals");
    let _ = std::fs::remove_dir_all(&base);
    let mysql = contract(
        "mysql",
        "8.4.12",
        "my_bigint",
        [
            ("client_encoding", "utf8mb4"),
            ("operator_environment", "builtin_only"),
            ("identifier_case", "lower_case_table_names=0"),
        ],
    );
    let postgres = contract(
        "postgres",
        "18.6",
        "pg_int8",
        [
            ("client_encoding", "UTF8"),
            ("operator_environment", "builtin_only"),
            ("identifier_case", "quoted_exact"),
        ],
    );
    let digits = [
        "9223372036854775807",
        "9223372036854775808",
        "123456789012345678901234567890",
    ];
    for (case, literal) in digits.iter().enumerate() {
        for (family, contract) in [("mysql", &mysql), ("postgres", &postgres)] {
            let root = base.join(format!("{family}-{case}"));
            std::fs::create_dir_all(&root).expect("dir");
            std::fs::write(
                root.join("pietto.toml"),
                "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
            )
            .expect("toml");
            std::fs::write(
                root.join("main.pietto"),
                format!(
                    "shape Row:\n    id: Int\n\nsource rows: Row = {family}.table(\"rows\")\n\n\
                     query result:\n    from rows\n    select:\n        \
                     b = ntile({literal}) window(order by id)\n        \
                     o = lag(id, {literal}) window(order by id)\n        \
                     l = lead(id, {literal}, 0) window(order by id)\n        \
                     p = nth_value(id, {literal}) window(order by id)\n"
                ),
            )
            .expect("main");
            std::fs::write(root.join("contract.json"), contract).expect("contract");
            std::env::set_current_dir(&root).expect("cwd");
            let argv = [
                "--project",
                ".",
                "--all",
                "--dialect",
                family,
                "--emission-contract",
                "contract.json",
                "--format",
                "text",
            ]
            .map(pyvalue::PyStr::from);
            let found = run_project_emit_sql_at(&argv, 80, pietto_argparse::Version::ANCHOR)
                .expect("no UnicodeEncodeError");
            let stdout = std::str::from_utf8(&found.stdout).expect("UTF-8");
            if case > 0 {
                // A refused document's text goes to stderr.
                let stderr = found.stderr.as_str().expect("UTF-8");
                assert_eq!((found.exit_code, stdout), (1, ""), "{literal}: {stderr}");
                for name in ["ntile", "lag", "lead", "nth_value"] {
                    let refusal = format!(
                        "PIE-S2104 error: Invalid arguments for function {name}: integer literal \
                         must not exceed 9223372036854775807"
                    );
                    assert!(stderr.contains(&refusal), "{refusal} missing: {stderr}");
                }
            } else if family == "mysql" {
                assert_eq!(found.exit_code, 0, "{literal}: {stdout}");
                for call in [
                    format!("NTILE({literal})"),
                    format!("LAG(`s0`.`id`, {literal})"),
                    format!("LEAD(`s0`.`id`, {literal}, 0)"),
                    format!("NTH_VALUE(`s0`.`id`, {literal})"),
                ] {
                    assert!(stdout.contains(&call), "{call} missing: {stdout}");
                }
            } else {
                // A refused document's text goes to stderr.
                let stderr = found.stderr.as_str().expect("UTF-8");
                assert_eq!((found.exit_code, stdout), (1, ""), "{literal}: {stderr}");
                assert!(
                    stderr.contains("postgres_window_structural_argument_out_of_int32_range"),
                    "{literal}: {stderr}"
                );
            }
        }
    }
}
