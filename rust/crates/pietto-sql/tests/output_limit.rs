//! The single-file output limit over the oracle ScriptIRs of `tests/fixtures/ir.jsonl`: an
//! emission whose artifacts hold exactly the limit is unchanged, and one byte less refuses the
//! whole file at the relation that passes the limit. Then the limits of the servers, as the
//! text of a statement has them, and the places at which MySQL confuses its bound values.

use pietto_ir::ir::model::{FileRelationsIR, ScriptIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, lookup, parse};
use pietto_sql::sql::model::SqlResult;
use pietto_sql::sql::mysql::{emit_mysql_sql, emit_mysql_sql_within};
use pietto_sql::sql::postgres::{OUTPUT_LIMIT_BYTES, emit_postgres_file_within, emit_postgres_sql};
use pietto_sql::sql::render::{SqlErrorKind, SqlResultOf, expression, statement, value_error};
use pietto_sql::sql::server_limits::{
    Excess, MAX_NESTING, MAX_NODES, MAX_WINDOWS, Size, excess, outgrows_jit, plans_again, size,
    value_spaces,
};
use pietto_sql::sql::sqlite::{emit_sqlite_sql, emit_sqlite_sql_within};
use pietto_sql::sql::sqlite_parser::parser_depth;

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
        |script, limit| emit_sqlite_sql_within(script, None, limit),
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
60 60 6 0 6 SELECT "v" + "v" AS "v" FROM @ | SELECT "v" AS "v" FROM @ ORDER BY "v" IS NULL, "v"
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

/// PostgreSQL compiles every expression of a statement, each once where it computes it.
#[test]
fn the_total_is_of_all_expressions() {
    for (nodes, total, sql) in [
        // 40 more for each SELECT that PostgreSQL computes apart from its reader.
        (
            3,
            46,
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
            46,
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
            72,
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
            170,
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
            130,
            r#"SELECT "a", min("b") OVER (PARTITION BY "a") AS "v", max("b") OVER (PARTITION BY "a") AS "w" FROM "items""#,
        ),
        (
            3,
            135,
            r#"SELECT "a", min("b") OVER (PARTITION BY "a") AS "v", max("b") OVER (ORDER BY "b") AS "w" FROM "items""#,
        ),
        (
            2,
            129,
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
    // Three nodes each.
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
    let wide = columns(300);
    for (held, past) in [
        (sums(436), sums(437)),
        (windows(18), windows(19)),
        (joins("count(*)", 56), joins("count(*)", 57)),
        (subqueries("1", 30), subqueries("1", 31)),
        (distinct(93), distinct(94)),
        (groups(87), groups(88)),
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
    // 3 * 2^n SELECTs.
    let twice = |n| {
        chain(
            n,
            r#"(SELECT "v" FROM @) UNION ALL (SELECT "v" FROM @)"#,
            step,
        )
    };
    for (held, past, limit) in [
        (sum(MAX_NODES), sum(MAX_NODES + 2), Excess::Nodes),
        (
            nested(MAX_NESTING),
            nested(MAX_NESTING + 1),
            Excess::Nesting,
        ),
        (ranks(MAX_WINDOWS), ranks(MAX_WINDOWS + 1), Excess::Windows),
        (twice(13), twice(14), Excess::Copies),
    ] {
        assert_eq!(excess(held.as_bytes(), true), None, "{limit:?}");
        assert_eq!(excess(past.as_bytes(), true), Some(limit));
        // Only the nodes count on PostgreSQL.
        let postgres = (limit == Excess::Nodes).then_some(limit);
        assert_eq!(excess(past.as_bytes(), false), postgres, "{limit:?}");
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
            assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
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
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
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
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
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
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
    }
    // An IN over a query is a test of that query in a select list too, unlike an `=`.
    let read = "(SELECT `r`.`n` AS `n` FROM `r` WHERE (`r`.`k` = 1) AND (`r`.`id` > `t`.`id`))";
    for (again, test) in [(true, "IN"), (true, "NOT IN"), (false, "=")] {
        let sql = format!("SELECT `t`.`n` {test} {read} AS `f` FROM `t` AS `t`");
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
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
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
    }
    // Each read of all its rows is a table by itself.
    let kept = "WITH `c` AS (SELECT `k` AS `k`, COUNT(*) AS `n` FROM `t` GROUP BY `k`)";
    let rows = "(SELECT * FROM `c` LIMIT 18446744073709551615)";
    for (again, test) in [(true, "`x`.`n` > 2"), (false, "`y`.`n` > 2")] {
        let on = format!("((`x`.`k` = `y`.`k`) AND (`x`.`n` = 3)) AND ({test})");
        let sql = format!("{kept} SELECT 1 FROM {rows} AS `x` JOIN {rows} AS `y` ON {on}");
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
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
        assert_eq!(plans_again(sql.as_bytes()), again, "{sql}");
    }
}
