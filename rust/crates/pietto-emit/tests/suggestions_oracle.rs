//! Differential test of `project_sql_emission_suggestions` against the oracle dump
//! (`tools/emit2/dump_suggestions.py`): every (code, detail, family) gives the same text, or
//! panics where the oracle raises, with the same message.

use pietto_emit::_project::project_sql_emission_suggestions::blocker_suggestion;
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
        match (text(get(&line, "ok")), got) {
            (Some(want), Ok(got)) => {
                // These families have gained MySQL project forms since the dump.
                let expected = match detail.as_str() {
                    _ if code == "PIE-B1008" => &want,
                    "count_distinct_tuple_not_admitted_on_target" => {
                        "For a MySQL distinct tuple use direct Int, Bool or binary-collated NO PAD Text fields. Check other tuples for PostgreSQL."
                    }
                    "window_aggregate_approved_non_support_on_mysql" => {
                        "For a MySQL sum or avg window use a direct signed Int field. Check this aggregate window for PostgreSQL."
                    }
                    _ if want.ends_with(
                        "Arbitrary ON expressions and MySQL FULL JOIN are not admitted.",
                    ) =>
                    {
                        "For FULL JOIN use direct == comparisons between fields of the two inputs. Combine supported equalities with and. Check the target's comparison domains for other joins."
                    }
                    "conditional_count_not_admitted_on_target" => {
                        "Check the predicate and operands of this conditional count on MySQL, or try PostgreSQL."
                    }
                    "group_test_not_admitted_on_target" => {
                        "Check the member predicate of this group test on MySQL, or try PostgreSQL."
                    }
                    _ => &want,
                };
                assert_eq!(got, expected, "{code}/{detail}/{family:?}");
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
