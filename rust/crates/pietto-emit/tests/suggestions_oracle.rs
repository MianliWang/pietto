//! Differential test of `project_sql_emission_suggestions` against the oracle dump
//! (`tools/emit2/dump_suggestions.py`): every (code, detail, family) gives the same text, or
//! panics where the oracle raises, with the same message.

use pietto_emit::_project::project_sql_emission_suggestions::{INTERNAL_CHECK, blocker_suggestion};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        return None;
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn text(value: Option<&Json>) -> Option<String> {
    match value? {
        Json::Str(s) => Some(s.as_str().unwrap().to_owned()),
        Json::Null => None,
        other => panic!("not a str: {other:?}"),
    }
}

#[test]
fn blocker_suggestions_match_the_oracle() {
    let data = include_str!("fixtures/suggestions.vectors");
    let _quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let mut cases = 0;
    for raw in data.lines() {
        let line =
            pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
                .unwrap();
        let code = text(get(&line, "code")).unwrap();
        let detail = text(get(&line, "detail")).unwrap();
        // No refusal reports it now: an `on` admits every operator of a `where`.
        if detail == "match_binary_operator_not_admitted" {
            continue;
        }
        let family = text(get(&line, "family"));
        let got =
            std::panic::catch_unwind(|| blocker_suggestion(&code, &detail, family.as_deref()))
                .map_err(|payload| {
                    payload
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                        .unwrap()
                });
        let named = std::cell::OnceCell::new();
        match (text(get(&line, "ok")), got) {
            (Some(want), Ok(got)) => {
                // These families have gained MySQL project forms since the dump.
                let expected = match detail.as_str() {
                    // The checks of Pietto's own records share one action now.
                    _ if want.starts_with("Re-emit from the original checked project")
                        || detail.starts_with("internal_") =>
                    {
                        INTERNAL_CHECK
                    }
                    // Restating a value emits only where the SELECT also lists each field that it reads.
                    "order_by_evidence_missing" => {
                        "without GROUP BY, order by an input field or a `let` name, of a type that orders; a value that reads a relation by `scalar`, `exists` or `in`, which no such `let` takes, is selected in an earlier query and ordered by its column"
                    }
                    _ if code == "PIE-B1008" => &want,
                    "count_distinct_tuple_not_admitted" => {
                        "For a MySQL distinct tuple use direct Int, Bool or binary-collated NO PAD Text fields. Check other tuples for PostgreSQL."
                    }
                    "window_frame_groups_not_admitted" if family.as_deref() == Some("mysql") => {
                        "MySQL emits a GROUPS frame whose bounds are unbounded or current row. Use such bounds, or check this window for PostgreSQL."
                    }
                    "window_aggregate_not_admitted" => {
                        "For a MySQL sum or avg window use an Int or Float field. Check this aggregate window for PostgreSQL."
                    }
                    _ if want.ends_with(
                        "Arbitrary ON expressions and MySQL FULL JOIN are not admitted.",
                    ) =>
                    {
                        "For FULL JOIN use direct == or same_value comparisons between fields of the two inputs. Combine supported equalities with and. Check the target's comparison domains for other joins."
                    }
                    "join_shape_not_admitted" => {
                        "Use an admitted JOIN shape, or keep this query in check/plan."
                    }
                    "conditional_count_not_admitted" => {
                        "Check the predicate and operands of this conditional count on MySQL, or try PostgreSQL."
                    }
                    "group_test_not_admitted" => {
                        "Check the member predicate of this group test on MySQL, or try PostgreSQL."
                    }
                    _ => named
                        .get_or_init(|| named_way(&code, &detail, family.as_deref()))
                        .as_deref()
                        .unwrap_or(&want),
                };
                assert_eq!(got, expected, "{code}/{detail}/{family:?}");
                // No hint names a single file without the forms that a file refuses.
                assert!(
                    !got.contains("single file") || got.contains(SINGLE_FILE),
                    "{got}"
                );
            }
            (None, Err(message)) => assert_eq!(
                Some(message),
                text(get(&line, "message")),
                "{code}/{detail}/{family:?}"
            ),
            (want, got) => panic!("{code}/{detail}/{family:?}: want {want:?}, got {got:?}"),
        }
        cases += 1;
    }
    assert!(cases > 4_000, "{cases}");
}

/// How every hint names the single file as the way past a project's refusal.
const SINGLE_FILE: &str = "emit from a single file, unless the source uses a form that it refuses, \
     such as an imported name, a header parameter or a set operation";

