//! The row verifiers' False branch against the oracle (queue Q9): for the first case of every
//! corpus `project/<group>` (both families), every VERIFIED row or JOIN emission of every owner,
//! `verify_row_bytes` of the rendered SQL and of one-byte mutants, and
//! `verify_row_generated_requirements` of the generated denominator and of one-item mutants
//! (dropped, duplicated, swapped with the next). Fixture: `tools/emit3/dump_verification_mutants.py`
//! (oracle 191f0eed), which also holds the mutant positions this file rebuilds. The queries of
//! `O_result_sharing/order_limit_self_join` and `S_set_boundaries/distinct_operand`, which read a
//! relation that MySQL stores twice, are dropped from it by hand: each read now selects all rows of
//! that relation by its name, which the oracle's mutants do not hold.
//! Last, the spaces that keep MySQL from binding one value for another, against the writer's and
//! mutants.

#![allow(clippy::arc_with_non_send_sync)] // the emission types are not Send/Sync

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionArtifactBase, EmissionOutcome,
};
use pietto_emit::_project::project_sql_emission_ast::{
    GeneratedRequirement, OriginalRequirement, RowBody, RowColumn, RowValueColumn, SQLRowQuery,
    Subject, Unit,
};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_rendering::{
    RenderedSQL, RenderingEvent, render_row_sql,
};
use pietto_emit::_project::project_sql_emission_rows::{
    Realization, RowValue, SQLBlockRead, SQLOperation, StageColumn, decimal_cast,
};
use pietto_emit::_project::project_sql_emission_verification::{
    verify_project_sql_emission, verify_row_bytes, verify_row_generated_requirements,
    verify_sql_bytes,
};
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome, SQLRowQueryOrCompiledSQLQuery,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_semantic::semantic::decimal_types::DecimalType;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(pairs) if pairs.iter().any(|(key, _)| *key == Key::Str(PyStr::from(name))))
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> usize {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn bools(value: &Value) -> Vec<bool> {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
        .iter()
        .map(|item| matches!(item, Value::Bool(true)))
        .collect()
}

/// At most `count` evenly spaced positions in `0..length` (the dump's `positions`).
fn positions(length: usize, count: usize) -> Vec<usize> {
    let step = (length / count).max(1);
    (0..length).step_by(step).take(count).collect()
}

fn byte_mutants(sql: &[u8]) -> Vec<Vec<u8>> {
    let mut mutants: Vec<Vec<u8>> = positions(sql.len(), 16)
        .into_iter()
        .map(|p| {
            let mut mutant = sql.to_vec();
            mutant[p] ^= 1;
            mutant
        })
        .collect();
    for p in positions(sql.len(), 4) {
        let mut mutant = sql.to_vec();
        mutant.remove(p);
        mutants.push(mutant);
    }
    mutants
}

/// The same requirement object again (Python keeps one object twice).
fn again(item: &GeneratedRequirement) -> GeneratedRequirement {
    GeneratedRequirement {
        kind: item.kind.clone(),
        subject: item.subject.clone(),
        rule: item.rule.clone(),
        premises: item.premises.clone(),
        evidence: item.evidence.clone(),
    }
}

fn generated_mutants(items: &[GeneratedRequirement]) -> Vec<Vec<GeneratedRequirement>> {
    let copy = |range: &[GeneratedRequirement]| range.iter().map(again).collect::<Vec<_>>();
    let at = positions(items.len(), 6);
    let mut mutants = Vec::new();
    for &i in &at {
        let mut mutant = copy(&items[..i]);
        mutant.extend(copy(&items[i + 1..]));
        mutants.push(mutant);
    }
    for &i in &at {
        let mut mutant = copy(&items[..=i]);
        mutant.extend(copy(&items[i..]));
        mutants.push(mutant);
    }
    for &i in at.iter().filter(|&&i| i + 1 < items.len()) {
        let mut mutant = copy(items);
        mutant.swap(i, i + 1);
        mutants.push(mutant);
    }
    mutants
}

#[test]
fn row_verifiers_refuse_the_oracle_mutants() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verification_mutants.jsonl");
    let data = std::fs::read_to_string(&path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verification_mutants");
    let _ = std::fs::remove_dir_all(&base);
    let (mut artifacts, mut verdicts, mut failures) = (0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if has(&record, "role") {
            continue;
        }
        let project = s(get(&record, "project"));
        let root = base.join(number.to_string());
        let Value::Object(files) = get(&record, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let family = s(get(&record, "family"));
        let policy = match s(get(&record, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            failures.push(format!("{project}: no emission context"));
            continue;
        };
        let Value::Array(expected) = get(&record, "artifacts") else {
            panic!("artifacts")
        };
        for item in expected {
            artifacts += 1;
            let owner = int(get(item, "owner"));
            let outcome = _emit_owner(&context, &context.owners[owner], &family, policy, false);
            let Outcome::EmissionOutcome(outcome) = outcome else {
                failures.push(format!("{project} owner {owner}: not an emission outcome"));
                continue;
            };
            let Some(base) = outcome.artifact.as_ref().and_then(|a| a.base()) else {
                failures.push(format!("{project} owner {owner}: {}", outcome.status));
                continue;
            };
            assert!(matches!(base.ast, Q::SQLRowQuery(_) | Q::SQLJoinQuery(_)));
            let ast = &*base.arena;
            let rendered = &base.rendered;
            let mut found = vec![verify_row_bytes(ast, &base.ast, rendered).expect("verdict")];
            for sql in byte_mutants(&rendered.sql) {
                let mutant = RenderedSQL {
                    ast: base.ast.clone(),
                    sql,
                    events: rendered.events.clone(),
                    expression_ranges: rendered.expression_ranges.clone(),
                };
                found.push(verify_row_bytes(ast, &base.ast, &mutant).expect("verdict"));
            }
            let want = bools(get(item, "bytes"));
            if found != want {
                failures.push(format!(
                    "{project} owner {owner} bytes:\n  want {want:?}\n  got  {found:?}"
                ));
            }
            verdicts += found.len();
            let generated = &base.generated_requirements;
            let request = Arc::clone(&base.request);
            let mut found = Vec::new();
            for items in std::iter::once(generated.iter().map(again).collect())
                .chain(generated_mutants(generated))
            {
                let verdict = verify_row_generated_requirements(ast, &request, &base.ast, &items);
                found.push(verdict.unwrap_or(false));
            }
            let want = bools(get(item, "requirements"));
            if found != want {
                failures.push(format!(
                    "{project} owner {owner} requirements:\n  want {want:?}\n  got  {found:?}"
                ));
            }
            verdicts += found.len();
        }
    }
    eprintln!(
        "verification_mutants: {artifacts} artifacts, {verdicts} verdicts, {} different",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The outcome of `result` in a project of the tables `rows` and `others` (`id: Int`,
/// `key: Int | None`).
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn mysql_artifact(directory: &str, query: &str) -> Arc<EmissionOutcome> {
    project_artifact("mysql", directory, query)
}

/// `mysql_artifact` on either server; for an asof JOIN the tables also have `at: Timestamp | None`,
/// unique with `key`, and for a query that reads one, `ratio: Float`.
fn project_artifact(family: &str, directory: &str, query: &str) -> Arc<EmissionOutcome> {
    project_with(family, directory, query, &[], None)
}

/// `project_artifact` whose rows also hold these Decimal columns: name, precision and scale; and
/// whose key is a Text of the declared `collation` when there is one.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn project_with(
    family: &str,
    directory: &str,
    query: &str,
    decimals: &[(&str, i64, i64)],
    collation: Option<&str>,
) -> Arc<EmissionOutcome> {
    let (release, encoding, storage, case) = if family == "mysql" {
        ("8.4.12", "utf8mb4", "my_bigint", "lower_case_table_names=0")
    } else {
        ("18.6", "UTF8", "pg_int8", "quoted_exact")
    };
    let field = |ordinal: usize, column: &str, nullable: bool| {
        if let (Some(collation), "key") = (collation, column) {
            let storage = match family {
                "mysql" => r#"{"kind":"my_varchar","length":8}"#,
                _ => r#"{"kind":"pg_text"}"#,
            };
            return format!(
                r#"{{"column":"key","name":"key","ordinal":{ordinal},"representation":{{"domain":{{"collation":"{collation}","encoding":"{encoding}","kind":"text","max_characters":8,"padding":"NO PAD"}},"nullable":{nullable},"storage":{storage}}}}}"#
            );
        }
        format!(
            r#"{{"column":"{column}","name":"{column}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":{nullable},"storage":{{"kind":"{storage}"}}}}}}"#
        )
    };
    let timed = query.contains("asof ");
    let time = if family == "mysql" {
        "my_datetime"
    } else {
        "pg_timestamp"
    };
    let at = format!(
        r#",{{"column":"at","name":"at","ordinal":2,"representation":{{"domain":{{"kind":"timestamp"}},"nullable":true,"storage":{{"fractional_seconds":6,"kind":"{time}"}}}}}}"#
    );
    let ratio = format!(
        r#",{{"column":"ratio","name":"ratio","ordinal":2,"representation":{{"domain":{{"format":"binary64","kind":"finite_float"}},"nullable":false,"storage":{{"kind":"{}"}}}}}}"#,
        if family == "mysql" {
            "my_double"
        } else {
            "pg_float8"
        }
    );
    let (at, fields) = if timed {
        (
            at.as_str(),
            "    at: Timestamp | None\n    once = unique(key, at)\n",
        )
    } else if query.contains("ratio") {
        (ratio.as_str(), "    ratio: Float\n")
    } else {
        ("", "")
    };
    let numeric = if family == "mysql" {
        "my_decimal"
    } else {
        "pg_numeric"
    };
    let more: String = (decimals.iter().enumerate())
        .map(|(at, (column, precision, scale))| {
            let digits = format!(r#""precision":{precision},"scale":{scale}"#);
            format!(
                r#",{{"column":"{column}","name":"{column}","ordinal":{},"representation":{{"domain":{{"kind":"decimal",{digits}}},"nullable":false,"storage":{{"kind":"{numeric}",{digits}}}}}}}"#,
                at + 2
            )
        })
        .collect();
    let declared: String = (decimals.iter())
        .map(|(column, precision, scale)| format!("    {column}: Decimal({precision}, {scale})\n"))
        .collect();
    let source = |name: &str| {
        format!(
            r#"{{"fields":[{},{}{at}{more}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"{name}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"{name}"}}}}"#,
            field(0, "id", false),
            field(1, "key", true)
        )
    };
    // The values of a header parameter are bound.
    let protocol = match (query.contains("query result("), family) {
        (false, _) => "",
        (true, "mysql") => {
            r#",{"key":"parameter_protocol","scope":"statement","value":"mysql_prepared"}"#
        }
        (true, _) => {
            r#",{"key":"parameter_protocol","scope":"statement","value":"postgres_extended"}"#
        }
    };
    let contract = format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"{encoding}"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"{case}"}}{protocol}],"format":"pietto.emission-contract.v1","sources":[{},{}],"target":{{"family":"{family}","release":"{release}"}}}}"#,
        source("rows"),
        source("others")
    );
    let key = collation.map_or("Int", |_| "Text");
    let main = format!(
        "shape Row:\n    id: Int\n    key: {key} | None\n{declared}{fields}    id_key = unique(id)\nsource rows: Row = {family}.table(\"rows\")\nsource others: Row = {family}.table(\"others\")\n{query}"
    );
    emitted(directory, family, &main, &contract)
}

/// The emission of `result` in a new project of one module and its contract, which binds the
/// literals where it states the protocol that carries their values.
fn emitted(directory: &str, family: &str, main: &str, contract: &str) -> Arc<EmissionOutcome> {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(directory);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    for (file, text) in [
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", main),
        ("contract.json", contract),
    ] {
        std::fs::write(root.join(file), text).expect("file");
    }
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .unwrap_or_else(|_| panic!("no emission context: {main}"));
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let policy = if contract.contains("parameter_protocol") {
        ProjectSQLLiteralPolicy::BindSafeLiterals
    } else {
        ProjectSQLLiteralPolicy::PreserveLiterals
    };
    match _emit_owner(&context, owner, family, policy, false) {
        Outcome::EmissionOutcome(outcome) => outcome,
        _ => panic!("not an emission outcome"),
    }
}

/// The VERIFIED artifact of `result` (see `mysql_artifact`).
fn mysql_result(directory: &str, query: &str) -> Arc<dyn EmissionArtifact> {
    result_on("mysql", directory, query)
}

fn result_on(family: &str, directory: &str, query: &str) -> Arc<dyn EmissionArtifact> {
    (project_artifact(family, directory, query).artifact.clone()).expect("VERIFIED")
}

/// `rendered` with another text for each token whose role or whole text is in `forms`, without the
/// token for an empty text, every later range moved; and how many tokens that changed.
fn reformed(rendered: &RenderedSQL, forms: &[(&str, &str)]) -> (RenderedSQL, usize) {
    rewritten(rendered, |_, event| {
        let at = |offset: i64| usize::try_from(offset).expect("offset");
        let token = &rendered.sql[at(event.start)..at(event.end)];
        (forms.iter())
            .find_map(|(of, text)| (*of == event.role || of.as_bytes() == token).then_some(*text))
    })
}

/// `rendered` with the text that `form` gives for a token and its position, as `reformed`.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn rewritten<'a>(
    rendered: &RenderedSQL,
    form: impl Fn(usize, &RenderingEvent) -> Option<&'a str>,
) -> (RenderedSQL, usize) {
    let at = |offset: i64| usize::try_from(offset).expect("offset");
    let end = |sql: &Vec<u8>| i64::try_from(sql.len()).expect("offset");
    let placed = |event: &RenderingEvent, start, end| {
        Arc::new(RenderingEvent {
            kind: event.kind.clone(),
            role: event.role.clone(),
            subject: event.subject.clone(),
            start,
            end,
            origins: event.origins.clone(),
        })
    };
    let (mut sql, mut events, mut count) = (Vec::new(), Vec::new(), 0);
    let mut moved = HashMap::from([(0, 0)]);
    for (position, event) in rendered.events.iter().enumerate() {
        let form = form(position, event);
        count += usize::from(form.is_some());
        let start = end(&sql);
        sql.extend(form.map_or(&rendered.sql[at(event.start)..at(event.end)], str::as_bytes));
        moved.insert(event.end, end(&sql));
        if start < end(&sql) {
            events.push(placed(event, start, end(&sql)));
        }
    }
    let ranges = (rendered.expression_ranges.iter())
        .map(|range| placed(range, moved[&range.start], moved[&range.end]));
    let statement = RenderedSQL {
        ast: rendered.ast.clone(),
        sql,
        events,
        expression_ranges: ranges.collect(),
    };
    (statement, count)
}

/// The early LIMIT counts orders with a match, using exactly the final order and count.
#[test]
fn row_verifier_refuses_a_different_asof_page() {
    let artifact = mysql_result(
        "verification_asof_page",
        "query result:\n    from rows\n    let o = others\n    asof inner join o on rows.key == o.key and rows.at >= o.at\n    select id = rows.id, other = o.id\n    order by rows.id desc\n    limit 12\n",
    );
    let base = artifact.base().expect("base");
    let verdict =
        |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
    assert!(verdict(&base.rendered));
    for (old, new) in [
        ("MIN(", "MAX("),
        (" >= ", " > "),
        ("asof_direction", " ASC"),
        ("asof_count", "11"),
        // The first times of the keys of the earlier rows, all of them.
        ("asof_keyed_open", " WHERE NOT EXISTS (SELECT 1 FROM "),
        ("asof_keyed_close", " AND `e`.`id` > 1)"),
    ] {
        let (mutant, changes) = reformed(&base.rendered, &[(old, new)]);
        assert_eq!(changes, 1, "{old}");
        assert!(!verdict(&mutant), "{old}");
    }
}

/// The window of an asof JOIN verifies only with the side of each row in its order, with the
/// joined rows at the last earlier time, and with each None test: without one of them it returns
/// other rows.
#[test]
fn row_verifier_refuses_an_asof_window_that_misses_a_latest_row() {
    for family in ["postgres", "mysql"] {
        for kind in ["left", "inner"] {
            let artifact = result_on(
                family,
                &format!("verification_asof_{family}_{kind}"),
                &format!(
                    "query result:\n    from rows\n    let o = others\n    asof {kind} join o on rows.key == o.key and rows.at >= o.at\n    select id = rows.id, other = o.id\n"
                ),
            );
            let base = artifact.base().expect("base");
            let text = |event: &RenderingEvent| {
                let place = usize::try_from(event.start).expect("start")
                    ..usize::try_from(event.end).expect("end");
                std::str::from_utf8(&base.rendered.sql[place]).expect("UTF-8")
            };
            let verdict =
                |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
            let at = |role: &str, written: &str| {
                (base.rendered.events.iter())
                    .position(|event| event.role == role && text(event) == written)
                    .expect(role)
            };
            assert!(verdict(&base.rendered));
            // `, u.side` of the ORDER BY; `<=` of the bound; ` AND w.t IS NOT NULL`; `m1.key = w.k0 AND `.
            let order = at("asof_window", " ORDER BY ") + 4;
            let present = at("asof_present", " IS NOT NULL");
            let bound = at("asof_operator", " <= ");
            let back = at("join_on", " ON ") + 1;
            let mut mutants = vec![
                (order..order + 4, ""),
                (bound..bound + 1, " < "),
                (present - 4..present + 1, ""),
                (back..back + 8, ""),
            ];
            if (family, kind) == ("postgres", "inner") {
                // An INNER JOIN of PostgreSQL is a LEFT one with this test.
                let matched = at("asof_match_open", " AND CASE WHEN ");
                mutants.push((matched..matched + 5, ""));
            }
            if family == "postgres" {
                // The FULL JOIN has each row of both sides, as no two rows pass its condition.
                let beside = at("asof_union", " FULL JOIN (SELECT ");
                let side = at("asof_side_value", " THEN 1 ELSE 0 END");
                // `m0.key = j.k0 AND `, which tells PostgreSQL how few rows share a time.
                let key = at("asof_union_close", ") AS ") + 3;
                mutants.push((key..key + 8, ""));
                mutants.push((beside..beside + 1, " LEFT JOIN (SELECT "));
                mutants.push((side..side + 1, " THEN 0 ELSE 1 END"));
            }
            for (gone, form) in mutants {
                let width = gone.len();
                let (mutant, changed) =
                    rewritten(&base.rendered, |i, _| gone.contains(&i).then_some(form));
                assert!(
                    changed == width && !verdict(&mutant),
                    "{family} {kind} {gone:?}"
                );
            }
            // Without its bound the window reads every joined row for the same times. PostgreSQL
            // always writes the bound.
            let end = if family == "mysql" {
                "asof_rows_close"
            } else {
                "asof_union_close"
            };
            let bound = at("asof_bound_open", " INNER JOIN (SELECT ")..at(end, ") AS ");
            let (unbounded, _) = rewritten(&base.rendered, |i, _| bound.contains(&i).then_some(""));
            assert_eq!(verdict(&unbounded), family == "mysql", "{family} {kind}");
        }
    }
}

/// PostgreSQL computes the window of an asof JOIN once only as the left side of a LEFT JOIN, with no
/// later test inside, in a stored CTE where a later JOIN reads it. MySQL's window in a chain is
/// bounded by the first relation of the chain, not by the one that it would compute again, or by its
/// own earlier relation where that ends in a LIMIT.
#[test]
fn row_verifier_refuses_an_asof_window_that_the_server_computes_again() {
    let asof = |name: &str, earlier: &str, query: &str| {
        format!(
            "{query}:\n    from {earlier}\n    let {name} = others\n    asof inner join {name} on {earlier}.key == {name}.key and {earlier}.at >= {name}.at\n    select id = {earlier}.id, key = {earlier}.key, at = {earlier}.at, x = {name}.id\n"
        )
    };
    let first = asof("o", "rows", "table first");
    let alone = asof("o", "rows", "query result");
    let joined = format!(
        "{first}query result:\n    from first\n    let q = others\n    inner join q on q.id == first.id\n    select id = first.id\n"
    );
    let chain = format!("{first}{}", asof("p", "first", "query result"));
    let computed = chain.replacen("key = rows.key", "key = rows.key + 1", 1);
    assert_ne!(chain, computed);
    let stored = " AS MATERIALIZED (";
    for (family, name, body, role, written, form) in [
        (
            "postgres",
            "kind",
            &alone,
            "join_kind",
            " LEFT JOIN ",
            " INNER JOIN ",
        ),
        ("postgres", "fence", &alone, "asof_fence", " OFFSET 0", ""),
        (
            "postgres",
            "stored",
            &joined,
            "cte_body_open",
            stored,
            " AS (",
        ),
        (
            "mysql",
            "bound",
            &chain,
            "asof_relation",
            "`rows`",
            "`others`",
        ),
        (
            "mysql",
            "limit",
            &computed,
            "every_row",
            " LIMIT 18446744073709551615",
            "",
        ),
    ] {
        let artifact = result_on(family, &format!("verification_asof_once_{name}"), body);
        let base = artifact.base().expect("base");
        let text = |event: &RenderingEvent| {
            let place = usize::try_from(event.start).expect("start")
                ..usize::try_from(event.end).expect("end");
            std::str::from_utf8(&base.rendered.sql[place]).expect("UTF-8")
        };
        let last = (base.rendered.events.iter())
            .rposition(|event| event.role == role && text(event) == written)
            .expect(name);
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        assert!(verdict(&base.rendered), "{name}");
        let (mutant, changed) = rewritten(&base.rendered, |i, _| (i == last).then_some(form));
        assert!(changed == 1 && !verdict(&mutant), "{name}");
    }
}

/// The emitted JOIN names the tests of its plan's latest-row JOIN: without them it is a plain JOIN,
/// and those of another asof JOIN give the rows of that one.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn verification_refuses_an_asof_join_without_the_latest_rows_of_its_plan() {
    use crate::forge::{Forge, copy_join, emission_issues, forge_artifact, units};
    use pietto_emit::_project::project_sql_emission_joins::JoinBody;
    let artifact = result_on(
        "postgres",
        "verification_asof_latest",
        "table first:\n    from rows\n    let o = others\n    asof left join o on rows.key == o.key and rows.at >= o.at\n    select id = rows.id, key = rows.key, at = rows.at\nquery result:\n    from first\n    let p = others\n    asof left join p on first.key == p.key and first.at >= p.at\n    select id = first.id, other = p.id\n",
    );
    let base = artifact.base().expect("base");
    let joins: Vec<Arc<JoinBody>> = (units(&base.ast).into_iter())
        .filter_map(|unit| match unit {
            Unit::Join(join) if join.latest.is_some() => Some(join),
            _ => None,
        })
        .collect();
    let [first, second] = joins.as_slice() else {
        panic!("{} asof JOINs", joins.len())
    };
    for (latest, issue) in [
        (first.latest.clone(), None),
        (None, Some("plan_ast_correspondence")),
        (second.latest.clone(), Some("plan_ast_correspondence")),
    ] {
        let join = |old: &Arc<JoinBody>, now: &Arc<JoinBody>| {
            Arc::ptr_eq(old, first).then(|| {
                let mut copy = copy_join(now);
                copy.latest.clone_from(&latest);
                Arc::new(copy)
            })
        };
        let forge = Forge {
            join: Some(&join),
            ..Forge::default()
        };
        let issues = emission_issues(&forge_artifact(base, forge));
        assert_eq!(issues.first().copied(), issue);
    }
}

/// Only MySQL has a statement that keeps the latest-row test of an asof JOIN.
#[test]
fn row_verifier_refuses_a_latest_row_test_on_postgres() {
    use pietto_emit::_project::forge_hooks::patch;
    let written = |family: &str, name: &str| {
        let outcome = project_artifact(
            family,
            name,
            "query result:\n    from rows\n    let o = others\n    asof left join o on rows.key == o.key and rows.at >= o.at\n    select id = rows.id, other = o.id\n",
        );
        let base = outcome.artifact.as_ref().and_then(|a| a.base());
        let window = base.map(|base| {
            let sql = std::str::from_utf8(&base.rendered.sql).expect("UTF-8");
            sql.contains(" OVER (")
        });
        (outcome.status.clone(), window)
    };
    let verified = |window| ("VERIFIED".to_owned(), Some(window));
    for family in ["postgres", "mysql"] {
        let name = format!("verification_asof_window_{family}");
        assert_eq!(written(family, &name), verified(true), "{family}");
    }
    let forced: fn() -> bool = || true;
    let _patch = patch("emission.latest_row_tests", forced);
    assert_eq!(
        written("mysql", "verification_asof_test_mysql"),
        verified(false)
    );
    let (status, window) = written("postgres", "verification_asof_test_postgres");
    assert_eq!((status.as_str(), window), ("BLOCKED", None));
}

/// Whether the statement verifies once each of `edits`, the last one first, puts its text in the
/// place of the tokens from one role to another. Tokens without text are gone; the others move.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn verifies_edited(artifact: &dyn EmissionArtifact, edits: &[(&str, &str, &str, &str)]) -> bool {
    let base = artifact.base().expect("base");
    let (ast, rendered) = (&*base.arena, &base.rendered);
    assert!(verify_row_bytes(ast, &base.ast, rendered).expect("verdict"));
    let mut sql = rendered.sql.clone();
    let mut cuts = Vec::new();
    for (first, last, form, text) in edits {
        let event = |role: &str| rendered.events.iter().find(|event| event.role == role);
        let (first, last) = (event(first).expect(first), event(last).expect(last));
        let range =
            usize::try_from(first.start).expect("start")..usize::try_from(last.end).expect("end");
        let written: Vec<u8> = sql.splice(range, text.bytes()).collect();
        assert_eq!(written, form.as_bytes());
        let length = |text: &str| i64::try_from(text.len()).expect("length");
        let cut = length(form) - length(text);
        cuts.push((first.start, last.end, cut));
    }
    let moved = |events: &[Arc<RenderingEvent>]| {
        let at = |offset: i64| {
            let cut = |(_, end, length): &(i64, i64, i64)| if offset >= *end { *length } else { 0 };
            offset - cuts.iter().map(cut).sum::<i64>()
        };
        // A range whose first and last tokens are gone is no range any more.
        let removed = || (cuts.iter()).filter(|(start, end, cut)| end - start == *cut);
        let gone = |event: &RenderingEvent| {
            removed().any(|(start, end, _)| event.start >= *start && event.end <= *end)
                || removed().any(|(start, ..)| event.start == *start)
                    && removed().any(|(_, end, _)| event.end == *end)
        };
        (events.iter())
            .filter(|event| !gone(event))
            .map(|event| {
                Arc::new(RenderingEvent {
                    kind: event.kind.clone(),
                    role: event.role.clone(),
                    subject: event.subject.clone(),
                    start: at(event.start),
                    end: at(event.end),
                    origins: event.origins.clone(),
                })
            })
            .collect::<Vec<_>>()
    };
    let edited = RenderedSQL {
        ast: base.ast.clone(),
        sql,
        events: moved(&rendered.events),
        expression_ranges: moved(&rendered.expression_ranges),
    };
    verify_row_bytes(ast, &base.ast, &edited).expect("verdict")
}

/// Both comparisons and the relation identities must survive independent
/// verification. The cost decision alone establishes none of these.
#[test]
fn row_verifier_checks_both_halves_of_a_statistics_selected_lookup() {
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql;
    use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
    use pietto_emit::_project::project_sql_emission_verification::EmissionVerification;

    thread_local! {
        static CHECKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    fn examine(
        artifact: &Arc<dyn EmissionArtifact>,
        request: &Arc<PreparedEmission>,
    ) -> EmissionVerification {
        let verdict = verify_project_sql_emission(artifact, request);
        let base = artifact.base().expect("base");
        let rendered = &base.rendered;
        let sep = "text_lookup_separator";
        if rendered.events.iter().any(|event| event.role == sep) {
            assert!(verdict.verified());
            assert!(!verifies_edited(
                artifact.as_ref(),
                &[(sep, sep, " AND ", " OR  ")]
            ));
            let sql = std::str::from_utf8(&rendered.sql).expect("UTF-8");
            for (original, changed) in [
                ("`m0`.`key` = `m1`.`key`", "`m0`.`key` = `m0`.`key`"),
                ("`m0`.`key` = `m1`.`key`", "`m0`.`key` < `m1`.`key`"),
                ("utf8mb4_0900_bin = ", "utf8mb4_0900_bin < "),
            ] {
                assert_eq!(sql.matches(original).count(), 1);
                let edited = RenderedSQL {
                    ast: base.ast.clone(),
                    sql: sql.replace(original, changed).into_bytes(),
                    events: rendered.events.clone(),
                    expression_ranges: rendered.expression_ranges.clone(),
                };
                assert!(!verify_row_bytes(&base.arena, &base.ast, &edited).expect("verdict"));
            }
            CHECKED.set(true);
        }
        verdict
    }
    use sha2::{Digest, Sha256};
    let directory = "verification_text_lookup";
    let outcome = project_with(
        "mysql",
        directory,
        "query result:\n    from rows\n    inner join others on rows.key == others.key\n    where rows.id == 1\n    select id = rows.id, other = others.id\n",
        &[],
        Some("utf8mb4_0900_ai_ci"),
    );
    let base = outcome
        .artifact
        .as_ref()
        .and_then(|a| a.base())
        .expect("baseline");
    let sum: String = Sha256::digest(&base.rendered.sql)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let stats = format!(
        r#"{{"format":"pietto.statistics.v1","statement_sha256":"{sum}","collation":"utf8mb4_0900_ai_ci",
        "left":{{"namespace":"app","relation":"rows","column":"key","rows":5,"selected":1,"nulls":0,"distinct":1}},
        "right":{{"namespace":"app","relation":"others","column":"key","rows":30000,"nulls":0,"distinct":30000,"max_frequency":1,"indexed":true}}}}"#
    );
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(directory);
    let _hook = patch(
        "emission.verify_project_sql_emission",
        examine as fn(&Arc<dyn EmissionArtifact>, &Arc<PreparedEmission>) -> EmissionVerification,
    );
    let args = [
        "--project",
        root.to_str().expect("path"),
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        "result",
        "--dialect",
        "mysql",
        "--emission-contract",
        "contract.json",
        "--statistics",
        &stats,
    ]
    .map(PyStr::from);
    let answer = run_project_emit_sql(&args).expect("emission");
    assert_eq!(
        answer.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&answer.stdout)
    );
    assert!(CHECKED.get(), "the test must reach the second rendering");
}

