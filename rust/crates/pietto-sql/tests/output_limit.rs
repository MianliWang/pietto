//! The single-file output limit over the oracle ScriptIRs of `tests/fixtures/ir.jsonl`: an
//! emission whose artifacts hold exactly the limit is unchanged, and one byte less refuses the
//! whole file at the relation that passes the limit.

use pietto_ir::ir::model::{FileRelationsIR, ScriptIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, lookup, parse};
use pietto_sql::sql::model::SqlResult;
use pietto_sql::sql::mysql::{emit_mysql_sql, emit_mysql_sql_within};
use pietto_sql::sql::postgres::{OUTPUT_LIMIT_BYTES, emit_postgres_file_within, emit_postgres_sql};
use pietto_sql::sql::sqlite::{emit_sqlite_sql, emit_sqlite_sql_within};

fn scripts() -> Vec<ScriptIR> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir.jsonl");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(parse)
        .filter(|record| lookup(record, "sql").is_some())
        .map(|record| dec_ScriptIR(get(&record, "ir")))
        .collect()
}

/// Every file of `scripts` with two artifacts or more under `emit`, checked at each boundary.
fn check(
    label: &str,
    backend: &str,
    emit: impl Fn(&ScriptIR) -> Option<SqlResult>,
    within: impl Fn(&ScriptIR, usize) -> SqlResult,
) {
    let mut files = 0;
    for script in scripts() {
        let Some(whole) = emit(&script) else { continue };
        if whole.artifacts.len() < 2 || !whole.diagnostics.is_empty() {
            continue;
        }
        files += 1;
        let sizes: Vec<usize> = whole.artifacts.iter().map(|a| a.sql.len()).collect();
        let total: usize = sizes.iter().sum();
        assert_eq!(within(&script, total), whole, "{label}: at the limit");
        // One byte under the bytes of the first `k + 1` artifacts: artifact `k` passes it.
        let mut before = 0;
        for (k, size) in sizes.iter().enumerate() {
            let refused = within(&script, before + size - 1);
            assert!(refused.artifacts.is_empty(), "{label}: no partial SQL");
            let [diagnostic] = refused.diagnostics.as_slice() else {
                panic!("{label}: one diagnostic, not {:?}", refused.diagnostics);
            };
            assert_eq!(diagnostic.code, "PIE-B1000");
            assert_eq!(
                diagnostic.message.as_str().expect("UTF-8"),
                format!(
                    "{backend} SQL emission refuses RelationIR: {}. Emitted SQL exceeds the 64 MiB output limit; split the file so that it emits less SQL",
                    whole.artifacts[k].name
                )
            );
            before += size;
        }
    }
    assert!(files >= 1, "{label}: no file with two artifacts");
}

#[test]
fn artifacts_past_the_output_limit_refuse_the_whole_file() {
    assert_eq!(OUTPUT_LIMIT_BYTES, 64 << 20);
    check(
        "postgres",
        "PostgreSQL",
        |script| Some(emit_postgres_sql(script)),
        |script, limit| emit_postgres_file_within(script, &FileRelationsIR::default(), limit),
    );
    check(
        "mysql",
        "MySQL",
        |script| emit_mysql_sql(script, false).ok(),
        |script, limit| emit_mysql_sql_within(script, false, limit).unwrap(),
    );
    check(
        "sqlite",
        "SQLite",
        |script| Some(emit_sqlite_sql(script, None)),
        |script, limit| emit_sqlite_sql_within(script, None, limit),
    );
}
