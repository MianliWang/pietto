//! `tests/test_execution_refinement.py` (base `c32efdd`), the `now()` page rows: every `now()`
//! read of an R2 page binds the one statement time, a `now()` that R2 does not read is refused,
//! and each read charges the contract's parameter limit. The fixture is `_pietto_execution_
//! refinement.live_refinement` over `now_project` (`_pietto_execution_api.write_temporal_example`'s
//! files, recorded by `stage2/prep/l5fp-exec2/dump_fixtures.py` as `temporal_example`). Python's
//! `python_route(monkeypatch)` selects its own route; this crate has one.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use indexmap::IndexMap;
use pietto_exec::_project::project_execution_template::{bind_values, named_values};
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, retained_requirements};
use pietto_exec::_project::project_refinement::{
    _prepare_refinement, _readable_first_page, RefinedQuery, TieRefinement,
};
use pietto_exec::_project::project_refinement_rendering::{UseOwnerValue, render};
use pietto_exec::_project::project_refinement_verification::{
    _page_coordinates, _placeholders, page_syntax, verify_native,
};
use pietto_exec::py::ArtifactFields;
use pietto_execution::execution::_query::{Template, compile_query};
use pietto_execution::py::Value;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::json::Value as Json;
use pyvalue::{PyInt, PyStr};

/// `_pietto_execution_refinement.CLOCK`.
const CLOCK: &str = "2026-11-13 10:00:00.123456";

/// `write_temporal_example(directory)`'s `main.pietto`.
const MAIN: &str = "shape Item:\n    id: Int\n    label: Text\n    id_key = unique(id)\n    stamp: Timestamp\n    \
opt: Timestamp | None\n\nsource items: Item = postgres.table(\"fixture.items\")\n\n\
table active_items:\n    from items\n    where id > 1\n    select:\n        id\n        label\n";
/// Its `contract.json`.
const CONTRACT: &str = r#"{"format": "pietto.emission-contract.v1", "target": {"family": "postgres", "release": "18.6"}, "sources": [{"selector": {"module": "main.pietto", "kind": "source", "name": "items"}, "relation": {"namespace": "fixture", "name": "items"}, "scan": "relation_rows", "fields": [{"ordinal": 0, "name": "id", "column": "item_id", "representation": {"storage": {"kind": "pg_int8"}, "nullable": false, "domain": {"kind": "int_range", "min": "0", "max": "100"}}}, {"ordinal": 1, "name": "label", "column": "item_label", "representation": {"storage": {"kind": "pg_text"}, "nullable": false, "domain": {"kind": "text", "max_characters": 64, "encoding": "UTF8", "collation": "C", "padding": "NO PAD"}}}, {"ordinal": 2, "name": "stamp", "column": "item_stamp", "representation": {"storage": {"kind": "pg_timestamp", "fractional_seconds": 6}, "nullable": false, "domain": {"kind": "timestamp"}}}, {"ordinal": 3, "name": "opt", "column": "item_opt", "representation": {"storage": {"kind": "pg_timestamp", "fractional_seconds": 6}, "nullable": true, "domain": {"kind": "timestamp"}}}], "premises": [{"key": "row_domain_matches", "scope": "source", "value": true}, {"key": "read_only_object", "scope": "source", "value": true}]}], "environment": [{"key": "client_encoding", "scope": "statement", "value": "UTF8"}, {"key": "operator_environment", "scope": "statement", "value": "builtin_only"}, {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}, {"key": "parameter_protocol", "scope": "statement", "value": "postgres_extended"}]}"#;
/// Its `pietto.toml`.
const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";

/// One `NOW_READS` entry: (shape, text, parameters).
type NowRead = (&'static str, &'static str, &'static [(&'static str, i64)]);

