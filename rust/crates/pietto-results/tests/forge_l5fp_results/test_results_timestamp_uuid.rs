//! `tests/test_results_timestamp_uuid.py`: source scalar meaning is acquired and checked
//! independently, its law is closed, and observations, values and documents cannot lie about it.

use std::sync::Arc;

use pietto_emit::_project::project_scalar_meaning::{
    Declared, Meaning, Resolution, ScalarMeaningBundle, ScalarMeaningEntry, TimestampMeaning,
    UUIDMeaning, acquire_scalar_meaning, verify_scalar_meaning,
};
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::py::{
    ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification,
    TimestampMeaningOrUUIDMeaning as Law,
};
use pietto_observe::_project::project_result_contract_pure_boundary::{
    DocumentLimits, decode_contract, encode_document,
};
use pietto_plan::_project::project_sql_emission_parameters::{Date, Datetime};
use pietto_plan::_project::project_sql_plan::ProjectSQLPort;
use pietto_results::_project::project_arrow_result::{
    _uuid_representations, _value, UUIDRepresentationRequest, Value,
};
use pietto_results::_project::project_result_binding::{
    Observed, ProducerObservation, bind_producer,
};
use pietto_results::_project::project_result_contract::{
    ResultShape, build_result_contract, verify_result_contract,
};
use pietto_results::_project::project_result_contract_portable::export_result_contract;
use pietto_results::_project::project_result_output::prepare_output;
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};

use crate::forge::{
    Fixture, HIGH, LOW, Policy, TARGETS, build_neutral, drop_last, emission_input, int, int_column,
    numbered, reversed, s, scalar, table_source, with_entry, with_observation,
};
use crate::forge_l5fp_results::common::{At, at, pop, temporal_columns, temporal_fixture};

/// A field-by-field copy of `entry` (`dataclasses.replace` without changes).
fn copied(entry: &ScalarMeaningEntry) -> ScalarMeaningEntry {
    ScalarMeaningEntry {
        ordinal: entry.ordinal,
        source_port: entry.source_port.clone(),
        declared: entry.declared.clone(),
        canonical: entry.canonical.clone(),
        resolution: entry.resolution.clone(),
        law: entry.law.clone(),
    }
}

fn bundle_of(
    bundle: &ScalarMeaningBundle,
    entries: Vec<Arc<ScalarMeaningEntry>>,
) -> Arc<ScalarMeaningBundle> {
    Arc::new(ScalarMeaningBundle {
        verification: bundle.verification.clone(),
        entries,
    })
}

/// `bundle` with its first entry changed.
fn first_changed(
    bundle: &ScalarMeaningBundle,
    change: impl FnOnce(&mut ScalarMeaningEntry),
) -> Arc<ScalarMeaningBundle> {
    let entries = with_entry(&bundle.entries, 0, |entry| {
        let mut entry = copied(entry);
        change(&mut entry);
        Arc::new(entry)
    });
    bundle_of(bundle, entries)
}

/// The bundle a fixture's emission was verified with.
fn meaning_of(f: &Fixture) -> Arc<ScalarMeaningBundle> {
    f.meaning.clone().expect("scalar meaning")
}

/// `emit_project_sql(checked, temporal_input(target), scalar_meaning=bad).status`.
fn emitted_status(f: &Fixture, bad: Arc<ScalarMeaningBundle>) -> String {
    let outcome = emit_project_sql(&f.ast, &f.checked, &f.encoded, None, Some(bad));
    assert!(outcome.artifact.is_none());
    outcome.status.to_string()
}

