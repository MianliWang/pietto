//! Seeded mutations of SQL texts: the converter answers each one without a panic, and each
//! refusal has a code, a detail word and a place inside the text.
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use pietto_import::convert::{Field, Source};
use pietto_import::map::{self, Converted, Refused, UNCONVERTED};

const TEXTS: usize = 10_000;

/// The one table that the statements of [`seeds`] read, as the example contracts describe it.
pub fn sources(dialect: &str) -> Vec<Source> {
    let (name, namespace, relation, integer, columns): (_, _, _, _, &[&str]) = match dialect {
        "postgres" => (
            "lines",
            "app",
            "lines",
            "pg_int8",
            &["order_id", "qty", "unit_cents"],
        ),
        "mysql" => (
            "entries",
            "app",
            "entries",
            "my_bigint",
            &["seq", "delta_cents"],
        ),
        "duckdb" => (
            "visits",
            "arrow",
            "visits",
            "arrow_int64",
            &["wait_minutes"],
        ),
        _ => (
            "events",
            "main",
            "events",
            "sqlite_integer",
            &["id", "occurred_at"],
        ),
    };
    let field = |name: &str, storage: &str, decimal| Field {
        name: name.into(),
        column: name.into(),
        storage: storage.into(),
        decimal,
        nullable: decimal.is_some() || name == "memo",
        collation: None,
        labels: Vec::new(),
    };
    let [text, day, decimal] = match dialect {
        "postgres" => ["pg_text", "pg_date", "pg_numeric"],
        "mysql" => ["my_varchar", "my_date", "my_decimal"],
        "duckdb" => ["arrow_string", "arrow_date32", "arrow_decimal128"],
        _ => ["sqlite_text", "sqlite_date_text", ""],
    };
    let mut fields: Vec<Field> = (columns.iter())
        .map(|name| field(name, integer, None))
        .collect();
    fields.extend([field("memo", text, None), field("due", day, None)]);
    if dialect != "sqlite" {
        fields.push(field("price", decimal, Some((12, 2))));
    }
    vec![Source {
        name: name.into(),
        namespace: namespace.into(),
        relation: relation.into(),
        fields,
        left_out: Some(Vec::new()),
    }]
}

