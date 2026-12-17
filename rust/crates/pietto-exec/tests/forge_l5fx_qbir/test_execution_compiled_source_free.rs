//! The source-free half of these tests is a `forbid` (INDEX §4, Q2): Python replaces the parser,
//! the project checks, both semantic builders and the existence-generator rewrites with a
//! function that fails, removes the build directory and moves the working directory, then
//! loads and emits. Here the build directory is removed before `load_compiled` and the public
//! result (SQL bytes, output labels, logical types) must equal the source build's. The
//! never-reached stages are linked into this crate (pietto-compiled -> pietto-emit ->
//! pietto-project), so no crate edge excludes them; counting their calls needs Q2(b)
//! `forge-counters` in pietto-syntax, pietto-project, pietto-project-core and pietto-semantic,
//! which this lane did not add.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, prepare_compiled_template,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_requirements::{
    CompiledRequirementReport, verify_compiled_requirement_report,
};
use pietto_project_base::_project::project_compiled_schema::Value as Field;
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use crate::forge::{artifact, product_source, project, supported, template_with};

/// `(main.pietto, contract)` of each recorded `build_case` call of `function`, by target.
fn recorded(function: &str) -> Vec<(String, String, String)> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forge_l5fx_qbir.jsonl");
    let node = format!("tests/test_execution_compiled_source_free.py::{function}[");
    let field = |record: &Value, name: &str| -> String {
        let Value::Object(pairs) = record else {
            panic!("record")
        };
        let found = (pairs.iter()).find(|(k, _)| *k == Key::Str(PyStr::from(name)));
        match found.map(|(_, v)| v) {
            Some(Value::Str(text)) => text.as_str().expect("UTF-8").to_owned(),
            Some(Value::Object(files)) => match files.as_slice() {
                [(_, Value::Str(text))] => text.as_str().expect("UTF-8").to_owned(),
                _ => panic!("one module"),
            },
            other => panic!("{name}: {other:?}"),
        }
    };
    let text = std::fs::read_to_string(path).expect("fixture");
    let out: Vec<_> = (text.lines())
        .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
        .filter_map(|record| {
            let test = field(&record, "test");
            let target = test.strip_prefix(&node)?.trim_end_matches(']').to_owned();
            assert_eq!(field(&record, "policy"), "bind_safe_literals");
            Some((target, field(&record, "files"), field(&record, "contract")))
        })
        .collect();
    assert_eq!(out.len(), 2, "{function}: postgres and mysql");
    out
}

/// `probe.build_case(tmp_path / "build-only", source, contract, policy)` for the owner named
/// `result`, then `shutil.rmtree(tmp_path / "build-only")`.
fn build_only(source: &str, contract: &str) -> Arc<EmissionOutcome> {
    let root = project(&[("main.pietto", source), ("contract.json", contract)]);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    assert_eq!(owners.len(), 1, "probe selection is not unique");
    let family = if contract.replace(' ', "").contains(r#""family":"mysql""#) {
        "mysql"
    } else {
        "postgres"
    };
    let policy = ProjectSQLLiteralPolicy::BindSafeLiterals;
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owners[0], family, policy, false)
    else {
        panic!("not an emission outcome")
    };
    std::fs::remove_dir_all(&root).expect("rmtree build-only");
    outcome
}

/// `build_compiled(artifact)` then `load_compiled(built.payload, expected_pin=built.pin,
/// accepted_producer=built.producer, accepted_compatibility=built.compatibility)`.
fn round_trip(artifact: &Artifact) -> Arc<CompiledProjectInput> {
    let pietto_exec::py::ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let check = || Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let built = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        check(),
    )
    .unwrap_or_else(|_| panic!("build_compiled"));
    let loaded = load_compiled(
        &built.payload,
        &built.pin,
        &built.producer,
        &built.compatibility,
        &supported(),
        check(),
        &ExecArtifactPortImpl,
    )
    .unwrap_or_else(|_| panic!("load_compiled"));
    assert!(
        !Arc::ptr_eq(&loaded, &built.root),
        "loaded is not built.root"
    );
    loaded
}