/// A MySQL outer JOIN's ON with an existence test as the renderer writes it verifies; the same
/// statement with the bare test, each later token moved, does not.
#[test]
fn row_verifier_refuses_a_bare_existence_test_in_a_mysql_outer_join() {
    let artifact = mysql_result(
        "verification_outer_existence",
        "query result:\n    from rows\n    let o = others\n    left join o on o.id == rows.id and any(e.id == o.id for e in rows)\n    select id = rows.id, other = o.id\n",
    );
    let edits = [
        ("exists_close", "exists_close", ") <> 0)", ")"),
        ("exists_open", "exists_open", "(EXISTS (", "EXISTS ("),
    ];
    assert!(!verifies_edited(&*artifact, &edits));
}

/// A MySQL CROSS JOIN of a let with LIMIT verifies with the test of its row, and not without it.
#[test]
fn row_verifier_refuses_a_mysql_join_without_the_test_of_its_lateral_row() {
    let artifact = mysql_result(
        "verification_lateral_row",
        "query result:\n    let last:\n        capture rows\n        from others\n        where others.id == rows.id\n        select id\n        limit 1\n    from rows\n    let o = last\n    cross join o\n    select id = rows.id, other = o.id\n",
    );
    let test = " WHERE NULLIF(`m1`.`c0`, `m1`.`c0`) IS NULL";
    let edits = [("lateral_row_open", "lateral_row_close", test, "")];
    assert!(!verifies_edited(&*artifact, &edits));
}

/// A MySQL scalar read of a let with capture lines verifies with the ORDER BY and the LIMIT that
/// choose its row, and without neither.
#[test]
fn row_verifier_refuses_a_mysql_scalar_read_without_the_clauses_that_choose_its_row() {
    let artifact = mysql_result(
        "verification_scalar_choice",
        "query result:\n    let last:\n        capture rows\n        from others\n        where others.key == rows.id\n        select id\n        order by id desc\n        limit 1\n    from rows\n    select id, newest = scalar last.id\n",
    );
    for edit in [
        (
            "order_by",
            "order_direction",
            " ORDER BY `t0`.`c1` DESC",
            "",
        ),
        ("order_direction", "order_direction", " DESC", " ASC"),
        ("limit", "limit_value", " LIMIT 1", ""),
    ] {
        assert!(!verifies_edited(&*artifact, &[edit]), "{edit:?}");
    }
}

/// A MySQL WHERE that tests membership in a let which MySQL stores for each row verifies with the
/// test as the renderer writes it, and not with the bare test, of which MySQL makes a semijoin.
#[test]
fn row_verifier_refuses_a_bare_membership_test_in_rows_that_mysql_stores_for_each_row() {
    let artifact = mysql_result(
        "verification_stored_membership",
        "query result:\n    let last:\n        capture rows\n        from others\n        where others.key == rows.id\n        select id\n        order by id desc\n        limit 1\n    from rows\n    where id in last\n    select id\n",
    );
    let edits = [
        ("in_close", "in_close", ")) <> 0)", "))"),
        ("in_open", "in_open", "((", "("),
    ];
    assert!(!verifies_edited(&*artifact, &edits));
}

/// A MySQL Float `*` or `/` verifies under its guard, neither bare nor, for `/`, with a zero
/// divisor that raises as an underflow does.
#[test]
fn row_verifier_refuses_a_mysql_float_product_or_quotient_without_its_guard() {
    let artifact = |directory: &str, operator: &str| {
        mysql_result(
            directory,
            &format!(
                "query result:\n    from rows\n    select r = Float(id) {operator} Float(key)\n"
            ),
        )
    };
    let (x, y) = ("CAST(`s0`.`id` AS DOUBLE)", "CAST(`s0`.`key` AS DOUBLE)");
    let raise =
        |addend: u8| format!("THEN CAST(9223372036854775807 AS SIGNED) + CAST({addend} AS SIGNED)");
    let small = raise(1);
    let product = format!("CASE WHEN ({x} * {y}) = 0 AND {x} <> 0 AND {y} <> 0 {small} ELSE (");
    let zero = |addend: u8| format!(" = 0 {} ELSE (", raise(addend));
    let quotient = format!(
        "CASE WHEN ({x} / {y}) = 0 AND {x} <> 0 {small} WHEN {x} IS NOT NULL AND {y}{}",
        zero(4)
    );
    let bare = |first, last, close, guard| [(close, close, ") END", ""), (first, last, guard, "")];
    assert!(!verifies_edited(
        &*artifact("verification_float_product", "*"),
        &bare(
            "product_guard_open",
            "product_guard_then",
            "product_guard_close",
            &*product
        )
    ));
    let artifact = artifact("verification_float_quotient", "/");
    assert!(!verifies_edited(
        &*artifact,
        &bare(
            "quotient_guard_open",
            "quotient_guard_zero",
            "quotient_guard_close",
            &*quotient
        )
    ));
    let swapped = [(
        "quotient_guard_zero",
        "quotient_guard_zero",
        &*zero(4),
        &*zero(1),
    )];
    assert!(!verifies_edited(&*artifact, &swapped));
}

/// A MySQL Int `/` verifies under its guard, neither bare nor with a zero divisor that raises as
/// an overflow does; over a guarded dividend it verifies by a DECIMAL divisor alone, since `DIV 1`
/// fails the smallest Int.
#[test]
fn row_verifier_refuses_a_mysql_int_quotient_without_its_guard() {
    let artifact = mysql_result(
        "verification_int_quotient",
        "query result:\n    from rows\n    select r = id / key\n",
    );
    let raise = |addend: u8| {
        format!(
            " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST({addend} AS SIGNED) WHEN "
        )
    };
    let guard = format!(
        "CASE WHEN `s0`.`key` = 0 AND `s0`.`id`{}`s0`.`key` = 1 THEN `s0`.`id` ELSE (",
        raise(5)
    );
    let bare = [
        ("division_guard_close", "division_guard_close", ") END", ""),
        ("division_guard_open", "division_guard_else", &*guard, ""),
    ];
    let when = "division_guard_when";
    let swapped = [(when, when, &*raise(5), &*raise(1))];
    for edits in [&bare[..], &swapped[..]] {
        assert!(!verifies_edited(&*artifact, edits));
    }
    let chain = mysql_result(
        "verification_int_quotient_chain",
        "query result:\n    from rows\n    select r = id / key / id\n",
    );
    let signed = [(
        "cast_close",
        "cast_close",
        " AS DECIMAL(19, 0))",
        " AS SIGNED)",
    )];
    assert!(!verifies_edited(&*chain, &signed));
}

/// A MySQL `lpad` whose text may pass the server's packet verifies under its check, with a short text
/// and width at each use and one column of its derived table for each other, and in no other form.
#[test]
fn row_verifier_refuses_a_mysql_lpad_in_another_form() {
    let check = |addend: u8| {
        format!(
            " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST({addend} AS SIGNED) END) END"
        )
    };
    let (kept, other) = (check(8), check(1));
    let forms = [
        (&*kept, 1, &*other),
        (" ELSE COALESCE(LPAD(", 1, " ELSE (LPAD("),
    ];
    let once = [
        ("`pad`.`text`", 4, "`pad`.`width`"),
        (" AS `width`", 1, " AS `text`"),
        (") >= ", 2, ") > "),
    ];
    let repeated = [(") >= ", 1, ") > "), ("`pad`", 0, "")];
    for (name, text, width, own) in [
        (
            "verification_lpad",
            "trim(\"ab\")",
            "sign(id) * 300",
            &repeated[..],
        ),
        (
            "verification_lpad_once",
            "lpad(\"ab\", 3, \"-\")",
            "sign(id) * 300 + 0 + 0 + 0",
            &once[..],
        ),
    ] {
        let select = format!("    select r = lpad({text}, {width}, \"0\")\n");
        let artifact = mysql_result(name, &format!("query result:\n    from rows\n{select}"));
        let base = artifact.base().expect("base");
        let verifies = |forms: &[(&str, &str)], tokens: usize| {
            let (edited, count) = reformed(&base.rendered, forms);
            assert_eq!(count, tokens, "{forms:?}");
            verify_row_bytes(&base.arena, &base.ast, &edited).expect("verdict")
        };
        assert!(verifies(&[], 0));
        for (token, tokens, other) in forms.iter().chain(own) {
            let verified = verifies(&[(token, other)], *tokens);
            assert_eq!(verified, *tokens == 0, "{name} {token}");
        }
    }
}

/// A MySQL statement that reads more than once a relation which MySQL keeps in one temporary table
/// reads it by its name, each time in a SELECT of all its rows; one that MySQL would merge and that
/// picks among tied rows ends in a LIMIT besides. The verifier refuses the bare name, that relation
/// without its LIMIT, and a copy, a LIMIT or a SELECT that the statement does not need. A second read
/// of MySQL's own INTERSECT is refused before the verification, and by the verifier on its own.
#[test]
fn row_verifier_refuses_a_stored_relation_read_twice() {
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission_ast::Unit;
    use pietto_emit::_project::project_sql_emission_joins::JoinBody;
    use pietto_emit::_project::project_sql_emission_rendering::_Writer;
    use std::collections::HashSet;
    type Repeated = fn(&[Unit], &RenderedSQL) -> Option<(Unit, Option<Arc<JoinBody>>)>;
    type Copies = for<'b> fn(&[Unit], &_Writer<'b>) -> [HashSet<Unit>; 3];
    let of = |totals: &str, joins: &str| {
        format!(
            "table totals:\n    from others\n{totals}query result:\n    from rows\n    let t = totals\n{joins}    select id = rows.id, n = t.n\n"
        )
    };
    let grouped = |joins: &str| of("    group by key\n    select key, n = count()\n", joins);
    let tied = |joins: &str| {
        of(
            "    select key, n = id\n    order by id\n    limit 3\n",
            joins,
        )
    };
    // MySQL merges a relation with a `sum` window, whose windows stand in a derived table. The group
    // key orders every row, which `settled_window` does not see.
    let merged = |joins: &str| {
        let body = of(
            "    group by key\n    select:\n        key\n        n = row_number() window(order by key)\n        s = sum(count()) window(order by key)\n",
            joins,
        );
        body.replace("n = t.n\n", "n = t.n, s = t.s\n")
    };
    let once = "    left join t on t.key == rows.id\n";
    let twice = "    full join t on t.key == rows.id\n";
    let thrice = format!("{twice}    let u = totals\n    left join u on u.key == rows.key\n");
    // Each relation: its reads by name in the text of two reads and of three. The FULL JOIN's arms
    // read the projection of the grouped `totals`, which MySQL merges into each: the projection
    // reads the grouped stage once, and MySQL reads that stage for each arm.
    let reads = [once, twice, &thrice];
    let programs = [
        ("grouped", reads.map(grouped), [0, 1, 1]),
        ("tied", reads.map(tied), [0, 2, 3]),
        ("merged", reads.map(merged), [0, 1, 1]),
    ];
    for (name, bodies, counts) in programs {
        for (body, count) in bodies.iter().zip(counts) {
            let read = mysql_artifact(&format!("verification_{name}_{count}"), body);
            assert_eq!(read.status, "VERIFIED", "{body}");
            let base = (read.artifact.as_ref())
                .and_then(|a| a.base())
                .expect("VERIFIED");
            let written = ["copy_open", "shared_open", "every_row"].map(|role| {
                let opened = base.rendered.events.iter().filter(|e| e.role == role);
                opened.count()
            });
            let whole = usize::from(name == "merged" && count > 0);
            assert_eq!(written, [0, count, whole], "{body}");
            let verdict =
                |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
            assert!(verdict(&reformed(&base.rendered, &[]).0));
            let bare = [("shared_open", ""), ("shared_close", "")];
            for (forms, tokens) in [(&bare[..], 2 * count), (&[("every_row", "")], whole)] {
                let (bare, changed) = reformed(&base.rendered, forms);
                assert_eq!((changed, verdict(&bare)), (tokens, tokens == 0), "{body}");
            }
        }
    }
    let details = |outcome: &EmissionOutcome| {
        (outcome.blockers.iter())
            .map(|b| (b.code.clone(), b.detail.clone()))
            .collect::<Vec<_>>()
    };
    let common = "table common:\n    intersect distinct:\n        from rows\n        from rows\nquery result:\n    from rows\n    let t = common\n    full join t on t.id == rows.id\n    select id = rows.id, n = t.key\n";
    let read = mysql_artifact("verification_common_twice", common);
    let refusal = (
        "PIE-B1003".to_owned(),
        "relation_read_limit_exceeded".to_owned(),
    );
    assert_eq!(
        (read.status.as_str(), details(&read)),
        ("BLOCKED", vec![refusal])
    );
    let none: Repeated = |_, _| None;
    let _patch = patch("emission.mysql_repeated_read", none);
    let unverified = |directory: &str, body: &str| {
        let outcome = mysql_artifact(directory, body);
        outcome.status == "BLOCKED"
            && details(&outcome)
                .iter()
                .all(|(code, _)| code == "PIE-B1008")
    };
    assert!(unverified("verification_common_unrefused", common));
    #[allow(clippy::mutable_key_type)] // plan objects hash by identity
    fn stored(units: &[Unit]) -> HashSet<Unit> {
        let stored = units.iter().filter(|unit| match unit {
            Unit::Row(body) => body.aggregation.is_some() || body.window.is_some(),
            Unit::Result(body) => body.limit.is_some(),
            _ => false,
        });
        stored.cloned().collect()
    }
    let copied: Copies = |units, _| [stored(units), HashSet::new(), HashSet::new()];
    let copied = patch("emission.mysql_copies", copied);
    assert!(unverified("verification_grouped_copied", &grouped(twice)));
    assert!(unverified("verification_tied_copied", &tied(twice)));
    drop(copied);
    let shared: Copies = |units, _| [HashSet::new(), stored(units), HashSet::new()];
    let shared = patch("emission.mysql_copies", shared);
    assert!(unverified("verification_grouped_shared", &grouped(once)));
    drop(shared);
    // The writer asks again until the statement needs no more, so `kept` stands once.
    let kept: Copies = |units, w| {
        if (w.events.iter()).any(|event| event.role == "every_row") {
            return Default::default();
        }
        [HashSet::new(), HashSet::new(), stored(units)]
    };
    let _kept = patch("emission.mysql_copies", kept);
    assert!(unverified("verification_merged_kept", &merged(once)));
}

/// Whether the statement of `base` verifies as one that writes the units `written`.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn verifies(base: &EmissionArtifactBase, written: Vec<Unit>) -> bool {
    use pietto_emit::_project::project_sql_emission_ast::SQLJoinQuery;
    use pietto_emit::_project::project_sql_emission_rendering::render_join_sql;
    let written = std::sync::OnceLock::from(written);
    let rendered = match &base.ast {
        Q::SQLRowQuery(query) => {
            let query = Arc::new(SQLRowQuery {
                request: query.request.clone(),
                bodies: query.bodies.clone(),
                nodes: query.nodes,
                written,
            });
            render_row_sql(
                &base.arena,
                &SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(query),
            )
        }
        Q::SQLJoinQuery(query) => {
            let query = Arc::new(SQLJoinQuery {
                request: query.request.clone(),
                units: query.units.clone(),
                nodes: query.nodes,
                written,
            });
            render_join_sql(&base.arena, &query)
        }
        _ => panic!("no row query"),
    };
    let Ok(rendered) = rendered else {
        return false;
    };
    verify_row_bytes(&base.arena, &rendered.ast, &rendered).unwrap_or(false)
}

/// A statement verifies without the columns that nothing reads, and not without one that a later
/// stage, a JOIN, a test, a key, an order or the output reads, that a DISTINCT or a set operation
/// compares or that keeps a SELECT from having no item. Nor does it without a test.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
#[allow(clippy::mutable_key_type)] // plan objects hash by identity
fn row_verifier_refuses_a_statement_without_a_column_that_it_needs() {
    use pietto_emit::_project::project_sql_emission_ast::query_units;
    use pietto_emit::_project::project_sql_emission_rendering::missing_row_marks;
    use pietto_emit::_project::project_sql_emission_unread::{kept_columns, without};
    let some =
        "table some:\n    from rows\n    where key > 1\n    select id, key, twice = id * 2\n";
    for (name, query, left) in [
        (
            "distinct",
            format!(
                "{some}table pairs:\n    from some\n    select distinct:\n        id\n        key\nquery result:\n    from pairs\n    select id\n    order by id\n"
            ),
            1,
        ),
        (
            "join",
            "table totals:\n    from others\n    where id < 4\n    group by key\n    select key, n = count(), most = max(id)\nquery result:\n    from rows\n    let t = totals\n    left join t on t.key == rows.id\n    where rows.key != 2 or t.n > 1\n    select id = rows.id, n = t.n\n    order by rows.key, rows.id\n    limit 3\n"
                .to_owned(),
            1,
        ),
        (
            // MySQL computes the key for a missing row too, so the orphan test reads `id`.
            "full",
            "table known:\n    from others\n    select id, found = coalesce(key, 1), flag = coalesce(key, 0)\nquery result:\n    from known\n    let r = rows\n    full join r on r.id == known.found\n    select id = r.id, flag = known.flag\n"
                .to_owned(),
            1,
        ),
        (
            "scalar",
            "query result:\n    let last:\n        capture rows\n        from others\n        where others.key == rows.id\n        select twice = key * 2, id\n        order by id desc\n        limit 1\n    from rows\n    where key > 1\n    select id, newest = scalar last.id\n"
                .to_owned(),
            1,
        ),
        (
            "set",
            format!(
                "{some}table one:\n    from some\n    select id, key\ntable two:\n    from others\n    select id, key\ntable both:\n    union distinct:\n        from one\n        from two\nquery result:\n    from both\n    select id\n"
            ),
            1,
        ),
        (
            "window",
            "table ranked:\n    from rows\n    select:\n        id\n        place = row_number() window(partition by key order by id)\n        n = count() window(partition by key)\nquery result:\n    from ranked\n    where place == 1\n    select id\n"
                .to_owned(),
            1,
        ),
        (
            // Only `hit` reads `most`.
            "relation",
            "table most:\n    from others\n    group by key\n    select key, n = count()\ntable flagged:\n    from rows\n    select id, key, hit = any(m.key == rows.id and m.n > 1 for m in most)\nquery result:\n    from flagged\n    where key > 1\n    select id\n"
                .to_owned(),
            1,
        ),
    ] {
        for family in ["postgres", "mysql"] {
            let artifact = result_on(family, &format!("verification_needs_{name}_{family}"), &query);
            let base = artifact.base().expect("artifact");
            let units = query_units(&base.ast);
            let verdict = |written| verifies(base, written);
            let marks = missing_row_marks(&base.arena, family, units);
            let kept = kept_columns(&base.arena, family, units, &marks);
            let gone = |kept: &HashMap<Unit, Vec<bool>>| {
                kept.values().flatten().filter(|kept| !**kept).count()
            };
            assert!(gone(&kept) >= left, "{name} {family}");
            let written = without(units, kept.clone());
            assert!(verdict(written.clone()), "{name} {family}");
            // Each relation that is read, and no other.
            assert_eq!(written.len() < units.len(), name == "relation");
            for (at, unit) in units.iter().enumerate() {
                let mut other = kept.clone();
                if other.remove(unit).is_none() {
                    other.insert(unit.clone(), vec![true; unit.cte_columns().len()]);
                }
                if at + 1 < units.len() {
                    assert!(!verdict(without(units, other)), "{name} {family} unit {at}");
                }
            }
            for (unit, columns) in &kept {
                // A set operation compares its rows whole: `without` takes none of its columns.
                if matches!(unit, Unit::Set(_)) {
                    continue;
                }
                for at in (0..columns.len()).filter(|at| columns[*at]) {
                    let mut less = kept.clone();
                    less.get_mut(unit).expect("unit")[at] = false;
                    // Without the column that marks its rows, MySQL's relation ends in a LIMIT.
                    let marks = unit.symbol().is_some_and(|symbol| symbol.name == "p0");
                    let limited = name == "full" && family == "mysql" && marks && at == 0;
                    assert_eq!(
                        verdict(without(units, less)),
                        limited,
                        "{name} {family} {:?} {at}",
                        unit.symbol().map(|symbol| &symbol.name)
                    );
                }
            }
            // A scalar read names a column by its place, so it has to stay on its own one.
            let mut scalars = 0;
            if let Some(Unit::Row(body)) = units.last() {
                for at in 0..body.columns.len() {
                    let RowColumn::Value(column) = &body.columns[at] else {
                        continue;
                    };
                    let RowValue::SQLBlockRead(read) = &column.value else {
                        continue;
                    };
                    let mut read = SQLBlockRead::clone(read);
                    read.column = Some(0);
                    let mut column = RowValueColumn::clone(column);
                    column.value = RowValue::SQLBlockRead(Arc::new(read));
                    let mut body = RowBody::clone(body);
                    body.columns[at] = RowColumn::Value(Arc::new(column));
                    let mut other = units.to_vec();
                    *other.last_mut().expect("unit") = Unit::Row(Arc::new(body));
                    assert!(!verdict(other), "{name} {family} scalar {at}");
                    scalars += 1;
                }
            }
            assert_eq!(scalars, usize::from(name == "scalar"), "{family}");
            let mut tests = 0;
            for at in 0..written.len() {
                let Unit::Row(body) = &written[at] else {
                    continue;
                };
                if body.predicate.is_none() {
                    continue;
                }
                let mut untested = written.clone();
                let mut body = RowBody::clone(body);
                body.predicate = None;
                untested[at] = Unit::Row(Arc::new(body));
                assert!(!verdict(untested), "{name} {family} test {at}");
                tests += 1;
            }
            assert!(tests > 0 || name == "full", "{name} {family}");
        }
    }
}

/// `units` of one chain of stages, where each reads the one before it as it is now.
fn chained(units: &[Unit]) -> Vec<Unit> {
    use pietto_emit::_project::project_sql_emission_ast::{
        Producer, RowJoinUse, RowNamedUse, RowStageUse, Scan,
    };
    use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinInput};
    let mut now: Vec<Unit> = Vec::new();
    for unit in units {
        let last = now.last().cloned();
        now.push(match (unit, last) {
            (Unit::Join(join), Some(first)) => Unit::Join(Arc::new(JoinBody {
                inputs: (
                    Arc::new(JoinInput {
                        producer: Producer::Unit(first),
                        ..JoinInput::clone(&join.inputs.0)
                    }),
                    join.inputs.1.clone(),
                ),
                ..JoinBody::clone(join)
            })),
            (Unit::Row(row), Some(before)) => {
                let scan = match (&row.scan, before) {
                    (Scan::Join(scan), Unit::Join(body)) => Scan::Join(Arc::new(RowJoinUse {
                        body,
                        ..RowJoinUse::clone(scan)
                    })),
                    (Scan::Stage(scan), Unit::Row(body)) => Scan::Stage(Arc::new(RowStageUse {
                        body,
                        ..RowStageUse::clone(scan)
                    })),
                    (Scan::Named(scan), body) => Scan::Named(Arc::new(RowNamedUse {
                        body,
                        ..RowNamedUse::clone(scan)
                    })),
                    _ => panic!("a chain of stages"),
                };
                Unit::Row(Arc::new(RowBody {
                    scan,
                    ..RowBody::clone(row)
                }))
            }
            (unit, _) => unit.clone(),
        });
    }
    now
}

/// A test over the columns that `read` reads.
fn over(test: &RowValue, read: &RowValue) -> RowValue {
    match test {
        RowValue::SQLStageReference(_) => read.clone(),
        RowValue::SQLOperation(test) => RowValue::SQLOperation(Arc::new(SQLOperation {
            operands: test.operands.iter().map(|part| over(part, read)).collect(),
            repeats: test.repeats.iter().map(|part| over(part, read)).collect(),
            ..SQLOperation::clone(test)
        })),
        other => other.clone(),
    }
}

/// The statement verifies with a test of the earlier rows of an asof JOIN in a stage before it and
/// the others behind it, and not with one in both places, in none, or with one before the JOIN that
/// no stage of the query has.
#[test]
fn row_verifier_refuses_a_test_before_an_asof_join_that_the_query_does_not_have_there() {
    use pietto_emit::_project::project_sql_emission_ast::{
        RowPredicate, Scan, query_units, statement_units,
    };
    use pietto_emit::_project::project_sql_emission_rows::value_nodes;
    for family in ["postgres", "mysql"] {
        {
            let (name, tests) = ("price", "rows.id > 2 and o.id < 4");
            let artifact = result_on(
                family,
                &format!("verification_first_{name}_{family}"),
                &format!(
                    "query result:\n    from rows\n    let o = others\n    asof left join o on rows.key == o.key and rows.at >= o.at\n    where {tests}\n    select id = rows.id, other = o.id\n"
                ),
            );
            let base = artifact.base().expect("base");
            let units = statement_units(&base.arena, &base.ast);
            let [Unit::Row(first), Unit::Join(_), Unit::Row(rest), ..] = units else {
                panic!("the stage of the first test, the JOIN and the stage of the filter")
            };
            assert!(matches!(first.scan, Scan::Input(_)), "{family}");
            let whole = (query_units(&base.ast).iter()).find_map(|unit| match unit {
                Unit::Row(row) => row.predicate.clone(),
                _ => None,
            });
            let whole = whole.expect("the filter of the query");
            let before = first.predicate.clone().expect("the first test");
            let after = rest.predicate.clone().expect("the other test");
            let read = value_nodes(&before.value).into_iter();
            let read = (read.clone())
                .find(|node| matches!(node, RowValue::SQLStageReference(_)))
                .expect("the id");
            let holding = |own: &Arc<RowPredicate>, value: RowValue| {
                let own = RowPredicate::clone(own);
                Some(Arc::new(RowPredicate { value, ..own }))
            };
            let with = |first_tests: Option<Arc<RowPredicate>>,
                        later: Option<Arc<RowPredicate>>| {
                let mut other = units.to_vec();
                other[0] = Unit::Row(Arc::new(RowBody {
                    predicate: first_tests,
                    ..RowBody::clone(first)
                }));
                other[2] = Unit::Row(Arc::new(RowBody {
                    predicate: later,
                    ..RowBody::clone(rest)
                }));
                verifies(base, chained(&other))
            };
            let (one, two) = (Some(before.clone()), Some(after.clone()));
            assert!(with(one.clone(), two.clone()), "{family} {name}");
            let whole_first = holding(&before, over(&whole.value, &read));
            let other_first = holding(&before, over(&after.value, &read));
            for (at, (first_tests, later)) in [
                (one.clone(), Some(whole)),
                (one, None),
                (None, two.clone()),
                (other_first, two),
                (whole_first, None),
            ]
            .into_iter()
            .enumerate()
            {
                assert!(!with(first_tests, later), "{family} {name} {at}");
            }
        }
    }
}

/// The first stage that a server stores for its size has a copy of the test of a later WHERE. It
/// verifies with no other test: with none that the WHERE does not have, none that can fail for a row
/// that the WHERE removes, and with no copy of a test that the WHERE has lost.
#[test]
fn row_verifier_refuses_a_copy_of_a_test_that_the_query_does_not_have() {
    use pietto_emit::_project::project_sql_emission_ast::{
        RowPredicate, query_units, statement_units,
    };
    use pietto_emit::_project::project_sql_emission_rows::value_nodes;

    let steps = 12;
    let lets: String = (0..steps)
        .map(|n| format!("    let v{} = v{n} + v{n}\n", n + 1))
        .collect();
    for family in ["postgres", "mysql"] {
        let artifact = result_on(
            family,
            &format!("verification_copied_{family}"),
            &format!(
                "query result:\n    from rows\n    let v0 = 100 / id\n{lets}    where id != 0 and v0 > 2 and v{steps} != 7\n    select id, v = v{steps}\n"
            ),
        );
        let base = artifact.base().expect("base");
        let units = statement_units(&base.arena, &base.ast);
        let Some(Unit::Row(first)) = units.first() else {
            panic!("the stage of the first let")
        };
        let copy = first.predicate.clone().expect("a copy of the first test");
        let (at, stage) = (units.iter().enumerate().skip(1))
            .find_map(|(at, unit)| match unit {
                Unit::Row(row) if row.predicate.is_some() => Some((at, row)),
                _ => None,
            })
            .expect("the WHERE");
        let whole = stage.predicate.clone().expect("the WHERE");
        // PostgreSQL writes the first test only below. Forge from all three authored tests.
        let original = query_units(&base.ast)
            .iter()
            .find_map(|unit| match unit {
                Unit::Row(row) => row.predicate.as_ref(),
                _ => None,
            })
            .expect("the complete WHERE");
        let RowValue::SQLOperation(and) = &original.value else {
            panic!("an AND")
        };
        let RowValue::SQLOperation(tests) = &and.operands[0] else {
            panic!("an AND in it")
        };
        let read = (value_nodes(&copy.value).into_iter())
            .find(|node| matches!(node, RowValue::SQLStageReference(_)))
            .expect("the id");
        let holding = |own: &Arc<RowPredicate>, value: RowValue| {
            let own = RowPredicate::clone(own);
            Some(Arc::new(RowPredicate { value, ..own }))
        };
        let with = |copied: Option<Arc<RowPredicate>>, later: Option<Arc<RowPredicate>>| {
            let mut other = units.to_vec();
            for (at, body, predicate) in [(0, first, copied), (at, stage, later)] {
                let body = RowBody::clone(body);
                other[at] = Unit::Row(Arc::new(RowBody { predicate, ..body }));
            }
            verifies(base, chained(&other))
        };
        let (own, all) = (Some(copy.clone()), Some(whole.clone()));
        assert!(with(own.clone(), all.clone()), "{family}");
        if family == "postgres" {
            assert!(!with(None, all.clone()), "lost the moved test");
        }
        let twice = holding(
            &copy,
            RowValue::SQLOperation(Arc::new(
                pietto_emit::_project::project_sql_emission_rows::SQLOperation {
                    operands: vec![copy.value.clone(), copy.value.clone()],
                    ..(**and).clone()
                },
            )),
        );
        assert!(!with(twice, all.clone()), "unmatched copy on {family}");
        // `v0 > 2` over the id, and the whole WHERE, which reads what can fail.
        let other = holding(&copy, over(&tests.operands[1], &read));
        assert!(!with(other, all.clone()), "{family}");
        assert!(!with(holding(&copy, whole.value.clone()), all), "{family}");
        let lost = holding(&whole, and.operands[1].clone());
        assert!(!with(own.clone(), lost), "{family}");
        assert!(!with(own, None), "{family}");
    }
}

