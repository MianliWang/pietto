//! Differential test of the pure stage-schedule and civil-tick laws against the oracle dump
//! (`tools/emit2/dump_laws.py`): `stage_schedule_valid`, `civil_ticks` and its bounds.

use pietto_emit::_project::project_scalar_meaning as meaning;
use pietto_emit::_project::project_sql_emission_aggregation as grouping;
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime};
use pyvalue::PyStr;
use pyvalue::json::Value;

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().unwrap().to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn boolean(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        other => panic!("not a bool: {other:?}"),
    }
}

#[test]
fn stage_and_tick_laws_match_the_oracle() {
    let data = crate::vectors::stored("laws.vectors.zst");
    let (mut cases, mut failures) = (0, Vec::new());
    for raw in data.lines() {
        let line =
            pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
                .unwrap();
        let line = items(&line);
        cases += 1;
        match text(&line[0]).as_str() {
            "stage" => {
                let kinds: Vec<String> = items(&line[1]).iter().map(text).collect();
                let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
                let got =
                    grouping::stage_schedule_valid(&kinds, boolean(&line[2]), boolean(&line[3]));
                if got != boolean(&line[4]) {
                    failures.push(raw.to_owned());
                }
            }
            "ticks" => {
                let p: Vec<i64> = items(&line[1]).iter().map(int).collect();
                let value = Datetime {
                    date: Date {
                        year: p[0] as i32,
                        month: p[1] as u32,
                        day: p[2] as u32,
                    },
                    hour: p[3] as u32,
                    minute: p[4] as u32,
                    second: p[5] as u32,
                    microsecond: p[6] as u32,
                    utcoffset: None,
                };
                if meaning::civil_ticks(&value) != int(&line[2]) {
                    failures.push(raw.to_owned());
                }
            }
            "bounds" => {
                if (meaning::MIN_TIMESTAMP_TICKS, meaning::MAX_TIMESTAMP_TICKS)
                    != (int(&line[1]), int(&line[2]))
                {
                    failures.push(raw.to_owned());
                }
            }
            other => panic!("unknown vector {other}"),
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {cases} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
    assert!(cases > 28_000, "{cases}");
}

#[test]
fn verify_law_accepts_only_the_closed_laws() {
    use meaning::{TimestampMeaning, UUIDMeaning};
    use pietto_emit::py::TimestampMeaningOrUUIDMeaning as Law;
    use std::sync::Arc;
    let timestamp = Law::TimestampMeaning(Arc::new(TimestampMeaning::default()));
    let uuid = Law::UUIDMeaning(Arc::new(UUIDMeaning::default()));
    assert!(meaning::verify_law(&timestamp, "Timestamp").is_ok());
    assert!(meaning::verify_law(&uuid, "UUID").is_ok());
    assert!(meaning::verify_law(&uuid, "Timestamp").is_err());
    assert!(meaning::verify_law(&timestamp, "Date").is_err());
    let shifted = Law::TimestampMeaning(Arc::new(TimestampMeaning {
        timezone: "utc".into(),
        ..TimestampMeaning::default()
    }));
    let error = meaning::verify_law(&shifted, "Timestamp").unwrap_err();
    assert_eq!(error.to_string(), "MEANING_LAW");
}
