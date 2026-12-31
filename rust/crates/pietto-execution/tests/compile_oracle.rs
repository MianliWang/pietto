//! `compile_query` (and the `sqlite_file` route's `execution_facts`) against the oracle over every
//! exec baseline input that compiles a query: `tools/execution/dump_compile.py` wrote
//! `tests/vectors/compile.vectors.zst` (or `PIETTO_COMPILE_VECTORS`); the inputs are read from the
//! exec baseline (`tests/fixtures/projects`). A compiled query is also exported, and its bundle
//! loaded under its own records, a wrong pin, a wrong compatibility and less its last byte. A
//! recorded export holds the compiled description, so the text of the live one is compared with it.
//! 0.2.3 refused the bundle of a DuckDB or SQLite query, so its load is compared with the query.
//! The fixtures' MySQL facts hold the statement's optimizer hint, added by hand; an emission that
//! states a place of None is recorded from today's build.

#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

#[path = "common/projects.rs"]
mod projects;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "common/words.rs"]
mod words;

use pietto_exec::_project::project_public_execution as composition;
use pietto_exec::py::ArtifactFields;
use pietto_execution::execution::_errors::{Failure, Raised, bundle_failure, failure};
use pietto_execution::execution::{_query, _sqlite};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{
    VERSIONS, Value as CompiledValue, content_pin,
};
use pietto_project_base::_project::recorded_payload;
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};
use sha2::{Digest, Sha256};

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(items) = line else {
        panic!("not an object")
    };
    items
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn s(text: &str) -> Json {
    Json::Str(PyStr::from(text))
}

fn opt(text: &Option<String>) -> Json {
    text.as_deref().map_or(Json::Null, s)
}

fn int(n: i64) -> Json {
    Json::Int(PyInt::from(n))
}

fn sha(bytes: &[u8]) -> Json {
    s(&Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>())
}

fn triple((a, b, c): &(String, String, bool)) -> Json {
    Json::Array(vec![s(a), s(b), Json::Bool(*c)])
}

fn facts(f: &_sqlite::SQLiteExecutionFacts) -> Json {
    let source = |t: &_sqlite::SQLiteSourceTable| {
        let field = |f: &_sqlite::SQLiteSourceField| {
            Json::Array(vec![
                s(&f.column),
                s(&f.tag),
                Json::Bool(f.nullable),
                f.bounds
                    .map_or(Json::Null, |(lo, hi)| Json::Array(vec![int(lo), int(hi)])),
                f.max_characters.map_or(Json::Null, int),
            ])
        };
        Json::Array(vec![
            s(&t.name),
            Json::Array(t.fields.iter().map(|f| field(f)).collect()),
        ])
    };
    Json::Array(vec![
        Json::Array(f.sources.iter().map(|t| source(t)).collect()),
        s(&f.sql),
        Json::Array(f.result.iter().map(triple).collect()),
        Json::Array(f.uses.iter().copied().map(int).collect()),
        Json::Array(f.parameters.iter().map(triple).collect()),
        Json::Bool(f.joined),
    ])
}

/// The recorded facts of a SQLite query hold every declared field, every key and whether the
/// statement aggregates; an attempt's hold only the fields that it checks.
fn facts_expectations(got: &[(&str, Json)], want: &mut [(&str, Json)]) {
    let ([(_, Json::Array(got)), ..], [(_, Json::Array(want)), ..]) = (got, want) else {
        return;
    };
    let (Some(Json::Array(got)), Some(Json::Array(want))) = (got.last(), want.last_mut()) else {
        return;
    };
    let (Some(Json::Array(got)), Some(Json::Array(sources))) = (got.first(), want.first_mut())
    else {
        return;
    };
    for (got, source) in got.iter().zip(sources) {
        let (Json::Array(got), Json::Array(source)) = (got, source) else {
            panic!("a source")
        };
        source.pop();
        let (Json::Array(got), Some(Json::Array(fields))) = (&got[1], source.last_mut()) else {
            panic!("fields")
        };
        fields.retain(|field| got.contains(field));
    }
    want.pop();
}

