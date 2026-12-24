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
    Realization, RowValue, SQLOperation, StageColumn, decimal_cast,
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

/// The outcome of `result` in a MySQL project of the tables `rows` and `others` (`id: Int`,
/// `key: Int | None`).
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn mysql_artifact(directory: &str, query: &str) -> Arc<EmissionOutcome> {
    project_artifact("mysql", directory, query)
}

/// `mysql_artifact` on either server.
fn project_artifact(family: &str, directory: &str, query: &str) -> Arc<EmissionOutcome> {
    project_with(family, directory, query, &[])
}

/// `project_artifact` whose rows also hold these Decimal columns: name, precision and scale.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn project_with(
    family: &str,
    directory: &str,
    query: &str,
    decimals: &[(&str, i64, i64)],
) -> Arc<EmissionOutcome> {
    let (release, encoding, storage, case) = if family == "mysql" {
        (
            "8.4.12",
            "utf8mb4",
            "my_bigint",
            r#",{"key":"identifier_case","scope":"statement","value":"lower_case_table_names=0"}"#,
        )
    } else {
        ("18.6", "UTF8", "pg_int8", "")
    };
    let field = |ordinal: usize, column: &str, nullable: bool| {
        format!(
            r#"{{"column":"{column}","name":"{column}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":{nullable},"storage":{{"kind":"{storage}"}}}}}}"#
        )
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
            r#"{{"fields":[{},{}{more}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"{name}","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"{name}"}}}}"#,
            field(0, "id", false),
            field(1, "key", true)
        )
    };
    let contract = format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"{encoding}"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}}{case}],"format":"pietto.emission-contract.v1","sources":[{},{}],"target":{{"family":"{family}","release":"{release}"}}}}"#,
        source("rows"),
        source("others")
    );
    let main = format!(
        "shape Row:\n    id: Int\n    key: Int | None\n{declared}source rows: Row = {family}.table(\"rows\")\nsource others: Row = {family}.table(\"others\")\n{query}"
    );
    emitted(directory, family, &main, &contract)
}

/// The emission of `result` in a new project of one module and its contract.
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
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    match _emit_owner(&context, owner, family, policy, false) {
        Outcome::EmissionOutcome(outcome) => outcome,
        _ => panic!("not an emission outcome"),
    }
}

/// The VERIFIED artifact of `result` (see `mysql_artifact`).
fn mysql_result(directory: &str, query: &str) -> Arc<dyn EmissionArtifact> {
    (mysql_artifact(directory, query).artifact.clone()).expect("VERIFIED")
}