/// tests/test_results_timestamp_uuid.py::test_independent_meaning_correspondence_rejects_grafts
///
/// `copy(entry.declared)` is the second entry's declaration (a `TypeExpr` is an arena node: a
/// copy is another node); `ordinal=True` is the value `1` (an `i64` holds no bool). The
/// `acquire_scalar_meaning` guard: `verify_scalar_meaning` reads `_sources` and `verify_entries`
/// only, never `acquire_scalar_meaning`.
#[test]
fn test_independent_meaning_correspondence_rejects_grafts() {
    let f = temporal_fixture("meaning_grafts", "postgres", false);
    let other = temporal_fixture("meaning_grafts_mysql", "mysql", false);
    let bundle = meaning_of(&f);
    let entries = &bundle.entries;
    let second = entries[1].declared.clone();
    let damages: Vec<(&str, Arc<ScalarMeaningBundle>)> = vec![
        (
            "root",
            Arc::new(ScalarMeaningBundle {
                verification: Verification::ProjectSQLPlanVerification(other.checked.clone()),
                entries: entries.clone(),
            }),
        ),
        ("tail", bundle_of(&bundle, drop_last(entries))),
        ("duplicate", bundle_of(&bundle, vec![entries[0].clone(); 4])),
        ("reorder", bundle_of(&bundle, reversed(entries))),
        (
            "port",
            first_changed(&bundle, |e| {
                let OrCompiled::Project(p) = &e.source_port else {
                    panic!("plan port")
                };
                e.source_port = OrCompiled::Project(Arc::new(ProjectSQLPort {
                    r#ref: p.r#ref.clone(),
                    owner: p.owner.clone(),
                    field: p.field.clone(),
                    identity: p.identity.clone(),
                    producer_port: p.producer_port.clone(),
                }));
            }),
        ),
        (
            "declared",
            first_changed(&bundle, |e| {
                assert!(matches!(&second, Declared::TypeExpr(_)));
                e.declared = second.clone();
            }),
        ),
        (
            "canonical",
            first_changed(&bundle, |e| e.canonical = Arc::new((*e.canonical).clone())),
        ),
        (
            "resolution",
            first_changed(&bundle, |e| {
                let Resolution::Module(module) = &e.resolution else {
                    panic!("module resolution")
                };
                e.resolution = Resolution::Module(Arc::new((**module).clone()));
            }),
        ),
        ("ordinal", first_changed(&bundle, |e| e.ordinal = 1)),
    ];
    verify_scalar_meaning(&f.ast, &bundle, &f.checked).expect("unchanged");
    for (damage, bad) in damages {
        assert_py_err!(
            verify_scalar_meaning(&f.ast, &bad, &f.checked),
            ScalarMeaningError
        );
        assert_eq!(emitted_status(&f, bad), "INPUT_REJECTED", "{damage}");
    }
}

/// tests/test_results_timestamp_uuid.py::test_meaning_law_is_closed_before_emission
///
/// `lower=(True, 1, 1, 0, 0, 0, 0)` and `byte_width=True` are bools in `i64` fields: the first
/// is type-enforced (its int value is the `lower=(1, 1, 1, ...)` case), the second is checked as
/// its int value `1`.
#[test]
fn test_meaning_law_is_closed_before_emission() {
    let f = temporal_fixture("meaning_law", "postgres", false);
    let bundle = meaning_of(&f);
    let changes: [(usize, &str); 7] = [
        (0, "calendar"),
        (0, "resolution"),
        (0, "timezone"),
        (0, "lower"),
        (0, "upper"),
        (2, "byte_order"),
        (2, "byte_width"),
    ];
    for (position, change) in changes {
        let law = match &bundle.entries[position].law {
            Law::TimestampMeaning(law) => {
                let mut law = (**law).clone();
                match change {
                    "calendar" => law.calendar = "julian".into(),
                    "resolution" => law.resolution = "millisecond".into(),
                    "timezone" => law.timezone = "UTC".into(),
                    "lower" => law.lower = vec![1, 1, 1, 0, 0, 0, 0],
                    _ => law.upper = vec![9999, 12, 31, 23, 59, 59, 999_999],
                }
                Law::TimestampMeaning(Arc::new(law))
            }
            Law::UUIDMeaning(law) => {
                let mut law = (**law).clone();
                match change {
                    "byte_order" => law.byte_order = "little_endian".into(),
                    _ => law.byte_width = 1,
                }
                Law::UUIDMeaning(Arc::new(law))
            }
        };
        let entries = with_entry(&bundle.entries, position, |entry| {
            let mut entry = copied(entry);
            entry.law = law.clone();
            Arc::new(entry)
        });
        let bad = bundle_of(&bundle, entries);
        assert_py_err!(
            verify_scalar_meaning(&f.ast, &bad, &f.checked),
            ScalarMeaningError,
            "MEANING_LAW"
        );
        assert_eq!(emitted_status(&f, bad), "INPUT_REJECTED", "{change}");
    }
}

