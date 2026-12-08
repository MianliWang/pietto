//! Differential test of `package_load_plan._build_package_load_plan`,
//! `package_rejection._diagnose_package_load_result` and
//! `package_inspection._build_package_inspection_fact_set` against the oracle dump
//! (`tools/pbase/dump_plan.py`): each case writes its packages, loads the root package, plans
//! from the loaded or verified root with the recorded frames and inspects the plan result.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_diag::errors::Diagnostic;
use pietto_package::_project::package_inspection::_build_package_inspection_fact_set;
use pietto_package::_project::package_load_plan::{
    _build_package_load_plan, _coordinate_text, _package_coordinate, _package_project_path,
    DeclaringPackage, LoadedPackage, PackageDependencyOccurrence,
};
use pietto_package::_project::package_loader::_load_root_package;
use pietto_package::_project::package_locator::_locate_root_package;
use pietto_package::_project::package_rejection::_diagnose_package_load_result;
use pietto_package::py::LoadedRootPackageOrVerifiedRootPackage;
use pietto_project_base::_project::path_trust::_pin_project_root;
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectRootPackageActivation};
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

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array")
    };
    items
}

fn s(value: &Json) -> String {
    let Json::Str(s) = value else { panic!("str") };
    s.as_str().unwrap().to_owned()
}

fn text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, |v| Json::Str(PyStr::from(v)))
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

fn errors(values: &[Arc<ProjectDiscoveryError>]) -> Json {
    arr(values.iter().map(|e| {
        arr([
            text(Some(e.kind.value())),
            text(Some(&e.message)),
            text(e.path.as_ref().map(|p| p.as_str().unwrap())),
        ])
    }))
}

fn diagnostics(values: &[Arc<Diagnostic>]) -> Json {
    arr(values.iter().map(|d| {
        arr([
            text(Some(&d.code)),
            text(Some(d.severity.value())),
            text(Some(d.message.as_str().unwrap())),
            arr([
                text(d.location.path.as_ref().map(|p| p.as_str().unwrap())),
                num(d.location.line),
                num(d.location.column),
            ]),
        ])
    }))
}

fn package(p: &DeclaringPackage) -> Json {
    let kind = match p {
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedRootPackage(_)) => "LoadedRootPackage",
        DeclaringPackage::LoadedPackage(LoadedPackage::LoadedDependencyPackage(_)) => {
            "LoadedDependencyPackage"
        }
        DeclaringPackage::VerifiedRootPackage(_) => "VerifiedRootPackage",
    };
    arr([
        text(Some(kind)),
        text(Some(&_coordinate_text(_package_coordinate(p)))),
        text(Some(_package_project_path(p))),
    ])
}

fn loaded(p: &LoadedPackage) -> Json {
    package(&DeclaringPackage::LoadedPackage(p.clone()))
}

fn occurrence(o: &PackageDependencyOccurrence) -> Json {
    arr([
        package(&o.declaring_package),
        num(o.position),
        text(Some(&o.declaration.path)),
        text(Some(&_coordinate_text(&o.coordinate))),
        text(Some(&o.content_digest_pin)),
        text(Some(o.locator_kind.value())),
        text(Some(&o.resolved_project_path)),
    ])
}

fn apply(base: &Path, ops: &[Json]) {
    for op in ops {
        let op = items(op);
        let path = base.join(s(&op[1]));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if s(&op[0]) == "f" {
            let hex = s(&op[2]);
            let data: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            std::fs::write(&path, data).unwrap();
        } else {
            std::os::unix::fs::symlink(s(&op[2]), &path).unwrap();
        }
    }
}

