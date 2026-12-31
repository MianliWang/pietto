//! Q17: a compiled query is a function of its `CompileInputs`. The in-memory emission of the
//! canonical text of the query's import closure gives the disk emission's document, whatever
//! modules, comments and layout the project has beside it, but for the positions and digests of the
//! sources, the list of the modules read and the warnings in modules outside the closure.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{
    _prepare_emission_context_at, POLICIES, ProjectSession, emit_inputs_as_main,
    emit_project_with_inputs, serialize_emission,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_project_base::_project::project_compiled_schema::CompileInputs;
use pietto_syntax::source_format::canonical_source;
use pyvalue::PyStr;
use pyvalue::hashlib::sha256_hexdigest;
use pyvalue::json::{Key, Value, dumps_canonical};
use pyvalue::json_read::{Hooks, loads};

use crate::export_cases::scratch;

/// The document without what names a position or the bytes of a source.
fn comparable(document: Value) -> Value {
    let positional = [
        "location",
        "related",
        "span",
        "spans",
        "sha256",
        "byte_count",
    ];
    match document {
        Value::Object(items) => Value::Object(
            (items.into_iter())
                .filter(|(key, _)| !positional.iter().any(|name| is(key, name)))
                .map(|(key, value)| (key, comparable(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(comparable).collect()),
        other => other,
    }
}

fn is(key: &Key, name: &str) -> bool {
    *key == Key::Str(name.into())
}

/// The emission document to compare. `request.sources` goes too: it lists the modules that were
/// read, the whole project's from disk and the closure's from memory.
fn document(outcome: &Outcome) -> Value {
    let bytes = String::from_utf8(serialize_emission(outcome)).expect("UTF-8");
    let mut document = loads(&bytes.into(), &mut Hooks::default()).expect("a JSON document");
    if let Value::Object(items) = &mut document {
        for (key, value) in items {
            if let Value::Object(request) = value
                && is(key, "request")
            {
                request.retain(|(key, _)| !is(key, "sources"));
            }
        }
    }
    comparable(document)
}

/// The two texts from just before their first difference, or None.
pub(crate) fn difference(disk: &Value, memory: &Value) -> Option<[String; 2]> {
    let texts = [disk, memory].map(|value| {
        let bytes = dumps_canonical(value).expect("JSON");
        String::from_utf8(bytes).expect("UTF-8")
    });
    let at = (texts[0].chars().zip(texts[1].chars())).take_while(|(left, right)| left == right);
    let from = at.count().saturating_sub(200);
    (disk != memory).then(|| texts.map(|text| text.chars().skip(from).take(500).collect()))
}

fn canonical(inputs: &CompileInputs) -> CompileInputs {
    let modules = (inputs.modules.iter())
        .map(|(path, source)| {
            let text = canonical_source(source).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            (path.clone(), text)
        })
        .collect();
    CompileInputs {
        modules,
        ..inputs.clone()
    }
}

/// An emission's document and `main`'s answer.
type Emission = (Value, Option<bool>);

/// A VERIFIED emission's canonical inputs, the emission from disk and the one from them in memory;
/// None for another outcome.
pub(crate) fn emissions(
    project: &Path,
    (module, kind, name): (&str, &str, &str),
    dialect: &str,
    contract: &str,
    policy: &str,
) -> Option<(CompileInputs, Emission, Emission)> {
    let policy = POLICIES
        .iter()
        .find(|(key, _)| *key == policy)
        .expect("a policy")
        .1;
    let project = PyStr::from(project.to_str().expect("UTF-8"));
    let (disk, main_emits, _, inputs) = emit_project_with_inputs(
        &project,
        &module.into(),
        kind,
        &name.into(),
        dialect,
        &contract.into(),
        &[],
        policy,
        "v2",
        None,
    );
    let inputs = canonical(&inputs?);
    let (memory, memory_main_emits, read) = emit_inputs_as_main(&inputs);
    // The project that is a closure under its trimmed contract reads all of it.
    assert_eq!(read, Some(inputs.clone()));
    Some((
        inputs,
        (document(&disk), main_emits),
        (document(&memory), memory_main_emits),
    ))
}

/// The inputs of a VERIFIED emission, which gives the same emission from memory.
fn same_from_memory(
    project: &Path,
    owner: (&str, &str, &str),
    dialect: &str,
    contract: &str,
    policy: &str,
) -> Option<CompileInputs> {
    let (inputs, disk, memory) = emissions(project, owner, dialect, contract, policy)?;
    let place = format!("{} {owner:?} {dialect}", project.display());
    assert_eq!(difference(&disk.0, &memory.0), None, "{place}");
    assert_eq!(disk.1, memory.1, "{place}");
    Some(inputs)
}

fn files(dir: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.expect("an entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if !path.ends_with("target") {
                files(&path, found);
            }
        } else if path.to_str().is_some() {
            found.push(path);
        }
    }
}

/// How many `table` and `query` declarations of the multi-module project at `root`, each under each
/// contract, give a VERIFIED emission: the same one from memory.
fn compare_project(root: &Path) -> usize {
    let mut found = Vec::new();
    files(root, &mut found);
    let read = |suffix: &str| -> Vec<(String, String)> {
        (found.iter())
            .filter_map(|path| {
                let name = path.strip_prefix(root).ok()?.to_str()?;
                let name = name.replace(std::path::MAIN_SEPARATOR, "/");
                name.ends_with(suffix)
                    .then(|| Some((name, std::fs::read_to_string(path).ok()?)))?
            })
            .collect()
    };
    let modules = read(".pietto");
    if modules.len() < 2 {
        return 0;
    }
    let mut compared = 0;
    for (contract, text) in read(".json") {
        // Another family than the contract's is refused.
        for (dialect, ..) in TARGETS {
            if !text.contains(&format!("\"{dialect}\"")) {
                continue;
            }
            for (module, source) in &modules {
                for line in source.lines() {
                    let line = line.strip_prefix("export ").unwrap_or(line);
                    let Some((kind @ ("table" | "query"), name)) = line.split_once(' ') else {
                        continue;
                    };
                    let name = name.split([':', '(', ' ']).next().unwrap_or_default();
                    let owner = (module.as_str(), kind, name);
                    let same = same_from_memory(root, owner, dialect, &contract, "preserve");
                    compared += usize::from(same.is_some());
                }
            }
        }
    }
    compared
}

#[test]
fn a_multi_module_project_emits_alike_from_its_canonical_closure() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    files(&crates, &mut found);
    found.retain(|path| path.ends_with("pietto.toml"));
    let compare = &|first: usize| -> usize {
        (found.iter().skip(first).step_by(8))
            .map(|config| compare_project(config.parent().expect("a directory")))
            .sum()
    };
    let compared: usize = std::thread::scope(|scope| {
        let runs = [0, 1, 2, 3, 4, 5, 6, 7].map(|first| scope.spawn(move || compare(first)));
        runs.map(|run| run.join().expect("no difference"))
            .iter()
            .sum()
    });
    assert!(compared >= 90, "{compared}");
}

