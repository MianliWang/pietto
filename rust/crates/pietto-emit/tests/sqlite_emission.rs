//! `_project.project_sqlite_emission`'s pure helpers against the oracle (191f0eed).

use pietto_emit::_project::project_sqlite_emission::{_fold, suggestion};
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

/// Replace each complete obsolete SQLite suggestion in a recorded response.
pub(super) fn current_suggestions(text: &str) -> String {
    text
        .replace(
            "Storage kind must be one of: sqlite_integer, sqlite_bool01, sqlite_text, sqlite_real.",
            "Storage kind must be one of: sqlite_integer, sqlite_bool01, sqlite_text, sqlite_real, sqlite_blob.",
        )
        .replace(
            "SQLite emission reads Int, Text, Bool and Float fields",
            "SQLite emission reads Int, Text, Bool, Float and Bytes fields",
        )
        .replace(
            "join sqlite.table sources with inner join or left join on equalities of two fields of one type, Int, Text or Bool, one of the joined source and one of an earlier input, joined with and; right, full, cross and asof JOINs, any reads and relationship matches are not available on SQLite",
            "use cross join without on, or inner, left, right or full join on == or same_value between fields of one type from the new source and an earlier input. Combine matches with and",
        )
        .replace(
            "SQLite emission admits one source read, or INNER and LEFT JOINs of sources, with where, group by, having, order by, limit and select, and windows over one source read without group by; qualify, distinct, set operations, relation lets and reads of another table or query are not available on SQLite",
            "use one SQLite source or joins of SQLite sources. Use DISTINCT only on direct fields. The emitter supports windows on one ungrouped source and does not support qualify, set operations, local relations or reads of other queries",
        )
        .replace(
            "use row_number, rank or dense_rank, count(), or count, min or max of an Int or Float field, or sum of an Int field, over fields of the source, with an inline window, no RANGE offset and no exclude",
            "use an inline window over fields of one source without RANGE offsets or exclude. Use literals for offsets, positions, bucket counts and defaults. Use a cumulative or whole-partition frame for avg or sum of an Int field",
        )
        .replace(
            "use fields, literals, parameters, comparisons of two values of one type, and, or, not, is None, and Int +, -, *, unary - and abs of fields and Int literals; Float arithmetic, /, %, arithmetic on parameters or aggregates, in, ranges, conditionals, casts and other function calls are not available on SQLite",
            "use same-type comparisons, inclusive ranges, in lists, logical and NULL tests, conditionals, supported Text calls, sign, Int conversions to Text or Float, numeric signs and abs, or range-proved Int addition, subtraction or multiplication",
        )
        .replace(
            "use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field or of Int arithmetic, each over the fields of the source",
            "use count or count_distinct of a field, min or max of a numeric field, or avg or sum of an Int field. Only count, min, max, avg and sum accept range-proved Int arithmetic",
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