/// (database, statements that convert, the names and values of the mutations)
pub fn seeds(dialect: &str) -> (&'static str, &'static [&'static str], &'static str) {
    match dialect {
        "postgres" => (
            "warehouse",
            &[
                "SELECT l.order_id, COUNT(*) AS n FROM app.lines AS l WHERE l.qty >= 2 GROUP BY l.order_id;",
                "SELECT order_id, qty AS units FROM warehouse.app.lines WHERE (qty > -3 OR qty IS NULL) AND unit_cents <> 0 ORDER BY units DESC NULLS LAST, 1",
                "WITH r(item, amount) AS (SELECT order_id, qty FROM app.lines WHERE qty >= CAST(0 AS pg_catalog.int8)) SELECT item, COUNT(1) AS n, CAST(SUM(CAST(amount AS BIGINT)) AS BIGINT) AS total FROM r GROUP BY 1 ORDER BY 2 DESC",
                "WITH a AS (SELECT qty FROM app.lines), b AS (SELECT qty AS k FROM a WHERE qty > 0) SELECT x.k, y.qty FROM b AS x LEFT JOIN app.lines AS y ON x.k = y.qty",
                "SELECT order_id, extract(year from due) AS y, avg(price * (1 - 0.05)) AS mean, sum(CASE WHEN memo LIKE 'a%' THEN price ELSE 0 END) AS s FROM app.lines WHERE due < date '1996-01-31' + interval '1' month AND qty BETWEEN 1 AND 9 AND memo NOT IN ('x', 'y') GROUP BY order_id, extract(year from due) HAVING count(*) > 1 ORDER BY s DESC, 2 LIMIT 3",
                "SELECT a.qty, b.memo FROM app.lines a, app.lines b, app.lines c WHERE (a.qty = b.qty AND a.memo = 'x') OR (a.qty = b.qty AND b.memo = 'y') AND c.qty = b.order_id",
                "SELECT order_id FROM app.lines l WHERE EXISTS (SELECT 1 FROM app.lines k WHERE k.qty = l.qty AND k.due > l.due) AND l.qty IN (SELECT unit_cents FROM app.lines) AND price > (SELECT avg(price) FROM app.lines)",
                "SELECT k, sum(n) OVER (PARTITION BY m ORDER BY k ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM (SELECT qty AS k, order_id AS m, count(*) FROM app.lines GROUP BY qty, order_id) AS t (k, m, n)",
                "SELECT DISTINCT qty, -price AS p, coalesce(memo, substring(memo from 1 for 2)) AS c FROM app.lines UNION ALL SELECT order_id, price, 'x' FROM app.lines ORDER BY 1 LIMIT 5",
                "SELECT a.order_id, MIN(b.qty) AS low, MAX(b.qty) AS high FROM app.lines a INNER JOIN app.lines b ON a.order_id = b.order_id AND a.qty = b.qty GROUP BY a.order_id",
            ],
            "app.lines order_id qty unit_cents warehouse pg_catalog.int8 $1 \"qty\" \"Größe\"",
        ),
        "mysql" => (
            "app",
            &[
                "SELECT e.seq, e.delta_cents AS amount FROM app.entries AS e WHERE e.seq >= -5",
                "SELECT delta_cents, COUNT(*) AS n, COUNT(seq) AS m FROM app.entries GROUP BY delta_cents",
                "SELECT a.seq AS k, COUNT(*) AS n FROM app.entries AS a LEFT JOIN app.`entries` AS b ON a.seq = b.seq GROUP BY a.seq",
                "SELECT seq, year(due) AS y, avg(price * (1 - 0.05)) AS mean, sum(price) / count(*) AS s FROM app.entries WHERE due < date '1996-01-31' + interval 1 month AND seq BETWEEN 1 AND 9 AND memo LIKE 'a%' GROUP BY seq, year(due) HAVING count(*) > 1 ORDER BY s DESC, 2 LIMIT 3",
                "SELECT a.seq AS s, b.memo AS m FROM app.entries a, app.entries b WHERE (a.seq = b.seq AND a.memo = 'x') OR (a.seq = b.seq AND NOT b.memo = \"y\")",
                "SELECT seq FROM app.entries e WHERE NOT EXISTS (SELECT 1 FROM app.entries k WHERE k.seq = e.delta_cents) AND e.seq NOT IN (SELECT delta_cents FROM app.entries)",
                "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ seq FROM app.entries",
            ],
            "app.entries seq delta_cents `seq` utc_date e.utc_date sounds 1e3",
        ),
        "duckdb" => (
            "arrow",
            &[
                "SELECT wait_minutes AS minutes FROM visits WHERE wait_minutes >= -3 OR wait_minutes IS NULL",
                "SELECT wait_minutes AS k, COUNT(*) AS n, CAST(SUM(wait_minutes) AS BIGINT) AS total FROM visits GROUP BY 1 ORDER BY 2 DESC NULLS LAST\n-- Generated by example\n",
                "SELECT wait_minutes AS k, count(DISTINCT memo) AS n, sum(price) AS p FROM visits WHERE due >= date '1996-03-31' - interval '1 month' AND memo LIKE 'a%' GROUP BY wait_minutes HAVING count(*) > 1 ORDER BY n DESC LIMIT 3",
                "WITH a AS (SELECT wait_minutes AS k FROM visits), b AS (SELECT DISTINCT k FROM a) SELECT a.k, rank() OVER (ORDER BY b.k DESC) AS r FROM a, b WHERE a.k = b.k",
                "SELECT a.wait_minutes AS k, COUNT(b.wait_minutes) AS n FROM visits a JOIN visits b ON a.wait_minutes = b.wait_minutes GROUP BY 1",
            ],
            "visits wait_minutes region minutes HUGEINT \"visits\" :: summarize",
        ),
        _ => (
            "main",
            &[
                "SELECT id, occurred_at FROM main.events",
                "SELECT id, CASE WHEN id > 3 THEN 'a' ELSE memo END AS m, count(*) AS n FROM main.events WHERE due > '1996-02-29' AND id IN (1, 2) GROUP BY id, 2 HAVING max(occurred_at) > 2 ORDER BY n DESC LIMIT 4",
                "SELECT e.id AS \"key\" FROM main.events AS e WHERE (e.id < 7 AND e.id != 3) OR e.occurred_at IS NOT NULL",
            ],
            "main.events id occurred_at isnull rowid \"id\" [id]",
        ),
    }
}

const WORDS: &str = "SELECT FROM WHERE GROUP BY ORDER HAVING LIMIT OFFSET FETCH DISTINCT ALL AS ON \
    USING JOIN LEFT RIGHT FULL CROSS NATURAL LATERAL UNION EXCEPT INTERSECT VALUES WITH RECURSIVE \
    AND OR NOT NULL IS IN LIKE BETWEEN EXISTS CASE WHEN THEN ELSE END CAST EXTRACT YEAR SUBSTRING \
    INTERVAL DATE COUNT SUM AVG MIN MAX COALESCE OVER PARTITION FILTER NULLS FIRST LAST ASC DESC \
    TRUE FALSE FOR UPDATE INTO DELETE INSERT CREATE ( ) ( ) , , . ; = == <> != < <= > >= + - * / \
    % || * 0 1 2 9223372036854775807 9223372036854775808 1.5 1e999 'text' 'it''s' '' \"\" -- /* */ \
    /*! {{ }} # ? : @ \\ é \u{a0} \u{b} \r \0";

/// xorshift64*
pub struct Random(pub u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % limit
    }
}

