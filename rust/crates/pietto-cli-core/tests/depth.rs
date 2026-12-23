//! The explicit depth bounds that stand in for Python's `except RecursionError`
//! (blueprint 3.5), each at its boundary as the `pietto` bin runs it: the last
//! accepted depth and one past it. The oracle's own bounds were measured on
//! CPython 3.13.13 with `stage2/prep/depthfix/threshold.py`; the fixture is the
//! harvested project of `test_the_recursion_limit_blocks_emission_with_one_diagnostic`.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use pietto_cli_core::cli::{capture, main, on_command_stack};
use pyvalue::PyStr;

const HEAD: &str = include_str!("fixtures/depth/head.pietto");
const CONFIG: &str = include_str!("fixtures/depth/pietto.toml");
const CONTRACT: &str = include_str!("fixtures/depth/contract.json");
const MYSQL_CONTRACT: &str = include_str!("fixtures/depth/mysql-contract.json");

/// A fresh directory holding `main.pietto`, and with `project` the project's config and contract.
fn scratch(name: &str, source: &str, project: bool) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("depth")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let files = [
        ("main.pietto", source),
        ("pietto.toml", CONFIG),
        ("contract.json", CONTRACT),
    ];
    for (file, text) in &files[..if project { 3 } else { 1 }] {
        std::fs::write(dir.join(file), text).expect("a fixture file");
    }
    dir
}

/// The command's exit code and whether it refuses with PIE-S2006, the same from the bin and
/// from the seam the native extension calls (`on_command_stack` around `capture`) on a caller
/// thread of 1 MiB, a Windows main thread's stack.
fn outcome(dir: &Path, args: &[&str]) -> (Option<i32>, bool) {
    let out = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("pietto runs");
    let refused = |stdout: &[u8], stderr: &[u8]| {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(stdout),
            String::from_utf8_lossy(stderr)
        );
        text.contains("PIE-S2006")
    };
    let bin = (out.status.code(), refused(&out.stdout, &out.stderr));
    // The seam resolves paths against the process's directory: one in-process run at a time.
    static CWD: Mutex<()> = Mutex::new(());
    let _cwd = CWD.lock().unwrap_or_else(PoisonError::into_inner);
    std::env::set_current_dir(dir).expect("the scratch directory");
    let argv: Vec<PyStr> = args.iter().map(|arg| PyStr::from(*arg)).collect();
    let (code, stdout, stderr) = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| on_command_stack(|| capture(|| main(Some(argv)))))
        .expect("a 1 MiB thread")
        .join()
        .expect("no panic");
    let seam = (i32::try_from(code).ok(), refused(&stdout, &stderr));
    assert_eq!(seam, bin, "{args:?} in process");
    bin
}

/// A table whose WHERE has `conjuncts` comparisons: `conjuncts + 1` expression levels.
fn deep_where(conjuncts: usize) -> String {
    let condition = vec!["id == 1"; conjuncts].join(" and ");
    format!("{HEAD}table result:\n    from rows\n    where {condition}\n    select:\n        id\n")
}

#[test]
fn an_alias_chain_is_refused_once_it_needs_more_than_988_frames() {
    for (links, expected) in [(987, false), (988, true)] {
        let mut source: String = (0..links)
            .map(|index| format!("type Alias{index} = Alias{}\n", index + 1))
            .collect();
        source.push_str(&format!("type Alias{links} = Int\n"));
        let dir = scratch(&format!("alias-{links}"), &source, false);
        for args in [
            &["check", "--format", "json", "main.pietto"][..],
            &[
                "emit-sql",
                "--dialect",
                "postgres",
                "--format",
                "json",
                "main.pietto",
            ],
        ] {
            let code = i32::from(expected);
            assert_eq!(
                outcome(&dir, args),
                (Some(code), expected),
                "{links} links, {args:?}"
            );
        }
    }
}

#[test]
fn a_relation_chain_is_refused_past_the_schema_frames() {
    // A `from` chain holds 2 Python frames a relation, a JOIN chain 6 (MAX_RELATION_SCHEMA_FRAMES).
    let chain = |relations: usize, joined: bool| {
        let mut source =
            format!("{HEAD}source other: Row = postgres.table(\"opaque.other.not.sql\")\n");
        for index in 0..relations {
            let next = index + 1;
            let join = format!("    inner join other on t{next}.id == other.id\n");
            let (join, item) = if joined {
                (join.as_str(), format!("id = t{next}.id"))
            } else {
                ("", "id".to_owned())
            };
            source.push_str(&format!(
                "table t{index}:\n    from t{next}\n{join}    select:\n        {item}\n"
            ));
        }
        source + &format!("table t{relations}:\n    from rows\n    select:\n        id\n")
    };
    for (relations, joined, expected) in [
        (491, false, false),
        (492, false, true),
        (163, true, false),
        (164, true, true),
    ] {
        let dir = scratch(
            &format!("relations-{relations}"),
            &chain(relations, joined),
            false,
        );
        let outcome = outcome(&dir, &["check", "--format", "json", "main.pietto"]);
        assert_eq!(outcome, (Some(1), expected), "{relations} relations");
    }
}