/// A compiled or loaded query as the dump writes it.
fn query(q: &_query::CompiledQuery) -> Json {
    let release = if q._dialect == "sqlite" {
        assert_eq!(q._release, "3.53.2");
        "3.53.1"
    } else {
        &q._release
    };
    let digest = |bytes: &[u8]| {
        if q._dialect != "sqlite" {
            return sha(bytes);
        }
        // Check both current targets (request contract and emission), then compare every
        // other byte against the digest that the 0.2.3 oracle recorded.
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        let target = r#""family":"sqlite","release":"3.53.2""#;
        assert_eq!(text.matches(target).count(), 2);
        sha(text
            .replace(target, r#""family":"sqlite","release":"3.53.1""#)
            .as_bytes())
    };
    Json::Array(vec![
        s("query"),
        s(&q._origin),
        s(q._module.as_str().unwrap()),
        s(&q._kind),
        s(&q._name),
        s(&q._dialect),
        s(release),
        s(&q._literal_policy),
        Json::Array(q._slots.iter().map(|t| s(t)).collect()),
        Json::Array(q._parameters.iter().map(triple).collect()),
        q._main_emits.map_or(Json::Null, Json::Bool),
        q._emission.as_deref().map_or(Json::Null, digest),
        match &q._template {
            _query::Template::SQLite(_) => facts(&_sqlite::execution_facts(&q._template).unwrap()),
            _ => Json::Null,
        },
    ])
}

fn rejected(f: &Failure) -> Json {
    Json::Array(vec![
        s("request_rejected"),
        s(&f.code),
        s(&f.category),
        opt(&f.detail),
        opt(&f.phase),
        opt(&f.sqlstate),
        opt(&f.cause),
    ])
}

/// The frozen dump predates DuckDB's Decimal rules. The verified bytes follow the
/// same plan as min(cost) with a sum and 31-digit result, or a same-type Date
/// equality on the same ordinals with the original Decimal source contract.
/// TA.a permits negation. Its verified output uses the same projection and
/// ranges as negating TA.x, with the column and result contract of TA.a.
/// RIGHT and INNER have equal byte lengths. The right join's verified bytes
/// follow the live inner join with the new source hash and nullable left field.
/// Only the two read sources enter this live contract.
/// The other C22 cells, C23's `having` on a Timestamp and C26's parameter in `on` compute
/// in stages; the generated forms judge the rows of such stages.
/// Other affected documents change only the suggestions below. Their
/// digests are computed independently by substituting in the old bytes.
fn duckdb_expectations(input: &str, want: &mut Vec<(&str, Json)>) {
    let Some(cell) =
        input.strip_prefix("golden-exec-qualification-191f0eed/corpus/inputs/qualification/")
    else {
        return;
    };
    let sha = match cell {
        "C22/A1" => "b5933fd352cc1be86dd5c0a6cc961341fa0f409bd94b0ec1f7e4e4bd4816f9e4",
        "C22/A2" => "6593c02f9eca190904c48d9a656860a5a2681376ceb34898a2b4d86c8c14028c",
        // A3 gives both nested additions a BIGINT conversion before use.
        "C22/A3" => "f1675b9a38ee02a59f8d9b63477882b067c2631409be9525f225ef2009e16cef",
        "C22/A4" => "e24e3fd9d8c598bc90539de6f3c8e1b8ed92def61411ed15f2dc5fe634b6f0e4",
        "C22/B1" => "fb40f14c14ced799dcf84a9a120c8deb773bbdcea82fbe572aa5ad1219d402f2",
        // T1's stage, read once, is inlined and selects only the fields read later.
        "C22/T1" => "f53b83bc6b5e5838ec9983ad80ca8e6c26d38c31d8f174c245c79d11a36cb027",
        "C22/T2" => "bc9436a2d73e625c7a763fc72fa51e9bb9cb1b1849bf11f68f7866feb7562347",
        "C22/T3" => "db983c1afec95e67ed9471d3c7bc313a7d62c01dd9b79a19b4dfe8f21496434f",
        "C24/division-forward" => {
            "2237ba3fdb13ee4d95cc32d6ea2bc2601426c638cadd1fe51afe6da29eb36047"
        }
        "C23/field-beyond-38-digits-forward" => {
            "85b2980571483eb6f8760bb7ccfcc4db56b725f84efffd40d85cdda54616e7d9"
        }
        "C23/parameter-unread-forward" => {
            "9c108d103a64540fa96f0f46f49266e6ba257793fb7c9142601688f63f50a400"
        }
        "C23/T-separator-forward" => {
            "5ea71c4911a4a2ae92974b5e862a237a655893285f96b120e3952d703fc8719d"
        }
        "C23/bad-date-forward" => {
            "c45a7477197b6a19160852a86dda3f629b97fc4c54b4edf74c363ef23fbb044d"
        }
        "C24/inf-minus-inf-forward" => {
            "804d3aea2452c52c5ceb9ad41e0739420428d8ed472053204c79dbf149368510"
        }
        "C24/int-sign-forward" => {
            "4d275f312e8683acea1ff9ac415ba2cefc9b277ba08f13fbc5cc7ed768249d7f"
        }
        // Independently emit the same arithmetic on the old compiler with
        // TA.a at most 2^62 - 1 and TA.r fixed at zero. Restore the original
        // input ranges and the full signed result range in those bytes.
        "C24/range-forward" => "aeee349b2d945779fda3adbd23797e2728b28a8c0257e9933ca609f514e0b7da",
        "C24/int-param-forward" => {
            "b6d6f032c66cd1479f86ca2a39f8c803ca09c2d161819be73a0631eca7df16bf"
        }
        "C24/mixed-forward" => "5683e6935cd249f79dbd74e01398ad69b38bb14ac605135320d7ed3ef0518978",
        "C23/having-timestamp-forward" => {
            "5a23cb8943be28b7e0aaaca4b677c8726bf66cc464a64b121847211dc9951985"
        }
        // Two Decimals without a common type compare as pairs; the statement gives ids 2, 6 and 7.
        "C23/wide-decimal-forward" => {
            "7055055f12a7110bc966a5fc4d42c92f7fdf763e7cd42091c91d40fe9b6834dd"
        }
        "C23/sum-decimal-forward" => {
            "14892dd9cee8c4362a32dc6c53f09f9c8349eb5e3d140d6d64af89cabb7bdba6"
        }
        "C26/decimal-key-forward" => {
            "c531aa2519ea0a5560fa29cb9d0695cc60836b925419851ea3987f2c01d219af"
        }
        "C26/right-join-forward" => {
            "d4eee773b6f1f37a371b41be6de57a688414da6f85443d56aa4fdd0b4bd961a4"
        }
        "C26/right-join-nul-forward" => {
            "6e84a623c7d147d0df4cabda0ee39f19ac05da5cbd6ddb645bfe04b54f02f6a8"
        }
        "C26/right-join-parameter-forward" => {
            "1c2542dc0b01c0293c5cca55dd5d9263b6f71cf0d62eb6ff59268320954bd388"
        }
        _ => return,
    };
    let [("out", Json::Array(out))] = want.as_mut_slice() else {
        panic!("expected a refusal in the frozen dump")
    };
    if cell == "C23/bad-date-forward" {
        // The check refuses a day that does not exist.
        out[2] = s(sha);
        out[3] = s(
            "pietto.sql-emission.v1 BLOCKED\nmain.pietto:12:11 PIE-S2105 error: Invalid operands \
             for operator ==: \"2024-02-30\" is no day: February 2024 has 29 days",
        );
        return;
    }
    if matches!(
        cell,
        "C23/T-separator-forward"
            | "C23/field-beyond-38-digits-forward"
            | "C23/parameter-unread-forward"
            | "C26/right-join-nul-forward"
    ) {
        // Keep every blocker, position and hint beyond the changed wording.
        out[2] = s(sha);
        let Json::Str(text) = &out[3] else {
            panic!("expected refusal text")
        };
        let text = text.as_str().expect("expected UTF-8 text");
        let hint = if cell.starts_with("C23/") {
            text.replace(
                "Date and Timestamp fields",
                "Date, Timestamp, Instant, UUID, Bytes and Json fields",
            )
            .replace(
                "query parameters of the same type, and join",
                "query parameters of the same type, or numbers of any two types, and join",
            )
            .replace(
                "and note is not None",
                "and note is not None; write a value that is no column, literal or arithmetic between an exact number and a Float as two comparisons",
            )
            .replace(
                "use the DuckDB storage and domain of the field's logical type",
                "Give this field in the emission contract the storage of its column and a domain that fits the field's type, from the DuckDB column of docs/project-package.md#emission-contract-values. `pietto contract draft --replace NAME` writes the entry of a source again.",
            )
        } else {
            // Stages take the JOIN, so only the NUL is refused.
            let (status, blockers) = text.split_once('\n').expect("a status line");
            let nul = blockers.rfind("blocker ").expect("a blocker");
            format!("{status}\n{}", &blockers[nul..])
        };
        out[3] = s(&hint.replace(
            "declare non-null Int, Text, Bool, Float, Date, Timestamp or Decimal(p, s) parameters, p at \
             most 38, and read each one in a where or having comparison or in selected arithmetic",
            "declare Int, Text, Bool, Float, Date, Timestamp, UUID or Decimal(p, s) parameters, p at \
             most 38, and read each one where this target takes a literal of its type",
        ));
        return;
    }
    let declared: &[(&str, &str)] = match cell {
        "C22/A2" => &[("low", "Int")],
        "C22/A4" => &[("low", "Int"), ("label", "Text")],
        "C22/B1" => &[("min_amount", "Int")],
        "C24/int-param-forward" => &[("k", "Int")],
        "C26/right-join-parameter-forward" => &[("m", "Int")],
        _ => &[],
    };
    let parameters = (declared.iter())
        .map(|(name, tag)| Json::Array(vec![s(name), s(tag), Json::Bool(false)]))
        .collect();
    *out = vec![
        s("query"),
        s("live"),
        s("main.pietto"),
        s(if declared.is_empty() {
            "table"
        } else {
            "query"
        }),
        s("result"),
        s("duckdb"),
        s("2.0.1"),
        s("preserve"),
        Json::Array(vec![]),
        Json::Array(parameters),
        Json::Null,
        s(sha),
        Json::Null,
    ];
}

/// The load of a DuckDB or SQLite query's bundle in place of the recorded refusal: the query itself
/// without its document, then the refusals that a PostgreSQL query's bundle has.
fn adapter_expectations(want: &mut Vec<(&str, Json)>) {
    want.retain(|(key, _)| *key != "export");
    let [("out", Json::Array(out))] = want.as_slice() else {
        panic!("the compiled query alone")
    };
    if out[0] != s("query") {
        return;
    }
    let mut loaded = out.clone();
    loaded[1] = s("bundle");
    loaded[11] = Json::Null;
    let refused = |code, detail| {
        rejected(&failure(
            code,
            Some(detail),
            None,
            None,
            Some("CompiledError"),
        ))
    };
    want.push((
        "load",
        Json::Array(vec![
            Json::Array(loaded),
            refused("PIE-R1007", "bundle_pin_mismatch"),
            refused("PIE-R1005", "accepted_compatibility_mismatch"),
            refused("PIE-R1007", "bundle_pin_mismatch"),
        ]),
    ));
}

/// `sum(id)` without a declared range compiles since it is added in two halves; the recorded refusal
/// asked for a range.
fn sqlite_expectations(input: &str, want: &mut Vec<(&str, Json)>) {
    if !input.contains("/sqlite_file/sum-unproved-") {
        return;
    }
    let sql = "SELECT COALESCE(CASE WHEN SUM(`s0`.`id` >> 32) + (SUM(`s0`.`id` & 4294967295) >> 32) \
         BETWEEN -2147483648 AND 2147483647 \
         THEN (((SUM(`s0`.`id` >> 32) + (SUM(`s0`.`id` & 4294967295) >> 32)) << 32) \
         | (SUM(`s0`.`id` & 4294967295) & 4294967295)) \
         WHEN SUM(`s0`.`id` >> 32) IS NOT NULL THEN ABS(-9223372036854775807 - 1) END, 0) AS `s` \
         FROM `main`.`orders` AS `s0`";
    let array = Json::Array;
    let id = array(vec![
        s("id"),
        s("Int"),
        Json::Bool(false),
        array(vec![int(i64::MIN), int(i64::MAX)]),
        Json::Null,
    ]);
    let total = array(vec![s("s"), s("sqlite_integer"), Json::Bool(false)]);
    *want = vec![(
        "out",
        array(vec![
            s("query"),
            s("live"),
            s("main.pietto"),
            s("query"),
            s("result"),
            s("sqlite"),
            s("3.53.1"),
            s("preserve"),
            array(vec![]),
            array(vec![]),
            Json::Null,
            s("93fd802284110b6d0adb21f0b681d8ee98f13814899cb9a890d9ea8c76b7e877"),
            array(vec![
                array(vec![array(vec![
                    s("orders"),
                    array(vec![id]),
                    array(vec![]),
                ])]),
                s(sql),
                array(vec![total]),
                array(vec![]),
                array(vec![]),
                Json::Bool(false),
                Json::Bool(true),
            ]),
        ]),
    )];
}

#[test]
fn compile_query_matches_the_oracle() {
    let projects = projects::Projects::read();
    let text = crate::vectors::oracle_text("PIETTO_COMPILE_VECTORS", "compile.vectors.zst");
    // `supported_compatibility()`: the schema versions and a code identity of the right shape (the
    // identity is the build's own; R-W9-26 masks it where it is printed).
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    let (mut equal, mut differ) = (0, Vec::new());
    for (number, raw) in text.lines().enumerate() {
        let line = pyvalue::json_read::loads(&PyStr::from(raw), &mut Default::default()).unwrap();
        let line = words::public(line);
        let Json::Str(input) = get(&line, "input") else {
            panic!("input")
        };
        let args = get(&line, "args");
        let arg = |key: &str| match get(args, key) {
            Json::Str(text) => Value::Str(text.clone()),
            _ => panic!("arg {key}"),
        };
        let policy = match args {
            Json::Object(items)
                if items.iter().any(
                    |(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some("literal_policy")),
                ) =>
            {
                arg("literal_policy")
            }
            _ => Value::Str(PyStr::from("preserve")),
        };
        // The harness's exec driver compiles with the input directory as the working directory.
        projects.enter(
            input.as_str().unwrap(),
            arg("dialect").text() == Some("sqlite"),
        );
        let compiled = _query::compile_query(
            &arg("project"),
            &arg("module"),
            &arg("kind"),
            &arg("name"),
            &arg("dialect"),
            &arg("emission_contract"),
            &policy,
            &supported,
        );
        let mut got = vec![(
            "out",
            match &compiled {
                Ok(q) => query(q),
                Err(_query::CompileQueryError::CompileRejected(e)) => Json::Array(vec![
                    s("compile_rejected"),
                    s(&e.status),
                    sha(&e.emission),
                    s(&e.text),
                ]),
                Err(_query::CompileQueryError::RequestRejected(e)) => rejected(&e.failure),
            },
        )];
        let adapter = matches!(arg("dialect").text(), Some("duckdb" | "sqlite"));
        if let Ok(q) = compiled {
            let (recorded, producer) = match (&line, &q._template) {
                (Json::Object(items), _query::Template::Live(template)) => {
                    let export = (items.iter())
                        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some("export")));
                    let producer = match export {
                        Some((_, Json::Array(export))) if export.len() == 6 => match &export[4] {
                            Json::Str(producer) => producer.as_str().unwrap().to_owned(),
                            _ => panic!("producer"),
                        },
                        _ => String::new(),
                    };
                    let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
                        panic!("a compiled artifact")
                    };
                    let root = &artifact.request.verification.completed.root;
                    let text = recorded_payload::encode(&root.description, &producer).unwrap();
                    let text = recorded_orders::unplaced(std::str::from_utf8(&text).unwrap());
                    (text.into_bytes(), producer)
                }
                _ => Default::default(),
            };
            let object = Value::Object(Instance::CompiledQuery(q));
            match _query::export_bundle(&object) {
                Err(e) => got.push(("export", rejected(&e.failure))),
                Ok(bundle) => {
                    let export = (
                        "export",
                        Json::Array(vec![
                            s("bundle"),
                            sha(&recorded),
                            int(i64::try_from(recorded.len()).unwrap()),
                            s(&content_pin(&recorded)),
                            s(&producer),
                            s(&bundle.compatibility),
                        ]),
                    );
                    if !adapter {
                        got.push(export);
                    }
                    let text = |t: &str| Value::Str(PyStr::from(t));
                    let (payload, short) = (
                        Value::Bytes(bundle.payload.clone()),
                        Value::Bytes(bundle.payload[..bundle.payload.len() - 1].to_vec()),
                    );
                    let (pin, wrong_pin) = (text(&bundle.pin), text(&"0".repeat(64)));
                    let (compatibility, wrong) =
                        (text(&bundle.compatibility), text(&"f".repeat(64)));
                    let producer = text(&bundle.producer);
                    let loads = [
                        (&payload, &pin, &compatibility),
                        (&payload, &wrong_pin, &compatibility),
                        (&payload, &pin, &wrong),
                        (&short, &pin, &compatibility),
                    ]
                    .map(|(payload, pin, compatibility)| {
                        match _query::load_bundle(
                            payload,
                            pin,
                            &producer,
                            compatibility,
                            &supported,
                        ) {
                            Ok(q) => query(&q),
                            Err(e) => rejected(&e.failure),
                        }
                    });
                    got.push(("load", Json::Array(loads.into())));
                }
            }
        }
        let mut want: Vec<(&str, Json)> = ["out", "export", "load"]
            .into_iter()
            .filter_map(|key| match &line {
                Json::Object(items) => items
                    .iter()
                    .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
                    .map(|(_, v)| (key, v.clone())),
                _ => None,
            })
            .collect();
        duckdb_expectations(input.as_str().unwrap(), &mut want);
        sqlite_expectations(input.as_str().unwrap(), &mut want);
        facts_expectations(&got, &mut want);
        if adapter {
            adapter_expectations(&mut want);
        }
        if let Some(("load", Json::Array(loads))) = want.last_mut() {
            for load in loads {
                let Json::Array(load) = load else {
                    panic!("load")
                };
                for word in load {
                    // Q17 gave a bundle's refusals new words.
                    if *word == s("internal_compiled_content_pin") {
                        *word = s("bundle_pin_mismatch");
                    } else if *word == s("internal_bundle_code_identity") {
                        *word = s("accepted_compatibility_mismatch");
                    }
                }
            }
        }
        if got == want {
            equal += 1;
        } else {
            let kind = |v: &Json| match v {
                Json::Array(items) => match (items.first(), items.get(1)) {
                    (Some(Json::Str(a)), Some(Json::Str(b))) => {
                        format!(
                            "{}:{}",
                            a.as_str().unwrap_or_default(),
                            b.as_str().unwrap_or_default()
                        )
                    }
                    _ => "?".to_owned(),
                },
                _ => "?".to_owned(),
            };
            *kinds
                .entry(format!(
                    "{:?} {} -> {}",
                    get(args, "dialect"),
                    kind(&want.last().unwrap().1),
                    kind(&got.last().unwrap().1)
                ))
                .or_default() += 1;
            differ.push(format!(
                "line {}: {}\n  rust: {got:?}",
                number + 1,
                &raw[..raw.len().min(600)]
            ));
        }
    }
    for d in differ.iter().take(8) {
        eprintln!("{d}");
    }
    eprintln!(
        "compile_query: {equal} equal, {} differ: {kinds:#?}",
        differ.len()
    );
    assert!(differ.is_empty());
}

