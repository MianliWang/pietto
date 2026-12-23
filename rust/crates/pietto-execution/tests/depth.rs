//! `compile_query` and `execute` (`postgres_rows`, an unopened handle: no I/O) at 0.2.3's depth
//! edges, per expression site: `tests/fixtures/depth/edges.tsv` holds the oracle's outcome at n
//! and n + 1 with the source's sha256 (`tools/capbound4/vectors.py`; both calls at a script's top
//! level, CPython 3.13.13).
//! The compile entry's emission runs 4 Python frames above `emit-sql --project`'s, so its semantic
//! and realization frame bounds come 1-2 levels later than the CLI's; past
//! `MAX_EXPRESSION_DEPTH` the compiled build refuses (PIE-R1004) before any frame bound, so no
//! execution refuses for depth (and no 0.2.3 path reaches `_specialize`: every template is
//! compiled). One over-refusal, `OVER`.
//! `tests/fixtures/depth/callers.tsv` holds the same pairs at each site's edge for a caller deeper
//! than a script's top level or under another recursion limit (`tools/apidepth/edge.py`), which
//! pietto-native passes as `compile_query_at`'s frames.
#![cfg(unix)]
#![allow(clippy::arc_with_non_send_sync)] // the public classes hold caller values (Python objects)

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use pietto_execution::execution::_access::{
    ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::Failure;
use pietto_execution::execution::{_handle, _query};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;
use sha2::{Digest, Sha256};

const HEAD: &str = include_str!("fixtures/depth/head.pietto");
const CONFIG: &str = include_str!("fixtures/depth/pietto.toml");
const CONTRACT: &str = include_str!("fixtures/depth/contract.json");
static EDGES: LazyLock<String> = LazyLock::new(|| public(include_str!("fixtures/depth/edges.tsv")));
static CALLERS: LazyLock<String> =
    LazyLock::new(|| public(include_str!("fixtures/depth/callers.tsv")));

/// The vectors with the public word of the one private label they hold.
fn public(vectors: &str) -> String {
    vectors.replace(
        "COMPILED_EXPRESSION_EXPANSION",
        "internal_compiled_expression_expansion",
    )
}

/// The vectors where Rust refuses one level before 0.2.3 (blueprint 3.5 allows only that):
/// `on.band` is `stage2/lanes/R-CPY.md`'s R-capbound3-1 (the frame model's ON walk), here on the
/// compile entry (0.2.3 n 490, Rust 489).
const OVER: &[(&str, usize)] = &[("on.band", 490)];

/// emitdepth2's `site.kind` shapes (`stage2/prep/emitdepth2/shapes.py`, with capbound3's joined
/// and `let` sites): the owner `result`'s kind and its source at size `n`.
fn shape(shape: &str, n: usize) -> (&'static str, String) {
    let (site, kind) = shape.split_once('.').expect("site.kind");
    let c = if site == "on" || site.starts_with('j') {
        "rows.id"
    } else {
        "id"
    };
    let chain = |item: &str, op: &str| vec![item; n].join(op);
    let e = match kind {
        "plus" => chain(c, " + "),
        "flit" => [c.replace("id", "ratio")]
            .into_iter()
            .chain(vec!["1.5".to_owned(); n - 1])
            .collect::<Vec<_>>()
            .join(" + "),
        "conj" => chain(&format!("{c} == 1"), " and "),
        "band" => chain("flag", " and "),
        "cmp" => format!("{} == 1", chain(c, " + ")),
        "isnull" => format!("({}) is not None", chain(c, " + ")),
        _ => panic!("kind {kind}"),
    };
    let t = "table result:\n    from rows\n";
    let q = "query result:\n    from rows\n";
    let j = "query result:\n    from rows\n    let r = rows\n    inner join r on rows.id == r.id\n";
    let window = "        r = row_number() window(";
    let (owner, body) = match site {
        "sel" | "selb" => ("table", format!("{t}    select:\n        v = {e}\n")),
        "where" => (
            "table",
            format!("{t}    where {e}\n    select:\n        id\n"),
        ),
        "on" => (
            "query",
            format!(
                "{q}    let r = rows\n    inner join r on rows.id == r.id and {e}\n    select:\n        a = rows.id\n"
            ),
        ),
        "agg" => ("query", format!("{q}    select:\n        s = sum({e})\n")),
        "letv" => (
            "query",
            format!("{q}    let k = {e}\n    select:\n        v = k\n"),
        ),
        "group" => (
            "query",
            format!(
                "{q}    let k = {e}\n    group by:\n        k\n    select:\n        k\n        c = count()\n"
            ),
        ),
        "having" => (
            "query",
            format!(
                "{q}    group by:\n        id\n    select:\n        id\n        c = count()\n    having:\n        {e}\n"
            ),
        ),
        "order" => (
            "query",
            format!("{q}    select:\n        id\n    order by:\n        {e}\n"),
        ),
        "part" => (
            "query",
            format!("{q}    select:\n        id\n{window}partition by {e} order by id)\n"),
        ),
        "word" => (
            "query",
            format!("{q}    select:\n        id\n{window}order by {e})\n"),
        ),
        "qualify" => (
            "table",
            format!(
                "{t}    select:\n        id\n{window}order by id)\n    qualify:\n        {e}\n"
            ),
        ),
        "jwhere" => (
            "query",
            format!("{j}    where {e}\n    select:\n        a = rows.id\n"),
        ),
        "jsel" => ("query", format!("{j}    select:\n        v = {e}\n")),
        "jorder" => (
            "query",
            format!("{j}    select:\n        a = rows.id\n    order by:\n        {e}\n"),
        ),
        "jqualify" => (
            "query",
            format!(
                "{j}    select:\n        a = rows.id\n        k = row_number() window(order by rows.id)\n    qualify:\n        {e}\n"
            ),
        ),
        "jhaving" => (
            "query",
            format!(
                "{j}    group by:\n        rows.id\n    select:\n        id = rows.id\n        c = count()\n    having:\n        {e}\n"
            ),
        ),
        "lwhere" => (
            "query",
            format!(
                "query result:\n    let w:\n        from rows\n        where {e}\n        select:\n            id\n    from rows\n    let o = w\n    cross join o\n    select:\n        id\n        oid = o.id\n"
            ),
        ),
        _ => panic!("site {site}"),
    };
    (owner, format!("{HEAD}{body}"))
}

fn project(name: &str, source: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("depth")
        .join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("pietto.toml"), CONFIG).unwrap();
    std::fs::write(root.join("contract.json"), CONTRACT).unwrap();
    std::fs::write(root.join("main.pietto"), source).unwrap();
    root
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `call.py`'s record of a failure: the six fields, `None` as `null`.
fn failure(f: &Failure) -> String {
    let field = |v: &Option<String>| v.clone().unwrap_or_else(|| "null".to_owned());
    [
        "RequestRejected".to_owned(),
        f.code.clone(),
        f.category.clone(),
        field(&f.detail),
        field(&f.phase),
        field(&f.sqlstate),
        field(&f.cause),
    ]
    .join(" ")
}

/// The outcomes of `compile_query` (from `frames` below a script's top level) and (when it
/// compiled) `execute` as `call.py` records them with `FULL=1`, space-joined.
fn outcome(frames: usize, shape_name: &str, policy: &str, n: usize) -> (String, String) {
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let (owner, source) = shape(shape_name, n);
    let root = project(&format!("{shape_name}-{policy}-{n}-{frames}"), &source);
    let s = |text: &str| Value::Str(PyStr::from(text));
    let supported: Vec<_> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let compiled = _query::compile_query_at(
        frames,
        &s(root.to_str().unwrap()),
        &s("main.pietto"),
        &s(owner),
        &s("result"),
        &s("postgres"),
        &s("contract.json"),
        &s(policy),
        &[],
        &supported,
    );
    let _ = std::fs::remove_dir_all(&root);
    let query = match compiled {
        Ok(query) => query,
        Err(_query::CompileQueryError::CompileRejected(e)) => {
            let text = [
                "CompileRejected",
                &e.status,
                &sha(&e.emission),
                &sha(e.text.as_bytes()),
            ];
            return (text.join(" "), "null".to_owned());
        }
        Err(_query::CompileQueryError::RequestRejected(e)) => {
            return (failure(&e.failure), "null".to_owned());
        }
    };
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: Value::Int(5432_i64.into()),
        database: s("app"),
        user: s("r"),
        password: s("p"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })));
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("public"), s("pg_catalog")]),
            verify_keys: pietto_execution::py::Value::Bool(false),
        },
    )));
    let executed = match _handle::execute(
        &Value::Object(Instance::CompiledQuery(query)),
        &s("postgres_rows"),
        &access,
        &premise,
        &Value::Object(Instance::ExecutionLimits(Arc::new(
            ExecutionLimits::default(),
        ))),
        &s("stable"),
        &Value::None,
        &Value::None,
        &supported,
    ) {
        Ok(handle) => {
            handle.close();
            "ok".to_owned()
        }
        Err(e) => failure(&e.failure),
    };
    ("ok".to_owned(), executed)
}