/// `tuple(record.get(name) for record in loaded.records.values() if record.address.kind ==
/// "output")`.
fn outputs(root: &CompiledProjectInput, name: &str) -> Vec<Field> {
    (root.records.values())
        .filter(|record| record.address.kind == "output")
        .map(|record| record.get(name).expect("field").clone())
        .collect()
}

fn text(value: &str) -> Field {
    Field::Str(value.to_owned())
}

/// `_any_source_free_round_trip(tmp_path, monkeypatch, target, source, labels)`.
fn any_source_free_round_trip(function: &str, labels: &[&str]) -> Vec<Arc<CompiledProjectInput>> {
    let mut loaded = Vec::new();
    for (target, source, contract) in recorded(function) {
        let emitted = build_only(&source, &contract);
        assert_eq!(
            emitted.status, "VERIFIED",
            "{target}: {:?}",
            emitted.blockers
        );
        let expected_sql = emitted
            .artifact
            .as_ref()
            .expect("artifact")
            .rendered()
            .sql
            .clone();
        let root = round_trip(&artifact(&emitted));
        let observed = prepare_compiled_template(&root, &supported()).expect("compiled template");
        let pietto_exec::py::ArtifactFields::Compiled(compiled) = observed.artifact.fields() else {
            panic!("{target}: a compiled artifact")
        };
        assert_eq!(compiled.rendered.sql, expected_sql, "{target}");
        let expected: Vec<Field> = labels.iter().map(|l| text(l)).collect();
        assert_eq!(outputs(&root, "label"), expected, "{target}");
        loaded.push(root);
    }
    loaded
}

/// tests/test_execution_compiled_source_free.py::test_any_filters_load_and_emit_without_generator_or_project_replay
#[test]
fn test_any_filters_load_and_emit_without_generator_or_project_replay() {
    any_source_free_round_trip(
        "test_any_filters_load_and_emit_without_generator_or_project_replay",
        &["id", "matched"],
    );
}

/// tests/test_execution_compiled_source_free.py::test_any_values_keep_on_or_let_select_and_nested_captures_source_free
#[test]
fn test_any_values_keep_on_or_let_select_and_nested_captures_source_free() {
    let pair = |tag: &str| Field::Tuple(vec![text(tag), text("non_null")]);
    for root in any_source_free_round_trip(
        "test_any_values_keep_on_or_let_select_and_nested_captures_source_free",
        &[
            "id",
            "found",
            "again",
            "nested",
            "nullable_flag",
            "null_flag",
        ],
    ) {
        let mut expected = vec![pair("Int")];
        expected.extend(std::iter::repeat_n(pair("Bool"), 5));
        assert_eq!(outputs(&root, "logical"), expected);
    }
}

/// `bind_values(template, ((template.slots[0], value),))`.
fn bind_one(
    template: &Arc<ExecutionTemplate>,
    value: PyValue,
) -> Result<Arc<ExecutionBinding>, pietto_plan::_project::project_sql_plan::Raised> {
    bind_values(template, &[(template.slots[0].clone(), value)], None)
}

fn int(value: i128) -> PyValue {
    PyValue::Int(PyInt::from_decimal(value < 0, &value.unsigned_abs().to_string()).expect("int"))
}

fn string(value: &str) -> PyValue {
    PyValue::Str(PyStr::from(value))
}

/// The compiled request's verification, plan and requirement report of a binding.
fn compiled_request(
    binding: &ExecutionBinding,
) -> Arc<pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission> {
    let pietto_exec::py::ArtifactFields::Compiled(compiled) = binding.artifact.fields() else {
        panic!("a compiled binding")
    };
    compiled.request.clone()
}

