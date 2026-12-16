# Replay a finite event trace

Use `pietto-import replay-events FILE` to review how retries, corrections
and late arrivals affect **counts by key** in fixed event-time windows.
The experimental Linux command reads a single ordered JSON trace and
prints one report. It starts no worker, subscribes to no source and
writes no checkpoint. [Finite result delivery](../../docs/execution.md)
has a separate contract.

## Try a late correction

From the root of the Pietto checkout, create a synthetic trace. Times are
signed integer milliseconds since the Unix epoch (UTC). The window width
is 10 ms and the lateness allowance is 2 ms.

```sh
work=$(mktemp -d)
cat > "$work/events.json" <<'JSON'
{
  "window_ms": 10,
  "allowed_lateness_ms": 2,
  "events": [
    {"kind":"add", "id":"a", "key":"north", "time_ms":3},
    {"kind":"watermark", "time_ms":10},
    {"kind":"add", "id":"b", "key":"north", "time_ms":8},
    {"kind":"retract", "id":"a"},
    {"kind":"add", "id":"a", "key":"north", "time_ms":3},
    {"kind":"watermark", "time_ms":12},
    {"kind":"retract", "id":"b"},
    {"kind":"add", "id":"c", "key":"north", "time_ms":12}
  ]
}
JSON
cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
    --bin pietto-import -- replay-events "$work/events.json"
```

At watermark 10 the first window is still open. The arrival of `b` and
the retraction of `a` apply. The retry of `a` leaves it retracted. Watermark
12 settles the window, so the next retraction arrives too late.

| Report section | Key | Window | Closes at | Count | Active IDs |
| --- | --- | --- | ---: | ---: | --- |
| `settled` | north | [0, 10) | 12 | 1 | b |
| `pending` | north | [10, 20) | 22 | 1 | c |

## Rules for interpreting a trace

Supply exactly the fields in the example for the root and each event kind.
Array order is arrival order. The event clock can move backwards. Watermarks
must be nondecreasing and apply to **all** keys. Use a trace with one
explicitly coordinated watermark. The tool cannot infer progress from
timestamps, elapsed time, partition idleness or end of file.

- Each positive `window_ms` defines equal windows aligned to the epoch.
  Include the start and exclude the end, even before the epoch. A window
  settles when the watermark reaches its end plus nonnegative
  `allowed_lateness_ms`. Without a watermark, every window stays pending.
- An `add` supplies a stable ID, a key and the original event time. A
  `retract` references a previously seen add by its ID and uses that add's
  key and time. Retrying either operation is a duplicate, even after
  settlement. The same ID with a changed key or time is an error. Use a
  new ID for a replacement. Each operation is independent. Inspect both
  outcomes if a correction moves an event across windows.
- `decisions` preserves every input record, its one-based ordinal and its
  status. `applied_late` means the original event time is behind the
  watermark and its window remains open. `applied` covers other accepted
  changes. `too_late` and `duplicate` leave counts unchanged. A first add
  after closure still reserves its ID. A watermark row has status
  `watermark`. Keep the report as private as the input.
- Both window lists sort by start then exact key. IDs retain their original
  arrival order. Windows with every admitted event retracted remain visible
  with count zero. Keys and windows with no admitted event have no row.

## Bounds and failure

The input must be a regular UTF-8 JSON file up to 1 MiB with at most
4,096 records. IDs and keys are case-sensitive strings of 1 to 128 UTF-8
bytes, with no control characters. They undergo no normalization. All
times, durations and derived boundaries must fit signed 64-bit integers.

Missing, duplicate or extra fields, unknown IDs in retractions, conflicting
IDs, regressing watermarks, limits and arithmetic overflow reject the
whole report. Exit 2 gives a JSON error on stderr and no result on stdout.
State and retry identities last for one invocation. After cancellation
replay the complete original trace. A settled row establishes only the
outcome under these supplied watermarks. The tool cannot confirm source
completeness, delivery guarantees or downstream recovery.
