//! Differential test of `package_locator._locate_root_package` against the oracle dump
//! (`tools/pbase/dump_locator.py`) over the same rebuilt tree.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_package::_project::package_locator::_locate_root_package;
use pietto_project_base::_project::path_trust::_pin_project_root;
use pietto_project_core::_project::model::ProjectRootPackageActivation;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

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

#[test]
fn locator_matches_the_oracle() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/locator.vectors"
    ))
    .unwrap();
    let load = |t: &str| {
        pyvalue::json_read::loads(&PyStr::from(t), &mut pyvalue::json_read::Hooks::default())
            .unwrap()
    };
    let mut lines = data.lines().map(load);
    let header = lines.next().unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("locator-oracle");
    let _ = std::fs::set_permissions(
        scratch.join("p/noperm"),
        std::fs::Permissions::from_mode(0o755),
    );
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let base = std::fs::canonicalize(&scratch).unwrap();
    for entry in items(get(&header, "tree")) {
        let entry = items(entry);
        let path = base.join(s(&entry[1]));
        match s(&entry[0]).as_str() {
            "d" => std::fs::create_dir_all(&path).unwrap(),
            "f" => std::fs::write(&path, s(&entry[2])).unwrap(),
            "l" => std::os::unix::fs::symlink(s(&entry[2]), &path).unwrap(),
            _ => std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap(),
        }
    }
    let pinned = Arc::new(_pin_project_root(&base.join("p")).unwrap());
    let mut failures = 0;
    for line in lines {
        let activation = Arc::new(ProjectRootPackageActivation {
            path: s(get(&line, "path")),
            namespace: "ns".into(),
            name: "n".into(),
            version: "1.0.0".into(),
            sha256: Some("0".repeat(64)),
        });
        let result = _locate_root_package(&pinned, &activation);
        let located = result.located_root.as_ref();
        let canonical = located.map(|l| {
            format!(
                "/{}",
                l.canonical_path.strip_prefix(&base).unwrap().display()
            )
        });
        let got = Json::Object(
            [
                ("ok", Json::Bool(result.located_root.is_some())),
                ("canonical", text(canonical.as_deref())),
                (
                    "type",
                    located.map_or(Json::Null, |l| {
                        Json::Int(l.directory_state.file_type.into())
                    }),
                ),
                (
                    "errors",
                    Json::Array(
                        result
                            .errors
                            .iter()
                            .map(|e| {
                                Json::Array(vec![
                                    text(Some(e.kind.value())),
                                    text(Some(&e.message)),
                                    text(e.path.as_ref().map(|p| p.as_str().unwrap())),
                                ])
                            })
                            .collect(),
                    ),
                ),
            ]
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
        );
        if &got != get(&line, "out") {
            failures += 1;
            eprintln!(
                "{}: want {:?}\n got {got:?}",
                s(get(&line, "path")),
                get(&line, "out")
            );
        }
    }
    let _ = std::fs::set_permissions(
        base.join("p/noperm"),
        std::fs::Permissions::from_mode(0o755),
    );
    assert_eq!(failures, 0);
}