/// MySQL can have the test of a later WHERE below a window only where each partition passes it as a
/// whole. A window that nothing reads is not in the statement, and so in no test's way.
#[test]
fn row_verifier_refuses_a_copy_of_a_test_below_a_window_that_reads_the_rows_it_removes() {
    use pietto_emit::_project::project_sql_emission_ast::{RowPredicate, statement_units};
    use pietto_emit::_project::project_sql_emission_rows::value_nodes;

    for (read, holds) in [("size", true), ("place", false), ("size, place", false)] {
        let artifact = mysql_result(
            &format!("verification_partitions_{}", read.replace(", ", "_")),
            &format!(
                "query rates:\n    from rows\n    select id, rate = 100 / id\nquery ranked:\n    from rates\n    select:\n        id\n        rate\n        size = count() window(partition by id)\n        place = rank() window(order by id)\nquery result:\n    from ranked\n    where id > 2\n    select id, rate, {read}\n"
            ),
        );
        let base = artifact.base().expect("base");
        let units = statement_units(&base.arena, &base.ast);
        let id = |row: &RowBody| {
            row.columns.iter().find_map(|column| match column {
                RowColumn::Value(column) => (value_nodes(&column.value).into_iter())
                    .find(|node| matches!(node, RowValue::SQLStageReference(_))),
                _ => None,
            })
        };
        let quotient = units.iter().enumerate().find_map(|(at, unit)| match unit {
            Unit::Row(row) => Some((at, row, id(row)?)),
            _ => None,
        });
        let (at, stage, id) = quotient.expect("the stage of the quotient");
        let whole = units.iter().rev().find_map(|unit| match unit {
            Unit::Row(row) => row.predicate.clone(),
            _ => None,
        });
        let whole = whole.expect("the WHERE");
        assert_eq!(stage.predicate.is_some(), holds, "{read}");
        let copy = Arc::new(RowPredicate {
            value: over(&whole.value, &id),
            ..RowPredicate::clone(&whole)
        });
        for (predicate, holds) in [(Some(copy), holds), (None, true)] {
            let mut other = units.to_vec();
            let stage = RowBody::clone(stage);
            other[at] = Unit::Row(Arc::new(RowBody { predicate, ..stage }));
            assert_eq!(verifies(base, chained(&other)), holds, "{read}");
        }
    }
}

/// Doubling the references to a Boolean at each step must not double verification work.
/// A second test has a copy, even when the doubled one no longer fits.
#[test]
fn row_verifier_bounds_repeated_conjuncts_by_the_written_tests() {
    use pietto_ast::ast_nodes::nodes_read;

    for family in ["postgres", "mysql"] {
        let visits = |depth| {
            let lets: String = (0..depth)
                .map(|i| format!("    let ok{} = ok{i} and ok{i}\n", i + 1))
                .collect();
            let query = format!(
                "query result:\n    from rows\n    let v = 100 / id\n    let ok0 = id < 9\n{lets}    where id != 0 and ok{depth}\n    select id, v\n"
            );
            let before = nodes_read();
            result_on(
                family,
                &format!("verification_doubled_{family}_{depth}"),
                &query,
            );
            nodes_read() - before
        };
        let (some, more) = (visits(10), visits(20));
        assert!(more < 5 * some, "{family}: {some} -> {more}");
    }
}

/// A writer that moves a test before an asof JOIN, or the shared test of an `or` beside it, in a
/// statement that could then fail gets no document: the verifier finds the value that the test reads,
/// the test that stays, and the value of a relation that the query reads beside its first rows.
#[test]
fn row_verifier_refuses_a_moved_test_in_a_statement_that_can_fail() {
    use pietto_emit::_project::forge_hooks::patch;

    let or = "(first.n == 1 and other.part < 4) or (first.n == 1 and other.part > 4)";
    for (family, test, beside) in [
        (
            "postgres",
            "first.n > 2",
            "asof left join o on first.key == o.key and first.at >= o.at",
        ),
        (
            "mysql",
            "first.n > 2",
            "asof left join o on first.key == o.key and first.at >= o.at",
        ),
        ("mysql", or, "left join o on first.key == o.key"),
    ] {
        for (name, value, last, part, can_fail) in [
            ("plain", "rows.id", "o.id < 4", "id", false),
            ("value", "10 / rows.id", "o.id < 4", "id", true),
            ("test", "rows.id", "10 / o.id < 4", "id", true),
            ("beside", "rows.id", "o.id < 4", "10 / id", true),
        ] {
            let at = if beside.starts_with("asof") {
                ", at"
            } else {
                ""
            };
            let emitted = |hand: &str| {
                project_artifact(
                    family,
                    &format!("verification_moved_{hand}_{name}_{}_{family}", test.len()),
                    &format!(
                        "table first:\n    from rows\n    select id, key{at}, n = {value}\n\ntable other:\n    from others\n    select id, key, part = {part}\n\nquery result:\n    from first\n    let o = others\n    {beside}\n    left join other on other.key == first.key\n    where:\n        {test}\n        {last}\n    select id = first.id, other = o.id, part = other.part\n"
                    ),
                )
            };
            assert_eq!(emitted("own").status, "VERIFIED", "{family} {name}");
            let _patch = patch::<fn()>("first.tests_first", || {});
            let forced = emitted("forced");
            let status = if can_fail { "BLOCKED" } else { "VERIFIED" };
            assert_eq!(forced.status, status, "{family} {name} {test}");
        }
    }
}

/// MySQL sorts by the output `c2`, and not by the column of that name, unless the SELECT reads its
/// relation under an alias that no other has, also none in a view that is made of another statement.
/// No other statement has such an alias.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the units are `Arc`s, as the library holds them
fn row_verifier_refuses_a_key_that_mysql_takes_for_an_output() {
    use pietto_emit::_project::project_sql_emission_ast::{SQLSymbol, Unit, query_units};
    use pietto_emit::_project::project_sql_emission_results::{RowResultBody, RowResultUse};
    use pietto_emit::_project::project_sql_emission_unread::inputs_apart;
    for (name, family, needs) in [
        ("c2", "mysql", true),
        ("c4", "mysql", false),
        ("c2", "postgres", false),
    ] {
        let query =
            format!("query result:\n    from rows\n    select {name} = key, id\n    order by id\n");
        let artifact = result_on(family, &format!("verification_key_{name}_{family}"), &query);
        let base = artifact.base().expect("artifact");
        let units = query_units(&base.ast);
        let sql = String::from_utf8_lossy(&base.rendered.sql);
        let own = pietto_sql::sql::mysql_ctes::own_input(1, ["app.rows".to_owned()]);
        assert_eq!(sql.contains(&format!("`{own}`.`c2` ASC")), needs, "{sql}");
        assert_eq!(verifies(base, units.to_vec()), !needs, "{sql}");
        let mut apart = inputs_apart(&base.arena, units);
        assert_eq!(apart != units, name == "c2");
        assert_eq!(
            verifies(base, apart.clone()),
            name != "c2" || family == "mysql"
        );
        if let Some(Unit::Result(body)) = apart.pop().filter(|_| needs) {
            // The alias that a view made of another statement of Pietto can have.
            let mut scan = RowResultUse::clone(&body.scan);
            let (position, binding) = (scan.symbol.position, scan.symbol.binding.clone());
            scan.symbol = SQLSymbol::new(position, binding, "__pietto_input1");
            let mut body = RowResultBody::clone(&body);
            body.scan = Arc::new(scan);
            apart.push(Unit::Result(Arc::new(body)));
            assert!(!verifies(base, apart));
        }
    }
}

/// A value that a MySQL outer JOIN NULL-extends verifies only as the renderer writes it: NULL by
/// the key beside it, or out of a relation that a LIMIT keeps MySQL from merging.
#[test]
fn row_verifier_refuses_a_bare_value_behind_a_mysql_outer_join() {
    let outcome = mysql_artifact(
        "verification_outer_value",
        "table known:\n    from others\n    select id, found = 1\ntable marks:\n    from others\n    select key, mark = key is None\nquery result:\n    from rows\n    let k = known\n    left join k on k.id == rows.id\n    let m = marks\n    left join m on True\n    select id = rows.id, found = k.found, mark = m.mark\n",
    );
    let base = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("VERIFIED");
    let verdict =
        |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
    let (same, _) = reformed(&base.rendered, &[]);
    assert!(verdict(&same));
    let value = [
        ("null_extension_open", ""),
        ("null_extension_scope", ""),
        ("null_extension_qualifier", ""),
        ("null_extension_column", ""),
        ("null_extension_then", ""),
        ("null_extension_close", ""),
    ];
    for (forms, tokens) in [(&value[..], 6), (&[("every_row", "")], 1)] {
        let (bare, changed) = reformed(&base.rendered, forms);
        assert!(changed == tokens && !verdict(&bare), "{forms:?}");
    }
}

/// A chain that reads a computed column twice at each step has a relation stored where the server
/// would merge too much, and a shorter chain has none.
#[test]
fn row_verifier_refuses_a_chain_that_the_server_would_merge_too_far() {
    let chain = |steps: usize| {
        let mut text = "table t0:\n    from rows\n    select id, v = key\n".to_owned();
        for n in 1..=steps {
            let before = n - 1;
            text +=
                &format!("table t{n}:\n    from t{before}\n    select id, v = coalesce(v, v)\n");
        }
        text + &format!("query result:\n    from t{steps}\n    select id, v\n")
    };
    let (merged, stored) = (" AS (", " AS MATERIALIZED (");
    let apart = r#" AS (WITH "__pietto_apart" AS (SELECT 1) "#;
    let open = |from, to| [("cte_body_open", Some(from), to)];
    let filtered = |steps| chain(steps).replace("select id, v\n", "where v > 0\n    select id\n");
    for (name, body, written, form) in [
        ("apart_merged", chain(12), apart, merged),
        ("apart_stored", chain(12), apart, stored),
        ("stored_merged", filtered(12), stored, merged),
        ("stored_apart", filtered(12), stored, apart),
        ("merged_apart", chain(3), merged, apart),
        ("merged_stored", chain(3), merged, stored),
    ] {
        let name = format!("verification_cut_{name}");
        refuses_rewritten_tokens("postgres", &name, &body, &open(written, form));
    }
    let cut = [("every_row", None, "")];
    refuses_rewritten_tokens("mysql", "verification_cut_mysql", &chain(12), &cut);
}

/// A value that is NULL by itself without a row has no LIMIT: MySQL may merge its relation.
#[test]
fn row_verifier_refuses_a_limit_for_values_that_are_null_by_themselves() {
    refuses_rewritten_tokens(
        "mysql",
        "verification_strict_values",
        "table sums:\n    from others\n    select plus = key + 1, small = not (key > 3)\nquery result:\n    from rows\n    let s = sums\n    left join s on True\n    where s.plus > 5\n    select id = rows.id, small = s.small\n",
        &[("cte_body_close", None, " LIMIT 18446744073709551615)")],
    );
}

/// A guard above the JOIN cannot tell the rows that this filter removes from missing ones.
#[test]
fn row_verifier_refuses_a_filtered_relation_without_a_key_that_mysql_may_merge() {
    refuses_rewritten_tokens(
        "mysql",
        "verification_removed_rows",
        "table g:\n    from others\n    where id != 2\n    select q = key\ntable h:\n    from rows\n    let k = g\n    left join k on True\n    select id = rows.id, r = 7 / coalesce(k.q, 0)\nquery result:\n    from h\n    where r > 1\n    select id\n",
        &[("every_row", None, "")],
    );
}

/// The constant by which a guard tells the missing rows of a relation, and what the guard asks.
#[test]
fn row_verifier_refuses_another_row_for_the_guards_above_a_join() {
    for splice in [
        ("kept_row", None, "0"),
        ("kept_missing_column", None, "`c1`"),
    ] {
        refuses_rewritten_tokens(
            "mysql",
            "verification_row_constant",
            "table g:\n    from others\n    where id != 2\n    select id, q = key\ntable h:\n    from rows\n    let k = g\n    left join k on True\n    select id = rows.id, r = 7 / coalesce(k.q, 0)\nquery result:\n    from h\n    where r > 1\n    select id\n",
            &[splice],
        );
    }
}

/// The values of a relation that a LIMIT keeps MySQL from merging are stored: a later outer JOIN
/// reads them as they are, here through `j`, which reads `k` once.
#[test]
fn row_verifier_reads_the_values_of_a_stored_relation_as_they_are() {
    let outcome = mysql_artifact(
        "verification_stored_value",
        "table k:\n    from others\n    select v = 1\ntable j:\n    from rows\n    let x = k\n    left join x on True\n    select id = rows.id, v = x.v\nquery result:\n    from rows\n    let z = j\n    left join z on z.id == rows.key\n    select id = rows.id, zv = z.v\n",
    );
    let base = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("VERIFIED");
    let sql = String::from_utf8(base.rendered.sql.clone()).expect("UTF-8");
    assert_eq!(
        sql.matches(" LIMIT 18446744073709551615").count(),
        1,
        "{sql}"
    );
    assert!(!sql.contains("IF("), "{sql}");
}

/// A relation with an outer JOIN or a `not any` filter beside another JOIN ends in the LIMIT where
/// MySQL would run its SQL once per outer row, in each place that reads it; one with the outer JOIN
/// or the filter alone ends in none, the filter also where the test that reads it stands in a test
/// with another. Three reads each read a copy that ends in the LIMIT. A test over a `not any` is a
/// JOIN of the relation that holds it.
#[test]
fn row_verifier_refuses_a_relation_that_mysql_would_run_again() {
    let program = |inner: &str, read: &str| {
        format!(
            "table chained:\n    from rows\n    let x = rows\n    left join x on rows.id == 3\n{inner}    select id = rows.id, xid = x.id\nquery result:\n{read}"
        )
    };
    let inner = "    let o = others\n    inner join o on o.id == rows.id\n";
    let reads = [
        "    from rows\n    let c = chained\n    left join c on c.id == rows.key\n    select id = rows.id, x = c.xid\n",
        "    from rows\n    where not any(c.id == rows.key for c in chained)\n    select id\n",
        "    let c:\n        capture rows\n        from chained\n        where chained.id == rows.key\n        select id\n    from rows\n    cross join c\n    select id = rows.id, x = c.id\n",
    ];
    let filtered = |inner: &str, read: &str| {
        format!(
            "table chained:\n    from rows\n{inner}    where not any(k.id == rows.key for k in others)\n    select id = rows.id, key = rows.key\nquery result:\n    from rows\n    where any({read})\n    select id\n"
        )
    };
    let read = "c.id == rows.key for c in chained";
    let nested = "o.id == rows.key and any(c.id == o.id for c in chained) and any(r.id == o.id for r in rows) for o in others";
    // An index finds the row of a key, so that MySQL may run its antijoin for each `o`.
    let unkeyed = "o.id == rows.key and any(c.key == o.id for c in chained) for o in others";
    let over = |read: &str| {
        format!(
            "table free:\n    from rows\n    where not any(k.key == 9 for k in others)\n    select id = rows.id\ntable chained:\n    from rows\n{inner}    where not any(f.id == rows.key for f in free)\n    select id = rows.id\nquery result:\n    from rows\n{read}    select id = rows.id\n"
        )
    };
    let tested = "    where any(c.id == rows.key for c in chained)\n";
    let joined = "    let c = chained\n    inner join c on c.id == rows.key\n";
    let thrice = "    from rows\n    let c = chained\n    left join c on c.id == rows.key\n    let d = chained\n    left join d on d.id == rows.id\n    where any(e.xid == rows.id for e in chained)\n    select id = rows.id, x = c.xid, y = d.xid\n";
    let programs = (reads.into_iter())
        .map(|read| (program(inner, read), program("", read)))
        .chain([
            (filtered(inner, read), filtered("", read)),
            (filtered(inner, nested), filtered("", nested)),
            (filtered("", unkeyed), filtered("", nested)),
            (over(tested), over(joined)),
            (program(inner, thrice), program("", thrice)),
        ]);
    for (at, (again, once)) in programs.enumerate() {
        let name = format!("verification_run_again_{at}");
        refuses_rewritten_tokens("mysql", &name, &again, &[("every_row", None, "")]);
        let name = format!("verification_run_once_{at}");
        refuses_rewritten_tokens(
            "mysql",
            &name,
            &once,
            &[("cte_body_close", None, " LIMIT 18446744073709551615)")],
        );
    }
}

/// The window of an asof JOIN stands in the SQL of its relation as one JOIN, without a test in its
/// condition: where a plain JOIN there needs no LIMIT, one after the window is refused.
#[test]
fn row_verifier_counts_an_asof_window_as_one_join() {
    let priced = |kind: &str, earlier: &str, reader: &str| {
        format!(
            "table firsts:\n    from rows\n    select distinct id, key, at\ntable priced:\n    from {earlier}\n    let o = others\n    asof {kind} join o on {earlier}.key == o.key and {earlier}.at >= o.at\n    select id = {earlier}.id, other = o.id\nquery result:\n{reader}"
        )
    };
    let read = |names: &[&str]| {
        let joins: String = (names.iter())
            .map(|name| {
                format!("    let {name} = priced\n    left join {name} on {name}.id == rows.key\n")
            })
            .collect();
        format!("    from rows\n{joins}    select id = rows.id, x = p.other\n")
    };
    let tested = "    from priced\n    let q = others\n    inner join q on q.id == priced.other\n    where any(p.id == priced.id for p in priced)\n    select id = priced.id\n";
    for (name, body) in [
        ("once", priced("left", "rows", &read(&["p"]))),
        ("stored", priced("left", "firsts", &read(&["p"]))),
        ("thrice", priced("left", "rows", &read(&["p", "q", "r"]))),
        ("tested", priced("inner", "rows", tested)),
    ] {
        let name = format!("verification_asof_{name}");
        let artifact = mysql_result(&name, &body);
        let written = |role: &str| {
            (artifact.base().expect("base").rendered.events.iter()).any(|event| event.role == role)
        };
        assert!(written("asof_open") && !written("every_row"), "{name}");
        refuses_rewritten(
            &*artifact,
            &name,
            &[("cte_body_close", None, " LIMIT 18446744073709551615)")],
        );
    }
}

/// A relation with a JOIN beside a LATERAL table that MySQL fills again ends in the HAVING that
/// keeps MySQL from merging it, or in the LIMIT where a condition drops the rows that an outer JOIN
/// in it fills with NULL; the LATERAL table alone, or beside an outer JOIN, needs neither.
#[test]
fn row_verifier_refuses_a_lateral_table_that_mysql_would_join_with_another() {
    let program = |join: &str, end: &str| {
        format!(
            "query result:\n    let last:\n        capture rows\n        from others\n        where others.id == rows.id\n        select id\n        limit 1\n    from rows\n    let o = others\n    {join} join o on o.id == rows.key\n    let l = last\n    left join l on True\n{end}    select id = rows.id, other = l.id\n"
        )
    };
    let condition = "    where o.id > 1\n";
    let refused = |name: &str, body: &str, splices: &[(&str, Option<&str>, &str)]| {
        refuses_rewritten_tokens("mysql", name, body, splices);
    };
    let inner = program("inner", "");
    refused("verification_apart", &inner, &[("kept_apart", None, "")]);
    let dropped = program("left", condition);
    refused(
        "verification_apart_dropped",
        &dropped,
        &[("every_row", None, "")],
    );
    let having = [("every_row", None, " HAVING TRUE")];
    refused("verification_apart_having", &dropped, &having);
    let needless = [("cte_body_close", None, " HAVING TRUE)")];
    refused(
        "verification_apart_needless",
        &program("left", ""),
        &needless,
    );
}

/// The statement of `result` (see `artifact_of`) verifies as the renderer writes it, and
/// no longer once every token of each role that `splices` names, with that text (any for `None`),
/// is rewritten, each later token moved.
fn refuses_rewritten_tokens(
    family: &str,
    name: &str,
    body: &str,
    splices: &[(&str, Option<&str>, &str)],
) {
    refuses_rewritten(&*result_on(family, name, body), name, splices);
}

#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn refuses_rewritten(
    artifact: &dyn EmissionArtifact,
    name: &str,
    splices: &[(&str, Option<&str>, &str)],
) {
    let base = artifact.base().expect("base");
    let (ast, rendered) = (&*base.arena, &base.rendered);
    assert!(verify_row_bytes(ast, &base.ast, rendered).expect("verdict"));
    let (mut sql, mut cuts, mut used) = (Vec::new(), Vec::new(), vec![0; splices.len()]);
    let mut written = 0;
    for event in &rendered.events {
        let range =
            usize::try_from(event.start).expect("start")..usize::try_from(event.end).expect("end");
        let text = &rendered.sql[range.clone()];
        let found = splices.iter().position(|(role, form, _)| {
            event.role == *role && form.is_none_or(|form| form.as_bytes() == text)
        });
        if let Some(at) = found {
            assert!(range.start >= written, "{name}: events out of order");
            used[at] += 1;
            sql.extend_from_slice(&rendered.sql[written..range.start]);
            sql.extend_from_slice(splices[at].2.as_bytes());
            written = range.end;
            let length = |n: usize| i64::try_from(n).expect("cut");
            cuts.push((event.end, length(text.len()) - length(splices[at].2.len())));
        }
    }
    sql.extend_from_slice(&rendered.sql[written..]);
    assert!(used.iter().all(|n| *n > 0), "{name}: {used:?}");
    let moved = |events: &[Arc<RenderingEvent>]| {
        let at = |offset: i64| {
            let cut = |(end, length): &(i64, i64)| if offset >= *end { *length } else { 0 };
            offset - cuts.iter().map(cut).sum::<i64>()
        };
        (events.iter())
            .filter(|event| {
                !cuts
                    .iter()
                    .any(|(end, length)| event.end == *end && *length == event.end - event.start)
            })
            .map(|event| {
                Arc::new(RenderingEvent {
                    kind: event.kind.clone(),
                    role: event.role.clone(),
                    subject: event.subject.clone(),
                    start: at(event.start),
                    end: at(event.end),
                    origins: event.origins.clone(),
                })
            })
            .collect::<Vec<_>>()
    };
    let bare = RenderedSQL {
        ast: base.ast.clone(),
        sql,
        events: moved(&rendered.events),
        expression_ranges: moved(&rendered.expression_ranges),
    };
    assert!(
        !verify_row_bytes(ast, &base.ast, &bare).expect("verdict"),
        "{name}"
    );
}

const BARE: &[(&str, Option<&str>, &str)] = &[
    ("exists_close", Some(") <> 0)"), ")"),
    ("exists_open", Some("(EXISTS ("), "EXISTS ("),
];

/// `add_months` verifies only as its guard writes it: not with another bound, shift or failure,
/// nor without one.
#[test]
fn row_verifier_refuses_a_month_shift_without_its_guard() {
    let body = "query result:\n    from rows\n    select d = add_months(date_of(now()), id)\n";
    let (between, close) = ("scalar_call_separator", "scalar_call_close");
    let refuses = |family: &str, name: &str, role: &str, form: &str, from: &str, to: &str| {
        let name = format!("verification_{family}_shift_{name}");
        let text = form.replace(from, to);
        assert_ne!(text, form, "{name}");
        refuses_rewritten_tokens(family, &name, body, &[(role, Some(form), &text)]);
    };
    let before = ", 0), -108000) MONTH), INTERVAL 9223372036854775801 + (DATEDIFF(DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST(";
    let last = ", 0), 108000) MONTH), INTERVAL 9223372036854775801 + (DATEDIFF(";
    let days = ", 0), 108000) MONTH)) + 6) - 9223372036854775807 DAY)) + 7) - 9223372036854775807 - 1 DAY), INTERVAL ";
    for (name, form, from, to) in [
        ("low", before, "0999", "0998"),
        ("low_number", before, "775801", "775802"),
        ("high_number", last, "775801", "775800"),
        ("months", last, "108000", "107999"),
        ("high_days", days, "+ 6", "+ 5"),
        ("low_days", days, "+ 7", "+ 6"),
    ] {
        refuses("mysql", name, between, form, from, to);
    }
    let shift = " + make_interval(years => 8000, months => CASE WHEN ";
    let months = " NOT BETWEEN -108000 AND 108000 THEN 1200000 ELSE CAST(";
    let guard = " AS pg_catalog.int4) END), TIMESTAMP '9000-01-01 12:00:00'), TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'), CAST((SELECT 'Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first') || '' AS timestamp)), TIMESTAMP '9000-01-01 12:00:00') AS date) - 2921940)";
    for (name, role, form, from, to) in [
        ("shift", between, shift, "8000", "7600"),
        ("months", between, months, "1200000", "0"),
        ("low", close, guard, "8999-12-31", "8998-12-31"),
        ("high", close, guard, "18000", "18001"),
        ("null", close, guard, "12:00:00", "00:00:00"),
        ("text", close, guard, "out of range", "wrong"),
        ("folded", close, guard, "(SELECT ", "("),
        ("cheap", close, guard, " || ''", ""),
        ("back", close, guard, "2921940", "2921939"),
    ] {
        refuses("postgres", name, role, form, from, to);
    }
}

/// The calendar calls of a Timestamp verify only as written: a week whose guard has another bound,
/// text or no failure, a shift that tests another range, a month count without its correction and
/// a part of another field do not.
#[test]
fn row_verifier_refuses_other_calendar_sql() {
    use pietto_sql::sql::failures::{DATE_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE};
    let refuses = |name: &str, item: &str, role: &str, form: &str, text: &str| {
        let name = format!("verification_postgres_calendar_{name}");
        let body = format!("query result:\n    from rows\n    select v = {item}\n");
        refuses_rewritten_tokens("postgres", &name, &body, &[(role, Some(form), text)]);
    };
    let between = "scalar_call_separator";
    let week = |kind: &str, first: &str, text: &str| {
        format!(" < {kind} '{first}' THEN CAST('{text}' || substr(CAST(")
    };
    let stamp = week("TIMESTAMP", "1000-01-06", TIMESTAMP_OUT_OF_RANGE);
    for (name, text) in [
        ("bound", stamp.replace("01-06", "01-05")),
        ("text", week("TIMESTAMP", "1000-01-06", DATE_OUT_OF_RANGE)),
        (
            "null",
            " < TIMESTAMP '1000-01-06' THEN NULLIF(('' || substr(CAST(".to_owned(),
        ),
    ] {
        let name = format!("week_{name}");
        refuses(&name, "date_trunc(\"week\", now())", between, &stamp, &text);
    }
    refuses(
        "week_date",
        "date_trunc(\"week\", date_of(now()))",
        between,
        &week("DATE", "1000-01-06", DATE_OUT_OF_RANGE),
        &week("DATE", "1000-01-07", DATE_OUT_OF_RANGE),
    );
    let last = |end: &str| {
        format!(
            ", 0) AS pg_catalog.int4)) AND TIMESTAMP '9999-12-31 {end}' THEN CAST('{TIMESTAMP_OUT_OF_RANGE}' || substr(CAST("
        )
    };
    let low = |first: &str| {
        format!(
            ", 0) AS pg_catalog.int4)) NOT BETWEEN TIMESTAMP '{first}-01-01' - make_interval(months => CAST(LEAST("
        )
    };
    let shift = "add_months(now(), id)";
    refuses(
        "shift_last",
        shift,
        between,
        &last("23:59:59.499999"),
        &last("23:59:59.999999"),
    );
    refuses("shift_low", shift, between, &low("1000"), &low("0001"));
    let nested = "add_months(add_months(now(), id), 1)";
    let close = |wrap: &str| format!("{wrap} AS pg_catalog.int4)))");
    refuses(
        "shift_again",
        nested,
        "scalar_call_close",
        &close(" % 108000"),
        &close(""),
    );
    refuses(
        "months",
        "months_between(now(), add_months(now(), id))",
        "scalar_call_close",
        " THEN 1 ELSE 0 END AS pg_catalog.int8)",
        " THEN 0 ELSE 0 END AS pg_catalog.int8)",
    );
    for (name, form, text) in [
        (
            "weekday",
            ") - 1 AS pg_catalog.int8)",
            ") AS pg_catalog.int8)",
        ),
        (
            "microsecond",
            ") % 1000000 AS pg_catalog.int8)",
            ") AS pg_catalog.int8)",
        ),
    ] {
        refuses(
            name,
            &format!("{name}(now())"),
            "scalar_call_close",
            form,
            text,
        );
    }
    for (name, field, other) in [
        (
            "second",
            "floor(EXTRACT(SECOND FROM ",
            "floor(date_part('second', ",
        ),
        ("iso_year", "date_part('isoyear', ", "date_part('year', "),
        ("iso_week", "date_part('week', ", "date_part('doy', "),
        ("day_of_year", "date_part('doy', ", "date_part('day', "),
        ("quarter", "date_part('quarter', ", "date_part('month', "),
        ("year", "date_part('year', ", "EXTRACT(YEAR FROM "),
    ] {
        let open = |field: &str| format!("CAST({field}");
        refuses(
            name,
            &format!("{name}(now())"),
            "scalar_call_open",
            &open(field),
            &open(other),
        );
    }
}

/// The parts of a rewritten Duration: its roles with their texts, and the changes that the verifier
/// must refuse, each in every text that holds it.
fn refuses_durations(
    family: &str,
    name: &str,
    body: &str,
    tokens: &[(&str, String)],
    changes: &[(&str, &str)],
) {
    for (number, (from, to)) in changes.iter().enumerate() {
        // A splice stands for each token of its text.
        let changed: Vec<_> = (tokens.iter().enumerate())
            .filter(|(at, token)| token.1.contains(from) && !tokens[..*at].contains(token))
            .map(|(_, token)| token)
            .map(|(role, text)| (*role, text, text.replace(from, to)))
            .collect();
        assert!(!changed.is_empty(), "{name}: {from}");
        let splices: Vec<_> = (changed.iter())
            .map(|(role, form, text)| (*role, Some(form.as_str()), text.as_str()))
            .collect();
        let name = format!("verification_{family}_duration_{name}_{number}");
        refuses_rewritten_tokens(family, &name, body, &splices);
    }
}