#[test]
fn live_plan_verification_is_reused_only_within_the_compilation() {
    use pietto_project_base::_project::project_verification_scope::audit::{Audit, audited};

    // How often each complete check ran.
    let misses = |audit: &Audit| {
        let mut ran = std::collections::BTreeMap::new();
        for (check, _) in audit.calls.iter().filter(|(_, hit)| !hit) {
            *ran.entry(*check).or_insert(0) += 1;
        }
        ran
    };
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let text = |t: &str| Value::Str(PyStr::from(t));
    let supported: Vec<_> = VERSIONS
        .iter()
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    for _ in 0..2 {
        let (compiled, audit) = audited(|| {
            _query::compile_query(
                &text(root),
                &text("main.pietto"),
                &text("table"),
                &text("active_items"),
                &text("postgres"),
                &text("contract.json"),
                &text("preserve"),
                &supported,
            )
        });
        let compiled = compiled.unwrap();
        assert!(audit.divergences.is_empty(), "{:?}", audit.divergences);
        // This project has one plan. Each new call must check it before reusing any mark.
        let mut checks = audit.calls.iter().filter_map(|&(name, hit)| {
            (name == "project_sql_plan_verification._verify_project_sql_plan").then_some(hit)
        });
        assert_eq!(checks.next(), Some(false));
        assert_eq!(checks.next(), Some(true));
        assert!(checks.all(|hit| hit));
        // An export and a load compile once more, and check each subject once, as this compile did.
        let compiling = misses(&audit);
        let query = Value::Object(Instance::CompiledQuery(compiled));
        let (bundle, exporting) = audited(|| _query::export_bundle(&query));
        let bundle = bundle.unwrap();
        let (loaded, loading) = audited(|| {
            _query::load_bundle(
                &Value::Bytes(bundle.payload.clone()),
                &text(&bundle.pin),
                &text(&bundle.producer),
                &text(&bundle.compatibility),
                &supported,
            )
        });
        loaded.unwrap();
        for audit in [exporting, loading] {
            assert!(audit.divergences.is_empty(), "{:?}", audit.divergences);
            assert_eq!(misses(&audit), compiling);
        }
    }
}

