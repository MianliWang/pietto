//! `_project.project_sqlite_emission`'s pure helpers against the oracle (191f0eed).

use pietto_emit::_project::project_sql_emission_suggestions::INTERNAL_CHECK;
use pietto_emit::_project::project_sqlite_emission::{_SUGGESTIONS, _fold, suggestion};
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

/// Replace each complete obsolete SQLite suggestion in a recorded response.
pub(super) fn current_suggestions(text: &str) -> String {
    text
        .replace(
            "Re-emit from the original checked project and contract. If artifact integrity still fails, report this code and detail; do not edit generated SQL, ranges or requirements.",
            INTERNAL_CHECK,
        )
        .replace(
            "Re-emit from the original checked project and emission contract. If this correspondence error persists, report its code and detail; do not edit generated SQL or metadata.",
            INTERNAL_CHECK,
        )
        .replace(
            "Storage kind must be one of: sqlite_integer, sqlite_bool01, sqlite_text, sqlite_real.",
            "Storage kind must be one of: sqlite_integer, sqlite_bool01, sqlite_text, sqlite_real, sqlite_blob, sqlite_date_text, sqlite_timestamp_text_us, sqlite_uuid_blob, sqlite_decimal_integer, sqlite_decimal_text, sqlite_decimal_real, sqlite_instant_text_us, sqlite_instant_integer_us.",
        )
        .replace(
            "SQLite emission reads Int, Text, Bool and Float fields",
            "read only Int, Decimal(p, s) with p at most 18, Text, Bool, Float, Bytes, Date, Timestamp, Instant or UUID fields. A source may declare a field of another type that nothing reads",
        )
        .replace(
            "join sqlite.table sources with inner join or left join on equalities of two fields of one type, Int, Text or Bool, one of the joined source and one of an earlier input, joined with and; right, full, cross and asof JOINs, any reads and relationship matches are not available on SQLite",
            "use cross join without on, or test the inputs that are joined so far in on. An asof join compares fields of one type (Int, Text, Bool, Float, Date, Timestamp or Instant)",
        )
        .replace(
            "SQLite emission admits one source read, or INNER and LEFT JOINs of sources, with where, group by, having, order by, limit and select, and windows over one source read without group by; qualify, distinct, set operations, relation lets and reads of another table or query are not available on SQLite",
            "read or join sqlite.table sources, VALUES relations, tables and queries. Test the rows of a let with capture lines with any(...) instead, such as any(i.k == a.k and i.n > 1 for i in items). For a collected list join the rows and read them flat. Under distinct, select Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant, Duration or UUID values",
        )
        .replace(
            "read one sqlite.table source, or join sqlite.table sources",
            "read a sqlite.table source or a VALUES relation, directly or through other queries",
        )
        .replace(
            "use row_number, rank or dense_rank, count(), or count, min or max of an Int or Float field, or sum of an Int field, over fields of the source, with an inline window, no RANGE offset and no exclude",
            "use a window without RANGE offsets or exclusions, with sum of an Int, Decimal, Float or Duration field, min and max of an Int, Decimal, Float, Date, Timestamp, Instant or Duration field, avg of a Decimal or Duration field, avg of an Int or Float field without a frame or over the frame from unbounded preceding to current row or unbounded following, and other value functions of an Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant or Duration field. Use literals for offsets, positions, bucket counts and defaults, and a default of lag or lead with no more decimal places than the argument",
        )
        .replace(
            "use fields, literals, parameters, comparisons of two values of one type, and, or, not, is None, and Int +, -, *, unary - and abs of fields and Int literals; Float arithmetic, /, %, arithmetic on parameters or aggregates, in, ranges, conditionals, casts and other function calls are not available on SQLite",
            "use comparisons of two values of one type or of two numbers, two of them for an Int or a Decimal between one and a Float, logical and NULL tests, supported scalar calls, +, -, *, / and % of two Int values or of a Decimal and a Decimal or Int value, or +, -, * and / of a Float with a Float or an Int. Add and subtract times and Durations, and multiply or divide a Duration by an Int, without a literal None. Float(x) converts a Decimal. In an aggregate argument use +, - and * of fields and number literals. Compare a Date or Timestamp with the other of the two or with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD HH:MM:SS[.ffffff]), a UUID with one that spells it, and Bytes fields with == or !=. Instead of matches(...) or a like with another pattern use like with a literal pattern, contains, starts_with or ends_with. For round(x) of a Float test the bounds of x. A query that in reads has one column. One that scalar reads has at most one row: aggregate it without group by or give it an order by a unique key and limit 1. Write a number literal in arithmetic with at most 18 digits, the decimal places of the value beside it included",
        )
        .replace(
            "declare Int, Text, Bool or Float parameters, with or without None",
            "declare Int, Text, Bool, Float, Date, Timestamp or UUID parameters, with or without None",
        )
        .replace(
            "declare int_range bounds that keep every operand and result inside signed 64 bits, or keep this expression in check/plan: SQLite turns an Int overflow into a REAL without an error",
            "declare int_range bounds that keep each operand and result inside signed 64 bits and exclude zero from divisors. A count or a sum can be any Int, so compute over it as a Float, as in count() + Float(1.0)",
        )
        .replace(
            "exclude zero from divisors. A count",
            "exclude zero from divisors, or compute over Float(x), whose result is checked as the SQL runs, in a query that this one reads where an aggregate or a window takes the result. A count",
        )
        .replace(
            "group by fields of the source",
            "group by direct Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant, Duration or UUID fields of the relations that this one reads, or by a let that computes a value of such a type",
        )
        .replace(
            "order by fields of the source, or, with group by or an aggregate, by selected keys and aggregates",
            "order by a field, a SELECT output or a calculation of a type other than Bytes. After grouping, use selected outputs",
        )
        .replace(
            "use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field or of Int arithmetic, each over the fields of the source",
            "use count or count_distinct of a value that is not Bytes, min or max of a number, Date, Timestamp, Instant or Duration, avg or sum of an Int, Decimal, Float or Duration, median or quantile of an Int field, a Decimal or a Float, or a group test, filtered count or filtered Int sum. Select first and last of one sqlite.table source in a query where no where, group by or other aggregate reads a computed let. Their value has a type other than Bytes or UUID, and their order and the group by keys cover a unique key of fields declared without None. Select count_distinct of several fields as the only output of a query without group by",
        )
        .replace(
            "in a relation with group by or an aggregate, select group by keys, aggregates and literals",
            "in a relation with group by or an aggregate, select group by keys, aggregates, literals and expressions over them",
        )
        .replace(
            "write a window sum over the frame from unbounded preceding to current row or unbounded following, or omit the frame: SQLite can fail a sliding sum whose every frame fits",
            "write a window sum of a Float over the frame from unbounded preceding to current row or unbounded following, or omit the frame: SQLite keeps the rounding of the rows that leave a sliding frame",
        )
}

