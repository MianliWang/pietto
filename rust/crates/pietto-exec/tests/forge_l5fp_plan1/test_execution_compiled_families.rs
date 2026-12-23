//! `tests/test_execution_compiled_families.py`: the guarded rows (pietto-exec's preparation,
//! program, template and native guard over a compiled replay). The project of each case is the
//! guard manifest's line in `tests/fixtures/guard_preparation.jsonl` (`guard_fixture`), but for
//! the cases `fixtures/forge_l5fp_plan1/closure.json` holds as the test builds them
//! (`stage2/prep/l5fp-plan1/dump_closure.py`, 0.2.3 oracle): the `imported_reexport*` records with
//! `{target}` substituted, the `seven_*` projects (`seven_artifact`) and the `refined` case names.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_scalar_meaning::acquire_scalar_meaning;
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_cli::_prepare_emission_context;
use pietto_exec::_project::project_execution_source::requirement_state;
use pietto_exec::_project::project_execution_template::bind_values;
use pietto_exec::_project::project_guard_preparation::{
    CompiledGuardedArtifact, CompiledPendingGuardScope, GuardedPreparation,
    prepare_compiled_guarded, prepare_guarded_output, prepare_guarded_request,
    prepare_guarded_template,
};
use pietto_exec::_project::project_guard_program::{
    GuardProgram, prepare_program, pure_static_proofs, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_verification::verify_native_guard;
use pietto_exec::_project::project_refinement::{
    RefinedQuery, TieRefinement, prepare_compiled_refinement, prepare_refinement,
};
use pietto_exec::_project::project_refinement_rendering::render;
use pietto_exec::_project::project_refinement_verification::verify_native;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PendingGuardScopeOrCompiledPendingGuardScope as Scope,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pietto_results::_project::project_result_output::Column;
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{artifact as outcome_artifact, capabilities, project, supported};
use crate::guard_fixture::{edited, prepared};

/// `(o.request.scope.value, o.assessment.state.value, len(o.proofs), len(o.joins))` of each
/// obligation of the preparation's scope.
fn obligations(preparation: &GuardedPreparation) -> Vec<(String, String, usize, usize)> {
    match &preparation.scope {
        Scope::PendingGuardScope(scope) => (scope.obligations.iter())
            .map(|o| {
                let (scope, state) = (&o.request.scope, &o.assessment.state);
                (
                    format!("{scope:?}"),
                    format!("{state:?}"),
                    o.proofs.len(),
                    o.joins.len(),
                )
            })
            .collect(),
        Scope::CompiledPendingGuardScope(scope) => (scope.obligations.iter())
            .map(|o| {
                let (scope, state) = (&o.request.scope, &o.assessment.state);
                (
                    format!("{scope:?}"),
                    format!("{state:?}"),
                    o.proofs.len(),
                    o.joins.len(),
                )
            })
            .collect(),
    }
}

fn proofs(program: &GuardProgram) -> Vec<usize> {
    (program.subjects.iter())
        .map(|subject| pure_static_proofs(program, subject).len())
        .collect()
}

/// The manifest's (line, name, target) cases the test parametrizes: every line but a
/// `postgres_only` case's MySQL one (the line whose preparation the oracle refused, `error`).
fn cases() -> Vec<(usize, String, String)> {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(manifest.join("tests/fixtures/guard_preparation.jsonl"))
        .expect("guard_preparation.jsonl");
    (text.lines().enumerate())
        .filter_map(|(index, line)| {
            let line = loads(&PyStr::from(line), &mut Hooks::default()).expect("a line");
            let field = |key| crate::s(crate::get(&line, key).expect(key));
            (crate::get(&line, "error").is_none()).then(|| (index, field("name"), field("target")))
        })
        .collect()
}

/// `fixtures/forge_l5fp_plan1/closure.json`.
fn closure() -> Value {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let text =
        std::fs::read_to_string(manifest.join("tests/fixtures/forge_l5fp_plan1/closure.json"))
            .expect("closure.json");
    loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("closure.json")
}

fn items<'a>(closure: &'a Value, key: &str) -> &'a [Value] {
    match crate::get(closure, key) {
        Some(Value::Array(items)) => items,
        _ => panic!("closure.json {key}"),
    }
}