/// tests/test_results_timestamp_uuid.py::test_meaning_corruption_invalidates_already_built_artifact
///
/// `object.__setattr__(bundle, "entries", before[:-1])` changes the bundle the artifact and the
/// contract share; a bundle is immutable behind its `Arc` (type-enforced for the built
/// artifact), so the neutral contract is re-rooted on the corrupted copy: it no longer verifies.
#[test]
fn test_meaning_corruption_invalidates_already_built_artifact() {
    let f = temporal_fixture("meaning_corruption", "postgres", false);
    let bundle = meaning_of(&f);
    let bad = bundle_of(&bundle, drop_last(&bundle.entries));
    let forged = graft_arc!(f.contract, scalar_meaning = Some(bad));
    assert_py_err!(
        verify_result_contract(&f.ast, &forged, &f.verification()),
        ResultError,
        "MEANING_FIELDS"
    );
    verify_result_contract(&f.ast, &f.contract, &f.verification()).expect("unchanged");
}

fn datetime(parts: [u32; 7]) -> Datetime {
    let [year, month, day, hour, minute, second, microsecond] = parts;
    Datetime {
        date: Date {
            year: year as i32,
            month,
            day,
        },
        hour,
        minute,
        second,
        microsecond,
        utcoffset: None,
    }
}

fn naive(parts: [u32; 7]) -> Value {
    Value::Datetime {
        value: datetime(parts),
        fold: 0,
    }
}

/// `TIME_COMPONENTS`, `TIME_TICKS`.
const TIMES: [([u32; 7], i64); 10] = [
    ([1000, 1, 1, 0, 0, 0, 0], -30_610_224_000_000_000),
    ([1969, 12, 31, 23, 59, 59, 999_999], -1),
    ([1970, 1, 1, 0, 0, 0, 0], 0),
    ([1970, 1, 1, 0, 0, 0, 1], 1),
    ([2000, 2, 29, 12, 34, 56, 123_456], 951_827_696_123_456),
    ([2024, 2, 29, 23, 59, 59, 999_999], 1_709_251_199_999_999),
    ([9000, 1, 1, 0, 0, 0, 1], 221_845_392_000_000_001),
    ([9999, 12, 31, 23, 59, 59, 499_999], 253_402_300_799_499_999),
    ([1970, 1, 1, 0, 0, 0, 0], 0),
    ([1970, 1, 1, 0, 0, 0, 0], 0),
];

/// `UUID_HEX`.
const UUID_HEX: [&str; 10] = [
    "00112233445566778899aabbccddeeff",
    "00000000000000000000000000000000",
    "ffffffffffffffffffffffffffffffff",
    "0123456789abcdeffedcba9876543210",
    "00110022003300440055006600770088",
    "00112233445566778899aabbccddeeff",
    "ffffffffffffffffffffffffffffffff",
    "00000000000000000000000000000000",
    "00112233445566778899aabbccddeeff",
    "00112233445566778899aabbccddeeff",
];

fn uuid(hex: &str) -> u128 {
    u128::from_str_radix(hex, 16).expect("hex")
}

/// A producer row's UUID value: PostgreSQL's `uuid.UUID`, MySQL's 16 bytes.
fn row_uuid(target: &str, value: u128) -> Value {
    if target == "postgres" {
        Value::Uuid(value)
    } else {
        Value::Bytes(value.to_be_bytes().to_vec())
    }
}