/// Q1 (D-L4PG-1): a `module` that names a file whose name is not UTF-8 selects that module, so
/// the verified emission is refused for its path, as `emit-sql --project` refuses it
/// (`stage2/prep/nonutf8cq/dump_case.py` against the 0.2.3 oracle). Linux only: macOS's APFS
/// cannot store the name `\xff.pietto` (EILSEQ), so there the module cannot exist.
#[cfg(target_os = "linux")]
#[test]
fn a_module_that_is_not_utf8_is_refused_for_its_path() {
    use std::os::unix::ffi::OsStrExt as _;
    let fixtures = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/non-utf8-module"
    );
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("non-utf8-module");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (from, to) in [
        ("contract.json", &b"contract.json"[..]),
        ("main.pietto", b"main.pietto"),
        ("pietto.toml", b"pietto.toml"),
        ("ff.pietto", b"\xff.pietto"),
    ] {
        let to = root.join(std::ffi::OsStr::from_bytes(to));
        std::fs::copy(std::path::Path::new(fixtures).join(from), to).unwrap();
    }
    std::fs::write(root.join("é.pietto"), "").unwrap();
    let text = |t: &str| Value::Str(PyStr::from(t));
    let compiled = _query::compile_query(
        &text(root.to_str().unwrap()),
        // `os.fsdecode(b"\xff.pietto")`: a lone U+DCFF.
        &Value::Str(pyvalue::os::fsdecode(std::ffi::OsStr::from_bytes(
            b"\xff.pietto",
        ))),
        &text("query"),
        &text("result"),
        &text("mysql"),
        &text("contract.json"),
        &text("preserve"),
        &[],
    );
    let Err(_query::CompileQueryError::CompileRejected(e)) = compiled else {
        panic!("not a CompileRejected")
    };
    assert_eq!(e.status, "INPUT_REJECTED");
    assert_eq!(
        String::from_utf8(e.emission).unwrap(),
        r#"{"artifact":null,"blockers":[],"cli_errors":[{"kind":"project_path","message":"Project source path must be valid UTF-8 to emit SQL: \"\\udcff.pietto\"; rename it.","path":null}],"diagnostics":[],"format":"pietto.sql-emission.v1","status":"INPUT_REJECTED"}"#.to_owned() + "\n"
    );
    assert_eq!(
        e.text,
        r#"pietto.sql-emission.v1 INPUT_REJECTED
error project_path: Project source path must be valid UTF-8 to emit SQL: "\udcff.pietto"; rename it."#
    );
}

