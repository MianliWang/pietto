//! Differential test of `project_capability_environment._build_project_capability_environment`
//! against the oracle dump (`tools/pbase/dump_capenv.py`): each case writes its `pietto.toml`,
//! loads it and builds the schema-v4 capability environment.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_capability::_project::project_capability_environment::{
    _build_project_capability_environment, ProjectCapabilityEnvironmentBuildResult,
};
use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
use pietto_semantic::semantic::capability_facts::{CapabilityFact, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileReference, StaticCapabilityProfile,
};
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use pyvalue::{PyInt, PyStr};

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap()
}

fn text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, |v| Json::Str(PyStr::from(v)))
}

fn s(value: &str) -> Json {
    text(Some(value))
}

fn num(value: i64) -> Json {
    Json::Int(PyInt::from(value))
}

fn arr(values: impl IntoIterator<Item = Json>) -> Json {
    Json::Array(values.into_iter().collect())
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn reference(r: &CapabilityProfileReference) -> Json {
    arr([s(&r.identity.namespace), s(&r.identity.name), s(&r.release)])
}

fn key(k: &CapabilityKey) -> Json {
    arr([
        s(k.domain.value()),
        text(k.subject.as_deref()),
        text(k.operation.as_deref()),
        arr(k.operands.iter().map(|o| s(o))),
        text(k.context.as_deref()),
        text(k.dialect.as_deref()),
        text(k.extension.as_deref()),
    ])
}

fn fact(f: &CapabilityFact) -> Json {
    let d = &f.disposition;
    arr([
        key(&f.key),
        s(f.support.value()),
        arr([
            s(d.kind.value()),
            text(d.owner.as_deref()),
            text(d.reason.as_deref()),
        ]),
        arr(f.evidence.iter().map(|e| {
            arr([
                s(e.source.value()),
                s(&e.source_path),
                s(&e.source_reference),
                text(e.reason.map(|r| r.value())),
                text(e.dialect.as_deref()),
                text(e.backend.as_deref()),
                text(e.extension.as_deref()),
            ])
        })),
    ])
}

fn profile(p: &StaticCapabilityProfile) -> Json {
    let t = &p.target;
    arr([
        reference(&p.profile),
        s(p.kind.value()),
        arr([
            s(t.kind.value()),
            s(&t.family),
            s(&t.release),
            text(t.extension_identity.as_deref()),
            text(t.extension_release.as_deref()),
        ]),
        arr(p
            .base_occurrences
            .iter()
            .map(|o| arr([num(o.position), reference(&o.base)]))),
        arr(p
            .capability_occurrences
            .iter()
            .map(|o| arr([num(o.position), fact(&o.fact)]))),
    ])
}

fn render(result: &ProjectCapabilityEnvironmentBuildResult) -> Json {
    let Some(env) = &result.environment else {
        return obj(vec![(
            "errors",
            arr(result.errors.iter().map(|e| {
                arr([
                    s(e.kind.value()),
                    s(&e.message),
                    text(e.path.as_ref().map(|p| p.as_str().unwrap())),
                ])
            })),
        )]);
    };
    let occurrences = &env.project_profile_availability.occurrences;
    obj(vec![
        (
            "profiles",
            arr(occurrences
                .iter()
                .map(|o| arr([num(o.position), profile(&o.profile)]))),
        ),
        (
            "buckets",
            arr(env.profile_availability.reference_buckets.iter().map(|b| {
                let first = occurrences
                    .iter()
                    .position(|o| Arc::ptr_eq(o, &b.occurrences[0]))
                    .unwrap();
                arr([
                    reference(&b.reference),
                    num(first as i64),
                    arr(b.occurrences.iter().map(|o| num(o.position))),
                ])
            })),
        ),
        (
            "targets",
            arr(env.targets.iter().map(|t| {
                arr([
                    num(t.position),
                    s(&t.database_family),
                    s(&t.database_release),
                    reference(&t.base_profile.profile),
                    arr(t.overlays.iter().map(|o| reference(&o.profile))),
                    arr(t
                        .composition
                        .dependency_order
                        .iter()
                        .map(|p| reference(&p.profile))),
                    arr(t.composition.effective_occurrences.iter().map(|e| {
                        arr([
                            reference(&e.profile.profile),
                            num(e.occurrence.position),
                            fact(&e.fact()),
                        ])
                    })),
                ])
            })),
        ),
        (
            "catalogs",
            arr(env
                .extension_catalog_availability
                .declarations
                .iter()
                .map(|d| {
                    let r = d.reference();
                    arr([
                        s(d.owner.value()),
                        num(d.position),
                        arr([s(&r.identity.namespace), s(&r.identity.name), s(&r.release)]),
                        s(d.content_sha256()),
                    ])
                })),
        ),
    ])
}

#[test]
fn capability_environment_matches_the_oracle() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/capenv.vectors"
    ))
    .unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("capenv-oracle");
    let _ = std::fs::remove_dir_all(&scratch);
    let dump = |j: &Json| {
        let options = DumpsOptions {
            ensure_ascii: false,
            ..DumpsOptions::default()
        };
        pyvalue::json::dumps(j, &options)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (mut failures, mut cells) = (0, 0);
    for line in data.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let Json::Str(hex) = get(&line, "toml") else {
            panic!("toml")
        };
        let hex = hex.as_str().unwrap();
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::write(scratch.join("pietto.toml"), bytes).unwrap();
        let loaded = load_project_config(&StrOrPath::Path(scratch.clone()), 990);
        std::fs::remove_dir_all(&scratch).unwrap();
        let (root, config) = (
            loaded.root.as_ref().unwrap(),
            loaded.config.as_ref().unwrap(),
        );
        let got = match _build_project_capability_environment(root, config) {
            Ok(result) => render(&result),
            Err(error) => obj(vec![(
                "raised",
                arr([s(error.kind.name()), s(&error.message)]),
            )]),
        };
        cells += 1;
        if got != *get(&line, "env") {
            failures += 1;
            eprintln!(
                "case {hex}\n want {}\n got  {}",
                dump(get(&line, "env")),
                dump(&got)
            );
        }
    }
    eprintln!("capenv: {} / {cells} cells equal", cells - failures);
    assert_eq!(failures, 0);
}
