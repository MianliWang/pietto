//! `tests/test_execution_refinement_enumeration.py` (base `c32efdd`).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use pietto_exec::_project::project_refinement_enumeration::{Enumeration, PageRequest};
use pietto_exec::_project::project_refinement_order::{
    Coordinate, CoordinateAddress, before, check_coordinates, check_value, compare,
    integer_coordinate,
};
use pietto_exec::_project::project_refinement_rendering::r#ref;
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pietto_results::_project::project_arrow_result::Value as Native;
use pyvalue::PyStr;
use pyvalue::json::Value as Json;

use super::common::{
    CLOCK, Truth, environment, int, observed_enumerator, page_metadata, page_query, sql_truth, text,
};

const LOW: i64 = i64::MIN;
const HIGH: i64 = i64::MAX;

fn address(name: &str) -> CoordinateAddress {
    CoordinateAddress::Tuple(vec![CoordinateAddress::Str(name.to_owned())])
}

fn opt(value: Option<i64>) -> PyValue {
    value.map_or(PyValue::None, int)
}

fn row(values: &[i64]) -> Vec<Native> {
    values.iter().map(|v| Native::Int((*v).into())).collect()
}

fn debug<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}")
}

/// tests/test_execution_refinement_enumeration.py::test_native_and_client_comparators_match_literal_order
#[test]
fn test_native_and_client_comparators_match_literal_order() {
    let cases: [(&str, &str, [Option<i64>; 4]); 4] = [
        ("postgres", "asc", [Some(-1), Some(0), Some(1), None]),
        ("postgres", "desc", [None, Some(1), Some(0), Some(-1)]),
        ("mysql", "asc", [None, Some(-1), Some(0), Some(1)]),
        ("mysql", "desc", [Some(1), Some(0), Some(-1), None]),
    ];
    for (family, direction, ordered) in cases {
        // `replace(integer_coordinate(("test",), -1, 1), nullable=True)`
        let coordinate = Coordinate {
            nullable: true,
            ..integer_coordinate(address("test"), -1, 1)
        };
        let expression =
            before(&[r#ref("a", "v")], &[r#ref("b", "v")], &[direction], family).expect("before");
        for (i, a) in ordered.iter().enumerate() {
            for (j, b) in ordered.iter().enumerate() {
                let values = HashMap::from([(("a", "v"), *a), (("b", "v"), *b)]);
                assert_eq!(sql_truth(&expression, &values), Truth::Bool(i < j));
                let order = compare(
                    &[opt(*a)],
                    &[opt(*b)],
                    std::slice::from_ref(&coordinate),
                    &[direction],
                    family,
                )
                .expect("compare");
                assert_eq!(order, (i as i32 - j as i32).signum());
            }
        }
    }
}

/// tests/test_execution_refinement_enumeration.py::test_mixed_direction_nullable_tuple_has_no_unknown_holes
#[test]
fn test_mixed_direction_nullable_tuple_has_no_unknown_holes() {
    let ordered = [
        (Some(0), None),
        (Some(0), Some(1)),
        (Some(0), Some(0)),
        (None, None),
        (None, Some(1)),
        (None, Some(0)),
    ];
    let coordinate = Coordinate {
        nullable: true,
        ..integer_coordinate(address("test"), 0, 1)
    };
    let expression = before(
        &[r#ref("a", "x"), r#ref("a", "y")],
        &[r#ref("b", "x"), r#ref("b", "y")],
        &["asc", "desc"],
        "postgres",
    )
    .expect("before");
    for (i, a) in ordered.iter().enumerate() {
        for (j, b) in ordered.iter().enumerate() {
            let values = HashMap::from([
                (("a", "x"), a.0),
                (("a", "y"), a.1),
                (("b", "x"), b.0),
                (("b", "y"), b.1),
            ]);
            assert_eq!(sql_truth(&expression, &values), Truth::Bool(i < j));
            let order = compare(
                &[opt(a.0), opt(a.1)],
                &[opt(b.0), opt(b.1)],
                &[coordinate.clone(), coordinate.clone()],
                &["asc", "desc"],
                "postgres",
            )
            .expect("compare");
            assert_eq!(order, (i as i32 - j as i32).signum());
        }
    }
}

/// tests/test_execution_refinement_enumeration.py::test_absence_is_explicit_and_never_a_payload_null
#[test]
fn test_absence_is_explicit_and_never_a_payload_null() {
    let presence = integer_coordinate(address("presence"), 0, 1);
    // `replace(integer_coordinate(("key",)), active=((0, 1),))`
    let key = Coordinate {
        active: vec![(0, 1)],
        ..integer_coordinate(address("key"), LOW, HIGH)
    };
    let both = [presence, key];
    let checked = check_coordinates(&[int(0), PyValue::None], &both).expect("absent");
    assert_eq!(debug(&checked), debug(&vec![int(0), PyValue::None]));
    let checked = check_coordinates(&[int(1), int(0)], &both).expect("present");
    assert_eq!(debug(&checked), debug(&vec![int(1), int(0)]));
    for values in [
        [int(0), int(3)],
        [int(1), PyValue::None],
        [PyValue::Bool(true), int(0)],
        [int(1), PyValue::Float(0.0)],
        [int(2), int(0)],
    ] {
        assert_py_err!(check_coordinates(&values, &both), ["ValueError"]);
    }
}

fn now_row(id: i64, key: i64) -> Vec<Native> {
    let seen = Datetime {
        date: Date {
            year: 2026,
            month: 11,
            day: 13,
        },
        hour: 10,
        minute: 0,
        second: 0,
        microsecond: 123_456,
        utcoffset: None,
    };
    vec![
        Native::Int(id.into()),
        Native::Datetime {
            value: seen,
            fold: 0,
        },
        Native::Int(0.into()),
        Native::Int(key.into()),
    ]
}

/// tests/test_execution_refinement_enumeration.py::test_full_page_is_not_eof_and_equal_payload_copies_survive
#[test]
fn test_full_page_is_not_eof_and_equal_payload_copies_survive() {
    let query = page_query(false);
    let stream = observed_enumerator(&query, 2, None, None).expect("enumeration");
    let page = stream.request_page(None, None).expect("page");
    assert_eq!(debug(&page.native.arguments), debug(&vec![int(2)]));
    let checked = (stream.check_page(
        &page,
        &page_metadata(&query),
        &[row(&[7, 0, 1]), row(&[7, 0, 2])],
        "NORMAL",
        None,
        None,
    ))
    .expect("checked");
    assert_eq!(debug(&checked.rows), debug(&vec![row(&[7]), row(&[7])]));
    assert!(!checked.complete);
    assert_eq!(stream.progress(), (0, 0, false, false));
    stream
        .commit_page(&checked, None, None, None, None)
        .expect("commit");
    assert_eq!(stream.progress(), (2, 1, false, false));
    let continuation = stream.request_page(None, None).expect("continuation");
    assert_eq!(
        debug(&continuation.native.arguments),
        debug(&vec![int(0), int(2), int(2)])
    );
    assert!(String::from_utf8_lossy(continuation.native.sql.as_ref()).contains(" WHERE "));
    let checked = (stream.check_page(
        &continuation,
        &page_metadata(&query),
        &[],
        "NORMAL",
        None,
        None,
    ))
    .expect("checked");
    stream
        .commit_page(&checked, None, None, None, None)
        .expect("commit");
    assert_eq!(stream.progress(), (2, 2, true, false));
    assert_py_err!(
        stream.request_page(None, None),
        ["ValueError"],
        "PAGE_LIFETIME"
    );
}

/// tests/test_execution_refinement_enumeration.py::test_bad_pages_do_not_advance
///
/// `foreign_frontier` sets the pending page's frontier in place in Python; a Rust page is an
/// immutable `Arc<PageRequest>`, so the forged frontier is a copy, refused as not the pending page.
#[test]
fn test_bad_pages_do_not_advance() {
    let query = page_query(false);
    for damage in [
        "foreign_page",
        "overlap",
        "key_null",
        "not_eof",
        "extra_field",
        "metadata",
        "foreign_frontier",
    ] {
        let stream = observed_enumerator(&query, 2, None, None).expect("enumeration");
        let mut page = stream.request_page(None, None).expect("page");
        let mut rows = vec![row(&[7, 0, 1]), row(&[8, 0, 2])];
        let mut metadata = page_metadata(&query);
        let mut terminal = "NORMAL";
        let copy = |frontier: Option<Vec<PyValue>>| {
            Arc::new(PageRequest {
                owner: page.owner,
                ordinal: page.ordinal,
                frontier,
                size: page.size,
                native: page.native.clone(),
            })
        };
        match damage {
            "foreign_page" => page = copy(page.frontier.clone()),
            "overlap" => rows = vec![row(&[7, 0, 1]), row(&[8, 0, 1])],
            "key_null" => {
                rows = vec![vec![
                    Native::Int(7.into()),
                    Native::Int(0.into()),
                    Native::None,
                ]]
            }
            "not_eof" => terminal = "UNKNOWN",
            "extra_field" => rows = vec![row(&[7, 0, 1, 9])],
            "metadata" => metadata.reverse(),
            _ => page = copy(Some(vec![int(0), int(900)])),
        }
        assert_py_err!(
            stream.check_page(&page, &metadata, &rows, terminal, None, None),
            ["ValueError"]
        );
        assert_eq!(stream.progress(), (0, 0, false, true), "{damage}");
    }
}

/// tests/test_execution_refinement_enumeration.py::test_every_page_of_an_attempt_binds_its_one_statement_time
///
/// The statement time is part of the attempt: both pages bind it, and a change between pages or
/// before a page is checked is refused (Q3: `Enumeration::verify`'s roots check).
#[test]
fn test_every_page_of_an_attempt_binds_its_one_statement_time() {
    let query = page_query(true);
    let mut stream = observed_enumerator(&query, 2, None, Some(CLOCK)).expect("enumeration");
    let first = stream.request_page(None, None).expect("first");
    assert_eq!(
        debug(&first.native.arguments),
        debug(&vec![int(2), text(CLOCK)])
    );
    let checked = (stream.check_page(
        &first,
        &page_metadata(&query),
        &[now_row(7, 1), now_row(8, 2)],
        "NORMAL",
        None,
        None,
    ))
    .expect("checked");
    stream
        .commit_page(&checked, None, None, None, None)
        .expect("commit");
    let second = stream.request_page(None, None).expect("second");
    assert_eq!(
        debug(&second.native.arguments),
        debug(&vec![int(0), int(2), int(2), text(CLOCK)])
    );
    stream.clock = Some("2026-11-13 10:00:01.000000".to_owned());
    assert_py_err!(
        stream.check_page(&second, &page_metadata(&query), &[], "NORMAL", None, None),
        ["ValueError"],
        "^REFINEMENT_ATTEMPT_CHANGED$"
    );
    let mut stream = observed_enumerator(&query, 2, None, Some(CLOCK)).expect("enumeration");
    stream.clock = Some("2026-11-13 10:00:01.000000".to_owned());
    assert_py_err!(
        stream.request_page(None, None),
        ["ValueError"],
        "^REFINEMENT_ATTEMPT_CHANGED$"
    );
}

/// tests/test_execution_refinement_enumeration.py::test_a_time_is_bound_only_where_now_is_read
///
/// A query that reads `now()` needs the time, one that does not refuses it. Python's third case
/// passes `_guards=object()`; `Enumeration::new` takes `Option<Arc<GuardRun>>`
/// (type-enforced: no stand-in guard run exists).
#[test]
fn test_a_time_is_bound_only_where_now_is_read() {
    let (now_query, page_query) = (page_query(true), page_query(false));
    for (query, clock) in [(&now_query, None), (&page_query, Some(CLOCK))] {
        let admission = super::common::admission(query, &environment()).expect("admission");
        assert_py_err!(
            Enumeration::new(
                query.clone(),
                admission,
                Arc::default(),
                None,
                clock.map(str::to_owned),
                None,
                None,
            ),
            ["ValueError"],
            "^REFINEMENT_STATEMENT_CLOCK$"
        );
    }
}

/// tests/test_execution_refinement_enumeration.py::test_last_acceptance_checkpoint_rejects_late_changes
///
/// `cancel` and `deadline` as in Python. `changed_policy` (`object.__setattr__(page_query,
/// "policy", ...)`) and `changed_result` (`object.__setattr__(checked, "complete", 1)`) are
/// type-enforced: `RefinedQuery` and `CheckedPage` are shared immutably (`Arc<RefinedQuery>`,
/// `Arc<CheckedPage>`), and `CheckedPage::complete` is a `bool`.
#[test]
fn test_last_acceptance_checkpoint_rejects_late_changes() {
    let query = page_query(false);
    for mode in ["cancel", "deadline"] {
        let stream = observed_enumerator(&query, 2, None, None).expect("enumeration");
        let page = stream.request_page(None, None).expect("page");
        let checked = (stream.check_page(
            &page,
            &page_metadata(&query),
            &[row(&[7, 0, 1])],
            "NORMAL",
            None,
            None,
        ))
        .expect("checked");
        let event = AtomicBool::new(true);
        let past = Instant::now().checked_sub(Duration::from_secs(1));
        let result = if mode == "cancel" {
            stream.commit_page(&checked, Some(&event), None, None, None)
        } else {
            stream.commit_page(&checked, None, past, None, None)
        };
        assert_py_err!(result, ["ValueError", "TimeoutError"]);
        assert_eq!(stream.progress(), (0, 0, false, true), "{mode}");
    }
}

/// tests/test_execution_refinement_enumeration.py::test_wrong_native_environment_cannot_start_pages
#[test]
fn test_wrong_native_environment_cannot_start_pages() {
    let query = page_query(false);
    for environment in [
        ("18.5", "repeatable read", true, "UTF8"),
        ("18.6", "read committed", true, "UTF8"),
        ("18.6", "repeatable read", false, "UTF8"),
        ("18.6", "repeatable read", true, "LATIN1"),
    ] {
        let environment = vec![
            text(environment.0),
            text(environment.1),
            PyValue::Bool(environment.2),
            text(environment.3),
        ];
        assert_py_err!(
            observed_enumerator(&query, 2, Some(environment), None),
            ["ValueError"],
            "ENVIRONMENT"
        );
    }
}

fn decimal(text: &str) -> PyValue {
    PyValue::Decimal(
        match pyvalue::decimal::DecimalValue::parse(&PyStr::from(text)).expect("Decimal") {
            pyvalue::decimal::DecimalValue::Finite(d) => DecimalValue::Finite(d),
            pyvalue::decimal::DecimalValue::Infinite { negative } => {
                DecimalValue::Infinite { negative }
            }
            pyvalue::decimal::DecimalValue::NaN {
                negative,
                signaling,
                payload,
            } => DecimalValue::NaN {
                negative,
                signaling,
                payload,
            },
        },
    )
}

/// tests/test_execution_refinement_enumeration.py::test_decimal_coordinate_extreme_exponent_is_checked_without_large_power
#[test]
fn test_decimal_coordinate_extreme_exponent_is_checked_without_large_power() {
    let coordinate = Coordinate {
        address: address("decimal"),
        tag: "Decimal".to_owned(),
        nullable: false,
        domain: vec![
            ("precision".to_owned(), Json::Int(65.into())),
            ("scale".to_owned(), Json::Int(30.into())),
        ],
        storage: vec![("kind".to_owned(), Json::Str(PyStr::from("pg_numeric")))],
        active: Vec::new(),
    };
    // Python's `==`: numeric equality of the checked Decimal.
    let equal = |value: PyValue, expected: &str| match (value, decimal(expected)) {
        (PyValue::Decimal(DecimalValue::Finite(a)), PyValue::Decimal(DecimalValue::Finite(b))) => {
            a.num_cmp(&b) == std::cmp::Ordering::Equal
        }
        _ => false,
    };
    let zero = check_value(&decimal("0E-999999999"), &coordinate).expect("zero");
    assert!(equal(zero, "0"));
    let value = check_value(&decimal("1.2300"), &coordinate).expect("1.23");
    assert!(equal(value, "1.23"));
    for value in ["1E-999999999", "1E999999999", "NaN"] {
        assert_py_err!(check_value(&decimal(value), &coordinate), ["ValueError"]);
    }
}