#[test]
fn signed_minimum_stays_inline_when_an_ordinary_slot_binds_the_same_value() {
    let min = i128::from(i64::MIN);
    for target in ["postgres", "mysql"] {
        let source = product_source(target).replace(
            "renamed = id",
            &format!("minimum = {min}\n        renamed = 1"),
        );
        let live = template_with(Some(&source), target, None, None);
        let sql = &live.artifact.fields().rendered().sql;
        assert!(
            std::str::from_utf8(sql)
                .expect("SQL")
                .contains(&min.to_string())
        );
        let root = round_trip(&live.artifact);
        let loaded = prepare_compiled_template(&root, &supported()).expect("loaded template");
        for template in [&live, &loaded] {
            assert_eq!(template.slots.len(), 1, "{target}");
            let bound = bind_one(template, int(min)).expect("bind signed minimum");
            assert_eq!(&bound.artifact.fields().rendered().sql, sql, "{target}");
            assert!(
                matches!(bound.arguments.as_slice(), [PyValue::Int(n)] if *n == i64::MIN.into())
            );
            assert!(matches!(
                bind_one(template, int(min - 1)),
                Err(e) if e.message == "BINDING_VALUE:0:Int"
            ));
        }

        // Here the slot is valid, but negating its replacement would overflow.
        let negated = source.replace("renamed = 1", "renamed = -1");
        let live = template_with(Some(&negated), target, None, None);
        let root = round_trip(&live.artifact);
        let loaded = prepare_compiled_template(&root, &supported()).expect("loaded template");
        for template in [&live, &loaded] {
            assert!(bind_one(template, int(min + 1)).is_ok());
            assert!(matches!(
                bind_one(template, int(min)),
                Err(e) if e.message == "BINDING_INVALID"
            ));
        }
    }
}

/// tests/test_execution_compiled_source_free.py::test_all_bindable_tags_a_b_a_current_evidence
#[test]
fn test_all_bindable_tags_a_b_a_current_evidence() {
    let lone_surrogate = PyStr::from_code_points([0xD800]).expect("str");
    let seeds: [(&str, [PyValue; 3], Vec<PyValue>); 4] = [
        (
            "True",
            [
                PyValue::Bool(false),
                PyValue::Bool(true),
                PyValue::Bool(false),
            ],
            vec![int(0), int(1), PyValue::None],
        ),
        (
            "1",
            [int(-(1 << 63)), int((1 << 63) - 1), int(-(1 << 63))],
            vec![PyValue::Bool(true), PyValue::Float(1.0), PyValue::None],
        ),
        (
            "1.5",
            [
                PyValue::Float(-0.0),
                PyValue::Float(1.25),
                PyValue::Float(-0.0),
            ],
            vec![
                int(1),
                PyValue::Bool(true),
                PyValue::Float(f64::INFINITY),
                PyValue::Float(f64::NAN),
            ],
        ),
        (
            "\"seed\"",
            [string(""), string("雪é😀  ? %s $1"), string("")],
            // b"x" has no PyValue (a bytes value is `Other`), then None and "\ud800".
            vec![PyValue::Other, PyValue::None, PyValue::Str(lone_surrogate)],
        ),
    ];
    for target in ["postgres", "mysql"] {
        for (seed, values, bad) in &seeds {
            let at = format!("{target}-{seed}");
            let source =
                product_source(target).replace("renamed = id", &format!("renamed = {seed}"));
            let live = template_with(Some(&source), target, None, None);
            let expected: Vec<_> = (values.iter())
                .map(|v| bind_one(&live, v.clone()).expect("source binding"))
                .collect();
            let root = round_trip(&live.artifact);
            let loaded = prepare_compiled_template(&root, &supported()).expect("loaded template");
            let mut observed = Vec::new();
            for (value, reference) in values.iter().zip(&expected) {
                let bound = bind_one(&loaded, value.clone()).expect("compiled binding");
                assert_eq!(
                    format!("{:?}", bound.values),
                    format!("{:?}", reference.values),
                    "{at}"
                );
                assert_eq!(
                    format!("{:?}", bound.arguments),
                    format!("{:?}", reference.arguments),
                    "{at}"
                );
                observed.push(bound);
            }
            for value in bad {
                assert!(bind_one(&loaded, value.clone()).is_err(), "{at}: {value:?}");
            }
            // replace(old, verification=current.verification, plan=current.plan)
            let old: Arc<CompiledRequirementReport> = compiled_request(&observed[0])
                .report
                .clone()
                .expect("report");
            let current = compiled_request(&observed[1]);
            let forged = Arc::new(CompiledRequirementReport {
                verification: current.verification.clone(),
                plan: current.plan().clone(),
                entries: old.entries.clone(),
                links: old.links.clone(),
                by_family: old.by_family.clone(),
                by_subject: old.by_subject.clone(),
                by_definition: old.by_definition.clone(),
                by_stage: old.by_stage.clone(),
                by_input_use: old.by_input_use.clone(),
                proved: old.proved.clone(),
                enforcement_required: old.enforcement_required.clone(),
            });
            let refused = verify_compiled_requirement_report(
                &CompletionPortImpl,
                &forged,
                &current.verification,
            );
            let Err(error) = refused else {
                panic!("{at}: the grafted report verified")
            };
            // pytest.raises(ValueError): CompiledError is a ValueError.
            use pietto_project_base::_project::project_compiled_schema::SchemaError;
            match error {
                SchemaError::Compiled(_) => {}
                SchemaError::Python(class) | SchemaError::Raised(class, _) => {
                    assert!(
                        crate::forge::is_instance(class, "ValueError"),
                        "{at}: {class}"
                    )
                }
            }
        }
    }
}