#[test]
fn plan_matches_the_oracle() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/plan.vectors"
    ))
    .unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plan-oracle");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let base = std::fs::canonicalize(&scratch).unwrap();
    let _ = pietto_toml::_project::toml_text::load_toml_text("", 1000);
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
        let case = base.join("c");
        std::fs::create_dir_all(&case).unwrap();
        apply(&case, items(get(&line, "ops")));
        let fields: Vec<String> = items(get(&line, "activation")).iter().map(s).collect();
        let activation = Arc::new(ProjectRootPackageActivation {
            path: fields[0].clone(),
            namespace: fields[1].clone(),
            name: fields[2].clone(),
            version: fields[3].clone(),
            sha256: Some(fields[4].clone()),
        });
        let pinned = Arc::new(_pin_project_root(&case).unwrap());
        let located = _locate_root_package(&pinned, &activation)
            .located_root
            .unwrap();
        let load = _load_root_package(&located, 990);
        let root = match (&load.loaded_package, &load.verified_package) {
            (Some(p), _) => Some(LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(
                Arc::clone(p),
            )),
            (None, Some(v)) => Some(LoadedRootPackageOrVerifiedRootPackage::VerifiedRootPackage(
                Arc::clone(v),
            )),
            _ => None,
        };
        let plan = root.map_or(Json::Null, |root| {
            let Json::Int(frames) = get(&line, "frames") else {
                panic!("frames")
            };
            let frames: u32 = frames.repr().unwrap().parse().unwrap();
            let result = Arc::new(_build_package_load_plan(&root, frames));
            let product = _diagnose_package_load_result(&result).unwrap();
            let inspection = match _build_package_inspection_fact_set(&result) {
                Ok(facts) => arr([
                    text(Some(facts.inspection.outcome.value())),
                    text(Some(std::str::from_utf8(&facts.canonical_bytes).unwrap())),
                ]),
                Err(error) => arr([text(Some(error.kind.name())), text(Some(&error.message))]),
            };
            let relative = |p: &Path| p.strip_prefix(&case).unwrap().to_str().unwrap().to_owned();
            obj(vec![
                ("errors", errors(&result.errors)),
                ("diagnostics", diagnostics(&result.diagnostics)),
                (
                    "blockers",
                    arr(result.blockers.iter().map(|b| {
                        arr([
                            text(Some(b.kind.value())),
                            arr(b.occurrences.iter().map(|o| occurrence(o))),
                            arr([
                                occurrence(&b.location.occurrence),
                                text(Some(&relative(&b.location.canonical_path))),
                            ]),
                            arr(b.packages.iter().map(package)),
                        ])
                    })),
                ),
                (
                    "entries",
                    result.plan.as_ref().map_or(Json::Null, |plan| {
                        arr(plan.entries.iter().map(|e| {
                            arr([
                                loaded(&e.package),
                                num(e.position),
                                arr(e
                                    .dependencies
                                    .iter()
                                    .map(|d| arr([occurrence(&d.occurrence), loaded(&d.package)]))),
                            ])
                        }))
                    }),
                ),
                (
                    "rejection",
                    arr([
                        Json::Bool(product.rejected()),
                        arr(product.diagnostics.iter().map(|d| {
                            arr([
                                text(Some(d.kind().value())),
                                arr(d.conflict_reasons.iter().map(|r| text(Some(r.value())))),
                                text(Some(&d.message)),
                                num(d.occurrences().len() as i64),
                            ])
                        })),
                    ]),
                ),
                ("inspection", inspection),
            ])
        });
        let got_load = arr([errors(&load.errors), diagnostics(&load.diagnostics)]);
        cells += 1;
        if got_load != *get(&line, "load") || plan != *get(&line, "plan") {
            failures += 1;
            eprintln!(
                "case {}\n want {} {}\n got  {} {}",
                dump(get(&line, "name")),
                dump(get(&line, "load")),
                dump(get(&line, "plan")),
                dump(&got_load),
                dump(&plan),
            );
        }
        std::fs::remove_dir_all(&case).unwrap();
    }
    eprintln!("plan: {} / {cells} cells equal", cells - failures);
    assert_eq!(failures, 0);
}
