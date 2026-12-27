//! Differential test of `config.load_project_config` against the oracle dump
//! (`tools/pbase/dump_config.py`): each case rebuilds its tree, loads it with the recorded frames,
//! and, for a measured deep case, checks that one frame fewer is "nested too deeply".
//! `PIETTO_CONFIG_VECTORS=<file>` runs a fuller dump instead of the committed fixture.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use pietto_package::_project::config::load_project_config;
use pietto_package::py::StrOrPath;
use pietto_project_core::_project::model::ProjectConfigLoadResult;
use pietto_semantic::semantic::capability_profiles::CapabilityProfileReference;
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

fn texts(values: &[String]) -> Json {
    arr(values.iter().map(|v| text(Some(v))))
}

fn reference(r: &CapabilityProfileReference) -> Json {
    arr([
        text(Some(&r.identity.namespace)),
        text(Some(&r.identity.name)),
        text(Some(&r.release)),
    ])
}

fn render(result: &ProjectConfigLoadResult, base: &Path) -> Json {
    let config = result.config.as_ref().map(|config| {
        let environment = config.capability_environment.as_ref().map(|environment| {
            let profiles = environment.profiles.iter().map(|p| {
                let t = &p.target;
                let facts = p.facts.iter().map(|f| {
                    let k = &f.key;
                    arr([
                        num(f.position),
                        text(Some(f.support.value())),
                        arr([
                            text(Some(k.domain.value())),
                            text(k.subject.as_deref()),
                            text(k.operation.as_deref()),
                            texts(&k.operands),
                            text(k.context.as_deref()),
                            text(k.dialect.as_deref()),
                            text(k.extension.as_deref()),
                        ]),
                    ])
                });
                arr([
                    num(p.position),
                    reference(&p.reference),
                    text(Some(p.kind.value())),
                    arr([
                        text(Some(t.kind.value())),
                        text(Some(&t.family)),
                        text(Some(&t.release)),
                        text(t.extension_identity.as_deref()),
                        text(t.extension_release.as_deref()),
                    ]),
                    p.base.as_deref().map_or(Json::Null, reference),
                    arr(facts),
                ])
            });
            let targets = environment.targets.iter().map(|t| {
                arr([
                    num(t.position),
                    text(Some(&t.database_family)),
                    text(Some(&t.database_release)),
                    reference(&t.base_profile),
                    arr(t.overlay_profiles.iter().map(|o| reference(o))),
                ])
            });
            obj(vec![("profiles", arr(profiles)), ("targets", arr(targets))])
        });
        obj(vec![
            ("schema_version", num(config.schema_version)),
            ("mode", text(Some(config.compilation_mode.value()))),
            (
                "sources",
                config.sources.as_ref().map_or(Json::Null, |s| {
                    arr([texts(&s.include_patterns), texts(&s.exclude_patterns)])
                }),
            ),
            (
                "package",
                config.root_package.as_ref().map_or(Json::Null, |p| {
                    arr([
                        text(Some(&p.path)),
                        text(Some(&p.namespace)),
                        text(Some(&p.name)),
                        text(Some(&p.version)),
                        text(p.sha256.as_deref()),
                    ])
                }),
            ),
            ("environment", environment.unwrap_or(Json::Null)),
        ])
    });
    let pinned = result.pinned_root.as_ref().map(|pinned| {
        let relative = pinned.canonical_path.strip_prefix(base).unwrap();
        let relative = relative.to_str().unwrap();
        if relative.is_empty() { "." } else { relative }.to_owned()
    });
    obj(vec![
        (
            "root",
            text(result.root.as_ref().map(|r| r.path.as_str().unwrap())),
        ),
        (
            "config_path",
            text(result.config_path.as_ref().map(|c| c.path.as_str())),
        ),
        ("pinned", text(pinned.as_deref())),
        (
            "errors",
            arr(result.errors.iter().map(|e| {
                arr([
                    text(Some(e.kind.value())),
                    text(Some(&e.message)),
                    text(e.path.as_ref().map(|p| p.as_str().unwrap())),
                ])
            })),
        ),
        ("config", config.unwrap_or(Json::Null)),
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
        match s(&op[0]).as_str() {
            "d" => std::fs::create_dir_all(&path).unwrap(),
            "f" => {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, unhex(&s(&op[2]))).unwrap();
            }
            "l" => std::os::unix::fs::symlink(s(&op[2]), &path).unwrap(),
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

const TOO_DEEP: &str = "Project configuration TOML is nested too deeply.";

#[test]
fn config_matches_the_oracle() {
    // An unoptimized build needs about 4 MiB for the deepest parse the frames allow.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

fn run() {
    let path = std::env::var("PIETTO_CONFIG_VECTORS").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/config.vectors").to_owned()
    });
    let data = std::fs::read_to_string(path).unwrap();
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("config-oracle");
    unlock(&scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let base = std::fs::canonicalize(&scratch).unwrap();
    // The first tomllib call pushes one frame less; the dump warmed it up the same way.
    let _ = pietto_toml::_project::toml_text::load_toml_text("", 1000);
    let dump = |j: &Json| {
        pyvalue::json::dumps(
            j,
            &DumpsOptions {
                ensure_ascii: false,
                ..DumpsOptions::default()
            },
        )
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
        let root = StrOrPath::Str(format!("{}/{}", case.display(), s(get(&line, "root"))));
        let frames = u32::try_from(int(get(&line, "frames"))).unwrap();
        let want = get(&line, "out");
        let got = render(&load_project_config(&root, frames), &case);
        cells += 1;
        let mut wrong = got != *want;
        if !wrong && *get(&line, "deep") == Json::Bool(true) {
            let errors = items(get(want, "errors"));
            let deep_at_top = errors.len() == 1 && s(&items(&errors[0])[1]) == TOO_DEEP;
            if !deep_at_top {
                let fewer = load_project_config(&root, frames - 1);
                wrong = !(fewer.errors.len() == 1 && fewer.errors[0].message == TOO_DEEP);
            }
        }
        if wrong {
            failures += 1;
            if failures <= 20 {
                eprintln!(
                    "case {} {} frames {frames}\n want {}\n got  {}",
                    dump(get(&line, "name")),
                    dump(get(&line, "ops"))
                        .chars()
                        .take(300)
                        .collect::<String>(),
                    dump(want),
                    dump(&got),
                );
            }
        }
        unlock(&case);
        std::fs::remove_dir_all(&case).unwrap();
    }
    eprintln!("config: {} / {cells} cells equal", cells - failures);
    assert_eq!(failures, 0);
}

/// `[contract.FAMILY]`, which the oracle's configuration has not: schema 2 and 4 carry its files
/// by family, each key optional; schema 1 and 3 refuse the table.
#[test]
fn contract_files_are_carried_by_family() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("config-contract");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let sources = "[sources]\ninclude = [\"*.pietto\"]\n";
    let package = "[package]\npath = \".\"\nnamespace = \"n\"\nname = \"a\"\nversion = \"1.0.0\"\n";
    let environment = format!("{package}[capability_environment]\n");
    for (schema, tables, admitted) in [
        (1, sources, false),
        (2, sources, true),
        (3, package, false),
        (4, environment.as_str(), true),
    ] {
        let config = format!(
            "schema_version = {schema}\n{tables}[contract.postgres]\n\
             emission_contract = \"contracts/pg.json\"\nsnapshot = \"snapshots/pg.json\"\n\
             [contract.duckdb]\nsnapshot = \"duck.json\"\n"
        );
        std::fs::write(root.join("pietto.toml"), config).unwrap();
        let loaded = load_project_config(&StrOrPath::Path(root.clone()), 1000);
        let Some(config) = &loaded.config else {
            assert!(!admitted, "{:?}", loaded.errors);
            assert_eq!(
                loaded.errors[0].message,
                "Project configuration contains unsupported top-level key: contract."
            );
            continue;
        };
        assert!(admitted, "schema {schema}");
        let files: Vec<_> = config
            .contracts
            .iter()
            .map(|(family, files)| {
                (
                    family.as_str(),
                    files.emission_contract.as_deref(),
                    files.snapshot.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            files,
            [
                ("duckdb", None, Some("duck.json")),
                (
                    "postgres",
                    Some("contracts/pg.json"),
                    Some("snapshots/pg.json")
                ),
            ]
        );
    }
}