/// tests/test_execution_compiled_source_free.py::test_actual_build_then_new_roots_and_text_rederivation
///
/// The derivation and emission halves (`derive_compiled_semantics` per supplied text, its
/// `BINDING_VALUE` refusal, `emit_compiled` reproducing the source build's SQL); the
/// `prepare_output` column-domain half is not ported (module note for the forbid half).
#[test]
fn test_actual_build_then_new_roots_and_text_rederivation() {
    use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
    let source = product_source("postgres").replace("renamed = id", "renamed = \"seed\"");
    let live = template_with(Some(&source), "postgres", None, None);
    let pietto_exec::py::ArtifactFields::Project(base) = live.artifact.fields() else {
        panic!("a live artifact")
    };
    let expected_sql = base.rendered.sql.clone();
    let loaded = round_trip(&live.artifact);
    let derive =
        |value: PyValue| derive_compiled_semantics(&CompletionPortImpl, &loaded, &[value], None);
    let a = derive(string("a")).expect("a");
    let b = derive(string("longer")).expect("longer");
    let again = derive(string("a")).expect("again");
    match derive(PyValue::Bool(true)) {
        Err(SchemaError::Compiled(error)) => {
            assert!(error.0.contains("BINDING_VALUE"), "{}", error.0)
        }
        Err(SchemaError::Python(class) | SchemaError::Raised(class, _)) => panic!("raised {class}"),
        Ok(_) => panic!("(True,) derived"),
    }
    for (result, expected) in [(&a, 1), (&b, 6), (&again, 1)] {
        let literals: Vec<_> = (result.facts.iter())
            .filter(|f| {
                f.address.kind == "literal"
                    && matches!(&f.value, PyValue::Str(s) if s.as_str() == Some("a") || s.as_str() == Some("longer"))
            })
            .collect();
        assert_eq!(literals.len(), 1);
        let realization = literals[0].realization.as_ref().expect("realization");
        assert_eq!(
            format!("{:?}", realization.domain.get("max_characters")),
            format!("{:?}", Some(Value::Int(PyInt::from(expected))))
        );
    }
    assert!(!Arc::ptr_eq(&a, &b) && !Arc::ptr_eq(&a, &again));
    assert_eq!(format!("{:?}", a.values), format!("{:?}", [string("a")]));
    assert_eq!(
        format!("{:?}", b.values),
        format!("{:?}", [string("longer")])
    );
    for supplied in ["a", "longer", "a"] {
        let (artifact, _) =
            emit_compiled(&loaded, &[string(supplied)], None, &ExecArtifactPortImpl)
                .unwrap_or_else(|_| panic!("emit_compiled({supplied})"));
        assert_eq!(artifact.rendered.sql, expected_sql, "{supplied}");
    }
}