/// `docs/payments`: a report over the module and contract of each target.
#[test]
fn the_payments_example_emits_alike_from_its_canonical_closure() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/payments");
    // A checkout of the Rust workspace alone has no `docs`.
    if !example.is_dir() {
        return;
    }
    for (dialect, release, ..) in TARGETS {
        let root = scratch();
        for path in ["pietto.toml", "types.pietto", "report.pietto"] {
            std::fs::copy(example.join(path), root.join(path)).expect("copy");
        }
        let binding = "binding.pietto";
        std::fs::copy(example.join(dialect).join(binding), root.join(binding)).expect("copy");
        // The example names the accepted releases, a Rust test build has 0.2.3's (`forge-release`).
        let contract = std::fs::read_to_string(example.join(dialect).join("contract.json"));
        let contract = contract.expect("a contract");
        let (before, value) = contract.split_once("\"release\": \"").expect("a release");
        let (_, after) = value.split_once('"').expect("its end");
        let contract = format!("{before}\"release\": \"{release}\"{after}");
        std::fs::write(root.join("contract.json"), contract).expect("write");
        assert_eq!(compare_project(&root), 1, "{dialect}");
    }
}

const TARGETS: [(&str, &str, &str, &str, &str); 4] = [
    // (dialect, release, constructor, namespace and scan, storage)
    (
        "postgres",
        "18.6",
        "postgres.table(\"app.NAME\")",
        "app",
        "pg_int8",
    ),
    (
        "mysql",
        "8.4.12",
        "mysql.table(\"app.NAME\")",
        "app",
        "my_bigint",
    ),
    (
        "duckdb",
        "2.0.1",
        "duckdb.arrow(\"NAME\")",
        "arrow",
        "arrow_int64",
    ),
    (
        "sqlite",
        "3.53.2",
        "sqlite.table(\"NAME\")",
        "main",
        "sqlite_integer",
    ),
];