#[test]
fn a_project_relation_chain_is_refused_past_the_visit_frames() {
    // MAX_LOCAL_RELATION_VISITS (schema_version = 2); the files of schema_version = 1 are analyzed
    // as one, which reaches a single file's MAX_RELATION_SCHEMA_FRAMES before the model's
    // MAX_RELATION_DEPENDENCY_VISITS.
    for (schema, links, expected) in [
        ("2", 977, false),
        ("2", 978, true),
        ("1", 491, false),
        ("1", 492, true),
    ] {
        let mut source = HEAD.to_owned();
        for index in 0..links {
            source.push_str(&format!(
                "table t{index}:\n    from t{}\n    select:\n        id\n",
                index + 1
            ));
        }
        source.push_str(&format!(
            "table t{links}:\n    from rows\n    select:\n        id\n"
        ));
        let dir = scratch(&format!("project{schema}-relations-{links}"), &source, true);
        std::fs::write(
            dir.join("pietto.toml"),
            CONFIG.replace("= 2", &format!("= {schema}")),
        )
        .expect("a config");
        let outcome = outcome(&dir, &["check", "--project", ".", "--format", "json"]);
        assert_eq!(
            outcome,
            (Some(i32::from(expected)), expected),
            "{links} links, schema_version {schema}"
        );
    }
}

/// `(site, last accepted size n, source of a size, paths)`: one site's project check (and
/// explain) at `n` and `n + 1`, measured on 0.2.3 with `tools/capbound3/edge.py`; the edge is
/// the project semantic passes' Python frames, which differ per site and node kind
/// (`pietto_project_core::_project::semantic_frames`).
type SemanticEdge = (
    &'static str,
    usize,
    fn(usize) -> String,
    &'static [&'static str],
);

const CHECK: &[&str] = &["check", "--project", ".", "--format", "json"];
const EXPLAIN: &[&str] = &["explain", "--project", ".", "--format", "json"];
const JOINED: &str = "    let r = rows\n    inner join r on rows.id == r.id\n";

fn semantic_edges() -> Vec<SemanticEdge> {
    vec![
        ("where", 491, deep_where, &["check", "explain"]),
        (
            "having flags",
            490,
            |n| {
                let having = chain("flag", " and ", n);
                owner(
                    "query",
                    &format!(
                        "    group by:\n        id\n    select:\n        id\n        c = count()\n    having:\n        {having}\n"
                    ),
                )
            },
            &["check", "explain"],
        ),
        (
            "select",
            492,
            |n| {
                owner(
                    "table",
                    &format!("    select:\n        v = {}\n", chain("id", " + ", n)),
                )
            },
            &["check"],
        ),
        (
            "aggregate",
            489,
            |n| {
                owner(
                    "query",
                    &format!("    select:\n        s = sum({})\n", chain("id", " + ", n)),
                )
            },
            &["check", "explain"],
        ),
        (
            "let value",
            491,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let k = {}\n    select:\n        v = k\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            &["check"],
        ),
        (
            "order by",
            491,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    select:\n        id\n    order by:\n        {}\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            &["check", "explain"],
        ),
        (
            "window partition",
            491,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    select:\n        id\n        r = row_number() window(partition by {} order by id)\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            &["check"],
        ),
        (
            "qualify",
            490,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:\n        id\n        r = row_number() window(order by id)\n    qualify:\n        {}\n",
                        chain("id == 1", " and ", n)
                    ),
                )
            },
            &["check", "explain"],
        ),
        (
            "join on",
            488,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let r = rows\n    inner join r on rows.id == r.id and {}\n    select:\n        a = rows.id\n",
                        chain("rows.id == 1", " and ", n)
                    ),
                )
            },
            &["check", "explain"],
        ),
        (
            "joined where",
            489,
            |n| {
                owner(
                    "query",
                    &format!(
                        "{JOINED}    where {}\n    select:\n        a = rows.id\n",
                        chain("rows.flag", " and ", n)
                    ),
                )
            },
            &["check", "explain"],
        ),
        (
            "let relation where",
            489,
            |n| {
                format!(
                    "{HEAD}query result:\n    let w:\n        from rows\n        where {}\n        select:\n            id\n    from rows\n    let o = w\n    cross join o\n    select:\n        id\n        oid = o.id\n",
                    chain("id == 1", " and ", n)
                )
            },
            &["check", "explain"],
        ),
    ]
}