/// The hints that say, in user words, how a project emits these forms or that a single file emits
/// them (lane msgs), in place of the dump's generic ones; `None` for any other detail, or a code
/// other than the B1003, B1004 or B1005 that reports it. A blocker whose place decides its way, a JOIN
/// that the scalar-meaning rule refuses (`refused_join_way`) or a form in a statement with a JOIN
/// (`refused_form_way`), carries that way itself; without one it keeps the dump's action.
fn named_way(code: &str, detail: &str, family: Option<&str>) -> Option<String> {
    let owner = match detail {
        "decimal_comparison_parameters_conflict" => "PIE-B1005",
        _ if detail.ends_with("_range_proof_missing") => "PIE-B1004",
        _ => "PIE-B1003",
    };
    if code != owner {
        return None;
    }
    let one = |family: &str| -> Option<String> {
        let mysql = family == "mysql";
        Some(match detail {
            "float_division_not_admitted" if mysql => "A MySQL project writes each operand of a Float `/` more \
                 than once, so one that reads a header parameter, a bind-safe literal, `any(...)` or another \
                 relation, or that nests two quotients, needs a name. Select it as a column of an earlier query, \
                 or of a `let` block where it reads a header parameter, and write that column in its place. In a \
                 SELECT item, a `where` or another `let`, but not inside a `let` with `capture` lines, a `let` \
                 names it too, unless it reads a relation by `scalar`, `exists` or `in`: `let rate = b`, then \
                 `y / rate`. An `order by` key names the whole quotient: `let share = y / rate`, then `order by \
                 share`. After an INNER JOIN, a `where` can test the quotient that its `on` refuses. Keep any \
                 other such quotient in check/plan."
                .to_owned(),
            "comparison_types_not_admitted" => format!(
                "Compare two values of one type and carrier. A Date or Timestamp also compares with the \
                 other of the two and with a Text literal that writes its value in full, such as \
                 \"2024-03-01\" or \"2024-03-01 12:30:00\". In place of any other Text or number literal \
                 beside a Date or Decimal field, read a header parameter of the field's type, such as \
                 `query q(since: Date):` with `where shipped >= since`, outside `any(...)`{}; otherwise, \
                 {SINGLE_FILE}.",
                if mysql {
                    " and in a query that reads one source with no clause but `where`"
                } else {
                    ""
                }
            ),
            "between_types_not_admitted" => format!(
                "Give every value of the range one type and carrier. Beside a Date or Timestamp, a Text \
                 literal writes its value in full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". \
                 Otherwise, {SINGLE_FILE}."
            ),
            "membership_types_not_admitted" => format!(
                "Give every value of a list one type and carrier. Beside a Date or Timestamp, a Text \
                 literal writes its value in full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". A \
                 relation read takes a value of its column's type: to filter by a literal write `where \
                 any(r.day == \"2024-03-01\" for r in days)`, not `\"2024-03-01\" in days`.{} Otherwise, \
                 {SINGLE_FILE}.",
                if mysql {
                    " A Float read of a `let` with `capture` lines emits as a SELECT item."
                } else {
                    ""
                }
            ),
            "decimal_comparison_parameters_conflict" => format!(
                "A project compares only Decimals of one precision and scale. Declare a header parameter with \
                 those of its field; otherwise, {SINGLE_FILE}."
            ),
            "decimal_aggregate_range_proof_missing" if mysql => format!(
                "A MySQL project emits a Decimal sum only of a field read directly, over every row of one source \
                 with a non-null unique Int key and no `where`, `group by` or JOIN, where it can prove that the \
                 total fits, and no Decimal avg; otherwise, {SINGLE_FILE}. A MySQL single file takes a `sum` or a \
                 grouped `avg` of values of at most 46 digits, and another `avg` of at most 61. Do not invent a \
                 range in the contract."
            ),
            "decimal_aggregate_range_proof_missing" => format!(
                "A PostgreSQL project emits a Decimal sum only of a field read directly with a precision of at \
                 most 46, and no Decimal avg. Select a computed argument as a column of an earlier query (a `let` \
                 block for a header parameter) and sum that column where its precision is at most 46; otherwise, \
                 {SINGLE_FILE}. Do not invent a range in the contract."
            ),
            "sum_range_proof_missing" if mysql => "The compiler cannot prove that this Int total \
                fits a signed 64-bit result. Write `sum(qty)` as `sum(qty * 1)`, which MySQL checks at run time, \
                and `sum(x.qty for x in group if test)` in three queries (`let` blocks for a header parameter): \
                select `v = qty if test else None`, then `total = sum(v * 1)`, then `coalesce(total, 0)`. The \
                test may read a header parameter; a summed value such as `qty + low` may not. Do not invent a \
                range in the contract. On MySQL, the project sum(Int) forms that emit are listed in \
                docs/language.md#mysql-project-sumint-forms."
                .to_owned(),
            _ => return None,
        })
    };
    // Without a family (the DuckDB and SQLite fallback) the dump's shared action stands.
    family.and_then(one)
}