/// The texts of a form by the roles of its opening, of what stands between its operands and of its
/// closing.
fn duration_tokens(
    [open, between, close]: [&'static str; 3],
    (texts, end): (Vec<String>, String),
) -> Vec<(&'static str, String)> {
    let role = |at: usize| if at == 0 { open } else { between };
    let texts = texts.into_iter().enumerate();
    let mut tokens: Vec<_> = texts.map(|(at, text)| (role(at), text)).collect();
    tokens.push((close, end));
    tokens
}

const DURATION_BINARY: [&str; 3] = ["binary_open", "arithmetic_operator", "binary_close"];
const DURATION_CALL: [&str; 3] = [
    "scalar_call_open",
    "scalar_call_separator",
    "scalar_call_close",
];
/// The name of a case, its item, its roles, its form and the changes that are refused.
type DurationCase = (
    &'static str,
    &'static str,
    [&'static str; 3],
    pietto_sql::sql::postgres_durations::Form,
    &'static [(&'static str, &'static str)],
);

/// A `Duration` verifies only in its own form: a guard with another bound or text, or none, an
/// interval that a double cannot hold, another unit, sign, origin or width do not.
#[test]
fn row_verifier_refuses_other_duration_sql() {
    use pietto_semantic::semantic::times::MAX_DURATION;
    use pietto_sql::sql::failures::{
        DATE_OUT_OF_RANGE, DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW, INSTANT_OUT_OF_RANGE,
        TIMESTAMP_OUT_OF_RANGE,
    };
    use pietto_sql::sql::postgres_durations::{Form, default_origin, form, kept};
    let refuses = |name: &str, body: &str, tokens: &[(&str, String)], changes: &[(&str, &str)]| {
        refuses_durations("postgres", name, body, tokens, changes);
    };
    let tokens = |roles, asked| duration_tokens(roles, form(asked, true));
    let (binary, call) = (DURATION_BINARY, DURATION_CALL);
    let bound = MAX_DURATION + 1;
    let hours = Form::Unit {
        unit: 3_600_000_000,
        bound,
    };
    let moved = Form::Moved {
        operator: '+',
        first: false,
        bound: MAX_DURATION,
        instant: false,
    };
    let days = Form::MovedDate {
        operator: '-',
        first: false,
    };
    let week = Form::Bucket {
        width: 604_800_000_000,
        origin: default_origin(),
    };
    const OVERFLOW: (&str, &str) = (DURATION_OVERFLOW, DATE_OUT_OF_RANGE);
    const LATE: (&str, &str) = (TIMESTAMP_OUT_OF_RANGE, DURATION_OVERFLOW);
    let cases: [DurationCase; 13] = [
        (
            "unit",
            "hours(id)",
            call,
            hours,
            &[
                ("1000000000000000000", "2000000000000000000"),
                (" * 3600000000", " * 60000000"),
                ("NULLIF(COALESCE(NULLIF(", "COALESCE(COALESCE(NULLIF("),
                OVERFLOW,
            ],
        ),
        (
            "sum",
            "hours(id) + hours(id)",
            binary,
            Form::Sum {
                operator: '+',
                bound,
            },
            &[(" + ", " - "), ("-1000000000000000000", "-1"), OVERFLOW],
        ),
        (
            "product",
            "hours(id) * id",
            binary,
            Form::Product { bound },
            &[("CAST(NULLIF", "(NULLIF"), OVERFLOW],
        ),
        (
            "between",
            "now() - now()",
            binary,
            Form::BetweenTimestamps,
            &[("1000000", "1000"), (" - ", " + ")],
        ),
        (
            "moved",
            "now() + hours(id)",
            binary,
            moved,
            &[
                ("days' + ", "days' - "),
                ("23:59:59.5'", "23:59:59.6'"),
                ("40999-12-31", "40998-12-31"),
                ("0001-01-01", "-infinity"),
                (
                    " AS pg_catalog.text) || ' microseconds' AS interval)",
                    " AS pg_catalog.float8) * INTERVAL '1 microsecond' AS interval)",
                ),
                LATE,
            ],
        ),
        (
            "moved_instant",
            "instant(now(), \"UTC\") + hours(id)",
            binary,
            Form::Moved {
                operator: '+',
                first: false,
                bound: MAX_DURATION,
                instant: true,
            },
            &[
                ("days') AT TIME ZONE 'UTC')", "days'))"),
                (" AT TIME ZONE 'UTC') + ", ") + "),
                ("40999-12-31", "40998-12-31"),
                (INSTANT_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE),
            ],
        ),
        (
            "between_instants",
            "instant(now(), \"UTC\") - instant(now(), \"UTC\")",
            binary,
            Form::BetweenTimestamps,
            &[("1000000", "1000"), (" - ", " + ")],
        ),
        (
            "instant",
            "instant(now(), \"UTC\")",
            call,
            Form::Utc,
            &[("'UTC'", "'UTC+1'"), (" AT TIME ZONE 'UTC'", "")],
        ),
        (
            "moved_date",
            "date_of(now()) - days(id)",
            binary,
            days,
            &[
                ("3287182", "3287183"),
                ("' - ", "' + "),
                ("1000-01-01' + CAST", "1000-01-02' + CAST"),
            ],
        ),
        (
            "bucket",
            "date_bin(days(7), now())",
            call,
            week,
            &[
                ("431999999999", "0"),
                ("604800000000", "86400000000"),
                ("2000-01-03", "2000-01-02"),
                ("294276-12-31 12:00:00", "infinity"),
                LATE,
            ],
        ),
        (
            "quotient",
            "hours(id) / id",
            binary,
            Form::Quotient { zero: true },
            &[
                ("round(div(", "trunc(div("),
                (" * 10)", " * 100)"),
                ("'NaN'", "NULL"),
                (DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW),
            ],
        ),
        (
            "quotient_by_a_literal",
            "hours(id) / 2",
            binary,
            Form::Quotient { zero: false },
            &[("round(div(", "round(mod("), ("0.1, 0)", "0.1, 1)")],
        ),
        (
            "seconds",
            "total_seconds(hours(id))",
            call,
            Form::TotalSeconds,
            &[("0.000001", "0.001"), ("(18, 6)", "(18, 3)")],
        ),
    ];
    for (name, item, roles, asked, changes) in cases {
        let body = format!("query result:\n    from rows\n    select v = {item}\n");
        refuses(name, &body, &tokens(roles, asked), changes);
    }
    // Two sums, and one over a window.
    let (open, close) = kept(-MAX_DURATION, MAX_DURATION, DURATION_OVERFLOW);
    let table = "table spans:\n    from rows\n    select:\n        id\n        w = hours(id)\nquery result:\n    from spans\n    select:\n        s = sum(w)";
    for (name, over, [opening, closing]) in [
        (
            "total",
            "",
            ["aggregate_result_cast_open", "aggregate_result_cast_close"],
        ),
        (
            "window_total",
            " window(order by id)",
            ["window_result_cast_open", "window_result_cast_close"],
        ),
    ] {
        refuses(
            name,
            &format!("{table}{over}\n"),
            &[
                (opening, format!("CAST({open}")),
                (closing, format!("{close} AS pg_catalog.int8)")),
            ],
            &[
                ("1000000000000000000", "9223372036854775808"),
                ("GREATEST(LEAST(", "LEAST(GREATEST("),
                OVERFLOW,
            ],
        );
    }
    let mean = form(Form::Mean, true);
    let mean = duration_tokens(["decimal_recipe_text"; 3], mean);
    let table = table.replace("s = sum(w)", "s = avg(w)");
    for (name, over) in [("mean", ""), ("window_mean", " window(order by id)")] {
        let changes = [(" * 10)", ")"), ("round(", "trunc("), ("div(", "mod(")];
        refuses(name, &format!("{table}{over}\n"), &mean, &changes);
    }
}

/// A conversion in a named zone verifies only in its own form: no other zone, day of a probe, test,
/// policy, range, window or failure does.
#[test]
fn row_verifier_refuses_other_time_zone_sql() {
    use pietto_sql::sql::failures::{
        INSTANT_OUT_OF_RANGE, LOCAL_TIME_DUPLICATE, LOCAL_TIME_MISSING, TIMESTAMP_OUT_OF_RANGE,
    };
    use pietto_sql::sql::postgres_durations::Form;
    use pietto_sql::sql::time_zones::Zoned;
    use pietto_sql::sql::{mysql_durations, postgres_durations};
    const PARIS: (&str, &str) = ("'Europe/Paris'", "'Europe/London'");
    const EITHER: (&str, &str) = (" OR ", " AND ");
    let instant = |policy: &str| format!("instant(now(), \"Europe/Paris\", \"{policy}\")");
    let local = |zone: &str| format!("local(instant(now(), \"UTC\"), \"{zone}\")");
    let asked = |callee, zone, policy| Zoned::new(callee, zone, policy).map(Form::Zoned);
    type Case<'a> = (&'a str, String, Option<Form>, &'a [(&'a str, &'a str)]);
    let postgres: [Case; 5] = [
        (
            "earlier",
            instant("earlier"),
            asked("instant", "Europe/Paris", None),
            &[
                PARIS,
                EITHER,
                ("- INTERVAL '1 day'", "- INTERVAL '2 days'"),
                (INSTANT_OUT_OF_RANGE, TIMESTAMP_OUT_OF_RANGE),
                ("4714-11-24 12:00:00 BC", "-infinity"),
                ("9999-12-31 23:59:59.5", "9999-12-31 23:59:59.6"),
            ],
        ),
        (
            "later",
            instant("later"),
            asked("instant", "Europe/Paris", Some("later")),
            &[PARIS, ("+ INTERVAL", "- INTERVAL")],
        ),
        (
            "raise",
            instant("raise"),
            asked("instant", "Europe/Paris", Some("raise")),
            &[
                (LOCAL_TIME_MISSING, LOCAL_TIME_DUPLICATE),
                (LOCAL_TIME_DUPLICATE, INSTANT_OUT_OF_RANGE),
                (" AND ", " OR "),
            ],
        ),
        (
            "local",
            local("Europe/Paris"),
            asked("local", "Europe/Paris", None),
            &[PARIS, ("0999-12-31", "0998-12-31")],
        ),
        (
            "abbreviation",
            local("CET"),
            asked("local", "CET", None),
            &[("'Europe/Brussels'", "'CET'")],
        ),
    ];
    let mysql: [Case; 4] = [
        (
            "earlier",
            instant("earlier"),
            asked("instant", "Europe/Paris", None),
            &[
                PARIS,
                EITHER,
                ("DATE_SUB", "DATE_ADD"),
                ("INTERVAL 1 DAY", "INTERVAL 2 DAY"),
                ("9221226292855775808", "9221226120055775808"),
                ("2145743998999999", "2145743999000000"),
                ("CAST(9 AS SIGNED)", "CAST(8 AS SIGNED)"),
            ],
        ),
        (
            "later",
            instant("later"),
            asked("instant", "Europe/Paris", Some("later")),
            &[PARIS, ("DATE_ADD(TIMESTAMP", "DATE_SUB(TIMESTAMP")],
        ),
        (
            "raise",
            instant("raise"),
            asked("instant", "Europe/Paris", Some("raise")),
            &[("CAST(10 AS", "CAST(11 AS"), ("CAST(11 AS", "CAST(10 AS")],
        ),
        (
            "local",
            local("Europe/Paris"),
            asked("local", "Europe/Paris", None),
            &[
                PARIS,
                (" = 0, 'Europe/Paris', NULL)", " = 1, 'Europe/Paris', NULL)"),
                ("9221226120055775808", "9221226292855775808"),
            ],
        ),
    ];
    for (family, cases) in [("postgres", &postgres[..]), ("mysql", &mysql[..])] {
        for (name, item, asked, changes) in cases {
            let asked = asked.expect("a listed zone");
            let texts = match family {
                "mysql" => mysql_durations::form(asked, false),
                _ => postgres_durations::form(asked, true),
            };
            let tokens = duration_tokens(DURATION_CALL, texts);
            let body = format!("query result:\n    from rows\n    select v = {item}\n");
            refuses_durations(family, &format!("zone_{name}"), &body, &tokens, changes);
        }
    }
}

/// As on PostgreSQL: a MySQL sum with another number or bound, or none, another sign, unit or
/// order of the operands does not verify, nor does the text of a removed row where one is read.
#[test]
fn row_verifier_refuses_other_mysql_duration_sql() {
    use pietto_semantic::semantic::times::MAX_DURATION;
    use pietto_sql::sql::mysql_durations::form;
    use pietto_sql::sql::postgres_durations::{Form, default_origin};
    let bound = MAX_DURATION + 1;
    const DURATION: (&str, &str) = ("8223372036854775808", "8223372036854775807");
    const MOVED: (&str, &str) = ("8939359512055275808", "8223372036854775808");
    let (binary, call) = (DURATION_BINARY, DURATION_CALL);
    const INSTANT: (&str, &str) = ("8939359512055275807", "8939359512055275808");
    let cases: [DurationCase; 12] = [
        (
            "unit",
            "hours(id)",
            call,
            Form::Unit {
                unit: 3_600_000_000,
                bound,
            },
            &[
                DURATION,
                ("277777778", "277777777"),
                (" * 3600000000", " * 60000000"),
                ("GREATEST(LEAST(", "LEAST(GREATEST("),
            ],
        ),
        (
            "sum",
            "hours(id) - hours(id)",
            binary,
            Form::Sum {
                operator: '-',
                bound,
            },
            &[(" - ", " + "), DURATION, (" + (", " - (")],
        ),
        (
            "product",
            "hours(id) * id",
            binary,
            Form::Product { bound },
            &[
                (" AS DECIMAL(65, 0)", " AS SIGNED"),
                (" AS SIGNED)", " AS DECIMAL(65, 0))"),
                DURATION,
            ],
        ),
        (
            "between",
            "now() - now()",
            binary,
            Form::BetweenTimestamps,
            &[("(0 - T", "(0 + T"), ("MICROSECOND", "SECOND")],
        ),
        (
            "between_dates",
            "date_of(now()) - date_of(now())",
            binary,
            Form::BetweenDates,
            &[("86400000000", "3600000000")],
        ),
        (
            "moved",
            "now() + hours(id)",
            binary,
            Form::Moved {
                operator: '+',
                first: false,
                bound,
                instant: false,
            },
            &[
                MOVED,
                (") + ", ") - "),
                ("284012524799499999", "284012524799999999"),
                ("1000-01-01", "1000-01-02"),
            ],
        ),
        (
            "moved_instant",
            "instant(now(), \"UTC\") + hours(id)",
            binary,
            Form::Moved {
                operator: '+',
                first: false,
                bound,
                instant: true,
            },
            &[
                INSTANT,
                (" + 1)", ")"),
                ("284012524799500001", "284012524799500002"),
                ("1000-01-01", "1000-01-02"),
            ],
        ),
        (
            "moved_date",
            "days(id) + date_of(now())",
            binary,
            Form::MovedDate {
                operator: '+',
                first: true,
            },
            &[
                ("9223372036851488626", "9223372036851488625"),
                ("3287181", "3287182"),
                ("DIV 86400000000", "/ 86400000000"),
            ],
        ),
        (
            "bucket",
            "date_bin(days(7), now())",
            call,
            Form::Bucket {
                width: 604_800_000_000,
                origin: default_origin(),
            },
            &[
                MOVED,
                ("432000000000", "0"),
                ("284012956799499999", "284012524799499999"),
                ("DIV 604800000000", "DIV 86400000000"),
            ],
        ),
        (
            "quotient",
            "hours(id) / id",
            binary,
            Form::Quotient { zero: true },
            &[
                ("1 + ~", "0 + ~"),
                ("(0 - ", "(0 + "),
                ("ROUND(", "TRUNCATE("),
            ],
        ),
        (
            "quotient_by_a_literal",
            "hours(id) / 2",
            binary,
            Form::Quotient { zero: false },
            &[
                ("ROUND(", "FLOOR("),
                ("DECIMAL(19, 0)", "DECIMAL(18, 0)"),
                (" + 0.0)", ")"),
            ],
        ),
        (
            "seconds",
            "total_seconds(hours(id))",
            call,
            Form::TotalSeconds,
            &[("0.000001", "0.001"), ("(18, 6)", "(18, 3)")],
        ),
    ];
    for (name, item, roles, asked, changes) in cases {
        let body = format!("query result:\n    from rows\n    select v = {item}\n");
        let tokens = duration_tokens(roles, form(asked, false));
        refuses_durations("mysql", name, &body, &tokens, changes);
        // The text that stands for a row that a guard has removed.
        if pietto_sql::sql::mysql_durations::guarded(asked) {
            let bare = duration_tokens(roles, form(asked, true));
            let splices: Vec<_> = (tokens.iter().zip(&bare))
                .map(|((role, from), (_, to))| (*role, Some(from.as_str()), to.as_str()))
                .collect();
            let name = format!("verification_mysql_duration_bare_{name}");
            refuses_rewritten_tokens("mysql", &name, &body, &splices);
        }
    }
    let table = "table spans:\n    from rows\n    select:\n        id\n        w = hours(id)\nquery result:\n    from spans\n    select:\n        s = sum(w)";
    let (texts, close) = form(Form::Total, false);
    let tokens = [
        ("decimal_guard_open", texts.concat()),
        ("decimal_guard_close", close),
    ];
    for (name, over) in [("total", ""), ("window_total", " window(order by id)")] {
        refuses_durations(
            "mysql",
            name,
            &format!("{table}{over}\n"),
            &tokens,
            &[DURATION, (" AS SIGNED)", " AS DECIMAL(65, 0))")],
        );
    }
    let mean = duration_tokens(["decimal_recipe_text"; 3], form(Form::Mean, false));
    let table = table.replace("s = sum(w)", "s = avg(w)");
    for (name, over) in [("mean", ""), ("window_mean", " window(order by id)")] {
        let changes = [(" + 0.0)", ")"), ("ROUND(", "TRUNCATE(")];
        refuses_durations("mysql", name, &format!("{table}{over}\n"), &mean, &changes);
    }
}

/// A MySQL Float `sum` or `avg` verifies with the guard that reads the halves of a large total,
/// in groups and in windows, and only the statement with such a window pins the exact sliding sum.
#[test]
fn row_verifier_refuses_a_mysql_float_total_without_its_guard() {
    let table = "table floats:\n    from rows\n    select:\n        id\n        f = Float(key)\nquery result:\n    from floats\n";
    let grouped = format!("{table}    group by id\n    select:\n        id\n        m = avg(f)\n");
    let window =
        format!("{table}    select:\n        id\n        m = avg(f) window(order by id)\n");
    let (plain, exact) = (hint_of(false, false), hint_of(true, false));
    for (name, body, own, other) in [
        ("verification_float_groups", &grouped, &plain, &exact),
        ("verification_float_window", &window, &exact, &plain),
    ] {
        for splice in [
            ("total_guard_small", None, ") < 1e9 THEN "),
            ("total_guard_else", None, " ELSE "),
            ("total_guard_half", None, " * 1e0"),
            ("total_guard_close", None, " * 1e0 END"),
            ("mean_divide", None, " * "),
            ("statement_hint", Some(own.as_str()), other.as_str()),
        ] {
            refuses_rewritten_tokens("mysql", name, body, &[splice]);
        }
    }
}

/// MySQL calls over an equal window read its generated name, not an authored one; a FIRST_VALUE
/// leaves the name of a LAST_VALUE where a ROWS frame starts at the current row.
#[test]
fn row_verifier_refuses_a_mysql_call_that_reads_another_window() {
    let body = "query result:\n    from rows\n    let edge = window(order by id rows between current row and 2 following)\n    select:\n        id\n        low = first_value(key) window edge\n        least = first_value(id) window edge\n        high = last_value(key) window edge\n        place = rank() window(order by id)\n        before = lag(key) window(order by id)\n";
    let artifact = mysql_result("verification_shared_windows", body);
    let base = artifact.base().expect("base");
    let sql = String::from_utf8_lossy(&base.rendered.sql);
    let reads = |name: &str| sql.matches(&format!(" OVER `{name}`")).count();
    assert_eq!([reads("w0"), reads("w1"), reads("w2")], [1, 2, 2], "{sql}");
    for (from, to) in [("`w1`", "`w0`"), ("`w0`", "`w1`"), ("`w2`", "`w0`")] {
        let splice = ("window_reference", Some(from), to);
        refuses_rewritten(&*artifact, "shared windows", &[splice]);
    }
}

/// A rank that equals 1 verifies on MySQL only as `<= 1`, on PostgreSQL only as `= 1`, and so does
/// MySQL's test of another column or for another number, and of a rank that a JOIN reads.
#[test]
fn row_verifier_refuses_another_test_for_a_first_rank() {
    let cases = [
        ("mysql", "row_number()", "place == 1", " <= ", " = "),
        ("mysql", "rank()", "1 == place", " >= ", " = "),
        ("mysql", "dense_rank()", "place == 1", " <= ", " < "),
        ("mysql", "row_number()", "place == 2", " = ", " <= "),
        ("mysql", "ntile(2)", "place == 1", " = ", " <= "),
        ("mysql", "row_number()", "id == 1", " = ", " <= "),
        ("postgres", "row_number()", "place == 1", " = ", " <= "),
    ];
    for (i, (family, call, test, written, other)) in cases.into_iter().enumerate() {
        let body = format!(
            "table places:\n    from rows\n    select:\n        id\n        place = {call} window(order by id)\nquery result:\n    from places\n    where {test}\n    select id\n"
        );
        let name = format!("verification_first_rank_{i}");
        let splice = ("comparison_operator", Some(written), other);
        refuses_rewritten_tokens(family, &name, &body, &[splice]);
    }
    let places = "table places:\n    from rows\n    select:\n        id\n        place = row_number() window(order by id)\ntable firsts:\n    from places\n    where place == 1\n    select id\ntable kept:\n    from rows\n    select id\n";
    for (i, (body, written, other)) in [
        ("union all firsts, kept", " <= ", " = "),
        (
            "from rows\n    inner join firsts on firsts.id == rows.id\n    select id = rows.id",
            " = ",
            " <= ",
        ),
        (
            "let first:\n        capture rows\n        from firsts\n        where firsts.id > rows.id\n        select low = id\n        order by id\n        limit 1\n    from rows\n    cross join first\n    select id = rows.id, low = first.low",
            " = ",
            " <= ",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let body = format!("{places}query result:\n    {body}\n");
        let name = format!("verification_first_rank_read_{i}");
        let splice = ("comparison_operator", Some(written), other);
        refuses_rewritten_tokens("mysql", &name, &body, &[splice]);
    }
}

/// A `sum` of a Decimal verifies only with the type and, where MySQL's CAST would clamp a longer
/// total, with the conversion that fails for it, in groups and in windows.
#[test]
fn row_verifier_refuses_a_decimal_total_of_another_type_or_conversion() {
    let columns = [("price", 12, 2), ("wide", 20, 2)];
    let body = |sum: &str| {
        format!(
            "query result:\n    from rows\n    group by id\n    select:\n        id\n        m = sum({sum})\n"
        )
    };
    let window = |sum: &str| {
        format!(
            "query result:\n    from rows\n    select:\n        id\n        m = sum({sum}) window(order by id)\n"
        )
    };
    let refuses = |family: &str, name: &str, body: &str, splices: &[(&str, &str, &str)]| {
        let outcome = project_with(family, name, body, &columns, None);
        let artifact = (outcome.artifact.as_ref()).expect("VERIFIED");
        for (role, form, other) in splices {
            refuses_rewritten(&**artifact, name, &[(role, Some(form), other)]);
        }
    };
    let (open, close) = ("decimal_guard_open", "decimal_guard_close");
    let returning =
        |type_: &str| format!(" AS JSON), _utf8mb4'$' RETURNING {type_} ERROR ON ERROR)");
    let guard = returning("DECIMAL(38,2)");
    let others = [
        returning("DECIMAL(39,2)"),
        returning("DECIMAL(38,3)"),
        " AS JSON), _utf8mb4'$' RETURNING DECIMAL(38,2))".to_owned(),
        " AS JSON), '$' RETURNING DECIMAL(38,2) ERROR ON ERROR)".to_owned(),
        " AS DECIMAL(38,2))".to_owned(),
    ];
    let mut guarded = vec![(open, "JSON_VALUE(CAST(", "CAST(CAST(")];
    guarded.extend(others.iter().map(|other| (close, &*guard, &**other)));
    let cast = |role: &'static str, form: &'static str, others: [&'static str; 2]| {
        others.map(|other| (role, form, other))
    };
    for (kind, body, role) in [
        (
            "groups",
            &body as &dyn Fn(&str) -> String,
            "aggregate_result_cast_close",
        ),
        ("window", &window, "window_result_cast_close"),
    ] {
        let name = |target: &str| format!("verification_decimal_{kind}_{target}");
        refuses("mysql", &name("mysql_wide"), &body("wide"), &guarded);
        let others = [" AS DECIMAL(31,3))", " AS DECIMAL(30,2))"];
        let splices = cast(role, " AS DECIMAL(31,2))", others);
        refuses("mysql", &name("mysql"), &body("price"), &splices);
        let others = [
            " AS pg_catalog.numeric(38, 3))",
            " AS pg_catalog.numeric(39, 2))",
        ];
        let splices = cast(role, " AS pg_catalog.numeric(38, 2))", others);
        refuses("postgres", &name("postgres"), &body("wide"), &splices);
    }
}

/// A bound exact number verifies only under the cast to the type of its slot: the digits of the
/// literal where it is part of a value, and every number that both servers hold where a test
/// reads it.
#[test]
fn row_verifier_refuses_a_bound_number_of_another_type() {
    for (family, release, encoding, case, protocol, id, price) in [
        (
            "postgres",
            "18.6",
            "UTF8",
            "quoted_exact",
            "postgres_extended",
            "pg_int8",
            "pg_numeric",
        ),
        (
            "mysql",
            "8.4.12",
            "utf8mb4",
            "lower_case_table_names=0",
            "mysql_prepared",
            "my_bigint",
            "my_decimal",
        ),
    ] {
        let digits = r#""precision":9,"scale":2"#;
        let field = |ordinal: usize, name: &str, storage: &str, domain: &str| {
            format!(
                r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{domain},"nullable":false,"storage":{storage}}}}}"#
            )
        };
        let fields = [
            field(
                0,
                "id",
                &format!(r#"{{"kind":"{id}"}}"#),
                r#"{"kind":"int_range","max":"5","min":"0"}"#,
            ),
            field(
                1,
                "price",
                &format!(r#"{{"kind":"{price}",{digits}}}"#),
                &format!(r#"{{"kind":"decimal",{digits}}}"#),
            ),
        ];
        let premise = |key: &str, scope: &str, value: &str| {
            format!(r#"{{"key":"{key}","scope":"{scope}","value":{value}}}"#)
        };
        let environment = [
            ("client_encoding", encoding),
            ("operator_environment", "builtin_only"),
            ("identifier_case", case),
            ("parameter_protocol", protocol),
        ]
        .map(|(key, value)| premise(key, "statement", &format!("\"{value}\"")));
        let contract = format!(
            r#"{{"environment":[{}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{}],"premises":[{},{}],"relation":{{"name":"rows","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"{family}","release":"{release}"}}}}"#,
            environment.join(","),
            fields.join(","),
            premise("row_domain_matches", "source", "true"),
            premise("read_only_object", "source", "true"),
        );
        let main = format!(
            "shape Row:\n    id: Int\n    price: Decimal(9, 2)\nsource rows: Row = {family}.table(\"rows\")\nquery result:\n    from rows\n    where price * 0.0001 > 1.5\n    select id\n"
        );
        let name = format!("verification_bound_number_{family}");
        let outcome = emitted(&name, family, &main, &contract);
        let artifact = outcome.artifact.clone();
        let artifact = artifact.unwrap_or_else(|| panic!("{name}: {:?}", outcome.blockers));
        let (typed, compared, others) = match family {
            "postgres" => (
                " AS pg_catalog.numeric(4,4))",
                " AS pg_catalog.numeric)",
                [
                    " AS pg_catalog.numeric(5,5))",
                    " AS pg_catalog.numeric(2,1))",
                ],
            ),
            _ => (
                " AS DECIMAL(4,4))",
                " AS DECIMAL(65,30))",
                [" AS DECIMAL(5,5))", " AS DECIMAL(2,1))"],
            ),
        };
        for (form, other) in [
            (typed, compared),
            (typed, others[0]),
            (compared, typed),
            (compared, others[1]),
        ] {
            refuses_rewritten(&*artifact, &name, &[("anchor_close", Some(form), other)]);
        }
    }
}

/// A quantile verifies only between the two values around its position, with the step and the
/// digits of its fraction, and in MySQL over the rank and the count of the values of its group.
#[test]
fn row_verifier_refuses_another_quantile() {
    let columns = [("price", 12, 2)];
    let body = |value: &str| {
        format!(
            "query result:\n    from rows\n    group by id\n    select:\n        id\n        m = median({value})\n"
        )
    };
    let ranks = [
        ("aggregate_count_none", " IS NULL", " IS NOT NULL"),
        ("aggregate_count_window", "COUNT(*) OVER (", "SUM(1) OVER ("),
        (
            "aggregate_rank_window",
            "ROW_NUMBER() OVER (",
            "RANK() OVER (",
        ),
    ];
    let mysql = [
        (
            "aggregate_quantile",
            "SUM(CASE WHEN ABS(",
            "MAX(CASE WHEN ABS(",
        ),
        (
            "aggregate_quantile",
            " - 1)) < 1 THEN ",
            " - 1)) <= 1 THEN ",
        ),
        ("aggregate_quantile", " * (1 - ABS(", " * (2 - ABS("),
        ("aggregate_fraction", "0.5", "0.6"),
        (
            "aggregate_result_cast_close",
            " AS DECIMAL(13,3))",
            " AS DECIMAL(12,2))",
        ),
    ];
    let postgres = [
        (
            "aggregate_quantile",
            " IS NOT NULL))[CAST(floor((",
            " IS NOT NULL))[CAST(ceil((",
        ),
        ("aggregate_quantile", " ORDER BY +", " ORDER BY -"),
        ("aggregate_fraction", "0.5", "0.6"),
        (
            "aggregate_result_cast_close",
            " AS pg_catalog.numeric(13, 3))",
            " AS pg_catalog.numeric(12, 2))",
        ),
    ];
    let floats = [(
        "aggregate_quantile",
        "(GREATEST(MAX(CASE WHEN ",
        "(LEAST(MAX(CASE WHEN ",
    )];
    let ints = [(
        "aggregate_quantile",
        " - 1))) + 1 THEN CAST(",
        " - 1))) + 2 THEN CAST(",
    )];
    let refuses = |family: &str, name: &str, value: &str, splices: &[(&str, &str, &str)]| {
        let decimals: &[_] = if value == "price" { &columns } else { &[] };
        let outcome = project_with(family, name, &body(value), decimals, None);
        let artifact = (outcome.artifact.as_ref()).expect("VERIFIED");
        for (role, form, other) in splices {
            refuses_rewritten(&**artifact, name, &[(role, Some(form), other)]);
        }
    };
    refuses("mysql", "verification_median_mysql", "price", &mysql);
    refuses(
        "postgres",
        "verification_median_postgres",
        "price",
        &postgres,
    );
    refuses("mysql", "verification_median_float", "ratio", &floats);
    refuses("mysql", "verification_median_int", "key", &ints);
    refuses("mysql", "verification_median_ranks", "key", &ranks);
    // PostgreSQL writes a Float again for each value and count that it reads, and each writing
    // binds the parameter in it.
    let name = "verification_median_parameter";
    let query = "query result(n: Int):\n    from rows\n    select m = median(Float(key + n))\n";
    let artifact = result_on("postgres", name, query);
    let base = artifact.base().expect("base");
    assert_eq!(base.parameter_uses.len(), 20);
    for splice in [
        ("aggregate_quantile", Some(" ORDER BY +"), " ORDER BY -"),
        ("arithmetic_operator", None, " - "),
    ] {
        refuses_rewritten(&*artifact, name, &[splice]);
    }
}

/// Of the MySQL calendar calls, a truncation from another first day, with another bound or
/// failure, a shift with a Date's range or failure, a month count without its correction and a
/// part of another field or week mode do not verify.
#[test]
fn row_verifier_refuses_other_mysql_calendar_sql() {
    use pietto_sql::sql::failures::mysql_raise;
    let refuses = |name: &str, item: &str, role: &str, form: &str, text: &str| {
        let name = format!("verification_mysql_calendar_{name}");
        let body = format!("query result:\n    from rows\n    select v = {item}\n");
        refuses_rewritten_tokens("mysql", &name, &body, &[(role, Some(form), text)]);
    };
    let between = "scalar_call_separator";
    let count = "TIMESTAMPDIFF(WEEK, DATE '0001-01-01', ";
    let week = |bound: &str, raise: &str| format!(") < {bound} THEN {raise} ELSE {count}");
    let monday = "DATE '1000-01-06'";
    let guard = week(monday, &mysql_raise(7));
    for (name, text) in [
        ("bound", guard.replace("01-06", "01-05")),
        ("number", week(monday, &mysql_raise(6))),
        ("null", week(monday, "NULL")),
        ("first_day", guard.replace("0001-01-01", "0001-01-02")),
    ] {
        let name = format!("week_{name}");
        refuses(&name, "date_trunc(\"week\", now())", between, &guard, &text);
    }
    refuses(
        "week_date",
        "date_trunc(\"week\", date_of(now()))",
        between,
        &week(monday, &mysql_raise(6)),
        &week(monday, &mysql_raise(7)),
    );
    refuses_rewritten_tokens(
        "mysql",
        "verification_mysql_calendar_week_missing_row",
        "query result:\n    from rows\n    select v = date_trunc(\"week\", now())\n",
        &[
            (between, Some("CASE WHEN DATE("), "CASE WHEN "),
            (between, Some(&guard), &guard[1..]),
        ],
    );
    refuses(
        "week_again",
        "date_trunc(\"week\", add_months(now(), id))",
        between,
        ", INTERVAL ",
        ", INTERVAL 1 + ",
    );
    refuses(
        "quarter_carrier",
        "date_trunc(\"quarter\", now())",
        between,
        " WHEN 'quarter' THEN DATE_ADD(TIMESTAMP '0001-01-01 00:00:00.000000', INTERVAL ",
        " WHEN 'quarter' THEN DATE_ADD(TIMESTAMP '0001-01-01 00:00:00', INTERVAL ",
    );
    refuses(
        "second_unit",
        "date_trunc(\"second\", now())",
        "scalar_call_close",
        ") SECOND) END",
        ") MINUTE) END",
    );
    let shift = "add_months(now(), id)";
    let last = |end: &str, number: u8| {
        format!(
            ", TIMESTAMP '9999-12-31 {end}') THEN {} ELSE ",
            mysql_raise(number)
        )
    };
    let guard = last("23:59:59.499999", 7);
    for (name, text) in [
        ("shift_last", last("23:59:59.999999", 7)),
        ("shift_number", last("23:59:59.499999", 6)),
    ] {
        refuses(name, shift, between, &guard, &text);
    }
    let low = |first: &str| format!(", TIMESTAMP '{first} 00:00:00') AND TIMESTAMPDIFF(MONTH, ");
    refuses(
        "shift_low",
        shift,
        between,
        &low("1000-01-01"),
        &low("0001-01-01"),
    );
    refuses(
        "months",
        "months_between(now(), add_months(now(), id))",
        between,
        ") MONTH) > ",
        ") MONTH) >= ",
    );
    for (name, role, form, text) in [
        (
            "iso_week",
            "scalar_call_close",
            ", 3) AS SIGNED)",
            ") AS SIGNED)",
        ),
        (
            "iso_year",
            "scalar_call_close",
            ", 3) DIV 100 AS SIGNED)",
            ", 1) DIV 100 AS SIGNED)",
        ),
        (
            "weekday",
            "scalar_call_open",
            "CAST(WEEKDAY(",
            "CAST(DAYOFWEEK(",
        ),
        (
            "day_of_year",
            "scalar_call_open",
            "CAST(DAYOFYEAR(",
            "CAST(DAYOFMONTH(",
        ),
        (
            "quarter",
            "scalar_call_open",
            "CAST(QUARTER(",
            "CAST(MONTH(",
        ),
        ("second", "scalar_call_open", "CAST(SECOND(", "CAST(MINUTE("),
        (
            "microsecond",
            "scalar_call_open",
            "CAST(MICROSECOND(",
            "CAST(SECOND(",
        ),
    ] {
        refuses(name, &format!("{name}(now())"), role, form, text);
    }
}

/// A MySQL window whose frame leaves out the current row verifies only with its test for a row on
/// that side of it, and a count only with the zero of an empty frame.
#[test]
fn row_verifier_refuses_a_mysql_frame_without_its_row_test() {
    let body = |parameter: &str, call: &str, bounds: &str| {
        format!(
            "query result{parameter}:\n    from rows\n    select n = {call} window(order by id rows between {bounds})\n"
        )
    };
    let before = body("", "count()", "2 preceding and 1 preceding");
    let after = body("", "last_value(id)", "1 following and 2 following");
    let bound = body("(k: Int)", "count(id)", "k following and 2 following");
    for (name, body, splice) in [
        ("open", &before, ("frame_row_open", None, "CASE WHEN NOT ")),
        ("rank", &before, ("frame_row_call", None, "RANK()")),
        ("any", &before, ("frame_row_then", None, " > 0 THEN ")),
        (
            "null",
            &before,
            ("frame_row_close", Some(" ELSE 0 END"), " END"),
        ),
        ("lag", &after, ("frame_row_call", None, "LAG(1)")),
        ("two", &after, ("frame_row_then", None, " = 2 THEN ")),
        (
            "zero",
            &after,
            ("frame_row_close", Some(" END"), " ELSE 0 END"),
        ),
        ("one", &bound, ("frame_row_or", None, " = 1 OR ")),
    ] {
        let name = format!("verification_frame_row_{name}");
        refuses_rewritten_tokens("mysql", &name, body, &[splice]);
    }
    // A frame that can hold the current row, and PostgreSQL, have no test.
    for (family, bounds) in [
        ("mysql", "3 preceding and 0 preceding"),
        ("mysql", "1 preceding and 1 following"),
        ("postgres", "2 preceding and 1 preceding"),
    ] {
        let query = body("", "count(id)", bounds);
        let artifact = result_on(family, "verification_frame_rows", &query);
        let sql = &artifact.base().expect("base").rendered.sql;
        assert!(!String::from_utf8_lossy(sql).contains("CASE"));
    }
}

/// PostgreSQL's `lpad` over a `bigint` width verifies only with its guard: not with another
/// bound or failure, nor with a failure that PostgreSQL can fold while it plans.
#[test]
fn row_verifier_refuses_a_wide_lpad_without_its_guard() {
    use pietto_sql::sql::failures::LPAD_RESULT_LIMIT;
    let body =
        "query result:\n    from rows\n    select t = lpad(Text(id), id * 1000000000, \"0\")\n";
    let between = "scalar_call_separator";
    let held = |last: &str| format!(" BETWEEN 0 AND {last} THEN CAST(");
    let failed = |text: &str| format!(" THEN CAST('{text}' || left(");
    let read = |form: &str| format!("{form} AS pg_catalog.int4)) AS pg_catalog.int4) END, ");
    for (name, form, text) in [
        ("limit", held("268435454"), held("268435455")),
        ("text", failed(LPAD_RESULT_LIMIT), failed("Pietto lpad")),
        ("read", read(" * 0"), read("")),
    ] {
        let name = format!("verification_wide_lpad_{name}");
        refuses_rewritten_tokens("postgres", &name, body, &[(between, Some(&form), &text)]);
    }
}

/// A MySQL text that is typed too short is cut in a stored table: a growing `replace`, a
/// `NULLIF` of Dates and an Int's text verify only with their casts.
#[test]
fn row_verifier_refuses_a_mysql_value_without_its_type() {
    let refuses = |name: &str, value: &str, splices: &[(&str, Option<&str>, &str)]| {
        let body = format!("query result:\n    from rows\n    select v = {value}\n");
        let name = format!("verification_mysql_type_{name}");
        refuses_rewritten_tokens("mysql", &name, &body, splices);
    };
    let text = |characters: &str| {
        format!(" AS CHAR({characters}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin")
    };
    refuses(
        "integer",
        "Text(id)",
        &[("cast_close", Some(&text("20")), &text("19"))],
    );
    let open = |form| ("scalar_call_open", Some(form), "REPLACE(");
    let close = ("scalar_call_close", None, ")");
    refuses(
        "replace",
        "replace(Text(id), \"1\", \"ab\")",
        &[open("CAST(REPLACE("), close],
    );
    refuses(
        "nullif",
        "nullif(date_of(now()), add_months(date_of(now()), 1))",
        &[(
            "scalar_call_close",
            Some(") AS CHAR) AS DATE)"),
            ") AS CHAR) AS DATETIME(6))",
        )],
    );
}

/// A `Text` literal beside a `Date` verifies only under the cast to `DATE`, though the comparison
/// law admits a `Timestamp` there too.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the emitter shares its tree in `Arc`s of one thread
fn verifier_refuses_a_date_literal_cast_to_another_type() {
    use pietto_ast::ast_nodes::Ast;
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission_rows::RowValue;
    use pietto_plan::_project::project_sql_emission_parameters::SQLAnchor;
    type Operands = fn(&Ast, &str, Vec<RowValue>) -> Vec<RowValue>;
    let query =
        "query result:\n    from rows\n    where date_of(now()) >= \"2024-01-01\"\n    select id\n";
    let emitted = mysql_artifact("verification_date_literal", query);
    let base = (emitted.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("VERIFIED");
    let sql = String::from_utf8_lossy(&base.rendered.sql);
    assert!(sql.contains("CAST('2024-01-01' AS DATE)"), "{sql}");
    let timestamp: Operands = |_, _, values| {
        (values.into_iter())
            .map(|value| match value {
                RowValue::SQLAnchor(anchor) => RowValue::SQLAnchor(Arc::new(SQLAnchor {
                    original: anchor.original.clone(),
                    physical_type: "my_datetime".to_owned(),
                    operand: anchor.operand.clone(),
                    label: None,
                })),
                value => value,
            })
            .collect()
    };
    let _patch = patch("rows.civil_operands", timestamp);
    let forged = mysql_artifact("verification_date_literal_forged", query);
    let details: Vec<_> = (forged.blockers.iter())
        .map(|b| (b.code.as_str(), b.detail.as_str()))
        .collect();
    assert_eq!(forged.status, "BLOCKED");
    assert_eq!(details, [("PIE-B1008", "internal_plan_ast_correspondence")]);
}

/// MySQL rounds a DATETIME to a day to look it up in an index on a DATE: a test of the bare
/// `Date` beside a `Timestamp` does not verify.
#[test]
fn row_verifier_refuses_a_bare_date_beside_a_timestamp() {
    let body = "query result:\n    from rows\n    where date_of(now()) == now() and same_value(now(), date_of(now())) and date_of(now()) <= now() <= date_of(now())\n    select id\n";
    let splices = [
        ("cast_open", Some("CAST("), ""),
        ("cast_close", Some(" AS DATETIME(6))"), ""),
    ];
    refuses_rewritten_tokens("mysql", "verification_civil_cast", body, &splices);
}

/// Beside the semijoin of a test that reads no outer row MySQL drops the filter of another
/// semijoin: a WHERE with the bare test does not verify.
#[test]
fn row_verifier_refuses_a_bare_existence_test_without_an_outer_row() {
    let body = "table keys:\n    from others\n    where id > 1\n    select id\nquery result:\n    from rows\n    where any(e.id > 2 for e in others) and rows.id in keys\n    select id = rows.id\n";
    refuses_rewritten_tokens("mysql", "verification_rowless_existence", body, BARE);
}

/// MySQL misruns the antijoin of a `not any` beside a semijoin where it runs both once per outer
/// row: the condition of a test with the bare `not any` does not verify.
#[test]
fn row_verifier_refuses_a_bare_antijoin_beside_a_semijoin_in_a_test() {
    let body = "query result:\n    from rows\n    where any(o.id == rows.key and not any(k.key == o.id for k in rows) and any(m.id == o.id for m in rows) for o in others)\n    select id\n";
    refuses_rewritten_tokens("mysql", "verification_nested_antijoin", body, BARE);
}

/// MySQL loses copies of a row in an INTERSECT ALL that outgrows its buffer: the set without
/// its row numbers and with ALL does not verify.
#[test]
fn row_verifier_refuses_a_mysql_intersect_all_without_row_numbers() {
    let body = "table a:\n    from rows\n    select k = key\ntable b:\n    from others\n    select k = key\ntable i:\n    intersect all a, b\nquery result:\n    from rows\n    where rows.key in i\n    select id = rows.id\n";
    let mut splices: Vec<(&str, Option<&str>, &str)> = [
        "set_number_open",
        "set_number_scope",
        "set_number_qualifier",
        "set_number_column",
        "set_number_close",
    ]
    .map(|role| (role, None, ""))
    .to_vec();
    splices.push((
        "set_operator",
        Some(" INTERSECT DISTINCT "),
        " INTERSECT ALL ",
    ));
    refuses_rewritten_tokens("mysql", "verification_numbered_set", body, &splices);
}

/// The hint token of a MySQL statement with such a window or an INTERSECT or EXCEPT.
fn hint_of(windows: bool, sets: bool) -> String {
    use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
    let needs = MysqlNeeds {
        windows,
        sets,
        ..MysqlNeeds::default()
    };
    format!("{} ", mysql_hint(needs))
}

/// A MySQL statement verifies with `hash_set_operations=off` where an INTERSECT or EXCEPT stands
/// anywhere in it, and without it where none does: neither with the hint of the other.
#[test]
fn row_verifier_refuses_a_mysql_set_without_its_switch() {
    let sides = "table a:\n    from rows\n    select k = key\ntable b:\n    from others\n    select k = key\n";
    let read = "query result:\n    from s\n    select k\n";
    let window = "query result:\n    from s\n    select:\n        k\n        m = avg(k) window(order by k)\n";
    for (name, body, windows, sets) in [
        (
            "final",
            "query result:\n    intersect distinct a, b\n",
            false,
            true,
        ),
        ("all", "query result:\n    except all a, b\n", false, true),
        (
            "cte",
            &format!("table s:\n    except distinct a, b\n{read}"),
            false,
            true,
        ),
        (
            "below_union",
            "table s:\n    intersect all a, b\nquery result:\n    union all s, a\n",
            false,
            true,
        ),
        (
            "test",
            "table s:\n    except distinct a, b\nquery result:\n    from rows\n    where not any(z.k == rows.key for z in s)\n    select id\n",
            false,
            true,
        ),
        (
            "window",
            &format!("table s:\n    except distinct a, b\n{window}"),
            true,
            true,
        ),
        (
            "union",
            &format!("table s:\n    union distinct a, b\n{read}"),
            false,
            false,
        ),
        (
            "union_all",
            "query result:\n    union all a, b\n",
            false,
            false,
        ),
        (
            "floats",
            "table c:\n    from rows\n    select r = percent_rank() window(order by id)\nquery result:\n    intersect distinct c, c\n",
            false,
            false,
        ),
    ] {
        let (own, other) = (hint_of(windows, sets), hint_of(windows, !sets));
        let splice = [("statement_hint", Some(own.as_str()), other.as_str())];
        let body = format!("{sides}{body}");
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_hint_{name}"),
            &body,
            &splice,
        );
    }
}

/// A MySQL statement verifies with `index_merge_intersection=off` where MySQL may plan a table
/// again and intersect its indexes, and without it elsewhere: neither with the hint of the other.
#[test]
fn row_verifier_refuses_a_mysql_table_planned_again_without_its_switch() {
    use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
    let hint = |again| {
        let needs = MysqlNeeds {
            again,
            ..MysqlNeeds::default()
        };
        format!("{} ", mysql_hint(needs))
    };
    let join = |on: &str| {
        format!(
            "query result:\n    from rows\n    inner join others on {on}\n    select id = rows.id\n"
        )
    };
    for (name, body, again) in [
        (
            "or",
            join("others.key == rows.key or others.id == rows.id"),
            true,
        ),
        (
            "list",
            join("others.key in (rows.key, rows.id) and others.id in (rows.id, 7)"),
            true,
        ),
        (
            "test",
            "query result:\n    from rows\n    where any(o.key == rows.key or o.id == rows.id for o in others)\n    select id\n".to_owned(),
            true,
        ),
        (
            "relation",
            "table j:\n    from rows\n    inner join others on others.id == rows.id\n    select:\n        k = rows.key\n        o = others.key\nquery result:\n    from j\n    where k == 1 or o == 2\n    select k\n".to_owned(),
            true,
        ),
        (
            "bound",
            join("others.key == 1 and others.id == 2 and others.id > rows.id"),
            true,
        ),
        (
            "equalities",
            join("others.key == rows.key and others.id == rows.id"),
            false,
        ),
        (
            "one_table",
            join("others.key == rows.key and rows.id > 1"),
            false,
        ),
        (
            "no_join",
            "query result:\n    from rows\n    where id == 1 or key == 2\n    select id\n".to_owned(),
            false,
        ),
    ] {
        let (own, other) = (hint(again), hint(!again));
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_again_{name}"),
            &body,
            &[("statement_hint", Some(own.as_str()), other.as_str())],
        );
    }
}

/// A MySQL statement verifies with a smaller search depth, and without semijoins, where it joins nine
/// relations that MySQL stores and one more, and without both where one JOIN fewer or an `any` is there:
/// neither with the hint of the other, nor with the depth of a larger JOIN.
#[test]
fn row_verifier_refuses_many_joins_without_their_search_depth() {
    use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
    let hint = |many| {
        let needs = MysqlNeeds {
            many,
            ..MysqlNeeds::default()
        };
        format!("{} ", mysql_hint(needs))
    };
    let query = |joins: usize, rest: &str| {
        let mut text = "table g:\n    from rows\n    group by:\n        key\n    select:\n        key\n        n = count()\nquery result:\n".to_owned();
        for at in 1..=joins {
            text += &format!("    let g{at} = g\n");
        }
        text += "    from g\n";
        for at in 1..=joins {
            text += &format!("    inner join g{at} on g.key == g{at}.key\n");
        }
        format!("{text}{rest}    select:\n        k = g.key\n")
    };
    let any = "    where any(o.id == g.n for o in others)\n";
    for (name, body, many, other) in [
        ("ten", query(9, ""), Some(7), None),
        ("ten_as_eleven", query(9, ""), Some(7), Some(6)),
        ("eleven", query(10, ""), Some(6), Some(7)),
        ("nine", query(8, ""), None, Some(7)),
        ("any", query(9, any), None, Some(7)),
    ] {
        let (own, other) = (hint(many), hint(other));
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_many_{name}"),
            &body,
            &[("statement_hint", Some(own.as_str()), other.as_str())],
        );
    }
}

/// A MySQL statement verifies with `duplicateweedout=off` where MySQL may lose the duplicates of a
/// test or keep them, and without it elsewhere: neither with the hint of the other.
#[test]
fn row_verifier_refuses_mysql_tests_of_several_tables_without_their_switch() {
    use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
    let hint = |doubled| {
        let needs = MysqlNeeds {
            doubled,
            ..MysqlNeeds::default()
        };
        format!("{} ", mysql_hint(needs))
    };
    let test = "any(o.id == rows.id for o in others)";
    let two = "any(x.id == rows.key and any(y.id == x.key for y in others) for x in others)";
    for (name, tests, doubled) in [
        ("beside", format!("{test} and not {two}"), true),
        ("itself", format!("{two} and not {test}"), true),
        ("alone", two.to_string(), false),
        (
            "one",
            format!("{test} and not any(x.id == rows.key for x in others)"),
            false,
        ),
    ] {
        let body = format!("query result:\n    from rows\n    where {tests}\n    select id\n");
        let (own, other) = (hint(doubled), hint(!doubled));
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_doubled_{name}"),
            &body,
            &[("statement_hint", Some(own.as_str()), other.as_str())],
        );
    }
}