fn contract(dialect: &str) -> String {
    let (_, release, _, namespace, storage) = TARGETS
        .into_iter()
        .find(|target| target.0 == dialect)
        .expect("a target");
    let scan = if dialect == "duckdb" {
        "arrow_registration"
    } else {
        "relation_rows"
    };
    let field = |ordinal: usize, name: &str| {
        format!(
            r#"{{"ordinal":{ordinal},"name":"{name}","column":"{name}","representation":{{"storage":{{"kind":"{storage}"}},"nullable":false,"domain":{{"kind":"int_range","min":"0","max":"1000"}}}}}}"#
        )
    };
    let source = |name: &str| {
        format!(
            r#"{{"selector":{{"module":"base.pietto","kind":"source","name":"{name}"}},"relation":{{"namespace":"{namespace}","name":"{name}"}},"scan":"{scan}","fields":[{},{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}"#,
            field(0, "id"),
            field(1, "qty"),
        )
    };
    let mut environment = vec![("operator_environment", "builtin_only")];
    environment.extend(match dialect {
        "postgres" => vec![
            ("client_encoding", "UTF8"),
            ("identifier_case", "quoted_exact"),
            ("parameter_protocol", "postgres_extended"),
        ],
        "mysql" => vec![
            ("client_encoding", "utf8mb4"),
            ("identifier_case", "lower_case_table_names=0"),
            ("parameter_protocol", "mysql_prepared"),
        ],
        "duckdb" => vec![
            ("client_encoding", "UTF8"),
            ("parameter_protocol", "duckdb_prepared"),
        ],
        _ => vec![
            ("client_encoding", "UTF-8"),
            ("parameter_protocol", "sqlite_prepared"),
        ],
    });
    let environment: Vec<String> = (environment.iter())
        .map(|(key, value)| format!(r#"{{"key":"{key}","scope":"statement","value":"{value}"}}"#))
        .collect();
    format!(
        r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"{dialect}","release":"{release}"}},"sources":[{},{},{}],"environment":[{}]}}"#,
        source("t"),
        source("u"),
        source("unread"),
        environment.join(",")
    )
}

