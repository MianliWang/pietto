//! Differential test of `package_loader._load_root_package` against the oracle dump
//! (`tools/pbase/dump_loader.py`): each case rebuilds its tree, pins it, locates the activation
//! and loads the located root with the recorded frames.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_package::_project::package_loader::{_load_root_package, PackageLoadResult};
use pietto_package::_project::package_locator::_locate_root_package;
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

fn render(result: &PackageLoadResult) -> Json {
    let diagnostics = arr(result.diagnostics.iter().map(|d| {
        let l = &d.location;
        arr([
            text(Some(&d.code)),
            text(Some(d.severity.value())),
            text(Some(d.message.as_str().unwrap())),
            arr([
                text(l.path.as_ref().map(|p| p.as_str().unwrap())),
                num(l.line),
                num(l.column),
                l.end_line.map_or(Json::Null, num),
                l.end_column.map_or(Json::Null, num),
            ]),
            text(d.suggestion.as_ref().map(|p| p.as_str().unwrap())),
        ])
    }));
    let paths = |assets: &[Arc<
        pietto_package::_project::package_manifest::PackageModuleSourceAsset,
    >]| { arr(assets.iter().map(|a| text(Some(&a.path)))) };
    let loaded = result.loaded_package.as_ref().map_or(Json::Null, |p| {
        obj(vec![
            ("digest", text(Some(&p.content_digest))),
            ("catalog", paths(&p.catalog.assets)),
            (
                "manifest",
                arr([
                    text(Some(&p.manifest_snapshot.logical_path)),
                    num(p.manifest_snapshot.content.len() as i64),
                ]),
            ),
            (
                "assets",
                arr(p
                    .asset_snapshots
                    .iter()
                    .map(|s| arr([text(Some(&s.logical_path)), num(s.content.len() as i64)]))),
            ),
            (
                "modules",
                arr(p.modules.iter().flatten().map(|m| {
                    arr([
                        text(Some(m.identity.path.as_str().unwrap())),
                        num(m.position),
                        text(Some(&m.asset.path)),
                        text(Some(&m.source.logical_path)),
                        num(m.nodes.0.get(m.script).definitions.len() as i64),
                    ])
                })),
            ),
        ])
    });
    let verified = result.verified_package.as_ref().map_or(Json::Null, |v| {
        arr([paths(&v.catalog.assets), text(Some(&v.content_digest))])
    });
    obj(vec![
        ("errors", errors(&result.errors)),
        ("diagnostics", diagnostics),
        ("loaded", loaded),
        ("verified", verified),
    ])
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn apply(base: &Path, ops: &[Json]) {
    for op in ops {
        let op = items(op);
        let path = base.join(s(&op[1]));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        match s(&op[0]).as_str() {
            "d" => std::fs::create_dir_all(&path).unwrap(),
            "f" => {
                let mut data = unhex(&s(&op[2]));
                data.resize(data.len() + usize::try_from(int(&op[3])).unwrap(), b'#');
                std::fs::write(&path, data).unwrap();
            }
            "l" => std::os::unix::fs::symlink(s(&op[2]), &path).unwrap(),
            "h" => std::fs::hard_link(base.join(s(&op[2])), &path).unwrap(),
            "p" => assert!(
                std::process::Command::new("mkfifo")
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            ),
            _ => std::fs::set_permissions(
                &path,
                std::fs::Permissions::from_mode(u32::try_from(int(&op[2])).unwrap()),
            )
            .unwrap(),
        }
    }
}

fn unlock(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            unlock(&entry.unwrap().path());
        }
    }
}

/// Rows kept as the oracle's output that the native loader must no longer match. `items` (PC1,
/// F4): 0.2.3 refused each def or relationship item of a package module (PIE-S2707); package
/// compilation accepts them (PC.01), as `package_modules_import_and_export_defs_and_relationships`
/// shows. `wrong_pin` (PC2.08): a stale root pin's message names the digest found, as
/// `package_compilation::root_load_errors_are_rebased_onto_the_root_mount` shows.
const REGISTERED_DIFFERENCES: &[&str] = &["items", "wrong_pin"];