/// Where its tests read too many tables for one plan it verifies with `semijoin=off` alone.
#[test]
fn row_verifier_refuses_mysql_tests_of_too_many_tables_without_their_switch() {
    use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
    let hint = |unjoined: bool| {
        let needs = MysqlNeeds {
            doubled: !unjoined,
            unjoined,
            ..MysqlNeeds::default()
        };
        format!("{} ", mysql_hint(needs))
    };
    let two = "any(x.id == rows.key and any(y.id == x.key for y in others) for x in others)";
    for (name, tests, unjoined) in [("many", 4, true), ("few", 3, false)] {
        let body = format!(
            "query result:\n    from rows\n    where {}not {two}\n    select id\n",
            format!("{two} and ").repeat(tests)
        );
        let (own, other) = (hint(unjoined), hint(!unjoined));
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_unjoined_{name}"),
            &body,
            &[("statement_hint", Some(own.as_str()), other.as_str())],
        );
    }
}

/// A MySQL statement verifies with `materialization=off` where a query holds a test that MySQL may
/// store and read for another, and without it elsewhere: neither with the hint of the other.
#[test]
fn row_verifier_refuses_mysql_tests_read_for_each_other_without_their_switch() {
    use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
    let hint = |stored| {
        let needs = MysqlNeeds {
            stored,
            ..MysqlNeeds::default()
        };
        format!("{} ", mysql_hint(needs))
    };
    let far = "not any(x.key < rows.key for x in others)";
    let own = "not any(y.key != o.id for y in others)";
    for (name, tests, stored) in [
        ("two", format!("{far} and {own}"), true),
        ("one", format!("{far} and o.id + o.key == 1"), true),
        (
            "lost",
            "not any(x.key + rows.key == x.key and x.key == o.id for x in others)".to_string(),
            true,
        ),
        (
            "own",
            format!("{own} and not any(x.key < o.key for x in others)"),
            false,
        ),
    ] {
        let body = format!(
            "query result:\n    from rows\n    where any(o.id == rows.id and {tests} for o in others)\n    select id\n"
        );
        let (own, other) = (hint(stored), hint(!stored));
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_stored_{name}"),
            &body,
            &[("statement_hint", Some(own.as_str()), other.as_str())],
        );
    }
}

/// In MySQL's table of a UNION DISTINCT a key lookup finds no NULL and a semijoin takes rows for
/// one: the CTE as a UNION DISTINCT in a derived table does not verify, whether a column may be
/// NULL (`key`) or not (`id`).
#[test]
fn row_verifier_refuses_a_mysql_union_distinct_that_is_read() {
    let splices = [
        ("distinct", Some("DISTINCT "), ""),
        ("set_operator", Some(" UNION ALL "), " UNION DISTINCT "),
    ];
    for column in ["key", "id"] {
        let body = format!(
            "table a:\n    from rows\n    select k = {column}\ntable b:\n    from others\n    select k = {column}\ntable un:\n    union distinct a, b\nquery result:\n    from rows\n    where rows.{column} not in un\n    select id = rows.id\n"
        );
        let name = format!("verification_union_distinct_{column}");
        refuses_rewritten_tokens("mysql", &name, &body, &splices);
    }
}

/// The verifier derives where NULL sorts from the key's type and the authored words: an order
/// without the words that place NULL, with the other place, or with words that a key that is
/// never `None` does not take, does not verify in a relation or in a window.
#[test]
fn row_verifier_refuses_an_order_that_places_null_elsewhere() {
    let last = " NULLS LAST";
    for (site, direction, body) in [
        (
            "relation",
            "order_direction",
            "query result:\n    from rows\n    select id\n    order by KEY\n",
        ),
        (
            "window",
            "window_order_direction",
            "query result:\n    from rows\n    select:\n        n = rank() window(order by KEY)\n",
        ),
    ] {
        for (family, key, role, form, text) in [
            ("postgres", "key desc", "order_nulls", last, ""),
            ("postgres", "key desc", "order_nulls", last, " NULLS FIRST"),
            ("postgres", "key", direction, " ASC", " ASC NULLS LAST"),
            (
                "postgres",
                "id desc",
                direction,
                " DESC",
                " DESC NULLS LAST",
            ),
            (
                "mysql",
                "key",
                "order_null_prefix",
                " IS NULL, ",
                " IS NULL DESC, ",
            ),
            (
                "mysql",
                "key desc nulls first",
                "order_null_prefix",
                " IS NULL DESC, ",
                " IS NULL, ",
            ),
        ] {
            let name = format!("verification_null_order_{site}_{family}");
            let artifact = result_on(family, &name, &body.replace("KEY", key));
            refuses_rewritten(&*artifact, &name, &[(role, Some(form), text)]);
        }
        let name = format!("verification_null_order_{site}_bare");
        let (first, column) = match site {
            "relation" => ("order_scope", "`t0`.`c1`"),
            _ => ("window_order_scope", "`s0`.`key`"),
        };
        let artifact = result_on("mysql", &name, &body.replace("KEY", "key"));
        let test = format!("{column} IS NULL, ");
        let edits = [(first, "order_null_prefix", &*test, "")];
        assert!(!verifies_edited(&*artifact, &edits), "{name}");
    }
}

/// Beside a wide key or in its MEMORY engine MySQL keeps -0.0 and 0.0 as two keys: a Float key
/// without the sum that is 0.0 for both does not verify, in any clause that compares keys.
#[test]
fn row_verifier_refuses_a_mysql_float_key_with_two_zeros() {
    let ranked = "table w:\n    from rows\n    select:\n        id\n        p = percent_rank() window(order by id)\nquery result:\n    from w\n";
    for (clause, body) in [
        (
            "group",
            "    group by p\n    select:\n        p\n        n = count()\n",
        ),
        ("distinct", "    select distinct p, id\n"),
        (
            "partition",
            "    select:\n        id\n        r = row_number() window(partition by p order by id)\n",
        ),
    ] {
        refuses_rewritten_tokens(
            "mysql",
            &format!("verification_float_key_{clause}"),
            &format!("{ranked}{body}"),
            &[("float_key_zero", Some(" + 0e0"), "")],
        );
    }
}

/// PostgreSQL and MySQL show the zero of the row that they met first: a Float that stands for
/// rows that compare equal does not verify without the zero that gives it one sign.
#[test]
fn row_verifier_refuses_a_float_of_equal_rows_without_its_zero() {
    for (shape, body) in [
        (
            "group",
            "query result:\n    from rows\n    group by ratio\n    select ratio, n = count()\n",
        ),
        (
            "distinct",
            "query result:\n    from rows\n    select distinct ratio, id\n",
        ),
        (
            "extreme",
            "query result:\n    from rows\n    group by id\n    select id, m = max(ratio)\n",
        ),
        (
            "window_extreme",
            "query result:\n    from rows\n    select:\n        id\n        m = min(ratio) window(order by id)\n",
        ),
        (
            "set",
            "table a:\n    from rows\n    select ratio\ntable b:\n    from others\n    select ratio\nquery result:\n    intersect distinct a, b\n",
        ),
    ] {
        for family in ["postgres", "mysql"] {
            refuses_rewritten_tokens(
                family,
                &format!("verification_one_zero_{shape}"),
                body,
                &[("one_zero", Some(" + 0e0"), "")],
            );
        }
    }
}