/// The query's closure: `defs.pietto` and `rel.pietto` are reached only by a def and a
/// relationship import, `base.pietto` only through other modules' imports. The check block of
/// `base.pietto` warns (PIE-S2383), and its warning is the project's.
fn closure(dialect: &str) -> Vec<(&'static str, String)> {
    let constructor = TARGETS
        .into_iter()
        .find(|target| target.0 == dialect)
        .expect("a target")
        .2;
    let sources: String = (["t", "u", "unread"].iter())
        .map(|name| {
            format!(
                "source {name}: Row = {}\n",
                constructor.replace("NAME", name)
            )
        })
        .collect();
    let rows = match dialect {
        // SQLite refuses the let, the staged table and the relationship here.
        "sqlite" => "    from t\n    inner join u on t.id == u.id\n    where twice(t.qty) < 70\n",
        _ => {
            "    let big:\n        from small\n        where small.qty > 3\n        select:\n            id\n    \
             from t\n    inner join u on same_row(t, u)\n    inner join wide on wide.id == t.id\n    \
             where t.id in big and twice(t.qty) < 70\n"
        }
    };
    vec![
        (
            "base.pietto",
            format!(
                "export (\n    shape Row,\n    source t,\n    source u,\n)\n\n\
                 shape Row:\n    id: Int\n    qty: Int\n\n{sources}\n\
                 check paired:\n    from t\n    left join u on u.id == t.id\n    \
                 where u.qty > 1\n    ensure t.qty > 0\n"
            ),
        ),
        (
            "defs.pietto",
            "export def twice\n\ndef twice(x: Int) -> Int:\n    return x * 2\n".to_owned(),
        ),
        (
            "main.pietto",
            format!(
                "from \"models/facade.pietto\" import source t, source u\n\
                 from \"defs.pietto\" import def twice\n\
                 from \"rel.pietto\" import relationship same_row\n\
                 from \"stages.pietto\" import table small, table wide\n\
                 export query q\n\n\
                 query q:\n{rows}    \
                 select:\n        id = t.id\n        double = twice(u.qty)\n    order by t.id\n"
            ),
        ),
        (
            "models/facade.pietto",
            "from \"base.pietto\" import source t, source u\nexport source t, source u\n"
                .to_owned(),
        ),
        (
            "rel.pietto",
            "from \"base.pietto\" import shape Row\nexport relationship same_row\n\n\
             relationship same_row(a: Row, b: Row): a.id == b.id\n"
                .to_owned(),
        ),
        (
            "stages.pietto",
            "from \"base.pietto\" import source t, source u\nexport table small, table wide\n\n\
             table small:\n    from t\n    where t.qty < 9\n    select:\n        id\n        qty\n\n\
             table wide:\n    from u\n    where u.qty > 1\n    select:\n        id\n"
                .to_owned(),
        ),
    ]
}

/// Modules the query does not reach, before, between and after its own.
fn outside(dialect: &str) -> Vec<(&'static str, String)> {
    let constructor = TARGETS
        .into_iter()
        .find(|target| target.0 == dialect)
        .expect("a target")
        .2;
    vec![
        (
            "a_first.pietto",
            "from \"main.pietto\" import query q\nfrom \"base.pietto\" import source t\n\n\
             query a_reader:\n    let few:\n        from t\n        where t.qty < 5\n        select:\n            id\n    \
             from q\n    where q.id in few\n    select:\n        id\n"
                .to_owned(),
        ),
        (
            "m_between.pietto",
            "from \"base.pietto\" import source u\n\ntable wide:\n    from u\n    where u.qty > 1\n    \
             select:\n        id\n        qty\n"
                .to_owned(),
        ),
        (
            "z_last.pietto",
            format!(
                "shape Z:\n    z: Int\n\nsource zz: Z = {}\n",
                constructor.replace("NAME", "zz")
            ),
        ),
    ]
}

fn project(dialect: &str, modules: &[(&str, String)]) -> PathBuf {
    let root = scratch();
    let config = "schema_version = 2\n\n[sources]\ninclude = [\"**/*.pietto\"]\n";
    std::fs::write(root.join("pietto.toml"), config).expect("write");
    std::fs::write(root.join("contract.json"), contract(dialect)).expect("write");
    for (path, text) in modules {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }
    root
}

fn inputs(root: &Path, dialect: &str, policy: &str) -> CompileInputs {
    let owner = ("main.pietto", "query", "q");
    same_from_memory(root, owner, dialect, "contract.json", policy)
        .unwrap_or_else(|| panic!("{dialect} {policy}: not VERIFIED"))
}

/// The same program with a BOM, CRLF line ends, comments, blank lines, wide blocks and gaps.
fn relaid(source: &str) -> String {
    let lines: String = (source.lines())
        .map(|line| {
            let code = line.trim_start();
            let width = (line.len() - code.len()) * 2;
            let code = code
                .replace(", ", "  ,  ")
                .replace("(t, u)", "( t,\r\n u )");
            format!("{0}# note\r\n\r\n{0}{code}  # note\r\n", " ".repeat(width))
        })
        .collect();
    format!("\u{feff}{lines}")
}

