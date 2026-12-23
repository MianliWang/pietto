//! `_project.project_sqlite_emission`'s pure helpers against the oracle (191f0eed).

use pietto_emit::_project::project_sql_emission_suggestions::INTERNAL_CHECK;
use pietto_emit::_project::project_sqlite_emission::{_fold, suggestion};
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
            "Storage kind must be one of: sqlite_integer, sqlite_bool01, sqlite_text, sqlite_real, sqlite_blob, sqlite_date_text, sqlite_timestamp_text_us, sqlite_uuid_blob.",
        )
        .replace(
            "SQLite emission reads Int, Text, Bool and Float fields",
            "use Int, Text, Bool, Float, Bytes, Date, Timestamp or UUID fields",
        )
        .replace(
            "join sqlite.table sources with inner join or left join on equalities of two fields of one type, Int, Text or Bool, one of the joined source and one of an earlier input, joined with and; right, full, cross and asof JOINs, any reads and relationship matches are not available on SQLite",
            "use cross join without on, or compare fields of the same type (Int, Text, Bool, Float, Date or Timestamp) from the new source and an earlier input, directly or through a relationship. Test any(...) in the selected relation's where or select, not in a let or a where before a JOIN",
        )
        .replace(
            "SQLite emission admits one source read, or INNER and LEFT JOINs of sources, with where, group by, having, order by, limit and select, and windows over one source read without group by; qualify, distinct, set operations, relation lets and reads of another table or query are not available on SQLite",
            "read sqlite.table sources or VALUES relations, directly or through tables and queries that only rename and filter one of them or their JOIN; test any(...) over a sqlite.table source in the selected relation's where or select, not in a let or a where before a JOIN. Use direct Int, Text, Bool or Float fields for DISTINCT and ungrouped input for windows. In qualify, compare a selected Int window with an Int literal or parameter",
        )
        .replace(
            "use row_number, rank or dense_rank, count(), or count, min or max of an Int or Float field, or sum of an Int field, over fields of the source, with an inline window, no RANGE offset and no exclude",
            "use a window over ungrouped rows without RANGE offsets or exclusions, with sum, min and max of an Int or Float field, avg of one without a frame or over the frame from unbounded preceding to current row or unbounded following, and other value functions of an Int, Text, Bool or Float field. Use literals for offsets, positions, bucket counts and defaults",
        )
        .replace(
            "use fields, literals, parameters, comparisons of two values of one type, and, or, not, is None, and Int +, -, *, unary - and abs of fields and Int literals; Float arithmetic, /, %, arithmetic on parameters or aggregates, in, ranges, conditionals, casts and other function calls are not available on SQLite",
            "use same-type comparisons, logical and NULL tests, supported scalar calls, range-proved Int arithmetic or +, -, * and / of two Float values. Float(n) converts an Int in select and where. In an aggregate argument use +, - and * of Float fields and Float literals. Compare a Date or Timestamp with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD HH:MM:SS[.ffffff]), and UUID or Bytes values with == or !=. Test any(...) in the selected relation's where or select, not in a let or a where before a JOIN",
        )
        .replace(
            "declare Int, Text, Bool or Float parameters, with or without None",
            "declare Int, Text, Bool, Float, Date, Timestamp or UUID parameters, with or without None",
        )
        .replace(
            "declare int_range bounds that keep every operand and result inside signed 64 bits, or keep this expression in check/plan: SQLite turns an Int overflow into a REAL without an error",
            "declare int_range bounds that keep each operand and result inside signed 64 bits and exclude zero from divisors",
        )
        .replace(
            "group by fields of the source",
            "group by direct Int, Text, Bool, Float, Date or Timestamp fields of the sqlite.table sources or VALUES relations that this statement reads, directly or through tables and queries that only rename and filter them, not by columns that another query groups or computes",
        )
        .replace(
            "order by fields of the source, or, with group by or an aggregate, by selected keys and aggregates",
            "order by an eligible field or selected window. After grouping, use selected keys or aggregates. After qualify, use visible outputs",
        )
        .replace(
            "use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field or of Int arithmetic, each over the fields of the source",
            "use count, count_distinct of an Int, Text, Bool or Float field, min or max of a number, Date or Timestamp, avg or sum of an Int or Float, or a group test, filtered count or filtered Int sum",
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

#[test]
fn fold_is_ascii_only() {
    assert_eq!(_fold("AbC_ÄÉ"), "abc_ÄÉ");
}