/// MySQL compares the two zeros of a Float by their bits in its own set operations: the groups
/// that stand for one do not verify when a key keeps the zeros apart, when a tag or its test
/// makes them another set, when a column of the group is no member's value, or as MySQL's
/// UNION DISTINCT.
#[test]
fn row_verifier_refuses_a_mysql_set_of_floats_of_other_groups() {
    let table = |name: &str, source: &str| {
        format!(
            "table {name}:\n    from {source}\n    select:\n        k = key\n        r = percent_rank() window(order by id)\n"
        )
    };
    let (a, b) = (table("a", "rows"), table("b", "others"));
    let body = |set: &str| format!("{a}{b}query result:\n    {set}\n");
    let union = ("set_operator", Some(" UNION ALL "), " UNION DISTINCT ");
    for (set, splice) in [
        ("union distinct a, b", ("set_zero", None, "")),
        ("union distinct a, b", ("set_member_open", None, "MIN(")),
        ("union distinct a, b", union),
        (
            "intersect distinct a, b",
            ("set_tag_open", Some(", 2 AS "), ", 1 AS "),
        ),
        (
            "intersect distinct a, b, a",
            ("set_having_close", Some(" = 2) = 1"), " = 3) = 1"),
        ),
        (
            "intersect distinct a, b",
            ("set_having_open", Some(" HAVING MIN("), " HAVING MAX("),
        ),
        ("except distinct a, b", ("set_having_close", None, ") = 2")),
        ("intersect all a, b", ("set_zero", None, "")),
        (
            "except all a, b, b",
            ("set_number_open", None, ", RANK() OVER (PARTITION BY "),
        ),
    ] {
        refuses_rewritten_tokens("mysql", "verification_float_set", &body(set), &[splice]);
    }
}

/// The VERIFIED artifact of `result` over two sources of an Int and three Text columns, each
/// stored in `storage`, the last one nullable.
fn text_result(name: &str, storage: &str, query: &str) -> Arc<dyn EmissionArtifact> {
    texts_result(name, [storage; 3], query)
}

/// `text_result` with a storage for each Text column.
fn texts_result(name: &str, storages: [&str; 3], query: &str) -> Arc<dyn EmissionArtifact> {
    let family = if storages[0].contains("pg_") {
        "postgres"
    } else {
        "mysql"
    };
    let (int, domain, environment, release) = match family {
        "postgres" => (
            "pg_int8",
            r#""encoding":"UTF8","collation":"C""#,
            ["UTF8", "quoted_exact"],
            "18.6",
        ),
        _ => (
            "my_bigint",
            r#""encoding":"utf8mb4","collation":"utf8mb4_0900_bin""#,
            ["utf8mb4", "lower_case_table_names=0"],
            "8.4.12",
        ),
    };
    let text = |ordinal: usize, column: &str, nullable: bool| {
        let storage = storages[ordinal - 1];
        format!(
            r#"{{"column":"{column}","name":"{column}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"text","max_characters":4,{domain},"padding":"NO PAD"}},"nullable":{nullable},"storage":{storage}}}}}"#
        )
    };
    let source = |name: &str| {
        format!(
            r#"{{"fields":[{{"column":"id","name":"id","ordinal":0,"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":false,"storage":{{"kind":"{int}"}}}}}},{},{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"{name}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"{name}"}}}}"#,
            text(1, "code", false),
            text(2, "kind", false),
            text(3, "note", true),
        )
    };
    let contract = format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"{}"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"{}"}}],"format":"pietto.emission-contract.v1","sources":[{},{}],"target":{{"family":"{family}","release":"{release}"}}}}"#,
        environment[0],
        environment[1],
        source("rows"),
        source("others"),
    );
    let main = format!(
        "shape Row:\n    id: Int\n    code: Text\n    kind: Text\n    note: Text | None\n    id_key = unique(id)\nsource rows: Row = {family}.table(\"rows\")\nsource others: Row = {family}.table(\"others\")\n{query}"
    );
    let outcome = emitted(name, family, &main, &contract);
    let artifact = outcome.artifact.clone();
    artifact.unwrap_or_else(|| panic!("{name}: {:?}", outcome.blockers))
}

/// `result` over sources in `storage` is the statement over sources in `plain` with `tokens` more
/// tokens, those of the `roles`, and does not verify without them.
fn refuses_the_plain_statement(
    name: &str,
    (storage, plain): (&str, &str),
    query: &str,
    roles: [&str; 2],
    tokens: usize,
) {
    let artifact = text_result(name, storage, query);
    let base = artifact.base().expect("base");
    let verify = match &base.ast {
        Q::SQLSelect(_) => verify_sql_bytes,
        _ => verify_row_bytes,
    };
    let verdict = |sql: &RenderedSQL| verify(&base.arena, &base.ast, sql).expect("verdict");
    assert!(verdict(&base.rendered), "{name}");
    let sql = |rendered: &RenderedSQL| String::from_utf8(rendered.sql.clone()).expect("UTF-8");
    let (bare, changed) = reformed(&base.rendered, &roles.map(|role| (role, "")));
    assert_eq!(changed, tokens, "{name}: {}", sql(&base.rendered));
    let plain = text_result(&format!("{name}_plain"), plain, query);
    assert_eq!(sql(&bare), sql(&plain.base().expect("base").rendered));
    assert!(tokens == 0 || !verdict(&bare), "{name}");
}

const ROWS: &str = "table result:\n    from rows\n";

/// MySQL counts the NULL of a value that it computes once for all rows, so the least of that count
/// and one of the value itself is the answer. With `big_tables=on` it counts such a value once for each
/// row, so 1 stands for that count where no row can have another value.
#[test]
fn row_verifier_refuses_another_count_than_the_least_of_a_value_computed_once() {
    let late = "1 if any(o.id == 9 for o in others) else None";
    let by_row = "1 if any(o.id == 9 for o in others) and note is None else None";
    for (name, value, close, mutants) in [
        (
            "single",
            late,
            "1)",
            &[
                ("aggregate_least_open", "GREATEST("),
                ("aggregate_least_separator", "), 1, "),
                ("aggregate_least_close", "2)"),
            ][..],
        ),
        (
            "by_row",
            by_row,
            ")",
            &[
                ("aggregate_least_open", "GREATEST("),
                ("aggregate_least_separator", "), 1, "),
                ("aggregate_least_close", ", 1)"),
            ],
        ),
    ] {
        let query = format!(
            "table low:\n    from rows\n    select:\n        id\n        k = {value}\nquery result:\n    from low\n    select c = count_distinct(k)\n"
        );
        let artifact = text_result(
            &format!("late_count_{name}"),
            r#"{"kind":"my_varchar","length":4}"#,
            &query,
        );
        let base = artifact.base().expect("base");
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        let sql = String::from_utf8(base.rendered.sql.clone()).expect("UTF-8");
        assert!(sql.contains("SELECT LEAST(COUNT("), "{sql}");
        assert_eq!(sql.contains("COUNT(DISTINCT "), name == "by_row", "{sql}");
        assert!(verdict(&base.rendered), "{sql}");
        let (same, _) = reformed(&base.rendered, &[("aggregate_least_close", close)]);
        assert!(verdict(&same), "{sql}");
        for form in mutants {
            let (other, changed) = reformed(&base.rendered, &[*form]);
            assert_eq!(changed, 1, "{form:?}: {sql}");
            assert!(!verdict(&other), "{form:?}: {sql}");
        }
    }
}