#[test]
fn compile_inputs_hold_the_closure_and_no_other_module_or_layout_changes_them() {
    for (dialect, ..) in TARGETS {
        for (policy, _) in POLICIES {
            // DuckDB and SQLite have no bound literals.
            if *policy != "preserve" && matches!(dialect, "duckdb" | "sqlite") {
                continue;
            }
            let modules = closure(dialect);
            let alone = inputs(&project(dialect, &modules), dialect, policy);
            let paths: Vec<_> = alone.modules.iter().map(|(path, _)| path.clone()).collect();
            let expected: Vec<PyStr> = modules.iter().map(|(path, _)| (*path).into()).collect();
            assert_eq!(paths, expected);
            assert!(!String::from_utf8_lossy(&alone.contract).contains("unread"));

            let beside = [modules.clone(), outside(dialect)].concat();
            assert_eq!(inputs(&project(dialect, &beside), dialect, policy), alone);

            let relaid: Vec<_> = modules
                .iter()
                .map(|(path, text)| (*path, relaid(text)))
                .collect();
            assert_eq!(inputs(&project(dialect, &relaid), dialect, policy), alone);
        }
    }
}

/// The least integer has a reading of its own on PostgreSQL and MySQL. `main`, whose answer opens
/// the R2 route, emits no MySQL statement that holds it.
#[test]
fn the_least_integer_is_read_from_memory_as_from_disk() {
    for (dialect, main_emits) in [("postgres", None), ("mysql", Some(false))] {
        let mut modules = closure(dialect);
        modules.retain(|(path, _)| *path == "base.pietto");
        let query = "from \"base.pietto\" import source t\n\nquery q:\n    from t\n    \
                     where qty > -9223372036854775808\n    select id\n";
        modules.push(("main.pietto", query.to_owned()));
        let root = project(dialect, &modules);
        let owner = ("main.pietto", "query", "q");
        let (_, disk, _) = emissions(&root, owner, dialect, "contract.json", "preserve")
            .unwrap_or_else(|| panic!("{dialect}: not VERIFIED"));
        assert_eq!(disk.1, main_emits, "{dialect}");
        inputs(&root, dialect, "preserve");
    }
}