/// D-L3N-3 (lead ruling R-W9-54): a stray `antlr4_python3_runtime` dist-info on `sys.path` whose
/// RECORD claims the imported `antlr4/__init__.py` (`stage2/prep/l3native/divergences/stray/`, on
/// `write_example`'s project, this `postgres-project` fixture) makes the shell's
/// `supported_compatibility()` raise `COMPILED_CODE_ORIGIN` (`owner_versions`), so it passes no
/// values. The live template's build refuses where Python reads it, before anything else can, with
/// the one refusal the shell replays as what it raised; the pure install's failure is
/// `["PIE-R1005", "CODE_IDENTITY", "COMPILED_CODE_ORIGIN", null, null, "CompiledError"]`
/// (`stage2/prep/compiledfix/stray_fields.py`).
#[test]
fn a_raised_code_identity_refuses_where_the_build_reads_it() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let text = |t: &str| Value::Str(PyStr::from(t));
    let compiled = _query::compile_query(
        &text(root),
        &text("main.pietto"),
        &text("table"),
        &text("active_items"),
        &text("postgres"),
        &text("contract.json"),
        &text("preserve"),
        &[],
    );
    let Err(_query::CompileQueryError::RequestRejected(e)) = compiled else {
        panic!("not a RequestRejected")
    };
    assert_eq!(
        *e.failure,
        Failure {
            premise: None,
            column: None,
            rule: None,
            explanation: None,
            code: "PIE-R1005".into(),
            category: "CODE_IDENTITY".into(),
            detail: Some("code_identity_mismatch".into()),
            phase: None,
            sqlstate: None,
            cause: Some("CompiledError".into()),
        }
    );
}