/// Each part of the SQL of several grouping sets is demanded: without one a total is lost, comes twice
/// or shows the value of a key that it totals.
#[test]
fn row_verifier_refuses_other_grouping_sets_than_those_of_the_query() {
    let mysql = r#"{"kind":"my_varchar","length":4}"#;
    let postgres = r#"{"kind":"pg_text"}"#;
    let cube = "table result:\n    from rows\n    group by cube(code, kind)\n    select code, kind, f = grouping_id(code, kind), n = count()\n";
    let gap = "table result:\n    from rows\n    group by code, rollup(kind, note)\n    select code, kind, note, f = grouping_id(kind, note), n = count()\n";
    let pair = "table low:\n    from rows\n    select a = code, b = code\ntable result:\n    from low\n    group by rollup(a, b)\n    select a, b, f = grouping(b), n = count()\n";
    type Forms<'a> = &'a [(&'a str, &'a str)];
    let cases: [(&str, &str, &str, Forms<'_>); 4] = [
        (
            "cube",
            mysql,
            cube,
            &[
                ("with_rollup", ""),
                ("every_row", ""),
                ("grouping_sets_union", " UNION "),
                (" LEFT JOIN (", " JOIN ("),
                ("empty_group_close", ", 7)"),
                ("empty_group_open", "ABS("),
                ("totalled_key", "1"),
                ("grouping_flag_bit", ""),
                ("rolled_on", " ON FALSE"),
                ("rolled_no_row", ""),
                ("rolled_no_row", " UNION ALL SELECT NULL, NULL, NULL, NULL"),
            ],
        ),
        (
            "gap",
            mysql,
            gap,
            &[
                ("with_rollup", ""),
                ("grouping_set_having", ""),
                (" IN (0, 1, 3)", " IN (0, 1, 7)"),
                ("grouping_set_number", ""),
            ],
        ),
        (
            "pair",
            mysql,
            pair,
            &[("set_key_close", ")"), ("set_key_open", "")],
        ),
        (
            "clause",
            postgres,
            cube,
            &[
                ("grouping_sets_open", "ROLLUP ("),
                ("grouping_flag_open", "CAST(1 + GROUPING("),
            ],
        ),
    ];
    for (name, storage, query, forms) in cases {
        let artifact = text_result(&format!("sets_{name}"), storage, query);
        let base = artifact.base().expect("base");
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        let sql = String::from_utf8(base.rendered.sql.clone()).expect("UTF-8");
        assert!(verdict(&base.rendered), "{name}: {sql}");
        for (role, text) in forms {
            let (other, changed) = reformed(&base.rendered, &[(role, text)]);
            assert!(changed > 0, "{name} {role}: {sql}");
            assert!(!verdict(&other), "{name} {role}: {sql}");
        }
    }
}

/// PostgreSQL's `char(n)` ignores trailing spaces in a comparison and pads its results, so each
/// place that reads such a column of a source reads it as `text`. The statement leaves out the
/// columns that nothing reads.
#[test]
fn row_verifier_refuses_a_postgres_char_column_read_as_it_is() {
    let storages = (
        r#"{"kind":"pg_char","length":4}"#,
        r#"{"kind":"pg_varchar","length":4}"#,
    );
    let joined = |rest: &str| {
        format!("{ROWS}    let o = others\n    left join o on o.code == rows.code\n{rest}")
    };
    for (name, query, reads) in [
        ("select", format!("{ROWS}    select code, note\n"), 2),
        (
            "scalars",
            format!(
                "{ROWS}    where code >= \"ab\" and code like \"a%\" and note is not None\n    select id, c = coalesce(note, code), n = len(code)\n"
            ),
            5,
        ),
        (
            "groups",
            format!(
                "{ROWS}    group by code\n    select code, n = count(), k = count_distinct(kind)\n"
            ),
            3,
        ),
        (
            "windows",
            format!(
                "{ROWS}    select:\n        id\n        r = rank() window(partition by code order by kind, id)\n        l = lag(note) window(partition by code order by id)\n"
            ),
            4,
        ),
        (
            "joins",
            joined("    select id = rows.id, k = rows.kind, n = o.note\n"),
            4,
        ),
        (
            "membership",
            format!(
                "table codes:\n    from others\n    select note\n{ROWS}    where rows.code in codes\n    select id = rows.id\n"
            ),
            2,
        ),
        (
            "missing",
            format!(
                "{ROWS}    where not any(o.kind == rows.kind for o in others)\n    select id = rows.id\n"
            ),
            2,
        ),
        (
            "sets",
            "table a:\n    from rows\n    select code\ntable b:\n    from others\n    select code = note\ntable result:\n    union distinct:\n        from a\n        from b\n".to_owned(),
            2,
        ),
    ] {
        refuses_the_plain_statement(
            &format!("verification_char_{name}"),
            storages,
            &query,
            ["char_text_open", "char_text_close"],
            2 * reads,
        );
    }
}

/// MySQL cuts the bound of an index range over a `CHAR(n)` column to the length of the index part,
/// drops the spaces at its end and loses the rows between. A comparison does not read the column,
/// nor one that can stand for it, as it is, unless each character of its bound is above the space.
#[test]
fn row_verifier_refuses_a_mysql_range_that_a_char_index_cuts() {
    let storages = (
        r#"{"kind":"my_char","length":4}"#,
        r#"{"kind":"my_varchar","length":4}"#,
    );
    for (name, condition, reads) in [
        ("kept", "code < \"ab\" and \"!bcdé\" <= code", 0),
        ("equal", "code == \"ab \" and code in (\"a \", \"b\")", 0),
        ("like", "code like \"ab %\"", 0),
        ("space", "code < \"ab \"", 1),
        ("reversed", "\"ab \" >= code", 1),
        // An index over three characters looks `ab c` up as `ab`.
        ("inside", "code <= \"ab c\"", 1),
        ("control", "code >= \"ab\\t\"", 1),
        ("first", "code > \" a\"", 1),
        ("between", "\"a\" <= code <= \"ab \"", 1),
        ("columns", "code < note", 2),
        ("computed", "code < concat(kind, \" \")", 1),
    ] {
        refuses_the_plain_statement(
            &format!("verification_range_{name}"),
            storages,
            &format!("{ROWS}    where {condition}\n    select id\n"),
            ["char_range_open", "char_range_close"],
            2 * reads,
        );
    }
}

/// Without GROUP BY, MySQL takes a MIN or MAX from the row that an index lookup finds and tests no
/// condition again: `MIN(id)` where a `CHAR(4)` is `ab ` gives the `id` of an `ab`. Such an argument
/// is not the column as it is.
#[test]
fn row_verifier_refuses_a_mysql_extreme_that_a_char_index_answers() {
    let storages = (
        r#"{"kind":"my_char","length":4}"#,
        r#"{"kind":"my_varchar","length":4}"#,
    );
    let filtered = "    where code == \"ab \"\n";
    for (name, query, extremes) in [
        (
            "both",
            format!("{ROWS}{filtered}    select low = min(id), high = max(id)\n"),
            2,
        ),
        (
            "below",
            format!(
                "table s:\n    from rows\n    select id, code\ntable result:\n    from s\n{filtered}    select low = min(id)\n"
            ),
            1,
        ),
        ("every_row", format!("{ROWS}    select low = min(id)\n"), 0),
        (
            "grouped",
            format!("{ROWS}{filtered}    group by kind\n    select kind, low = min(id)\n"),
            0,
        ),
        (
            "count",
            format!("{ROWS}{filtered}    select n = count(id)\n"),
            0,
        ),
    ] {
        refuses_the_plain_statement(
            &format!("verification_extreme_{name}"),
            storages,
            &query,
            [
                "aggregate_argument_coalesce_open",
                "aggregate_argument_coalesce_close",
            ],
            2 * extremes,
        );
    }
}

/// For a grouped MIN or MAX, for DISTINCT, for groups without a value and for COUNT(DISTINCT), MySQL reads
/// one key of an index for each group and tests the condition on that key alone. Where the ranges of the
/// index can leave a key that fails it, the argument is not the column as it is, and the DISTINCT and the
/// groups count the rows: a group would be lost.
#[test]
fn row_verifier_refuses_a_mysql_group_from_a_key_that_fails_its_test() {
    let grouped = "    group by kind\n    select kind, low = min(id), high = max(id)\n";
    let listed =
        "table result:\n    from rows\n    where id in (1, 2) and (id == 1 or kind == \"a\")\n";
    let filtered = |condition: &str| format!("{ROWS}    where {condition}\n{grouped}");
    // Nothing reads the count of these groups.
    let groups = |condition: &str| {
        format!(
            "table groups:\n    from rows\n    where {condition}\n    group by kind\n    select kind, n = count()\ntable result:\n    from groups\n    select kind\n"
        )
    };
    for (name, query, tokens) in [
        ("groups", groups("coalesce(id <= 3, False)"), 1),
        ("groups_of_a_range", groups("id <= 3"), 0),
        ("function", filtered("coalesce(id <= 3, False)"), 4),
        ("columns", filtered("kind == \"a\" or id <= 3"), 4),
        ("null_safe", filtered("not same_value(id, 3)"), 4),
        ("computed", filtered("coalesce(id + 0 <= 3, False)"), 4),
        ("range", filtered("id <= 3"), 0),
        ("ranges", filtered("id <= 1 or id >= 3"), 0),
        ("other", filtered("coalesce(kind <= \"a\", False)"), 4),
        ("list", filtered("id in (1, 2) and id <= 3"), 4),
        (
            "distinct",
            format!("{listed}    select distinct kind, id\n"),
            1,
        ),
        (
            "counts",
            format!("{listed}    select n = count_distinct(kind), m = count_distinct(kind, id)\n"),
            4,
        ),
        (
            "below",
            format!(
                "table s:\n    from rows\n    select id, kind, few = id <= 3\ntable result:\n    from s\n    where few\n{grouped}"
            ),
            4,
        ),
    ] {
        let artifact = text_result(
            &format!("verification_loose_{name}"),
            r#"{"kind":"my_varchar","length":4}"#,
            &query,
        );
        let base = artifact.base().expect("base");
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        assert!(verdict(&base.rendered), "{name}");
        let (bare, changed) = reformed(
            &base.rendered,
            &[
                ("aggregate_argument_coalesce_open", ""),
                ("aggregate_argument_coalesce_close", ""),
                ("distinct_having", ""),
                ("group_having", ""),
            ],
        );
        assert_eq!(changed, tokens, "{name}");
        assert!(tokens == 0 || !verdict(&bare), "{name}");
    }
}

/// The same of the groups that Pietto adds: the greatest time of each key before an asof JOIN, and the
/// set of a membership. A key without its time finds no joined row, and a value that the set lost is
/// `not in` it.
#[test]
fn row_verifier_refuses_a_group_that_pietto_adds_from_a_key_that_fails_its_test() {
    let bound = |condition: &str| {
        format!(
            "table some:\n    from rows\n    where {condition}\n    select id, at\nquery result:\n    from some\n    let o = others\n    asof left join o on some.id == o.id and some.at >= o.at\n    select id = some.id, other = o.id\n"
        )
    };
    // An index would serve the `in` of an `id`, without a set.
    let set = |condition: &str| {
        format!(
            "table some:\n    from rows\n    where {condition}\n    select key\nquery result:\n    from others\n    where others.key not in some and not any(others.id < -5 and r.id == 3 for r in rows)\n    select id\n"
        )
    };
    let folding = Some("utf8mb4_0900_ai_ci");
    let late = "at > \"2024-01-01 00:00:00\"";
    for (name, collation, query, tokens) in [
        ("function", None, bound("coalesce(key < 3, False)"), 2),
        ("list", None, bound(&format!("key in (1, 2) and {late}")), 2),
        ("text", folding, bound("key == \"a\""), 2),
        ("binary", Some("utf8mb4_0900_bin"), bound("key == \"a\""), 0),
        ("range", None, bound(&format!("key < 3 and {late}")), 0),
        (
            "columns",
            None,
            set("(key is None or key >= 5 and key <= 5) and id <= key"),
            2,
        ),
        ("null", None, set("key is None and id > 3"), 0),
    ] {
        let name = format!("verification_added_{name}");
        let artifact = project_with("mysql", &name, &query, &[], collation);
        let artifact = (artifact.artifact.clone()).expect("VERIFIED");
        let base = artifact.base().expect("base");
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        let sql = String::from_utf8_lossy(&base.rendered.sql);
        assert!(verdict(&base.rendered), "{name}: {sql}");
        let (bare, changed) = reformed(
            &base.rendered,
            &[
                ("MAX(COALESCE(", "MAX("),
                (")) AS ", ") AS "),
                ("(SELECT * FROM ", "(SELECT DISTINCT * FROM "),
                (" GROUP BY 1 HAVING COUNT(*) > 0)", ")"),
            ],
        );
        assert_eq!(changed, tokens, "{name}: {sql}");
        assert!(tokens == 0 || !verdict(&bare), "{name}: {sql}");
        let added = ["`hi`", "(SELECT DISTINCT * FROM ", " GROUP BY 1 "];
        assert!(added.iter().any(|text| sql.contains(text)), "{name}: {sql}");
    }
}

/// MySQL finds the keys of a Text of another collation than the binary one by that collation, and
/// tests the value on the one key that it reads for a group, or on none for a MIN or MAX.
#[test]
fn row_verifier_refuses_a_key_found_by_another_collation() {
    let folding = "utf8mb4_0900_ai_ci";
    for (name, collation, rest, tokens) in [
        (
            "extreme",
            folding,
            "where key == \"a\"\n    select m = max(id)",
            2,
        ),
        (
            "list",
            folding,
            "where key in (\"a\",)\n    select m = max(id)",
            2,
        ),
        (
            "list_of_two",
            folding,
            "where key in (\"a\", \"b\")\n    select m = max(id)",
            0,
        ),
        // MySQL knows that `id` is not NULL, and is left with the equality.
        (
            "or",
            folding,
            "where id is None or key == \"a\"\n    select m = max(id)",
            2,
        ),
        // It writes the 3 into the comparison with `rows.id`, which then links no two tables.
        (
            "join",
            folding,
            "inner join others on others.id >= rows.id and rows.key == \"a\"\n    where same_value(rows.id, 3)\n    select m = max(rows.id), n = max(others.id)",
            4,
        ),
        (
            "counts",
            folding,
            "where key in (\"a\", \"b\")\n    select n = count_distinct(id)",
            2,
        ),
        (
            "less",
            folding,
            "where key < \"b\"\n    select m = max(id), n = count_distinct(id)",
            0,
        ),
        (
            "binary",
            "utf8mb4_0900_bin",
            "where key == \"a\"\n    select m = max(id)",
            0,
        ),
    ] {
        let body = format!("query result:\n    from rows\n    {rest}\n");
        let name = format!("verification_folded_{name}");
        let artifact = project_with("mysql", &name, &body, &[], Some(collation));
        let artifact = (artifact.artifact.clone()).expect("VERIFIED");
        refuses_the_column_itself(&*artifact, &name, tokens);
    }
}

/// MySQL puts the constant of `key = 'A'` in the place of `key` in an equality of an OR beside it, and then
/// compares the two constants by the collation of the column. It puts none into a list.
#[test]
fn row_verifier_refuses_an_equality_that_mysql_makes_one_of_two_constants() {
    let folding = "utf8mb4_0900_ai_ci";
    let beside = "(id < 3 and key == \"a\" or id == 4) and key == \"A\"";
    for (name, collation, test, tokens) in [
        ("equality", folding, beside, 2),
        (
            "negated",
            folding,
            "not ((id > 2 or key != \"a\") and id != 4) and key == \"A\"",
            2,
        ),
        (
            "null_safe",
            folding,
            "(id < 3 and same_value(key, \"a\") or id == 4) and key == \"A\"",
            2,
        ),
        (
            "of_each_arm",
            folding,
            "id < 3 and key == \"a\" or id > 3 and key == \"A\"",
            4,
        ),
        (
            "another_text",
            folding,
            "(id < 3 and key == \"a\" or id == 4) and key == \"b\"",
            0,
        ),
        ("one_and", folding, "key == \"a\" and key == \"A\"", 0),
        ("one_or", folding, "key == \"a\" or key == \"A\"", 0),
        ("binary", "utf8mb4_0900_bin", beside, 0),
    ] {
        let body = format!("query result:\n    from rows\n    where {test}\n    select id\n");
        let name = format!("verification_constants_{name}");
        let artifact = project_with("mysql", &name, &body, &[], Some(collation));
        let artifact = (artifact.artifact.clone()).expect("VERIFIED");
        let base = artifact.base().expect("base");
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        let sql = String::from_utf8_lossy(&base.rendered.sql);
        assert!(verdict(&base.rendered), "{name}: {sql}");
        let equal = [(" IN (", " = "), (" NOT IN (", " <> "), (", NULL)", "")];
        let (equality, changed) = reformed(&base.rendered, &equal);
        assert_eq!(changed, tokens, "{name}: {sql}");
        assert!(tokens == 0 || !verdict(&equality), "{name}: {sql}");
    }
}

/// MySQL looks a MIN or MAX up in a table without a look at the LATERAL table that an inner JOIN fills
/// for each of its rows, and that has none for some.
#[test]
fn row_verifier_refuses_an_extreme_beside_a_lateral_table_that_can_miss() {
    let last = "    let last:\n        capture rows\n        from others\n        where others.id == rows.key\n        select oid = id\n        order by oid\n";
    let limit = "        limit 1\n";
    // Pietto ends this one in a LIMIT, as MySQL would give its value to a row without a match.
    let computed = "    let last:\n        capture rows\n        from others\n        where others.id == rows.key\n        select oid = rows.key\n";
    let of_rows = "select m = max(rows.id)";
    let not_none = "left join last on True\n    where last.oid is not None";
    for (name, last, limit, join, select, tokens) in [
        ("inner", last, limit, "inner join last on True", of_rows, 2),
        ("left_made_inner", last, limit, not_none, of_rows, 2),
        ("computed_made_inner", computed, "", not_none, of_rows, 2),
        ("left", last, limit, "left join last on True", of_rows, 0),
        // MySQL merges a `let` without a LIMIT, and has no index of one with it.
        ("merged", last, "", "inner join last on True", of_rows, 0),
        (
            "its_own",
            last,
            limit,
            "inner join last on True",
            "select m = max(last.oid)",
            0,
        ),
    ] {
        let body = format!("query result:\n{last}{limit}    from rows\n    {join}\n    {select}\n");
        let name = format!("verification_lateral_{name}");
        refuses_the_column_itself(&*mysql_result(&name, &body), &name, tokens);
    }
}

/// `artifact` verifies with `tokens` tokens of a COALESCE around the arguments of its aggregates, and
/// not without them.
fn refuses_the_column_itself(artifact: &dyn EmissionArtifact, name: &str, tokens: usize) {
    let base = artifact.base().expect("base");
    let verdict =
        |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
    let sql = String::from_utf8_lossy(&base.rendered.sql);
    assert!(verdict(&base.rendered), "{name}: {sql}");
    let roles = [
        "aggregate_argument_coalesce_open",
        "aggregate_argument_coalesce_close",
    ];
    let (bare, changed) = reformed(&base.rendered, &roles.map(|role| (role, "")));
    assert_eq!(changed, tokens, "{name}: {sql}");
    assert!(tokens == 0 || !verdict(&bare), "{name}: {sql}");
}

/// Under a LEFT JOIN of a `let` with capture lines, MySQL takes a column of the `let` that is a value of
/// the row around for NULL in an equality. The statement that compares that column does not verify.
#[test]
fn row_verifier_refuses_a_captured_value_through_the_column_of_its_let() {
    let equal = "l.n == l.x";
    for (name, value, on, order, repaired) in [
        ("computed", "rows.key + 1", equal, "", true),
        (
            "ordered",
            "rows.key + 1",
            equal,
            "        order by oid\n",
            true,
        ),
        ("null_safe", "rows.key", "same_value(l.n, l.x)", "", true),
        (
            "in_the_on",
            "rows.key",
            "l.x + 1 == l.n and l.oid > 0",
            "",
            true,
        ),
        ("fields_of_one_type", "rows.key", equal, "", false),
        ("another_test", "rows.key + 1", "l.n < l.x", "", false),
        (
            "limited",
            "rows.key + 1",
            equal,
            "        order by oid\n        limit 3\n",
            false,
        ),
    ] {
        let name = format!("verification_captured_{name}");
        let select = format!("n = key, x = {value}\n{order}");
        let artifact = mysql_result(&name, &captured_query(&select, on));
        compares_the_value(&*artifact, &name, repaired);
    }
    // A CHAR and a VARCHAR of one length are two types.
    let [char, varchar] =
        ["my_char", "my_varchar"].map(|kind| format!(r#"{{"kind":"{kind}","length":4}}"#));
    for (name, code, kind, repaired) in [
        ("char", &char, &varchar, true),
        ("varchar", &varchar, &char, true),
        ("two_chars", &char, &char, false),
    ] {
        let name = format!("verification_captured_{name}");
        let query = captured_query("n = kind, x = rows.code\n", equal);
        let artifact = texts_result(&name, [code, kind, &varchar], &query);
        compares_the_value(&*artifact, &name, repaired);
    }
}

fn captured_query(select: &str, on: &str) -> String {
    format!(
        "query result:\n    let l:\n        capture rows\n        from others\n        where others.id != rows.id\n        select oid = id, {select}    from rows\n    left join l on {on}\n    select id = rows.id, other = l.oid\n"
    )
}

/// Whether the ON reads the value itself, and the statement that reads the column of the `let` in its
/// place does not verify.
fn compares_the_value(artifact: &dyn EmissionArtifact, name: &str, repaired: bool) {
    use pietto_emit::_project::project_sql_emission_ast::query_units;
    let base = artifact.base().expect("base");
    let sql = String::from_utf8_lossy(&base.rendered.sql);
    assert!(verify_row_bytes(&base.arena, &base.ast, &base.rendered).expect("verdict"));
    let on = sql.rsplit(" ON ").next().expect("the ON");
    let on = on.split(" SELECT ").next().expect("the ON");
    assert_eq!(on.contains("`m0`."), repaired, "{name}: {sql}");
    let as_written = verifies(base, query_units(&base.ast).to_vec());
    assert_eq!(as_written, !repaired, "{name}: {sql}");
}

/// MySQL takes an `x IS NULL` for a constant where the database declares x NOT NULL. As a key of a
/// rollup that a GROUPING reads it ends the server or loses a test of the key, and pushed into a set
/// that of a day or a time fails. The statement with one does not verify.
#[test]
fn row_verifier_refuses_a_null_test_that_mysql_can_know() {
    let grouped = |keys: &str| {
        format!(
            "query result:\n    from rows\n    let o = others\n    left join o on o.id == rows.key\n    let none = rows.id is None\n    group by {keys}\n"
        )
    };
    let joined = grouped("rollup(none)");
    let told = |none: &str| {
        format!(
            "table empty:\n    from others\n    select none = key is None\ntable told:\n    from rows\n    select id, none = {none}\nquery result:\n    from told\n    let o = others\n    left join o on o.id == told.id\n    group by rollup(told.none)\n    select g = grouping(told.none), n = count()\n"
        )
    };
    let set = |operation: &str, more: &str| {
        format!(
            "table a:\n    from rows\n    select id, at{more}\ntable b:\n    from others\n    select id, at{more}\ntable both:\n    {operation}:\n        from a\n        from b\nquery result:\n    # asof \n    from both\n"
        )
    };
    let united = set("union all", "");
    let none = "    where at is None\n    select id\n";
    for (name, body, repaired) in [
        (
            "hidden_key",
            format!("{joined}    select g = grouping(none), n = count()\n"),
            true,
        ),
        (
            "shown_key",
            format!("{joined}    select none, g = grouping(none), n = count()\n"),
            true,
        ),
        (
            "key_without_a_flag",
            format!("{joined}    select none, n = count()\n"),
            false,
        ),
        (
            // A GROUPING numbers the sets.
            "key_of_a_numbered_set",
            grouped("grouping sets ((rows.key, none), ())") + "    select rows.key, n = count()\n",
            true,
        ),
        (
            "key_of_no_rollup",
            grouped("grouping sets ((rows.key, rows.id), (rows.key), (none))")
                + "    select rows.key, n = count()\n",
            false,
        ),
        (
            "beside_an_any_of_no_row",
            told("id is None or any(z.id < 3 for z in others)"),
            true,
        ),
        (
            "beside_an_any_of_the_row",
            told("id is None or any(z.id < rows.id for z in others)"),
            false,
        ),
        ("looked_for", told("(id is None) in empty"), true),
        ("under_a_not", told("not ((id is None) == True)"), true),
        ("day_of_a_set", format!("{united}{none}"), true),
        (
            "day_of_groups",
            set("except distinct", ", f = Float(id)") + none,
            true,
        ),
        ("day_of_an_except", set("except distinct", "") + none, false),
        (
            "day_in_an_or",
            format!("{united}    where at is None or id > 2\n    select id\n"),
            false,
        ),
        (
            "another_type",
            format!("{united}    where id is None\n    select id\n"),
            false,
        ),
    ] {
        let name = format!("verification_known_null_{name}");
        let artifact = mysql_result(&name, &body);
        let sql =
            String::from_utf8_lossy(&artifact.base().expect("base").rendered.sql).into_owned();
        assert_eq!(sql.contains(" <=> NULL)"), repaired, "{name}: {sql}");
        if repaired {
            let known = [("is_null_test", Some(" <=> NULL"), " IS NULL")];
            refuses_rewritten(&*artifact, &name, &known);
        }
    }
}

/// MySQL sorts the DISTINCT rows of its last SELECT after it has them: outside a derived table, or
/// as the groups of a GROUP BY where they have a key and no LIMIT. SQL without that ORDER BY, or
/// with another one, does not verify. PostgreSQL has neither form.
#[test]
fn row_verifier_refuses_distinct_rows_in_the_order_of_a_temporary_table() {
    let ordered = |family, name: &str, first: &str, limit: &str| {
        let body = format!(
            "query result:\n    from rows\n    select distinct one = {first}, key\n    order by key desc, one\n{limit}"
        );
        result_on(family, name, &body)
    };
    let role = |sql: &RenderedSQL, role: &str| sql.events.iter().position(|e| e.role == role);
    let limit = "    limit 5\n";
    let few = "id <= 3";
    for (at, first, limit) in [("a_limit", "id", limit), ("no_limit", few, "")] {
        let name = format!("verification_distinct_again_{at}");
        let artifact = ordered("mysql", &name, first, limit);
        let base = artifact.base().expect("base");
        let sql = &base.rendered;
        let verdict =
            |sql: &RenderedSQL| verify_row_bytes(&base.arena, &base.ast, sql).expect("verdict");
        let list = role(sql, "sorted_scope").expect("the columns");
        let open = role(sql, "sorted_open").expect("the derived table");
        let close = role(sql, "sorted_close").expect("its end");
        assert!(verdict(sql));
        type Form<'a> = &'a dyn Fn(usize, &RenderingEvent) -> Option<&'static str>;
        let mutants: [(&str, Form); 3] = [
            ("no second order", &|i, e| {
                let outside = (list..=open + 1).contains(&i) || i >= close;
                let label = (e.role == "sorted_name").then_some("`label`");
                outside.then_some("").or(label)
            }),
            ("another direction", &|i, e| {
                (i > close && e.role == "order_direction").then_some(" ASC")
            }),
            ("another column", &|i, e| {
                (i > close && e.role == "sorted_column").then_some("`c0`")
            }),
        ];
        for (name, form) in mutants {
            let (mutant, changed) = rewritten(sql, form);
            assert!(changed > 0 && !verdict(&mutant), "{name}, {at}");
        }
    }
    let roles = |family, name, first, limit| {
        let artifact = ordered(family, name, first, limit);
        let sql = &artifact.base().expect("base").rendered;
        [
            "distinct",
            "distinct_group_by",
            "distinct_having",
            "sorted_open",
        ]
        .map(|of| role(sql, of).is_some())
    };
    let groups = roles("mysql", "verification_distinct_groups", "id", "");
    assert_eq!(groups, [false, true, false, false]);
    for (first, limit) in [("id", limit), ("id", ""), (few, "")] {
        let plain = roles("postgres", "verification_distinct_postgres", first, limit);
        assert_eq!(plain, [true, false, false, false]);
    }
}

/// The verifier derives from the declared collations where a Text value takes the binary COLLATE:
/// a statement without one of them, or with one where the declared collation is binary, does not
/// verify.
#[test]
fn row_verifier_refuses_text_under_another_collation() {
    let equal = "query result:\n    from rows\n    let other = others\n    inner join other on rows.key == other.key\n    select id = rows.id\n";
    let less = "query result:\n    from rows\n    let other = others\n    inner join other on rows.id == other.id\n    where rows.key < other.key\n    select id = rows.id\n";
    let within = "table xs:\n    from others\n    select k = key\nquery result:\n    from rows\n    where key in xs\n    select id\n";
    let order = "query result:\n    from rows\n    select id\n    order by key\n";
    let window =
        "query result:\n    from rows\n    select:\n        n = rank() window(order by key)\n";
    let distinct = "query result:\n    from rows\n    select n = count_distinct(key)\n";
    let group = "query result:\n    from rows\n    group by key\n    select n = count()\n";
    let partition = "query result:\n    from rows\n    select:\n        n = rank() window(partition by key order by id)\n";
    let set = "table a:\n    from rows\n    select k = key\ntable b:\n    from others\n    select k = key\nquery result:\n    except distinct:\n        from a\n        from b\n";
    let matches = "query result:\n    from rows\n    let other = others\n    inner join other on rows.id == other.id\n    where matches(rows.key, other.key)\n    select id = rows.id\n";
    let letters = "query one:\n    from rows\n    select distinct k = key\nquery result:\n    from one\n    select low = lower(k)\n";
    let nullif = "query result:\n    from rows\n    select k = nullif(key, \"z\")\n";
    let conditional = "query result:\n    from rows\n    select k = key if id > 1 else \"z\"\n";
    let coalesce = "query result:\n    from rows\n    select k = coalesce(key, \"z\")\n";
    let own = [("mysql", "utf8mb4_0900_ai_ci"), ("postgres", "en_US.utf8")];
    let binary = [("mysql", "utf8mb4_0900_bin"), ("postgres", "C")];
    let on = |family, collation, name: &str, body| {
        let artifact = project_with(family, name, body, &[], Some(collation));
        (artifact.artifact.clone()).expect("VERIFIED")
    };
    let bodies = [
        ("equal", equal),
        ("within", within),
        ("less", less),
        ("order", order),
        ("window", window),
        ("distinct", distinct),
        ("set", set),
        ("group", group),
        ("partition", partition),
        ("matches", matches),
        ("letters", letters),
        ("nullif", nullif),
        ("conditional", conditional),
        ("coalesce", coalesce),
    ];
    for (site, role) in [
        ("order", "order_direction"),
        ("window", "window_order_direction"),
    ] {
        for (family, collation) in binary {
            let name = format!("verification_binary_{site}_{family}");
            let body = if site == "order" { order } else { window };
            let artifact = on(family, collation, &name, body);
            let text = match family {
                "mysql" => " COLLATE utf8mb4_0900_bin ASC",
                _ => " COLLATE \"C\" ASC",
            };
            refuses_rewritten(&*artifact, &name, &[(role, Some(" ASC"), text)]);
        }
    }
    // A column of the declared binary collation is compared as it is on MySQL too.
    let artifact = on("mysql", binary[0].1, "verification_binary_equal", equal);
    let text = " COLLATE utf8mb4_0900_bin = ";
    let marked = ("comparison_operator", Some(" = "), text);
    refuses_rewritten(&*artifact, "binary equality", &[marked]);
    for (site, body) in bodies {
        for (family, collation) in own {
            // PostgreSQL's deterministic collations have one equality.
            if family == "postgres" && matches!(site, "equal" | "within") {
                continue;
            }
            // MySQL plans neither of them as its column alone.
            if family == "mysql" && matches!(site, "conditional" | "coalesce") {
                continue;
            }
            let name = format!("verification_collation_{site}_{family}");
            let artifact = on(family, collation, &name, body);
            refuses_rewritten(&*artifact, &name, &[("collate_binary", None, "")]);
        }
    }
    // PostgreSQL compares a tested constant with another one under no collation of a column.
    let upper = "query result:\n    from rows\n    where key <= \"b\" <= \"c\"\n    select id\n";
    let lower = "query result:\n    from rows\n    where \"a\" <= \"b\" <= key\n    select id\n";
    let text = " AS pg_catalog.text)";
    let marked = format!("{text} COLLATE \"C\"");
    let plain = ("anchor_close", Some(marked.as_str()), text);
    let artifact = on("postgres", binary[1].1, "verification_upper", upper);
    refuses_rewritten(&*artifact, "a tested constant", &[plain]);
    let artifact = on("postgres", binary[1].1, "verification_lower", lower);
    let bare = [
        plain,
        ("between_operator", Some(" BETWEEN ("), " BETWEEN "),
        ("between_separator", Some(") AND "), " AND "),
    ];
    refuses_rewritten(&*artifact, "a tested constant", &bare);
    // PostgreSQL's lower names the column's collation where its text has the binary one.
    let artifact = on("postgres", own[1].1, "verification_letters", letters);
    for (from, to) in [("en_US.utf8", "en_US"), ("en_US.utf8", "C")] {
        let close = |own: &str| format!(" COLLATE pg_catalog.\"{own}\") COLLATE \"C\")");
        let (close, other) = (close(from), close(to));
        let named = ("scalar_call_close", Some(close.as_str()), other.as_str());
        refuses_rewritten(&*artifact, "another collation", &[named]);
        let bare = [
            ("scalar_call_open", Some("(lower("), "lower("),
            ("scalar_call_close", Some(close.as_str()), ")"),
        ];
        refuses_rewritten(&*artifact, "no collation", &bare);
    }
}

/// Phase88 88A (J3): the emission verifier's rewritten-site role over the rows with
/// `"role": "rewritten_site"` (kept by hand): the owner's statement emitted again from its
/// request carrying each rewrite of `cases`: no records, and R1's own certificates (its form at
/// both sites) verify; every forged record is refused by the role.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn rewritten_site_role_admits_r1_and_refuses_every_forged_record() {
    use pietto_emit::_project::project_sql_emission::_realize_prepared_sql;
    use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
    use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pietto_plan::_project::project_sql_plan_rewrites::{
        ProjectSQLRewrite, ProjectSQLRewriteEvidence as Evidence, ProjectSQLRewriteRecord,
        ProjectSQLRewriteRule as Rule, ProjectSQLRewriteRuleSet, rewrite_project_sql_plan,
    };
    use pietto_project_core::_project::project_ir_properties::ProjectIREffectCatalogOperation;
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verification_mutants.jsonl");
    let data = std::fs::read_to_string(&path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verification_mutants_rewritten");
    let _ = std::fs::remove_dir_all(&base);
    let mut rows = 0;
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        if !has(&record, "role") || s(get(&record, "role")) != "rewritten_site" {
            continue;
        }
        rows += 1;
        let root = base.join(number.to_string());
        let Value::Object(files) = get(&record, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let policy = match s(get(&record, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let context = _prepare_emission_context(&root, &"contract.json".into())
            .unwrap_or_else(|_| panic!("no emission context"));
        let owner = (context.owners.iter())
            .find(|owner| owner.identity.declared_name == s(get(&record, "owner")).as_str())
            .expect("owner");
        let emit = || match _emit_owner(&context, owner, &s(get(&record, "family")), policy, false)
        {
            Outcome::EmissionOutcome(outcome) => outcome,
            _ => panic!("not an emission outcome"),
        };
        let (outcome, foreign) = (emit(), emit());
        let artifact = outcome
            .artifact
            .as_ref()
            .and_then(|a| a.base())
            .expect("VERIFIED");
        let plan = artifact.request.plan().expect("plan");
        let foreign_plan = (foreign.artifact.as_ref().and_then(|a| a.base()))
            .expect("VERIFIED")
            .request
            .plan()
            .expect("plan");
        let membership = |plan: &pietto_plan::_project::project_sql_plan::ProjectSQLPlan| {
            (plan.expressions.iter())
                .find_map(|e| match e {
                    E::ProjectSQLRelationMembership(m) => {
                        Some((e.r#ref().clone(), m.value.clone()))
                    }
                    _ => None,
                })
                .expect("a membership")
        };
        let (site, value) = membership(&plan);
        let record_at = |rule: Rule, occurrences: Vec<Arc<ProjectSQLPlanRef>>, evidence| {
            ProjectSQLRewriteRecord {
                rule,
                rule_set: ProjectSQLRewriteRuleSet::V1,
                occurrences,
                evidence,
            }
        };
        let cases: Vec<Vec<ProjectSQLRewriteRecord>> = vec![
            vec![],
            (rewrite_project_sql_plan(&context.ast, &plan, ProjectSQLRewriteRuleSet::V1).records)
                .iter()
                .map(|record| (**record).clone())
                .collect(),
            vec![record_at(
                Rule::R1,
                vec![site.clone(), value.clone()],
                vec![
                    Evidence::Plan(plan.filters[0].r#ref.clone()),
                    Evidence::Effect(value.clone(), ProjectIREffectCatalogOperation::FieldRead),
                ],
            )],
            vec![record_at(
                Rule::R3,
                vec![plan.distincts[0].r#ref.clone()],
                vec![],
            )],
            vec![record_at(
                Rule::R1,
                vec![membership(&foreign_plan).0],
                vec![],
            )],
            vec![record_at(Rule::R1, vec![], vec![])],
        ];
        let Value::Array(names) = get(&record, "cases") else {
            panic!("cases")
        };
        assert_eq!(names.len(), cases.len(), "one name per forged rewrite");
        let mut found = Vec::new();
        for records in cases {
            let request = Arc::new(PreparedEmission {
                rewrite: Some(Arc::new(ProjectSQLRewrite {
                    rule_set: ProjectSQLRewriteRuleSet::V1,
                    records: records.into_iter().map(Arc::new).collect(),
                })),
                ..(*artifact.request).clone()
            });
            // The rewritten statement's emission: the request's records reach its verifiers.
            let outcome = _realize_prepared_sql(&context.ast, &request);
            let refused: Vec<_> = (outcome.blockers.iter())
                .map(|b| (b.code.as_str(), b.detail.as_str()))
                .collect();
            let verified = outcome.status == "VERIFIED";
            assert!(
                verified || refused == [("PIE-B1008", "internal_rewritten_site_correspondence")],
                "{refused:?}"
            );
            found.push(verified);
        }
        assert_eq!(
            found,
            bools(get(&record, "verified")),
            "{}",
            s(get(&record, "project"))
        );
    }
    assert_eq!(rows, 1, "the rewritten-site rows");
}

/// The verifier of each statement form takes a MySQL statement only with its two switches pinned
/// right after its own SELECT, not in one of a CTE's body: not without them, with another value,
/// order or number of them, those of the other statements among them, or with the hint twice.
#[test]
fn verifiers_refuse_a_mysql_statement_with_another_hint() {
    const HINT: &str = "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ";
    let statements = [
        ("plain", "", "SELECT ", 1),
        (
            "named",
            "table kept:\n    from others\n    select id\n",
            ") SELECT ",
            2,
        ),
        (
            "rows",
            "table kept:\n    from others\n    group by:\n        key\n    select:\n        id = count()\n",
            ") SELECT ",
            3,
        ),
    ];
    for (name, relation, before, selects) in statements {
        let read = if relation.is_empty() { "rows" } else { "kept" };
        let query = format!("{relation}query result:\n    from {read}\n    select id\n");
        let artifact = mysql_result(&format!("verification_hint_{name}"), &query);
        let base = artifact.base().expect("base");
        let verifies = |rendered: &RenderedSQL| {
            match base.ast {
                Q::SQLSelect(_) => verify_sql_bytes(&base.arena, &base.ast, rendered),
                _ => verify_row_bytes(&base.arena, &base.ast, rendered),
            }
            .expect("verdict")
        };
        assert_eq!(matches!(base.ast, Q::SQLSelect(_)), name != "rows");
        let sql = std::str::from_utf8(&base.rendered.sql).expect("UTF-8");
        assert_eq!(sql.matches("SET_VAR").count(), 1, "{sql}");
        let (head, _) = sql.split_once(HINT).expect("a hint");
        assert!(head.ends_with(before), "{sql}");
        assert_eq!(head.matches("SELECT ").count(), selects, "{sql}");
        let (same, count) = reformed(&base.rendered, &[("statement_hint", HINT)]);
        assert!(count == 1 && verifies(&same), "{name}");
        for other in [
            "",
            "/*+ SET_VAR(optimizer_switch='derived_merge=on') */ ",
            "/*+ SET_VAR(optimizer_switch='derived_merge=off,firstmatch=on') */ ",
            "/*+ SET_VAR(optimizer_switch='firstmatch=on,derived_merge=on') */ ",
            "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,semijoin=on') */ ",
            "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,derived_condition_pushdown=off') */ ",
            "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,duplicateweedout=off') */ ",
            "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */",
            "/* SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ",
            &HINT.repeat(2),
        ] {
            let (edited, _) = reformed(&base.rendered, &[("statement_hint", other)]);
            assert!(!verifies(&edited), "{name}: {other:?}");
        }
        let every = format!("SELECT {HINT}");
        let moves = [("statement_hint", ""), ("select", every.as_str())];
        assert!(!verifies(&reformed(&base.rendered, &moves).0), "{name}");
    }
}

/// The verifier reads from MySQL text exactly the spaces that the writer puts before a `?` of a
/// copied CTE (pietto-sql's `value_spaces`), also of one that a copied CTE reads, and refuses the
/// text without them, with one more, or with a space before a value that no copy moves.
#[test]
fn value_spaces_are_exactly_those_that_mysql_needs() {
    use pietto_emit::_project::project_sql_emission_verification::value_spaces as read;
    use pietto_sql::sql::server_limits::value_spaces as written;
    let cast = "CAST(? AS SIGNED)";
    let key = "k".repeat(14);
    // `p0`'s `(` at byte 38 and its values 19 bytes apart (as pietto-sql's own test).
    let copied = format!(
        "WITH `p0` (`{key}`, `c1`) AS (SELECT `s`.`id` AS `{key}`, (`s`.`a` IN ({cast}, {cast}, \
         {cast})) AS `c1` FROM `o` AS `s`), `p1` (`c0`, `c1`) AS (SELECT DISTINCT `x`.`{key}` AS \
         `c0`, `y`.`c1` AS `c1` FROM `p0` AS `x` INNER JOIN `p0` AS `y` ON (`y`.`{key}` = \
         `x`.`{key}`)) SELECT `t`.`c0` AS `o0` FROM `p1` AS `t` WHERE `t`.`c1`"
    );
    let once = copied.replace(" INNER JOIN `p0` AS `y`", " INNER JOIN `o` AS `y`");
    let spaced = |sql: &str, more: &[(usize, usize)]| {
        let mut text = sql.to_owned();
        for &(at, count) in more.iter().rev() {
            text.insert_str(at, &" ".repeat(count));
        }
        text
    };
    let spaces = written(copied.as_bytes());
    let [(at, 1)] = spaces[..] else {
        panic!("{spaces:?}")
    };
    let space = at..at + 1;
    assert_eq!(read(&spaced(&copied, &spaces)), Some(vec![space.clone()]));
    assert_eq!(read(&copied), None, "the third value taken for the first");
    assert_eq!(read(&spaced(&copied, &[(at, 2)])), None, "a needless space");
    let first = copied.find('?').expect("a value");
    assert_eq!(read(&spaced(&copied, &[(first, 1), (at, 1)])), None);
    // `m` reads `p0` once, but MySQL parses `m` twice, and `p0` with it.
    let m = format!(
        ", `m` (`{key}`, `c1`) AS (SELECT `s`.`{key}` AS `{key}`, `s`.`c1` AS `c1` FROM `p0` AS \
         `s`), `p1` "
    );
    let reads = "`m` AS `x` INNER JOIN `m` AS `y`";
    let copy =
        (copied.replacen(", `p1` ", &m, 1)).replace("`p0` AS `x` INNER JOIN `p0` AS `y`", reads);
    assert_eq!(written(copy.as_bytes()), spaces);
    assert_eq!(read(&spaced(&copy, &spaces)), Some(vec![space]));
    assert_eq!(read(&copy), None, "the copy of a copy");
    assert!(written(once.as_bytes()).is_empty());
    assert_eq!(read(&once), Some(Vec::new()));
    let second = once
        .match_indices('?')
        .nth(1)
        .map(|(at, _)| at)
        .expect("a value");
    assert_eq!(
        read(&spaced(&once, &[(second, 1)])),
        None,
        "a value of no copy"
    );
}

/// `rendered` with `more` spaces (fewer when negative) before the `?` of event `mark`, in its
/// `value_space` token or a new one, the token dropped when it holds none, each later byte moved.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn respaced(rendered: &RenderedSQL, mark: usize, more: i64) -> RenderedSQL {
    let events = &rendered.events;
    let had = events[mark - 1].role == "value_space";
    let start = events[mark - usize::from(had)].start;
    let width = events[mark].start - start + more;
    let at = |offset: i64| offset + if offset > start { more } else { 0 };
    let with = |like: &RenderingEvent, kind: &str, role: &str, from: i64, to: i64| {
        Arc::new(RenderingEvent {
            kind: kind.to_owned(),
            role: role.to_owned(),
            subject: like.subject.clone(),
            start: from,
            end: to,
            origins: like.origins.clone(),
        })
    };
    let mut moved = Vec::new();
    for (index, like) in events.iter().enumerate() {
        if index == mark && width > 0 {
            moved.push(with(like, "syntax", "value_space", start, start + width));
        }
        let from = if index == mark {
            start + width
        } else {
            at(like.start)
        };
        if !had || index + 1 != mark {
            moved.push(with(like, &like.kind, &like.role, from, at(like.end)));
        }
    }
    let byte = |offset: i64| usize::try_from(offset).expect("offset");
    let mut sql = rendered.sql[..byte(start)].to_vec();
    sql.extend(" ".repeat(byte(width)).bytes());
    sql.extend(&rendered.sql[byte(events[mark].start)..]);
    RenderedSQL {
        ast: rendered.ast.clone(),
        sql,
        events: moved,
        expression_ranges: (rendered.expression_ranges.iter())
            .map(|like| with(like, &like.kind, &like.role, at(like.start), at(like.end)))
            .collect(),
    }
}

/// The row verifier reads from the bytes of a MySQL statement the spaces that keep its bound
/// values apart. `p` holds eight values and `m` reads it once, but MySQL parses `m` twice for `q`'s
/// self-join, and `p` with it. With some length of the table's name, a later `?` stands as far
/// from `p`'s `(` as the first from the start of the statement, so the writer gives it one space.
/// The rendering verifies as written, and not without that space, with one more, or with one
/// before the value of the last stage, which MySQL parses once.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn row_verifier_reads_the_value_spaces_from_the_bytes() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verification_value_spaces");
    let field = |ordinal: usize, name: &str| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":false,"storage":{{"kind":"my_bigint"}}}}}}"#
        )
    };
    let contract = |table: &str| {
        format!(
            r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"utf8mb4"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"lower_case_table_names=0"}},{{"key":"parameter_protocol","scope":"statement","value":"mysql_prepared"}}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"{table}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"mysql","release":"8.4.12"}}}}"#,
            field(0, "id"),
            field(1, "v"),
        )
    };
    let main = "shape Row:\n    id: Int\n    v: Int\nsource rows: Row = mysql.table(\"rows\")\nquery result(a: Int, b: Int, c: Int, d: Int, e: Int, f: Int, g: Int, h: Int, last: Int):\n    let s:\n        from rows\n        select id, v\n    let p:\n        from s\n        select id, v, hit = id in (a, b, c, d, e, f, g, h)\n    let m:\n        from p\n        select id = p.id, hit = p.hit\n    let q:\n        from m\n        let o = m\n        inner join o on o.id == m.id\n        select distinct id = m.id, hit = o.hit\n    from q\n    where hit and q.id != last\n    select id\n";
    let emitted = |table: &str| {
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        for (file, text) in [
            (
                "pietto.toml",
                "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", main),
            ("contract.json", &contract(table)),
        ] {
            std::fs::write(root.join(file), text).expect("file");
        }
        let context = _prepare_emission_context(&root, &"contract.json".into())
            .unwrap_or_else(|_| panic!("no emission context: {main}"));
        let owner = (context.owners.iter())
            .find(|owner| owner.identity.declared_name == "result")
            .expect("result");
        let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
        let Outcome::EmissionOutcome(outcome) =
            _emit_owner(&context, owner, "mysql", policy, false)
        else {
            panic!("not an emission outcome")
        };
        outcome.artifact.clone().expect("VERIFIED")
    };
    let marked = |artifact: &dyn EmissionArtifact, wanted: fn(&RenderingEvent) -> bool| {
        let events = &artifact.base().expect("base").rendered.events;
        let found = events.iter().enumerate().filter(|(_, event)| wanted(event));
        found.map(|(index, _)| index).collect::<Vec<usize>>()
    };
    let space = |artifact: &dyn EmissionArtifact| match marked(artifact, |event| {
        event.role == "value_space"
    })[..]
    {
        [index] => Some(index + 1),
        _ => None,
    };
    let (artifact, moved) = (1..=64)
        .map(|width| emitted(&"t".repeat(width)))
        .find_map(|artifact| space(&*artifact).map(|moved| (artifact, moved)))
        .expect("a table's name that makes two values stand alike");
    let base = artifact.base().expect("base");
    let (ast, rendered) = (&*base.arena, &base.rendered);
    let marks = marked(&*artifact, |event| event.kind == "parameter");
    assert!(marks.len() == 9 && marks[1..8].contains(&moved));
    assert!(verify_row_bytes(ast, &base.ast, rendered).expect("verdict"));
    let again = respaced(rendered, moved, 0);
    assert_eq!(again.sql, rendered.sql);
    assert!(verify_row_bytes(ast, &base.ast, &again).expect("verdict"));
    // Without the space, with one more, and with one before a value of no copy.
    let refused = [(moved, -1), (moved, 1), (marks[8], 1)].map(|(mark, more)| {
        let mutant = respaced(rendered, mark, more);
        !verify_row_bytes(ast, &base.ast, &mutant).expect("verdict")
    });
    assert_eq!(refused, [true; 3]);
}

const MONEY: &[(&str, i64, i64)] = &[("price", 12, 2), ("rate", 30, 2)];

/// The VERIFIED artifact of `r` = `value` over the Decimal columns of `MONEY`.
fn money(directory: &str, family: &str, value: &str) -> Arc<dyn EmissionArtifact> {
    let query = format!("query result:\n    from rows\n    select r = {value}\n");
    let outcome = project_with(family, directory, &query, MONEY, None);
    (outcome.artifact.clone()).unwrap_or_else(|| panic!("{family} {value}: {:?}", outcome.blockers))
}

/// The text that the statement holds from one role's first token to another's.
fn written(artifact: &dyn EmissionArtifact, first: &str, last: &str) -> String {
    let rendered = &artifact.base().expect("base").rendered;
    let event = |role: &str| {
        let found = rendered.events.iter().find(|event| event.role == role);
        found.unwrap_or_else(|| panic!("no {role}"))
    };
    let at = |offset: i64| usize::try_from(offset).expect("offset");
    let range = at(event(first).start)..at(event(last).end);
    String::from_utf8(rendered.sql[range].to_vec()).expect("UTF-8")
}

/// A computed Decimal verifies inside the conversion to its own type, and neither bare nor
/// converted to other digits.
#[test]
fn row_verifier_refuses_a_decimal_without_the_conversion_to_its_type() {
    for (family, value) in [
        ("postgres", "price + 1"),
        ("mysql", "price + 1"),
        ("postgres", "price if id > 0 else 0"),
        ("mysql", "price if id > 0 else 0"),
        ("postgres", "round(price, 1)"),
        ("mysql", "round(price, 1)"),
        ("postgres", "price * rate"),
    ] {
        let artifact = money("verification_decimal_cast", family, value);
        let (open, close) = ("decimal_cast_open", "decimal_cast_close");
        let ends = written(&*artifact, close, close);
        let bare = [(close, close, &*ends, ""), (open, open, "CAST(", "")];
        assert!(!verifies_edited(&*artifact, &bare), "{family} {value} bare");
        let wide = DecimalType {
            precision: 23,
            scale: 2,
        };
        let other = decimal_cast(family, wide);
        assert_eq!(ends.split('(').next(), other.split('(').next());
        let swapped = [(close, close, &*ends, &*other)];
        assert!(
            !verifies_edited(&*artifact, &swapped),
            "{family} {value} converted to another type"
        );
    }
}

/// A PostgreSQL step without the conversion of its product verifies, and with it under a result that
/// shows the type; that one does not without it, whatever hands the column on.
#[test]
fn row_verifier_refuses_an_unconverted_step_whose_type_a_result_shows() {
    for (number, (reader, converted)) in [
        ("    select r = sum(v)\n", false),
        ("    select r = v * 2\n", false),
        ("    where v > 1\n    select r = id\n", false),
        ("    select r = v\n", true),
        ("    select r = max(v)\n", true),
        ("    select r = v if id > 0 else v\n", true),
        ("    select r = min(v) window(partition by id)\n", true),
        ("    select distinct r = v\n", true),
    ]
    .into_iter()
    .enumerate()
    {
        let query = format!(
            "query step:\n    from rows\n    select id, v = price * price\nquery result:\n    from step\n{reader}"
        );
        let directory = format!("verification_untyped_step_{number}");
        let outcome = project_with("postgres", &directory, &query, MONEY, None);
        let artifact = (outcome.artifact.clone())
            .unwrap_or_else(|| panic!("{reader}: {:?}", outcome.blockers));
        let (open, close) = ("decimal_cast_open", "decimal_cast_close");
        let sql = String::from_utf8(artifact.base().expect("base").rendered.sql.clone());
        let step = sql.expect("UTF-8").contains("numeric(24, 4)");
        assert_eq!(step, converted, "{reader}");
        if converted {
            let ends = written(&*artifact, close, close);
            let bare = [(close, close, &*ends, ""), (open, open, "CAST(", "")];
            assert!(!verifies_edited(&*artifact, &bare), "{reader} bare");
        }
    }
}

/// A MySQL Decimal that its type may not hold verifies inside the JSON_VALUE of its own digits,
/// which fails for a longer value; MySQL's CAST alone would clamp it.
#[test]
fn row_verifier_refuses_a_mysql_decimal_without_its_guard() {
    let artifact = money("verification_decimal_guard", "mysql", "price * rate");
    let (open, close) = ("decimal_guard_open", "decimal_guard_close");
    let end = written(&*artifact, close, close);
    assert_eq!(written(&*artifact, open, open), "JSON_VALUE(CAST(");
    assert_eq!(
        end,
        " AS JSON), _utf8mb4'$' RETURNING DECIMAL(38,4) ERROR ON ERROR)"
    );
    let unguarded = [
        (close, close, &*end, " AS DECIMAL(38,4))"),
        (open, open, "JSON_VALUE(CAST(", "CAST("),
    ];
    assert!(!verifies_edited(&*artifact, &unguarded));
    for (part, other) in [
        (" ERROR ON ERROR", ""),
        ("ERROR ON", "NULL ON"),
        ("(38,4)", "(39,4)"),
        ("(38,4)", "(38,3)"),
        ("'$'", "'$.a'"),
        ("_utf8mb4'$'", "'$'"),
    ] {
        let changed = end.replacen(part, other, 1);
        let swapped = [(close, close, &*end, &*changed)];
        assert!(!verifies_edited(&*artifact, &swapped), "{part} as {other}");
    }
}

/// An exact quotient, average or remainder verifies only as its recipe writes it: at its own
/// places, rounded once, by its own mode, and on MySQL under the guard whose raise names it.
#[test]
fn row_verifier_refuses_another_decimal_recipe() {
    type Edits = &'static [(&'static str, &'static str)];
    let selected = |value: &str| format!("    from rows\n    select r = {value}\n");
    let average = "    from rows\n    group by id\n    select id, r = avg(price)\n".to_owned();
    let carried =
        "    from rows\n    group by id\n    select id, r = round(avg(price), 1)\n".to_owned();
    let cases: [(&str, String, Edits); 11] = [
        (
            "postgres",
            selected("price / rate"),
            &[
                ("round(div((", "round(((("),
                (" * 10000000000000), ", " * 1000000000000), "),
                (" * 0.0000000000001, 12)", " * 0.000000000001, 12)"),
                (" * 0.0000000000001, 12)", " * 0.0000000000001, 11)"),
            ],
        ),
        (
            "mysql",
            selected("price / rate"),
            &[
                (" = 0 THEN ", " = 1 THEN "),
                ("CAST(2 AS SIGNED)", "CAST(4 AS SIGNED)"),
                ("ELSE ROUND((", "ELSE TRUNCATE(("),
                (" + 0.0000000000000) / ", " + 0.000000000000) / "),
                (", 12) END", ", 13) END"),
            ],
        ),
        (
            "postgres",
            selected("round(price / rate, 1, \"half_even\")"),
            &[(", 2) <> 0", ", 2) = 0"), (" * 0.1", " * 0.01")],
        ),
        (
            "mysql",
            selected("round(price / rate, 1, \"floor\")"),
            &[
                (" THEN -1 ELSE 0", " THEN 1 ELSE 0"),
                (" <> 0 AND ", " = 0 AND "),
            ],
        ),
        ("postgres", selected("price % rate"), &[("mod(", "div(")]),
        (
            "mysql",
            selected("price % rate"),
            &[("CAST(2 AS SIGNED)", "CAST(5 AS SIGNED)")],
        ),
        (
            "postgres",
            average.clone(),
            &[(" * 0.0000000000001, 12)", " * 0.0000000000001, 11)")],
        ),
        (
            "mysql",
            average,
            &[
                (" + 0.0000000000000) / ", " + 0.0) / "),
                (", 12) AS ", ", 4) AS "),
            ],
        ),
        (
            "mysql",
            carried.clone(),
            &[
                // The count for the sum, a sum of fewer digits, and a silent NULL.
                ("'$[0]'", "'$[1]'"),
                (" _utf8mb4'$[0]'", " '$[0]'"),
                ("RETURNING DECIMAL(", "RETURNING DECIMAL(1"),
                (" ERROR ON ERROR)", ")"),
                (" + 0.00) / ", " + 0.0) / "),
                (", 1)", ", 2)"),
            ],
        ),
        (
            "postgres",
            carried,
            // The count for the sum.
            &[
                ("[1] * 100), ", "[2] * 100), "),
                (" * 0.01, 1)", " * 0.01, 2)"),
            ],
        ),
        (
            "mysql",
            selected("round(price, 1, \"toward_zero\")"),
            &[("TRUNCATE(", "ROUND("), (", 1)", ", 2)")],
        ),
    ];
    for (family, body, edits) in cases {
        let query = format!("query result:\n{body}");
        let outcome = project_with(family, "verification_decimal_recipe", &query, MONEY, None);
        let artifact = (outcome.artifact.clone())
            .unwrap_or_else(|| panic!("{family} {body}: {:?}", outcome.blockers));
        let rendered = &artifact.base().expect("base").rendered;
        let texts: Vec<_> = (rendered.events.iter())
            .filter(|event| event.kind == "syntax")
            .map(|event| {
                let at = |offset: i64| usize::try_from(offset).expect("offset");
                let text = &rendered.sql[at(event.start)..at(event.end)];
                (&*event.role, std::str::from_utf8(text).expect("UTF-8"))
            })
            .collect();
        for (part, other) in edits {
            let (role, text) = (texts.iter())
                .find(|(_, text)| text.contains(part))
                .unwrap_or_else(|| panic!("{family} {body}: no {part} in {texts:?}"));
            let changed = text.replacen(part, other, 1);
            let splice = [(*role, Some(*text), &*changed)];
            refuses_rewritten(&*artifact, &format!("{family} {part} as {other}"), &splice);
        }
    }
}

/// A number literal verifies only as the digits of its value under its own type, and a Decimal
/// that is read as a Float only under the cast to binary64.
#[test]
fn row_verifier_refuses_a_number_literal_of_another_value_or_type() {
    for (family, value, role, form, other) in [
        ("postgres", "price * 0.05", "Decimal", "0.05", "0.06"),
        ("postgres", "price * 0.05", "Decimal", "0.05", "5e-2"),
        (
            "postgres",
            "price * 0.05",
            "anchor_close",
            " AS pg_catalog.numeric(2,2))",
            " AS pg_catalog.numeric(2,1))",
        ),
        (
            "postgres",
            "price * 0.05",
            "anchor_close",
            " AS pg_catalog.numeric(2,2))",
            " AS pg_catalog.float8)",
        ),
        ("postgres", "Float(price) > 1", "Float", "'1.0'", "'2.0'"),
        (
            "postgres",
            "Float(price) > 1",
            "anchor_close",
            " AS pg_catalog.float8)",
            " AS pg_catalog.numeric)",
        ),
        (
            "postgres",
            "Float(price)",
            "cast_close",
            " AS pg_catalog.float8)",
            " AS pg_catalog.float4)",
        ),
        ("mysql", "price * 0.05", "Decimal", "0.05", "0.06"),
        (
            "mysql",
            "price * 0.05",
            "anchor_close",
            " AS DECIMAL(2,2))",
            " AS DECIMAL(2,1))",
        ),
        ("mysql", "Float(price) > 1", "Float", "1.0e0", "1.0"),
        (
            "mysql",
            "Float(price)",
            "cast_close",
            " AS DOUBLE)",
            " AS FLOAT)",
        ),
        // MySQL looks an index of the Int up by the rounded constant without this cast.
        (
            "mysql",
            "id == 0.5",
            "cast_close",
            " AS DECIMAL(20,1))",
            " AS SIGNED)",
        ),
        (
            "mysql",
            "id != 0.5",
            "cast_close",
            " AS DECIMAL(20,1))",
            " AS DECIMAL(19,0))",
        ),
        (
            "mysql",
            "id in (0.5)",
            "cast_close",
            " AS DECIMAL(20,1))",
            " AS DECIMAL(19,0))",
        ),
    ] {
        let artifact = money("verification_number_literal", family, value);
        refuses_rewritten(
            &*artifact,
            &format!("{family} {value} {other}"),
            &[(role, Some(form), other)],
        );
    }
}

/// An `Int` beside a `Float`, in arithmetic and in a comparison, verifies under its cast to
/// binary64, and neither bare nor as a `Float` of fewer digits.
#[test]
fn row_verifier_refuses_an_int_beside_a_float_without_its_cast() {
    for (family, end, narrow) in [
        (
            "postgres",
            " AS pg_catalog.float8)",
            " AS pg_catalog.float4)",
        ),
        ("mysql", " AS DOUBLE)", " AS FLOAT)"),
    ] {
        for (number, value) in [
            "id + Float(price)",
            "id - Float(price)",
            "id < Float(price)",
            "id == Float(price)",
            "same_value(id, Float(price))",
            "id <= Float(price) <= 5",
            "id <= id <= Float(price)",
            "Float(price) <= id <= id",
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("verification_int_beside_float_{family}_{number}");
            let artifact = money(&name, family, value);
            let (open, close) = ("cast_open", "cast_close");
            let bare = [(close, close, end, ""), (open, open, "CAST(", "")];
            assert!(!verifies_edited(&*artifact, &bare), "{family} {value}");
            let other = [(close, close, end, narrow)];
            assert!(!verifies_edited(&*artifact, &other), "{family} {value}");
        }
    }
}

/// The two tests of a chain beside a Float keep each their operator, and both must hold.
#[test]
fn row_verifier_refuses_another_test_of_a_chain() {
    for family in ["postgres", "mysql"] {
        let name = format!("verification_two_tests_{family}");
        let artifact = money(&name, family, "id <= id <= Float(price)");
        for (role, form, text) in [
            ("between_operator", " >= ", " > "),
            ("between_operator", " >= ", " <= "),
            ("float_comparison_bound", " AND ", " OR "),
        ] {
            let edit = [(role, role, form, text)];
            assert!(!verifies_edited(&*artifact, &edit), "{family} {text}");
        }
    }
}

/// A MySQL equality of an `Int` and a Decimal verifies with the `Int` in the type that holds both,
/// and neither bare nor in a type that rounds or clamps a value.
#[test]
fn row_verifier_refuses_a_mysql_equality_in_a_type_that_does_not_hold_both_sides() {
    for (number, value) in [
        "id == price",
        "price != id",
        "id in (price)",
        "same_value(id, price)",
        "price <= id <= price",
    ]
    .into_iter()
    .enumerate()
    {
        let artifact = money(&format!("verification_equality_{number}"), "mysql", value);
        let (open, close) = ("cast_open", "cast_close");
        let end = written(&*artifact, close, close);
        assert_eq!(end, " AS DECIMAL(21,2))", "{value}");
        let bare = [(close, close, &*end, ""), (open, open, "CAST(", "")];
        assert!(!verifies_edited(&*artifact, &bare), "{value} bare");
        for other in [
            " AS DECIMAL(20,2))",
            " AS DECIMAL(21,1))",
            " AS DECIMAL(20,0))",
            " AS SIGNED)",
        ] {
            let swapped = [(close, close, &*end, other)];
            assert!(!verifies_edited(&*artifact, &swapped), "{value} {other}");
        }
    }
}

/// Where a row is kept for the equality of a MySQL column and a header parameter that share no exact
/// type, it verifies only as IN of the parameter and NULL: MySQL looks the index of an `Int` up by
/// the rounded parameter for `=` and `<>`, and may read IN of one value as `=`.
#[test]
fn row_verifier_refuses_an_equality_with_a_parameter_that_mysql_rounds_for_an_index() {
    for (number, (tested, kept, role, listed, bare)) in [
        ("id == p", "where", "comparison_operator", " IN (", " = "),
        ("p == key", "where", "comparison_operator", " IN (", " = "),
        ("price == p", "where", "comparison_operator", " IN (", " = "),
        (
            "not (id != p)",
            "where",
            "comparison_operator",
            " NOT IN (",
            " <> ",
        ),
        ("id in (p,)", "where", "membership_operator", " IN (", " = "),
        (
            "rows.key == other.key and other.id == p",
            "on",
            "comparison_operator",
            " IN (",
            " = ",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let body = if kept == "on" {
            format!(
                "query result(p: Decimal(9, 4)):\n    from rows\n    let other = others\n    left join other on {tested}\n    select:\n        id = rows.id\n        one = other.id\n"
            )
        } else {
            format!(
                "query result(p: Decimal(9, 4)):\n    from rows\n    where {tested}\n    select id\n"
            )
        };
        let name = format!("verification_listed_{number}");
        let outcome = project_with("mysql", &name, &body, &[("price", 12, 2)], None);
        let artifact = outcome.artifact.as_ref().expect("VERIFIED");
        let null = ("float_comparison_null", Some(", NULL)"));
        let listed = (role, Some(listed));
        for splices in [
            &[(listed.0, listed.1, bare), (null.0, null.1, "")][..],
            &[(null.0, null.1, ")")],
        ] {
            refuses_rewritten(&**artifact, tested, splices);
        }
    }
}

/// MySQL rounds the other side of a comparison to the type of a DATETIME column to look it up in an
/// index, and drops an equality then. No equality without the second look at the row or the cast of
/// the column verifies, no output without that cast, and no MIN or MAX that the rounded time finds.
#[test]
fn row_verifier_refuses_a_time_that_mysql_rounds_for_an_index() {
    let time = |ordinal: usize, name: &str, places: usize| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"timestamp"}},"nullable":true,"storage":{{"kind":"my_datetime","fractional_seconds":{places}}}}}}}"#
        )
    };
    let premise = |key: &str, scope: &str, value: &str| {
        format!(r#"{{"key":"{key}","scope":"{scope}","value":{value}}}"#)
    };
    let source = |name: &str| {
        format!(
            r#"{{"fields":[{{"column":"id","name":"id","ordinal":0,"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":false,"storage":{{"kind":"my_bigint"}}}}}},{},{},{}],"premises":[{},{}],"relation":{{"name":"{name}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"{name}"}}}}"#,
            time(1, "at", 0),
            time(2, "bt", 3),
            time(3, "ts", 6),
            premise("row_domain_matches", "source", "true"),
            premise("read_only_object", "source", "true"),
        )
    };
    let environment = [
        ("client_encoding", r#""utf8mb4""#),
        ("operator_environment", r#""builtin_only""#),
        ("identifier_case", r#""lower_case_table_names=0""#),
        ("parameter_protocol", r#""mysql_prepared""#),
    ];
    let contract = format!(
        r#"{{"environment":[{}],"format":"pietto.emission-contract.v1","sources":[{},{}],"target":{{"family":"mysql","release":"8.4.12"}}}}"#,
        environment
            .map(|(key, value)| premise(key, "statement", value))
            .join(","),
        source("rows"),
        source("others"),
    );
    type Splice = (&'static str, Option<&'static str>, &'static str);
    const NULL: Splice = ("float_comparison_null", Some(", NULL)"), "");
    const CAST: [Splice; 2] = [("timestamp_open", None, ""), ("timestamp_close", None, "")];
    const APART: [Splice; 2] = [
        ("aggregate_argument_coalesce_open", None, ""),
        ("aggregate_argument_coalesce_close", None, ""),
    ];
    // An index serves no test of the cast.
    const UNSERVED: [Splice; 2] = [
        ("is_null_open", None, "(CAST("),
        ("is_null_test", None, " AS DATETIME(6)) IS NULL"),
    ];
    const COUNTED: [Splice; 2] = [
        ("aggregate_distinct", None, "DISTINCT CAST("),
        ("aggregate_close", None, " AS DATETIME(6)))"),
    ];
    // MySQL refuses an ORDER BY of a column that the DISTINCT itself shows under the cast, and skips
    // along no index for one.
    let inside = [
        CAST[0],
        CAST[1],
        ("result_carry_scope", None, "CAST(`t0`"),
        ("result_carry_column", None, "`c0` AS DATETIME(6))"),
    ];
    let equal = [("comparison_operator", Some(" IN ("), " = "), NULL];
    let filter = |test: &str| format!("    where {test}\n    select id\n");
    let half = "\"2024-01-01 00:00:00.5\"";
    for (number, (rest, splices)) in [
        (filter(&format!("at == {half}")), &equal[..]),
        (filter("at == p"), &equal[..]),
        (filter("p == bt"), &equal[..]),
        (filter("at == ts"), &CAST[..]),
        (filter("at != p"), &CAST[..]),
        (filter("id == 1 or ts == at"), &CAST[..]),
        (filter("not (p <= at <= ts)"), &CAST[..]),
        (
            "    let o = others\n    left join o on o.ts == rows.at\n    select id = rows.id\n"
                .to_owned(),
            &CAST[..],
        ),
        // The output of the statement, and the value that MySQL looks up by a rounded constant.
        (
            "    select id, at\n    order by at, id\n".to_owned(),
            &CAST[..],
        ),
        ("    select hi = max(bt)\n".to_owned(), &CAST[..]),
        (
            "    select distinct at\n    order by at\n    limit 5\n".to_owned(),
            &inside[..],
        ),
        ("    select distinct at\n".to_owned(), &inside[..]),
        (
            "    select n = count_distinct(at)\n".to_owned(),
            &COUNTED[..],
        ),
        (filter("at is None"), &UNSERVED[..]),
        (
            format!("    where at < {half}\n    select hi = max(at)\n"),
            &APART[..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let shape = "    id: Int\n    at: Timestamp | None\n    bt: Timestamp | None\n    ts: Timestamp | None\n";
        let bound = [" p", "(p", "== p"].iter().any(|read| rest.contains(read));
        let header = if bound { "(p: Timestamp)" } else { "" };
        let main = format!(
            "shape Row:\n{shape}    id_key = unique(id)\nsource rows: Row = mysql.table(\"rows\")\nsource others: Row = mysql.table(\"others\")\nquery result{header}:\n    from rows\n{rest}"
        );
        let name = format!("verification_rounded_time_{number}");
        let outcome = emitted(&name, "mysql", &main, &contract);
        let artifact = outcome.artifact.clone();
        let artifact = artifact.unwrap_or_else(|| panic!("{rest}: {:?}", outcome.blockers));
        refuses_rewritten(&*artifact, &rest, splices);
    }
}

/// MySQL's own integer types and YEAR do not compute as an Int does, and a number beside a YEAR is
/// another number: SQL without the cast, or with one that wraps a large value, does not verify. Nor
/// does a guard of the check that lets each row pass, or one whose second value can fail.
#[test]
fn row_verifier_refuses_a_narrow_integer_without_its_cast() {
    let whole = |ordinal: usize, name: &str, kind: &str, most: &str, nullable: bool| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"int_range","max":"{most}","min":"0"}},"nullable":{nullable},"storage":{{"kind":"{kind}"}}}}}}"#
        )
    };
    let premise = |key: &str, scope: &str, value: &str| {
        format!(r#"{{"key":"{key}","scope":"{scope}","value":{value}}}"#)
    };
    let contract = format!(
        r#"{{"environment":[{},{},{}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{},{},{},{}],"premises":[{},{}],"relation":{{"name":"rows","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"mysql","release":"8.4.12"}}}}"#,
        premise("client_encoding", "statement", r#""utf8mb4""#),
        premise("operator_environment", "statement", r#""builtin_only""#),
        premise(
            "identifier_case",
            "statement",
            r#""lower_case_table_names=0""#
        ),
        whole(0, "id", "my_ubigint", "9223372036854775807", false),
        whole(1, "qty", "my_uint", "4294967295", true),
        whole(2, "made", "my_year", "2155", true),
        r#"{"column":"rate","name":"rate","ordinal":3,"representation":{"domain":{"format":"binary64","kind":"finite_float"},"nullable":false,"storage":{"kind":"my_double"}}}"#,
        premise("row_domain_matches", "source", "true"),
        premise("read_only_object", "source", "true"),
    );
    type Splice = (&'static str, Option<&'static str>, &'static str);
    const BARE: &[Splice] = &[("signed_open", None, ""), ("signed_close", None, "")];
    const WRAPS: &[Splice] = &[
        ("signed_open", Some("-(-"), "CAST("),
        ("signed_close", Some(")"), " AS SIGNED)"),
    ];
    const PASSES: &[Splice] = &[("kept_open", None, "CASE WHEN TRUE OR ")];
    const FAILS: &[Splice] = &[
        ("signed_open", Some("CAST("), "-(-"),
        ("signed_close", Some(" AS SIGNED)"), ")"),
    ];
    const KNOWN: &str = "table known:\n    from rows\n    where qty < 9\n    select id, made\n";
    for (number, (rest, splices)) in [
        ("    from rows\n    select id, x = qty - 6\n", BARE),
        ("    from rows\n    select id, x = id - 6\n", BARE),
        ("    from rows\n    select id, x = id - 6\n", WRAPS),
        ("    from rows\n    where made == 24\n    select id\n", BARE),
        ("    from rows\n    where made > qty\n    select id\n", BARE),
        ("    from rows\n    select hi = max(id)\n", WRAPS),
        ("    from known\n    where id > 1.5\n    select id\n", PASSES),
        (
            "    from rows\n    inner join known on known.id == rows.rate\n    select rows.id\n",
            PASSES,
        ),
        (
            "    let both:\n        union all:\n            from known\n            from known\n    from both\n    where id == 5\n    select id\n",
            PASSES,
        ),
        (
            "    from rows\n    left join known on known.made == rows.made\n    where known.id > 1.5\n    select rows.id\n",
            FAILS,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let main = format!(
            "shape Row:\n    id: Int\n    qty: Int | None\n    made: Int | None\n    rate: Float\n    id_key = unique(id)\nsource rows: Row = mysql.table(\"rows\")\n{KNOWN}query result:\n{rest}"
        );
        let name = format!("verification_narrow_integer_{number}");
        let outcome = emitted(&name, "mysql", &main, &contract);
        let artifact = outcome.artifact.clone();
        let artifact = artifact.unwrap_or_else(|| panic!("{rest}: {:?}", outcome.blockers));
        refuses_rewritten(&*artifact, rest, splices);
    }
}

/// The check of a PostgreSQL `numeric` without digits: one with other digits, one that names another
/// column and one without its test does not verify.
#[test]
fn row_verifier_refuses_another_check_of_a_numeric_without_digits() {
    let field = |ordinal: usize, name: &str, storage: &str, domain: &str| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{{{domain}}},"nullable":false,"storage":{{{storage}}}}}}}"#
        )
    };
    let contract = format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"UTF8"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"quoted_exact"}}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"rows","namespace":"public"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"postgres","release":"18.6"}}}}"#,
        field(
            0,
            "id",
            r#""kind":"pg_int8""#,
            r#""kind":"int_range","max":"9223372036854775807","min":"-9223372036854775808""#
        ),
        field(
            1,
            "amount",
            r#""kind":"pg_numeric","precision":null,"scale":null"#,
            r#""kind":"decimal","precision":20,"scale":4"#
        ),
    );
    const FAILS: &str = ") >= 1e16 THEN CAST((SELECT 'Pietto Decimal misfit: 0/1!') || '' AS pg_catalog.numeric(20, 4)) ELSE CAST(";
    let role = "open_decimal_text";
    let past = FAILS.replace(">= 1e16", ">= 1e17");
    let other = FAILS.replace("0/1!", "0/0!");
    let kept = FAILS.replace("CAST((SELECT", "NULL ELSE CAST((SELECT");
    for (number, (rest, from, to)) in [
        (
            "    where id > 1\n    select id, amount\n",
            ", 4) OR abs(",
            ", 5) OR abs(",
        ),
        ("    where id > 1\n    select id, amount\n", FAILS, &*past),
        ("    where id > 1\n    select id, amount\n", FAILS, &*other),
        ("    where amount * 2 > 1\n    select id\n", FAILS, &*kept),
        ("    select hi = max(amount)\n", " <> round(", " > round("),
    ]
    .into_iter()
    .enumerate()
    {
        let main = format!(
            "shape Row:\n    id: Int\n    amount: Decimal(20, 4)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{rest}"
        );
        let name = format!("verification_open_numeric_{number}");
        let outcome = emitted(&name, "postgres", &main, &contract);
        let artifact = outcome.artifact.clone();
        let artifact = artifact.unwrap_or_else(|| panic!("{rest}: {:?}", outcome.blockers));
        refuses_rewritten(&*artifact, rest, &[(role, Some(from), to)]);
    }
}

