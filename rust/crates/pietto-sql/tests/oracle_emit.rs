//! Differential tests: each backend's emitter over every oracle ScriptIR of the dump
//! (`tools/irsql/ir_dump.py`), artifacts and diagnostics, or the exception raised, byte for byte. The dump is
//! `IRSQL_DUMP`, or else the subset `tests/fixtures/ir.jsonl` (`tools/l2tests/pick_subsets.py`).

use pietto_ir::oracle_codec::{dec_ScriptIR, get, int, list, lookup, opt, parse, py_s, s, s_ref};
use pietto_sql::sql::model::SqlResult;
use pietto_sql::sql::mysql::emit_mysql_sql;
use pietto_sql::sql::postgres::emit_postgres_sql;
use pietto_sql::sql::render::SqlResultOf;

fn dump_path() -> std::path::PathBuf {
    std::env::var_os("IRSQL_DUMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir.jsonl")
        })
}

/// One line per artifact and diagnostic, every field shown.
fn rust_text(result: &SqlResult) -> String {
    let mut out = String::new();
    for artifact in &result.artifacts {
        out.push_str(&format!(
            "A {} {}\n{}\n",
            artifact.name,
            artifact.kind.value(),
            artifact.sql
        ));
    }
    for diagnostic in &result.diagnostics {
        let location = &diagnostic.location;
        out.push_str(&format!(
            "D {} {} {:?} {} {} {:?} {:?} {:?}\n{:?}\n",
            diagnostic.code,
            diagnostic.severity.value(),
            location.path,
            location.line,
            location.column,
            location.end_line,
            location.end_column,
            diagnostic.suggestion,
            diagnostic.message
        ));
    }
    out
}

fn oracle_text(result: &pyvalue::json::Value) -> String {
    let mut out = String::new();
    for artifact in list(get(result, "artifacts"), Clone::clone) {
        out.push_str(&format!(
            "A {} {}\n{}\n",
            s_ref(get(&artifact, "name")),
            s_ref(get(&artifact, "kind")),
            s_ref(get(&artifact, "sql"))
        ));
    }
    for diagnostic in list(get(result, "diagnostics"), Clone::clone) {
        let location = get(&diagnostic, "location");
        out.push_str(&format!(
            "D {} {} {:?} {} {} {:?} {:?} {:?}\n{:?}\n",
            s_ref(get(&diagnostic, "code")),
            s_ref(get(&diagnostic, "severity")),
            opt(get(location, "path"), py_s),
            int(get(location, "line")),
            int(get(location, "column")),
            opt(get(location, "end_line"), int),
            opt(get(location, "end_column"), int),
            opt(get(&diagnostic, "suggestion"), py_s),
            py_s(get(&diagnostic, "message"))
        ));
    }
    out
}

/// `str(error)` with its class, as the dump records an exception a backend raised.
fn raised(error: &pietto_sql::sql::render::SqlError) -> String {
    format!("{:?}: {}", error.kind, error.message)
}

/// Compare `emit` with the dump's result `pick` gives for each record that reached SQL.
fn compare(
    label: &str,
    pick: fn(&pyvalue::json::Value) -> &pyvalue::json::Value,
    emit: fn(&pietto_ir::ir::model::ScriptIR, &pyvalue::json::Value) -> SqlResultOf<SqlResult>,
) {
    let path = dump_path();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut matched, mut blocked, mut total) = (0, 0, 0);
    let mut mismatches = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let record = parse(line);
        let Some(sql) = lookup(&record, "sql") else {
            continue;
        };
        let expected = pick(sql);
        total += 1;
        let script = dec_ScriptIR(get(&record, "ir"));
        let Ok(actual) = std::panic::catch_unwind(|| emit(&script, &record)) else {
            blocked += 1;
            continue;
        };
        let expected = match lookup(expected, "raise") {
            Some(raise) => format!("raise {}\n", s_ref(raise)),
            None => oracle_text(expected),
        };
        let actual = match actual {
            Ok(result) => rust_text(&result),
            Err(error) => format!("raise {}\n", raised(&error)),
        };
        if actual == expected {
            matched += 1;
        } else {
            mismatches.push(format!(
                "{}\n--- oracle\n{expected}--- rust\n{actual}",
                s_ref(get(&record, "id"))
            ));
        }
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "{label}: {matched} matched, {blocked} blocked (panicked on an unported dependency), {total} total"
    );
    for mismatch in mismatches.iter().take(8) {
        eprintln!("{mismatch}");
    }
    assert!(
        mismatches.is_empty(),
        "{label}: {} mismatches",
        mismatches.len()
    );
    assert!(
        total > 0 && blocked == 0,
        "{label}: {blocked} of {total} blocked"
    );
}

#[test]
fn postgres_matches_the_oracle() {
    compare(
        "postgres",
        |sql| get(sql, "postgres"),
        |script, _| Ok(emit_postgres_sql(script)),
    );
}

/// The plain MySQL backend (`mysql_raw` when the CLI's paired fallback changed the result).
#[test]
fn mysql_matches_the_oracle() {
    compare(
        "mysql",
        |sql| lookup(sql, "mysql_raw").unwrap_or_else(|| get(sql, "mysql")),
        |script, _| emit_mysql_sql(script, false),
    );
}

/// The CLI's MySQL result (`cli._emitted`): a refused file that is a paired S25 form takes the
/// paired emission. The source is the corpus input the record names (`tests/fixtures/inputs`,
/// or `IRSQL_INPUTS` for another dump, such as `tools/irsql/s25_corpus.py`'s).
#[test]
fn mysql_cli_matches_the_oracle() {
    compare(
        "mysql cli",
        |sql| get(sql, "mysql"),
        |script, record| {
            let id = s_ref(get(record, "id"));
            let result = emit_mysql_sql(script, false)?;
            if result.diagnostics.is_empty() {
                return Ok(result);
            }
            let inputs = std::env::var_os("IRSQL_INPUTS")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/inputs")
                });
            let source = std::fs::read_to_string(inputs.join(id)).ok();
            Ok(
                pietto_sql::sql::mysql_paired::emit_paired(script, source.as_deref())?
                    .unwrap_or(result),
            )
        },
    );
}

/// The SQLite backend, told of the file's first top-level constant as the CLI does.
#[test]
fn sqlite_matches_the_oracle() {
    compare(
        "sqlite",
        |sql| get(sql, "sqlite"),
        |script, record| {
            let constant = lookup(record, "constant").and_then(|value| opt(value, s));
            Ok(pietto_sql::sql::sqlite::emit_sqlite_sql(
                script,
                constant.as_deref(),
            ))
        },
    );
}