/// `case_preparation`'s `seven_artifact` route: `build_neutral` of the dumped project (the owner
/// `result`, `preserve_literals`), `acquire_scalar_meaning`, `emit_project_sql` with that meaning,
/// then `prepare_guarded_request(artifact.request)`.
fn seven(entry: &Value, at: &str) -> Arc<GuardedPreparation> {
    let Some(Value::Object(files)) = crate::get(entry, "files") else {
        panic!("{at}: files")
    };
    let files: Vec<(String, String)> = (files.iter())
        .map(|(name, text)| match name {
            pyvalue::json::Key::Str(name) => {
                (name.as_str().expect("utf-8").to_owned(), crate::s(text))
            }
            _ => panic!("{at}: a file name"),
        })
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let contract = crate::s(crate::get(entry, "contract").expect("contract"));
    let root = project(&files);
    std::fs::write(root.join("contract.json"), &contract).expect("contract");
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("{at}: no emission context")
    };
    let (ast, completed) = (&context.ast, &context.completed);
    let ir = build_project_query_block_ir(completed, ast).expect("IR");
    let bundle = verify_project_query_block_ir(&ir, ast)
        .and_then(|verified| build_project_query_block_ir_analysis_bundle(&verified))
        .expect("bundle");
    let owner = (ir.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("result");
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    let plan = build_project_sql_plan(ast, completed, &bundle, owner, policy).expect("plan");
    let checked = verify_project_sql_plan(ast, &plan, completed, &bundle, owner, policy, None)
        .expect("verified");
    assert!(checked.verified(), "{at}: build_neutral");
    let meaning = acquire_scalar_meaning(ast, &checked).unwrap_or_else(|e| panic!("{at}: {e:?}"));
    let outcome = emit_project_sql(ast, &checked, contract.as_bytes(), None, Some(meaning));
    assert_eq!(outcome.status, "VERIFIED", "{at}: {:?}", outcome.blockers);
    let artifact = outcome_artifact(&outcome);
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("{at}: a live artifact")
    };
    let sql = crate::s(crate::get(entry, "sql").expect("sql"));
    assert_eq!(base.rendered.sql, sql.as_bytes(), "{at}: the oracle's SQL");
    prepare_guarded_request(ast, &base.request)
        .unwrap_or_else(|e| panic!("{at}: prepare_guarded_request {:?}", e.category))
}