fn same(a: &Value, b: &Value) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// tests/test_results_timestamp_uuid.py::test_checked_producer_exact_ticks_bytes_and_all_old_scalar_requests
///
/// `ARROW_DEPENDENCY_MISSING` has no Rust counterpart (arrow-rs is linked): the policy binds.
#[test]
fn test_checked_producer_exact_ticks_bytes_and_all_old_scalar_requests() {
    for target in TARGETS {
        let f = temporal_fixture("temporal_ticks", target, true);
        let bundle = meaning_of(&f);
        let InspectionArtifact::Project(artifact) = &f.artifact else {
            panic!("project artifact")
        };
        let request = &artifact.base().expect("base").request;
        assert!(Arc::ptr_eq(
            f.producer
                .contract
                .scalar_meaning
                .as_ref()
                .expect("neutral"),
            &bundle
        ));
        assert!(Arc::ptr_eq(
            request.scalar_meaning.as_ref().expect("request"),
            &bundle
        ));
        let (stamp, key) = (
            scalar(&f.producer.fields[0]).leaf(),
            scalar(&f.producer.fields[2]).leaf(),
        );
        for ((parts, ticks), hex) in TIMES.into_iter().zip(UUID_HEX) {
            let value = _value(&naive(parts), &stamp, false).expect("ticks");
            assert!(same(&value, &int(ticks.into())), "{parts:?}");
            let value = _value(&row_uuid(target, uuid(hex)), &key, false).expect("bytes");
            assert!(same(
                &value,
                &Value::Bytes(uuid(hex).to_be_bytes().to_vec())
            ));
        }
        let uuid = |i| [2, 3].contains(&i).then(|| "uuid".to_owned());
        assert_eq!(
            _uuid_representations(&f.producer, &None).expect("default"),
            (0..9).map(uuid).collect::<Vec<_>>()
        );
        let requests: Vec<_> = (f.producer.fields.iter().enumerate())
            .map(|(i, b)| {
                [2, 3].contains(&i).then(|| {
                    Arc::new(UUIDRepresentationRequest {
                        field: b.field().clone(),
                        representation: "binary16".to_owned(),
                    })
                })
            })
            .collect();
        let binary = |i| [2, 3].contains(&i).then(|| "binary16".to_owned());
        assert_eq!(
            _uuid_representations(&f.producer, &Some(requests.clone())).expect("requested"),
            (0..9).map(binary).collect::<Vec<_>>()
        );
        let policy = Policy {
            uuid_representations: Some(requests),
            ..Policy::default()
        };
        assert!(policy.bind(&f.producer).is_ok());
    }
}

/// tests/test_results_timestamp_uuid.py::test_temporal_carrier_and_precise_endpoint_policy
///
/// Subclass instances (`DatetimeSubclass`, `UUIDSubclass`, `BytesSubclass`), `bytearray`,
/// `memoryview` and `CoercibleScalar` are `Value::Other` (exact types only).
#[test]
fn test_temporal_carrier_and_precise_endpoint_policy() {
    for target in TARGETS {
        let f = temporal_fixture("temporal_values", target, true);
        let stamp = scalar(&f.producer.fields[0]).leaf();
        let aware = Value::Datetime {
            value: Datetime {
                utcoffset: Some(0),
                ..datetime([1970, 1, 1, 0, 0, 0, 0])
            },
            fold: 0,
        };
        let folded = Value::Datetime {
            value: datetime([1970, 1, 1, 0, 0, 0, 0]),
            fold: 1,
        };
        for value in [
            Value::Date(Date {
                year: 1970,
                month: 1,
                day: 1,
            }),
            Value::Other,
            aware,
            folded,
            naive([999, 12, 31, 23, 59, 59, 999_999]),
            naive([9999, 12, 31, 23, 59, 59, 500_000]),
            int(0),
            Value::Float(0.0),
            s("1970-01-01"),
            Value::Other,
        ] {
            assert_py_err!(_value(&value, &stamp, false), ResultError, "VALUE_DOMAIN");
        }
        let last = _value(&naive([9999, 12, 31, 23, 59, 58, 999_999]), &stamp, false);
        assert!(same(
            &last.expect("in range"),
            &int(253_402_300_798_999_999)
        ));
        let key = scalar(&f.producer.fields[2]).leaf();
        let identifier = uuid("00112233445566778899aabbccddeeff");
        let invalid = if target == "postgres" {
            Value::Bytes(identifier.to_be_bytes().to_vec())
        } else {
            Value::Uuid(identifier)
        };
        for value in [
            invalid,
            Value::Other,
            Value::Bytes(Vec::new()),
            Value::Bytes(vec![b'x'; 15]),
            Value::Bytes(vec![b'x'; 17]),
            Value::Other,
            Value::Other,
            s("00112233-4455-6677-8899-aabbccddeeff"),
            int(1),
            Value::Bool(true),
            Value::Other,
        ] {
            assert_py_err!(_value(&value, &key, false), ResultError, "VALUE_DOMAIN");
        }
    }
}

