//! Finite, ordered trace review. Only an explicit watermark can close a window.
use super::R;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_EVENTS: usize = 4096;
const MAX_NAME_BYTES: usize = 128;

fn fields(row: &Value, keys: &[&str]) -> R<()> {
    match row.as_object() {
        Some(m) if m.len() == keys.len() && keys.iter().all(|key| m.contains_key(*key)) => Ok(()),
        _ => Err("event_fields"),
    }
}

fn name(value: &Value) -> R<&str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_NAME_BYTES && !s.chars().any(char::is_control))
        .ok_or("event_name")
}

fn window(time: i64, width: i64, lateness: i64) -> R<(i64, i64, i64)> {
    // Euclidean division puts t = -1 in [-width, 0).
    let start = time
        .checked_sub(time.rem_euclid(width))
        .ok_or("event_time_range")?;
    let end = start.checked_add(width).ok_or("event_time_range")?;
    let close = end.checked_add(lateness).ok_or("event_time_range")?;
    Ok((start, end, close))
}

struct Seen<'a> {
    key: &'a str,
    time: i64,
    retract_seen: bool,
    removed: bool,
}

pub(super) fn replay(input: &Value) -> R<Value> {
    fields(input, &["window_ms", "allowed_lateness_ms", "events"])?;
    let width = input["window_ms"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or("event_window")?;
    let lateness = input["allowed_lateness_ms"]
        .as_i64()
        .filter(|n| *n >= 0)
        .ok_or("event_lateness")?;
    let events = input["events"].as_array().ok_or("event_list")?;
    if events.len() > MAX_EVENTS {
        return Err("event_limit");
    }

    // IDs outlive settlement. A retry after a retraction cannot resurrect a row.
    let mut seen = BTreeMap::<&str, Seen>::new();
    let mut windows = BTreeMap::<(i64, &str), Vec<&str>>::new();
    let mut watermark = None;
    let mut decisions = Vec::with_capacity(events.len());

    for (i, row) in events.iter().enumerate() {
        let status = match row["kind"].as_str() {
            Some("watermark") => {
                fields(row, &["kind", "time_ms"])?;
                let time = row["time_ms"].as_i64().ok_or("event_time")?;
                if watermark.is_some_and(|w| w > time) {
                    return Err("watermark_regression");
                }
                watermark = Some(time);
                "watermark"
            }
            Some("add") => {
                fields(row, &["kind", "id", "key", "time_ms"])?;
                let id = name(&row["id"])?;
                let key = name(&row["key"])?;
                let time = row["time_ms"].as_i64().ok_or("event_time")?;
                if let Some(old) = seen.get(id) {
                    if (old.key, old.time) != (key, time) {
                        return Err("event_id_conflict");
                    }
                    "duplicate"
                } else {
                    let (start, _, close) = window(time, width, lateness)?;
                    seen.insert(
                        id,
                        Seen {
                            key,
                            time,
                            retract_seen: false,
                            removed: false,
                        },
                    );
                    if watermark.is_some_and(|w| w >= close) {
                        "too_late"
                    } else {
                        windows.entry((start, key)).or_default().push(id);
                        if watermark.is_some_and(|w| w > time) {
                            "applied_late"
                        } else {
                            "applied"
                        }
                    }
                }
            }
            Some("retract") => {
                fields(row, &["kind", "id"])?;
                let id = name(&row["id"])?;
                let original = seen.get_mut(id).ok_or("event_unknown_id")?;
                if original.retract_seen {
                    "duplicate"
                } else {
                    original.retract_seen = true;
                    let (_, _, close) = window(original.time, width, lateness)?;
                    if watermark.is_some_and(|w| w >= close) {
                        "too_late"
                    } else {
                        original.removed = true;
                        if watermark.is_some_and(|w| w > original.time) {
                            "applied_late"
                        } else {
                            "applied"
                        }
                    }
                }
            }
            _ => return Err("event_kind"),
        };
        decisions.push(json!({"ordinal":i+1,"event":row,"status":status}));
    }

    let mut settled = Vec::new();
    let mut pending = Vec::new();
    for ((start, key), mut ids) in windows {
        let (_, end, close) = window(start, width, lateness)?;
        ids.retain(|id| !seen[id].removed);
        let row = json!({"start_ms":start,"end_ms":end,"close_ms":close,"key":key,
            "count":ids.len(),"ids":ids});
        if watermark.is_some_and(|w| w >= close) {
            settled.push(row)
        } else {
            pending.push(row)
        }
    }
    Ok(
        json!({"operation":"replay_events","window_ms":width,"allowed_lateness_ms":lateness,
        "watermark_ms":watermark,"decisions":decisions,"settled":settled,"pending":pending}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(events: Value) -> Value {
        json!({"window_ms":10,"allowed_lateness_ms":2,"events":events})
    }

    #[test]
    fn retries_and_retractions_do_not_revive_rows_or_reopen_windows() {
        let input = trace(json!([
            {"kind":"add","id":"z","key":"K","time_ms":9},
            {"kind":"watermark","time_ms":10},
            {"kind":"add","id":"a","key":"K","time_ms":1},
            {"kind":"retract","id":"z"},
            {"kind":"add","id":"z","key":"K","time_ms":9},
            {"kind":"watermark","time_ms":12},
            {"kind":"retract","id":"z"},
            {"kind":"retract","id":"a"},
            {"kind":"add","id":"b","key":"K","time_ms":8},
            {"kind":"add","id":"b","key":"K","time_ms":8},
            {"kind":"add","id":"c","key":"K","time_ms":10},
            {"kind":"add","id":"d","key":"K","time_ms":12}
        ]));
        let out = replay(&input).unwrap();
        let statuses = [
            "applied",
            "watermark",
            "applied_late",
            "applied_late",
            "duplicate",
            "watermark",
            "duplicate",
            "too_late",
            "too_late",
            "duplicate",
            "applied_late",
            "applied",
        ];
        assert_eq!(out["decisions"].as_array().unwrap().len(), statuses.len());
        for (index, status) in statuses.iter().enumerate() {
            assert_eq!(
                out["decisions"][index],
                json!({"event":input["events"][index],
                "ordinal":index+1,"status":status})
            );
        }
        assert_eq!(
            out["settled"],
            json!([{"start_ms":0,"end_ms":10,"close_ms":12,
            "count":1,"key":"K","ids":["a"]}])
        );
        assert_eq!(
            out["pending"],
            json!([{"start_ms":10,"end_ms":20,"close_ms":22,
            "count":2,"key":"K","ids":["c","d"]}])
        );
        assert_eq!(replay(&input).unwrap(), out);
    }

    #[test]
    fn eof_leaves_windows_pending_even_if_empty_or_far_behind_another_key() {
        let data = trace(json!([
            {"kind":"add","id":"q","key":"b","time_ms":10000},
            {"kind":"add","id":"z","key":"k","time_ms":-1},
            {"kind":"add","id":"a","key":"k","time_ms":-2},
            {"kind":"add","id":"x","key":"K","time_ms":-2},
            {"kind":"retract","id":"x"}
        ]));
        let out = replay(&data).unwrap();
        assert!(out["watermark_ms"].is_null());
        assert_eq!(out["settled"], json!([]));
        assert_eq!(
            out["pending"],
            json!([
                {"start_ms":-10,"end_ms":0,"close_ms":2,"key":"K","count":0,"ids":[]},
                {"start_ms":-10,"end_ms":0,"close_ms":2,"key":"k","count":2,"ids":["z","a"]},
                {"start_ms":10000,"end_ms":10010,"close_ms":10012,"key":"b","count":1,"ids":["q"]}
            ])
        );
        let empty = replay(&trace(json!([]))).unwrap();
        assert_eq!(empty["pending"], json!([]));
        assert_eq!(empty["settled"], json!([]));
    }

    #[test]
    fn compare_to_the_trace_prefix_before_the_first_closing_watermark() {
        // Independent oracle. Locate membership by searching explicit intervals.
        // Of the events before the first closing watermark, retain each original
        // once and remove it if any matching retraction precedes that cutoff.
        for t in [-11, -10, -9, -1, 0, 1, 9, 10, 11, 19, 20] {
            let start = [-20, -10, 0, 10, 20]
                .into_iter()
                .find(|s| (*s..*s + 10).contains(&t))
                .unwrap();
            for lag in [0, 1, 5] {
                let close = start + 10 + lag;
                for first in (close - 1)..=(close + 1) {
                    for last in first..=(close + 1) {
                        let rows = json!([
                            {"kind":"add","key":"k","time_ms":t,"id":"z"},
                            {"kind":"watermark","time_ms":first},
                            {"kind":"add","key":"k","time_ms":t,"id":"a"},
                            {"kind":"retract","id":"z"},
                            {"kind":"add","key":"k","time_ms":t,"id":"z"},
                            {"kind":"watermark","time_ms":last},
                            {"kind":"retract","id":"a"}
                        ]);
                        let out = replay(
                            &json!({"window_ms":10,"allowed_lateness_ms":lag,"events":rows}),
                        )
                        .unwrap();
                        let events = rows.as_array().unwrap();
                        let cutoff = events.iter().position(|row| {
                            row["kind"] == "watermark" && row["time_ms"].as_i64().unwrap() >= close
                        });
                        let before = &events[..cutoff.unwrap_or(events.len())];
                        let active: Vec<_> = ["z", "a"]
                            .into_iter()
                            .filter(|id| {
                                before.iter().any(|e| e["kind"] == "add" && e["id"] == *id)
                                    && !before
                                        .iter()
                                        .any(|e| e["kind"] == "retract" && e["id"] == *id)
                            })
                            .collect();
                        let expected = json!([{"start_ms":start,"end_ms":start+10,"close_ms":close,
                            "key":"k","ids":active,"count":active.len()}]);
                        let (dest, other) = if cutoff.is_some() {
                            ("settled", "pending")
                        } else {
                            ("pending", "settled")
                        };
                        assert_eq!(out[dest], expected, "{rows}");
                        assert_eq!(out[other], json!([]));
                    }
                }
            }
        }
    }

    #[test]
    fn malformed_ambiguous_and_unbounded_inputs_fail_as_a_whole() {
        let a = json!({"kind":"add","id":"a","time_ms":1,"key":"k"});
        let w = json!({"kind":"watermark","time_ms":12});
        for (rows, err) in [
            (
                json!([a,w,{"kind":"add","id":"a","time_ms":1,"key":"K"}]),
                "event_id_conflict",
            ),
            (
                json!([a,{"kind":"add","id":"a","time_ms":2,"key":"k"}]),
                "event_id_conflict",
            ),
            (json!([{"kind":"retract","id":"a"},a]), "event_unknown_id"),
            (
                json!([w,{"kind":"watermark","time_ms":11}]),
                "watermark_regression",
            ),
            (
                json!([a,{"kind":"retract","id":"a","time_ms":1}]),
                "event_fields",
            ),
            (
                json!([{"kind":"add","key":"x","time_ms":1}]),
                "event_fields",
            ),
            (json!([{"kind":"watermark","time_ms":0.5}]), "event_time"),
            (json!([{"kind":"finish"}]), "event_kind"),
            (
                json!([{"kind":"add","time_ms":i64::MAX,"id":"n","key":"a"}]),
                "event_time_range",
            ),
            (
                json!([{"kind":"add","time_ms":i64::MIN,"id":"n","key":"a"}]),
                "event_time_range",
            ),
            (
                json!([{"kind":"add","time_ms":1,"id":"","key":"k"}]),
                "event_name",
            ),
            (
                json!([{"kind":"add","time_ms":1,"id":"x","key":"é".repeat(65)}]),
                "event_name",
            ),
            (json!([{"kind":"retract","id":"x\n"}]), "event_name"),
            (json!(null), "event_list"),
            (json!(vec![w; MAX_EVENTS + 1]), "event_limit"),
        ] {
            assert_eq!(replay(&trace(rows)), Err(err));
        }
        for (key, value, err) in [
            ("window_ms", 0, "event_window"),
            ("allowed_lateness_ms", -1, "event_lateness"),
            ("extra", 0, "event_fields"),
            ("allowed_lateness_ms", i64::MAX, "event_time_range"),
        ] {
            let mut input = trace(json!([a]));
            input[key] = json!(value);
            assert_eq!(replay(&input), Err(err));
        }
    }
}
