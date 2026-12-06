//! Differential test: PostgreSQL `render_expression_sql` of every relation expression slot in
//! the oracle IR dump (`tools/irsql/ir_dump.py`), byte for byte. The dump is `IRSQL_DUMP`, or
//! else the subset `tests/fixtures/ir.jsonl` (`tools/l2tests/pick_subsets.py`).

use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, RelationIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, int, lookup, parse, s_ref};
use pietto_sql::sql::expressions::render_expression_sql;
use pietto_sql::sql::render::SqlErrorKind;

pub fn dump_path() -> std::path::PathBuf {
    std::env::var_os("IRSQL_DUMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir.jsonl")
        })
}

fn slot<'a>(relation: &'a RelationIR, name: &str, index: usize) -> &'a ExpressionIR {
    match name {
        "projection" => &relation.projections[index].expression,
        "filter" => &relation.filter.as_ref().unwrap().expression,
        "order" => &relation.order_by[index].expression,
        "group" => &relation.group_keys[index],
        "having" => &relation.result_predicate.as_ref().unwrap().expression,
        "qualify" => &relation.qualify.as_ref().unwrap().expression,
        _ => panic!("unknown slot {name}"),
    }
}

#[test]
fn expressions_match_the_oracle() {
    let path = dump_path();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut matched, mut blocked, mut total) = (0, 0, 0);
    let mut mismatches = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let record = parse(line);
        let Some(exprs) = lookup(&record, "exprs") else {
            continue;
        };
        let script = dec_ScriptIR(get(&record, "ir"));
        let id = s_ref(get(&record, "id")).to_owned();
        let pyvalue::json::Value::Array(entries) = exprs else {
            panic!()
        };
        for entry in entries {
            let pyvalue::json::Value::Array(parts) = entry else {
                panic!()
            };
            let DefinitionIR::RelationIR(relation) = &script.definitions[int(&parts[0]) as usize]
            else {
                panic!()
            };
            let expression = slot(relation, s_ref(&parts[1]), int(&parts[2]) as usize);
            let expected = match lookup(&parts[3], "ok") {
                Some(sql) => Ok(s_ref(sql).to_owned()),
                None => Err(s_ref(get(&parts[3], "err")).to_owned()),
            };
            total += 1;
            let actual = std::panic::catch_unwind(|| render_expression_sql(expression));
            let Ok(actual) = actual else {
                blocked += 1;
                continue;
            };
            let actual = actual.map_err(|error| {
                let class = match error.kind {
                    SqlErrorKind::TypeError => "TypeError",
                    SqlErrorKind::ValueError => "ValueError",
                    SqlErrorKind::IdentifierTooLongError => "IdentifierTooLongError",
                    SqlErrorKind::MySqlRenderError => "MySqlRenderError",
                    SqlErrorKind::SqliteRenderError => "SqliteRenderError",
                };
                format!("{class}: {}", error.message)
            });
            if actual == expected {
                matched += 1;
            } else {
                mismatches.push(format!(
                    "{id} {:?}\n  oracle: {expected:?}\n  rust:   {actual:?}",
                    &parts[1..3]
                ));
            }
        }
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "expressions: {matched} matched, {blocked} blocked (panicked on an unported dependency), {total} total"
    );
    for mismatch in mismatches.iter().take(20) {
        eprintln!("{mismatch}");
    }
    assert!(mismatches.is_empty(), "{} mismatches", mismatches.len());
    assert!(total > 0 && blocked == 0, "{blocked} of {total} blocked");
}