/// tests/test_results_timestamp_uuid.py::test_observed_meaning_and_storage_lies_precede_arrow
///
/// `fractional_seconds=6.0` and `byte_width=16.0` are type-enforced (`Option<i64>`, `i64`).
#[test]
fn test_observed_meaning_and_storage_lies_precede_arrow() {
    for target in TARGETS {
        let f = temporal_fixture("temporal_lies", target, true);
        let observations = f.observations();
        let timestamp = |timezone: &str| {
            Law::TimestampMeaning(Arc::new(TimestampMeaning {
                timezone: timezone.to_owned(),
                ..TimestampMeaning::default()
            }))
        };
        let little = Law::UUIDMeaning(Arc::new(UUIDMeaning {
            byte_order: "little_endian".to_owned(),
            ..UUIDMeaning::default()
        }));
        type Change = Box<dyn Fn(&mut ProducerObservation)>;
        let changes: Vec<(usize, Change)> = vec![
            (0, Box::new(|o| o.fractional_seconds = Some(3))),
            (0, Box::new(|o| o.carrier = "int".to_owned())),
            (0, Box::new(move |o| o.meaning = Some(timestamp("UTC")))),
            (2, Box::new(move |o| o.meaning = Some(little.clone()))),
            (2, Box::new(|o| o.carrier = "str".to_owned())),
            (2, Box::new(|o| o.lower = Some(0))),
            (
                4,
                Box::new(|o| o.meaning = Some(Law::UUIDMeaning(Arc::new(UUIDMeaning::default())))),
            ),
        ];
        for (position, change) in changes {
            let mut values = observations.clone();
            change(&mut values[position]);
            assert_py_err!(f.bind(&values), ResultError, "PRODUCER_OBSERVATION");
        }
        let no_meaning = build_result_contract(&f.ast, &f.verification(), None).expect("contract");
        let observed: Vec<Observed> = observations.iter().cloned().map(Observed::Scalar).collect();
        assert_py_err!(
            bind_producer(&no_meaning, &f.artifact, &observed, None, None),
            ResultError,
            "PRODUCER_ROOT"
        );
        let bad = with_observation(&f.producer, 0, |o| o.fractional_seconds = Some(3));
        assert_py_err!(
            Policy::default().bind(&bad),
            ResultError,
            "PRODUCER_OBSERVATION"
        );
    }
}

fn get<'v>(value: &'v Json, name: &str) -> Option<&'v Json> {
    let Json::Object(items) = value else {
        return None;
    };
    let key = Key::Str(PyStr::from(name));
    items.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

fn items(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        _ => panic!("not a list"),
    }
}

