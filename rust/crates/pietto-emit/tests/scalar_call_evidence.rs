//! A `scalar_call` requirement over an aggregate argument call (`count(lower(r.label))` and its
//! kin after a LEFT JOIN): Pietto's `test_sql_joins::test_a_scalar_call_in_an_aggregate_argument_over_join_rows`
//! project, `emit-sql --project . --all --emission-contract contract.json --literal-policy
//! preserve --format json`, with byte-exact stdout, stderr and exit code. The MySQL success
//! derives from the PostgreSQL 0.2.3 oracle with the MySQL contract, quoting, native
//! function spellings (`LOWER` with the letters that it cuts at replaced first) and
//! corresponding SQL byte offsets and source spans.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;

use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at;

#[test]
fn scalar_call_evidence_matches_the_oracle() {
    let fixtures =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/scalar_call_evidence");
    let read = |name: &str| std::fs::read(fixtures.join(name)).expect(name);
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scalar_call_evidence");
    let _ = std::fs::remove_dir_all(&base);
    // (case, project source and contract, --dialect, exit code)
    for (case, project, dialect, exit) in [
        ("postgres", "postgres", "postgres", 0),
        ("mysql", "mysql", "mysql", 0),
        ("postgres-as-mysql", "postgres", "mysql", 2),
    ] {
        let root = base.join(case);
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::write(root.join("main.pietto"), read(&format!("{project}.pietto"))).expect("main");
        std::fs::write(root.join("pietto.toml"), read("pietto.toml")).expect("toml");
        std::fs::write(
            root.join("contract.json"),
            read(&format!("{project}.contract.json")),
        )
        .expect("contract");
        std::env::set_current_dir(&root).expect("cwd");
        let argv: Vec<String> = [
            "--project",
            ".",
            "--all",
            "--dialect",
            dialect,
            "--emission-contract",
            "contract.json",
            "--literal-policy",
            "preserve",
            "--format",
            "json",
        ]
        .map(String::from)
        .into();
        let found = run_project_emit_sql_at(
            &argv.iter().map(pyvalue::PyStr::from).collect::<Vec<_>>(),
            80,
            pietto_argparse::Version::ANCHOR,
        )
        .expect("no UnicodeEncodeError");
        assert_eq!(
            (found.exit_code, found.stderr.as_str().unwrap()),
            (exit, ""),
            "{case}"
        );
        assert!(
            found.stdout == read(&format!("{case}.stdout")),
            "{case}: stdout differs"
        );
    }
}
