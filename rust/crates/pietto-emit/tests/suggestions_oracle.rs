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
    let data = crate::vectors::stored("suggestions.vectors.zst");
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
                    // `related` also has the fields after a missing one, which the dump does not say.
                    "contract_fields_mismatch" => {
                        "map every field of the source's shape once in \"fields\", in shape order; related lists each field that is not at its place there, beginning with the first one left out or out of order"
                    }
                    _ if code == "PIE-B1008" => &want,
                    "count_distinct_tuple_not_admitted" => {
                        "For a MySQL distinct tuple use direct Int and Bool fields and Text fields of VARCHAR or CHAR columns. Check other tuples for PostgreSQL."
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
                    // A target that lacks the function has no form of it to try.
                    "aggregate_function_not_admitted" => {
                        "This target has no rule for this aggregate function: use one that the language page lists for it, or emit the query for another target."
                    }
                    // A set operation has given a None output its type since the dump.
                    "expression_evidence_missing" => {
                        "Run check --project and resolve its diagnostics. Where it warns of an output that is only None (PIE-S2385) and only a set operation reads the relation, write that relation as a `let` of the query that has the set: it has no SQL of its own. Keep any other part without a type in check/plan rather than fabricating plan evidence."
                    }
                    // PostgreSQL emits this frame now, so the hint is MySQL's.
                    "range_frame_nullable_key_not_admitted" => {
                        "Use a never-None signed-Int ORDER key for an offset RANGE frame on MySQL, or emit this frame for PostgreSQL; do not declare a nullable source non-null in the contract."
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
                    // Every type but Json and Bytes stands in each set operation since the dump.
                    "set_row_types_not_admitted" => {
                        "Only `union all` takes this column: the other set operations compare rows. Write `union all`, or leave the column out of the operands."
                    }
                    "set_column_storage_mismatch" => {
                        "The database keeps the columns at this place in types that it does not join, such as json beside jsonb, or two enum types. Read one of them from a view that converts it, and describe that view in the contract."
                    }
                    // No page lists the Int sums that MySQL emits any more: it emits them all.
                    _ => named
                        .get_or_init(|| named_way(&code, &detail, family.as_deref()))
                        .as_deref()
                        .unwrap_or(want.strip_suffix(INT_SUM_LIST).unwrap_or(&want)),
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

/// The end of the dump's hints for an Int sum on MySQL.
const INT_SUM_LIST: &str = " On MySQL, the project sum(Int) forms that emit are listed in \
     docs/language.md#mysql-project-sumint-forms.";

/// The dump holds no row of these codes, whose texts `named_way` gives.
#[test]
fn each_named_way_is_the_suggestion_of_its_code() {
    for (code, detail, families) in [
        (
            "PIE-B1003",
            "float_operand_parameter_not_admitted",
            &["mysql"][..],
        ),
        (
            "PIE-B1003",
            "float_operand_relation_not_admitted",
            &["mysql"],
        ),
        ("PIE-B1003", "parameter_type_not_admitted", &["mysql"]),
        ("PIE-B1003", "comparison_types_not_admitted", BOTH),
        ("PIE-B1003", "between_types_not_admitted", BOTH),
        ("PIE-B1003", "membership_types_not_admitted", BOTH),
        ("PIE-B1004", "text_case_result_bound_missing", &["mysql"]),
        ("PIE-B1005", "text_case_collation_conflict", &["postgres"]),
    ] {
        for family in families {
            assert_eq!(
                Some(blocker_suggestion(code, detail, Some(family))),
                named_way(code, detail, Some(family)),
                "{code}/{detail}/{family}"
            );
        }
    }
}

const BOTH: &[&str] = &["postgres", "mysql"];

/// How every hint names the single file as the way past a project's refusal.
const SINGLE_FILE: &str = "emit from a single file, unless the source uses a form that it refuses, \
     such as an imported name, a header parameter or `in` a relation";

/// The hints that say, in user words, how a project emits these forms or that a single file emits
/// them (lane msgs), in place of the dump's generic ones; `None` for any other detail, or a code
/// other than the B1003 or B1004 that reports it. A blocker whose place decides its way, a JOIN
/// that the scalar-meaning rule refuses (`refused_join_way`) or a form in a statement with a JOIN
/// (`refused_form_way`), carries that way itself; without one it keeps the dump's action.
fn named_way(code: &str, detail: &str, family: Option<&str>) -> Option<String> {
    let owner = match detail {
        "text_case_result_bound_missing" => "PIE-B1004",
        "text_case_collation_conflict" => "PIE-B1005",
        _ if detail.ends_with("_range_proof_missing") => "PIE-B1004",
        _ => "PIE-B1003",
    };
    if code != owner {
        return None;
    }
    let one = |family: &str| -> Option<String> {
        let mysql = family == "mysql";
        Some(match detail {
            "float_operand_parameter_not_admitted" => "MySQL SQL writes each operand of a Float \
                 `*` or `/` several times, and a query header parameter or a bind-safe literal is \
                 one read: name it in a `let` first, such as `let r = rate` with `price * r`. A \
                 JOIN `on`, a `qualify` and a relation `let` with `capture` lines read no such \
                 `let`: select it there as a column of a relation `let`, such as `let w:` with \
                 `from t` and `select id, price, r = rate`, and read `w` in place of `t`. A \
                 literal can also be a column of a table, as `s = Float(2.0)`. In a `def`, which \
                 holds no `let`, take the literal as an argument and pass it `r`. An aggregate takes \
                 no such `let` beside it: select it under a name in a relation `let`, such as \
                 `let w:` with `from t` and `select s = sum(price)`, and write `s * r` where the \
                 query reads `w`."
                .to_owned(),
            "float_operand_relation_not_admitted" => "MySQL SQL writes each operand of a Float `*` \
                 or `/` several times, which this read of another relation does not allow: select \
                 the read as a column of a table first, such as `table w:` with `from t` and \
                 `select id, price, rate = Float(0.5) if id in reduced else 1.0`, and compute `price * \
                 rate` over `w`. A relation `let` can hold it in place of the table, also where \
                 the other relation reads a query header parameter, but not an `any(...)` or the \
                 read of a relation with `capture` lines. Where one with `capture` lines reads \
                 such a parameter, no table can hold it either: write the operation in each \
                 branch, such as `price * 0.5 if exists r else price`, or that of a `scalar` \
                 inside the relation."
                .to_owned(),
            "text_case_collation_conflict" => "PostgreSQL changes letters by the rules of one collation, \
                 and this text can come from columns with two. Change them before the texts meet, such as \
                 `coalesce(lower(a), lower(b))` in place of `lower(coalesce(a, b))`, or in each query that a \
                 set operation reads."
                .to_owned(),
            "text_case_result_bound_missing" if mysql => "A MySQL project takes `lower` and `upper` of a text of \
                 at most 16,777,216 characters in the target's encoding and collation. Cut a longer one first, \
                 such as `upper(substr(lpad(code, width, \"0\"), 1, 100))`, or pad the changed text: \
                 `lpad(upper(code), width, \"0\")`."
                .to_owned(),
            "parameter_type_not_admitted" if mysql => "MySQL has no DECIMAL of more than 30 decimal places: \
                 declare a parameter of a type that it has, such as `Decimal(38, 30)`, or emit the query for \
                 PostgreSQL."
                .to_owned(),
            "comparison_types_not_admitted" => format!(
                "Compare two values of one type and carrier, or two numbers: an Int, a Decimal and a \
                 Float compare with each other. A Date or Timestamp \
                 also compares with the other of the two and with a Text literal that writes its value in \
                 full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". In place of any other Text literal \
                 beside a Date field, read a header parameter of the field's type, such as \
                 `query q(since: Date):` with `where shipped >= since`; otherwise, {SINGLE_FILE}."
            ),
            "between_types_not_admitted" => format!(
                "Give every value of the range one type and carrier, or mix Int, Decimal and Float values; for a parameter, a relation read or another such range between an exact number and a Float write two comparisons, such as `low <= n and n <= rate`. Beside a Date or Timestamp, a Text \
                 literal writes its value in full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". \
                 Otherwise, {SINGLE_FILE}."
            ),
            "membership_types_not_admitted" => format!(
                "Give every value of a list one type and carrier, or mix Decimal and Int. Beside a Date or Timestamp, a Text \
                 literal writes its value in full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". A \
                 relation read takes a value of its column's type: to filter by a literal or to compare a Decimal with an Int write `where \
                 any(r.day == \"2024-03-01\" for r in days)`, not `\"2024-03-01\" in days`. Otherwise, \
                 {SINGLE_FILE}."
            ),
            _ => return None,
        })
    };
    // Without a family (the DuckDB and SQLite fallback) the dump's shared action stands.
    family.and_then(one)
}