/// `NOW_READS`.
const NOW_READS: [NowRead; 5] = [
    (
        "where",
        "table snap:\n    from items\n    where stamp <= now()\n    select:\n        id\n",
        &[],
    ),
    (
        "two_reads",
        "table snap:\n    from items\n    select:\n        id\n        seen = now()\n        again = now()\n",
        &[],
    ),
    (
        "comparison_item",
        "table snap:\n    from items\n    select:\n        id\n        late = stamp <= now()\n",
        &[],
    ),
    // Original parameters before and after the read keep their text order.
    (
        "parameters",
        "query snap(low: Int, high: Int):\n    from items\n    where id > low and stamp <= now() and id < high\n    select:\n        id\n",
        &[("low", 1), ("high", 9)],
    ),
    (
        "upstream",
        "query a:\n    from items\n    select:\n        id\n        seen = now()\ntable snap:\n    from a\n    select:\n        id\n        seen\n",
        &[],
    ),
];

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// `now_project(directory, text)`: the temporal example plus `text`, with `contract` as its
/// `contract.json`.
fn now_project(text: &str, contract: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-l5fp-exec2-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("project dir");
    for (name, body) in [
        ("pietto.toml", CONFIG.to_owned()),
        ("contract.json", contract.to_owned()),
        ("main.pietto", MAIN.to_owned() + text),
    ] {
        std::fs::write(root.join(name), body).expect("project file");
    }
    root
}

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn clock() -> PyValue {
    PyValue::Str(PyStr::from(CLOCK))
}

/// `supported_compatibility()`.
fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

/// `live_refinement(project, name, kind=, parameters=)`, for the target of its contract.
fn live_refinement(
    project: &Path,
    name: &str,
    kind: &str,
    parameters: &[(&str, i64)],
) -> Result<Arc<RefinedQuery>, Raised> {
    let contract = std::fs::read_to_string(project.join("contract.json")).expect("contract.json");
    let family = if contract.contains(r#""family": "mysql""#) {
        "mysql"
    } else {
        "postgres"
    };
    let values = (parameters.iter()).map(|(k, v)| (*k, PyValue::Int(PyInt::from(*v))));
    refinement(project, name, (kind, family, "preserve"), values.collect())
}