/// D-L3N2-1 (R-W9-54's remainder, PL.139 (1)): the same stray on `load_bundle`. Python's
/// `load_template` reads `supported_compatibility()` first, past only the argument checks, so
/// every call with well-typed records is refused with what it raised (the pure failure above),
/// whatever the bytes and the pin. With no values the load refuses each such call
/// `accepted_compatibility_mismatch` and nothing later, which the shell replays as what it raised;
/// only the argument checks' refusals come first, and the shell passes those through
/// (`stage2/prep/l3strayfix/repro_fields.py`).
#[test]
fn a_raised_code_identity_refuses_every_bundle_past_the_argument_checks() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    let text = |t: &str| Value::Str(PyStr::from(t));
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let Ok(compiled) = _query::compile_query(
        &text(root),
        &text("main.pietto"),
        &text("table"),
        &text("active_items"),
        &text("postgres"),
        &text("contract.json"),
        &text("bind-safe"),
        &supported,
    ) else {
        panic!("not compiled")
    };
    let bundle = _query::export_bundle(&Value::Object(Instance::CompiledQuery(compiled))).unwrap();
    let payload = Value::Bytes(bundle.payload.clone());
    let (pin, producer, compatibility) = (
        text(&bundle.pin),
        text(&bundle.producer),
        text(&bundle.compatibility),
    );
    let load = |payload: &Value, pin: &Value| {
        let Err(e) = _query::load_bundle(payload, pin, &producer, &compatibility, &[]) else {
            panic!("loaded")
        };
        *e.failure
    };
    let identity = Failure {
        premise: None,
        column: None,
        rule: None,
        explanation: None,
        code: "PIE-R1005".into(),
        category: "CODE_IDENTITY".into(),
        detail: Some("accepted_compatibility_mismatch".into()),
        phase: None,
        sqlstate: None,
        cause: Some("CompiledError".into()),
    };
    let short = Value::Bytes(bundle.payload[..bundle.payload.len() - 1].to_vec());
    for (payload, pin) in [
        (&payload, &pin),
        (&payload, &text(&"0".repeat(64))),
        (&short, &pin),
        (&Value::Bytes(Vec::new()), &pin),
        (&Value::Bytes(b"{}".to_vec()), &pin),
    ] {
        assert_eq!(load(payload, pin), identity);
    }
    for (payload, pin, detail) in [
        (&Value::None, &pin, "payload_missing"),
        (&text("bytes"), &pin, "payload_type_mismatch"),
        (&payload, &Value::None, "trust_input_missing"),
        (&payload, &text("pin"), "trust_input_type_mismatch"),
    ] {
        assert_eq!(load(payload, pin).detail.as_deref(), Some(detail));
    }
}