/// 0.2.3 rejected arithmetic in both window key sites with PIE-S2103.
/// They now reach the same realization depth check as a projected row value.
/// The diagnostic spans the script, so changing n changes the JSON bytes.
fn window_depth_limit(site: &str, n: usize) -> String {
    let source = shape(site, n).1;
    let last = source.lines().last().unwrap();
    let message = "Semantic analysis recursion limit exceeded while processing source.";
    let text =
        format!("pietto.sql-emission.v1 BLOCKED\nmain.pietto:1:1 PIE-S2006 error: {message}");
    let emission = format!(
        concat!(
            r#"{{"artifact":null,"blockers":[],"cli_errors":[],"diagnostics":[{{"code":"PIE-S2006","#,
            r#""location":{{"column":1,"end_column":{},"end_line":{},"line":1,"path":"main.pietto"}},"#,
            r#""message":"{}","severity":"error","suggestion":null}}],"format":"pietto.sql-emission.v1","status":"BLOCKED"}}"#,
            "\n"
        ),
        last.len() + 1,
        source.lines().count(),
        message,
    );
    format!(
        "CompileRejected BLOCKED {} {}",
        sha(emission.as_bytes()),
        sha(text.as_bytes())
    )
}

/// The vector `line`'s difference from the oracle, if any.
fn differs(line: &str) -> Option<String> {
    let cells: Vec<&str> = line.split('\t').collect();
    let [shape_name, policy, n, source, cq, ex] = cells[..] else {
        panic!("{line}")
    };
    let n = n.parse().unwrap();
    assert_eq!(
        sha(shape(shape_name, n).1.as_bytes()),
        source,
        "{shape_name} {n}"
    );
    let got = outcome(0, shape_name, policy, n);
    let window = (matches!(shape_name, "part.plus" | "word.plus") && n == 492)
        .then(|| window_depth_limit(shape_name, n));
    let cq = window.as_deref().unwrap_or(cq);
    // An over-refused vector gets the oracle's refusal one level later, byte for byte.
    let (cq, ex) = if OVER.contains(&(shape_name, n)) {
        let next = format!("{shape_name}\t{policy}\t{}\t", n + 1);
        let line = EDGES.lines().find(|line| line.starts_with(&next));
        let cells: Vec<&str> = line.expect("the n + 1 vector").split('\t').collect();
        (cells[4], cells[5])
    } else {
        (cq, ex)
    };
    ((got.0.as_str(), got.1.as_str()) != (cq, ex))
        .then(|| format!("{shape_name} {policy} {n}: {got:?}, oracle ({cq}, {ex})"))
}