#[test]
fn sqlite_refuses_a_contract_for_the_previous_release() {
    let mut query = inputs(&project("sqlite", &closure("sqlite")), "sqlite", "preserve");
    query.contract = String::from_utf8(query.contract)
        .expect("UTF-8")
        .replace(r#""release":"3.53.2""#, r#""release":"3.53.1""#)
        .into_bytes();
    let (outcome, _, read) = emit_inputs_as_main(&query);
    let Outcome::EmissionOutcome(emission) = &outcome else {
        panic!("an emission failure")
    };
    assert_eq!(emission.status, "BLOCKED");
    assert!(emission.artifact.is_none() && read.is_none());
    let [blocker] = emission.blockers.as_slice() else {
        panic!("only the release mismatches")
    };
    assert_eq!(blocker.code, "PIE-B1003");
    assert_eq!(blocker.detail, "target_release_mismatch");
    let document = String::from_utf8(serialize_emission(&outcome)).expect("UTF-8");
    assert!(document.contains(r#""suggestion":"the reviewed sqlite release is \"3.53.2\"""#));
}

#[test]
fn inputs_that_no_project_gives_are_refused() {
    let whole = inputs(
        &project("postgres", &closure("postgres")),
        "postgres",
        "preserve",
    );
    let status = |change: &dyn Fn(&mut CompileInputs)| {
        let mut inputs = whole.clone();
        change(&mut inputs);
        let (Outcome::EmissionOutcome(outcome), None, _) = emit_inputs_as_main(&inputs) else {
            panic!("a PostgreSQL outcome")
        };
        (outcome.status.clone(), outcome.artifact.is_some())
    };
    let rejected = ("INPUT_REJECTED".to_owned(), false);
    let blocked = ("BLOCKED".to_owned(), false);
    assert_eq!(status(&|_| ()), ("VERIFIED".to_owned(), true));
    for path in [
        "/base.pietto",
        "../base.pietto",
        "base.sql",
        "",
        "a//b.pietto",
    ] {
        assert_eq!(
            status(&|x| x.modules[0].0 = path.into()),
            rejected,
            "{path}"
        );
    }
    assert_eq!(status(&|x| x.modules.swap(0, 1)), rejected);
    assert_eq!(
        status(&|x| x.modules.insert(1, x.modules[0].clone())),
        rejected
    );
    assert_eq!(status(&|x| x.modules.clear()), rejected);
    assert_eq!(status(&|x| x.name = "p".into()), rejected);
    assert_eq!(status(&|x| x.dialect = "oracle".to_owned()), rejected);
    assert_eq!(status(&|x| x.contract.truncate(9)), rejected);
    // A module of the closure is missing, or is no program.
    assert_eq!(status(&|x| drop(x.modules.remove(0))), blocked);
    assert_eq!(status(&|x| x.modules[0].1.push('(')), blocked);
    // A check block of the closure is not valid.
    let check = "\ncheck odd:\n    from t\n    ensure t.qty\n";
    assert_eq!(status(&|x| x.modules[0].1.push_str(check)), blocked);
    assert_eq!(status(&|x| x.modules[0].1 = "#".repeat(1 << 21)), blocked);
}

/// A package root's closure needs package identities, which the inputs do not hold.
#[test]
fn a_package_root_gives_no_inputs() {
    let modules = closure("postgres");
    let root = project("postgres", &modules);
    let assets: String = (modules.iter())
        .map(|(path, _)| format!("\n[[assets]]\nkind = \"module_source\"\npath = \"{path}\"\n"))
        .collect();
    let manifest = format!(
        "schema_version = 1\nnamespace = \"example\"\nname = \"demo\"\nversion = \"1.0.0\"\n{assets}"
    );
    let mut stream = b"pietto-package-content-v1\0".to_vec();
    let manifest_file = ("pietto-package.toml", manifest.clone());
    for (path, content) in [manifest_file].iter().chain(&modules) {
        for part in [path.as_bytes(), content.as_bytes()] {
            stream.extend((part.len() as u64).to_be_bytes());
            stream.extend(part);
        }
    }
    let config = format!(
        "schema_version = 4\n\n[package]\npath = \".\"\nnamespace = \"example\"\nname = \"demo\"\n\
         version = \"1.0.0\"\nsha256 = \"{}\"\n\n[capability_environment]\n",
        sha256_hexdigest(&stream)
    );
    std::fs::write(root.join("pietto-package.toml"), manifest).expect("write");
    std::fs::write(root.join("pietto.toml"), config).expect("write");
    let (outcome, _, package_root, inputs) = emit_project_with_inputs(
        &root.to_str().expect("UTF-8").into(),
        &"main.pietto".into(),
        "query",
        &"q".into(),
        "postgres",
        &"contract.json".into(),
        &[],
        POLICIES[0].1,
        "v2",
        None,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("a PostgreSQL outcome")
    };
    assert_eq!(
        (outcome.status.as_str(), package_root, inputs),
        ("VERIFIED", true, None)
    );

    // A verified package can share its immutable analysis in a session
    // even though it cannot be compiled from raw in-memory modules.
    let mut session = ProjectSession::default();
    let mut prepare = || {
        _prepare_emission_context_at(
            &root,
            &"contract.json".into(),
            &[],
            988,
            "postgres",
            Some(&mut session),
        )
    };
    let first = prepare().ok().expect("verified package");
    let second = prepare().ok().expect("reverified package");
    assert!(Arc::ptr_eq(&first.completed, &second.completed));
    assert!(Arc::ptr_eq(&first.bundle, &second.bundle));
    let manifest = root.join("pietto-package.toml");
    let bytes = std::fs::read(&manifest).expect("read manifest");
    std::fs::write(&manifest, [bytes.as_slice(), b"# changed\n"].concat()).expect("edit");
    assert!(prepare().is_err());
    std::fs::write(&manifest, bytes).expect("repair");
    let recovered = prepare().ok().expect("verified package");
    assert!(!Arc::ptr_eq(&first.completed, &recovered.completed));
}