/// The artifact whose one output is the same operation with another carrier, rendered again.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn with_carrier(base: &EmissionArtifactBase, realization: &Arc<Realization>) -> Vec<String> {
    let Q::SQLRowQuery(query) = &base.ast else {
        panic!("not a row query")
    };
    let [Unit::Row(body)] = &query.bodies[..] else {
        panic!("not one body")
    };
    let [RowColumn::Value(column)] = &body.columns[..] else {
        panic!("not one value")
    };
    let RowValue::SQLOperation(operation) = &column.value else {
        panic!("not an operation")
    };
    let read = &column.column;
    let column = RowValueColumn {
        ordinal: column.ordinal,
        export: column.export.clone(),
        projection: column.projection.clone(),
        site: column.site.clone(),
        expression: column.expression.clone(),
        value: RowValue::SQLOperation(Arc::new(SQLOperation {
            original: operation.original.clone(),
            kind: operation.kind.clone(),
            operands: operation.operands.clone(),
            repeats: operation.repeats.clone(),
            realization: realization.clone(),
        })),
        symbol: column.symbol.clone(),
        label: column.label.clone(),
        column: Arc::new(StageColumn {
            position: read.position,
            name: read.name.clone(),
            terminal: read.terminal.clone(),
            realization: Some(realization.clone()),
            field: read.field.clone(),
            source_port: read.source_port.clone(),
            literal: read.literal.clone(),
            scope: read.scope.clone(),
            aggregate: read.aggregate.clone(),
            window: read.window.clone(),
            mean: read.mean.clone(),
        }),
        link: column.link.clone(),
    };
    let unit = Unit::Row(Arc::new(RowBody {
        definition: body.definition.clone(),
        block: body.block.clone(),
        index: body.index,
        scan: body.scan.clone(),
        columns: vec![RowColumn::Value(Arc::new(column))],
        terminals: body.terminals.clone(),
        predicate: body.predicate.clone(),
        r#final: body.r#final,
        symbol: body.symbol.clone(),
        cte_columns: body.cte_columns.clone(),
        aggregation: body.aggregation.clone(),
        window: body.window.clone(),
        laterals: body.laterals.clone(),
        apart: body.apart,
    }));
    let query = Arc::new(SQLRowQuery {
        request: query.request.clone(),
        bodies: vec![unit.clone()],
        nodes: query.nodes,
        written: Default::default(),
    });
    let subject = |subject: &Subject| match subject {
        Subject::Unit(_) => Subject::Unit(unit.clone()),
        Subject::Query(_) => Subject::Query(Q::SQLRowQuery(query.clone())),
        other => other.clone(),
    };
    let rendered = render_row_sql(
        &base.arena,
        &SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(query.clone()),
    );
    let forged: Arc<dyn EmissionArtifact> = Arc::new(EmissionArtifactBase {
        arena: base.arena.clone(),
        request: base.request.clone(),
        ast: Q::SQLRowQuery(query.clone()),
        rendered: rendered.expect("rendering"),
        original_requirements: (base.original_requirements.iter())
            .map(|item| OriginalRequirement {
                entry: item.entry.clone(),
                rule: item.rule.clone(),
            })
            .collect(),
        generated_requirements: (base.generated_requirements.iter())
            .map(|item| GeneratedRequirement {
                subject: subject(&item.subject),
                ..again(item)
            })
            .collect(),
        fixed_values: base.fixed_values.clone(),
        parameter_uses: base.parameter_uses.clone(),
        proven: Default::default(),
    });
    verify_project_sql_emission(&forged, &base.request).issues
}

/// `price + 1` is a Decimal(13, 2): the verifier counts the digits of the operands itself and
/// refuses an operation that carries the 23 digits of an unbounded Int, or any other.
#[test]
fn row_verifier_refuses_a_decimal_carrier_that_is_not_the_type_of_its_operands() {
    for family in ["postgres", "mysql"] {
        let artifact = money("verification_decimal_carrier", family, "price + 1");
        let base = artifact.base().expect("base");
        let carrier = |precision: i64, scale: i64| {
            let number = |digits: i64| Value::Int(PyInt::from(digits));
            let dict = |kind: &str| {
                let kind = Value::Str(PyStr::from(kind));
                let pairs = [("kind", kind), ("precision", number(precision))];
                (pairs.into_iter().chain([("scale", number(scale))]))
                    .map(|(key, value)| (key.to_owned(), value))
                    .collect::<pietto_emit::_project::project_sql_emission_rows::Dict>()
            };
            let storage = if family == "mysql" {
                "my_decimal"
            } else {
                "pg_numeric"
            };
            Arc::new(Realization::new(
                "Decimal",
                dict(storage),
                pietto_emit::py::BoolOrStr::Bool(false),
                dict("decimal"),
                None,
            ))
        };
        assert_eq!(with_carrier(base, &carrier(13, 2)), Vec::<String>::new());
        for (precision, scale) in [(23, 2), (22, 2), (12, 2), (13, 3)] {
            let issues = with_carrier(base, &carrier(precision, scale));
            assert!(
                issues
                    .iter()
                    .any(|issue| issue == "plan_ast_correspondence"),
                "{family} ({precision}, {scale}): {issues:?}"
            );
        }
    }
}