#[test]
fn each_site_is_refused_past_the_semantic_frames() {
    for (site, n, source, commands) in semantic_edges() {
        for size in [n, n + 1] {
            let dir = scratch(
                &format!("semantic-{}-{size}", site.replace(' ', "-")),
                &source(size),
                true,
            );
            for command in commands {
                let args = if *command == "check" { CHECK } else { EXPLAIN };
                let (code, refused) = outcome(&dir, args);
                assert_eq!(refused, size > n, "{site} at {size}, {command}");
                if size > n {
                    assert_eq!(code, Some(1), "{site} at {size}, {command}");
                }
            }
        }
    }
}

#[test]
fn a_having_chain_is_refused_past_the_emission_s_semantic_frames() {
    // DV-emitdepth2-1: `emit-sql --project` for one owner runs the semantic pass 3 frames deeper
    // than `check --project` (0.2.3 accepts 488 here, 490 on check).
    for (size, refused) in [(488, false), (489, true)] {
        let having = chain("flag", " and ", size);
        let text = owner(
            "query",
            &format!(
                "    group by:\n        id\n    select:\n        id\n        c = count()\n    having:\n        {having}\n"
            ),
        );
        let dir = scratch(&format!("emit-having-{size}"), &text, true);
        let args = [
            "emit-sql",
            "--project",
            ".",
            "--module",
            "main.pietto",
            "--kind",
            "query",
            "--name",
            "result",
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
        ];
        assert_eq!(outcome(&dir, &args).1, refused, "{size}");
    }
}

/// `owner` (`result`) of the given kind holding `body`, after the fixture's head.
fn owner(kind: &str, body: &str) -> String {
    format!("{HEAD}{kind} result:\n    from rows\n{body}")
}

/// `n` copies of `item` joined by `op`: a left-nested chain of `n - 1` binaries.
fn chain(item: &str, op: &str, n: usize) -> String {
    vec![item; n].join(op)
}

/// `(site, exit code at n, n, source of a size, batch)`.
type Edge = (&'static str, i32, usize, fn(usize) -> String, bool);

/// One site's emission at its last accepted size `n` and at `n + 1`, measured on 0.2.3 with
/// `stage2/prep/emitdepth2/check.py` (the edge is the oracle realization's Python frames, which
/// differ per site and node kind, not its expression levels): `(exit at n, size, source)`.
fn realization_edges() -> Vec<Edge> {
    vec![
        (
            "select item",
            0,
            325,
            |n| {
                owner(
                    "table",
                    &format!("    select:\n        v = {}\n", chain("id", " + ", n)),
                )
            },
            false,
        ),
        (
            "select comparisons",
            0,
            323,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:\n        v = {}\n",
                        chain("id == 1", " and ", n)
                    ),
                )
            },
            false,
        ),
        (
            "where",
            1,
            327,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    where {}\n    select:\n        id\n",
                        chain("flag", " and ", n)
                    ),
                )
            },
            false,
        ),
        (
            "join on",
            1,
            324,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let r = rows\n    inner join r on rows.id == r.id and {}\n    select:\n        a = rows.id\n",
                        chain("rows.id == 1", " and ", n)
                    ),
                )
            },
            false,
        ),
        (
            "aggregate argument",
            1,
            326,
            |n| {
                owner(
                    "query",
                    &format!("    select:\n        s = sum({})\n", chain("id", " + ", n)),
                )
            },
            false,
        ),
        (
            "let value",
            1,
            326,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let k = {}\n    select:\n        v = k\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "group key",
            1,
            326,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let k = {}\n    group by:\n        k\n    select:\n        k\n        c = count()\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "having",
            1,
            325,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    group by:\n        id\n    select:\n        id\n        c = count()\n    having:\n        {}\n",
                        chain("id == 1", " and ", n)
                    ),
                )
            },
            false,
        ),
        (
            "qualify",
            1,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:\n        id\n        r = row_number() window(order by id)\n    qualify:\n        {} == 1\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        // A batch item's `_emit_owner` is one Python frame shallower than a selected owner's.
        (
            "batch where",
            1,
            326,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    where {} == 1\n    select:\n        id\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            true,
        ),
        (
            "batch select",
            0,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:\n        v = ({}) is not None\n",
                        chain("id", " + ", n)
                    ),
                )
            },
            true,
        ),
    ]
}

