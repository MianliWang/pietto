//! Differential test of `source_selection` against the oracle dump
//! (`tools/pbase/dump_selection.py`): each tree case builds its project, loads it and selects its
//! sources; pattern lines check `_matches_path`, walk lines `_SelectionReach`.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
use pietto_project::_project::check::{DirectoryIdentities, read_explicit_module_sources};
use pietto_project::_project::source_selection::{
    _SelectionReach, _matches_path, select_project_sources,
};
use pietto_project_core::_project::model::ProjectDiscoveryResult;
use pietto_project_core::py::ProjectTrustedSourceSnapshotOrDiagnostic;
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};

const GOOD: &str = "shape Row:\n    id: Int\n";

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array")
    };
    items
}

fn string(value: &Json) -> String {
    let Json::Str(s) = value else { panic!("str") };
    s.as_str().unwrap().to_owned()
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

fn positions(set: &BTreeSet<usize>) -> Json {
    arr(set.iter().map(|&p| num(p as i64)))
}

/// `dump_selection.build`: returns the mode-000 directories to restore.
fn build(root: &Path, tree: &[Json]) -> Vec<PathBuf> {
    let mut locked = Vec::new();
    for entry in tree {
        let entry = items(entry);
        let path = root.join(string(&entry[0]));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        match string(&entry[1]).as_str() {
            "f" => std::fs::write(&path, GOOD).unwrap(),
            "d" => std::fs::create_dir_all(&path).unwrap(),
            "l" => std::os::unix::fs::symlink(string(&entry[2]), &path).unwrap(),
            "p" => {
                let status = std::process::Command::new("mkfifo")
                    .arg(&path)
                    .status()
                    .unwrap();
                assert!(status.success());
            }
            "b" => {
                let hex = string(&entry[2]);
                let bytes: Vec<u8> = if hex == "big" {
                    vec![b'#'; 1024 * 1024 + 1]
                } else {
                    (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                        .collect()
                };
                std::fs::write(&path, bytes).unwrap();
            }
            "x" => {
                std::fs::create_dir(&path).unwrap();
                std::fs::write(path.join("hidden.pietto"), GOOD).unwrap();
                locked.push(path);
            }
            kind => panic!("kind {kind}"),
        }
    }
    for path in &locked {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o0)).unwrap();
    }
    locked
}

/// `dump_selection.render`.
fn render(result: &ProjectDiscoveryResult, root: &Path) -> Json {
    let canonical = std::fs::canonicalize(root)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let rel = |text: &str| s(&text.replace(&canonical, "<root>"));
    obj(vec![
        (
            "root",
            result
                .root
                .as_ref()
                .map_or(Json::Null, |r| rel(r.path.as_str().unwrap())),
        ),
        (
            "config_path",
            result
                .config_path
                .as_ref()
                .map_or(Json::Null, |c| s(&c.path)),
        ),
        (
            "inputs",
            arr(result
                .inputs
                .iter()
                .map(|i| arr([s(i.path.as_str().unwrap()), s(&i.status)]))),
        ),
        (
            "errors",
            arr(result.errors.iter().map(|e| {
                arr([
                    s(e.kind.value()),
                    s(&e.message),
                    text(e.path.as_ref().map(|p| p.as_str().unwrap())),
                ])
            })),
        ),
        ("mode", s(result.compilation_mode.value())),
        (
            "modules",
            arr(result.modules.iter().map(|m| {
                arr([
                    s(m.compilation_mode.value()),
                    s(m.path.as_str().unwrap()),
                    num(m.position),
                    s(m.project_input.path.as_str().unwrap()),
                ])
            })),
        ),
        ("pinned", Json::Bool(result.pinned_root.is_some())),
        (
            "index",
            result
                .selected_input_index
                .as_ref()
                .map_or(Json::Null, |index| {
                    arr(index.entries.iter().map(|e| {
                        arr([
                            s(e.identity.path.as_str().unwrap()),
                            num(e.position),
                            s(e.project_input.path.as_str().unwrap()),
                            rel(&e.canonical_path.to_string_lossy()),
                            num(e.logical_leaf_state.file_type),
                            num(e.final_target_state.file_type),
                            Json::Bool(e.final_leaf_is_symlink),
                            text(e.symlink_target.as_ref().map(|p| p.as_str().unwrap())),
                        ])
                    }))
                }),
        ),
    ])
}

/// Oracle texts the native selection no longer prints, each with the native text in its place
/// (PC4): the shared package-root refusal names the commands that read a schema-4 root since
/// package compilation opened them (PC.01), and `fmt --project` points a package root to
/// `pietto fmt FILE`, not to a schema-2 config that would replace its own.
const REGISTERED_TEXTS: &[(&str, &str)] = &[
    (
        "check --project reads schema_version 1 or 2 projects and emit-sql --project \
         schema_version 2 ones; this schema_version 3 package-root project is read by explain \
         --project once converted to schema_version 4.",
        "check --project reads schema_version 1, 2 or 4 projects and emit-sql --project \
         schema_version 2 or 4 ones; this schema_version 3 package-root project is read by check \
         --project, emit-sql --project and explain --project once converted to schema_version 4.",
    ),
    (
        "fmt --project needs schema_version = 2 (explicit modules); this project uses \
         schema_version 3. Select the package's modules with a schema_version = 2 pietto.toml in \
         the package directory.",
        "fmt --project needs schema_version = 2 (explicit modules); this project uses \
         schema_version 3. Format each package module with pietto fmt FILE.",
    ),
];