/// The `callers.tsv` pair's (n, n + 1) differences from the oracle. The frames are pietto-native's
/// `caller_frames`: the caller's below a script's top level plus 1000 less the limit (`-`: 1000).
/// Where that is negative (a limit past 1000 + the caller's frames) Rust's bounds stay at 1000's,
/// so it refuses at n too (R-CPY R-apidepth-1); at `OVER`'s sites it gives n + 1's refusal at n.
fn caller_differs(pair: &[&str]) -> Vec<String> {
    let cells = |line: &str| -> Vec<String> { line.split('\t').map(str::to_owned).collect() };
    let (low, high) = (cells(pair[0]), cells(pair[1]));
    let [shape_name, policy, extra, limit, n, ..] = &low[..] else {
        panic!("{low:?}")
    };
    let limit: i64 = if limit == "-" {
        1000
    } else {
        limit.parse().unwrap()
    };
    let deeper = extra.parse::<i64>().unwrap() + 1000 - limit;
    let frames = usize::try_from(deeper).unwrap_or(0);
    let n: usize = n.parse().unwrap();
    let mut differ = Vec::new();
    for (size, row) in [(n, &low), (n + 1, &high)] {
        assert_eq!(&row[4], &size.to_string(), "{low:?} pairs with {high:?}");
        assert_eq!(
            sha(shape(shape_name, size).1.as_bytes()),
            row[5],
            "{shape_name} {size}"
        );
        let got = outcome(frames, shape_name, policy, size);
        let lower = size == n;
        let same = if lower && matches!(shape_name.as_str(), "part.plus" | "word.plus") {
            got.0 == window_depth_limit(shape_name, size) && got.1 == row[7]
        } else if lower && deeper < 0 {
            got.0.starts_with("CompileRejected ") && got.1 == "null"
        } else if lower && OVER.iter().any(|(over, _)| over == shape_name) {
            (got.0.as_str(), got.1.as_str()) == (high[6].as_str(), high[7].as_str())
        } else {
            (got.0.as_str(), got.1.as_str()) == (row[6].as_str(), row[7].as_str())
        };
        if !same {
            differ.push(format!(
                "{shape_name} {policy} frames {frames} {size}: {got:?}, oracle ({}, {})",
                row[6], row[7]
            ));
        }
    }
    differ
}

