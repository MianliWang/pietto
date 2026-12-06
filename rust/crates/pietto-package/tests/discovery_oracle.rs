//! Differential test of `discovery.discover_project_inputs` against the oracle dump
//! (`tools/pbase/dump_discovery.py`) over the same rebuilt tree.
#![cfg(unix)]

use std::path::PathBuf;

use pietto_package::_project::discovery::discover_project_inputs;
use pietto_package::py::StrOrPath;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value as Json};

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

fn arg(spec: &Json, prefix: &str) -> StrOrPath {
    let [kind, value] = items(spec) else {
        panic!("spec")
    };
    let value = format!("{prefix}{}", s(value));
    if s(kind) == "path" {
        StrOrPath::Path(PathBuf::from(value))
    } else {
        StrOrPath::Str(value)
    }
}

#[test]
fn discovery_matches_the_oracle() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/discovery.vectors"
    ))
    .unwrap();
    let load = |t: &str| {
        pyvalue::json_read::loads(&PyStr::from(t), &mut pyvalue::json_read::Hooks::default())
            .unwrap()
    };
    let mut lines = data.lines().map(load);
    let header = lines.next().unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("discovery-oracle");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let base = std::fs::canonicalize(&scratch).unwrap();
    for entry in items(get(&header, "tree")) {
        let entry = items(entry);
        let path = base.join(s(&entry[1]));
        match s(&entry[0]).as_str() {
            "d" => std::fs::create_dir_all(&path).unwrap(),
            "f" => {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, s(&entry[2])).unwrap();
            }
            _ => std::os::unix::fs::symlink(s(&entry[2]), &path).unwrap(),
        }
    }
    let prefix = format!("{}/", base.display());
    let (mut failures, mut cells) = (0, 0);
    for line in lines {
        let sources: Vec<StrOrPath> = items(get(&line, "sources"))
            .iter()
            .map(|spec| arg(spec, ""))
            .collect();
        let result = discover_project_inputs(&arg(get(&line, "root"), &prefix), &sources);
        let got = Json::Object(
            [
                (
                    "root",
                    text(result.root.as_ref().map(|r| r.path.as_str().unwrap())),
                ),
                (
                    "config_path",
                    text(result.config_path.as_ref().map(|c| c.path.as_str())),
                ),
                (
                    "inputs",
                    Json::Array(
                        result
                            .inputs
                            .iter()
                            .map(|i| {
                                Json::Array(vec![
                                    text(Some(i.path.as_str().unwrap())),
                                    text(Some(&i.status)),
                                ])
                            })
                            .collect(),
                    ),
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
                ("mode", text(Some(result.compilation_mode.value()))),
            ]
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
        );
        cells += 1;
        if &got != get(&line, "out") {
            failures += 1;
            let dump = |j: &Json| {
                pyvalue::json::dumps(j, &DumpsOptions::default())
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            eprintln!(
                "case {}\n want {}\n got  {}",
                dump(&line),
                dump(get(&line, "out")),
                dump(&got)
            );
        }
    }
    eprintln!("{cells} cases, {failures} failures");
    assert_eq!(failures, 0);
}