/// `suggestion(code, detail)` for every contract code and each SQLite detail, the premise
/// details and a few others (`tests/fixtures/sqlite_suggestions.jsonl`; null where Python raises).
#[test]
fn suggestions_match_oracle() {
    let text = include_str!("fixtures/sqlite_suggestions.jsonl");
    let mut compared = 0;
    for line in text.lines() {
        let Value::Array(record) = loads(&PyStr::from(line), &mut Hooks::default()).unwrap() else {
            panic!("a record")
        };
        let [Value::Str(code), Value::Str(detail), expected] = &record[..] else {
            panic!("shape")
        };
        let Value::Str(expected) = expected else {
            continue;
        };
        let found = suggestion(code.as_str().unwrap(), detail.as_str().unwrap());
        assert_eq!(
            found,
            current_suggestions(expected.as_str().unwrap()),
            "{line}"
        );
        compared += 1;
    }
    assert!(compared > 200);
}

/// The page's table of details gives each text that a refusal prints.
#[test]
fn each_suggestion_stands_in_the_table_of_the_page() {
    let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/sqlite-project-v1.md");
    // A checkout of the Rust workspace alone has no `docs`.
    if !page.is_file() {
        return;
    }
    let page = std::fs::read_to_string(page).unwrap();
    for (detail, text) in _SUGGESTIONS {
        let row = |line: &&str| line.starts_with("| ") && line.contains(&format!("`{detail}`"));
        let written = text.replace('|', "\\|");
        // The page names the accepted release, a Rust test build has 0.2.3's (`forge-release`).
        let parts = || written.split(pietto_observe::postgres_release!());
        assert!(
            (page.lines().filter(row)).any(|line| parts().all(|part| line.contains(part))),
            "{detail}: {text}"
        );
    }
}

#[test]
fn fold_is_ascii_only() {
    assert_eq!(_fold("AbC_ÄÉ"), "abc_ÄÉ");
}
