//! The single-file output limit over the oracle ScriptIRs of `tests/fixtures/ir.jsonl`: an
//! emission whose artifacts hold exactly the limit is unchanged, and one byte less refuses the
//! whole file at the relation that passes the limit. Then the limits of the servers, as the
//! text of a statement has them, and the places at which MySQL confuses its bound values.

use pietto_ir::ir::model::{FileRelationsIR, ScriptIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, lookup, parse};
use pietto_sql::sql::model::SqlResult;
use pietto_sql::sql::mysql::{emit_mysql_sql, emit_mysql_sql_within};
use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_hint};
use pietto_sql::sql::postgres::{OUTPUT_LIMIT_BYTES, emit_postgres_file_within, emit_postgres_sql};
use pietto_sql::sql::render::{SqlErrorKind, SqlResultOf, expression, statement, value_error};
use pietto_sql::sql::server_limits::{
    self, Cuts, Excess, MAX_NESTING, MAX_NODES, MAX_PARSED, MAX_WINDOWS, MERGED, Size, excess,
    filter_tests, joins_many, joins_no_tests, keep_apart, keeps_doubles, outgrows_jit,
    parsed_again, size, stores_tests, value_spaces,
};
use pietto_sql::sql::sqlite::{emit_sqlite_file_within, emit_sqlite_sql};
use pietto_sql::sql::sqlite_parser::{MAX_TABLE_READS, parser_depth, table_reads};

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
        let sizes: Vec<usize> = whole.artifacts.iter().map(|a| a.sql.len()).collect();
        let total: usize = sizes.iter().sum();
        if whole.diagnostics.is_empty() {
            assert_eq!(within(&script, total), whole, "{label}: at the limit");
        }
        if sizes.len() < 2 || !whole.diagnostics.is_empty() {
            continue;
        }
        files += 1;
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
        |script, limit| emit_sqlite_file_within(script, &FileRelationsIR::default(), None, limit),
    );
}

/// The writing of a relation ends at the value that passes the limit, before the others fill memory.
#[test]
fn the_values_of_a_relation_stop_at_the_output_limit() {
    let half = "x".repeat(OUTPUT_LIMIT_BYTES / 2);
    for (values, passes, most) in [(2, true, 2), (9, false, 3)] {
        let mut written = 0;
        let sql = statement(0, OUTPUT_LIMIT_BYTES, || {
            for _ in 0..values {
                written += 1;
                expression(|| value_error(""), || Ok(half.clone()))?;
            }
            Ok(String::new())
        });
        let kind = sql.err().map(|error| error.kind);
        assert_eq!(kind, (!passes).then_some(SqlErrorKind::OutputLimit));
        assert_eq!(written, most);
    }
}

/// So does the writing of an expression at an operand that passes it with those that wait to be
/// joined, in that expression and in each one around it. None of them counts for the next one.
#[test]
fn the_operands_of_an_expression_stop_at_the_output_limit() {
    fn nested(operands: usize, written: &mut usize) -> SqlResultOf<String> {
        let refusal = || value_error("");
        expression(refusal, || {
            *written += 1;
            let left = expression(refusal, || Ok("x".repeat(OUTPUT_LIMIT_BYTES / 3)))?;
            if operands > 1 {
                nested(operands - 1, written)?;
            }
            Ok(left)
        })
    }
    for (operands, passes, most) in [(3, true, 3), (9, false, 4), (3, true, 3)] {
        let mut written = 0;
        assert_eq!(nested(operands, &mut written).is_ok(), passes);
        assert_eq!(written, most);
    }
}