/// The test module's `_compare_refined_structure(reference, observed)`.
fn compare_refined_structure(reference: &RefinedQuery, observed: &RefinedQuery, at: &str) {
    let descriptors = |query: &RefinedQuery| {
        (query.sources.iter())
            .map(|source| {
                let state = requirement_state(Some(source)).expect("a requirement state");
                (state.2, state.3, state.4)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        descriptors(observed),
        descriptors(reference),
        "{at}: sources"
    );
    assert_eq!(observed.units.len(), reference.units.len(), "{at}: units");
    let units = |query: &RefinedQuery| {
        (query.units.iter())
            .map(|u| {
                let unit = (u.address, u.dependencies.clone(), u.coordinates.clone());
                (
                    unit,
                    u.order_coordinates.clone(),
                    u.directions.clone(),
                    u.capacity.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(units(observed), units(reference), "{at}: unit structure");
    let columns = |query: &RefinedQuery| {
        (query.output.columns.iter())
            .map(|column| {
                // Python reads `c.realization.tag`: a nested column (no realization) raises there.
                let Column::Output(c) = column else {
                    panic!("{at}: a nested output column")
                };
                let r = c.realization.as_ref().expect("a realization");
                let (storage, domain) = (format!("{:?}", r.storage), format!("{:?}", r.domain));
                (
                    c.ordinal,
                    c.label.clone(),
                    r.tag.clone(),
                    storage,
                    domain,
                    format!("{:?}", r.nullable),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        columns(observed),
        columns(reference),
        "{at}: output columns"
    );
    let erasure = |query: &RefinedQuery| query.erasure.iter().map(|(i, _)| *i).collect::<Vec<_>>();
    assert_eq!(erasure(observed), erasure(reference), "{at}: erasure");
    let native = render(&observed.statement, &observed.original, &[], None, None)
        .unwrap_or_else(|e| panic!("{at}: render {e:?}"));
    let verdict = verify_native(&native, observed, None, None, None)
        .unwrap_or_else(|e| panic!("{at}: verify_native {e:?}"));
    assert!(verdict.is_empty(), "{at}: verify_native == ()");
}

/// tests/test_execution_compiled_families.py::test_original_guard_preparation_closure
///
/// The 105 (case, target) pairs of the manifest; the 5 `refined` cases (10 pairs) take the
/// refinement branch.
#[test]
fn test_original_guard_preparation_closure() {
    let cases = cases();
    assert_eq!(cases.len(), 105);
    let closure = closure();
    let named = |value: &Value| {
        let field = |key| crate::s(crate::get(value, key).expect(key));
        (field("name"), field("target"))
    };
    let refined_cases: Vec<String> = items(&closure, "refined").iter().map(crate::s).collect();
    assert_eq!(refined_cases.len(), 5);
    let check = || Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let (mut imported_seen, mut seven_seen, mut refined_seen) = (0, 0, 0);
    for (index, name, target) in cases {
        let at = format!("{index} {name} {target}");
        let record = (items(&closure, "imported").iter().map(crate::s)).find(|text| {
            let record = loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("record");
            named(&record) == (name.clone(), target.clone())
        });
        let entry =
            (items(&closure, "seven").iter()).find(|e| named(e) == (name.clone(), target.clone()));
        let original = match (record, entry) {
            (Some(record), _) => {
                imported_seen += 1;
                edited(index, &name, &target, "-closure", |_| record.clone())
            }
            (None, Some(entry)) => {
                seven_seen += 1;
                seven(entry, &at)
            }
            (None, None) => prepared(index, &name, &target),
        };
        let source_refinement = refined_cases.contains(&name).then(|| {
            refined_seen += 1;
            let output = prepare_guarded_output(&original, None)
                .unwrap_or_else(|_| panic!("{at}: prepare_guarded_output"));
            prepare_refinement(
                &original.artifact,
                &capabilities(&original.artifact, 1),
                &Arc::new(TieRefinement::default()),
                Some(output),
                None,
            )
            .unwrap_or_else(|e| panic!("{at}: prepare_refinement {e:?}"))
        });
        let ArtifactFields::Project(base) = original.artifact.fields() else {
            panic!("{at}: a live artifact")
        };
        let values: Vec<PyValue> = (base.fixed_values.iter())
            .map(|f| (&f.value).into())
            .collect();
        let built = build_compiled(
            &base.arena,
            base,
            Some(&original),
            source_refinement.as_ref(),
            &ExecArtifactPortImpl,
            supported(),
            check(),
        )
        .unwrap_or_else(|e| panic!("{at}: build_compiled {e:?}"));
        let root = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            &supported(),
            check(),
            &ExecArtifactPortImpl,
        )
        .unwrap_or_else(|e| panic!("{at}: load_compiled {e:?}"));
        let (lowered, scope) = emit_compiled(&root, &values, None, &ExecArtifactPortImpl)
            .unwrap_or_else(|e| panic!("{at}: emit_compiled {e:?}"));
        let (obligations_, enforcement) = scope.unwrap_or_else(|| panic!("{at}: a guarded root"));
        let sql = lowered.rendered.sql.clone();
        let guard_scope = Arc::new(CompiledPendingGuardScope {
            request: lowered.request.clone(),
            obligations: obligations_,
            enforcement,
        });
        let artifact = Artifact::CompiledGuardedArtifact(Arc::new(CompiledGuardedArtifact {
            base: lowered,
            guard_scope,
        }));
        let candidate = prepare_compiled_guarded(&artifact)
            .unwrap_or_else(|e| panic!("{at}: prepare_compiled_guarded {e:?}"));
        let program = |p: &Arc<GuardedPreparation>, binding, refinement| {
            prepare_program(p, binding, refinement)
                .unwrap_or_else(|e| panic!("{at}: prepare_program {e:?}"))
        };
        let reference = program(&original, None, None);
        let mut observed = program(&candidate, None, None);
        assert_eq!(sql, base.rendered.sql, "{at}: SQL");
        assert_eq!(
            observed.subjects.len(),
            reference.subjects.len(),
            "{at}: subjects"
        );
        assert_eq!(
            proofs(&observed),
            proofs(&reference),
            "{at}: pure static proofs"
        );
        assert_eq!(
            obligations(&candidate),
            obligations(&original),
            "{at}: obligations"
        );
        let template = prepare_guarded_template(&candidate)
            .unwrap_or_else(|e| panic!("{at}: prepare_guarded_template {e:?}"));
        assert_eq!(template.slots.len(), values.len(), "{at}: zip(strict=True)");
        let pairs: Vec<_> = (template.slots.iter().cloned())
            .zip(values.iter().cloned())
            .collect();
        let rebound = bind_values(&template, &pairs, None)
            .unwrap_or_else(|e| panic!("{at}: bind_values {e:?}"));
        let guarded = rebound
            .guarded
            .clone()
            .unwrap_or_else(|| panic!("{at}: rebound.guarded"));
        let ArtifactFields::Compiled(rebound_base) = rebound.artifact.fields() else {
            panic!("{at}: a compiled rebound artifact")
        };
        assert_eq!(rebound_base.rendered.sql, sql, "{at}: rebound SQL");
        assert_eq!(
            program(&guarded, Some(rebound.clone()), None)
                .subjects
                .len(),
            reference.subjects.len(),
            "{at}: rebound subjects"
        );
        if let Some(source_refinement) = &source_refinement {
            let refined = prepare_compiled_refinement(
                &rebound.artifact,
                Some(rebound.clone()),
                Some(&guarded),
            )
            .unwrap_or_else(|e| panic!("{at}: prepare_compiled_refinement {e:?}"));
            compare_refined_structure(source_refinement, &refined, &at);
            observed = program(&guarded, Some(rebound.clone()), Some(refined));
        }
        if (observed.subjects.iter()).any(|s| pure_static_proofs(&observed, s).is_empty()) {
            let statement = statement_for(&observed, "guard", None)
                .unwrap_or_else(|e| panic!("{at}: statement_for {e:?}"));
            let native =
                render_guard(&statement).unwrap_or_else(|e| panic!("{at}: render_guard {e:?}"));
            verify_native_guard(&native)
                .unwrap_or_else(|e| panic!("{at}: verify_native_guard {e:?}"));
        }
    }
    assert_eq!((imported_seen, seven_seen, refined_seen), (4, 8, 10));
}

/// tests/test_execution_compiled_families.py::test_a_join_onto_a_materialized_input_replays_its_single_match_as_live
///
/// The 36 (target, name) cases of `fixtures/forge_l5fp_plan1/materialized.json`
/// (`stage2/prep/l5fp-plan1/dump_materialized.py`, 0.2.3 oracle): `planned(...)`'s project as
/// guard_fixture's record, `prepare_guarded` -> `build_compiled(guarded=)` -> `load_compiled` ->
/// `emit_compiled(())`; the candidate renders the guarded artifact's SQL (the oracle's); the
/// source and replayed single-match states are the oracle's (the requested match proved, a
/// later unmatched JOIN unproved and guarded); `_compare_requirements`: the compiled report's
/// entry tuples (count and SHA-256 of their compact JSON), its links and the original
/// requirement rules are the oracle's (whose compiled and source sides are equal).
#[test]
fn test_a_join_onto_a_materialized_input_replays_its_single_match_as_live() {
    use pietto_plan::_project::project_sql_plan_requirements::CompiledSemanticReference;
    use pietto_project_base::_project::project_compiled_schema::Value as Compiled;
    use pyvalue::PyInt;
    use pyvalue::json::{DumpsOptions, dumps};

    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let text =
        std::fs::read_to_string(manifest.join("tests/fixtures/forge_l5fp_plan1/materialized.json"))
            .expect("materialized.json");
    let cases = loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("json");
    let Value::Array(cases) = cases else {
        panic!("a list of cases")
    };
    assert_eq!(cases.len(), 36);
    let compact = |value: &Value| {
        let options = DumpsOptions {
            ensure_ascii: false,
            sort_keys: false,
            allow_nan: true,
            compact: true,
        };
        let text = dumps(value, &options).expect("dumps");
        text.as_str().expect("utf-8").to_owned()
    };
    let int = |n: i64| Value::Int(PyInt::from(n));
    let str_ = |s: &str| Value::Str(PyStr::from(s));
    let r = |r: &CompiledSemanticReference| Value::Array(vec![str_(&r.kind), int(r.position)]);
    let refs = |items: &[Arc<CompiledSemanticReference>]| {
        Value::Array(items.iter().map(|i| r(i)).collect())
    };
    let location = |value: &Compiled| match value {
        Compiled::Tuple(items) => Value::Array(
            (items.iter())
                .map(|item| match item {
                    Compiled::Str(s) => str_(s),
                    Compiled::Int(n) => int(*n),
                    other => panic!("a location part {other:?}"),
                })
                .collect(),
        ),
        other => panic!("a location {other:?}"),
    };
    let check = || Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    for (number, case) in cases.iter().enumerate() {
        let field = |key| crate::get(case, key).unwrap_or_else(|| panic!("{key}"));
        let record = crate::s(field("record"));
        let parsed = loads(&PyStr::from(record.as_str()), &mut Hooks::default()).expect("record");
        let name = crate::s(crate::get(&parsed, "name").expect("name"));
        let target = crate::s(crate::get(&parsed, "target").expect("target"));
        let at = format!("{number} {target} {name}");
        let guarded = edited(
            0,
            &name,
            &target,
            &format!("-materialized-{number}"),
            |_| record.clone(),
        );
        let ArtifactFields::Project(base) = guarded.artifact.fields() else {
            panic!("{at}: a live artifact")
        };
        assert_eq!(
            base.rendered.sql,
            crate::s(field("sql")).as_bytes(),
            "{at}: the oracle's SQL"
        );
        let built = build_compiled(
            &base.arena,
            base,
            Some(&guarded),
            None,
            &ExecArtifactPortImpl,
            supported(),
            check(),
        )
        .unwrap_or_else(|e| panic!("{at}: build_compiled {e:?}"));
        let root = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            &supported(),
            check(),
            &ExecArtifactPortImpl,
        )
        .unwrap_or_else(|e| panic!("{at}: load_compiled {e:?}"));
        let (candidate, _) = emit_compiled(&root, &[], None, &ExecArtifactPortImpl)
            .unwrap_or_else(|e| panic!("{at}: emit_compiled {e:?}"));
        assert_eq!(candidate.rendered.sql, base.rendered.sql, "{at}: replay");

        let state = |state: &str, proofs: usize, required: bool| {
            Value::Array(vec![
                str_(state),
                int(i64::try_from(proofs).expect("a count")),
                Value::Bool(required),
            ])
        };
        let source_states = Value::Array(
            (base.request.plan().expect("a plan").single_matches.iter())
                .map(|i| {
                    let a = &i.assessment;
                    state(
                        a.state.value(),
                        a.proofs.len(),
                        i.downstream_enforcement_required,
                    )
                })
                .collect(),
        );
        let replayed_states = Value::Array(
            (candidate.request.plan().single_matches.iter())
                .map(|i| {
                    let a = &i.assessment;
                    state(
                        a.state.value(),
                        a.proofs.len(),
                        i.downstream_enforcement_required,
                    )
                })
                .collect(),
        );
        let expected = compact(field("states"));
        let Value::Array(states) = field("states") else {
            panic!("{at}: states")
        };
        let unproved = compact(&state("legal_unproved", 0, true));
        if matches!(field("unfixed"), Value::Bool(true)) {
            assert_eq!(compact(states.last().expect("a match")), unproved, "{at}");
        } else {
            let mut wanted = vec![state("proved", 1, false)];
            if name == "chain_local" {
                wanted.push(state("legal_unproved", 0, true));
            }
            assert_eq!(expected, compact(&Value::Array(wanted)), "{at}");
        }
        assert_eq!(compact(&source_states), expected, "{at}: source states");
        assert_eq!(compact(&replayed_states), expected, "{at}: replayed states");

        // `_compare_requirements(guarded.artifact, candidate)`'s compiled side.
        let report = candidate
            .request
            .report
            .clone()
            .expect("a requirement report");
        let entries = Value::Array(
            (report.entries.iter())
                .map(|e| {
                    let origin = &e.origin;
                    Value::Array(vec![
                        int(e.position),
                        str_(e.family.value()),
                        e.subkind.value().map_or(Value::Null, str_),
                        r(&e.r#ref),
                        r(&e.subject),
                        r(&e.scope.definition),
                        refs(&e.scope.stages),
                        refs(&e.scope.input_uses),
                        r(&origin.r#ref),
                        r(&origin.subject),
                        str_(origin.role.value()),
                        str_(origin.provenance.value()),
                        Value::Array(vec![
                            int(origin.owner.module_position),
                            int(origin.owner.declaration_position),
                        ]),
                        refs(&origin.antecedents),
                        location(&origin.location),
                    ])
                })
                .collect(),
        );
        let canonical = compact(&entries);
        let digest = pyvalue::hashlib::sha256_hexdigest(canonical.as_bytes());
        let wanted = compact(field("entries"));
        let found = compact(&Value::Array(vec![
            int(i64::try_from(report.entries.len()).expect("a count")),
            str_(&digest),
        ]));
        if found != wanted && number == 0 {
            eprintln!("{at}: entries {canonical}");
        }
        assert_eq!(found, wanted, "{at}: requirement entries");
        let links = Value::Array(
            (report.links.iter())
                .map(|l| {
                    Value::Array(vec![
                        int(l.position),
                        str_(l.kind.value()),
                        int(l.source.position),
                        int(l.target.position),
                    ])
                })
                .collect(),
        );
        assert_eq!(compact(&links), compact(field("links")), "{at}: links");
        let rules = Value::Array(
            (candidate.original_requirements.iter())
                .map(|r| str_(&r.rule))
                .collect(),
        );
        assert_eq!(compact(&rules), compact(field("rules")), "{at}: rules");
    }
}