#[test]
fn loader_matches_the_oracle() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/loader.vectors"
    ))
    .unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("loader-oracle");
    unlock(&scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let base = std::fs::canonicalize(&scratch).unwrap();
    // The first tomllib call pushes one frame less; the dump warmed it up the same way.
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
        let location = _locate_root_package(&pinned, &activation);
        let (located, result) = match &location.located_root {
            None => (errors(&location.errors), Json::Null),
            Some(located) => {
                let frames = u32::try_from(int(get(&line, "frames"))).unwrap();
                (Json::Null, render(&_load_root_package(located, frames)))
            }
        };
        cells += 1;
        let equal = located == *get(&line, "located") && result == *get(&line, "result");
        let registered = REGISTERED_DIFFERENCES.contains(&s(get(&line, "name")).as_str());
        if equal == registered {
            failures += 1;
            eprintln!(
                "case {}{}\n want {} {}\n got  {} {}",
                dump(get(&line, "name")),
                if registered {
                    " (registered difference)"
                } else {
                    ""
                },
                dump(get(&line, "located")),
                dump(get(&line, "result")),
                dump(&located),
                dump(&result),
            );
        }
        unlock(&case);
        std::fs::remove_dir_all(&case).unwrap();
    }
    eprintln!(
        "loader: {} / {cells} cells as expected ({} registered differences)",
        cells - failures,
        REGISTERED_DIFFERENCES.len()
    );
    assert_eq!(failures, 0);
}

#[test]
fn package_modules_import_and_export_defs_and_relationships() {
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("loader-items");
    let _ = std::fs::remove_dir_all(&scratch);
    let package = scratch.join("pkg");
    std::fs::create_dir_all(&package).unwrap();
    let manifest =
        b"schema_version = 1\nnamespace = \"example\"\nname = \"demo\"\nversion = \"1.0.0\"\n\n\
        [[assets]]\nkind = \"module_source\"\npath = \"geo.pietto\"\n\n\
        [[assets]]\nkind = \"module_source\"\npath = \"main.pietto\"\n";
    let geo: &[u8] = b"export (\n    def positive,\n    relationship Near)\n\
        shape Station:\n    id: Int\n\
        def positive(x: Int) -> Bool:\n    return x > 0\n\
        relationship Near(a: Station, b: Station):\n    a.id == b.id\n";
    let main: &[u8] = b"from \"geo.pietto\" import def positive as p, relationship Near\n\
        export (\n    def p,\n    relationship Near)\n";
    std::fs::write(package.join("pietto-package.toml"), manifest).unwrap();
    std::fs::write(package.join("geo.pietto"), geo).unwrap();
    std::fs::write(package.join("main.pietto"), main).unwrap();
    let sha256 = pietto_package::_project::package_loader::_compute_package_content_sha256(
        manifest,
        &[("geo.pietto", geo), ("main.pietto", main)],
    );
    let activation = Arc::new(ProjectRootPackageActivation {
        path: "pkg".to_owned(),
        namespace: "example".to_owned(),
        name: "demo".to_owned(),
        version: "1.0.0".to_owned(),
        sha256: Some(sha256.clone()),
    });
    let pinned = Arc::new(_pin_project_root(&std::fs::canonicalize(&scratch).unwrap()).unwrap());
    let location = _locate_root_package(&pinned, &activation);
    let result = _load_root_package(location.located_root.as_ref().unwrap(), 997);

    assert!(result.ok(), "{result:#?}");
    assert!(result.errors.is_empty() && result.diagnostics.is_empty());
    let loaded = result.loaded_package.unwrap();
    assert_eq!(loaded.content_digest, sha256);
    let modules: Vec<(&str, usize)> = loaded
        .modules
        .iter()
        .flatten()
        .map(|m| {
            let script = m.nodes.0.get(m.script);
            (
                m.identity.path.as_str().unwrap(),
                script.module_statements.len(),
            )
        })
        .collect();
    assert_eq!(modules, [("geo.pietto", 1), ("main.pietto", 2)]);
    std::fs::remove_dir_all(&scratch).unwrap();
}