/// MySQL's edges (the same fixture on a MySQL source): its `_binary` also asks the MySQL cells,
/// whose first `_mysql_float_statement` of a plan walks the plan's items (Python caches it).
/// Signed sums now reach `_checked_int` where the oracle stopped at PIE-B1002, so the
/// integer SELECT chains emit SQL up to one term below the old depth boundary.
fn mysql_realization_edges() -> Vec<Edge> {
    vec![
        (
            "select item",
            0,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:
        v = {}
",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "select comparison",
            0,
            324,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:
        v = {} == 1
",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "float select item",
            0,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:
        v = {}
",
                        chain("ratio", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "where",
            1,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    where {} == 1
    select:
        id
",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "join on",
            1,
            324,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let r = rows
    inner join r on rows.id == r.id and {} == 1
    select:
        a = rows.id
",
                        chain("rows.id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "aggregate argument",
            1,
            326,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    select:
        s = sum({})
",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "let value",
            1,
            326,
            |n| {
                owner(
                    "query",
                    &format!(
                        "    let k = {}
    select:
        v = k
",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "qualify",
            1,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:
        id
        r = row_number() window(order by id)
    qualify:
        {} == 1
",
                        chain("id", " + ", n)
                    ),
                )
            },
            false,
        ),
        (
            "batch select item",
            0,
            325,
            |n| {
                owner(
                    "table",
                    &format!(
                        "    select:
        v = {}
",
                        chain("id", " + ", n)
                    ),
                )
            },
            true,
        ),
    ]
}

#[test]
fn each_site_is_refused_past_the_realization_frames() {
    let dialects = [
        ("postgres", CONTRACT, realization_edges()),
        ("mysql", MYSQL_CONTRACT, mysql_realization_edges()),
    ];
    for (dialect, contract, edges) in dialects {
        for (site, accepted, n, source, batch) in edges {
            for (size, expected) in [(n, (Some(accepted), false)), (n + 1, (Some(1), true))] {
                let kind = if source(1).contains("query result:") {
                    "query"
                } else {
                    "table"
                };
                let text = source(size).replace("postgres.table", &format!("{dialect}.table"));
                let dir = scratch(
                    &format!("site-{dialect}-{}-{size}", site.replace(' ', "-")),
                    &text,
                    true,
                );
                std::fs::write(dir.join("contract.json"), contract).expect("the contract");
                let mut args = vec!["emit-sql", "--project", ".", "--dialect", dialect];
                args.extend(["--emission-contract", "contract.json"]);
                if !batch {
                    args.extend([
                        "--module",
                        "main.pietto",
                        "--kind",
                        kind,
                        "--name",
                        "result",
                    ]);
                } else {
                    args.push("--all");
                }
                assert_eq!(outcome(&dir, &args), expected, "{dialect} {site} at {size}");
            }
        }
    }
}

#[test]
fn a_postgres_emission_is_refused_past_the_realization_bound() {
    for (conjuncts, expected) in [(325, false), (326, true)] {
        let dir = scratch(&format!("emit-{conjuncts}"), &deep_where(conjuncts), true);
        let args = [
            "emit-sql",
            "--project",
            ".",
            "--module",
            "main.pietto",
            "--kind",
            "table",
            "--name",
            "result",
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
        ];
        // The fixture's contract declares no identifier case: PIE-B1004 blocks either way.
        assert_eq!(outcome(&dir, &args), (Some(1), expected), "{conjuncts}");
    }
}

#[test]
fn a_shallow_owner_beside_a_deep_one_is_realized() {
    // The bound is the levels the owner's own plan realizes, not its module's (DV-l5tcli-1).
    let source = deep_where(340)
        + "\nquery selected:\n    from rows\n    select:\n        selected_id = id\n";
    let dir = scratch("emit-beside", &source, true);
    let emit = |kind, name| {
        [
            "emit-sql",
            "--project",
            ".",
            "--module",
            "main.pietto",
            "--kind",
            kind,
            "--name",
            name,
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
        ]
    };
    assert_eq!(outcome(&dir, &emit("query", "selected")), (Some(0), false));
    assert_eq!(outcome(&dir, &emit("table", "result")), (Some(1), true));
}