/// `check` of each item, four at a time on 512 MiB threads (as pietto-native runs both calls on
/// `on_command_stack`'s): every difference.
fn each<T: Sync>(items: &[T], check: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(items.len().div_ceil(4))
            .map(|chunk| {
                std::thread::Builder::new()
                    .stack_size(512 << 20)
                    .spawn_scoped(scope, || chunk.iter().flat_map(&check).collect::<Vec<_>>())
                    .expect("a 512 MiB thread")
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("no panic"))
            .collect()
    })
}

#[test]
fn each_site_matches_the_oracle_at_its_depth_edges() {
    let lines: Vec<&str> = EDGES
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    let differ = each(&lines, |line| differs(line).into_iter().collect());
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn a_deeper_caller_or_another_limit_moves_each_edge_as_in_the_oracle() {
    let lines: Vec<&str> = CALLERS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    let pairs: Vec<&[&str]> = lines.chunks(2).collect();
    let differ = each(&pairs, |pair| caller_differs(pair));
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// Window keys share the compiled expansion bound and the `sel.plus`
/// realization edges. Check both sides at several caller depths.
#[test]
fn computed_window_keys_reach_the_row_expression_limits() {
    let sites = [
        ("part.plus", "preserve"),
        ("part.plus", "bind-safe"),
        ("word.plus", "preserve"),
        ("word.plus", "bind-safe"),
    ];
    let expansion = "RequestRejected PIE-R1004 QUERY_NOT_EXECUTABLE internal_compiled_expression_expansion null null CompiledError";
    let differ = each(&sites, |&(site, policy)| {
        let mut failures = Vec::new();
        let cases = [
            (0, 256, "ok".to_owned(), "ok"),
            (0, 257, expansion.to_owned(), "null"),
            (0, 326, expansion.to_owned(), "null"),
            (0, 327, window_depth_limit(site, 327), "null"),
            (2, 325, expansion.to_owned(), "null"),
            (2, 326, window_depth_limit(site, 326), "null"),
            (10, 323, expansion.to_owned(), "null"),
            (10, 324, window_depth_limit(site, 324), "null"),
        ];
        for (frames, n, compile, execute) in cases {
            let got = outcome(frames, site, policy, n);
            if got.0 != compile || got.1 != execute {
                failures.push(format!(
                    "{site} {policy} frames {frames} {n}: {got:?}, expected ({compile}, {execute})"
                ));
            }
        }
        failures
    });
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// A caller at the recursion limit or past it (the shell itself would raise there): the bounds
/// saturate, nothing panics.
#[test]
fn a_caller_at_the_limit_refuses_without_panicking() {
    let got = each(&[1000_usize, usize::MAX], |&frames| {
        vec![outcome(frames, "where.conj", "preserve", 10).0]
    });
    assert!(
        got.iter().all(|cq| cq.starts_with("CompileRejected ")),
        "{got:?}"
    );
}
