//! `compile_query` and `execute` (`postgres_rows`, an unopened handle: no I/O) at 0.2.3's depth
//! edges, per expression site: `tests/fixtures/depth/edges.tsv` holds the oracle's outcome at n
//! and n + 1 with the source's sha256 (`tools/capbound4/vectors.py`; both calls at a script's top
//! level, CPython 3.13.13).
//! The compile entry's emission runs 4 Python frames above `emit-sql --project`'s, so its semantic
//! and realization frame bounds come 1-2 levels later than the CLI's. 0.2.3's compiled build
//! refused an expression of more than 256 levels (PIE-R1004) that emission verified; it takes each
//! now (`public`), so no execution refuses for depth (and no 0.2.3 path reaches `_specialize`:
//! every template is compiled). One over-refusal, `OVER`.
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

/// The vectors, with success where 0.2.3 refused to compile what it had verified.
fn public(vectors: &str) -> String {
    let refused = "RequestRejected PIE-R1004 QUERY_NOT_EXECUTABLE COMPILED_EXPRESSION_EXPANSION null null CompiledError\tnull";
    assert!(vectors.contains(refused));
    vectors.replace(refused, "ok\tok")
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
            format!("{q}    select:\n        id\n{window}order by {e}, id)\n"),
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
    // A window over single rows needs an order without ties.
    let head = if body.contains("window(") {
        HEAD.replacen("source ", "    id_key = unique(id)\nsource ", 1)
    } else {
        HEAD.to_owned()
    };
    (owner, format!("{head}{body}"))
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
        &Value::Str(pyvalue::PyStr::from("v2")),
        &[],
        &supported,
        None,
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
            verify: pietto_execution::py::Value::Str("trust".into()),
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

/// The computed key sites and their size at the depth edge. 0.2.3 rejected arithmetic in both
/// window keys with PIE-S2103 and in an ORDER BY key with PIE-B1003.
/// They now reach the same realization depth check as a projected row value.
const KEYS: &[(&str, usize)] = &[
    ("part.plus", 492),
    ("word.plus", 492),
    ("order.plus", 492),
    ("jorder.plus", 491),
];

/// The same for `having`, where 0.2.3 rejected arithmetic with PIE-S2327 and a qualified group key
/// with PIE-S2325.
const HAVING: &[(&str, usize)] = &[
    ("having.cmp", 491),
    ("having.isnull", 492),
    ("jhaving.conj", 489),
];

/// The size at the depth edge of a site that 0.2.3 rejected at every size.
fn admitted_since(site: &str) -> Option<usize> {
    let mut sites = KEYS.iter().chain(HAVING);
    sites.find(|(name, _)| *name == site).map(|(_, size)| *size)
}

/// The diagnostic spans the script, so changing n changes the JSON bytes.
fn key_depth_limit(site: &str, n: usize) -> String {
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
    let key = (admitted_since(shape_name) == Some(n)).then(|| key_depth_limit(shape_name, n));
    let cq = key.as_deref().unwrap_or(cq);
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
        let same = if lower && admitted_since(shape_name).is_some() {
            got.0 == key_depth_limit(shape_name, size) && got.1 == row[7]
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

/// Computed keys share the `sel.plus` realization edges: compile_query takes each size that
/// emission verifies. Check both sides at several caller depths.
#[test]
fn computed_keys_reach_the_row_expression_limits() {
    let sites: Vec<_> = (KEYS.iter().map(|(site, _)| (*site, 0)))
        .chain([("having.cmp", 1)])
        .flat_map(|(site, test)| [(site, "preserve", test), (site, "bind-safe", test)])
        .collect();
    let differ = each(&sites, |&(site, policy, test)| {
        let mut failures = Vec::new();
        // The comparison around the sum in `having` is one level more.
        let limit = |n| key_depth_limit(site, n - test);
        let cases = [
            (0, 257, "ok".to_owned(), "ok"),
            (0, 326, "ok".to_owned(), "ok"),
            (0, 327, limit(327), "null"),
            (2, 325, "ok".to_owned(), "ok"),
            (2, 326, limit(326), "null"),
            (10, 323, "ok".to_owned(), "ok"),
            (10, 324, limit(324), "null"),
        ];
        for (frames, n, compile, execute) in cases {
            let got = outcome(frames, site, policy, n - test);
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

/// What `count` grew by while `compile_query` accepted the project of `source`.
fn work(name: &str, source: &str, count: fn() -> usize) -> usize {
    let before = count();
    let refused = compile(name, source);
    assert_eq!(refused, None, "{name}");
    count() - before
}

/// The text of `compile_query`'s refusal of the project of `source`, or None.
fn compile(name: &str, source: &str) -> Option<String> {
    let root = project(name, source);
    let s = |text: &str| Value::Str(PyStr::from(text));
    let supported: Vec<_> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let compiled = _query::compile_query(
        &s(root.to_str().unwrap()),
        &s("main.pietto"),
        &s("query"),
        &s("result"),
        &s("postgres"),
        &s("contract.json"),
        &s("preserve"),
        &supported,
    );
    let _ = std::fs::remove_dir_all(&root);
    match compiled {
        Ok(_) => None,
        Err(_query::CompileQueryError::CompileRejected(e)) => Some(e.text.to_string()),
        Err(_query::CompileQueryError::RequestRejected(e)) => Some(failure(&e.failure)),
    }
}

/// `HEAD`, whose rows have a key.
fn keyed_head() -> String {
    HEAD.replace(
        "    ratio: Float\n",
        "    ratio: Float\n    key = unique(id)\n",
    )
}

/// `line` for each number below `n`.
fn lines(n: usize, line: impl Fn(usize) -> String) -> String {
    (0..n).map(line).collect()
}

/// `aggregates` largest values over a JOIN of `joins` relations.
fn joined_aggregates(kind: &str, joins: usize, aggregates: usize) -> String {
    format!(
        "query result:\n    from rows\n{}{}    group by rows.text\n    select:\n        \
         text = rows.text\n{}",
        lines(joins, |i| format!("    let x{i} = rows\n")),
        lines(joins, |i| format!(
            "    {kind} join x{i} on rows.id == x{i}.id\n"
        )),
        lines(aggregates, |i| format!(
            "        m{i} = max(x{}.id)\n",
            i % joins
        )),
    )
}

/// A chain of `n` values, each the last one twice, of which `vN` is the end.
fn doubled(first: &str, n: usize, join: &str, output: &str, key: &str) -> String {
    let source = format!(
        "query result:\n    from rows\n{}    let v0 = {first}\n{}    group by {key}\n    select:\n        {output}\n",
        if join.is_empty() {
            String::new()
        } else {
            format!("    let other = rows\n{join}")
        },
        lines(n, |i| format!("    let v{} = v{i} - v{i}\n", i + 1)),
    );
    source.replace("vN", &format!("v{n}"))
}

/// For the rows that each JOIN can leave without a partner, an aggregate asks for the condition of
/// each JOIN, so twice the JOINs is four times the visits: the way from a condition through the
/// JOINs to its field is followed once, not again for each question.
#[test]
fn compile_query_repeats_no_work_for_each_join_or_aggregate() {
    let visits = |joins: usize| {
        let source = format!("{}{}", keyed_head(), joined_aggregates("left", joins, 6));
        work(&format!("work-{joins}"), &source, || {
            let calls = pietto_semantic::forge_counters::calls();
            *calls.get("_CompiledAnswers.describe").unwrap_or(&0)
        })
    };
    let (some, more) = (visits(6), visits(12));
    assert!(more < 5 * some, "{some} -> {more} visits");
}

/// What the JOINs prove by themselves is proved once for all aggregates over them, and what two
/// aggregates have in common once for each two sets of input rows that aggregates read: one set in
/// an accepted query. So twice the JOINs with twice the aggregates, which are four times the pairs
/// and eight times an aggregate's questions about two JOINs, are up to four times the work, in the
/// project's analysis, its plan and both checks of the compiled query, and also in a refused one.
/// After FULL JOINs it is somewhat more: a dependency there names every input before the JOIN.
#[test]
fn compile_query_proves_nothing_again_for_each_aggregate() {
    // Each with the most that twice the query may multiply it by, whatever the query is.
    const STEPS: [(&str, usize); 4] = [
        ("ProjectGrainFactorSet.matches_mask", 4),
        ("ProjectJoinGrainFactorIdentity.hash", 5),
        ("grain_dependency_closure", 2),
        ("join_rows.expression_values", 5),
    ];
    let filtered = |n: usize| {
        let tests = lines(n, |i| format!(" and (x{i}.id > {i} or x{i}.id is None)"));
        joined_aggregates("left", n, n).replace(
            "    group by",
            &format!("    where rows.id > 0{tests}\n    group by"),
        )
    };
    let repeated = |n: usize| {
        let query = joined_aggregates("inner", n, n).replace("max(", "sum(");
        query
            .replace("rows.id == x", "rows.flag == x")
            .replace(".id\n", ".flag\n")
    };
    type Source<'a> = &'a dyn Fn(usize) -> String;
    let shapes: [(&str, usize, Source<'_>); 6] = [
        ("inner", 4, &|n| joined_aggregates("inner", n, n)),
        ("alone", 2, &|n| joined_aggregates("inner", 4, n)),
        ("left", 4, &|n| joined_aggregates("left", n, n)),
        ("full", 5, &|n| joined_aggregates("full", n, n)),
        ("filtered", 4, &filtered),
        ("refused", 4, &repeated),
    ];
    let mut faster = Vec::new();
    for (name, factor, source) in shapes {
        let counts = |n: usize| {
            let calls = pietto_semantic::forge_counters::calls;
            let before = calls();
            let refusal = compile(
                &format!("aggregates-{name}-{n}"),
                &format!("{}{}", keyed_head(), source(n)),
            );
            let refused = refusal.is_some_and(|text| text.contains("PIE-S2333"));
            assert_eq!(refused, name == "refused", "{name}");
            let after = calls();
            STEPS.map(|(step, _)| after.get(step).unwrap_or(&0) - before.get(step).unwrap_or(&0))
        };
        let (some, more) = (counts(8), counts(16));
        for (((step, most), some), more) in STEPS.iter().zip(some).zip(more) {
            if more * 4 > some * factor.min(*most) * 5 {
                faster.push(format!("{name}: {step} {some} -> {more}"));
            }
        }
    }
    assert!(faster.is_empty(), "{}", faster.join("\n"));
}

/// A JOIN of `n` grouped relations, with a total of each.
fn grouped_joins(n: usize) -> String {
    format!(
        "{}query result:\n    from g0\n{}    select:\n        flag = g0.flag\n{}",
        lines(n, |i| format!(
            "table g{i}:\n    from rows\n    where id > {i}\n    group by flag\n    \
             select:\n        flag\n        x = sum(id)\n\n"
        )),
        lines(n - 1, |i| format!(
            "    inner join g{0} on g0.flag == g{0}.flag\n",
            i + 1
        )),
        lines(n, |i| format!("        x{i} = g{i}.x\n")),
    )
}

/// After n JOINs about n * n functional dependencies hold, each with up to n columns. Nothing
/// reads those of these JOINs, so none is computed: twice the relations have twice the facts.
#[test]
fn compile_query_computes_no_dependency_that_nothing_reads() {
    let dependencies = |n: usize| {
        let source = format!("{}{}", keyed_head(), grouped_joins(n));
        work(&format!("dependencies-{n}"), &source, || {
            let calls = pietto_semantic::forge_counters::calls();
            *calls
                .get("ProjectIROutputValueFD.__post_init__")
                .unwrap_or(&0)
        })
    };
    let (some, more) = (dependencies(8), dependencies(16));
    assert!(
        some > 0 && more <= 2 * some,
        "{some} -> {more} dependencies"
    );
}

/// A query of twice the size makes the compiler visit about twice the records and nodes; twice
/// the JOINs is up to four times, as each JOIN carries the columns of all those before it.
#[test]
fn compile_query_work_grows_no_faster_than_the_query() {
    use pietto_project_base::_project::project_compiled_schema::visits::count;
    type Source = fn(usize) -> String;
    let shapes: [(&str, usize, Source); 14] = [
        ("grouped-joins", 4, grouped_joins),
        ("joined-aggregates", 4, |n| joined_aggregates("inner", n, n)),
        ("outer-aggregates", 4, |n| joined_aggregates("left", n, n)),
        ("aggregates", 2, |n| joined_aggregates("inner", 4, n)),
        ("windows", 2, |n| {
            let window = "row_number() window(partition by flag order by id)";
            let windows = lines(n, |i| format!("        w{i} = {window}\n"));
            format!("query result:\n    from rows\n    select:\n        id\n{windows}")
        }),
        ("stages", 2, |n| {
            format!(
                "table s0:\n    from rows\n    select:\n        id\n\n{}query result:\n    \
                 from s{n}\n    select:\n        id\n",
                lines(n, |i| format!(
                    "table s{}:\n    from s{i}\n    where id > {i}\n    select:\n        id\n\n",
                    i + 1
                )),
            )
        }),
        ("lets", 2, |n| {
            format!(
                "query result:\n    from rows\n{}    select:\n        id\n{}",
                lines(n, |i| format!("    let v{i} = id + {i}\n")),
                lines(n, |i| format!("        x{i} = v{i}\n")),
            )
        }),
        // Each reads the last one twice: 2^n paths over n values.
        ("doubled-sum", 4, |n| {
            doubled("id", n, "", "x = sum(vN)", "rows.flag")
        }),
        ("doubled-branch", 4, |n| {
            doubled("id", n, "", "x = max(vN if id > 1 else None)", "rows.flag")
        }),
        ("doubled-key", 4, |n| {
            doubled("2", n, "", "x = count()", "vN")
        }),
        ("doubled-join", 4, |n| {
            let join = "    left join other on rows.id == other.id\n";
            doubled("other.id", n, join, "x = max(vN)", "rows.flag")
        }),
        // A measure over a path is computed apart, by the same groups.
        ("doubled-merged", 4, |n| {
            let join = "    left join other on rows.id == other.id\n";
            let output = "vN\n        rows.twins.total";
            format!(
                "model rows:\n    twins = rows on twins.id == rows.id\n    total = sum(id)\n\n{}",
                doubled("rows.id", n, join, output, "vN")
            )
        }),
        ("unions", 2, |n| {
            let names: Vec<_> = (0..n).map(|i| format!("u{i}")).collect();
            format!(
                "{}table u:\n    union all {}\n\nquery result:\n    from u\n    select:\n        id\n",
                lines(n, |i| format!(
                    "table u{i}:\n    from rows\n    where id == {i}\n    select:\n        id\n\n"
                )),
                names.join(", "),
            )
        }),
        ("any", 2, |n| {
            let tests: Vec<_> = (0..n)
                .map(|i| format!("any(o.id == rows.id and o.id == {i} for o in rows)"))
                .collect();
            let tests = tests.join(" or ");
            format!("query result:\n    from rows\n    where {tests}\n    select:\n        id\n")
        }),
    ];
    let faster: Vec<_> = (shapes.iter())
        .filter_map(|&(name, factor, source)| {
            let visits = |n: usize| {
                let source = format!("{}{}", keyed_head(), source(n));
                let read = || count() + pietto_ast::ast_nodes::nodes_read();
                work(&format!("{name}-{n}"), &source, read)
            };
            // 2^20 paths stand out from the rest of the work.
            let n = if name.starts_with("doubled") { 10 } else { 8 };
            let (some, more) = (visits(n), visits(2 * n));
            (more * 4 > some * factor * 5).then(|| format!("{name}: {some} -> {more}"))
        })
        .collect();
    assert!(faster.is_empty(), "{}", faster.join("\n"));
}