/// `rendered` with another text for each token whose role or whole text is in `forms`, without the
/// token for an empty text, every later range moved; and how many tokens that changed.
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn reformed(rendered: &RenderedSQL, forms: &[(&str, &str)]) -> (RenderedSQL, usize) {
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
    for event in &rendered.events {
        let token = &rendered.sql[at(event.start)..at(event.end)];
        let form = (forms.iter()).find(|(of, _)| *of == event.role || of.as_bytes() == token);
        count += usize::from(form.is_some());
        let start = end(&sql);
        sql.extend(form.map_or(token, |(_, text)| text.as_bytes()));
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
        let gone = |event: &RenderingEvent| {
            (cuts.iter()).any(|(start, end, cut)| {
                end - start == *cut && event.start >= *start && event.end <= *end
            })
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

/// A MySQL `lpad` whose text may pass the server's packet verifies under its check and with one
/// column of its derived table for each computed operand, and in no other form.
#[test]
fn row_verifier_refuses_a_mysql_lpad_in_another_form() {
    let artifact = mysql_result(
        "verification_lpad",
        "query result:\n    from rows\n    select r = lpad(trim(\"ab\"), sign(id) * 300, \"0\")\n",
    );
    let base = artifact.base().expect("base");
    let verifies = |forms: &[(&str, &str)], tokens: usize| {
        let (edited, count) = reformed(&base.rendered, forms);
        assert_eq!(count, tokens, "{forms:?}");
        verify_row_bytes(&base.arena, &base.ast, &edited).expect("verdict")
    };
    assert!(verifies(&[], 0));
    let check = |addend: u8| {
        format!(
            " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST({addend} AS SIGNED) END) END"
        )
    };
    for (token, tokens, other) in [
        (&*check(6), 1, &*check(1)),
        (" ELSE COALESCE(LPAD(", 1, " ELSE (LPAD("),
        ("`pad`.`text`", 4, "`pad`.`width`"),
        (" AS `width`", 1, " AS `text`"),
        (") >= ", 1, ") > "),
    ] {
        assert!(!verifies(&[(token, other)], tokens), "{token}");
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
    let tied = |joins: &str| of("    select key, n = id\n    limit 3\n", joins);
    // MySQL merges a relation with a `sum` window, whose windows stand in a derived table.
    let merged = |joins: &str| {
        of(
            "    select:\n        key\n        n = row_number() window(order by key)\n        s = sum(id) window(partition by key)\n",
            joins,
        )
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
/// or the filter alone ends in none.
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
    let filtered = |inner: &str| {
        format!(
            "table chained:\n    from rows\n{inner}    where not any(k.id == rows.key for k in others)\n    select id = rows.id\nquery result:\n    from rows\n    where any(c.id == rows.key for c in chained)\n    select id\n"
        )
    };
    let programs = (reads.into_iter())
        .map(|read| (program(inner, read), program("", read)))
        .chain([(filtered(inner), filtered(""))]);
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
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn refuses_rewritten_tokens(
    family: &str,
    name: &str,
    body: &str,
    splices: &[(&str, Option<&str>, &str)],
) {
    let artifact = (project_artifact(family, name, body).artifact.clone()).expect("VERIFIED");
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
    assert!(
        sql.contains("CAST(X'323032342d30312d3031' AS DATE)"),
        "{sql}"
    );
    let timestamp: Operands = |_, _, values| {
        (values.into_iter())
            .map(|value| match value {
                RowValue::SQLAnchor(anchor) => RowValue::SQLAnchor(Arc::new(SQLAnchor {
                    original: anchor.original.clone(),
                    physical_type: "my_datetime".to_owned(),
                    operand: anchor.operand.clone(),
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
        again: false,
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

/// A key lookup in MySQL's table of a UNION DISTINCT finds no NULL: the CTE as a UNION
/// DISTINCT in a derived table does not verify.
#[test]
fn row_verifier_refuses_a_mysql_union_distinct_that_may_hold_null() {
    let body = "table a:\n    from rows\n    select k = key\ntable b:\n    from others\n    select k = key\ntable un:\n    union distinct a, b\nquery result:\n    from rows\n    where rows.key not in un\n    select id = rows.id\n";
    let splices = [
        ("distinct", Some("DISTINCT "), ""),
        ("set_operator", Some(" UNION ALL "), " UNION DISTINCT "),
    ];
    refuses_rewritten_tokens("mysql", "verification_union_distinct", body, &splices);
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
    let family = if storage.contains("pg_") {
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
        "shape Row:\n    id: Int\n    code: Text\n    kind: Text\n    note: Text | None\nsource rows: Row = {family}.table(\"rows\")\nsource others: Row = {family}.table(\"others\")\n{query}"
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

/// PostgreSQL's `char(n)` ignores trailing spaces in a comparison and pads its results, so each
/// place that reads such a column of a source reads it as `text`.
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
            6,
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
            7,
        ),
        (
            "joins",
            joined("    select id = rows.id, k = rows.kind, n = o.note\n"),
            8,
        ),
        (
            "membership",
            format!(
                "table codes:\n    from others\n    select note\n{ROWS}    where rows.code in codes\n    select id = rows.id\n"
            ),
            5,
        ),
        (
            "missing",
            format!(
                "{ROWS}    where not any(o.kind == rows.kind for o in others)\n    select id = rows.id\n"
            ),
            5,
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

/// For a grouped MIN or MAX, for DISTINCT and for COUNT(DISTINCT), MySQL reads one key of an index for
/// each group and tests the condition on that key alone. Where the ranges of the index can leave a
/// key that fails it, the argument is not the column as it is, and the DISTINCT counts the rows: a
/// group would be lost.
#[test]
fn row_verifier_refuses_a_mysql_group_from_a_key_that_fails_its_test() {
    let grouped = "    group by kind\n    select kind, low = min(id), high = max(id)\n";
    let listed =
        "table result:\n    from rows\n    where id in (1, 2) and (id == 1 or kind == \"a\")\n";
    let filtered = |condition: &str| format!("{ROWS}    where {condition}\n{grouped}");
    for (name, query, tokens) in [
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
            ],
        );
        assert_eq!(changed, tokens, "{name}");
        assert!(tokens == 0 || !verdict(&bare), "{name}");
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
/// values apart. `p` holds the values and `m` reads it once, but MySQL parses `m` twice for `q`'s
/// self-join, and `p` with it: there the third `?` stands as far from `p`'s `(` as the first from
/// the start of the statement, so the writer gives it one space. The rendering verifies as
/// written, and not without that space, with one more, or with one before the value of the last
/// stage, which MySQL parses once.
#[test]
#[allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`
fn row_verifier_reads_the_value_spaces_from_the_bytes() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("verification_value_spaces");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    let field = |ordinal: usize, name: &str| {
        format!(
            r#"{{"column":"{name}","name":"{name}","ordinal":{ordinal},"representation":{{"domain":{{"kind":"int_range","max":"5","min":"0"}},"nullable":false,"storage":{{"kind":"my_bigint"}}}}}}"#
        )
    };
    let contract = format!(
        r#"{{"environment":[{{"key":"client_encoding","scope":"statement","value":"utf8mb4"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"lower_case_table_names=0"}},{{"key":"parameter_protocol","scope":"statement","value":"mysql_prepared"}}],"format":"pietto.emission-contract.v1","sources":[{{"fields":[{},{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}],"relation":{{"name":"rows","namespace":"app"}},"scan":"relation_rows","selector":{{"kind":"source","module":"main.pietto","name":"rows"}}}}],"target":{{"family":"mysql","release":"8.4.12"}}}}"#,
        field(0, "id"),
        field(1, "v"),
        field(2, "w")
    );
    let main = "shape Row:\n    id: Int\n    v: Int\n    w: Int\nsource rows: Row = mysql.table(\"rows\")\nquery result(a: Int, b: Int, c: Int, e: Int):\n    let p:\n        from rows\n        select id, v, w, hit = id in (a, b, c)\n    let m:\n        from p\n        select id = p.id, hit = p.hit\n    let q:\n        from m\n        let o = m\n        inner join o on o.id == m.id\n        select distinct id = m.id, hit = o.hit\n    from q\n    where hit and q.id != e\n    select id\n";
    for (file, text) in [
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        ("main.pietto", main),
        ("contract.json", &contract),
    ] {
        std::fs::write(root.join(file), text).expect("file");
    }
    let context = _prepare_emission_context(&root, &"contract.json".into())
        .unwrap_or_else(|_| panic!("no emission context: {main}"));
    let owner = (context.owners.iter())
        .find(|owner| owner.identity.declared_name == "result")
        .expect("result");
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owner, "mysql", policy, false)
    else {
        panic!("not an emission outcome")
    };
    let base = (outcome.artifact.as_ref())
        .and_then(|artifact| artifact.base())
        .expect("VERIFIED");
    let (ast, rendered) = (&*base.arena, &base.rendered);
    let marks: Vec<usize> = (rendered.events.iter().enumerate())
        .filter(|(_, event)| event.kind == "parameter")
        .map(|(index, _)| index)
        .collect();
    let spaces: Vec<usize> = (rendered.events.iter().enumerate())
        .filter(|(_, event)| event.role == "value_space")
        .map(|(index, _)| index + 1)
        .collect();
    assert_eq!((marks.len(), spaces), (4, vec![marks[2]]));
    assert!(verify_row_bytes(ast, &base.ast, rendered).expect("verdict"));
    let again = respaced(rendered, marks[2], 0);
    assert_eq!(again.sql, rendered.sql);
    assert!(verify_row_bytes(ast, &base.ast, &again).expect("verdict"));
    // Without the space, with one more, and with one before a value of no copy.
    let refused = [(marks[2], -1), (marks[2], 1), (marks[3], 1)].map(|(mark, more)| {
        let mutant = respaced(rendered, mark, more);
        !verify_row_bytes(ast, &base.ast, &mutant).expect("verdict")
    });
    assert_eq!(refused, [true; 3]);
}

const MONEY: &[(&str, i64, i64)] = &[("price", 12, 2), ("rate", 30, 2)];

/// The VERIFIED artifact of `r` = `value` over the Decimal columns of `MONEY`.
fn money(directory: &str, family: &str, value: &str) -> Arc<dyn EmissionArtifact> {
    let query = format!("query result:\n    from rows\n    select r = {value}\n");
    let outcome = project_with(family, directory, &query, MONEY);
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
        " AS JSON), '$' RETURNING DECIMAL(38,4) ERROR ON ERROR)"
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
    ] {
        let changed = end.replacen(part, other, 1);
        let swapped = [(close, close, &*end, &*changed)];
        assert!(!verifies_edited(&*artifact, &swapped), "{part} as {other}");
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
    }));
    let query = Arc::new(SQLRowQuery {
        request: query.request.clone(),
        bodies: vec![unit.clone()],
        nodes: query.nodes,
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
            let unknown = pietto_emit::py::BoolOrStr::Str("unknown".to_owned());
            Arc::new(Realization::new(
                "Decimal",
                dict(storage),
                unknown,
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
