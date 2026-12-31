//! Differential test of `package_manifest` against the oracle dump
//! (`tools/pbase/dump_manifest.py`): SemVer and path predicates, `_normalize_package_manifest_at_path`
//! with the recorded frames (one frame fewer is "nested too deeply" for a measured deep case),
//! `_validate_root_package_manifest` for four activations and the typed-asset catalog of each
//! accepted root. `PIETTO_MANIFEST_VECTORS=<file>` runs a fuller dump instead of the fixture.
//! The exact-syntax checks' probe removal is linear in the entry count.

use pietto_package::_project::package_manifest::{
    _allocate_aot_probe_keys, _is_strict_semver, _is_valid_asset_path, _is_valid_dependency_path,
    _is_valid_relative_path, _normalize_package_manifest_at_path, _remove_aot_probes,
    _remove_mapping_entry_probes, _validate_root_package_manifest,
    _validate_typed_root_package_assets, PackageManifest,
};
use pietto_project_core::_project::model::{ProjectDiscoveryError, ProjectRootPackageActivation};
use pietto_semantic::semantic::extension_catalog::{
    _ExtensionCatalogLookupIdentity, ExtensionCatalogTypeReference,
};
use pietto_toml::value::{Table, Value};
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use pyvalue::{PyInt, PyStr};
use std::collections::BTreeSet;
use std::sync::Arc;

const ACTIVATIONS: [[&str; 5]; 4] = [
    [
        ".",
        "example",
        "root",
        "1.0.0",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ],
    ["pkg", "other", "root", "01.0.0", "PIN"],
    [
        ".",
        "example",
        "lib",
        "1.0.1",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    ],
    [
        "a/b",
        "example",
        "root",
        "1.0.0-rc.1+b.2",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ],
];
const AT_PATH: &str = "lib/pietto-package.toml";
const TOO_DEEP: &str = "Package manifest TOML is nested too deeply.";
/// The dump has these at the manifest. Since then they lie at pietto.toml, which holds the value.
const AT_CONFIG: [&str; 2] = [
    "Project package activation version must be strict SemVer 2.0.0.",
    "Project package activation sha256 must be exactly 64 lowercase hexadecimal characters.",
];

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