/// tests/test_results_timestamp_uuid.py::test_conditional_meaning_codec_and_independent_live_correspondence
///
/// The `_pietto_results_correspondence` halves (a coherent swap of two source ports, a document
/// without meaning) are refused by that Python checker only, which has no Rust counterpart; the
/// codec halves and the export's facts are ported.
#[test]
fn test_conditional_meaning_codec_and_independent_live_correspondence() {
    let limits = DocumentLimits::default();
    for target in TARGETS {
        let f = temporal_fixture("temporal_codec", target, true);
        let exported =
            export_result_contract(&f.ast, &f.contract, &f.verification(), limits).expect("export");
        let data = exported.canonical_bytes().to_vec();
        let document = decode_contract(&data, limits)
            .and_then(|view| view.document())
            .expect("document");
        let meaning = get(&document, "scalar_meaning").expect("scalar_meaning");
        assert_eq!(items(get(meaning, "sources").expect("sources")).len(), 4);
        assert!(get(&document, "statement_clock").is_none());
        let meanings: Vec<Option<String>> = items(get(&document, "fields").expect("fields"))
            .iter()
            .map(|field| get(field, "meaning").map(|m| format!("{m:?}")))
            .collect();
        let expected: Vec<Option<String>> = (0..9)
            .map(|i| (i < 4).then(|| format!("{:?}", Json::Int(PyInt::from(i)))))
            .collect();
        assert_eq!(meanings, expected);
        let reread =
            |bad: &Json| encode_document(bad, limits).and_then(|b| decode_contract(&b, limits));
        let mut bad = document.clone();
        pop(&mut bad, &[At::K("fields"), At::I(0)], "meaning");
        assert_py_err!(reread(&bad), ContractDocumentError);
        let mut bad = document.clone();
        let upper = at(
            &mut bad,
            &[
                At::K("scalar_meaning"),
                At::K("sources"),
                At::I(0),
                At::K("law"),
                At::K("upper"),
            ],
        );
        let Json::Array(upper) = upper else {
            panic!("upper")
        };
        *upper.last_mut().expect("microsecond") = Json::Int(PyInt::from(999_999));
        assert_py_err!(reread(&bad), ContractDocumentError);
    }
}

/// A Timestamp that `local` or `now()` gives has the word of its meaning in the document, beside a
/// law of its own.
#[test]
fn a_computed_meaning_is_a_word_and_a_law_of_the_document() {
    let source = "shape Row:\n    at: Instant\nsource rows: Row = postgres.table(\"t\")\n\
                  table result:\n    from rows\n    select:\n        shown = local(at, \"UTC\")\n        seen = now()\n";
    let (ast, checked) = build_neutral("computed_meaning", source);
    let bundle = acquire_scalar_meaning(&ast, &checked).expect("meaning");
    let verification = Verification::ProjectSQLPlanVerification(checked);
    let contract = build_result_contract(&ast, &verification, Some(&bundle)).expect("contract");
    let limits = DocumentLimits::default();
    let exported = export_result_contract(&ast, &contract, &verification, limits).expect("export");
    let document = decode_contract(exported.canonical_bytes(), limits)
        .and_then(|view| view.document())
        .expect("document");
    let fields = items(get(&document, "fields").expect("fields"));
    for (field, word) in fields.iter().zip(["zone_conversion", "statement_clock"]) {
        assert_eq!(get(field, "meaning"), Some(&Json::Str(PyStr::from(word))));
        assert!(get(&document, word).is_some(), "{word}");
    }
}

/// tests/test_results_timestamp_uuid.py::test_clock_and_source_meanings_are_not_grafted
#[test]
fn test_clock_and_source_meanings_are_not_grafted() {
    let columns = temporal_columns("postgres", false);
    let source =
        table_source("postgres", &columns) + "        seen = now()\n        again = now()\n";
    let (ast, checked) = build_neutral("clocked", &source);
    let bundle = acquire_scalar_meaning(&ast, &checked).expect("meaning");
    let verification = Verification::ProjectSQLPlanVerification(checked.clone());
    let built = build_result_contract(&ast, &verification, Some(&bundle)).expect("contract");
    let expected: Vec<Meaning> = (bundle.entries.iter())
        .map(|e| Meaning::Entry(e.clone()))
        .chain([Meaning::Clock, Meaning::Clock])
        .collect();
    let fields = &built.shape.fields;
    assert_eq!(fields.len(), expected.len());
    for (field, meaning) in fields.iter().zip(&expected) {
        assert!(field.meaning.as_ref().is_some_and(|m| m.same(meaning)));
    }
    verify_result_contract(&ast, &built, &verification).expect("unchanged");
    for (position, graft) in [
        (4, Meaning::Entry(bundle.entries[0].clone())),
        (0, Meaning::Clock),
    ] {
        let fields = with_entry(fields, position, |field| {
            graft_arc!(field, meaning = Some(graft.clone()))
        });
        let bad = graft_arc!(built, shape = Arc::new(ResultShape { fields }));
        assert_py_err!(
            verify_result_contract(&ast, &bad, &verification),
            ResultError,
            "FIELD"
        );
    }
}