/// `value` with each registered oracle text replaced, counting the replacements in `hits`.
fn registered(value: &Json, hits: &mut usize) -> Json {
    match value {
        Json::Str(found) => {
            match REGISTERED_TEXTS
                .iter()
                .find(|(oracle, _)| found.as_str() == Some(oracle))
            {
                Some((_, native)) => {
                    *hits += 1;
                    s(native)
                }
                None => value.clone(),
            }
        }
        Json::Array(values) => Json::Array(values.iter().map(|v| registered(v, hits)).collect()),
        Json::Object(pairs) => Json::Object(
            pairs
                .iter()
                .map(|(k, v)| (k.clone(), registered(v, hits)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

#[test]
fn source_selection_matches_the_oracle() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/selection.vectors"
    ))
    .unwrap();
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("selection-oracle")
        .join("c");
    let (mut cells, mut failures, mut hits) = (0, 0, 0);
    for line in data.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let (got, want) = if let Some(tree) = get(&line, "tree") {
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(
                root.join("pietto.toml"),
                string(get(&line, "toml").unwrap()),
            )
            .unwrap();
            let locked = build(&root, items(tree));
            let exclude: BTreeSet<PyStr> = items(get(&line, "exclude").unwrap())
                .iter()
                .map(|value| PyStr::from(string(value)))
                .collect();
            let config_result = load_project_config(&StrOrPath::Path(root.clone()), 990);
            let result = select_project_sources(&config_result, &exclude);
            let mut identities = DirectoryIdentities::new();
            let (errors, sources) = read_explicit_module_sources(
                &StrOrPath::Path(root.clone()),
                "fmt --project",
                Some(&mut identities),
                990,
            );
            for path in &locked {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let canonical = std::fs::canonicalize(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let mut parents: Vec<String> = identities
                .keys()
                .map(|k| k.to_string_lossy().replace(&canonical, "<root>"))
                .collect();
            parents.sort();
            let read = obj(vec![
                (
                    "errors",
                    arr(errors.iter().map(|e| {
                        arr([
                            s(e.kind.value()),
                            s(&e.message),
                            text(e.path.as_ref().map(|p| p.as_str().unwrap())),
                        ])
                    })),
                ),
                (
                    "sources",
                    arr(sources.iter().map(|(entry, source)| {
                        let mut row = vec![s(entry.identity.path.as_str().unwrap())];
                        match source {
                            ProjectTrustedSourceSnapshotOrDiagnostic::Diagnostic(d) => row.extend([
                                s("diagnostic"),
                                s(&d.code),
                                s(d.message.as_str().unwrap()),
                                text(d.location.path.as_ref().map(|p| p.as_str().unwrap())),
                            ]),
                            ProjectTrustedSourceSnapshotOrDiagnostic::ProjectTrustedSourceSnapshot(
                                snapshot,
                            ) => row.extend([
                                s("snapshot"),
                                num(snapshot.byte_count),
                                s(&snapshot.sha256),
                                s(&snapshot.source_text),
                            ]),
                        }
                        arr(row)
                    })),
                ),
                ("parents", arr(parents.iter().map(|p| s(p)))),
            ]);
            (
                arr([render(&result, &root), read]),
                arr([
                    get(&line, "result").unwrap().clone(),
                    get(&line, "read").unwrap().clone(),
                ]),
            )
        } else if let Some(pattern) = get(&line, "pattern") {
            let matched = _matches_path(
                &string(pattern),
                &string(get(&line, "path").unwrap()).into(),
            );
            (Json::Bool(matched), get(&line, "match").unwrap().clone())
        } else {
            let include: Vec<String> = items(get(&line, "include").unwrap())
                .iter()
                .map(string)
                .collect();
            let exclude: Vec<String> = items(get(&line, "exclude").unwrap())
                .iter()
                .map(string)
                .collect();
            let reach = _SelectionReach::new(&include, &exclude);
            let want = get(&line, "walk").unwrap();
            let mut current = reach.start.clone();
            let mut walk = vec![arr(current.iter().map(positions))];
            for step in &items(want)[1..] {
                let part = string(&items(step)[0]);
                current = reach.step(&current, &PyStr::from(&part));
                walk.push(arr([
                    s(&part),
                    arr(current.iter().map(positions)),
                    Json::Bool(reach.may_select_below(&current)),
                ]));
            }
            (arr(walk), want.clone())
        };
        let want = registered(&want, &mut hits);
        cells += 1;
        if got != want {
            failures += 1;
            if failures <= 10 {
                eprintln!("line {line:?}\n got {got:?}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    eprintln!(
        "selection: {} / {cells} cells equal ({hits} registered texts)",
        cells - failures
    );
    assert_eq!(failures, 0);
    // Each registered text is still the oracle's: a registration never goes stale unseen.
    assert_eq!(hits, REGISTERED_TEXTS.len());
}
