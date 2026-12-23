//! `compile_query` (and the `sqlite_file` route's `execution_facts`) against the oracle over every
//! exec baseline input that compiles a query: `tools/execution/dump_compile.py` wrote
//! `tests/fixtures/compile.vectors` (or `PIETTO_COMPILE_VECTORS`); the inputs are read from the
//! exec baseline (`tests/fixtures/projects`). A compiled query is also exported, and its bundle
//! loaded under its own records, a wrong pin, a wrong compatibility and less its last byte. A
//! recorded export holds the compiled description, so the text of the live one is compared with it.
//! The fixtures' MySQL facts hold the statement's optimizer hint, added by hand.

#[path = "common/projects.rs"]
mod projects;
#[path = "common/words.rs"]
mod words;

use pietto_exec::py::ArtifactFields;
use pietto_execution::execution::_errors::{Failure, failure};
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
        let key = |(positions, distinct): &(Vec<i64>, bool)| {
            Json::Array(vec![
                Json::Array(positions.iter().copied().map(int).collect()),
                Json::Bool(*distinct),
            ])
        };
        Json::Array(vec![
            s(&t.name),
            Json::Array(t.fields.iter().map(|f| field(f)).collect()),
            Json::Array(t.keys.iter().map(key).collect()),
        ])
    };
    Json::Array(vec![
        Json::Array(f.sources.iter().map(|t| source(t)).collect()),
        s(&f.sql),
        Json::Array(f.result.iter().map(triple).collect()),
        Json::Array(f.uses.iter().copied().map(int).collect()),
        Json::Array(f.parameters.iter().map(triple).collect()),
        Json::Bool(f.joined),
        Json::Bool(f.aggregated),
    ])
}

