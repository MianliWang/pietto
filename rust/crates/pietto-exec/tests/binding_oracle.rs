//! The live execution template and binding (`project_execution_template.prepare_template` and
//! `bind_values`, `verify_binding` inside it) against the oracle: every VERIFIED PostgreSQL/MySQL
//! emission of every owner of pietto-emit's `verification_mutants.jsonl` projects, of
//! `render_projects.jsonl` and of `binding_projects.jsonl` (`tools/exec1/binding_projects.py`:
//! Int, Bool, Text and Float slots), bound to its original values, seven alternative vectors
//! and the refusals of `tools/exec1/dump_binding.py` (191f0eed). A binding is its specialized
//! SQL, native arguments, fixed values and parameter uses, or the error. Also: exec's
//! `ExecArtifactPort::inspect` gives each template artifact's inspected column labels.
//! One SQL is kept by hand: the JOIN of `W_join_values/left_marker/mysql` fills values with NULL.
//! So is that of `V_join_nullsafe/inner_nulls/postgres`: its `same_value` JOIN is now written by `=`.
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
//! The fixtures' MySQL texts carry the statement's optimizer hint and the names of equal windows, added
//! by hand.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_compiled::ports::ExecArtifactPort;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_template::{
    ExecutionSlot, bind_values, prepare_template,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(pairs) if pairs.iter().any(|(key, _)| *key == Key::Str(PyStr::from(name))))
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn pystr(value: &Value) -> PyStr {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.clone()
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

/// `[type, text]` of `dump_binding.encode`.
fn decode(value: &Value) -> PyValue {
    let pair = items(value);
    let text = &pair[1];
    match s(&pair[0]).as_str() {
        "int" => PyValue::Int(PyInt::parse(&pystr(text)).expect("int")),
        "float" => PyValue::Float(pyvalue::float::fromhex(&pystr(text)).expect("float")),
        "bool" => PyValue::Bool(s(text) == "True"),
        "str" => PyValue::Str(pystr(text)),
        "none" => PyValue::None,
        other => panic!("value type {other}"),
    }
}

fn encode(value: &PyValue) -> (String, PyStr) {
    match value {
        PyValue::Int(v) => ("int".into(), PyStr::from(v.decimal_unlimited())),
        PyValue::Float(v) => ("float".into(), PyStr::from(pyvalue::float::hex(*v))),
        PyValue::Bool(v) => (
            "bool".into(),
            PyStr::from(if *v { "True" } else { "False" }),
        ),
        PyValue::Str(v) => ("str".into(), v.clone()),
        PyValue::None => ("none".into(), PyStr::from("")),
        other => panic!("value {other:?}"),
    }
}

fn encoded(values: &[Value]) -> Vec<(String, PyStr)> {
    values
        .iter()
        .map(|v| {
            let pair = items(v);
            (s(&pair[0]), pystr(&pair[1]))
        })
        .collect()
}

#[derive(Debug, PartialEq)]
enum Bound {
    Error(String, String),
    Binding {
        same_artifact: bool,
        sql: String,
        arguments: Vec<(String, PyStr)>,
        fixed: Vec<(String, PyStr)>,
        uses: Vec<(i64, i64, String, Vec<usize>)>,
        reference: (String, usize),
    },
}

fn want(case: &Value) -> Bound {
    if has(case, "error") {
        let error = items(get(case, "error"));
        return Bound::Error(s(&error[0]), s(&error[1]));
    }
    let reference = items(get(case, "reference"));
    Bound::Binding {
        same_artifact: matches!(get(case, "same_artifact"), Value::Bool(true)),
        sql: s(get(case, "sql")),
        arguments: encoded(items(get(case, "arguments"))),
        fixed: encoded(items(get(case, "fixed"))),
        uses: items(get(case, "uses"))
            .iter()
            .map(|u| {
                let u = items(u);
                (
                    int(&u[0]),
                    int(&u[1]),
                    s(&u[2]),
                    items(&u[3]).iter().map(|i| int(i) as usize).collect(),
                )
            })
            .collect(),
        reference: (s(&reference[0]), int(&reference[1]) as usize),
    }
}

fn got(
    template: &Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate>,
    supplied: &[(Arc<ExecutionSlot>, PyValue)],
) -> Bound {
    let binding = match bind_values(template, supplied, None) {
        Ok(binding) => binding,
        Err(raised) => return Bound::Error(raised.class.to_owned(), raised.message.clone()),
    };
    let ArtifactFields::Project(artifact) = binding.artifact.fields() else {
        panic!("a live binding")
    };
    let slots = &artifact.request.plan().expect("plan").literal_slots;
    Bound::Binding {
        same_artifact: binding.artifact.same(&template.artifact),
        sql: String::from_utf8(artifact.rendered.sql.clone()).expect("UTF-8"),
        arguments: binding.arguments.iter().map(encode).collect(),
        fixed: artifact
            .fixed_values
            .iter()
            .map(|f| encode(&(&f.value).into()))
            .collect(),
        uses: artifact
            .parameter_uses
            .iter()
            .map(|u| {
                (
                    u.ordinal,
                    u.server_index,
                    u.physical_type.clone(),
                    (0..slots.len())
                        .filter(|&i| matches!(&u.slot, Some(Slot::Project(s)) if Arc::ptr_eq(s, &slots[i])))
                        .collect(),
                )
            })
            .collect(),
        reference: (
            binding.instance_reference[..18].to_owned(),
            binding.instance_reference.len(),
        ),
    }
}

#[test]
fn binding_matches_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = [
        "../pietto-emit/tests/fixtures/verification_mutants.jsonl",
        "tests/fixtures/render_projects.jsonl",
        "tests/fixtures/binding_projects.jsonl",
    ]
    .iter()
    .flat_map(|name| {
        std::fs::read_to_string(manifest.join(name))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
            .collect::<Vec<_>>()
    })
    .collect();
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/binding.jsonl")).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("binding");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cases, mut templates, mut failures) = (0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        if items(get(&record, "artifacts")).is_empty() {
            continue;
        }
        let source = projects
            .iter()
            .find(|p| s(get(p, "project")) == project)
            .expect("project");
        let root = base.join(number.to_string());
        let family = s(get(source, "family"));
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            let text = crate::recorded_orders::source(&s(text), family == "mysql");
            std::fs::write(&file, text).expect("file");
        }
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for entry in items(get(&record, "artifacts")) {
            let owner = usize::try_from(int(get(entry, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = outcome.artifact.clone().expect("artifact");
            let base_fields = artifact.base().expect("an exact artifact");
            let labels = ExecArtifactPortImpl
                .inspect(base_fields, None)
                .expect("port inspect");
            assert_eq!(
                labels,
                pietto_compiled::_project::project_compiled_build::view_labels(base_fields),
                "{project} {owner}: port labels"
            );
            let artifact = Artifact::EmissionArtifact(artifact);
            let expected = get(entry, "template");
            let template = match prepare_template(&artifact) {
                Ok(template) => template,
                Err(raised) => {
                    failures.push(format!(
                        "{project} {owner}: template {raised:?} vs {expected:?}"
                    ));
                    continue;
                }
            };
            templates += 1;
            let slots: Vec<(i64, String)> = template
                .slots
                .iter()
                .map(|s| (s.ordinal, s.tag.clone()))
                .collect();
            let want_slots: Vec<(i64, String)> = items(get(expected, "slots"))
                .iter()
                .map(|s| (int(&items(s)[0]), self::s(&items(s)[1])))
                .collect();
            assert_eq!(slots, want_slots, "{project} {owner}: slots");
            assert_eq!(
                template.parameters.len(),
                items(get(expected, "parameters")).len(),
                "{project} {owner}: header"
            );
            let Value::Object(named) = get(entry, "cases") else {
                panic!("cases")
            };
            for (name, case) in named {
                cases += 1;
                let supplied: Vec<(Arc<ExecutionSlot>, PyValue)> = match get(case, "values") {
                    Value::Null => template.slots[1..]
                        .iter()
                        .map(|slot| {
                            let Slot::Project(original) = &slot.original else {
                                panic!("a live slot")
                            };
                            let ArtifactFields::Project(a) = template.artifact.fields() else {
                                panic!("a live artifact")
                            };
                            let value = (&a.arena.get(original.site.position.literal).value).into();
                            (slot.clone(), value)
                        })
                        .collect(),
                    values => template
                        .slots
                        .iter()
                        .cloned()
                        .zip(items(values).iter().map(decode))
                        .collect(),
                };
                let (actual, wanted) = (got(&template, &supplied), want(case));
                if actual != wanted {
                    failures.push(format!(
                        "{project} {owner} {name:?}:\n  got  {actual:?}\n  want {wanted:?}"
                    ));
                }
            }
        }
    }
    eprintln!(
        "{templates} templates, {cases} binding cases, {} failures",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} of {cases} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
    assert!(cases >= 300, "{cases} cases");
}