/// `steps` CTEs `t1`, `t2`, ..., each `step` over the one before it (`@`), then `last` over the
/// last one; `t0` selects a stored column.
fn chain(steps: usize, step: &str, last: &str) -> String {
    let mut ctes = vec![r#""t0" AS (SELECT "a" AS "v" FROM "items")"#.to_owned()];
    for n in 1..=steps {
        let before = format!(r#""t{}""#, n - 1);
        ctes.push(format!(r#""t{n}" AS ({})"#, step.replace('@', &before)));
    }
    let last = last.replace('@', &format!(r#""t{steps}""#));
    format!("WITH {} {last}", ctes.join(", "))
}

/// The cuts of a statement of which no CTE is a JOIN of its reader.
fn cuts(sql: &[u8], mysql: bool, binary: bool, stores: impl Fn(usize, bool) -> bool) -> Cuts {
    server_limits::cuts(sql, mysql, binary, stores, |_| false)
}

/// The lines of `table` but those that start with `--`, each some numbers and then SQL.
fn cases<const N: usize>(table: &str) -> impl Iterator<Item = ([u64; N], &str)> {
    let lines = table.trim().lines().filter(|line| !line.starts_with("--"));
    lines.map(|line| {
        let mut parts = line.splitn(N + 1, ' ');
        let numbers = std::array::from_fn(|_| parts.next().unwrap().parse().unwrap());
        (numbers, parts.next().unwrap())
    })
}

/// One statement for each rule of the count: its nodes on PostgreSQL and on MySQL, then its
/// SELECTs inside one another, the most windows of one SELECT, and its SELECTs with those of a
/// CTE once for each read. `step | last` is four CTEs of `step` and then `last`.
///
/// A step that adds the value before to itself leaves 16 reads and 15 operators of it where the
/// server merges the steps, and 2 and 1 in the last step otherwise; longer chains of each form
/// grew, or did not, on PostgreSQL 18.6 and MySQL 8.4.12.
const RULES: &str = r#"
-- merging: a step that reads the value before twice, four times, then SELECT "v" FROM @
31 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" FROM @
31 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ WHERE "w" > 0 | SELECT "v" FROM @
31 31 10 0 10 SELECT "d"."v" + "d"."v" AS "v" FROM (SELECT "v" FROM @) AS "d" | SELECT "v" FROM @
31 31 6 0 46 SELECT "b"."v" + "b"."v" AS "v" FROM "s"."items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" | SELECT "v" FROM @
5 5 6 0 6 SELECT "v" + 1 AS "v" FROM @ | SELECT "v" FROM @
3 3 6 0 6 SELECT DISTINCT "v" + "v" AS "v" FROM @ | SELECT "v" FROM @
3 3 6 0 6 SELECT "v" + "v" AS "v" FROM @ GROUP BY "v" | SELECT "v" FROM @
4 4 6 0 6 SELECT MAX("v" + "v") AS "v" FROM @ | SELECT "v" FROM @
4 4 6 0 6 SELECT max("v" + "v") AS "v" FROM @ | SELECT "v" FROM @
4 4 6 0 6 SELECT STRING_AGG("v" || "v", ',') AS "v" FROM @ | SELECT "v" FROM @
4 4 6 0 6 SELECT PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY "v" + "v") AS "v" FROM @ | SELECT "v" FROM @
3 3 6 0 6 SELECT "v" + "v" AS "v" FROM @ LIMIT 5 | SELECT "v" FROM @
3 3 6 1 6 SELECT "v" + "v" AS "v", RANK() OVER (ORDER BY "w") AS "r" FROM @ | SELECT "v" FROM @
3 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ ORDER BY "w" | SELECT "v" FROM @
31 3 6 0 10 (SELECT "a" AS "v" FROM "items") UNION ALL (SELECT "v" + "v" FROM @) | SELECT "v" FROM @
31 3 6 0 10 (SELECT "v" + "v" AS "v" FROM @) UNION ALL (SELECT "a" FROM "items") | SELECT "v" FROM @
3 3 6 0 10 (SELECT "v" + "v" AS "v" FROM @) UNION (SELECT "a" FROM "items") | SELECT "v" FROM @
3 3 6 0 10 ((SELECT "v" + "v" AS "v" FROM @) UNION ALL (SELECT "a" FROM "items")) ORDER BY 1 | SELECT "v" FROM @
3 31 6 0 6 (SELECT "v" + "v" AS "v" FROM @) ORDER BY 1 | SELECT "v" FROM @
3 3 6 0 6 (SELECT "v" + "v" AS "v" FROM @) LIMIT 5 | SELECT "v" FROM @
3 31 6 0 182 SELECT "a"."v" + "b"."v" AS "v" FROM @ AS "a" CROSS JOIN @ AS "b" | SELECT "v" FROM @
1546 5 6 0 10 SELECT (SELECT 1) + "v" + "v" AS "v" FROM @ | SELECT "v" FROM @
1516 1 10 0 10 SELECT EXISTS (SELECT 1 FROM @ AS "b" WHERE "b"."v") AS "v" FROM "items" | SELECT "v" FROM @
201 3 10 0 62 SELECT "a" AS "v" FROM "items" WHERE EXISTS (SELECT 1 FROM @) OR EXISTS (SELECT 1 FROM @) | SELECT "v" FROM @
161 3 7 0 11 (SELECT "v" + "v" AS "v" FROM @) UNION ALL (SELECT "a" FROM "items") | SELECT EXISTS (SELECT 1 FROM @ AS "b") AS "x" FROM "items"
-- filters: the same steps, then a filter on the value
32 32 6 0 6 SELECT DISTINCT "v" + "v" AS "v" FROM @ | SELECT 1 AS "one" FROM @ WHERE "v" > 0
32 32 6 0 6 SELECT "v" + "v" AS "v" FROM @ GROUP BY "v" | SELECT 1 AS "one" FROM @ WHERE "v" > 0
62 62 6 0 10 (SELECT "v" + "v" AS "v" FROM @) UNION (SELECT "a" FROM "items") | SELECT 1 AS "one" FROM @ WHERE "v" > 0
62 62 6 0 10 (SELECT "v" + "v" AS "v" FROM @) UNION ALL (SELECT "a" FROM "items") | SELECT 1 AS "one" FROM @ WHERE "v" > 0
3 62 6 0 10 (SELECT "v" + "v" AS "v" FROM @) EXCEPT (SELECT "a" FROM "items") | SELECT 1 AS "one" FROM @ WHERE "v" > 0
3 3 6 0 10 (SELECT "v" + "v" AS "v" FROM @) UNION (SELECT "a" FROM "items") ORDER BY 1 LIMIT 5 | SELECT 1 AS "one" FROM @ WHERE "v" > 0
32 32 6 1 6 SELECT "v" + "v" AS "v", RANK() OVER (PARTITION BY "w", "v" + "v" ORDER BY "w") AS "r" FROM @ | SELECT 1 AS "one" FROM @ WHERE "v" > 0
3 3 6 1 6 SELECT "v" + "v" AS "v", RANK() OVER (PARTITION BY "w" ORDER BY "v") AS "r" FROM @ | SELECT 1 AS "one" FROM @ WHERE "v" > 0
4 4 6 2 6 SELECT "v" + "v" AS "v", RANK() OVER (PARTITION BY "v" + "v") AS "r", RANK() OVER (ORDER BY "w") AS "s" FROM @ | SELECT 1 AS "one" FROM @ WHERE "v" > 0
32 32 6 2 6 SELECT "v" + "v" AS "v", RANK() OVER "x" AS "r" FROM @ WINDOW "w" AS (PARTITION BY "v" + "v"), "x" AS ("w" ORDER BY "w") | SELECT 1 AS "one" FROM @ WHERE "v" > 0
3 3 6 1 6 SELECT "v" + "v" AS "v", RANK() OVER "w" AS "r" FROM @ WINDOW "w" AS (ORDER BY "w") | SELECT 1 AS "one" FROM @ WHERE "v" > 0
4 4 6 0 6 SELECT MAX("v" + "v") AS "v" FROM @ | SELECT 1 AS "one" FROM @ WHERE "v" > 0
4 4 6 0 6 SELECT ANY_VALUE("v" + "v") AS "v" FROM @ GROUP BY "v" + 0 | SELECT 1 AS "one" FROM @ WHERE "v" > 0
3 3 6 0 6 SELECT "v" + "v" AS "v" FROM @ LIMIT 5 | SELECT 1 AS "one" FROM @ WHERE "v" > 0
4 32 6 0 182 SELECT "a"."v" + "b"."v" AS "v" FROM @ AS "a" JOIN @ AS "b" ON TRUE | SELECT 1 AS "one" FROM @ WHERE "v" > 0
33 33 6 0 16 SELECT "v" + "v" AS "v" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" JOIN @ AS "b" ON "a"."id" = "b"."v"
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" JOIN @ AS "b" ON "b"."v" > 0
64 33 6 0 6 SELECT DISTINCT "v" + "v" AS "v" FROM @ | SELECT 1 AS "one" FROM @ WHERE "v" BETWEEN 0 AND 9
3 3 6 0 21 SELECT DISTINCT "v" + "v" AS "v" FROM @ | SELECT 1 AS "one" FROM @ AS "a" JOIN @ AS "b" ON TRUE WHERE "a"."v" > 0
33 33 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "id" AS "id" FROM @ GROUP BY "id", "v" + 1
31 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "id" AS "id" FROM @ ORDER BY "v"
31 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" ASC
60 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" COLLATE "C"
31 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" DESC NULLS LAST
31 31 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" ASC NULLS FIRST
60 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" IS NULL, "v"
60 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" IS NULL DESC, "v" DESC
60 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" IN (1, 2)
90 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" BETWEEN 0 AND 9
-- outer joins: a filter on the nullable side goes past the join only where it, an inner join or a
-- subquery is strict there
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" > 0
64 33 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" BETWEEN 0 AND 9
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NOT NULL
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE("b"."v", 0) > 1
33 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NULLIF("b"."v", 0) > 1
4 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN "b"."v" > 0 THEN 1 ELSE 0 END) = 1
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NOT DISTINCT FROM 1)
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (1 IS DISTINCT FROM "b"."v")
32 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" <=> 1)
32 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (1 <=> "b"."v")
35 35 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL AND "b"."id" > 0
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM @ AS "b" RIGHT JOIN "items" AS "a" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" FULL JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM @ AS "b" FULL JOIN "items" AS "a" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" INNER JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL
32 32 6 0 26 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN "x" AS "c" ON TRUE JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL
62 62 6 0 20 (SELECT "v" + "v" AS "v", "id" FROM @) UNION (SELECT "a", "id" FROM "items") | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" > 0
34 34 7 0 18 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM ((SELECT "a" AS "v" FROM "items") UNION ALL (SELECT "b"."v" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id")) AS "u" WHERE "u"."v" > 0
33 33 7 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL) AS "j" WHERE "j"."k" > 0
32 32 7 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."id" > 0) AS "j" WHERE "j"."v" IS NULL
3 3 7 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL) AS "j" WHERE "j"."k" IS NULL
32 32 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT "b"."id" AS "id" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL GROUP BY "b"."id" HAVING "b"."id" > 0
33 33 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NOT ("b"."v" IS NULL)
33 33 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NOT "b"."v" IS NULL
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) = FALSE
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CAST(FALSE AS pg_catalog.bool) = ("b"."v" IS NULL))
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) <> TRUE
36 36 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (NOT (("b"."v" IS NULL) OR ("b"."id" IS NULL)))
34 34 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NOT (("b"."v" IS NULL) IN (TRUE))
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL = FALSE
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE FALSE = "b"."v" IS NULL
4 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NOT (COALESCE("b"."v", 0) > 1)
33 33 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NOT ("b"."v" IS NOT DISTINCT FROM 1)
32 32 6 0 26 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" INNER JOIN "items" AS "c" ON "c"."id" = "b"."id" WHERE "b"."v" IS NULL
32 32 6 0 26 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" JOIN "items" AS "c" ON "c"."id" = "b"."id" WHERE "b"."v" IS NULL
3 3 6 0 26 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" LEFT JOIN "items" AS "c" ON "c"."id" = "b"."id" WHERE "b"."v" IS NULL
32 32 6 0 26 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" INNER JOIN "items" AS "c" ON "c"."id" IS NOT DISTINCT FROM "b"."id" WHERE "b"."v" IS NULL
136 34 6 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND EXISTS (SELECT 1 FROM "items" AS "c" WHERE "c"."id" = "b"."id")
236 34 6 0 18 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND EXISTS (SELECT 1 FROM "items" AS "c" WHERE EXISTS (SELECT 1 FROM "items" AS "d" WHERE "d"."id" = "b"."id"))
107 5 6 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND (NOT EXISTS (SELECT 1 FROM "items" AS "c" WHERE "c"."id" = "b"."id"))
109 6 6 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND "a"."id" NOT IN (SELECT "c"."id" FROM "items" AS "c" WHERE "c"."k" = "b"."id")
136 34 6 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND EXISTS (SELECT 1 FROM "items" AS "c" WHERE "c"."id" IS NOT DISTINCT FROM "b"."id")
138 6 6 0 17 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND (CASE WHEN EXISTS (SELECT 1 FROM "items" AS "c" WHERE "c"."id" = "b"."id") THEN 1 ELSE 0 END) = 1
106 4 6 0 28 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND EXISTS (SELECT 1 FROM "items" AS "c" LEFT JOIN (SELECT "a" AS "x" FROM "items") AS "d" ON TRUE WHERE "d"."x" > 0)
106 4 6 0 28 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND EXISTS (SELECT 1 FROM "items" AS "c" LEFT JOIN (SELECT "a" AS "x" FROM "items") AS "d" ON TRUE WHERE "x" > 0)
32 32 8 0 28 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "j"."v" AS "v" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id") AS "j" INNER JOIN "items" AS "c" ON "c"."id" = "j"."k") AS "i" WHERE "i"."v" IS NULL
103 32 8 0 19 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "j"."v" AS "v" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id") AS "j" WHERE EXISTS (SELECT 1 FROM "items" AS "c" WHERE "c"."id" = "j"."k")) AS "i" WHERE "i"."v" IS NULL
34 34 7 0 27 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL) AS "j" INNER JOIN "items" AS "c" ON "c"."id" = "j"."k"
103 34 7 0 18 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM (SELECT "b"."v" AS "v", "b"."id" AS "k" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL) AS "j" WHERE EXISTS (SELECT 1 FROM "items" AS "c" WHERE "c"."id" = "j"."k")
90 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT DISTINCT ("v" BETWEEN 0 AND 9) AS "x", "v" AS "y" FROM @
-- PostgreSQL folds constants before it looks, so a filter on the nullable side is lax there only in a test
-- of NULL that only AND and OR take, a COALESCE with a later argument that is not NULL, a CASE that tests
-- columns of that side against literals and an OR with such a test of NULL as an operand
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) IN (FALSE)
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) NOT IN (TRUE)
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) IN (FALSE, FALSE)
5 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" IS NULL) AND ("a"."id" > 0)
5 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" IS NULL AND "a"."id" > 0
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (("b"."v" IS NULL))
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" + 1) IS NULL
33 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NULLIF("b"."v", NULL) > 1
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE("b"."v", NULL) > 1
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE("b"."v", CAST(NULL AS bigint)) > 1
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE("b"."v") > 1
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE(NULL, "b"."v") > 1
3 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE("b"."v", CAST(NULL AS bigint), 0) > 1
4 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE("b"."v", "a"."id") > 1
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN TRUE THEN "b"."v" ELSE 0 END) > 1
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN FALSE THEN 0 ELSE "b"."v" END) > 1
34 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN (1 = 1) THEN "b"."v" ELSE 0 END) > 1
33 3 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE CASE WHEN TRUE THEN ("b"."v" > 1) ELSE TRUE END
35 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("a"."id" > 0) THEN "b"."v" ELSE 0 END) > 1
35 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" > $1) THEN "b"."v" ELSE 0 END) > 1
36 6 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" + 1 > 0) THEN "b"."v" ELSE 0 END) > 1
35 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."f" IS TRUE) THEN "b"."v" ELSE 0 END) > 1
69 9 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE CASE WHEN TRUE THEN "b"."v" > 1 ELSE "a"."id" > 0 OR "b"."v" IS NULL OR FALSE END
35 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" = NULL) THEN 0 ELSE "b"."v" END) > 1
34 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE "b"."id" WHEN 1 THEN "b"."v" ELSE 0 END) > 1
35 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" > 0) THEN "b"."v" WHEN TRUE THEN 0 END) > 1
38 8 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" > 0) AND ("b"."id" < 9) THEN "b"."v" ELSE 0 END) > 1
36 6 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN (CASE WHEN TRUE THEN "b"."id" END > 0) THEN "b"."v" ELSE 0 END) > 1
6 6 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" > 0) THEN "b"."v" ELSE "b"."v" END) > 1
4 4 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN "b"."f" THEN "b"."v" ELSE 0 END) > 1
5 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("v" > 0) THEN "v" ELSE 0 END) = 1
5 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."v" IS NULL) THEN 0 ELSE "b"."v" END) > 1
5 5 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."v" IS NOT NULL) THEN "b"."v" ELSE 0 END) > 1
7 7 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" > 0) THEN 1 WHEN ("b"."v" < 5) THEN "b"."v" ELSE 0 END) > 1
13 13 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" = 1) THEN 1 WHEN ("b"."id" <> 2) THEN 2 WHEN ("b"."id" != 3) THEN 3 WHEN ("b"."id" <= 4) THEN 4 WHEN ("b"."id" >= 5) THEN "b"."v" ELSE 0 END) > 1
6 6 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (CASE WHEN ("b"."id" > 0) THEN CASE WHEN TRUE THEN "b"."v" END ELSE 0 END) > 1
5 65 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR ("b"."v" IS NULL)
5 65 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "v" IS NULL OR "v" > 1
5 65 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR (("b"."v" IS NULL))
8 68 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR (("b"."id" > 0) OR ("b"."v" IS NULL))
6 6 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE COALESCE(("b"."v" > 1) OR ("b"."v" IS NULL), FALSE)
33 33 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR FALSE
35 35 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR ("a"."id" > 2)
35 35 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR ("a"."id" IS NULL)
66 66 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR (COALESCE("b"."v", 0) > 5)
8 68 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (("b"."v" > 1) OR ("b"."v" IS NULL)) AND ("a"."id" > 0)
68 68 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (("b"."v" > 1) OR ("b"."v" IS NULL)) AND ("b"."id" > 0)
68 68 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) OR ("b"."v" IS NULL) AND ("b"."id" > 0)
68 68 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE "b"."v" > 1 OR "b"."v" IS NULL AND "b"."id" > 0
35 35 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."f" IS TRUE) OR ("b"."v" > 1)
68 68 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE ("b"."v" > 1) AND ("b"."v" IS NULL) OR ("b"."id" > 0)
66 66 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE (("b"."v" > 1) OR ("b"."v" IS NULL)) = TRUE
66 66 6 0 16 SELECT DISTINCT "v" + "v" AS "v", "id" FROM @ | SELECT 1 AS "one" FROM "items" AS "a" LEFT JOIN @ AS "b" ON "a"."id" = "b"."id" WHERE NOT (("b"."v" > 1) OR ("b"."v" IS NULL))
-- copies that the parser makes: PostgreSQL of the operand of BETWEEN and IN, MySQL of the first argument of NULLIF
61 13 6 0 6 SELECT (CASE WHEN "v" BETWEEN 0 AND 9 THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
91 17 6 0 6 SELECT (CASE WHEN "v" NOT BETWEEN 0 AND 9 THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
121 17 6 0 6 SELECT (CASE WHEN "v" COLLATE "C" BETWEEN 'a' AND 'k' THEN 'x' ELSE 'y' END) AS "v" FROM @ | SELECT "v" FROM @
76 17 6 0 6 SELECT (CASE WHEN "v" IN ("a", "b") THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
61 13 6 0 6 SELECT (CASE WHEN "v" NOT IN ("a", 1, 2) THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
13 13 6 0 6 SELECT (CASE WHEN "v" IN (1, CAST(2 AS int8) COLLATE "C") THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
13 13 6 0 6 SELECT (CASE WHEN "v" IN ("a") THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
413 4 6 0 10 SELECT (CASE WHEN "v" IN (SELECT "a" FROM "items") THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
413 4 6 0 10 SELECT (CASE WHEN "v" IN (SELECT "a" FROM "x", "y") THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
91 17 6 0 6 SELECT (CASE WHEN COALESCE("v", 0) BETWEEN 0 AND 9 THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
91 17 6 0 6 SELECT (CASE WHEN abs("v") IN ("a", 1) THEN 1 ELSE 2 END) AS "v" FROM @ | SELECT "v" FROM @
136 21 6 0 6 SELECT CASE WHEN "a" > 0 THEN "v" ELSE 0 END BETWEEN 0 AND 9 AS "v" FROM @ | SELECT "v" FROM @
13 13 6 0 6 SELECT (position("v" IN 'abc') > 0) AS "v" FROM @ | SELECT "v" FROM @
5 31 6 0 6 SELECT NULLIF("v", 1) AS "v" FROM @ | SELECT "v" FROM @
5 5 6 0 6 SELECT NULLIF(1, "v") AS "v" FROM @ | SELECT "v" FROM @
9 46 6 0 6 SELECT CAST(CAST(NULLIF(CAST("v" AS CHAR), "w") AS CHAR) AS DATE) AS "v" FROM @ | SELECT "v" FROM @
-- a CTE read more than once, which only a read in a FROM clause after its body is
31 63 6 0 21 SELECT "v" + "v" AS "v" FROM @ | SELECT "a"."v" + "a"."v" AS "v" FROM @ AS "a" JOIN @ AS "b" ON TRUE
63 63 6 0 16 SELECT "v" + "v" AS "v" FROM @ | SELECT "a"."v" + "a"."v" AS "v" FROM @ AS "a" JOIN "s"."t4" AS "b" ON TRUE
63 63 6 0 16 SELECT "v" + "v" AS "v" FROM @ | SELECT "a"."v" + "a"."v" AS "v" FROM @ AS "a" JOIN "t4"."x" AS "b" ON TRUE
66 66 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" + "v" + CAST(EXTRACT(YEAR FROM "t4") AS bigint) AS "v" FROM @
68 68 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" + "v" + length(substring("w" FROM "t4" FOR 2)) AS "v" FROM @
63 63 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" + "v" AS "v" FROM @ WHERE "w" IS DISTINCT FROM "t4"
103 63 6 0 7 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" + "v" AS "v" FROM @ WHERE "w" IN (SELECT "a" FROM ROWS FROM (f("t4")))
63 63 6 1 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" + "v" AS "v", NTH_VALUE("w", 2) FROM FIRST OVER () AS "n" FROM @
-- whole statements
7 15 3 0 3 WITH "a" AS MATERIALIZED (SELECT "v" + "v" AS "v" FROM "t"), "b" AS (SELECT "v" + "v" AS "v" FROM "a") SELECT "v" + "v" AS "v" FROM "b"
15 15 3 0 3 WITH "items" AS (SELECT "v" + "v" AS "v" FROM "items"), "b" AS (SELECT "v" + "v" AS "v" FROM "items") SELECT "v" + "v" AS "v" FROM "b"
18 7 4 0 17 WITH "t" AS (SELECT "v" + "v" AS "v" FROM "s"), "u" AS (SELECT "v" + "v" AS "v" FROM "t"), "x" AS (SELECT "v" AS "a", "v" AS "b", "v" AS "c" FROM "u") SELECT 1 FROM "x" AS "p" JOIN "x" AS "q" ON TRUE
18 18 4 0 4 WITH "t" AS (SELECT "v" + "v" AS "v" FROM "s"), "u" AS (SELECT "v" + "v" AS "v" FROM "t"), "d" AS (SELECT DISTINCT "v" AS "a", "v" AS "b", "v" AS "c" FROM "u") SELECT "a" FROM "d"
18 18 4 0 4 WITH "t" AS (SELECT "v" + "v" AS "v" FROM "s"), "u" AS (SELECT "v" + "v" AS "v" FROM "t"), "m" AS (SELECT MAX("v") AS "a", MIN("v") AS "b", SUM("v") AS "c" FROM "u") SELECT "a" FROM "m"
18 18 4 0 5 WITH "t" AS (SELECT "v" + "v" AS "v" FROM "s"), "u" AS (SELECT "v" + "v" AS "v" FROM "t"), "w" AS ((SELECT "v" AS "a", "v" AS "b", "v" AS "c" FROM "u") UNION (SELECT 1, 2, 3)) SELECT "a" FROM "w"
4 4 3 0 14 WITH "d" AS (SELECT DISTINCT "v" + "v" AS "v", "id" FROM "s"), "e" AS (SELECT "id" FROM "s") SELECT 1 AS "one" FROM (SELECT "b"."id" AS "k" FROM "d" AS "c" LEFT JOIN "e" AS "b" ON "c"."id" = "b"."id" WHERE "c"."v" > 0) AS "j" WHERE "j"."k" > 0
10 10 4 0 27 WITH "d1" AS (SELECT DISTINCT "v" + "v" AS "v", "id" FROM "t"), "d2" AS (SELECT DISTINCT "v" + "v" AS "v", "id" FROM "d1"), "e1" AS (SELECT DISTINCT "v" + "v" AS "v", "id" FROM "t"), "e2" AS (SELECT DISTINCT "v" + "v" AS "v", "id" FROM "e1") SELECT 1 AS "one" FROM (SELECT "b"."v" AS "v" FROM "items" AS "a" LEFT JOIN "d2" AS "b" ON "a"."id" = "b"."id" UNION ALL SELECT "c"."v" AS "v" FROM "items" AS "a" RIGHT JOIN "e2" AS "c" ON "a"."id" = "c"."id" WHERE "a"."id" IS NULL) AS "f" WHERE "f"."v" IS NULL
5 5 1 0 1 SELECT "a b" || 'it''s "x" + (' || E'\\' || "c""(" FROM t
5 5 1 0 1 SELECT "a b" || 'it''s "x" + (' || E'\'' || "c""(" FROM t
4 4 1 0 1 SELECT CASE WHEN "a" IS NOT NULL THEN "a" ELSE 1.5 END FROM t
3 3 1 0 1 SELECT CAST("a" AS pg_catalog.int8) IS NOT DISTINCT FROM "b" FROM t
2 2 1 0 1 SELECT "a" NOT IN (1, 2, 3) FROM t
5 5 1 0 1 SELECT "a" NOT LIKE 'x%' AND NOT "b" FROM t
2 2 1 0 1 SELECT "a" DIV 2 FROM t
103 3 2 0 2 SELECT EXISTS (SELECT 1 FROM "u" WHERE "u"."a" = "t"."a") FROM t
103 3 2 0 2 SELECT COALESCE((SELECT "b" FROM "u"), "a") FROM t
105 5 2 0 2 SELECT ((SELECT "b" FROM "u") + ("a" + "a")) FROM t
2 2 1 2 1 SELECT RANK() OVER (ORDER BY "a"), RANK() OVER (ORDER BY "a") FROM t
2 2 1 2 1 SELECT RANK() OVER w, SUM("a") OVER w FROM t WINDOW w AS (ORDER BY "a"), x AS (w)
1 1 1 2 1 SELECT RANK() OVER (w) FROM t WINDOW w AS (ORDER BY "a")
2 2 1 1 1 SELECT RANK() OVER "w" + 1 FROM t WINDOW "w" AS ()
2 2 1 2 1 SELECT RANK() OVER w FROM t WINDOW w AS (ORDER BY (CAST("a" AS DOUBLE)) ASC), x AS (ORDER BY CAST("b" AS CHAR))
2 2 2 1 2 SELECT RANK() OVER (ORDER BY "r") FROM (SELECT RANK() OVER (ORDER BY "a") AS "r" FROM t) AS "d"
2 2 1 1 1 SELECT 1 FROM t ORDER BY RANK() OVER (ORDER BY "a")
157 31 7 0 7 SELECT "v" + "v" AS "v" FROM @ | SELECT EXISTS (SELECT 1 FROM @ AS "q") AS "x", "q"."v" + "q"."v" AS "y" FROM "items"
12 12 3 0 5 WITH "u" AS (((SELECT "a" AS "v" FROM "x") UNION ALL (SELECT "a" FROM "y")) UNION ALL (SELECT "a" FROM "z")), "w" AS (SELECT "v" + "v" AS "v" FROM "u") SELECT 1 AS "one" FROM "w" WHERE "w"."v" > 0
-- nesting: SELECTs inside one another, as MySQL counts them for its error 1473
1 1 6 0 16 SELECT "v" FROM @ | SELECT "v" FROM "items" JOIN @ ON TRUE
1 1 6 0 7 SELECT "v" FROM @ | (SELECT "v" FROM @) UNION ALL (SELECT "a" FROM "items")
1 1 6 0 8 SELECT "v" FROM @ | ((SELECT "v" FROM @) EXCEPT (SELECT "a" FROM "items")) UNION (SELECT "a" FROM "items")
1 1 7 0 7 SELECT "v" FROM @ | SELECT "v" FROM (SELECT "v" FROM @) AS "d"
105 1 7 0 7 SELECT "v" FROM @ | SELECT "a" FROM "items" WHERE EXISTS (SELECT 1 FROM @)
108 3 7 0 7 SELECT "v" FROM @ | SELECT "a" FROM "items" WHERE "a" IN (SELECT "v" FROM @)
106 1 7 0 7 SELECT "v" FROM @ | SELECT (SELECT "v" FROM @) AS "x" FROM "items"
12 3 2 0 2 SELECT COALESCE("a", (SELECT 'text')) FROM "items"
1 1 7 0 17 SELECT "v" FROM @ | SELECT "a" FROM "items" JOIN LATERAL (SELECT "v" FROM @) AS "d" ON TRUE
1 1 8 0 8 SELECT "v" FROM @ | SELECT "v" FROM (WITH "z" AS (SELECT "v" FROM @) SELECT "v" FROM "z") AS "d"
1 1 1 0 1 SELECT "a" FROM "items"
-- copies: MySQL has its own SELECTs for each read of a CTE, and a JOIN counts as ten
1 1 6 0 47 (SELECT "v" FROM @) UNION ALL (SELECT "v" FROM @) | SELECT "v" FROM @
1 1 6 0 182 SELECT "a"."v" FROM @ AS "a" JOIN @ AS "b" ON TRUE | SELECT "v" FROM @
"#;

#[test]
fn each_rule_counts_what_the_server_makes_of_the_statement() {
    for (expected, row) in cases::<5>(RULES) {
        let sql = match row.split_once(" | ") {
            Some((step, last)) => chain(4, step, last),
            None => row.to_owned(),
        };
        let [postgres, mysql] = [false, true].map(|mysql| size(sql.as_bytes(), mysql));
        let found = [
            postgres.nodes,
            mysql.nodes,
            mysql.nesting as u64,
            mysql.windows as u64,
            mysql.copies,
        ];
        assert_eq!(found, expected, "{row}");
        let rest = |size: Size| (size.nesting, size.windows, size.copies);
        assert_eq!(rest(postgres), rest(mysql), "{row}");
    }
}

/// MySQL parses a CTE again for each read of it but the first, with the reads of its body. 8.4.13
/// answers the statements of the first six rows, and each with one read more with error 4169.
#[test]
fn each_read_of_a_cte_but_the_first_parses_it_again() {
    let read = |name: &str, times: usize| {
        vec![format!("SELECT `x` FROM `{name}`"); times].join(" UNION ALL ")
    };
    let leaf = "WITH `a` AS (SELECT 1 AS `x`)";
    for (again, sql) in [
        (1024, format!("{leaf} {}", read("a", 1025))),
        (
            1024,
            format!("{leaf}, `b` AS ({}) {}", read("a", 1), read("b", 513)),
        ),
        (
            1022,
            format!(
                "{leaf}, `b` AS ({}), `c` AS ({}) {}",
                read("a", 1),
                read("b", 2),
                read("c", 205)
            ),
        ),
        (
            1023,
            format!(
                "{leaf} {}",
                vec!["SELECT 1 FROM `a` AS `r` INNER JOIN `a` AS `s` ON TRUE"; 512]
                    .join(" UNION ALL ")
            ),
        ),
        // A recursive one reads itself each time.
        (
            1024,
            format!(
                "WITH RECURSIVE `a` AS (SELECT 1 AS `x` UNION DISTINCT SELECT `x` + 1 FROM `a` WHERE `x` < 3), `b` AS ({}) {}",
                read("a", 1),
                read("b", 342)
            ),
        ),
        // The statement that counts the rows of a data rule.
        (
            1024,
            format!(
                "SELECT COUNT(*) AS `violations`\nFROM (\n{leaf}\n{}\n) AS `d`",
                read("a", 1025)
            ),
        ),
        // A table of the name of a CTE is none, and a statement without a WITH reads none.
        (0, format!("{leaf} SELECT 1 FROM `a`, `s`.`a`")),
        (0, read("a", 3)),
    ] {
        assert_eq!(parsed_again(sql.as_bytes()), again, "{}", &sql[..60]);
    }
}

/// PostgreSQL compiles every expression of a statement, each once where it computes it.
#[test]
fn the_total_is_of_all_expressions() {
    for (nodes, total, sql) in [
        // 40 more for each SELECT that PostgreSQL computes apart from its reader.
        (
            3,
            54,
            r#"SELECT sum("a" + 1) AS "x", sum("a" * 2) AS "y" FROM "items""#,
        ),
        // A step that the reader takes in, but for the item that it does not read.
        (
            2,
            4,
            r#"WITH "s" AS (SELECT "a" + 1 AS "v", "a" * 2 AS "w" FROM "items" WHERE "a" > 0) SELECT "v" FROM "s""#,
        ),
        // One that it stores, and 20 more for the JOIN, which carries one column.
        (
            3,
            27,
            r#"WITH "s" AS (SELECT "a" + 1 AS "v" FROM "items") SELECT "x"."v" FROM "s" AS "x" JOIN "s" AS "y" ON "x"."v" = "y"."v""#,
        ),
        (
            3,
            50,
            r#"WITH "s" AS (SELECT max("a" + 1) AS "v" FROM "items") SELECT "v" + 1 AS "w", "v" FROM "s""#,
        ),
        (
            2,
            4,
            r#"(SELECT "a" + 1 AS "v" FROM "items") UNION ALL (SELECT "a" + 2 AS "v" FROM "items")"#,
        ),
        // Its operands compute the column, and each read of it reads the result, but a filter goes
        // into each operand.
        (
            5,
            7,
            r#"WITH "s" AS ((SELECT "a" + 1 AS "v" FROM "items") UNION ALL (SELECT "a" + 2 AS "v" FROM "items")) SELECT "v" + "v" AS "w" FROM "s""#,
        ),
        (
            6,
            11,
            r#"WITH "s" AS ((SELECT "a" + 1 AS "v" FROM "items") UNION ALL (SELECT "a" + 2 AS "v" FROM "items")) SELECT "v" FROM "s" WHERE "v" > 3"#,
        ),
        // 13 more for each column of a DISTINCT and each key.
        (2, 69, r#"SELECT DISTINCT "a", "b" + 1 AS "v" FROM "items""#),
        (
            2,
            76,
            r#"SELECT "a", "b", count(*) AS "n" FROM "items" GROUP BY "a", "b""#,
        ),
        // A JOIN and an EXISTS of a filter carry each column of a table that the reader reads, once,
        // as half a node, and not the one that it leaves out. An EXISTS among the items carries none.
        (
            3,
            30,
            r#"WITH "s" AS (SELECT "x"."a" AS "a", "x"."b" AS "b", "y"."c" AS "c" FROM "items" AS "x" JOIN "other" AS "y" ON "x"."a" = "y"."a") SELECT "a" + "b" AS "v", "a" * 2 + 1 AS "w" FROM "s""#,
        ),
        (
            103,
            48,
            r#"SELECT "x"."a", "x"."b", "x"."c" FROM "items" AS "x" WHERE EXISTS (SELECT 1 FROM "other" AS "y" WHERE "y"."a" = "x"."a")"#,
        ),
        (
            103,
            45,
            r#"SELECT "x"."a", "x"."b", EXISTS (SELECT 1 FROM "other" AS "y" WHERE "y"."a" = "x"."a") AS "c" FROM "items" AS "x""#,
        ),
        // A column of a relation computed apart is one for the JOINs above it, however many it reads.
        (
            7,
            99,
            r#"WITH "s" AS (SELECT DISTINCT "a", "b" + "c" + "d" + "e" AS "v" FROM "items") SELECT "x"."v" FROM "s" AS "x" JOIN "other" AS "y" ON "x"."a" = "y"."a""#,
        ),
        // What is in a subquery counts once for each copy of it, with 40 more, and not the nodes
        // that stand for its plan.
        (
            102,
            42,
            r#"SELECT (SELECT "a" + 1 AS "v" FROM "items") AS "x" FROM "items""#,
        ),
        (
            205,
            85,
            r#"WITH "s" AS (SELECT (SELECT "a" + 1 AS "v" FROM "items") AS "x" FROM "items") SELECT "x" + "x" AS "y" FROM "s""#,
        ),
        (
            12,
            2,
            r#"SELECT "a" + CAST((SELECT 'text') AS pg_catalog.int8) AS "x" FROM "items""#,
        ),
        // A filter with one in each operand.
        (
            208,
            178,
            r#"WITH "s" AS ((SELECT "a" FROM "items") UNION ALL (SELECT "b" FROM "items")) SELECT 1 AS "x" FROM "s" WHERE "a" > (SELECT max("c") AS "m" FROM "other")"#,
        ),
        // A window: 40 for its function, 40 for the SELECT and one for each column that it hands
        // on, a key that is no item among them.
        (
            3,
            87,
            r#"SELECT "a", row_number() OVER (PARTITION BY "a" ORDER BY "b" DESC NULLS LAST) AS "w" FROM "items""#,
        ),
        // Two functions of one window, then of two: it hands its columns on once.
        (
            3,
            138,
            r#"SELECT "a", min("b") OVER (PARTITION BY "a") AS "v", max("b") OVER (PARTITION BY "a") AS "w" FROM "items""#,
        ),
        (
            3,
            143,
            r#"SELECT "a", min("b") OVER (PARTITION BY "a") AS "v", max("b") OVER (ORDER BY "b") AS "w" FROM "items""#,
        ),
        (
            2,
            137,
            r#"SELECT min("b") OVER "p" AS "v", max("b") OVER "p" AS "w" FROM "items" WINDOW "p" AS (PARTITION BY "a")"#,
        ),
    ] {
        let size = size(sql.as_bytes(), false);
        assert_eq!((size.nodes, size.total), (nodes, total), "{sql}");
    }
}

/// The routes' limit for JIT, 1,350 of the total, holds for what no expression shows as well: larger
/// statements of each of these forms compiled for 2 to 16 s on PostgreSQL 18.7.
#[test]
fn a_statement_outgrows_jit_by_all_that_postgres_compiles() {
    let list = |item: &dyn Fn(usize) -> String, count: usize| {
        (0..count).map(item).collect::<Vec<_>>().join(", ")
    };
    let columns = |count| list(&|at| format!(r#""c{at}""#), count);
    // Three nodes each, and four of the aggregate.
    let sums = |count| {
        let sums = list(&|_| r#"sum("a" + 1)"#.to_owned(), count);
        format!(r#"SELECT {sums} FROM "items""#)
    };
    // Each window hands on ten columns and the windows themselves.
    let windows = |count| {
        let windows = list(
            &|at| {
                let (key, order) = (at % 10, at / 10);
                format!(r#"row_number() OVER (PARTITION BY "c{key}" ORDER BY "c{order}")"#)
            },
            count,
        );
        format!(r#"SELECT {}, {windows} FROM "items""#, columns(10))
    };
    let joins = |items: &str, count| {
        let joins: String = (0..count)
            .map(|at| format!(r#" JOIN "d" AS "d{at}" ON "t"."a" = "d{at}"."a""#))
            .collect();
        format!(r#"SELECT {items} FROM "items" AS "t"{joins}"#)
    };
    let subqueries = |items: &str, count| {
        let exists = vec![r#"EXISTS (SELECT 1 FROM "d" WHERE "d"."a" = "t"."a")"#; count];
        format!(
            r#"SELECT {items} FROM "items" AS "t" WHERE {}"#,
            exists.join(" OR ")
        )
    };
    let distinct = |count| format!(r#"SELECT DISTINCT {} FROM "items""#, columns(count));
    let groups = |count| {
        let keys = columns(count);
        format!(r#"SELECT {keys}, count(*) FROM "items" GROUP BY {keys}"#)
    };
    let set = |operator: &str, count| {
        let columns = columns(count);
        format!(r#"SELECT {columns} FROM "items" {operator} SELECT {columns} FROM "others""#)
    };
    let wide = columns(300);
    for (held, past) in [
        (sums(187), sums(188)),
        (set("UNION", 60), set("UNION", 100)),
        (set("INTERSECT", 60), set("INTERSECT", 100)),
        (set("EXCEPT ALL", 60), set("EXCEPT ALL", 100)),
        (set("UNION ALL", 100), set("UNION", 100)),
        (windows(18), windows(19)),
        (joins("count(*)", 56), joins("count(*)", 57)),
        (subqueries("1", 30), subqueries("1", 31)),
        (distinct(93), distinct(94)),
        (groups(86), groups(87)),
        (joins(&wide, 6), joins(&wide, 7)),
        (subqueries(&wide, 5), subqueries(&wide, 6)),
    ] {
        assert!(!outgrows_jit(held.as_bytes()), "{held}");
        assert!(outgrows_jit(past.as_bytes()), "{past}");
    }
}

/// Looking again at each parenthesis inside another, or at each operand that PostgreSQL copies,
/// would take minutes here.
#[test]
fn the_count_is_linear_in_the_statement() {
    let (open, close) = ("(".repeat(100_000), ")".repeat(100_000));
    let sql = format!("SELECT {open}a + 1{close} FROM t");
    assert_eq!(size(sql.as_bytes(), false).nodes, 1);
    let between = format!(
        "SELECT {open}\"a\"{} FROM t",
        " BETWEEN 0 AND 1)".repeat(100_000)
    );
    assert_eq!(size(between.as_bytes(), false).nodes, u64::MAX);
    // A CASE in the arm of each one before, a COALESCE in each and ORs in parentheses, which
    // PostgreSQL keeps at the outer join.
    let kept = format!(
        r#"WITH "b" AS (SELECT 1 AS "a") SELECT 1 FROM "t" LEFT JOIN "b" ON TRUE WHERE {}1{} > 0 AND {}"b"."a"{} > 0 AND {open}"b"."a" IS NULL{}"#,
        r#"CASE WHEN "b"."a" > 0 THEN "#.repeat(100_000),
        " END".repeat(100_000),
        "COALESCE(".repeat(100_000),
        ", 0)".repeat(100_000),
        r#" OR "b"."a" > 0)"#.repeat(100_000),
    );
    assert_eq!(size(kept.as_bytes(), false).nodes, 500_005);
}

#[test]
fn each_limit_holds_at_its_number() {
    let step = r#"SELECT "v" FROM @"#;
    let sum = |nodes: u64| format!("SELECT {}a FROM t", r#""a" + "#.repeat(nodes as usize / 2));
    // t0, the steps and the last SELECT.
    let nested = |selects| chain(selects - 2, step, step);
    let ranks = |n| {
        format!(
            "SELECT {} FROM t",
            vec!["RANK() OVER (ORDER BY a)"; n].join(", ")
        )
    };
    let all = |name, times| vec![format!("SELECT `v` FROM `{name}`"); times].join(" UNION ALL ");
    let read = |arms, times| format!("WITH `a` AS ({}) {}", all("t", arms), all("a", times));
    let again = MAX_PARSED as usize + 1;
    for (held, past, limit) in [
        (sum(MAX_NODES), sum(MAX_NODES + 2), Excess::Nodes),
        (
            nested(MAX_NESTING),
            nested(MAX_NESTING + 1),
            Excess::Nesting,
        ),
        (ranks(MAX_WINDOWS), ranks(MAX_WINDOWS + 1), Excess::Windows),
        (read(29, 1_000), read(30, 1_000), Excess::Copies),
        (read(1, again), read(1, again + 1), Excess::Reads),
    ] {
        assert_eq!(excess(held.as_bytes(), true), None, "{limit:?}");
        assert_eq!(excess(past.as_bytes(), true), Some(limit));
        // Only the nodes count on PostgreSQL.
        let postgres = (limit == Excess::Nodes).then_some(limit);
        assert_eq!(excess(past.as_bytes(), false), postgres, "{limit:?}");
    }
}

/// The relations that a server must keep apart so that it merges at most `MERGED` nodes: as late as
/// the bound allows, none within it, and none where that changes nothing. PostgreSQL stores one only
/// where a filter reads its long value, which the server would move below. `n` steps that add the
/// value before to itself merge 2^(n+1) - 1 nodes.
#[test]
fn a_relation_is_kept_apart_where_the_merged_text_passes_the_bound() {
    let (sum, read) = (
        r#"SELECT "v" + "v" AS "v", "id", "n", "a" FROM @"#,
        r#"SELECT "v" FROM @"#,
    );
    let table = r#"SELECT "a" AS "v", "id", "n", "a" FROM "items""#;
    let chain = |steps, step: &str, last: &str| {
        chain(steps, step, last).replacen(r#"SELECT "a" AS "v" FROM "items""#, table, 1)
    };
    let own = |nodes: u64| format!(r#""a"{}"#, r#" + "a""#.repeat(nodes as usize / 2));
    let wide = format!(r#"WITH "t0" AS (SELECT {} AS "v" FROM "items")"#, own(701));
    let two = |step: &str| {
        chain(8, sum, step).replacen(
            "WITH ",
            &format!(r#"WITH "w" AS (SELECT {} AS "v" FROM "items"), "#, own(501)),
            1,
        )
    };
    let filtered = r#"SELECT "id" FROM @ WHERE "v" > 0"#;
    // What PostgreSQL reads again for each row of "u", but where it makes a semi JOIN of it.
    let any =
        r#"EXISTS (SELECT 1 FROM @ AS "c" WHERE ("c"."id" = "u"."id") AND ("c"."v" > "u"."n"))"#;
    let per_row = format!(r#"SELECT {any} FROM "u""#);
    let either = format!(r#"SELECT "u"."id" FROM "u" WHERE ({any}) OR ("u"."id" < 10)"#);
    let semi = format!(r#"SELECT "u"."id" FROM "u" WHERE ({any}) AND ("u"."id" < 10)"#);
    let last = |body: &str| format!(r#"SELECT "u"."id" FROM "u" WHERE {body} IS NULL"#);
    let least = r#"(SELECT "c"."v" FROM @ AS "c" WHERE "c"."id" = "u"."id" LIMIT 1)"#;
    let whole =
        |test: &str| format!(r#"SELECT EXISTS (SELECT 1 FROM @ AS "c" WHERE {test}) FROM "u""#);
    // A filter of the chain that also reads another relation has 614 nodes over eight steps.
    let either_below = format!(
        r#"{} WHERE ("id" IN (SELECT "a" FROM "vip")) OR ("v" > 5)"#,
        sum.replace('@', r#""t8""#)
    );
    let filtered_below = chain(8, sum, &per_row.replace('@', r#""t9""#)).replacen(
        ") SELECT EXISTS",
        &format!(r#"), "t9" AS ({either_below}) SELECT EXISTS"#),
        1,
    );
    // An index of another collation than the one that the test names picks none.
    let named = r#"("c"."id" = COALESCE("u"."id", 'x' COLLATE "C")) AND ("c"."v" > "u"."n")"#;
    let named = chain(9, sum, &whole(named));
    let all = |_: usize, _: bool| true;
    assert_eq!(cuts(named.as_bytes(), false, true, all).apart, [8]);
    assert_eq!(cuts(named.as_bytes(), false, false, all).stored, [9]);
    // An index serves a column that nothing computes, below relations that a filter goes below.
    let stores = |first: &str, test: &str| {
        let sql = chain(
            9,
            sum,
            &whole(&format!(r#"({test}) AND ("c"."v" > "u"."n")"#)),
        );
        let sql = (sql.replacen(table, first, 1))
            .replace(r#""id", "n", "a" FROM"#, r#""id", "n", "a", "b" FROM"#);
        cuts(sql.as_bytes(), false, true, all).stored == [9]
    };
    for (first, stored) in [
        (r#"SELECT "a" AS "v", "id" FROM "items""#, false),
        (
            r#"SELECT "a" AS "v", CAST("id" AS pg_catalog.text) AS "id" FROM "items""#,
            true,
        ),
        (
            r#"SELECT "a" AS "v", max("id") AS "id" FROM "items" GROUP BY "a""#,
            true,
        ),
        (
            r#"SELECT max("a") AS "v", "id" FROM "items" GROUP BY "id""#,
            false,
        ),
        (r#"SELECT DISTINCT "a" AS "v", "id" FROM "items""#, false),
        (
            r#"SELECT "a" AS "v", "id" FROM "items" ORDER BY "id" LIMIT 9"#,
            true,
        ),
        (
            r#"SELECT row_number() OVER (ORDER BY "id") AS "v", "id" FROM "items""#,
            true,
        ),
        (
            r#"SELECT row_number() OVER (PARTITION BY "id") AS "v", "id" FROM "items""#,
            false,
        ),
        // A filter goes into each operand, and an index of each must have the column.
        (
            r#"(SELECT "a" AS "v", "id" FROM "items") UNION ALL (SELECT "a", "id" FROM "more")"#,
            false,
        ),
        (
            r#"(SELECT "a" AS "v", "id" FROM "items") UNION (SELECT "a", "id" FROM "more")"#,
            false,
        ),
        (
            r#"(SELECT "a" AS "v", "id" FROM "items") UNION ALL (SELECT "a", max("id") FROM "more" GROUP BY "a")"#,
            true,
        ),
        (
            r#"(SELECT "a" AS "v", "id" FROM "items") EXCEPT (SELECT "a", "id" FROM "more")"#,
            true,
        ),
    ] {
        let test = r#""c"."id" = "u"."id""#;
        assert_eq!(stores(first, test), stored, "{first}");
    }
    // No index serves an OR over the columns of two tables, nor a test of NULL at the nullable side of
    // an outer join, which stays above it.
    let sides = |join: &str| {
        format!(
            r#"SELECT "i"."a" AS "v", "i"."id" AS "id", "i"."n" AS "n", "m"."id" AS "a", "m"."b" AS "b" FROM "items" AS "i" {join} "more" AS "m" ON ("m"."id" = "i"."a")"#
        )
    };
    for (test, inner, left) in [
        (r#"KEY OR ("c"."n" IS NULL)"#, false, false),
        (r#"KEY OR ("c"."b" IS NULL)"#, true, true),
        (r#"KEY OR ("c"."a" = "u"."n")"#, true, true),
        (r#"("c"."a" = "u"."id") OR ("c"."b" IS NULL)"#, false, true),
        (r#"("c"."a" = "u"."id") OR ("c"."b" = 5)"#, false, false),
        (
            r#"(KEY AND ("c"."b" = 5)) OR (("c"."n" = 5) AND ("c"."b" IS NULL))"#,
            false,
            false,
        ),
        (
            r#"(KEY AND ("c"."n" > 5)) OR (("c"."n" > 5) AND ("c"."b" = 5))"#,
            true,
            true,
        ),
        (r#""u"."id" IN ("c"."id", "c"."n")"#, false, false),
        (r#""u"."id" IN ("c"."id", "c"."b")"#, true, true),
        (r#"KEY AND ("c"."b" IS NULL)"#, false, false),
    ] {
        let test = test.replace("KEY", r#"("c"."id" = "u"."id")"#);
        for (join, stored) in [("INNER JOIN", inner), ("LEFT JOIN", left)] {
            assert_eq!(stores(&sides(join), &test), stored, "{join}: {test}");
        }
    }
    // The tests by which an index can pick rows for each row of "u".
    let (x, y) = (r#""c"."id""#, r#""u"."id""#);
    let text = r#"CAST('x' AS pg_catalog.text) COLLATE "C""#;
    let few = r#"(SELECT "e"."a" FROM "few" AS "e")"#;
    // `add_months` of a Timestamp.
    let late = "(CAST($1 AS pg_catalog.timestamp) + make_interval(months => CASE WHEN CAST($2 AS \
        pg_catalog.int8) > 9 THEN CAST('out of range: ' || CAST($1 AS pg_catalog.text) AS \
        pg_catalog.int4) ELSE CAST($2 AS pg_catalog.int4) END))";
    let (n, s) = (r#""c"."n""#, r#""s"."id""#);
    let joined = |test: &str| format!(r#"EXISTS (SELECT 1 FROM "w" AS "s" WHERE {test})"#);
    // For each row of "s", which the subquery around it reads whole.
    let twice = r#"EXISTS (SELECT 1 FROM "w" AS "s" WHERE (EXISTS (SELECT 1 FROM @ AS "c"
        WHERE ("c"."id" = "s"."id") AND ("c"."v" > "u"."n"))) OR ("s"."a" > "u"."n"))"#;
    let picks = [
        (format!("{x} IN ({y}, 5)"), true),
        (format!("{y} IN ({x}, \"c\".\"n\")"), true),
        (format!("{y} IN ({x}, \"c\".\"v\")"), false),
        (format!("{y} IN ({x}, 5)"), false),
        (format!("{x} NOT IN ({y}, 5)"), false),
        (format!("{x} BETWEEN {y} AND ({y} + 5)"), true),
        (format!("{x} NOT BETWEEN {y} AND ({y} + 5)"), false),
        (format!("{y} BETWEEN {x} AND \"c\".\"n\""), false),
        // The name of a collation is no column of the chain.
        (format!("{x} IN ({y}, {text})"), true),
        (format!("{x} = COALESCE({y}, {text})"), true),
        (format!("{x} BETWEEN {y} AND {y} COLLATE \"C\""), true),
        // Nor are those of a relation that only the other side reads.
        (format!("{x} = {few}"), true),
        (format!("{x} IN ({y}, {few})"), true),
        (
            format!("{x} = (SELECT \"c\".\"n\" FROM \"few\" AS \"e\")"),
            false,
        ),
        // Constants alone pick the same rows for each row of "u".
        (format!("{x} IN (1, {few})"), false),
        (format!("{x} IN ({text}, 5)"), false),
        (format!("{x} = {text}"), false),
        (format!("{x} = CAST('x' AS pg_catalog.text)"), false),
        (format!("CAST($1 AS pg_catalog.text) = {x}"), false),
        (
            format!("{x} = CAST(CAST($1 AS pg_catalog.int8) AS pg_catalog.text)"),
            false,
        ),
        (
            format!(
                "{x} = (CASE WHEN (CAST($1 AS pg_catalog.int8) > 1) THEN {text} ELSE NULL END)"
            ),
            false,
        ),
        (format!("{x} = CAST('2020-01-01' AS date)"), true),
        // A Text further in, as in the message of a failure, is not the value.
        (
            format!("{x} = CAST(length({text}) AS pg_catalog.int8)"),
            true,
        ),
        (
            format!(
                "{x} = (CASE WHEN ({text} = {text}) THEN CAST(5 AS pg_catalog.int8) ELSE NULL END)"
            ),
            true,
        ),
        (
            format!("{x} = date_trunc({text}, CAST($1 AS pg_catalog.timestamp))"),
            true,
        ),
        (format!("{x} = {late}"), true),
        (format!("{late} = {x}"), true),
        (format!("({x} = {late}) OR ({x} = {late})"), true),
        (format!("({x} = {late}) OR ({x} = {text})"), false),
        (format!("5 IN ({x}, \"c\".\"n\")"), false),
        (format!("{x} BETWEEN 1 AND 5"), false),
        (format!("{x} BETWEEN {y} AND {text}"), false),
        (format!("{x} BETWEEN 1 AND {y}"), false),
        (format!("({x} > {y}) AND ({x} < 5)"), false),
        (format!("({x} > {y}) AND ({x} < ({y} + 5))"), true),
        (
            format!("({y} >= {x}) AND (({y} <= {x}) AND (\"c\".\"n\" > 3))"),
            true,
        ),
        (format!("({x} > {y}) AND ({y} < {x})"), false),
        (format!("({x} > {y}) AND (\"c\".\"n\" < {y})"), false),
        (format!("({x} < {y}) OR ({x} > ({y} + 5))"), false),
        (format!("NOT (({x} > {y}) AND ({x} < ({y} + 5)))"), false),
        (
            format!("(({x} > {y}) AND ({x} < ({y} + 5))) OR (({x} < {y}) AND ({x} > ({y} - 5)))"),
            true,
        ),
        // An index picks the rows of an OR only where it picks those of each operand.
        (format!("({x} IN ({y}, 5)) OR ({n} > {y})"), false),
        (format!("({n} > {y}) OR ({x} IN ({y}, 5))"), false),
        (format!("({x} IN ({y}, 5)) OR {n}"), false),
        (
            format!("({x} IN ({y}, 5)) OR (({x} IN ({y}, 6)) OR ({x} > {y}))"),
            false,
        ),
        (
            format!("(({x} IN ({y}, 5)) OR ({x} IN ({y}, 6))) OR ({x} IN ({y}, 7))"),
            true,
        ),
        (
            format!("({n} > 3) AND (({x} IN ({y}, 5)) OR (({n} < 5) AND ({x} IN ({y}, 6))))"),
            true,
        ),
        (
            format!("({x} IN ({y}, 5)) AND (({n} > {y}) OR ({n} < 5))"),
            true,
        ),
        // So it does by an equality, and by none that something else than AND and OR takes.
        (format!("({x} = {y}) OR ({n} > {y})"), false),
        (format!("({n} > {y}) OR ({x} = {y})"), false),
        (format!("({x} = {y}) OR ({n} = 5)"), true),
        (format!("({x} = {y}) OR ({n} IN ({y}, 5))"), true),
        (format!("NOT ({x} = {y})"), false),
        (format!("COALESCE(({x} = {y}), FALSE)"), false),
        (format!("COALESCE({x} = {y}, FALSE)"), false),
        (format!("({x} = {y}) = TRUE"), false),
        // A test of NULL counts beside another one only.
        (format!("{x} IS NULL"), false),
        (format!("({x} = {y}) OR ({n} IS NULL)"), true),
        (
            format!("(({n} IS NULL) AND ({n} > {y})) OR ({x} = {y})"),
            true,
        ),
        (
            format!("(({n} IS NULL) OR ({x} = {y})) OR ({x} IS NULL)"),
            true,
        ),
        (format!("({x} IS NULL) OR ({n} IS NULL)"), false),
        (format!("({x} = {y}) OR ({n} IS NOT NULL)"), false),
        (
            format!("({x} = {y}) OR ({n} IS NULL) OR ({n} > {y})"),
            false,
        ),
        (format!(r#"({x} = {y}) OR ("c"."v" IS NULL)"#), false),
    ];
    let other = format!(r#"EXISTS (SELECT 1 FROM @ AS "c" WHERE NOT ({x} = {y}))"#);
    // Another relation in a read of the chain. An index of PostgreSQL has the key of a semi JOIN only
    // where it is equal to a value from around both. MySQL finds the rows by the key of the relation
    // below the step that is read, which it stores only where no such key joins it.
    let joins = [
        (format!(r#"({s} = {x}) AND ("s"."a" = {y})"#), false, false),
        (format!("({s} = {x}) AND ({s} = {y})"), true, false),
        (format!("({y} = {s}) AND ({x} = {s})"), true, false),
        (format!("({s} = {x}) AND ({s} IN ({y}, 5))"), false, true),
        (format!("({s} = ({x} + 1)) AND ({s} = {y})"), false, false),
        (format!("({s} < {x}) AND ({s} = {y})"), false, false),
        (format!(r#"({s} = "c"."v") AND ({s} = {y})"#), false, false),
        (format!("{s} = {x}"), false, true),
        (format!("{x} = ({s} + 1)"), false, true),
        (
            format!(r#"({x} = {s}) AND ("c"."v" = "s"."n")"#),
            false,
            false,
        ),
        (format!("({s} = {x}) OR ({s} = {y})"), false, false),
    ]
    .map(|(test, picked, keyed)| (joined(&test), picked, keyed))
    .into_iter()
    .chain([
        (
            format!("NOT {}", joined(&format!("({s} = {x}) AND ({s} = {y})"))),
            false,
            false,
        ),
        (
            format!("({}) OR ({x} > {y})", joined(&format!("{s} = {y}"))),
            false,
            false,
        ),
        (
            format!("({}) OR ({x} > {y})", joined(&format!("{s} = {x}"))),
            false,
            false,
        ),
        (
            format!(r#"{x} IN (SELECT "s"."id" FROM "w" AS "s")"#),
            false,
            true,
        ),
        (
            format!(r#"{x} NOT IN (SELECT "s"."id" FROM "w" AS "s")"#),
            false,
            false,
        ),
    ])
    .map(|(test, picked, keyed)| {
        (
            whole(&format!(r#"({test}) AND ("c"."v" > "u"."n")"#)),
            picked,
            keyed,
        )
    });
    // The chain in the inner one of two subqueries that the server joins, by the tests of both.
    let inside = |outer: &str, not: &str, test: &str, hot: &str| {
        format!(
            r#"EXISTS (SELECT 1 FROM "w" AS "s" WHERE ({outer}) AND {not}EXISTS (SELECT 1 FROM @ AS "c" WHERE ({test}) AND ("c"."v" > {hot})))"#
        )
    };
    let inner = [
        (format!("{s} > {y}"), "", format!("{x} = {y}"), true),
        (format!("{s} > {y}"), "", format!("{x} = 5"), true),
        (format!("{s} > {y}"), "", format!("{x} = {s}"), false),
        (format!("{s} = {y}"), "", format!("{x} = {s}"), true),
        (format!("{s} = {y}"), "NOT ", format!("{x} = {s}"), true),
        (format!("{s} = {y}"), "", format!("{x} > {s}"), false),
        (format!(r#""s"."a" = {y}"#), "", format!("{x} = {s}"), false),
        (format!("{s} IN ({y}, 5)"), "", format!("{x} = {s}"), false),
    ]
    .map(|(outer, not, test, picked)| {
        let keyed = test.ends_with(&format!("= {s}")) && !outer.contains(" = ");
        let read = inside(&outer, not, &test, r#""u"."n""#);
        (format!(r#"SELECT {read} FROM "u""#), picked, keyed)
    });
    // PostgreSQL joins the outer one in a WHERE too, and then runs an inner one that reads both that
    // one and what is around it for each pair of their rows, so its own tests count.
    let filter = |read: &str| format!(r#"SELECT "u"."id" FROM "u" WHERE {read}"#);
    let pairs = [
        (r#""s"."a" = "u"."id""#, "", r#""u"."n""#, true),
        (r#""s"."id" > "u"."id""#, "NOT ", r#""u"."n""#, true),
        (r#""s"."id" > "u"."id""#, "", r#""s"."n""#, false),
    ]
    .map(|(outer, not, hot, picked)| {
        let read = inside(outer, not, &format!("{x} = {s}"), hot);
        (filter(&read), picked, not.is_empty())
    });
    // The left operand of an IN counts as read by it.
    let operand = |left: &str| {
        filter(&format!(
            r#"EXISTS (SELECT 1 FROM "w" AS "s" WHERE ({s} > {y}) AND ({left} IN (SELECT {x} FROM @ AS "c" WHERE ({n} = "s"."n") AND ("c"."v" > "s"."n"))))"#
        ))
    };
    let operands = [(operand(y), true, true), (operand(s), false, true)];
    let three = |test: &str, hot: &str| {
        filter(&format!(
            r#"EXISTS (SELECT 1 FROM "w" AS "s" WHERE ({s} > {y}) AND EXISTS (SELECT 1 FROM "w" AS "z" WHERE ("z"."id" = {s}) AND EXISTS (SELECT 1 FROM @ AS "c" WHERE ({x} = {test}) AND ("c"."v" > {hot}))))"#
        ))
    };
    let three = [
        (three(r#""z"."id""#, r#""u"."n""#), true, true),
        (three(s, r#""u"."n""#), true, true),
        (three(s, r#""z"."n""#), true, true),
        (three(r#""z"."id""#, r#""z"."n""#), true, true),
    ];
    let hit = |steps, test: &str| {
        let filter = r#"FROM "t8" WHERE ("v" > 5) OR ("id" IN (SELECT "a" FROM "vip")))"#;
        chain(steps, sum, &whole(test)).replace(r#"FROM "t8")"#, filter)
    };
    let both = |read: &str| {
        let joined = inside(
            &format!("{s} > {y}"),
            "",
            &format!("{x} = {s}"),
            r#""u"."n""#,
        );
        format!(r#"SELECT {joined}, {read} FROM "u""#)
    };
    let picks = (picks.into_iter())
        .map(|(test, picked)| {
            (
                whole(&format!(r#"({test}) AND ("c"."v" > "u"."n")"#)),
                picked,
                false,
            )
        })
        .chain(joins)
        .chain(inner)
        .chain(pairs)
        .chain(operands)
        .chain(three);
    let picks = picks.map(|(read, picked, keyed)| {
        let sql = chain(9, sum, &read);
        let kept: Kept = match (picked, keyed) {
            (true, true) => [&[], &[8], &[8]],
            (true, false) => [&[], &[8], &[8, 9]],
            (false, true) => [&[9], &[8], &[8]],
            (false, false) => [&[9], &[8], &[8, 9]],
        };
        (sql, kept)
    });
    let picks: Vec<(String, Kept)> = picks.collect();
    let within = |read: &str, test: &str| {
        let read = format!(r#"{read} FROM @ AS "c" WHERE {test} AND ("c"."v" > 5))"#);
        format!(
            r#"SELECT EXISTS (SELECT 1 FROM "w" AS "s" WHERE ({s} = {y}) AND ({read})) FROM "u""#
        )
    };
    // The relations that PostgreSQL stores and keeps apart, and those that MySQL stores.
    type Kept = [&'static [usize]; 3];
    let cases: [(String, Kept); 50] = [
        (filtered_below, [&[], &[8], &[8]]),
        (chain(8, sum, read), [&[], &[], &[]]),
        (chain(9, sum, read), [&[], &[8], &[8]]),
        // The SELECT itself passes the bound.
        (chain(8, sum, sum), [&[], &[8], &[8]]),
        (chain(30, sum, read), [&[], &[8, 16, 24], &[8, 16, 24]]),
        // A filter below the steps counts with them.
        (
            chain(8, sum, r#"SELECT "id" FROM @ WHERE "v" + "v" > 0"#),
            [&[8], &[], &[8]],
        ),
        (
            chain(30, sum, filtered),
            [&[30], &[8, 16, 24], &[8, 16, 24]],
        ),
        (
            chain(30, sum, r#"SELECT "v" FROM @ WHERE "id" > 0"#),
            [&[], &[8, 16, 24], &[8, 16, 24]],
        ),
        // One read of a long value repeats nothing, and two of it do.
        (format!(r#"{wide} SELECT "v" FROM "t0""#), [&[], &[], &[]]),
        (
            format!(r#"{wide} SELECT "v" + "v" FROM "t0""#),
            [&[], &[], &[]],
        ),
        (
            format!(r#"{wide} SELECT "v" + "v" + "v" FROM "t0""#),
            [&[], &[0], &[0]],
        ),
        // Of two inputs, the one that leaves the reader smallest.
        (
            two(r#"SELECT "w"."v" + "b"."v" + "b"."v" FROM "w" JOIN @ AS "b" ON TRUE"#),
            [&[], &[9], &[9]],
        ),
        // PostgreSQL stores what it reads twice. MySQL takes a copy for each read.
        (
            chain(
                9,
                sum,
                r#"SELECT "a"."v" FROM @ AS "a" JOIN @ AS "b" ON TRUE"#,
            ),
            [&[], &[8], &[8]],
        ),
        (
            chain(
                9,
                sum,
                r#"SELECT "a"."v" FROM @ AS "a" JOIN @ AS "b" ON TRUE JOIN @ AS "c" ON TRUE"#,
            ),
            [&[], &[8], &[8]],
        ),
        // DISTINCT keeps each step apart.
        (
            chain(30, &sum.replacen("SELECT", "SELECT DISTINCT", 1), read),
            [&[], &[], &[]],
        ),
        // A read for each row scans all that is stored, so the filter goes below up to 5,000 nodes.
        (chain(20, sum, &last(least)), [&[], &[8, 16], &[8, 16, 20]]),
        (chain(11, sum, &per_row), [&[], &[8], &[8, 11]]),
        (chain(11, sum, &either), [&[], &[8], &[8, 11]]),
        (chain(12, sum, &per_row), [&[12], &[8], &[8, 12]]),
        // Without an equality of a column that nothing computes, each read takes all the rows.
        (
            chain(9, sum, &whole(r#""c"."v" = "u"."n""#)),
            [&[9], &[8], &[8, 9]],
        ),
        (
            chain(20, sum, &whole(r#""c"."id" > "u"."id""#)),
            [&[20], &[8, 16], &[8, 16, 20]],
        ),
        (
            chain(
                9,
                sum,
                &whole(r#""c"."id" = "c"."n" AND "c"."v" > "u"."n""#),
            ),
            [&[9], &[8], &[8, 9]],
        ),
        (
            chain(
                9,
                sum,
                &whole(r#"("c"."id" + 1) = "u"."n" AND "c"."v" > 0"#),
            ),
            [&[9], &[8], &[8, 9]],
        ),
        (
            chain(
                9,
                sum,
                &whole(r#"("u"."n" + 1) = "c"."id" AND "c"."v" > 0"#),
            ),
            [&[], &[8], &[8, 9]],
        ),
        (
            chain(9, sum, &whole(r#"("c"."v" > "u"."n") AND ("c"."id" = 5)"#)),
            [&[], &[8], &[8, 9]],
        ),
        // An OR that starts the filter.
        (
            chain(
                9,
                sum,
                &whole(r#"("c"."id" IN ("u"."id", 5)) OR ("c"."v" > "u"."n")"#),
            ),
            [&[9], &[8], &[8, 9]],
        ),
        (
            chain(
                9,
                sum,
                &whole(r#"("c"."id" = "u"."id") OR ("c"."v" > "u"."n")"#),
            ),
            [&[9], &[8], &[8, 9]],
        ),
        // An output picks no rows.
        (
            chain(
                9,
                sum,
                r#"SELECT (SELECT "c"."id" = "u"."id" FROM @ AS "c" WHERE "c"."v" > "u"."n" LIMIT 1)
                FROM "u""#,
            ),
            [&[9], &[8], &[8, 9]],
        ),
        (
            chain(9, sum, &format!(r#"SELECT {twice} FROM "u""#)),
            [&[], &[8], &[8, 9]],
        ),
        // The steps above a relation kept apart are not computed for each pair of rows.
        (
            chain(14, sum, &whole(&format!("NOT ({x} = {y})"))),
            [&[14], &[8], &[8, 14]],
        ),
        (
            chain(30, sum, &whole(&format!("({x} IN (1, 2)) AND ({n} > {y})"))),
            [&[30], &[8, 16, 24], &[8, 16, 24, 30]],
        ),
        // MySQL stores a step with a subquery for each row too, or one above it, but not where a key
        // picks its rows, since it fills all of a stored relation.
        (hit(9, &format!("{x} > {y}")), [&[8, 9], &[], &[8, 9]]),
        (hit(10, &format!("{x} > {y}")), [&[8, 10], &[], &[8, 10]]),
        (hit(9, &format!("{x} = {y}")), [&[], &[8], &[8]]),
        (hit(10, &format!("{x} = {y}")), [&[], &[8], &[8]]),
        // A subquery that reads nothing around it runs once, but for an IN that the server joins.
        (
            chain(9, sum, &within("EXISTS (SELECT 1", &format!("({n} > 1)"))),
            [&[9], &[8], &[8]],
        ),
        (
            chain(
                9,
                sum,
                &within(
                    &format!("({s} > 9) OR EXISTS (SELECT 1"),
                    &format!("({n} > 1)"),
                ),
            ),
            [&[9], &[8], &[8]],
        ),
        // It stays merged where an index picks its rows.
        (
            chain(
                9,
                sum,
                &within(
                    &format!("({s} > 9) OR EXISTS (SELECT 1"),
                    &format!("({n} = 1)"),
                ),
            ),
            [&[], &[8], &[8]],
        ),
        (
            chain(
                9,
                sum,
                &within(r#""s"."a" IN (SELECT "c"."id""#, &format!("({n} > 1)")),
            ),
            [&[9], &[8], &[8, 9]],
        ),
        // One that MySQL joins by a key at one read and finds by another at the other, or reads whole.
        (chain(9, sum, &both(any)), [&[], &[8], &[8]]),
        (chain(9, sum, &both(&other)), [&[], &[8], &[8, 9]]),
        // PostgreSQL stores by itself what the statement reads twice, and no index has its columns.
        (
            chain(
                9,
                sum,
                &format!(r#"SELECT {any}, {} FROM "u""#, any.replace('@', r#""t0""#)),
            ),
            [&[9], &[8], &[8, 9]],
        ),
        (
            chain(9, sum, &format!(r#"SELECT {other}, {other} FROM "u""#)),
            [&[], &[8], &[8, 9]],
        ),
        // So it computes "t10" from the stored "t9", and only one step for each pair of rows.
        (
            chain(
                10,
                sum,
                &format!(
                    r#"SELECT {other}, {} FROM "u""#,
                    other.replace('@', r#""t9""#)
                ),
            ),
            [&[], &[8], &[8, 9, 10]],
        ),
        // But such a relation can lead from a value of the outer row to the key of the chain.
        (
            chain(
                9,
                sum,
                &whole(&joined(&format!("({s} = {x}) AND ({s} = {y})"))).replace(
                    r#" FROM "u""#,
                    r#", EXISTS (SELECT 1 FROM "w" AS "d" WHERE "d"."id" = 5) FROM "u""#,
                ),
            )
            .replacen("WITH ", r#"WITH "w" AS (SELECT "id" FROM "few"), "#, 1),
            [&[], &[9], &[9, 10]],
        ),
        // MySQL stores a relation with a LIMIT by itself, and PostgreSQL computes it each time.
        (
            chain(9, sum, &whole(&format!("{x} > {y}")))
                .replace(r#"FROM "t8")"#, r#"FROM "t8" ORDER BY "id" LIMIT 9)"#),
            [&[9], &[8], &[8]],
        ),
        // Within the bound none is stored.
        (
            chain(7, sum, &whole(&format!("{x} > {y}"))),
            [&[], &[], &[]],
        ),
        // A semi JOIN reads it once.
        (chain(11, sum, &semi), [&[11], &[8], &[8]]),
        // A table of the private name would be hidden.
        (
            chain(9, sum, read).replace("items", "__pietto_apart"),
            [&[8], &[], &[8]],
        ),
        (
            chain(12, sum, &per_row).replace("items", "__pietto_apart"),
            [&[8], &[], &[8, 12]],
        ),
    ];
    let kept = |stored: &[usize], apart: &[usize]| Cuts {
        stored: stored.to_vec(),
        apart: apart.to_vec(),
    };
    for (sql, [stored, apart, mysql]) in cases.iter().chain(&picks) {
        let all = |_: usize, _: bool| true;
        assert_eq!(
            cuts(sql.as_bytes(), false, true, all),
            kept(stored, apart),
            "{sql}"
        );
        assert_eq!(
            cuts(sql.as_bytes(), true, true, all),
            kept(mysql, &[]),
            "{sql}"
        );
        for mysql in [false, true] {
            assert_eq!(
                cuts(sql.as_bytes(), mysql, true, |_, _| false),
                Cuts::default()
            );
        }
        let written = keep_apart(sql.clone());
        assert_eq!(written.matches("MATERIALIZED").count(), stored.len());
        assert_eq!(written.matches("(SELECT 1) ").count(), apart.len());
        assert_eq!(
            cuts(written.as_bytes(), false, true, all),
            Cuts::default(),
            "{written}"
        );
        // MySQL can write no copies of some relations, such as one that holds a bound value.
        let often = |_: usize, often: bool| !often;
        let thrice = sql.contains(r#"JOIN "t9" AS "c""#);
        assert_eq!(
            cuts(sql.as_bytes(), true, true, often) == Cuts::default(),
            thrice || mysql.is_empty()
        );
        // `wide` alone has more nodes than the bound.
        let most = if stored.is_empty() && sql.contains("EXISTS") {
            5_000
        } else {
            MERGED.max(701)
        };
        let nodes = size(written.as_bytes(), false).nodes;
        assert!(
            stored.is_empty() && apart.is_empty() || nodes <= most,
            "{written}"
        );
    }
}

/// Following the keys anew for each read at each subquery around it, or keeping a relation apart
/// anew for each read of it, would take minutes here.
#[test]
fn many_reads_are_cut_in_little_time() {
    let keys = |one: usize, other: &str| {
        let keys = ["id", "a", "k"].map(|key| format!(r#""s{one}"."{key}" = {other}."{key}""#));
        keys.join(" AND ")
    };
    let read = |test: &str| {
        let step = r#"SELECT "id", "a", "k", ("v" * "v" + 1) % 1000 AS "v" FROM @"#;
        let last = format!(
            r#"SELECT EXISTS (SELECT 1 FROM @ AS "r" WHERE "r"."v" > "u"."n" AND {test}) AS "z" FROM "items" AS "u""#
        );
        cuts(chain(10, step, &last).as_bytes(), true, true, |_, _| true).stored
    };
    let mut nested = r#""s149"."id" = "u"."id""#.to_owned();
    for at in (0..150).rev() {
        let around = match at {
            0 => r#""r""#.to_owned(),
            _ => format!(r#""s{}""#, at - 1),
        };
        let keys = keys(at, &around);
        nested = format!(r#"EXISTS (SELECT 1 FROM "items" AS "s{at}" WHERE {keys} AND {nested})"#);
    }
    let beside = (0..400).map(|at| {
        let keys = keys(at, r#""r""#);
        format!(r#"EXISTS (SELECT 1 FROM "t0" AS "s{at}" WHERE {keys} AND "s{at}"."v" > "u"."n")"#)
    });
    assert_eq!(read(&nested), [7, 10]);
    assert_eq!(read(&Vec::from_iter(beside).join(" AND ")), [7, 10]);
}

/// With `duplicateweedout=off` MySQL plans at most ten tables at once where several are those of
/// tests: past that a step before them is stored. A chain in which each step tests the one below
/// doubles them.
#[test]
fn mysql_stores_a_step_of_a_chain_with_too_many_tests() {
    let all = |_: usize, _: bool| true;
    let items = r#""items""#;
    let step = |tests: &str| format!(r#"SELECT "x"."v" AS "v" FROM @ AS "x" WHERE {tests}"#);
    let test = |from: &str, no: &str| {
        format!(r#"{no}EXISTS (SELECT 1 FROM {from} AS "y" WHERE "y"."v" = "x"."v")"#)
    };
    let (own, other) = (step(&test("@", "")), step(&test(items, "")));
    let two = r#"EXISTS (SELECT 1 FROM "items" AS "y" CROSS JOIN "items" AS "z" WHERE "y"."v" = "x"."v")"#;
    let mixed = step(&format!("{} AND NOT {two}", test(items, "")));
    let join = step(&test(items, "")).replacen(" WHERE", r#" CROSS JOIN "items" AS "z" WHERE"#, 1);
    let none = step(&test("@", "NOT "));
    let pairs = step(&test(items, "").replace(
        r#""x"."v")"#,
        r#""x"."v" AND EXISTS (SELECT 1 FROM "items" AS "z" WHERE "z"."v" = "y"."v"))"#,
    ));
    for (steps, step, stored) in [
        (3, &own, vec![]),
        (4, &own, vec![3]),
        (12, &own, vec![3, 6, 9]),
        // Without that switch no number of tests has a step stored.
        (12, &pairs, vec![]),
        (12, &other, vec![]),
        // The other tables of the query count beside four of tests, and half of those of negative tests.
        (4, &mixed, vec![]),
        (5, &mixed, vec![4]),
        (4, &join, vec![]),
        (5, &join, vec![4]),
        // MySQL finds the order of negative tests alone in no time.
        (6, &none, vec![]),
    ] {
        let sql = chain(steps, step, r#"SELECT "v" FROM @"#);
        let cuts_of = |sql: &str, mysql: bool| cuts(sql.as_bytes(), mysql, true, all);
        assert_eq!(cuts_of(&sql, true).stored, stored, "{sql}");
        assert_eq!(cuts_of(&sql, false), Cuts::default(), "{sql}");
        assert_eq!(
            cuts(sql.as_bytes(), true, true, |_, _| false),
            Cuts::default()
        );
        let mut written = sql;
        for step in &stored {
            let end = format!(r#"), "t{}""#, step + 1);
            written = written.replace(&end, &format!(" LIMIT 18446744073709551615{end}"));
        }
        assert_eq!(cuts_of(&written, true), Cuts::default(), "{written}");
    }
}

/// Each step doubles the tables and any tests they carry. Before the nesting refusal,
/// the planner must still distinguish one two-table test from two.
#[test]
fn mysql_plans_reads_that_double_past_the_counter_limit() {
    let join = r#"SELECT "x"."v" AS "v" FROM @ AS "x" CROSS JOIN @ AS "y""#;
    let pair = r#"EXISTS (SELECT 1 FROM "r" CROSS JOIN "s")"#;
    let other = r#"EXISTS (SELECT 1 FROM "u" CROSS JOIN "w")"#;
    let one = format!("SELECT 1 FROM @ WHERE {pair}");
    let two = format!("{one} AND {other}");
    let filtered = format!("{join} WHERE {pair} AND NOT {other}");
    let nested = r#"SELECT 1 FROM "items" WHERE EXISTS (SELECT 1 FROM @)"#;
    for (step, last, unjoined) in [
        (join, one.as_str(), false),
        (join, two.as_str(), true),
        (filtered.as_str(), nested, true),
    ] {
        let sql = chain(65, step, last);
        let needs = MysqlNeeds::default().read_in(sql.as_bytes());
        assert_eq!(needs.unjoined, unjoined, "{step} / {last}");
        assert_eq!(excess(sql.as_bytes(), true), Some(Excess::Nesting));
    }
}

/// Where MySQL would plan too many tables a relation is stored only if it brings tests into the query
/// and the query is within the bound then, and no JOIN of the query's own FROM is, which a project
/// writes as a CTE: the `where` of the query would not go below it.
#[test]
fn mysql_stores_only_a_relation_that_ends_the_trouble_of_a_query() {
    let test = |of: &str| {
        let on = r#""z"."v" = "y"."v""#;
        format!(
            r#"EXISTS (SELECT 1 FROM {of} AS "y" WHERE "y"."v" = "x"."v" AND EXISTS (SELECT 1 FROM "items" AS "z" WHERE {on}))"#
        )
    };
    let tests = |times: usize| vec![test(r#""items""#); times].join(" AND ");
    let plain = r#"SELECT "x"."v" AS "v" FROM "items" AS "x""#;
    let join = r#"SELECT "x"."v" AS "v" FROM "t" AS "x" CROSS JOIN "items" AS "w""#;
    let tested = format!("{plain} WHERE {}", tests(2));
    let wide = format!(r#"{plain}{}"#, r#" CROSS JOIN "items""#.repeat(3));
    let own = |tests: &str| format!("{tests} AND NOT {}", test(r#""items""#));
    for (first, filter, whole, part) in [
        // The JOIN brings the tests of what it reads.
        (tested.as_str(), own(&tests(3)), vec![1], vec![0]),
        // One without a test in it is not, however many tables it joins.
        (wide.as_str(), own(&test(r#""t""#)), vec![], vec![]),
        (plain, own(&tests(5)), vec![], vec![]),
        // Too many are left without what it reads.
        (tested.as_str(), own(&tests(5)), vec![], vec![]),
        // Storing t reduces both the read through j and the direct one in the test.
        // With the two extra tests t alone leaves ten tables, j alone leaves thirteen.
        (tested.as_str(), own(&test(r#""t""#)), vec![0], vec![0]),
        (
            tested.as_str(),
            own(&[test(r#""t""#), tests(2)].join(" AND ")),
            vec![0],
            vec![0],
        ),
        // Without the switch.
        (tested.as_str(), tests(12), vec![], vec![]),
    ] {
        let sql = format!(
            r#"WITH "t" AS ({first}), "j" AS ({join}), "q" AS (SELECT "x"."v" AS "v" FROM "j" AS "x" WHERE {filter}) SELECT "v" FROM "q""#
        );
        let cuts = |joins: bool| {
            let joins = |at| joins && at == 1;
            server_limits::cuts(sql.as_bytes(), true, true, |_, _| true, joins).stored
        };
        assert_eq!((cuts(false), cuts(true)), (whole, part), "{sql}");
    }
    // A JOIN can read a table of its own name.
    let filter = own(&tests(5));
    let sql =
        format!(r#"WITH "t" AS ({join}) SELECT "x"."v" AS "v" FROM "t" AS "x" WHERE {filter}"#);
    let cuts = server_limits::cuts(sql.as_bytes(), true, true, |_, _| true, |_| true);
    assert_eq!(cuts, Cuts::default());
}

/// A cut changes both reads, including a read through another relation. The later query
/// also sees the new cost, and an ineligible step cannot be chosen.
#[test]
fn mysql_counts_indirect_reads_of_a_stored_step() {
    let test = r#"EXISTS (SELECT 1 FROM "r" AS "y" WHERE "y"."id" = "x"."id")"#;
    let tests = [test; 4].join(" AND ");
    let first = format!(r#"SELECT "x"."id" FROM "u" AS "x" CROSS JOIN "u" AS "j" WHERE {tests}"#);
    let second = format!(r#"SELECT "x"."id" FROM "t1" AS "x" WHERE NOT {test}"#);
    let inside = r#"EXISTS (SELECT 1 FROM "t1" AS "z" WHERE "z"."id" = "y"."id")"#;
    let sql = format!(
        r#"WITH "t1" AS ({first}), "t2" AS ({second}) SELECT "x"."id" FROM "t2" AS "x" WHERE NOT EXISTS (SELECT 1 FROM "u" AS "y" WHERE "y"."id" = "x"."id" AND {inside})"#
    );
    let stored = |allow| cuts(sql.as_bytes(), true, true, |i, _| allow || i != 0).stored;
    assert_eq!(stored(true), [0]);
    assert_eq!(stored(false), [1]);

    // The table r read by t2 is still a table when its cost is recomputed.
    let later = sql.replace(
        r#") SELECT "x"."id" FROM "t2""#,
        &format!(
            r#"), "r" AS ({first}) SELECT "x"."id", (SELECT "id" FROM "r" LIMIT 1) FROM "t2""#
        ),
    );
    assert_eq!(cuts(later.as_bytes(), true, true, |_, _| true).stored, [0]);
}

/// Tied subqueries both need a cut, regardless of where the small test stands.
#[test]
fn mysql_stores_only_the_inputs_of_the_two_crowded_tests() {
    let test = r#"EXISTS (SELECT 1 FROM "r" AS "y" WHERE "y"."id" = "x"."id")"#;
    let tests = [test; 5].join(" AND ");
    let from = r#"SELECT "x"."id" FROM "a" AS "x""#;
    let large = format!("{from} WHERE {tests}");
    let small = r#"EXISTS (SELECT 1 FROM "t" AS "x")"#;
    let pair = format!(
        r#"EXISTS (SELECT 1 FROM "b" AS "x" WHERE {tests}), EXISTS (SELECT 1 FROM "c" AS "x" WHERE {tests})"#
    );
    for outputs in [format!("{small}, {pair}"), format!("{pair}, {small}")] {
        let sql = format!(
            r#"WITH "t" AS ({from} WHERE {test}), "b" AS ({large}), "c" AS ({large}) SELECT {outputs} FROM "a""#
        );
        assert_eq!(cuts(sql.as_bytes(), true, true, |_, _| true).stored, [1, 2]);
    }
}

/// A previous oversized query cannot raise the bound for the next one.
#[test]
fn mysql_tests_the_complete_query_against_ten_tables() {
    let test = r#"EXISTS (SELECT 1 FROM "r" AS "y" WHERE "y"."id" = "x"."id")"#;
    let tests = |n| vec![test; n].join(" AND ");
    for prior in [8, 9] {
        let first = tests(prior);
        for tables in [8, 10, 11, 12] {
            let last = tests(tables - 1);
            let sql = format!(
                r#"WITH "t" AS (SELECT "x"."id" FROM "a" AS "x" CROSS JOIN "r" AS "j" WHERE {first}) SELECT "x"."id" FROM "t" AS "x" WHERE {last}"#
            );
            let stored = cuts(sql.as_bytes(), true, true, |_, _| true).stored;
            if tables <= 10 {
                assert_eq!(stored, [0], "{sql}");
            } else {
                assert!(stored.is_empty(), "{sql}");
            }
        }
    }
    // A distinct query plans twelve tables on its own. A later one can still reduce
    // eleven to seven by storing t.
    let (large, first, last) = (tests(11), tests(4), tests(5));
    let sql = format!(
        r#"WITH "s" AS (SELECT DISTINCT "x"."id" FROM "a" AS "x" WHERE {large}), "t" AS (SELECT "x"."id" FROM "s" AS "x" WHERE {first}) SELECT "x"."id" FROM "t" AS "x" CROSS JOIN "r" AS "j" WHERE {last}"#
    );
    assert_eq!(cuts(sql.as_bytes(), true, true, |_, _| true).stored, [1]);
}

/// The statements whose hint turns `semijoin` off: more tables than MySQL plans at once, in one
/// query, where `duplicateweedout` would be off, or a condition without a column beside a test
/// within one of a grouped output.
#[test]
fn mysql_statements_whose_tests_it_does_not_join() {
    let hint = |sql: &str| mysql_hint(MysqlNeeds::default().read_in(sql.as_bytes()));
    let test = "EXISTS (SELECT 1 FROM `r` AS `x` INNER JOIN `u` AS `y` ON `y`.`k` = `x`.`n` WHERE `x`.`k` = `o`.`k`)";
    let from = |tables: usize| match tables {
        1 => "`t` AS `o`".to_owned(),
        _ => format!("`t` AS `o`{}", " CROSS JOIN `t`".repeat(tables - 1)),
    };
    for (tables, tests, many) in [
        (1, 4, false),
        (3, 3, false),
        (3, 4, true),
        (1, 5, true),
        (12, 1, false),
    ] {
        let sql = format!(
            "SELECT `o`.`k` AS `k` FROM {} WHERE {}NOT {test}",
            from(tables),
            format!("{test} AND ").repeat(tests)
        );
        assert_eq!(joins_no_tests(sql.as_bytes()), many, "{sql}");
        assert_eq!(hint(&sql).contains(",semijoin=off"), many, "{sql}");
        assert_eq!(hint(&sql).contains(",duplicateweedout=off"), !many, "{sql}");
        let alone = sql.replace(&format!(" AND NOT {test}"), "");
        assert!(tables > 1 || !joins_no_tests(alone.as_bytes()), "{alone}");
    }
    let inner = "EXISTS (SELECT 1 FROM `u` AS `y` WHERE `y`.`k` = `x`.`k`)";
    let value = |on: &str, tail: &str| {
        format!(
            "SELECT `o`.`k` AS `k`, SUM(CASE WHEN EXISTS (SELECT 1 FROM `r` AS `x` WHERE {on}) THEN 1 ELSE 0 END) AS `n` FROM `t` AS `o` {tail}"
        )
    };
    for (constant, on) in [
        (true, "FALSE"),
        (true, "1 = 2"),
        (true, "NOT TRUE"),
        (true, "((1 + 1) = 3)"),
        (true, "(LOWER('A') = 'b')"),
        (true, "1 IN (2, 3)"),
        (true, "(`x`.`n` = 1 OR 1 = 2)"),
        (true, "(CASE WHEN (5 > 3) THEN `x`.`n` ELSE 2 END) = 2"),
        (false, "`x`.`n` = 1"),
        (false, "`x`.`n` IN (1, 2)"),
        (false, "(`x`.`n` + (1 + 2)) = 3"),
        (false, "COALESCE(`x`.`n`, 0) = 1"),
        (false, "(NOT (`x`.`n` IS NULL))"),
    ] {
        let beside = format!("{inner} AND {on}");
        let grouped = value(&beside, "GROUP BY `o`.`k`");
        assert_eq!(joins_no_tests(grouped.as_bytes()), constant, "{grouped}");
        let shown = grouped.replace(" AS `n` FROM", " FROM") + " HAVING COUNT(*) > 1";
        assert_eq!(joins_no_tests(shown.as_bytes()), constant, "{shown}");
        for other in [
            value(&beside, ""),
            value(on, "GROUP BY `o`.`k`"),
            format!(
                "SELECT COUNT(*) AS `n` FROM `t` AS `o` WHERE EXISTS (SELECT 1 FROM `r` AS `x` WHERE {beside}) GROUP BY `o`.`k`"
            ),
        ] {
            assert!(!joins_no_tests(other.as_bytes()), "{other}");
        }
    }
}

/// A row of a table that MySQL keeps on disk has 8,126 bytes at most.
#[test]
fn mysql_stores_no_relation_with_too_many_outputs_for_a_row_on_disk() {
    for (outputs, stored) in [(256, vec![8]), (257, vec![])] {
        let carried: String = (2..outputs).map(|n| format!(r#", "c{n}""#)).collect();
        let step = format!(r#"SELECT "v" + "v" AS "v", "id"{carried} FROM @"#);
        let sql = chain(9, &step, r#"SELECT "v" FROM @"#);
        assert_eq!(cuts(sql.as_bytes(), true, true, |_, _| true).stored, stored);
        assert_eq!(cuts(sql.as_bytes(), false, true, |_, _| true).apart, [8]);
    }
}

/// MySQL parses a CTE again for each read of it but the first, and a `?` of such a copy has its
/// place counted in bytes from the `(` of the body. Where an earlier value stands at that place in
/// the statement, or a copy of one at that place in its body, MySQL 8.4.12 can bind the earlier
/// value there; the spaces move such a `?` past those places, and leave every other text alone.
#[test]
fn spaces_move_a_copied_value_past_the_places_of_earlier_values() {
    let values = |sql: &str| sql.match_indices('?').map(|(at, _)| at).collect::<Vec<_>>();
    let cast = "CAST(? AS SIGNED)";
    // `p0`'s `(` at byte 38 and its values 19 bytes apart: the copy's third stands where the
    // first does in the statement.
    let key = "k".repeat(14);
    let chain = |second: &str| {
        format!(
            "WITH `p0` (`{key}`, `c1`) AS (SELECT `s`.`id` AS `{key}`, (`s`.`a` IN ({cast}, \
             {cast}, {cast})) AS `c1` FROM `o` AS `s`), `p1` (`c0`, `c1`) AS (SELECT DISTINCT \
             `x`.`{key}` AS `c0`, {second}) SELECT `t`.`c0` AS `o0` FROM `p1` AS `t` WHERE `t`.`c1`"
        )
    };
    let twice = chain(&format!(
        "`y`.`c1` AS `c1` FROM `p0` AS `x` INNER JOIN `p0` AS `y` ON (`y`.`{key}` = `x`.`{key}`)"
    ));
    assert_eq!(value_spaces(twice.as_bytes()), [(values(&twice)[2], 1)]);
    let once = chain("`x`.`c1` AS `c1` FROM `p0` AS `x`");
    assert!(value_spaces(once.as_bytes()).is_empty());
    // `m` reads `p0` once, but MySQL parses `m` twice, and `p0` with it.
    let through = |reads: &str| {
        let m = format!(
            ", `m` (`{key}`, `c1`) AS (SELECT `s`.`{key}` AS `{key}`, `s`.`c1` AS `c1` FROM `p0` \
             AS `s`), `p1` "
        );
        (twice.replacen(", `p1` ", &m, 1)).replace("`p0` AS `x` INNER JOIN `p0` AS `y`", reads)
    };
    let copy = through("`m` AS `x` INNER JOIN `m` AS `y`");
    assert_eq!(value_spaces(copy.as_bytes()), [(values(&copy)[2], 1)]);
    let read_once = through("`m` AS `x` INNER JOIN `o` AS `y`");
    assert!(value_spaces(read_once.as_bytes()).is_empty());
    // Two CTEs read twice with a value at the same place of their bodies: the later moves on.
    let cte = |name: &str| {
        format!(
            "`{name}` (`c0`, `c1`) AS (SELECT `s`.`id` AS `c0`, (`s`.`a` > {cast}) AS `c1` FROM \
             `o` AS `s`)"
        )
    };
    let twins = |reads: &str| {
        format!(
            "WITH {}, {}, `r` (`c0`) AS (SELECT `x`.`c0` AS `c0` FROM `p0` AS `x` INNER JOIN `p0` \
             AS `y` ON (`y`.`c0` = `x`.`c0`){reads}) SELECT `r`.`c0` AS `o0` FROM `r` AS `r`",
            cte("p0"),
            cte("q0")
        )
    };
    let join =
        |alias: &str| format!(" INNER JOIN `q0` AS `{alias}` ON (`{alias}`.`c0` = `x`.`c0`)");
    let both = twins(&(join("z") + &join("w")));
    assert_eq!(value_spaces(both.as_bytes()), [(values(&both)[1], 1)]);
    let one = twins(&join("z"));
    assert!(value_spaces(one.as_bytes()).is_empty());
    // A recursive CTE's own read makes no copy; a second read by the main query does.
    let n = "n".repeat(8);
    let recursive = |reads: &str| {
        format!(
            "WITH RECURSIVE `t` (`{n}`, `v`) AS (SELECT 1 AS `{n}`, {cast} + {cast} + {cast} AS \
             `v` UNION ALL SELECT `t`.`{n}` + 1 AS `{n}`, `t`.`v` AS `v` FROM `t` AS `t` WHERE \
             `t`.`{n}` < 3) SELECT `a`.`v` AS `o0` FROM `t` AS `a`{reads}"
        )
    };
    let read = recursive(&format!(
        " INNER JOIN `t` AS `b` ON (`b`.`{n}` = `a`.`{n}`)"
    ));
    assert_eq!(value_spaces(read.as_bytes()), [(values(&read)[2], 1)]);
    assert!(value_spaces(recursive("").as_bytes()).is_empty());
    // Values of the main query, and those of a statement without CTEs, are never copies.
    let main = format!("{twice} AND `t`.`c0` IN ({cast}, {cast})");
    assert_eq!(value_spaces(main.as_bytes()), [(values(&main)[2], 1)]);
    let plain =
        format!("SELECT `s`.`id` AS `o0` FROM `o` AS `s` WHERE `s`.`a` IN ({cast}, {cast})");
    assert!(value_spaces(plain.as_bytes()).is_empty());
}

/// `SELECT 1` with the `1` replaced 160 times by the form, whose `@` is the text before: the least
/// `SQLITE_LIMIT_PARSER_DEPTH` at which SQLite 3.53.1 read it.
const PARSER: &str = r#"
167 (@)
487 1 + (@)
167 (@) + 1
807 1 + 1 * (@)
327 - (@)
327 NOT (@)
166 NOT @
807 1 OR 1 AND (@)
806 `a` AND (1 OR @)
807 1 = 1 AND 1 < (@)
487 ABS(@)
806 COALESCE(1, @)
806 COALESCE(1, 2, 3, @)
488 MAX(@, 1)
329 CAST(@ AS TEXT)
170 CASE @ WHEN 1 THEN 1 ELSE 0 END
488 CASE 1 WHEN @ THEN 1 ELSE 0 END
806 CASE WHEN 1 THEN @ ELSE 0 END
647 CASE WHEN 1 THEN 1 ELSE @ END
807 CASE WHEN 1 THEN 1 WHEN (@) THEN 1 ELSE 0 END
1127 CASE WHEN 1 THEN 1 WHEN 2 THEN 3 WHEN 4 THEN (@) END
487 1 BETWEEN (@) AND 2
807 1 BETWEEN 0 AND (@)
487 1 BETWEEN 0 AND 2 AND (@)
806 1 IN (1, @)
488 1 NOT IN (@, 1)
168 (@) IS NOT NULL
647 1 IS NOT (@)
967 1 IS NOT DISTINCT FROM (@)
487 'it''s (' || (@)
487 1e-5 - (@)
"#;

#[test]
fn the_parser_depth_of_a_statement_is_what_sqlite_counts() {
    for ([measured], form) in cases::<1>(PARSER) {
        let mut inner = "1".to_owned();
        for _ in 0..160 {
            inner = form.replace('@', &inner);
        }
        let counted = parser_depth(format!("SELECT {inner}").as_bytes()) as u64;
        assert!(
            (measured..=measured + 4).contains(&counted),
            "{form}: {counted}, not {measured}"
        );
    }
    // A chain that its parser reduces term by term takes no more for more terms.
    let flat = |n: usize| format!("SELECT {}", vec!["1"; n].join(" + "));
    assert_eq!(
        parser_depth(flat(9).as_bytes()),
        parser_depth(flat(9999).as_bytes())
    );
}

/// SQLite reads the tables of a CTE again for each read of the CTE, wherever a statement has it.
#[test]
fn the_reads_of_a_table_are_those_of_each_place_that_reads_it() {
    let chain = |steps: usize, more: &str| {
        let mut sql = "WITH `c0` AS (\nSELECT `t`.`id` FROM `main`.`t` AS `t`\n)".to_owned();
        for step in 1..=steps {
            sql += &format!(
                ",\n`c{step}` AS MATERIALIZED (\nSELECT `a`.`id` FROM `c{0}` AS `a`\nINNER JOIN `C{0}` AS `b` ON TRUE\n)",
                step - 1
            );
        }
        sql + &format!("\nSELECT `id` FROM `c{steps}`{more}")
    };
    for (sql, reads) in [
        ("SELECT 1".to_owned(), 0),
        (chain(3, ""), 8),
        (chain(3, " WHERE EXISTS (SELECT 1 FROM `c3`)"), 16),
        (chain(3, " WHERE EXISTS (SELECT 1 FROM `main`.`t`)"), 9),
        (
            chain(
                3,
                " WHERE EXISTS (SELECT 1 FROM `c3` WHERE `a` IS DISTINCT FROM `c3`.`id`)",
            ),
            16,
        ),
        // Another table, and an operator, a text, a name and a field that only look like a read.
        (
            chain(3, &" OR `a` IS NOT DISTINCT FROM `c3`.`id`".repeat(9)),
            8,
        ),
        (chain(3, " WHERE EXISTS (SELECT 1 FROM `t`)"), 8),
        (chain(3, " WHERE 'FROM `c3`' = `FROM`.`c3`"), 8),
        (chain(15, ""), 32_768),
        (chain(15, " CROSS JOIN `c14` CROSS JOIN `c14`"), 65_536),
        (chain(80, ""), u64::MAX),
    ] {
        assert_eq!(table_reads(sql.as_bytes()), reads, "{sql}");
    }
    assert_eq!(MAX_TABLE_READS, 65_534);
}

/// The statements whose hint turns `index_merge_intersection` off: some table has two tests that
/// can hold for one value alone, a test against another table and a test that is no equality.
#[test]
fn mysql_may_plan_a_table_again_and_intersect_its_indexes() {
    for (again, on) in [
        (true, "(`r`.`k` = `t`.`k`) OR (`r`.`p` = `t`.`p`)"),
        (true, "(`r`.`k` = `t`.`k`) OR (`r`.`p` = 1)"),
        (true, "(`r`.`k` IN (`t`.`k`, `t`.`w`)) AND (`r`.`p` = 1)"),
        (true, "(`r`.`k` NOT IN (`t`.`k`, 1)) AND (`r`.`p` <=> 1)"),
        (
            true,
            "(`r`.`k` BETWEEN `t`.`k` AND `t`.`w`) AND (`r`.`p` IS NULL)",
        ),
        (true, "(`r`.`k` LIKE `t`.`k`) AND (`r`.`p` = 1)"),
        (true, "(`r`.`k` <= `t`.`k`) AND (`r`.`k` >= `t`.`w`)"),
        (
            true,
            "((`r`.`k` = 1) AND (`r`.`p` = 2)) AND (`r`.`id` > `t`.`id`)",
        ),
        (
            true,
            "((`r`.`k` = 1) AND (`r`.`p` = 2)) AND (`r`.`w` <> `t`.`w`)",
        ),
        (
            true,
            "((`r`.`k` = `t`.`k`) AND (`r`.`p` = 2)) AND (`r`.`id` >= 0)",
        ),
        (
            true,
            "((`r`.`k` <= `t`.`k`) AND (`r`.`k` >= `t`.`w`)) AND (`r`.`p` = 1)",
        ),
        (true, "NOT ((`r`.`k` = `t`.`k`) AND (`r`.`p` = `t`.`p`))"),
        (
            true,
            "((`r`.`k` = 1) AND (`r`.`p` = 2)) AND EXISTS (SELECT 1 FROM `s` WHERE `s`.`k` > `r`.`k`)",
        ),
        (
            true,
            "(`r`.`k` IN (SELECT `s`.`k` AS `k` FROM `s` AS `s` WHERE (`s`.`p` = 1) AND (`s`.`id` > 2)))",
        ),
        // A Bool by itself is `<> 0`, and `= 0` under a NOT.
        (true, "((`r`.`k` = `t`.`k`) AND (`r`.`p` = 1)) AND `r`.`f`"),
        (
            true,
            "((`r`.`k` = `t`.`k`) AND (NOT `r`.`f`)) AND (`r`.`p` > 1)",
        ),
        (
            false,
            "((`r`.`k` = `t`.`k`) AND (`r`.`p` = 1)) AND (NOT `r`.`f`)",
        ),
        // MySQL turns a NOT inwards: IS NOT NULL is IS NULL there, and a Bool `= 0`.
        (
            true,
            "((NOT (`r`.`k` IS NOT NULL)) AND (`r`.`p` = 1)) AND (`r`.`id` > `t`.`id`)",
        ),
        (
            true,
            "NOT (((`r`.`k` IS NOT NULL) OR (`r`.`p` <> 1)) OR (`r`.`id` <= `t`.`id`))",
        ),
        (true, "(NOT (`r`.`f` OR `r`.`g`)) AND (`r`.`id` > `t`.`id`)"),
        (
            true,
            "(NOT ((`r`.`p` <> 1) OR (`r`.`f`))) AND (`r`.`id` > `t`.`id`)",
        ),
        (
            false,
            "((`r`.`k` IS NOT NULL) AND (`r`.`p` = 1)) AND (`r`.`id` > `t`.`id`)",
        ),
        (false, "(`r`.`f` OR `r`.`g`) AND (`r`.`id` > `t`.`id`)"),
        (
            false,
            "((NOT `r`.`f`) AND (`r`.`k` IS NOT NULL)) AND (`r`.`id` > `t`.`id`)",
        ),
        // A name of no table here counts for each.
        (true, "(`r`.`k` = 1) OR (`v`.`k` = 2)"),
        (false, "`r`.`k` = `t`.`k`"),
        (
            false,
            "(`r`.`k` = `t`.`k`) AND ((`r`.`p` <=> `t`.`p`) AND (`r`.`w` = 1))",
        ),
        (false, "(`r`.`k` = `t`.`k`) AND (NOT (`r`.`p` <> `t`.`p`))"),
        (false, "(`r`.`k` = `t`.`k`) AND (`r`.`p` > 1)"),
        (false, "(`r`.`k` = `t`.`k`) AND (`r`.`p` <> 1)"),
        (false, "(`r`.`k` = `t`.`k`) AND (`r`.`k` IS NOT NULL)"),
        (false, "`r`.`k` IN (`t`.`k`, `t`.`w`)"),
        (false, "`r`.`k` IN (SELECT `s`.`k` AS `k` FROM `s` AS `s`)"),
        (false, "((`r`.`k` = 1) AND (`r`.`p` = 2)) AND (`r`.`w` > 5)"),
        (
            false,
            "((`r`.`k` = `t`.`k`) AND (`r`.`p` = 2)) AND (`t`.`p` > 1)",
        ),
    ] {
        let sql = format!("SELECT `t`.`k` AS `k` FROM `t` AS `t` JOIN `r` AS `r` ON {on}");
        // No hint, place in a derived table or parenthesis changes the answer.
        let hinted = sql.replacen("SELECT", "SELECT /*+ INDEX_MERGE(`r`) OR = > */", 1);
        let inside = format!("SELECT 1 AS `n` FROM ({sql}) AS `d` LIMIT 1");
        let joined =
            format!("SELECT `t`.`k` AS `k` FROM (`t` AS `t` LEFT JOIN `r` AS `r` ON ({on}))");
        for sql in [sql, hinted, inside, joined] {
            assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
        }
    }
    // MySQL merges a relation, so that its columns are those of the tables that it reads.
    let joined = "WITH `a` AS (SELECT `r`.`k` AS `k`, `r`.`p` AS `p`, `t`.`w` AS `w` FROM `t` JOIN `r` ON `t`.`id` = `r`.`id`)";
    let flag = "WITH `a` AS (SELECT `r`.`k` AS `k`, (`t`.`k` = `r`.`k`) AND (`t`.`p` = `r`.`p`) AS `f` FROM `t` CROSS JOIN `r`)";
    let twice = "WITH `a` AS (SELECT `t`.`k` AS `k`, `t`.`p` AS `p` FROM `t`)";
    // A test in a select list is none of a filter, unless one reads its column.
    let listed = "WITH `a` AS (SELECT `r`.`k` AS `k`, CASE WHEN (`r`.`p` = `t`.`p`) OR (`r`.`k` > 1) THEN 1 ELSE 0 END AS `v` FROM `t` JOIN `r` ON `t`.`k` = `r`.`k`)";
    for (again, sql) in [
        (
            true,
            format!("{joined} SELECT 1 FROM `a` WHERE (`a`.`k` = 1) AND (`a`.`p` > 2)"),
        ),
        (
            false,
            format!("{joined} SELECT 1 FROM `a` WHERE (`a`.`k` = 1) AND (`a`.`w` > 2)"),
        ),
        (
            false,
            format!("{listed} SELECT `a`.`v` >= 1 FROM `a` WHERE `a`.`k` = 1 ORDER BY `a`.`v`"),
        ),
        (
            true,
            format!("{listed} SELECT 1 FROM `a` WHERE `a`.`v` = 1"),
        ),
        (true, format!("{flag} SELECT 1 FROM `a` WHERE NOT `a`.`f`")),
        (false, format!("{flag} SELECT 1 FROM `a` WHERE `a`.`f`")),
        (
            false,
            format!("{twice} SELECT 1 FROM `a` WHERE ((`k` = 1) AND (`p` = 2)) OR (`k` = 3)"),
        ),
        // Each read has its own tables, which the text does not tell apart.
        (
            true,
            format!(
                "{twice} SELECT 1 FROM `a` JOIN `a` AS `b` ON ((`a`.`k` = `b`.`k`) AND (`b`.`p` = 1)) AND (`a`.`p` > 2)"
            ),
        ),
        (
            false,
            format!(
                "{twice} SELECT 1 FROM `a` JOIN `a` AS `b` ON (`a`.`k` = `b`.`k`) AND (`b`.`p` = 1)"
            ),
        ),
        // It puts constants in the place of columns, that of a relation below or of an equality, and
        // then folds the bound as in the next table.
        (
            true,
            "WITH `a` AS (SELECT `r`.`k` AS `k`, `r`.`p` AS `p`, 0 AS `zero` FROM `r`) SELECT 1 FROM `t` JOIN `a` ON (`a`.`k` <> `t`.`k`) OR ((`a`.`k` = `t`.`w`) AND (`a`.`p` <= `a`.`zero`))".to_owned(),
        ),
        (
            true,
            "SELECT 1 FROM `t` CROSS JOIN `v` JOIN `r` ON (`r`.`k` <> `t`.`k`) OR ((`r`.`k` = `t`.`w`) AND (`r`.`p` <= `v`.`p`)) WHERE `v`.`p` = 0".to_owned(),
        ),
    ] {
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
    // MySQL folds a bound at the last value of an integer type to an `=`. Only a literal of another
    // value tells that a bound is none there.
    for (again, bound) in [
        (true, "`r`.`p` <= 0"),
        (true, "0 >= `r`.`p`"),
        (true, "NOT (`r`.`p` > 0)"),
        (true, "`r`.`p` >= 127"),
        (true, "`r`.`p` >= 2155"),
        (true, "`r`.`p` >= 2154.5"),
        (true, "`r`.`p` >= (-(-2154.5))"),
        (true, "NOT (`r`.`p` < 2154.5)"),
        (true, "`r`.`p` <= (-CAST(32768 AS SIGNED))"),
        (true, "`r`.`p` <= CAST(0.0e0 AS DOUBLE)"),
        (true, "`r`.`p` >= CAST(4294967295.0 AS DECIMAL(12, 2))"),
        (true, "`r`.`p` <= (-9223372036854775807 - 1)"),
        (true, "`r`.`p` >= 9223372036854775807"),
        (true, "`r`.`p` >= ?"),
        (true, "`r`.`p` <= CHAR_LENGTH('')"),
        (true, "`r`.`p` >= ABS((-127))"),
        (true, "`r`.`p` <= COALESCE(NULL, 0)"),
        (true, "`r`.`p` <= (5 - 5)"),
        (true, "`r`.`p` <= `t`.`p`"),
        (true, "NOT (`t`.`p` < `r`.`p`)"),
        (true, "`r`.`p` <= (1 + 2 + `r`.`w`)"),
        (false, "`r`.`p` < `t`.`p`"),
        (false, "`r`.`p` < CHAR_LENGTH('')"),
        (false, "`r`.`p` < ?"),
        (false, "`r`.`p` >= 0"),
        (false, "0 <= `r`.`p`"),
        (false, "`r`.`p` > 0"),
        (false, "NOT (`r`.`p` >= 0)"),
        (false, "`r`.`p` <= 1"),
        (false, "`r`.`p` <= 128"),
        (false, "`r`.`p` >= 2154"),
        (false, "`r`.`p` <= 2154.5"),
        (false, "`r`.`p` >= 126.5"),
        (false, "`r`.`p` >= (-127)"),
        (false, "`r`.`p` <= CAST(1.5 AS DECIMAL(12, 0))"),
        (false, "`r`.`p` <= '0'"),
        (false, "`r`.`p` <= DATE '9999-12-31'"),
    ] {
        let on = format!("(`r`.`k` <> `t`.`k`) OR ((`r`.`k` = `t`.`w`) AND ({bound}))");
        let sql = format!("SELECT `t`.`k` AS `k` FROM `t` AS `t` JOIN `r` AS `r` ON {on}");
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
    // A constant of the nullable side of an outer join is one in the rows of that side alone.
    let one = "WITH `d` AS (SELECT `s`.`id` AS `id`, 1 AS `one` FROM `s`)";
    let on = "((`r`.`k` <=> `d`.`one`) AND (`r`.`p` = 1)) AND (`r`.`id` > 2)";
    for (again, joins) in [
        (true, "`t` LEFT JOIN `d` ON `d`.`id` = `t`.`id`"),
        (true, "`d` RIGHT JOIN `t` ON `d`.`id` = `t`.`id`"),
        (false, "`t` JOIN `d` ON `d`.`id` = `t`.`id`"),
        (false, "`d` LEFT JOIN `t` ON `d`.`id` = `t`.`id`"),
    ] {
        let sql = format!("{one} SELECT 1 FROM {joins} LEFT JOIN `r` ON {on}");
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
    // An IN over a query is a test of that query in a select list too, unlike an `=`.
    let read = "(SELECT `r`.`n` AS `n` FROM `r` WHERE (`r`.`k` = 1) AND (`r`.`id` > `t`.`id`))";
    for (again, test) in [(true, "IN"), (true, "NOT IN"), (false, "=")] {
        let sql = format!("SELECT `t`.`n` {test} {read} AS `f` FROM `t` AS `t`");
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
    // A relation that MySQL keeps is a table, also where its column reads none.
    let read = "((`r`.`k` = `c`.`n`) AND (`r`.`p` = 1)) AND (`r`.`id` > 2)";
    for (again, relation) in [
        (true, "SELECT COUNT(*) AS `n` FROM `t`"),
        (true, "SELECT 1 AS `n` UNION ALL SELECT 2 AS `n`"),
        (true, "SELECT 1 AS `n` FROM `t` LIMIT 1"),
        (false, "SELECT 1 AS `n`"),
    ] {
        let sql = format!("WITH `c` AS ({relation}) SELECT 1 FROM `c` JOIN `r` ON {read}");
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
    // Each read of all its rows is a table by itself.
    let kept = "WITH `c` AS (SELECT `k` AS `k`, COUNT(*) AS `n` FROM `t` GROUP BY `k`)";
    let rows = "(SELECT * FROM `c` LIMIT 18446744073709551615)";
    for (again, test) in [(true, "`x`.`n` > 2"), (false, "`y`.`n` > 2")] {
        let on = format!("((`x`.`k` = `y`.`k`) AND (`x`.`n` = 3)) AND ({test})");
        let sql = format!("{kept} SELECT 1 FROM {rows} AS `x` JOIN {rows} AS `y` ON {on}");
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
    // The comparison that keeps a test over a query apart from the others tests no column.
    let exists = "EXISTS (SELECT 1 FROM `s` WHERE `t`.`id` = `s`.`k`)";
    let within = "(`t`.`id` IN (SELECT `s`.`k` AS `k` FROM `s`))";
    for (again, test) in [
        (false, format!("{exists} = 1")),
        (false, format!("{exists} <> 0")),
        (false, format!("{within} <> 0")),
        (true, "((`t`.`id` = 1) AND (`t`.`id` <> 0))".to_owned()),
    ] {
        let sql = format!("SELECT 1 FROM `r` JOIN `t` ON (`t`.`k` = `r`.`id`) AND ({test})");
        assert_eq!(filter_tests(sql.as_bytes()).plans_again(), again, "{sql}");
    }
}

/// Each of the conditions under which MySQL 8.4.13 paired a NULL with a row by `batched_key_access`
/// turns that off, wherever it stands, and what lost no row beside them does not: b-f02/r3/bka.py.
#[test]
fn mysql_statements_that_may_look_a_null_up_in_batches() {
    let whole = "WITH `p` AS (SELECT `s`.`id` AS `i`, `s`.`a` AS `sa`, `u`.`a` AS `ua`, `u`.`g` AS `ug`, `u`.`a` IS NULL AS `none` FROM `s` CROSS JOIN `u`)";
    for (batched, on) in [
        (true, "(`u`.`a` = `s`.`a`) OR (`u`.`a` IS NULL)"),
        (true, "(`s`.`a` = `u`.`a`) OR (`u`.`a` <=> NULL)"),
        (
            true,
            "(`u`.`a` = `s`.`a`) OR ((`u`.`a` IS NULL) AND (`s`.`a` IS NULL))",
        ),
        (
            true,
            "(`u`.`a` = `s`.`a`) OR ((`u`.`a` IS NULL) AND (`u`.`g` > 3))",
        ),
        (true, "(`u`.`a` = `s`.`a`) OR (`u`.`a` = NULLIF(1, 1))"),
        (true, "(`u`.`a` = `s`.`a`) OR (`u`.`a` <=> `s`.`a`)"),
        (
            true,
            "(`u`.`a` = `s`.`a`) AND ((`u`.`b` = `s`.`b`) OR (`u`.`b` IS NULL))",
        ),
        (true, "NOT ((`u`.`a` <> `s`.`a`) AND (`u`.`a` IS NOT NULL))"),
        (
            true,
            "(`u`.`a` = (SELECT MAX(`z`.`a`) FROM `z` WHERE `z`.`id` = `s`.`id`)) OR (`u`.`a` IS NULL)",
        ),
        (
            true,
            "(`u`.`a` = `s`.`a`) OR (`u`.`a` = (CASE WHEN (1 = 1) THEN NULL ELSE 5 END))",
        ),
        (false, "`u`.`a` = `s`.`a`"),
        (false, "(`u`.`a` = `s`.`a`) AND (`u`.`g` IS NULL)"),
        (false, "(`u`.`a` = `s`.`a`) OR (`u`.`g` IS NOT NULL)"),
        (
            false,
            "((`u`.`a` = `s`.`a`) OR (`u`.`g` = 1)) AND (`s`.`a` IS NOT NULL)",
        ),
        (false, "(`u`.`a` = `s`.`a`) OR (`u`.`a` = `s`.`b`)"),
        (false, "(`u`.`a` = `s`.`a`) OR (`u`.`a` = 'IS NULL')"),
        (false, "(`u`.`a` = `s`.`a`) OR (`u`.`a` = ?)"),
    ] {
        for sql in [
            format!("SELECT 1 FROM `s` LEFT JOIN `u` ON ({on}) AND (`u`.`g` > 0)"),
            format!("SELECT 1 FROM `s` WHERE NOT EXISTS (SELECT 1 FROM `u` WHERE {on})"),
            format!("SELECT `s`.`id`, (SELECT COUNT(*) FROM `u` WHERE {on}) AS `n` FROM `s`"),
        ] {
            assert_eq!(
                filter_tests(sql.as_bytes()).looks_none_up(),
                batched,
                "{sql}"
            );
        }
    }
    // MySQL merges a relation that computes the test, or gives the constant.
    for (batched, from) in [
        (true, "`p` WHERE (`p`.`ua` = `p`.`sa`) OR `p`.`none`"),
        (false, "`p` WHERE (`p`.`ua` = `p`.`sa`) OR (`p`.`ug` = 1)"),
        (
            true,
            "`p` JOIN (SELECT CAST(NULL AS SIGNED) AS `v`) AS `n` ON (`p`.`ua` = `p`.`sa`) OR (`p`.`ua` = `n`.`v`)",
        ),
    ] {
        let sql = format!("{whole} SELECT `p`.`i` FROM {from}");
        assert_eq!(
            filter_tests(sql.as_bytes()).looks_none_up(),
            batched,
            "{sql}"
        );
    }
}

/// Nine relations that MySQL stores and one more, joined in one SELECT after its merges, and no test
/// over a query beside them: the depth falls with all that the SELECT joins.
#[test]
fn mysql_statements_that_join_many_stored_relations() {
    let grouped = "SELECT `t`.`k` AS `k` FROM `t` AS `t` GROUP BY `t`.`k`";
    // `c0` to `c8`, each `body`, and one that reads them by these JOINs.
    let query = |body: &str, joins: &[&str], rest: &str| {
        let ctes = |at| format!("`c{at}` AS ({body})");
        let ctes: Vec<_> = (0..=joins.len()).map(ctes).collect();
        let join =
            |(at, join): (usize, &&str)| format!(" {join} `c{0}` ON `c{0}`.`k` = `c0`.`k`", at + 1);
        let joins: String = joins.iter().enumerate().map(join).collect();
        format!(
            "WITH {} SELECT `c0`.`k` AS `k` FROM `c0`{joins}{rest}",
            ctes.join(", ")
        )
    };
    let inner = ["JOIN"; 19];
    let left = ["LEFT JOIN"; 12];
    let exists = "EXISTS (SELECT 1 FROM `r` AS `r` WHERE `r`.`k` = `t`.`k`)";
    let tested = grouped.replace(" GROUP", &format!(" WHERE {exists} GROUP"));
    let within = "SELECT `a`.`k` AS `k` FROM `c0` AS `a` JOIN `c0` AS `b` ON `a`.`k` = `b`.`k`";
    let first = |joins: usize| [&["RIGHT JOIN"][..], &inner[..joins]].concat();
    let nest = |stored: usize| query(grouped, &inner[..stored - 1], "");
    let plain = " JOIN `r` ON `r`.`k` = `c0`.`k`";
    for (many, sql) in [
        (0, nest(9)),
        (7, nest(10)),
        (6, nest(11)),
        (5, nest(12)),
        (5, nest(14)),
        (4, nest(15)),
        (4, nest(20)),
        // Any other relation counts beside nine, and none beside eight.
        (7, query(grouped, &inner[..8], plain)),
        (5, query(grouped, &inner[..8], &plain.repeat(3))),
        (0, query(grouped, &inner[..7], &plain.repeat(3))),
        (7, query(grouped, &[&inner[..8], &left[..1]].concat(), "")),
        (4, query(grouped, &[&inner[..8], &left[..]].concat(), "")),
        // MySQL has one place alone for a relation that is the empty side by itself.
        (0, query(grouped, &left, "")),
        (0, query(grouped, &[&inner[..7], &left[..]].concat(), "")),
        (0, query(grouped, &["RIGHT JOIN"; 12], "")),
        (0, query(grouped, &first(7), plain)),
        (7, query(grouped, &first(8), "")),
        // MySQL stores each of these, and merges the others.
        (
            7,
            query(
                "SELECT DISTINCT `t`.`k` AS `k` FROM `t` AS `t`",
                &inner[..9],
                "",
            ),
        ),
        (
            7,
            query(
                "SELECT `t`.`k` AS `k` FROM `t` AS `t` LIMIT 3",
                &inner[..9],
                "",
            ),
        ),
        (
            7,
            query(
                "SELECT ROW_NUMBER() OVER (ORDER BY `t`.`k`) AS `k` FROM `t` AS `t`",
                &inner[..9],
                "",
            ),
        ),
        (
            7,
            query(
                "SELECT `t`.`k` AS `k` FROM `t` AS `t` UNION ALL SELECT `r`.`k` AS `k` FROM `r` AS `r`",
                &inner[..9],
                "",
            ),
        ),
        (
            0,
            query(
                "SELECT `t`.`k` AS `k` FROM `t` AS `t` WHERE `t`.`k` > 1",
                &inner,
                "",
            ),
        ),
        // Those of a relation that it merges count for the reader, also where that is the empty side.
        (
            7,
            format!(
                "WITH `c0` AS ({grouped}), `d` AS ({within}), `e` AS (SELECT `d`.`k` AS `k` FROM `d` JOIN `d` AS `f` ON `d`.`k` = `f`.`k`), `g` AS (SELECT `e`.`k` AS `k` FROM `e` JOIN `e` AS `f` ON `e`.`k` = `f`.`k`) SELECT `g`.`k` AS `k` FROM `g` JOIN `c0` ON `g`.`k` = `c0`.`k` JOIN `c0` AS `x` ON `g`.`k` = `x`.`k`"
            ),
        ),
        (
            7,
            format!(
                "SELECT `t`.`k` AS `k` FROM `t` AS `t` LEFT JOIN ({}) AS `n` ON `n`.`k` = `t`.`k`",
                nest(9)
            ),
        ),
        (
            0,
            format!(
                "SELECT `t`.`k` AS `k` FROM `t` AS `t` LEFT JOIN ({}) AS `n` ON `n`.`k` = `t`.`k`",
                nest(8)
            ),
        ),
        (
            7,
            query(
                grouped,
                &[],
                &format!(" LEFT JOIN ({}) AS `n` ON `n`.`k` = `c0`.`k`", nest(9)),
            ),
        ),
        (
            0,
            query(
                grouped,
                &inner[..7],
                " LEFT JOIN (SELECT `c1`.`k` AS `k` FROM `c1` WHERE `c1`.`k` > 1) AS `n` ON `n`.`k` = `c0`.`k`",
            ),
        ),
        (
            0,
            format!(
                "WITH `c0` AS ({grouped}), `d` AS ({within} LIMIT 9), `e` AS (SELECT `d`.`k` AS `k` FROM `d` JOIN `d` AS `f` ON `d`.`k` = `f`.`k`) SELECT `e`.`k` AS `k` FROM `e` JOIN `c0` ON `e`.`k` = `c0`.`k`"
            ),
        ),
        // MySQL has given wrong rows beside a test over a query, wherever it stands.
        (
            0,
            query(
                grouped,
                &inner[..9],
                &format!(" WHERE {}", exists.replace("`t`", "`c0`")),
            ),
        ),
        (
            0,
            query(
                grouped,
                &inner[..9],
                " WHERE `c0`.`k` NOT IN (SELECT `r`.`k` AS `k` FROM `r` AS `r`)",
            ),
        ),
        (0, query(&tested, &inner[..9], "")),
        (
            0,
            query(
                grouped,
                &inner[..9],
                &format!(" JOIN LATERAL ({grouped}) AS `l` ON TRUE"),
            ),
        ),
        (7, query(grouped, &inner[..9], " WHERE `c0`.`k` IN (1, 2)")),
        (
            7,
            query(
                grouped,
                &inner[..9],
                " WHERE `c0`.`k` = (SELECT MAX(`r`.`k`) AS `k` FROM `r` AS `r`)",
            ),
        ),
    ] {
        let many = Some(many).filter(|depth| *depth > 0);
        assert_eq!(joins_many(sql.as_bytes()), many, "{sql}");
        let hint = mysql_hint(MysqlNeeds::default().read_in(sql.as_bytes()));
        assert_eq!(
            hint.contains(",block_nested_loop=off"),
            many.is_some(),
            "{sql}"
        );
        // With the hint or without it.
        let hinted = sql.replacen(
            "SELECT `c0`",
            "SELECT /*+ SET_VAR(optimizer_search_depth=4) EXISTS */ `c0`",
            1,
        );
        assert_eq!(joins_many(hinted.as_bytes()), many, "{hinted}");
    }
}

/// MySQL loses `first = column` in a test within a subquery where the first side reads a row beyond the
/// query that holds the test, and the comparison is none that it stores the test under.
/// A test within a subquery needs no switch where each condition of the subqueries compares a column of a
/// table with one of a row around it or with a literal. MySQL 8.4.13 lost comparisons of so many other
/// forms that every other one turns `materialization` off.
#[test]
fn mysql_statements_that_may_lose_a_comparison_of_a_stored_test() {
    let ctes = "WITH `p` AS (SELECT `t`.`k` AS `k`, `t`.`n` + 1 AS `n`, 1 AS `one` FROM `app`.`t` AS `t` WHERE `t`.`k` > 2), \
        `q` AS (SELECT `p`.`k` AS `k`, `p`.`n` AS `n`, `p`.`one` AS `one` FROM `p` AS `p`), \
        `bare` AS (SELECT `k` AS `k`, `n` + 1 AS `n` FROM `app`.`t` WHERE `k` > 2), \
        `every` AS (SELECT * FROM `bare` LIMIT 9), \
        `odd` AS (SELECT `t`.`k` AS `k` FROM `app`.`t` AS `t` WHERE `t`.`k` = `t`.`n`), \
        `few` AS (SELECT `t`.`k` AS `k`, COUNT(*) AS `n` FROM `app`.`t` AS `t` WHERE `t`.`k` + 1 = 3 GROUP BY `t`.`k`)";
    let test = |on: &str| format!("NOT EXISTS (SELECT 1 FROM `app`.`r` AS `x` WHERE {on})");
    let within = |tests: &str| {
        format!(
            "{ctes} SELECT 1 FROM `app`.`o` AS `o` WHERE EXISTS (SELECT 1 FROM `q` AS `z` WHERE (`z`.`k` = `o`.`k`) AND {tests})"
        )
    };
    let key = "(`x`.`k` = `o`.`id`)";
    let first = "(COALESCE(`x`.`n`, `o`.`k`) = `x`.`k`)";
    let plain = [
        key,
        "`z`.`k` <> `x`.`k`",
        "((`x`.`k` = `z`.`k`) AND (`o`.`k` >= `x`.`n`)) AND `x`.`d` < `o`.`d`",
        "`x`.`k` = `z`.`k` AND `x`.`n` = (-CAST(1 AS SIGNED))",
        "`x`.`k` = `z`.`k` AND _binary'a' <> `x`.`s` AND `x`.`t` = 'a' COLLATE utf8mb4_0900_bin",
        "`x`.`k` IN (SELECT `y`.`k` AS `k` FROM `q` AS `y`) AND `x`.`k` = `z`.`k`",
        "`o`.`k` NOT IN (SELECT `y`.`k` FROM `few` AS `y` WHERE `y`.`k` > `x`.`k`)",
        "EXISTS (SELECT 1 FROM `bare` AS `y` WHERE `y`.`k` = `x`.`k`)",
        "EXISTS (SELECT 1 FROM `every` WHERE `every`.`k` = `x`.`k`)",
    ];
    for on in plain {
        assert!(!stores_tests(within(&test(on)).as_bytes()), "{on}");
    }
    for on in [
        first,
        "`x`.`k` = COALESCE(`x`.`n`, `o`.`k`)",
        "(`x`.`n` + `z`.`k`) = `x`.`k`",
        "NOT ((`x`.`n` * `o`.`k`) <> `x`.`k`)",
        "NOT (`o`.`k` <> `x`.`k`)",
        "((`o`.`k` = `x`.`k`) OR (`x`.`n` IS NULL))",
        "`x`.`b` = (`o`.`k` = `x`.`k`)",
        "(`o`.`k` = `x`.`k`) IS NOT NULL",
        "(CASE WHEN `x`.`b` THEN `o`.`k` = `x`.`k` ELSE `x`.`b` END)",
        "`x`.`s` COLLATE utf8mb4_0900_bin = `o`.`s` COLLATE utf8mb4_0900_bin",
        "CAST(`x`.`n` AS SIGNED) = `z`.`k`",
        "`x`.`k` <=> `z`.`k`",
        "`x`.`k` = `x`.`n`",
        "`z`.`k` = `o`.`k`",
        "`o`.`k` = 1",
        "`x`.`b`",
        "`x`.`k` IN (1, 2)",
        "`x`.`k` BETWEEN 1 AND `o`.`k`",
        "LEFT(`x`.`s`, 1) = `o`.`s`",
        "`x`.`k` = (SELECT 1)",
        "(`x`.`k` + 1) IN (SELECT `y`.`k` FROM `app`.`r` AS `y`)",
        "(`x`.`k` IN (SELECT `y`.`k` FROM `app`.`r` AS `y`)) <> 0",
        // A column that a relation computes, of the query around or of the test, also behind another one.
        "`x`.`n` = `z`.`one`",
        "`z`.`n` = `x`.`k`",
        "`x`.`k` IN (SELECT `y`.`one` FROM `q` AS `y`)",
        "`z`.`one` NOT IN (SELECT `y`.`k` FROM `q` AS `y`)",
        "EXISTS (SELECT 1 FROM `few` AS `y` WHERE `y`.`n` = `x`.`k`)",
        "EXISTS (SELECT 1 FROM (SELECT 1 AS `k` FROM `app`.`r` AS `s`) AS `y` WHERE `y`.`k` = `x`.`k`)",
        "EXISTS (SELECT 1 FROM `bare` AS `y` WHERE `y`.`n` = `x`.`k`)",
        "EXISTS (SELECT 1 FROM `every` WHERE `every`.`n` = `x`.`k`)",
        // A condition of a relation that MySQL merges into the test.
        "EXISTS (SELECT 1 FROM `odd` AS `y` WHERE `y`.`k` = `x`.`k`)",
        "EXISTS (SELECT 1 FROM `app`.`r` AS `y` INNER JOIN `app`.`r` AS `w` ON `w`.`k` = `y`.`k` WHERE `y`.`k` = `x`.`k`)",
        "EXISTS (SELECT 1 FROM `app`.`r` AS `y` WHERE `y`.`k` = `x`.`k` GROUP BY `y`.`n`)",
    ] {
        for on in [format!("{on} AND {key}"), format!("({key} AND {on})")] {
            let sql = within(&test(&on));
            assert!(stores_tests(sql.as_bytes()), "{on}");
        }
    }
    let shown = |test: &str| format!("SELECT {test} AS `v` FROM `app`.`o` AS `o`");
    let count = |on: &str, inner: &str| {
        shown(&format!(
            "(SELECT COUNT(*) FROM `app`.`i` AS `z` WHERE {on} AND {inner})"
        ))
    };
    let holds = "WITH `p` AS (SELECT `t`.`k` AS `k`, EXISTS (SELECT 1 FROM `app`.`r` AS `x` WHERE `x`.`k` = `t`.`k`) AS `b` FROM `app`.`t` AS `t`) SELECT 1 FROM `app`.`o` AS `o` WHERE";
    let whole = holds.replace("SELECT `t`", "SELECT DISTINCT `t`");
    for (stored, sql) in [
        // No test within a subquery.
        (false, shown(&test(first))),
        (
            false,
            format!(
                "{ctes} {}",
                shown(&format!("{} AND {}", test(first), test(key)))
            ),
        ),
        // An operand of a set operation is no subquery, and a derived table is a part of its reader.
        (
            false,
            format!("({one}) UNION ALL ({one})", one = shown(&test(first))),
        ),
        (
            false,
            format!(
                "SELECT `y`.`v` AS `v` FROM ({}) AS `y`",
                shown(&test(first))
            ),
        ),
        // One in a subquery that is no test, and in a derived table of a test.
        (
            false,
            count("`z`.`k` = `o`.`k`", &test("`x`.`k` = `z`.`k`")),
        ),
        (true, count("`z`.`k` = `o`.`k`", &test(first))),
        (
            true,
            count("`z`.`k` + 1 = `o`.`k`", &test("`x`.`k` = `z`.`k`")),
        ),
        (
            true,
            within(&format!(
                "NOT EXISTS (SELECT 1 FROM (SELECT `x`.`k` AS `k` FROM `r` AS `x` WHERE {first}) AS `y` WHERE `y`.`k` = `o`.`k`)"
            )),
        ),
        // One in a relation that a test reads, and in one that MySQL keeps apart.
        (
            true,
            format!("{holds} EXISTS (SELECT 1 FROM `p` AS `z` WHERE `z`.`k` + 1 = `o`.`k`)"),
        ),
        (
            true,
            format!(
                "{holds} EXISTS (SELECT 1 FROM `p` AS `z` WHERE `z`.`k` = `o`.`k` AND `z`.`b`)"
            ),
        ),
        (
            false,
            format!("{holds} EXISTS (SELECT 1 FROM `p` AS `z` WHERE `z`.`k` = `o`.`k`)"),
        ),
        (
            false,
            format!("{whole} EXISTS (SELECT 1 FROM `p` AS `z` WHERE `z`.`k` + 1 = `o`.`k`)"),
        ),
    ] {
        assert_eq!(stores_tests(sql.as_bytes()), stored, "{sql}");
    }
}

/// The statements whose hint turns `duplicateweedout` off: MySQL 8.4.13 returned rows twice, or lost
/// some, for statements of each of these forms, and for none of the others.
#[test]
fn mysql_statements_that_may_keep_the_duplicates_of_a_test() {
    let ctes = "WITH `two` AS (SELECT `s`.`k` AS `k` FROM `app`.`t` AS `s` LEFT JOIN `app`.`u` AS `j` ON `j`.`k` = `s`.`k`), \
        `tested` AS (SELECT `k` AS `k` FROM `app`.`t` WHERE EXISTS (SELECT 1 FROM `app`.`u` AS `v` WHERE `v`.`k` = `t`.`k`)), \
        `kept` AS (SELECT DISTINCT `s`.`k` AS `k` FROM `two` AS `s` INNER JOIN `tested` AS `j` ON `j`.`k` = `s`.`k`)";
    let test = |from: &str| format!("EXISTS (SELECT 1 FROM {from} AS `x` WHERE `x`.`k` = `o`.`k`)");
    let (one, not) = (test("`app`.`r`"), format!("NOT {}", test("`app`.`r`")));
    let joined = "EXISTS (SELECT 1 FROM (`app`.`r` AS `x` CROSS JOIN `app`.`u` AS `y`) WHERE `x`.`k` = `o`.`k`)";
    let within = |test: &str| format!("EXISTS (SELECT 1 FROM `app`.`i` AS `o` WHERE {test})");
    let deep = "EXISTS (SELECT 1 FROM `app`.`r` AS `x` WHERE `x`.`k` IN (SELECT `y`.`k` FROM `app`.`u` AS `y`))";
    for (doubles, on) in [
        // Beside a negative test of two tables, or two of one, also with a relation that MySQL merges.
        (true, format!("{one} AND NOT {joined}")),
        (true, format!("NOT {deep} AND {one}")),
        (true, format!("{one} AND NOT {}", test("`two`"))),
        (
            true,
            "`o`.`k` IN (SELECT `x`.`k` FROM `app`.`r` AS `x`) AND `o`.`n` NOT IN (SELECT `x`.`k` FROM `tested` AS `x`)".to_owned(),
        ),
        (
            true,
            format!("{one} AND {not} AND NOT {}", test("`app`.`u`")),
        ),
        (false, format!("{one} AND {not}")),
        (false, format!("{not} AND NOT {joined}")),
        (false, format!("{one} AND NOT {}", test("`kept`"))),
        // Two tables itself, beside a negative test or in a subquery.
        (true, format!("{joined} AND {not}")),
        (true, format!("{one} AND {} AND {not}", test("`app`.`u`"))),
        (true, within(joined)),
        (true, within(&format!("{one} AND {}", test("`app`.`u`")))),
        (
            true,
            format!(
                "(SELECT COUNT(*) FROM `app`.`i` AS `o` WHERE {}) > 1",
                test("`tested`")
            ),
        ),
        (false, joined.to_owned()),
        (false, format!("{one} AND {}", test("`two`"))),
        (false, within(&one)),
        // A test that is compared is a value, and no join answers it.
        (false, format!("({joined} = 1) AND {not}")),
    ] {
        let sql = format!("{ctes} SELECT 1 FROM `app`.`o` AS `o` WHERE {on}");
        assert_eq!(keeps_doubles(sql.as_bytes()), doubles, "{on}");
        let shown = format!("{ctes} SELECT {on} AS `v` FROM `app`.`o` AS `o`");
        assert_eq!(
            keeps_doubles(shown.as_bytes()),
            doubles && (on.contains("AS `o` WHERE") || on.starts_with("(SELECT")),
            "{on}"
        );
        // Two of them beside another table of their own query.
        if on == *joined || on.starts_with(&one) && !on.contains("NOT") {
            let sql = sql.replace(
                "`o` WHERE",
                "`o` INNER JOIN `app`.`t` AS `p` ON `p`.`k` = `o`.`k` WHERE",
            );
            assert_eq!(keeps_doubles(sql.as_bytes()), on != *joined, "{on}");
        }
    }
}

/// The other statements whose hint turns `materialization` off: a query has an EXISTS that MySQL may
/// store under the constant 1, and something else that it then reads from there. MySQL 8.4.13 gave
/// wrong rows for statements of each of these forms.
#[test]
fn mysql_statements_that_may_read_a_stored_test_for_another() {
    let not = |name: &str, on: &str| {
        format!("NOT EXISTS (SELECT 1 FROM `r` AS `{name}` WHERE `{name}`.{on})")
    };
    let within = |tests: &str| {
        format!(
            "SELECT 1 FROM `o` AS `o` WHERE EXISTS (SELECT 1 FROM `i` AS `z` WHERE ((`z`.`k` = `o`.`k`) AND ({tests})))"
        )
    };
    let top = |tests: &str| format!("SELECT 1 FROM `o` AS `o` WHERE {tests}");
    let (x, y) = (not("x", "`d` <= `o`.`d`"), not("y", "`k` <> `o`.`m`"));
    let any = "EXISTS (SELECT 1 FROM `r` AS `w` WHERE `w`.`d` > 3)";
    let read = "(SELECT `q`.`k` AS `k` FROM `p` AS `q`)";
    let (own, key) = (not("y", "`k` <> `z`.`k`"), not("y", "`k` = `z`.`k`"));
    let alone = not("y", "`k` = 3 AND `o`.`k` = 1");
    let value = format!("((`z`.`m` NOT IN {read}) = 1)");
    for (stored, sql) in [
        (true, within(&format!("({x}) AND ({y})"))),
        (true, within(&format!("{x} AND {own}"))),
        (true, within(&format!("{key} AND {any} AND {y}"))),
        (true, within(&format!("{x} AND `o`.`k` IN {read}"))),
        // A row of the subquery, and one around it.
        (
            true,
            within(&format!(
                "{} AND {own}",
                not("x", "`d` = `z`.`d` AND `x`.`k` < `o`.`k`")
            )),
        ),
        // A condition on the query's own row alone.
        (true, top(&format!("{alone} AND {any}"))),
        // The test of a relation that MySQL merges, and one that it keeps.
        (
            true,
            format!(
                "WITH `s` AS (SELECT `t`.`k` AS `k`, `t`.`d` AS `d` FROM `t` AS `t` WHERE {any}) {}",
                top(&format!("EXISTS (SELECT 1 FROM `s` AS `z` WHERE {x})"))
            ),
        ),
        (
            false,
            format!(
                "WITH `s` AS (SELECT DISTINCT `t`.`k` AS `k`, `t`.`d` AS `d` FROM `t` AS `t` WHERE {any}) {}",
                top(&format!("EXISTS (SELECT 1 FROM `s` AS `z` WHERE {x})"))
            ),
        ),
        // One test, and something that is `=` a literal.
        (true, within(&format!("{x} AND (NOT ({any} <> 0))"))),
        (true, within(&format!("{x} AND {value}"))),
        (
            true,
            within(&format!(
                "{any} AND (`z`.`m` + `z`.`k`) = CAST(1 AS SIGNED)"
            )),
        ),
        (true, within(&format!("{x} AND 1 = (`z`.`m` + `z`.`k`)"))),
        (true, within("`o`.`m` > 2 AND (`z`.`m` = `z`.`d`) = TRUE")),
        (true, within(&format!("{own} AND {value}"))),
        (
            true,
            within(&format!("{x} AND (`z`.`k` > 2 OR `z`.`m` IN (2, 1))")),
        ),
        (
            false,
            within(&format!("{x} AND `z`.`m` < 1 AND `z`.`k` >= 1")),
        ),
        (true, within(&format!("{x} AND 1 = `z`.`m`"))),
        (
            true,
            within(&format!("{x} AND `z`.`s` COLLATE utf8mb4_0900_bin = 'a'")),
        ),
        (
            true,
            within(&format!("{x} AND `z`.`m` = (-CAST(1 AS SIGNED))")),
        ),
        (true, within(&format!("{x} AND (-1) = `z`.`m`"))),
        (
            true,
            within(&format!(
                "{x} AND `z`.`s` = CAST(_binary'a' AS CHAR CHARACTER SET utf8mb4)"
            )),
        ),
        (false, within(&format!("{own} AND `z`.`m` = 1"))),
        (
            true,
            format!(
                "SELECT (SELECT COUNT(*) FROM `i` AS `z` WHERE {x} AND {y}) AS `n` FROM `o` AS `o`"
            ),
        ),
        (
            true,
            format!(
                "SELECT `l`.`k` AS `k` FROM `o` AS `o` JOIN LATERAL (SELECT `z`.`k` AS `k` FROM `i` AS `z` WHERE {x} AND {any} ORDER BY `z`.`k` LIMIT 1) AS `l` ON TRUE"
            ),
        ),
        // Two at two depths, one of them, and two that read the query's own row alone or none.
        (
            false,
            top(&format!(
                "EXISTS (SELECT 1 FROM `i` AS `z` WHERE EXISTS (SELECT 1 FROM `i` AS `j` WHERE (`j`.`k` = `z`.`m`) AND {x}) AND (`z`.`k` = `o`.`k`))"
            )),
        ),
        (false, within(&x)),
        (false, within(&format!("{own} AND {key}"))),
        (false, within(&format!("{any} AND {any}"))),
        (false, top(&format!("{x} AND {y}"))),
        // A derived table is a part of the query that reads it.
        (
            false,
            top(&format!(
                "EXISTS (SELECT 1 FROM (SELECT `t`.`k` AS `k` FROM `t` AS `t` WHERE `t`.`k` = `o`.`k`) AS `z`) AND {x}"
            )),
        ),
        (
            true,
            top(&format!(
                "EXISTS (SELECT 1 FROM (SELECT `t`.`k` AS `k` FROM `t` AS `t` WHERE `t`.`k` = 3 AND `o`.`k` = 1) AS `z`) AND {x}"
            )),
        ),
        // One that names no row around it, beside a value: MySQL reads it once.
        (
            false,
            top(&format!("NOT {any} AND ((`o`.`k` IN {read}) = 1)")),
        ),
        // An OR is one condition, and an AND within it none.
        (
            false,
            top(&format!(
                "NOT EXISTS (SELECT 1 FROM `r` AS `x` WHERE ((`o`.`k` IS NULL AND `x`.`k` IS NULL) OR (`x`.`k` = `o`.`k`)) AND `x`.`d` > 3) AND {any}"
            )),
        ),
        (
            true,
            top(&format!(
                "NOT EXISTS (SELECT 1 FROM `r` AS `x` WHERE (`x`.`k` = `o`.`k` OR `x`.`d` > 3) AND (`o`.`m` > 3 AND `x`.`d` > 3)) AND {any}"
            )),
        ),
        // MySQL stores no test of an output or a key.
        (
            false,
            format!(
                "SELECT MIN({alone}) AS `v`, {any} AS `w` FROM `o` AS `o` GROUP BY {alone}, {any}"
            ),
        ),
        // A constant that a relation gives a name.
        (
            true,
            format!(
                "WITH `p` AS (SELECT `t`.`k` AS `k`, 1 AS `one` FROM `t` AS `t`) SELECT 1 FROM `p` AS `o` WHERE {} AND `o`.`one` = `o`.`k`",
                not("x", "`d` > 3 AND `o`.`k` > 2")
            ),
        ),
        // A test that is compared is a value.
        (false, top(&format!("({any} = 1) AND NOT ({any} = 1)"))),
        // The name of a table within the subquery hides one around it.
        (
            false,
            within(&format!("{x} AND {y}")).replace("`i` AS `z`", "`i` AS `o`"),
        ),
    ] {
        assert_eq!(stores_tests(sql.as_bytes()), stored, "{sql}");
    }
}