/// Q17: an export of a DuckDB or SQLite query compares what its route reads of the query with what
/// the bundle's bytes give: another query is refused, and so is the same statement over a source
/// with another range, which the SQL does not show.
#[test]
fn an_adapter_query_whose_bytes_give_another_query_has_no_bundle() {
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let text = |t: &str| Value::Str(PyStr::from(t));
    for (fixture, name, dialect, line, other) in [
        (
            "sqlite-project",
            "joined",
            "sqlite",
            "left join c on",
            "inner join c on",
        ),
        (
            "projects/fce817b703147e70/project",
            "result",
            "duckdb",
            "amount >= min_amount",
            "amount > min_amount",
        ),
    ] {
        let root = format!("{}/tests/fixtures/{fixture}", env!("CARGO_MANIFEST_DIR"));
        let query = _query::compile_query(
            &text(&root),
            &text("main.pietto"),
            &text("query"),
            &text(name),
            &text(dialect),
            &text("contract.json"),
            &text("preserve"),
            &supported,
        );
        let Ok(query) = query else {
            panic!("{dialect}: not compiled")
        };
        let own = query._inputs.clone().expect("a live query's inputs");
        let exported = |inputs| {
            let query = _query::_query(
                query._template.clone(),
                "live",
                None,
                None,
                false,
                Some(inputs),
            );
            _query::export_bundle(&Value::Object(Instance::CompiledQuery(query.unwrap())))
                .map_err(|e| (e.failure.code.clone(), e.failure.detail.clone()))
        };
        // No job holds such a query: the job store's template of a bundle refuses it.
        let bundle = exported(own.clone()).expect("a bundle");
        let error = composition::load_template(bundle, &supported).expect_err("a job");
        let failure = bundle_failure(&Raised::from(&error));
        assert_eq!(failure.detail.as_deref(), Some("bundle_inputs_failed"));
        let mut another = own.clone();
        another.modules[0].1 = another.modules[0].1.replace(line, other);
        let mut narrower = own.clone();
        let contract = String::from_utf8(own.contract.clone()).unwrap();
        narrower.contract = contract
            .replacen("9223372036854775807", "9223372036854775806", 1)
            .into_bytes();
        for changed in [another, narrower] {
            assert_ne!(changed, own, "{dialect}");
            let refused = (
                "PIE-R1004".to_owned(),
                Some("internal_bundle_mismatch".to_owned()),
            );
            assert_eq!(exported(changed), Err(refused), "{dialect}");
        }
    }
}