/// tests/test_results_timestamp_uuid.py::test_a_timestamp_output_without_source_meaning_is_refused_before_it_runs
///
/// The `computed-now` case at the check `execute()` and `save()` run while they prepare the
/// result (`prepare_output`, before any connection or workspace; pietto-execution maps it to
/// `PIE-R1004`/`MEANING_OUTPUT`). The parameter and collected cases reach the same loop over the
/// output's Timestamp and UUID leaves; the forged `WorkspaceRef` and the `open_workspace` guard
/// have no counterpart here (no workspace is reached).
#[test]
fn test_a_timestamp_output_without_source_meaning_is_refused_before_it_runs() {
    let columns = numbered(
        vec![int_column("postgres", "id", "id", 64, (LOW, HIGH))],
        |_| false,
    );
    let source = table_source("postgres", &columns) + "        c = coalesce(now(), now())\n";
    let (ast, checked) = build_neutral("now_output", &source);
    let encoded = emission_input("postgres", &columns);
    let outcome = emit_project_sql(&ast, &checked, &encoded, None, None);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
    let artifact = InspectionArtifact::Project(outcome.artifact.clone().expect("artifact"));
    assert_py_err!(
        prepare_output(&artifact, None),
        ScalarMeaningError,
        "^MEANING_OUTPUT$"
    );
}

/// tests/test_results_timestamp_uuid.py::test_a_mysql_timestamp_parameter_output_is_refused_before_it_runs
///
/// `typed_case(tmp, "mysql", body)`'s project (dumped by `stage2/prep/l5fp-results/
/// dump_results_fixtures.py`) emits VERIFIED; `execute()` and `save()` refuse it at the check they
/// run while they prepare the result (`prepare_output`, before any connection or workspace;
/// pietto-execution maps it to `PIE-R1004`/`MEANING_OUTPUT`), as the PostgreSQL case above. The
/// forged `WorkspaceRef` and the `open_workspace` guard have no counterpart (no workspace is
/// reached).
#[test]
fn test_a_mysql_timestamp_parameter_output_is_refused_before_it_runs() {
    let all = pyvalue::json_read::loads(
        &PyStr::from(include_str!("../fixtures/forge_l5fp_results.json")),
        &mut Default::default(),
    )
    .expect("fixture JSON");
    let item = |key: &str| {
        let Json::Object(pairs) = &all else {
            panic!("fixture")
        };
        let Some((_, Json::Object(item))) =
            (pairs.iter()).find(|(k, _)| *k == Key::Str(PyStr::from("mysql_timestamp_parameter")))
        else {
            panic!("mysql_timestamp_parameter")
        };
        let Some((_, Json::Str(text))) =
            item.iter().find(|(k, _)| *k == Key::Str(PyStr::from(key)))
        else {
            panic!("{key}")
        };
        text.as_str().expect("UTF-8").to_owned()
    };
    let (ast, checked) = build_neutral("mysql_timestamp_parameter", &item("source"));
    let outcome = emit_project_sql(&ast, &checked, item("contract").as_bytes(), None, None);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
    let artifact = InspectionArtifact::Project(outcome.artifact.clone().expect("artifact"));
    assert_py_err!(
        prepare_output(&artifact, None),
        ScalarMeaningError,
        "^MEANING_OUTPUT$"
    );
}