fn int(value: &Json) -> i64 {
    let Json::Int(n) = value else { panic!("int") };
    n.repr().unwrap().parse().unwrap()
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

fn reference(r: &ExtensionCatalogTypeReference) -> Json {
    arr([
        text(Some(r.kind.value())),
        text(r.physical_name.as_deref()),
        text(r.extension_identity.as_deref()),
    ])
}

fn references(values: &[Arc<ExtensionCatalogTypeReference>]) -> Json {
    arr(values.iter().map(|r| reference(r)))
}

fn identity(value: &_ExtensionCatalogLookupIdentity) -> Json {
    let mut parts = Vec::new();
    match value {
        _ExtensionCatalogLookupIdentity::ExtensionCatalogTypeReference(r) => {
            parts.push(text(Some("type")));
            parts.extend(items(&reference(r)).iter().cloned());
        }
        _ExtensionCatalogLookupIdentity::PostgreSQLCallableIdentity(c) => {
            parts.extend([
                text(Some("callable")),
                text(Some(&c.sql_name)),
                references(&c.input_types),
            ]);
        }
        _ExtensionCatalogLookupIdentity::PostgreSQLOperatorIdentity(o) => {
            parts.extend([
                text(Some("operator")),
                text(Some(&o.operator_name)),
                text(Some(o.arity.value())),
                references(&o.operand_types),
            ]);
        }
        _ExtensionCatalogLookupIdentity::PostgreSQLCastIdentity(c) => {
            parts.extend([
                text(Some("cast")),
                reference(&c.source_type),
                reference(&c.target_type),
            ]);
        }
    }
    arr(parts)
}

fn manifest(m: Option<&PackageManifest>) -> Json {
    let Some(m) = m else { return Json::Null };
    let capabilities = m.capability_requirements.as_ref().map_or(Json::Null, |c| {
        arr([
            arr([
                text(Some(&c.identity.namespace)),
                text(Some(&c.identity.name)),
            ]),
            arr(c.keys.iter().map(|k| {
                arr([
                    text(Some(k.domain.value())),
                    text(k.subject.as_deref()),
                    text(k.operation.as_deref()),
                    arr(k.operands.iter().map(|o| text(Some(o)))),
                    text(k.context.as_deref()),
                    text(k.dialect.as_deref()),
                    text(k.extension.as_deref()),
                ])
            })),
            arr(c.extension_signature_selectors.iter().map(|o| {
                arr([
                    num(o.requirement_position),
                    text(Some(o.selector.scope.family.value())),
                    identity(&o.selector.scope.identity),
                ])
            })),
        ])
    });
    obj(vec![
        ("schema_version", num(m.schema_version)),
        (
            "coordinate",
            arr([
                text(Some(&m.namespace)),
                text(Some(&m.name)),
                text(Some(&m.version)),
            ]),
        ),
        (
            "assets",
            arr(m
                .assets
                .iter()
                .map(|a| arr([text(Some(&a.kind)), text(Some(&a.path))]))),
        ),
        (
            "dependencies",
            arr(m.dependencies.iter().map(|d| {
                arr([
                    text(Some(&d.namespace)),
                    text(Some(&d.name)),
                    text(Some(&d.version)),
                    text(Some(&d.sha256)),
                    text(Some(&d.path)),
                ])
            })),
        ),
        ("capabilities", capabilities),
    ])
}

fn roots(data: &[u8], frames: u32) -> Json {
    arr(ACTIVATIONS
        .iter()
        .map(|[path, namespace, name, version, sha256]| {
            let activation = ProjectRootPackageActivation {
                path: (*path).to_owned(),
                namespace: (*namespace).to_owned(),
                name: (*name).to_owned(),
                version: (*version).to_owned(),
                sha256: Some((*sha256).to_owned()),
            };
            let root = _validate_root_package_manifest(&activation, data, frames);
            let (package, typed) = root.package.as_ref().map_or((Json::Null, Json::Null), |p| {
                let typed = _validate_typed_root_package_assets(p);
                (
                    arr([
                        text(Some(&p.manifest_path)),
                        text(Some(&p.coordinate.identity.namespace)),
                        text(Some(&p.coordinate.identity.name)),
                        text(Some(&p.coordinate.exact_version)),
                        text(p.content_digest_pin.as_deref()),
                        manifest(Some(&p.manifest)),
                    ]),
                    arr([
                        errors(&typed.errors),
                        typed.catalog.as_ref().map_or(Json::Null, |c| {
                            arr(c.assets.iter().map(|a| text(Some(&a.path))))
                        }),
                    ]),
                )
            });
            obj(vec![
                ("errors", errors(&root.errors)),
                ("package", package),
                ("typed", typed),
            ])
        }))
}

/// The dump's `roots` with each error of `AT_CONFIG` at its present place.
fn present(roots: &Json) -> Json {
    arr(items(roots).iter().map(|root| {
        let error = |error: &Json| {
            let [kind, message, path] = items(error) else {
                panic!("error")
            };
            let path = if AT_CONFIG.contains(&s(message).as_str()) {
                text(Some("pietto.toml"))
            } else {
                path.clone()
            };
            arr([kind.clone(), message.clone(), path])
        };
        obj(vec![
            ("errors", arr(items(get(root, "errors")).iter().map(error))),
            ("package", get(root, "package").clone()),
            ("typed", get(root, "typed").clone()),
        ])
    }))
}

#[test]
fn manifest_matches_the_oracle() {
    // An unoptimized build needs about 4 MiB for the deepest parse the frames allow.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

/// No seam counts the removal's work, so this bounds a size: 2^17 probes cost about 2^34 map
/// lookups when each entry is searched for every probe key (minutes even optimized) and about
/// 2^17 in one pass over each entry's own keys (under a second unoptimized).
#[test]
fn probe_removal_is_linear_in_the_entry_count() {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(remove_probes(1 << 17)).unwrap());
    let kept = finished
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("2^17 probes are removed in 30 s");
    assert_eq!(kept, [true, true]);
}

/// Removes `count` probes, one per entry, through each removal; whether every entry kept
/// exactly its own key.
fn remove_probes(count: usize) -> [bool; 2] {
    let probe_keys = _allocate_aot_probe_keys(&Table::new(), "assets", count);
    let positions: BTreeSet<usize> = (0..count).collect();
    let entries = || {
        probe_keys.iter().map(|key| {
            Table::from([
                ("path".to_owned(), Value::Bool(false)),
                (key.clone(), Value::Bool(true)),
            ])
        })
    };
    let only_path = |entry: &Table| entry.keys().eq(["path"]);
    let mut tables: Vec<Table> = entries().collect();
    let mut mappings: Vec<&mut Table> = tables.iter_mut().collect();
    let nested = _remove_mapping_entry_probes(&mut mappings, &probe_keys, &positions)
        && tables.iter().all(only_path);
    drop(tables);
    let mut aot = Value::Array(entries().map(Value::Table).collect());
    let root = _remove_aot_probes(Some(&mut aot), &probe_keys, &positions)
        && matches!(&aot, Value::Array(items)
            if items.iter().all(|item| matches!(item, Value::Table(entry) if only_path(entry))));
    [nested, root]
}

fn run() {
    let path = std::env::var("PIETTO_MANIFEST_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/manifest.vectors"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(path).unwrap();
    // The first tomllib call pushes one frame less; the dump warmed it up the same way.
    let _ = pietto_toml::_project::toml_text::load_toml_text("", 1000);
    let load = |t: &str| {
        pyvalue::json_read::loads(&PyStr::from(t), &mut pyvalue::json_read::Hooks::default())
            .unwrap()
    };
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
    let mut lines = data.lines();
    let header = load(lines.next().unwrap());
    let (mut failures, mut cells) = (0, 0);
    for case in items(get(&header, "semver")) {
        let [value, want] = items(case) else { panic!() };
        cells += 1;
        if Json::Bool(_is_strict_semver(&s(value))) != *want {
            failures += 1;
            eprintln!("semver {}", dump(case));
        }
    }
    for case in items(get(&header, "paths")) {
        let value = s(&items(case)[0]);
        let got = [
            _is_valid_relative_path(&value),
            _is_valid_asset_path(&value),
            _is_valid_dependency_path(&value),
        ]
        .map(Json::Bool);
        cells += 1;
        if got[..] != items(case)[1..] {
            failures += 1;
            eprintln!("path {}", dump(case));
        }
    }
    for line in lines {
        let line = load(line);
        let manifest_text = s(get(&line, "text"));
        let bytes = manifest_text.as_bytes();
        let frames = u32::try_from(int(get(&line, "frames"))).unwrap();
        let top = u32::try_from(int(get(&line, "top"))).unwrap();
        let result = _normalize_package_manifest_at_path(AT_PATH, bytes, frames);
        let got = obj(vec![
            (
                "at_path",
                obj(vec![
                    ("path", text(Some(&result.manifest_path))),
                    ("errors", errors(&result.errors)),
                    ("manifest", manifest(result.manifest.as_deref())),
                ]),
            ),
            ("roots", roots(bytes, top)),
        ]);
        let want = obj(vec![
            ("at_path", get(&line, "at_path").clone()),
            ("roots", present(get(&line, "roots"))),
        ]);
        cells += 1;
        let mut wrong = got != want;
        let deep_at_top = result.errors.len() == 1 && result.errors[0].message == TOO_DEEP;
        if !wrong && *get(&line, "deep") == Json::Bool(true) && !deep_at_top {
            let fewer = _normalize_package_manifest_at_path(AT_PATH, bytes, frames - 1);
            wrong = !(fewer.errors.len() == 1 && fewer.errors[0].message == TOO_DEEP);
        }
        if wrong {
            failures += 1;
            if failures <= 20 {
                eprintln!(
                    "case {} frames {frames}\n want {}\n got  {}",
                    dump(get(&line, "text"))
                        .chars()
                        .take(400)
                        .collect::<String>(),
                    dump(&want),
                    dump(&got),
                );
            }
        }
    }
    eprintln!("manifest: {} / {cells} cells equal", cells - failures);
    assert_eq!(failures, 0);
}