/// The R2 refinement of the compiled live query, a (kind, dialect, literal policy), bound to its
/// literal values and `parameters`, without preparation's last first-page check.
fn refinement(
    project: &Path,
    name: &str,
    (kind, dialect, policy): (&str, &str, &str),
    parameters: Vec<(&str, PyValue)>,
) -> Result<Arc<RefinedQuery>, Raised> {
    let query = compile_query(
        &s(project.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s(kind),
        &s(name),
        &s(dialect),
        &s("contract.json"),
        &s(policy),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("compile_query {name}"));
    let Template::Live(template) = &query._template else {
        panic!("a live template")
    };
    // `(s, s.original.site.position.literal.value)` per slot.
    let literals: Vec<_> = (template.slots.iter())
        .map(|slot| {
            let value = match (&slot.original, template.artifact.fields()) {
                (Slot::Compiled(s), _) => s.site.position.literal.value.clone(),
                (Slot::Project(s), ArtifactFields::Project(a)) => {
                    (&a.arena.get(s.site.position.literal).value).into()
                }
                (Slot::Project(_), ArtifactFields::Compiled(_)) => panic!("a project slot"),
            };
            (slot.clone(), value)
        })
        .collect();
    let supplied: IndexMap<String, PyValue> = (parameters.into_iter())
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let named = named_values(template, (!supplied.is_empty()).then_some(&supplied))?;
    let binding = bind_values(template, &literals, Some(&named))?;
    let inputs: Vec<_> = (binding.artifact.fields().sources().iter())
        .map(|source| R2SourceInput {
            namespace: source.namespace.clone(),
            name: source.name.clone(),
            provider: "provider".to_owned(),
            version: "v1".to_owned(),
            revision: "r1".to_owned(),
            registry_namespace: source.namespace.clone(),
            registry_name: "registry".to_owned(),
            definition: "SELECT 1".to_owned(),
            token_columns: vec!["id".to_owned()],
            role: "pietto_query".to_owned(),
            provider_guarantee: "retained".to_owned(),
        })
        .collect();
    let requirements = retained_requirements(&binding.artifact, &inputs)?;
    _prepare_refinement(
        &binding.artifact,
        &requirements,
        &Arc::new(TieRefinement::default()),
        None,
        Some(binding.clone()),
    )
}

/// `frontier(query)`: 7, or the nearest bound, per page coordinate.
fn frontier(query: &RefinedQuery) -> Vec<PyValue> {
    (_page_coordinates(query).iter())
        .map(|c| {
            let bound = |key: &str| -> i64 {
                let (_, value) = (c.domain.iter())
                    .find(|(k, _)| k == key)
                    .unwrap_or_else(|| panic!("{key}"));
                let Json::Str(text) = value else {
                    panic!("{key}: {value:?}")
                };
                text.as_str().expect("UTF-8").parse().expect("int")
            };
            PyValue::Int(PyInt::from(bound("min").max(bound("max").min(7))))
        })
        .collect()
}

/// `pytest.raises(ValueError, match="^<message>$")`.
fn check(result: Result<impl Sized, Raised>, message: &str) {
    match result {
        Ok(_) => panic!("no exception raised: {message}"),
        Err(raised) => {
            assert_eq!(raised.class, "ValueError", "{raised:?}");
            assert_eq!(raised.message, message, "{raised:?}");
        }
    }
}

/// `repr(value)` for comparisons (`PyValue` has no `PartialEq`).
fn debug(value: &PyValue) -> String {
    format!("{value:?}")
}

/// tests/test_execution_refinement.py::test_r2_pages_bind_one_statement_clock_for_every_now_read
///
/// Python's last case passes `_guards=object()`: render's `_guards` is
/// `Option<&GuardStatement>` (type-enforced: no stand-in object exists); a real guard statement
/// with a clock is refused by the same first check (`clock.is_some() && _guards.is_some()`).
#[test]
fn test_r2_pages_bind_one_statement_clock_for_every_now_read() {
    for (shape, text, parameters) in NOW_READS {
        let kind = if parameters.is_empty() {
            "table"
        } else {
            "query"
        };
        let project = now_project(text, CONTRACT);
        let query = live_refinement(&project, "snap", kind, parameters).expect(shape);
        let originals = query.original.fields().parameter_uses().len();
        let start = frontier(&query);
        for start in [None, Some(start.as_slice())] {
            let (statement, controls) = page_syntax(&query, start, 2).expect("page");
            let statement = Arc::new(statement);
            let native = render(&statement, &query.original, &controls, None, Some(&clock()))
                .expect("render");
            let index = originals + controls.len() + 1;
            let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
            let clocks: Vec<_> = native.uses.iter().filter(|u| u.domain == "clock").collect();
            assert!(!sql.contains("statement_timestamp"), "{shape}");
            assert_eq!(
                sql.matches(&format!("CAST(${index} AS pg_catalog.timestamp)"))
                    .count(),
                clocks.len(),
                "{shape}"
            );
            assert!(!clocks.is_empty(), "{shape}");
            for u in &clocks {
                assert_eq!(u.index, index as i64, "{shape}");
                assert!(matches!(u.owner, UseOwnerValue::Index(0)), "{shape}");
                assert_eq!(debug(&u.value), debug(&clock()), "{shape}");
            }
            let arguments: Vec<_> = native.arguments.iter().map(debug).collect();
            assert_eq!(arguments[index - 1..], [debug(&clock())], "{shape}");
            assert_eq!(
                arguments.iter().filter(|a| **a == debug(&clock())).count(),
                1
            );
            assert_eq!(
                _placeholders(&statement).expect("placeholders").len(),
                native.uses.len()
            );
            verify_native(&native, &query, start, Some(2), Some(&clock())).expect(shape);
            let later = PyValue::Str(PyStr::from("2026-11-13 10:00:01.0"));
            check(
                verify_native(&native, &query, start, Some(2), Some(&later)),
                "REFINEMENT_PARAMETER_VALUE",
            );
            check(
                verify_native(&native, &query, start, Some(2), None),
                "REFINEMENT_STATEMENT_CLOCK",
            );
            check(
                render(&statement, &query.original, &controls, None, None),
                "REFINEMENT_STATEMENT_CLOCK",
            );
        }
    }
}

/// tests/test_execution_refinement.py::test_a_statement_clock_needs_a_now_read_that_r2_reads,
/// which stands in any value of the query.
#[test]
fn test_a_statement_clock_needs_a_now_read() {
    let project = now_project(
        "table plain:\n    from items\n    select:\n        id\n\
         table day:\n    from items\n    select:\n        id\n        day = date_of(now())\n\
         table unread:\n    from day\n    select:\n        id\n",
        CONTRACT,
    );
    let plain = live_refinement(&project, "plain", "table", &[]).expect("plain");
    let (statement, controls) = page_syntax(&plain, None, 2).expect("page");
    let statement = Arc::new(statement);
    check(
        render(&statement, &plain.original, &controls, None, Some(&clock())),
        "REFINEMENT_STATEMENT_CLOCK",
    );
    let native = render(&statement, &plain.original, &controls, None, None).expect("render");
    check(
        verify_native(&native, &plain, None, Some(2), Some(&clock())),
        "REFINEMENT_STATEMENT_CLOCK",
    );
    let day = live_refinement(&project, "day", "table", &[]).expect("day");
    let (statement, controls) = page_syntax(&day, None, 2).expect("page");
    let native = render(
        &Arc::new(statement),
        &day.original,
        &controls,
        None,
        Some(&clock()),
    )
    .expect("render");
    let read = verify_native(&native, &day, None, Some(2), Some(&clock()));
    assert!(read.is_ok(), "{read:?}");
    // No SQL holds the `now()` of a column that nothing reads.
    let unread = live_refinement(&project, "unread", "table", &[]).expect("unread");
    _readable_first_page(&unread).expect("a page without a clock");
}

/// A page writes a header parameter as the emitted SQL does wherever it stands, and binds its
/// value there: in a list, as the LIMIT and as an argument of a window function.
#[test]
fn a_page_takes_a_header_parameter_at_every_place() {
    let project = now_project(
        "query first(low: Int, shift: Int, most: Int):\n    from items\n    \
         where id in (low, 7) or id > low\n    select:\n        id\n        \
         before = lag(id, shift) window(order by id)\n    order by id\n    limit most\n",
        CONTRACT,
    );
    let values = [("low", 3), ("shift", 2), ("most", 5)];
    let query = live_refinement(&project, "first", "query", &values).expect("first");
    let (statement, controls) = page_syntax(&query, None, 9).expect("page");
    let native = render(&Arc::new(statement), &query.original, &controls, None, None);
    let native = native.expect("render");
    let read = verify_native(&native, &query, None, Some(9), None);
    assert!(read.is_ok(), "{read:?}");
    let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
    let emitted = match query.original.fields() {
        ArtifactFields::Project(a) => &a.rendered.sql,
        ArtifactFields::Compiled(a) => &a.rendered.sql,
    };
    let emitted = String::from_utf8(emitted.clone()).expect("UTF-8");
    let limit = &emitted[emitted.rfind(" LIMIT ").expect("a LIMIT")..];
    assert!(sql.contains(limit), "{limit}: {sql}");
    assert!(sql.contains(" AS pg_catalog.int4)) OVER ("), "{sql}");
    let sent: Vec<i64> = (native.arguments.iter())
        .map(|value| match value {
            PyValue::Int(n) => n.decimal_unlimited().parse().expect("an i64"),
            _ => panic!("an Int"),
        })
        .collect();
    assert_eq!(sent, [3, 2, 5, 9], "{sql}");
    _readable_first_page(&query).expect("the form of the emitted SQL");
}

/// A page binds the header parameter that gives the offset of a frame, which can be 0.
#[test]
fn a_page_takes_a_header_parameter_as_a_frame_offset() {
    for frame in [
        "rows reach preceding",
        "rows between reach following and unbounded following",
        "groups between reach preceding and reach following",
    ] {
        let project = now_project(
            &format!(
                "query framed(reach: Int):\n    from items\n    select:\n        id\n        \
                 near = first_value(id) window(order by id {frame})\n"
            ),
            CONTRACT,
        );
        for reach in [0, 2] {
            let values = [("reach", reach)];
            let query = live_refinement(&project, "framed", "query", &values).expect(frame);
            let (statement, controls) = page_syntax(&query, None, 9).expect("page");
            let native = render(&Arc::new(statement), &query.original, &controls, None, None);
            let mut native = native.expect(frame);
            let read = verify_native(&native, &query, None, Some(9), None);
            assert!(read.is_ok(), "{frame}: {read:?}");
            let sent: Vec<_> = native.arguments.iter().map(debug).collect();
            let expected = [reach, 9].map(|n| debug(&PyValue::Int(PyInt::from(n))));
            assert_eq!(sent, expected, "{frame}");
            _readable_first_page(&query).expect(frame);
            let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
            native.sql = sql.replacen("$1", "$2", 1).into_bytes();
            assert_ne!(native.sql, sql.into_bytes(), "{frame}");
            let read = verify_native(&native, &query, None, Some(9), None);
            assert!(read.is_err(), "{frame}");
        }
    }
}

/// A page costs as much for each bound value however many there are, so a list of bound values takes
/// about as long as one of literals.
#[test]
fn a_page_of_many_bound_values_takes_as_long_as_one_of_literals() {
    let list: Vec<String> = (0..2000).map(|n| n.to_string()).collect();
    let text = format!(
        "query listed:\n    from items\n    where id in ({})\n    select:\n        id\n",
        list.join(", ")
    );
    let project = now_project(&text, CONTRACT);
    let query = |policy| {
        let listed = ("query", "postgres", policy);
        refinement(&project, "listed", listed, Vec::new()).expect(policy)
    };
    let page = |query: &RefinedQuery, uses| {
        let started = std::time::Instant::now();
        let (statement, controls) = page_syntax(query, None, 9).expect("page");
        let native = render(&Arc::new(statement), &query.original, &controls, None, None);
        let native = native.expect("render");
        verify_native(&native, query, None, Some(9), None).expect("read");
        assert_eq!(native.uses.len(), uses);
        started.elapsed()
    };
    let (literals, bound) = (query("preserve"), query("bind-safe"));
    // In turns, so that other tests slow both alike.
    let times: Vec<_> = (0..5)
        .map(|_| (page(&literals, 1), page(&bound, 2001)))
        .collect();
    let literals = times.iter().map(|time| time.0).min().expect("a time");
    let bound = times.iter().map(|time| time.1).min().expect("a time");
    assert!(
        bound < 5 * literals,
        "{bound:?} bound, {literals:?} as literals"
    );
}

/// tests/test_execution_refinement.py::test_each_now_read_charges_the_parameter_limit
#[test]
fn test_each_now_read_charges_the_parameter_limit() {
    let prepared = |parameters: Option<usize>| {
        let contract = match parameters {
            None => CONTRACT.to_owned(),
            Some(n) => {
                let open = CONTRACT.strip_suffix("]}").expect("environment last");
                format!(
                    r#"{open}, {{"key": "resource_limits", "scope": "statement", "value": {{"parameters": {n}}}}}]}}"#
                )
            }
        };
        live_refinement(
            &now_project(NOW_READS[1].1, &contract),
            "snap",
            "table",
            &[],
        )
    };
    let query = prepared(None).expect("open");
    let start = frontier(&query);
    let (statement, controls) = page_syntax(&query, Some(&start), 2).expect("page");
    let largest = render(
        &Arc::new(statement),
        &query.original,
        &controls,
        None,
        Some(&clock()),
    )
    .expect("render")
    .uses
    .len();
    prepared(Some(largest)).expect("fits");
    check(prepared(Some(largest - 1)), "REFINEMENT_RESOURCE_LIMIT");
}

/// R2 reads the SQL of a grouped Float `sum` and `avg`, whose calls and `+ 0.0` its first page
/// holds, and no other SQL there.
#[test]
fn a_page_of_float_totals_is_read() {
    let opt = r#""storage": {"kind": "pg_timestamp", "fractional_seconds": 6}, "nullable": true, "domain": {"kind": "timestamp"}"#;
    let float = r#""storage": {"kind": "pg_float8"}, "nullable": true, "domain": {"kind": "finite_float", "format": "binary64"}"#;
    assert_eq!(CONTRACT.matches(opt).count(), 1);
    let project = now_project(
        "table totals:\n    from items\n    group by id\n    select:\n        id\n        \
         total = sum(opt)\n        mean = avg(opt)\n",
        &CONTRACT.replace(opt, float),
    );
    let main = project.join("main.pietto");
    let text = std::fs::read_to_string(&main).expect("main.pietto");
    std::fs::write(&main, text.replace("opt: Timestamp", "opt: Float")).expect("main.pietto");
    let query = live_refinement(&project, "totals", "table", &[]).expect("totals");
    let (statement, controls) = page_syntax(&query, None, 2).expect("page");
    let mut native =
        render(&Arc::new(statement), &query.original, &controls, None, None).expect("render");
    verify_native(&native, &query, None, Some(2), None).expect("a page of totals");
    let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
    assert_eq!(sql.matches(") + 0.0").count(), 2, "{sql}");
    assert_eq!(sql.matches(" + 0.0) / COUNT(").count(), 1, "{sql}");
    native.sql = sql.replacen(") + 0.0", ") + 0.5", 1).into_bytes();
    check(
        verify_native(&native, &query, None, Some(2), None),
        "REFINEMENT_NATIVE_SQL",
    );
}

/// R2 reads the SQL of a grouped Float `min` and `max` on both targets, each with the ` + 0e0`
/// that gives it one zero, and no page without it. An extreme of another type has none.
#[test]
fn a_page_of_float_extremes_is_read() {
    let contract = CONTRACT.replace(
        r#""storage": {"kind": "pg_timestamp", "fractional_seconds": 6}, "nullable": true, "domain": {"kind": "timestamp"}"#,
        r#""storage": {"kind": "pg_float8"}, "nullable": true, "domain": {"kind": "finite_float", "format": "binary64"}"#,
    );
    let mysql = [
        (
            r#""family": "postgres", "release": "18.6""#,
            r#""family": "mysql", "release": "8.4.12""#,
        ),
        ("pg_int8", "my_bigint"),
        ("pg_float8", "my_double"),
        (
            r#""kind": "pg_text"}"#,
            r#""kind": "my_varchar", "length": 64}"#,
        ),
        (
            r#""encoding": "UTF8", "collation": "C""#,
            r#""encoding": "utf8mb4", "collation": "utf8mb4_0900_bin""#,
        ),
        ("pg_timestamp", "my_datetime"),
        (r#""value": "UTF8""#, r#""value": "utf8mb4""#),
        ("quoted_exact", "lower_case_table_names=0"),
        ("postgres_extended", "mysql_prepared"),
    ]
    .iter()
    .fold(contract.clone(), |text, (from, to)| text.replace(from, to));
    for (contract, source) in [(contract, "postgres"), (mysql, "mysql")] {
        let project = now_project(
            "table ends:\n    from items\n    group by id\n    select:\n        id\n        \
             low = min(opt)\n        high = max(opt)\n        first = min(stamp)\n",
            &contract,
        );
        let main = project.join("main.pietto");
        let text = std::fs::read_to_string(&main).expect("main.pietto");
        let text = text.replace("opt: Timestamp", "opt: Float");
        std::fs::write(
            &main,
            text.replace("postgres.table", &format!("{source}.table")),
        )
        .expect("main.pietto");
        let query = live_refinement(&project, "ends", "table", &[]).expect("ends");
        let (statement, controls) = page_syntax(&query, None, 2).expect("page");
        let mut native =
            render(&Arc::new(statement), &query.original, &controls, None, None).expect("render");
        verify_native(&native, &query, None, Some(2), None).expect("a page of extremes");
        let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
        assert_eq!(sql.matches(") + 0e0").count(), 2, "{sql}");
        native.sql = sql.replacen(") + 0e0", ")", 1).into_bytes();
        check(
            verify_native(&native, &query, None, Some(2), None),
            "REFINEMENT_NATIVE_SQL",
        );
    }
}

/// A page reads an index in order, for its MAX or for the order of its keys, and MySQL then looks
/// a zero up by its bits: the page writes a test of a Float for zero as the emitter does, and its
/// reader takes no other text for it.
#[test]
fn a_mysql_page_tests_a_float_for_zero_by_value() {
    let field = |ordinal: u8, name: &str, nullable: bool, representation: &str| {
        format!(
            r#"{{"ordinal": {ordinal}, "name": "{name}", "column": "{name}", "representation": {{"nullable": {nullable}, {representation}}}}}"#
        )
    };
    let int = r#""storage": {"kind": "my_bigint"}, "domain": {"kind": "int_range", "min": "0", "max": "100"}"#;
    let float = r#""storage": {"kind": "my_double"}, "domain": {"kind": "finite_float", "format": "binary64"}"#;
    let fields = [
        field(0, "id", false, int),
        field(1, "x", true, float),
        field(2, "y", true, float),
    ];
    let contract = [
        r#"{"format": "pietto.emission-contract.v1", "target": {"family": "mysql", "release": "8.4.12"}, "sources": [{"selector": {"module": "main.pietto", "kind": "source", "name": "items"}, "relation": {"namespace": "fixture", "name": "items"}, "scan": "relation_rows", "fields": ["#,
        &fields.join(", "),
        r#"], "premises": [{"key": "row_domain_matches", "scope": "source", "value": true}, {"key": "read_only_object", "scope": "source", "value": true}]}], "environment": [{"key": "client_encoding", "scope": "statement", "value": "utf8mb4"}, {"key": "operator_environment", "scope": "statement", "value": "builtin_only"}, {"key": "identifier_case", "scope": "statement", "value": "lower_case_table_names=0"}, {"key": "parameter_protocol", "scope": "statement", "value": "mysql_prepared"}]}"#,
    ]
    .concat();
    let zero = "CAST(0.0e0 AS DOUBLE)";
    let bounds = format!("`s0`.`x` >= {zero} AND `s0`.`x` <= {zero}");
    let plain = format!("`s0`.`x` = {zero}");
    let (listed, bound) = (
        "`s0`.`x` IN (CAST(? AS DOUBLE), NULL)",
        "`s0`.`x` = CAST(? AS DOUBLE)",
    );
    let wanted = || vec![("wanted", PyValue::Float(-0.0))];
    let rows = "    select:\n        id\n";
    let highest = "    select:\n        high = max(id)\n";
    for (condition, body, policy, parameters, written, plain) in [
        ("x == 0.0", rows, "preserve", vec![], &*bounds, &*plain),
        ("x == 0.0", highest, "preserve", vec![], &bounds, &plain),
        (
            "id > 1 and x == 0.0",
            highest,
            "preserve",
            vec![],
            &bounds,
            &plain,
        ),
        ("x == 0.0", rows, "bind-safe", vec![], listed, bound),
        ("x == wanted", rows, "preserve", wanted(), listed, bound),
        ("x == wanted", highest, "preserve", wanted(), listed, bound),
        (
            "x == y",
            rows,
            "preserve",
            vec![],
            "`s0`.`x` >= `s0`.`y` AND `s0`.`x` <= `s0`.`y` AND `s0`.`x` + 0e0 = `s0`.`y` + 0e0",
            "`s0`.`x` = `s0`.`y`",
        ),
        // No zero is compared, or no row is kept for the equality.
        (
            "x == 5.0",
            highest,
            "preserve",
            vec![],
            "`s0`.`x` = CAST(5.0e0 AS DOUBLE)",
            "",
        ),
        (
            "x != 0.0",
            highest,
            "preserve",
            vec![],
            "`s0`.`x` <> CAST(0.0e0 AS DOUBLE)",
            "",
        ),
    ] {
        let (kind, header) = match parameters.is_empty() {
            true => ("table", "table found:"),
            false => ("query", "query found(wanted: Float):"),
        };
        let project = now_project("", &contract);
        let text = format!(
            "shape Item:\n    id: Int\n    x: Float | None\n    y: Float | None\n\n\
             source items: Item = mysql.table(\"fixture.items\")\n\n\
             {header}\n    from items\n    where {condition}\n{body}"
        );
        std::fs::write(project.join("main.pietto"), text).expect("main.pietto");
        let query = refinement(&project, "found", (kind, "mysql", policy), parameters)
            .unwrap_or_else(|raised| panic!("{condition}: {raised:?}"));
        let first = frontier(&query);
        for start in [None, Some(first.as_slice())] {
            let (statement, controls) = page_syntax(&query, start, 2).expect("page");
            let mut native = render(&Arc::new(statement), &query.original, &controls, None, None)
                .expect("render");
            verify_native(&native, &query, start, Some(2), None).expect(condition);
            let sql = String::from_utf8(native.sql.clone()).expect("UTF-8");
            assert_eq!(sql.matches(written).count(), 1, "{condition}: {sql}");
            if !plain.is_empty() {
                native.sql = sql.replace(written, plain).into_bytes();
                check(
                    verify_native(&native, &query, start, Some(2), None),
                    "REFINEMENT_NATIVE_SQL",
                );
            }
        }
    }
}