pub fn mutated(random: &mut Random, seeds: &[&str], names: &str) -> String {
    let words: Vec<&str> = WORDS.split(' ').chain(names.split(' ')).collect();
    let mut tokens: Vec<&str> = Vec::new();
    let text = seeds[random.below(seeds.len())];
    for part in text.split_inclusive([' ', '(', ')', ',', '\n']) {
        let (word, end) = part.split_at(part.len() - 1);
        tokens.extend(if part.ends_with([' ', '(', ')', ',', '\n']) {
            [word, end]
        } else {
            [part, ""]
        });
    }
    for _ in 0..=random.below(4) {
        let (at, other) = (random.below(tokens.len()), random.below(tokens.len()));
        let word = words[random.below(words.len())];
        match random.below(7) {
            0 => tokens[at] = "",
            1 => tokens[at] = tokens[other],
            2 => tokens.swap(at, other),
            3 => tokens[at] = word,
            4 => tokens.splice(at..at, [" ", word, " "]).for_each(drop),
            5 => tokens.splice(at..at, ["\n"]).for_each(drop),
            _ => {
                let (from, to) = (at.min(other), at.max(other));
                let copy = tokens[from..to].to_vec();
                tokens.splice(at..at, copy).for_each(drop);
            }
        }
    }
    tokens.concat()
}

pub fn convert(
    dialect: &str,
    sql: &str,
    sources: &[Source],
    database: &str,
) -> Result<Converted, Refused> {
    map::convert(sql, sources, "report", dialect, database, &[], &[])
}

#[test]
fn every_mutated_text_converts_or_is_refused_at_a_place_of_its_own() {
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let (sources, (database, seeds, names)) = (sources(dialect), seeds(dialect));
        for sql in seeds {
            let made = convert(dialect, sql, &sources, database);
            assert!(made.is_ok(), "{:?}: {sql}", made.unwrap_err().refusals);
        }
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        let mut converted = 0;
        for _ in 0..TEXTS {
            let sql = mutated(&mut random, seeds, names);
            let refused = match convert(dialect, &sql, &sources, database) {
                Ok(candidate) => {
                    converted += 1;
                    let first = &candidate.certificates[0];
                    assert!(first.pietto.0 > (0, 0) && first.pietto.0 < first.pietto.1);
                    continue;
                }
                Err(refused) => refused,
            };
            let draft = refused.draft.as_deref();
            assert!(draft.is_none_or(|text| text.contains("...")), "{sql:?}");
            // The draft has a comment for each refusal.
            for refusal in draft.iter().flat_map(|_| &refused.refusals) {
                let at = refusal
                    .span
                    .unwrap_or_else(|| panic!("{refusal:?}: {sql:?}"));
                let comment = format!("{UNCONVERTED} {}:{} ", at.start.line, at.start.column);
                let found = draft.is_some_and(|text| text.contains(&comment));
                assert!(
                    found,
                    "{refusal:?} is not in the draft of {sql:?}\n{}",
                    draft.unwrap()
                );
            }
            let refusal = refused.refusals[0].clone();
            // The word of a panic in the parser or the converter.
            assert_ne!(refusal.word, "sql_parser", "{sql:?}");
            let report = refusal.report(dialect);
            let report = report.unwrap_or_else(|| panic!("{refusal:?} has no report: {sql:?}"));
            // Only a text without a statement has no place of its own.
            assert!(
                refusal.word == "sql_empty"
                    || refusal.span.is_some() && refusal.construct.is_some(),
                "{refusal:?}: {sql:?}"
            );
            let lines: Vec<&str> = sql.split('\n').collect();
            assert!(report.start <= report.end, "{report:?}: {sql:?}");
            for (line, column) in [report.start, report.end] {
                let text = lines.get(line as usize - 1);
                let width = text.map(|text| text.chars().count() as u64);
                assert!(
                    width.is_some_and(|width| (1..=width + 1).contains(&column)),
                    "{report:?}: {sql:?}"
                );
            }
        }
        assert!(converted > TEXTS / 100, "{dialect}: {converted}");
    }
}
