//! The two export commands share selector arguments. Test their help, usage errors, exit
//! codes, and empty stdout on failure, through the `pietto` bin.

use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: pietto export-dbt [-h] --project ROOT --emission-contract FILE
                         [--set NAME=VALUE] [--model-checks] [--data-tests]
                         --prefix NAME --output DIR [--lineage]
                         [--request FILE | --fixed-member MEMBER]
                         [--module LOGICAL_MODULE] [--kind {table,query}]
                         [--name NAME]
";

fn bin(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(args)
        .env("COLUMNS", "80")
        .output()
        .expect("pietto runs");
    (
        out.status.code(),
        String::from_utf8(out.stdout).expect("utf-8"),
        String::from_utf8(out.stderr).expect("utf-8"),
    )
}

/// pietto-emit's golden dbt export project.
fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../pietto-emit/tests/fixtures/dbt_export/project")
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("export_dbt_entry_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

#[test]
fn the_main_parser_lists_export_dbt_and_its_help_names_every_option() {
    let (code, stdout, stderr) = bin(&["--help"]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert!(stdout.contains(
        "{check,emit-sql,explain,describe,migrate,fmt,lsp,fetch,export-dbt,export-cube,capabilities,emit-change,contract,package,import}"
    ));
    assert!(stdout.contains("    export-dbt          write a dbt package of a PostgreSQL project's verified\n                        tables and queries\n"));
    let help = format!(
        "{USAGE}
options:
  -h, --help            show this help message and exit
  --project ROOT        explicit Pietto project root
  --emission-contract FILE
                        project-relative PostgreSQL emission contract file
  --set NAME=VALUE      change one top-level constant of the project
                        (repeatable)
  --model-checks        add dbt dependencies between selected models and tests
                        for verified column facts
  --data-tests          add dbt tests of the data rules of the source tables
                        and of the declared checks
  --prefix NAME         the dbt project's name, which prefixes every model and
                        source
  --output DIR          new directory to write the package to
  --lineage             record the source fields that each model column reads
                        in its config meta
  --request FILE        export one fixed-grain model request
                        (pietto.request.v1; - reads standard input)
  --fixed-member MEMBER
                        export a measure, dimension, path or key as a fixed
                        report for --module MODULE --name MODEL
  --module LOGICAL_MODULE
                        project-relative module path, e.g.
                        models/queries.pietto
  --kind {{table,query}}  declaration kind
  --name NAME           declaration name
"
    );
    assert_eq!(
        bin(&["export-dbt", "--help"]),
        (Some(0), help, String::new())
    );
}

#[test]
fn usage_errors_exit_2_on_stderr_only() {
    let error = "pietto export-dbt: error: the following arguments are required:";
    let required = format!(
        "{USAGE}{error} --project, --emission-contract, --prefix, --output; `pietto contract draft \
         --project ROOT --dialect postgres --from catalog.json --emission-contract contract.json \
         --write` writes one from catalog.json, the result of the query that `pietto contract \
         snapshot-query --dialect postgres` prints\n"
    );
    assert_eq!(bin(&["export-dbt"]), (Some(2), String::new(), required));
    let given = [
        "export-dbt",
        "--emission-contract",
        "c",
        "--project",
        "p",
        "--prefix",
        "x",
    ];
    let required = format!("{USAGE}{error} --output\n");
    assert_eq!(bin(&given), (Some(2), String::new(), required));
    let kind = format!(
        "{USAGE}pietto export-dbt: error: argument --kind: invalid choice: 'view' (choose from table, query)\n"
    );
    let args = [
        "export-dbt",
        "--project",
        "p",
        "--emission-contract",
        "c",
        "--prefix",
        "x",
        "--output",
        "o",
        "--kind",
        "view",
    ];
    assert_eq!(bin(&args), (Some(2), String::new(), kind));
}

#[test]
fn an_export_prints_one_line_and_a_refusal_prints_nothing_on_stdout() {
    let dir = scratch("runs");
    let (project, out) = (project(), dir.join("out"));
    let models = |out: &Path| {
        std::fs::read_to_string(out.join("models/_pietto_models.yml")).expect("models")
    };
    let run = |prefix: &str, name: Option<&str>, more: &[&'static str]| {
        let mut args = vec![
            "export-dbt",
            "--project",
            project.to_str().expect("UTF-8"),
            "--emission-contract",
            "contract.json",
            "--prefix",
            prefix,
            "--output",
            out.to_str().expect("UTF-8"),
        ];
        args.extend(name.iter().flat_map(|name| ["--name", name]));
        args.extend(more);
        bin(&args)
    };
    if !pietto_cli_text::_batch_output::supported(pietto_argparse::Version::ANCHOR) {
        let (code, stdout, stderr) = run("shop", None, &[]);
        assert_eq!((code, stdout.as_str()), (Some(2), ""));
        assert!(stderr.contains("error batch_output_platform: "), "{stderr}");
        assert!(!out.exists());
        return;
    }
    // The prefix's refusal (exit 2) comes first, then each model name's.
    let refused = "pietto export-dbt: error: dbt_statement: query recent_orders in models/shop.pietto becomes model Shop_recent_orders, which is not a lowercase snake-case name.\n";
    let (code, stdout, stderr) = run("Shop", Some("recent_orders"), &[]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert!(stderr.ends_with(refused), "{stderr}");
    assert!(!out.exists());
    let (code, stdout, stderr) = run("source", Some("recent_orders"), &[]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert_eq!(
        stderr,
        "pietto export-dbt: error: dbt_input: prefix source is reserved by dbt.\n"
    );
    assert!(!out.exists());
    let (code, stdout, stderr) = run("shop", Some("recent_orders"), &[]);
    let line = format!(
        "Wrote dbt package shop to {}: 1 model, 2 source tables.\n",
        out.display()
    );
    assert_eq!((code, stdout, stderr), (Some(0), line, String::new()));
    assert!(out.join("dbt_project.yml").is_file());
    assert!(!models(&out).contains("lineage:"));
    std::fs::remove_dir_all(&out).expect("removed");
    let (code, _, stderr) = run("shop", Some("recent_orders"), &["--lineage"]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert_eq!(models(&out).matches("              lineage:\n").count(), 4);
    // The option reaches the exporter: the ten fields of the two tables that hold no None.
    std::fs::remove_dir_all(&out).expect("removed");
    let (code, _, stderr) = run("shop", Some("recent_orders"), &["--data-tests"]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    let tests = std::fs::read_dir(out.join("tests")).expect("tests");
    let names = tests.map(|test| test.expect("a file").file_name());
    let required = names.filter(|name| name.to_string_lossy().ends_with(".not_null.sql"));
    assert_eq!(required.count(), 10);
    // An existing DIR is refused by the batch writer's rules: exit 2.
    let (code, stdout, stderr) = run("shop", None, &[]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""));
    assert_eq!(
        stderr,
        "pietto.sql-emission.v1 INPUT_REJECTED\nerror output_path: Output directory must not already exist.\n"
    );
}

#[test]
fn cube_selectors_distinguish_sources_and_never_write_a_partial_document() {
    let (code, help, error) = bin(&["export-cube", "--help"]);
    assert_eq!((code, error.as_str()), (Some(0), ""));
    assert!(help.contains("--kind {source,table,query}"));
    assert!(help.contains("--dialect {postgres,sqlite}"));
    assert!(help.contains("--time-dimensions"));
    assert!(help.contains("--lineage"));
    assert!(help.contains("--request FILE"));
    assert!(help.contains("--fixed-member MEMBER"));
    assert!(!help.contains("--prefix") && !help.contains("--output"));
    for (dialect, options) in [("postgres", &[][..]), ("sqlite", &["--dialect=sqlite"][..])] {
        let (code, stdout, error) = bin(&[&["export-cube"][..], options].concat());
        assert_eq!((code, stdout.as_str()), (Some(2), ""));
        if options.is_empty() {
            assert!(
                error.contains("required: --project, --emission-contract"),
                "{error}"
            );
        }
        assert!(
            error.contains(&format!(
                "contract draft --project ROOT --dialect {dialect}"
            )),
            "{error}"
        );
    }
    let project = project();
    let run = |kind: &str, name: &str| {
        bin(&[
            "export-cube",
            "--project",
            project.to_str().unwrap(),
            "--emission-contract",
            "contract.json",
            "--module",
            "models/shop.pietto",
            "--kind",
            kind,
            "--name",
            name,
        ])
    };
    let (code, body, error) = run("source", "orders");
    assert_eq!((code, error.as_str()), (Some(0), ""));
    assert!(
        body.starts_with("cubes:") && body.contains("sql_table:"),
        "{body}"
    );
    assert_eq!(run("source", "orders").1, body);
    let args =
        "export-cube --emission-contract contract.json --kind source --name orders --lineage";
    let mut args: Vec<_> = args.split(' ').collect();
    args.extend(["--project", project.to_str().unwrap()]);
    let (code, read, error) = bin(&args);
    assert_eq!((code, error.as_str()), (Some(0), ""));
    assert_eq!(read.matches("            lineage:\n").count(), 9, "{read}");
    let (code, body, error) = run("query", "tagged");
    assert_eq!((code, body.as_str()), (Some(1), ""));
    assert!(error.contains("cube_statement"), "{error}");
    let (code, body, error) = run("source", "absent");
    assert_eq!((code, body.as_str()), (Some(2), ""));
    assert!(!error.is_empty());
}

#[test]
fn export_request_errors_leave_no_document_or_package() {
    let scratch = scratch("request");
    let path = scratch.join("request.json");
    let out = scratch.join("out");
    let project = project();
    let root = project.to_str().expect("UTF-8");
    let file = path.to_str().expect("UTF-8");
    let output = out.to_str().expect("UTF-8");
    std::fs::write(&path, b"{}").expect("incomplete request");
    for command in ["export-cube", "export-dbt"] {
        let mut args = vec![
            command,
            "--project",
            root,
            "--emission-contract",
            "contract.json",
        ];
        if command == "export-dbt" {
            if !pietto_cli_text::_batch_output::supported(pietto_argparse::Version::ANCHOR) {
                continue;
            }
            args.extend(["--prefix", "shop", "--output", output]);
        }
        let request = ["--request", file];
        let fixed = ["--fixed-member", "amount"];
        for (input, option, reason) in [
            (&request, &[][..], "request_input"),
            (&request, &["--request", "-"], "option given more than once"),
            (&request, &["--name", "orders"], "emission_selector"),
            (&request, &["--kind", "query"], "emission_selector"),
            (
                &request,
                &["--module", "models/shop.pietto"],
                "emission_selector",
            ),
            (&request, &fixed, "not allowed with argument --request"),
            (&fixed, &fixed, "option given more than once"),
            (&fixed, &["--name", "orders"], "emission_selector"),
            (
                &fixed,
                &["--module", "models/shop.pietto"],
                "emission_selector",
            ),
            (
                &fixed,
                &[
                    "--module",
                    "models/shop.pietto",
                    "--name",
                    "orders",
                    "--kind",
                    "query",
                ],
                "emission_selector",
            ),
        ] {
            let (code, stdout, stderr) = bin(&[args.as_slice(), input, option].concat());
            assert_eq!((code, stdout.as_str()), (Some(2), ""));
            assert!(stderr.contains(reason), "{stderr}");
            assert!(!out.exists());
        }
        let (code, stdout, stderr) =
            bin(&[args.as_slice(), &request, &["--dialect", "mysql"]].concat());
        assert_eq!((code, stdout.as_str()), (Some(2), ""));
        let why = if command == "export-cube" {
            "invalid choice"
        } else {
            "unrecognized arguments"
        };
        assert!(stderr.contains(why), "{stderr}");
        assert!(!out.exists());
    }
}