/// PC2.02: a schema-4 root's VERIFIED query compiles to an execution on every dialect, with the
/// fields of its schema-2 twin (the same modules, its dependency's included) and the native-only
/// package flag; a refused one, in the back half or the front half (a wrong root pin), stays the
/// command's document.
/// `export_bundle` refuses it PIE-R1004 `PACKAGE_ROOT_ENTRY`; its twin exports. The Python owner
/// (`test_execution_api_errors.py`) drives the routes on the wheel.
#[test]
fn a_package_root_query_compiles_to_an_execution() {
    use pietto_emit::_project::project_sql_emission_cli::{emit_project, serialize_emission};
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use std::path::Path;
    // `_pietto_project_package._write_package`: namespace `example`, version 1.0.0; its digest.
    let package = |directory: &Path, name: &str, main: &[u8], dependencies: &str| {
        let manifest = format!(
            "schema_version = 1\nnamespace = \"example\"\nname = \"{name}\"\nversion = \"1.0.0\"\n\
             \n[[assets]]\nkind = \"module_source\"\npath = \"main.pietto\"\n{dependencies}"
        );
        std::fs::create_dir_all(directory).unwrap();
        std::fs::write(directory.join("pietto-package.toml"), &manifest).unwrap();
        std::fs::write(directory.join("main.pietto"), main).unwrap();
        let mut stream = b"pietto-package-content-v1\0".to_vec();
        for (path, content) in [
            ("pietto-package.toml", manifest.as_bytes()),
            ("main.pietto", main),
        ] {
            for part in [path.as_bytes(), content] {
                stream.extend((part.len() as u64).to_be_bytes());
                stream.extend(part);
            }
        }
        Sha256::digest(&stream)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let text = |t: &str| Value::Str(PyStr::from(t));
    // `supported_compatibility()`: the schema versions and a code identity of the right shape.
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let fields = |q: &_query::CompiledQuery| {
        (
            (q._origin.clone(), q._emission.clone(), q._main_emits),
            (q._module.clone(), q._kind.clone(), q._name.clone()),
            (
                q._dialect.clone(),
                q._release.clone(),
                q._literal_policy.clone(),
            ),
            (q._slots.clone(), q._parameters.clone()),
        )
    };
    let bad = b"\nquery bad:\n    from nosuch\n    select:\n        id\n";
    let model = b"shape Row:\n    id: Int\n";
    for (fixture, kind, name, dialect) in [
        ("postgres-project", "table", "active_items", "postgres"),
        ("mysql-values-join", "query", "tagged", "mysql"),
        ("sqlite-project", "query", "joined", "sqlite"),
        (
            "projects/fce817b703147e70/project",
            "query",
            "result",
            "duckdb",
        ),
    ] {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(fixture);
        let compile = |root: &Path| {
            _query::compile_query(
                &text(root.to_str().unwrap()),
                &text("main.pietto"),
                &text(kind),
                &text(name),
                &text(dialect),
                &text("contract.json"),
                &text("preserve"),
                &supported,
            )
        };
        let exported = |query: &std::sync::Arc<_query::CompiledQuery>| {
            _query::export_bundle(&Value::Object(Instance::CompiledQuery(query.clone())))
        };
        let main = std::fs::read(fixture.join("main.pietto")).unwrap();
        let twin = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("package-twin-{dialect}"));
        let _ = std::fs::remove_dir_all(&twin);
        std::fs::create_dir_all(twin.join("deps/model")).unwrap();
        std::fs::copy(fixture.join("contract.json"), twin.join("contract.json")).unwrap();
        std::fs::write(twin.join("main.pietto"), &main).unwrap();
        std::fs::write(twin.join("deps/model/main.pietto"), model).unwrap();
        std::fs::write(
            twin.join("pietto.toml"),
            "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\", \"deps/model/*.pietto\"]\n",
        )
        .unwrap();
        let Ok(twin) = compile(&twin) else {
            panic!("{dialect}: the schema-2 twin does not compile")
        };
        assert!(!twin._package_root);
        for (source, status, root_pin) in [
            (main.clone(), "VERIFIED", None),
            ([&main, &bad[..]].concat(), "BLOCKED", None),
            (main.clone(), "INPUT_REJECTED", Some("0".repeat(64))),
        ] {
            let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
                .join(format!("package-root-{dialect}-{status}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::copy(fixture.join("contract.json"), root.join("contract.json")).unwrap();
            let pin = package(&root.join("deps/model"), "model", model, "");
            let pin = package(
                &root,
                "demo",
                &source,
                &format!(
                    "\n[[dependencies]]\nnamespace = \"example\"\nname = \"model\"\n\
                 version = \"1.0.0\"\nsha256 = \"{pin}\"\npath = \"deps/model\"\n"
                ),
            );
            let pin = root_pin.unwrap_or(pin);
            std::fs::write(
                root.join("pietto.toml"),
                format!(
                    "schema_version = 4\n\n[package]\npath = \".\"\nnamespace = \"example\"\n\
                 name = \"demo\"\nversion = \"1.0.0\"\nsha256 = \"{pin}\"\n\n\
                 [capability_environment]\n"
                ),
            )
            .unwrap();
            match compile(&root) {
                Ok(query) if status == "VERIFIED" => {
                    assert!(query._package_root, "{dialect}");
                    assert_eq!(fields(&query), fields(&twin), "{dialect}");
                    let refused = exported(&query).expect_err("a package root's bundle");
                    assert_eq!(
                        *refused.failure,
                        failure("PIE-R1004", Some("PACKAGE_ROOT_ENTRY"), None, None, None),
                        "{dialect}"
                    );
                    assert!(exported(&twin).is_ok(), "{dialect}: the twin's bundle");
                }
                Err(_query::CompileQueryError::CompileRejected(e)) if status != "VERIFIED" => {
                    let (outcome, _) = emit_project(
                        &pyvalue::os::fsdecode(root.as_os_str()),
                        &"main.pietto".into(),
                        kind,
                        &name.into(),
                        dialect,
                        &"contract.json".into(),
                        ProjectSQLLiteralPolicy::PreserveLiterals,
                        false,
                    );
                    let document = serialize_emission(&outcome);
                    assert_eq!((e.status.as_str(), e.emission), (status, document));
                }
                _ => panic!("{dialect} {status}: not the expected result"),
            }
        }
    }
}