/// A compiled or loaded query as the dump writes it.
fn query(q: &_query::CompiledQuery) -> Json {
    Json::Array(vec![
        s("query"),
        s(&q._origin),
        s(q._module.as_str().unwrap()),
        s(&q._kind),
        s(&q._name),
        s(&q._dialect),
        s(&q._release),
        s(&q._literal_policy),
        Json::Array(q._slots.iter().map(|t| s(t)).collect()),
        Json::Array(q._parameters.iter().map(triple).collect()),
        q._main_emits.map_or(Json::Null, Json::Bool),
        q._emission.as_deref().map_or(Json::Null, sha),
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
/// same plan as min(cost) with a sum and 38-digit result, or a same-type Date
/// equality on the same ordinals with the original Decimal source contract.
/// TA.a permits negation. Its verified output uses the same projection and
/// ranges as negating TA.x, with the column and result contract of TA.a.
/// RIGHT and INNER have equal byte lengths. The right join's verified bytes
/// follow the live inner join with the new source hash and nullable left field.
/// Only the two read sources enter this live contract.
/// Other affected documents change only the suggestions below. Their
/// digests are computed independently by substituting in the old bytes.
fn duckdb_expectations(input: &str, want: &mut Vec<(&str, Json)>) {
    let Some(cell) =
        input.strip_prefix("golden-exec-qualification-191f0eed/corpus/inputs/qualification/")
    else {
        return;
    };
    let sha = match cell {
        "C22/A1" => "c6509d4d3581f58c237d0fdc3d329bf4c06f8c54e3ba57b3814ef4290b15a3d4",
        "C22/A2" => "07e14cc965f3f57de32c6aa09941d6a325d249ecd13d8e28ce6d953066de401a",
        // A3 gives both nested additions a BIGINT conversion before use.
        "C22/A3" => "36773c3157610e57d87ee5b3807c7c8da37d1b0e7dcfa7a04ffad28108842020",
        // A4 and B1 project as A3 does, over a stage whose filter reads the parameters.
        "C22/A4" => "e24e3fd9d8c598bc90539de6f3c8e1b8ed92def61411ed15f2dc5fe634b6f0e4",
        "C22/B1" => "fb40f14c14ced799dcf84a9a120c8deb773bbdcea82fbe572aa5ad1219d402f2",
        // T1's stage, read once, is inlined and selects only the fields read later.
        "C22/T1" => "008d7fad52e379858cd5fcde7d116f91e98b7caf6e0d81226f7e745085a49d26",
        "C22/T2" => "bc9436a2d73e625c7a763fc72fa51e9bb9cb1b1849bf11f68f7866feb7562347",
        "C22/T3" => "b52a04f286f60e3d90d54f89e7431ce7b6a6ca7a2eedb3c86267f4d6f72c88e2",
        "C24/division-forward" => {
            "2237ba3fdb13ee4d95cc32d6ea2bc2601426c638cadd1fe51afe6da29eb36047"
        }
        "C23/field-beyond-38-digits-forward" => {
            "68d206633bb1a457961af31e0494f697ebdcd5451f4a503238d1c4f52bfc1ae5"
        }
        "C23/parameter-unread-forward" => {
            "9c108d103a64540fa96f0f46f49266e6ba257793fb7c9142601688f63f50a400"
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
        "C24/mixed-forward" => "3b1dd95092fbc0bc23799f6668cb90797dc2ea5cb9bf766048a9829f9fd585c3",
        // The refusal names the comparison itself, not its `where`.
        "C23/wide-decimal-forward" => {
            "619207d26d22fa030ebf7c8f16f5a3a2eb2c81fe3d055c78218d4ce3b8103308"
        }
        "C23/sum-decimal-forward" => {
            "58e2e826d602ed4e1483b2ab7aed9bd04eaf02b9b850e70806a90ee5e87db649"
        }
        "C26/decimal-key-forward" => {
            "c531aa2519ea0a5560fa29cb9d0695cc60836b925419851ea3987f2c01d219af"
        }
        "C26/right-join-forward" => {
            "d4eee773b6f1f37a371b41be6de57a688414da6f85443d56aa4fdd0b4bd961a4"
        }
        "C26/right-join-nul-forward" => {
            "d17a39a5135c4bcfef3dc1056a08b82fc70a91a7025a0d1f86f7bf9ca99e255c"
        }
        "C26/right-join-parameter-forward" => {
            "4ef367a9967a1aa617bc5e224c0d7df881f263268b67146c264932c9c9db683c"
        }
        _ => return,
    };
    let [("out", Json::Array(out))] = want.as_mut_slice() else {
        panic!("expected a refusal in the frozen dump")
    };
    if !matches!(
        cell,
        "C22/A3"
            | "C22/A4"
            | "C22/B1"
            | "C22/T1"
            | "C22/T2"
            | "C24/division-forward"
            | "C24/inf-minus-inf-forward"
            | "C23/sum-decimal-forward"
            | "C24/int-sign-forward"
            | "C24/range-forward"
            | "C24/int-param-forward"
            | "C26/decimal-key-forward"
            | "C26/right-join-forward"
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
                "Date, Timestamp, UUID, Bytes and Json fields",
            )
            .replace(
                "filter_predicate_not_admitted (main.pietto:12:5)",
                "filter_predicate_not_admitted (main.pietto:12:11)",
            )
        } else if cell.starts_with("C26/") {
            text.replace(
                "by inner or left joins on",
                "by cross joins or by inner, left, right or full joins on",
            )
            .replace(
                "right, full and cross joins, other on conditions, Decimal join keys, windows, \
                 qualify, distinct, set operations, relation lets and derived sources are not available on DuckDB",
                "asof joins take a backward time test and optional equality keys, of matching Decimal \
                 precision and scale. Try simple projections in each block of a window, \
                 set operation or derived relation",
            )
        } else {
            text.replace(
                "other computed values are not available on DuckDB",
                "for a scalar projection use a supported call such as year(day) or len(note)",
            )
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
        "C22/A4" => &[("low", "Int"), ("label", "Text")],
        "C22/B1" => &[("min_amount", "Int")],
        "C24/int-param-forward" => &[("k", "Int")],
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
    want.push((
        "export",
        Json::Array(vec![
            s("request_rejected"),
            s("PIE-R1004"),
            s("QUERY_NOT_EXECUTABLE"),
            s("bundle_dialect_not_admitted"),
            Json::Null,
            Json::Null,
            Json::Null,
        ]),
    ));
}

#[test]
fn compile_query_matches_the_oracle() {
    let path = std::env::var("PIETTO_COMPILE_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/compile.vectors"
        )
        .to_owned()
    });
    let projects = projects::Projects::read();
    let text = std::fs::read_to_string(&path).unwrap();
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
        std::env::set_current_dir(projects.join(input.as_str().unwrap())).unwrap();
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
                    (text, producer)
                }
                _ => Default::default(),
            };
            let object = Value::Object(Instance::CompiledQuery(q));
            match _query::export_bundle(&object) {
                Err(e) => got.push(("export", rejected(&e.failure))),
                Ok(bundle) => {
                    got.push((
                        "export",
                        Json::Array(vec![
                            s("bundle"),
                            sha(&recorded),
                            int(i64::try_from(recorded.len()).unwrap()),
                            s(&content_pin(&recorded)),
                            s(&producer),
                            s(&bundle.compatibility),
                        ]),
                    ));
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
            duplicate_key: None,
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
        duplicate_key: None,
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

/// PC2.02: a schema-4 root's VERIFIED query compiles to an execution on every dialect, with the
/// fields of its schema-2 twin (the same modules, its dependency's included) and the native-only
/// package flag; a refused one, in the back half or the front half (a wrong root pin), stays the
/// command's document.
/// `export_bundle` refuses a PostgreSQL or MySQL one PIE-R1004 `PACKAGE_ROOT_ENTRY` (its twin
/// exports); DuckDB and SQLite keep their own details, which come first. The Python owner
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
    for (fixture, kind, name, dialect, bundle) in [
        (
            "postgres-project",
            "table",
            "active_items",
            "postgres",
            "PACKAGE_ROOT_ENTRY",
        ),
        (
            "mysql-values-join",
            "query",
            "tagged",
            "mysql",
            "PACKAGE_ROOT_ENTRY",
        ),
        (
            "sqlite-project",
            "query",
            "joined",
            "sqlite",
            "SQLITE_BUNDLE_ENTRY",
        ),
        (
            "projects/fce817b703147e70/project",
            "query",
            "result",
            "duckdb",
            "DUCKDB_BUNDLE_ENTRY",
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
                        failure("PIE-R1004", Some(bundle), None, None, None),
                        "{dialect}"
                    );
                    if bundle == "PACKAGE_ROOT_ENTRY" {
                        assert!(exported(&twin).is_ok(), "{dialect}: the twin's bundle");
                    }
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
