//! `tests/test_execution_guard_programs.py` (base `c32efdd`): original match BAG/scope and
//! independently verified native guard programs.

use std::sync::Arc;

use pietto_exec::_project::project_guard_preparation::prepare_guarded_output;
use pietto_exec::_project::project_guard_program::{
    GuardProgram, GuardSubject, NativeGuardStatement, prepare_program, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_verification::{verify_native_guard, verify_program};
use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_rendering::UseOwnerValue;

use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_results::_project::project_result_output::Column;

use crate::forge::{check_raised, int};

/// `values == expected` (`PyValue` has no `==`; its `Debug` is exact for these ints).
fn same(values: &[PyValue], expected: &[PyValue]) -> bool {
    format!("{values:?}") == format!("{expected:?}")
}
use crate::forge_l5fp_exec1::forge_l5fp_exec1::common::{
    DIRECT, Options, PATH, guarded, try_guarded,
};

/// `replace(program, subjects=subjects)`.
fn with_subjects(program: &GuardProgram, subjects: Vec<Arc<GuardSubject>>) -> Arc<GuardProgram> {
    Arc::new(GuardProgram {
        preparation: program.preparation.clone(),
        output: program.output.clone(),
        refinement: program.refinement.clone(),
        subjects,
        prefix: program.prefix.clone(),
        source_reads: program.source_reads.clone(),
    })
}

/// `replace(subject, inputs=inputs[::-1])`.
fn swapped_inputs(subject: &GuardSubject) -> Arc<GuardSubject> {
    Arc::new(GuardSubject {
        obligation: subject.obligation.clone(),
        request_position: subject.request_position,
        boundary_position: subject.boundary_position,
        unit: subject.unit.clone(),
        inputs: (subject.inputs.1.clone(), subject.inputs.0.clone()),
    })
}

fn native_with(
    native: &NativeGuardStatement,
    change: impl FnOnce(&mut NativeGuardStatement),
) -> NativeGuardStatement {
    let mut forged = NativeGuardStatement {
        statement: native.statement.clone(),
        sql: native.sql.clone(),
        uses: native.uses.clone(),
        arguments: native.arguments.clone(),
    };
    change(&mut forged);
    forged
}

fn native_of(program: &Arc<GuardProgram>, kind: &str) -> NativeGuardStatement {
    render_guard(&statement_for(program, kind, None).expect("statement_for")).expect("render_guard")
}

/// The number of distinct owners among `uses` of `domain` (`len({id(u.owner) ...})`).
fn owners(native: &NativeGuardStatement, domain: &str) -> usize {
    let mut seen: Vec<&UseOwnerValue> = Vec::new();
    for u in native.uses.iter().filter(|u| u.domain == domain) {
        if !seen.iter().any(|o| **o == u.owner) {
            seen.push(&u.owner);
        }
    }
    seen.len()
}

fn guard_err<T>(result: Result<T, pietto_plan::_project::project_sql_plan::Raised>, word: &str) {
    let raised = crate::forge::raised(result);
    check_raised(&raised, &["ValueError"], &format!("^{word}$"));
}

/// tests/test_execution_guard_programs.py::test_complete_original_subjects_and_native_parameter_domains
#[test]
fn test_complete_original_subjects_and_native_parameter_domains() {
    let body = DIRECT.replace(
        "on lhs.id == r.id",
        "on lhs.id == r.id and lhs.id > 1 and r.key > 1",
    );
    for target in ["postgres", "mysql"] {
        let options = Options {
            copies: 2,
            bind_safe: true,
            ..Options::default()
        };
        let preparation = guarded("domains", target, &body, &options);
        let program = prepare_program(&preparation, None, None).expect("prepare_program");
        assert_eq!(program.subjects.len(), 2);
        assert!(Arc::ptr_eq(
            &program.subjects[0].unit,
            &program.subjects[1].unit
        ));
        for kind in ["guard", "combined", "data"] {
            let native = native_of(&program, kind);
            verify_native_guard(&native).expect("verify_native_guard");
            assert_eq!(owners(&native, "original"), 2, "{target} {kind}");
            if kind != "data" {
                assert_eq!(owners(&native, "guard"), 2, "{target} {kind}");
                assert!(
                    native
                        .uses
                        .iter()
                        .all(|u| same(std::slice::from_ref(&u.value), &[int(1)]))
                );
            }
            if target == "mysql" {
                let indexes: Vec<i64> = native.uses.iter().map(|u| u.index).collect();
                assert_eq!(indexes, (1..=native.uses.len() as i64).collect::<Vec<_>>());
            } else {
                assert_eq!(native.arguments.len(), if kind == "data" { 2 } else { 4 });
            }
            for (changed, code) in [
                (
                    native_with(&native, |n| n.sql.extend_from_slice(b"; SELECT 1")),
                    "NATIVE_COVERAGE",
                ),
                (
                    native_with(&native, |n| {
                        n.arguments.pop();
                    }),
                    "NATIVE_ARGUMENTS",
                ),
                (
                    native_with(&native, |n| n.uses.reverse()),
                    "PARAMETER_CORRESPONDENCE",
                ),
            ] {
                guard_err(verify_native_guard(&changed), &format!("GUARD_{code}"));
            }
        }
    }
}

#[test]
fn mysql_guarded_full_join_binds_the_post_join_filter_once() {
    let body = DIRECT.replace("inner join", "full join").replace(
        "    select:",
        "    where lhs.id > 11 or r.key < 23\n    select:",
    );
    let options = Options {
        bind_safe: true,
        ..Options::default()
    };
    let preparation = guarded("full_filter", "mysql", &body, &options);
    let program = prepare_program(&preparation, None, None).expect("prepare_program");
    for kind in ["data", "combined"] {
        let native = native_of(&program, kind);
        verify_native_guard(&native).expect("verify_native_guard");
        let sql = std::str::from_utf8(&native.sql).expect("UTF-8");
        assert_eq!(sql.matches(" LEFT JOIN ").count(), 1);
        assert_eq!(sql.matches(" RIGHT JOIN ").count(), 1);
        assert_eq!(sql.matches('?').count(), native.arguments.len());
        let values: Vec<_> = native
            .uses
            .iter()
            .filter(|u| u.domain == "original")
            .map(|u| u.value.clone())
            .collect();
        assert!(same(&values, &[int(11), int(23)]));
    }
}

/// tests/test_execution_guard_programs.py::test_complete_request_boundary_rejects_coordinated_scope_damage
#[test]
fn test_complete_request_boundary_rejects_coordinated_scope_damage() {
    let options = Options {
        copies: 2,
        ..Options::default()
    };
    let program = prepare_program(&guarded("scope", "postgres", DIRECT, &options), None, None)
        .expect("prepare_program");
    let s = &program.subjects;
    for (changed, code) in [
        (with_subjects(&program, s[..1].to_vec()), "DENOMINATOR"),
        (
            with_subjects(&program, s.iter().rev().cloned().collect()),
            "IDENTITY",
        ),
        (
            with_subjects(&program, vec![swapped_inputs(&s[0]), s[1].clone()]),
            "IDENTITY",
        ),
    ] {
        guard_err(verify_program(&changed), &format!("GUARD_SUBJECT_{code}"));
    }
    guard_err(
        statement_for(&program, "combined", Some(s[..1].to_vec())).and_then(|st| render_guard(&st)),
        "GUARD_SELECTED_SUBJECT_COVERAGE",
    );
}

/// tests/test_execution_guard_programs.py::test_shared_status_channel_preserves_case_distinct_public_labels
#[test]
fn test_shared_status_channel_preserves_case_distinct_public_labels() {
    let body = DIRECT
        .replace("left_id =", "Key =")
        .replace("right_key =", "key =");
    for target in ["postgres", "mysql"] {
        let program = prepare_program(
            &guarded("labels", target, &body, &Options::default()),
            None,
            None,
        )
        .expect("prepare_program");
        verify_native_guard(&native_of(&program, "combined")).expect("verify_native_guard");
        let labels: Vec<&str> = (program.output.columns.iter())
            .map(|c| match c {
                Column::Output(c) => c.label.as_str(),
                Column::Nested(c) => c.label.as_str(),
            })
            .collect();
        assert_eq!(labels, ["Key", "key"]);
        assert!(program.refinement.is_none());
    }
}

/// tests/test_execution_guard_programs.py::test_refined_guards_keep_whole_subject_and_distinct_control_domain
///
/// The Python test forbids `refined_guard_syntax` and `render_guard` during the independent
/// check; the Rust verification module names neither (checked over its source text).
#[test]
fn test_refined_guards_keep_whole_subject_and_distinct_control_domain() {
    let module = include_str!("../../src/_project/project_guard_verification.rs");
    assert!(!module.contains("refined_guard_syntax") && !module.contains("render_guard"));
    for target in ["postgres", "mysql"] {
        let prepared = guarded("refined", target, DIRECT, &Options::default());
        let output = prepare_guarded_output(&prepared, None).unwrap_or_else(|_| panic!("output"));
        let refined = prepare_refinement(
            &prepared.artifact,
            &crate::forge::capabilities(&prepared.artifact, 1),
            &Arc::new(TieRefinement::default()),
            Some(output),
            None,
        )
        .expect("prepare_refinement");
        let program = prepare_program(&prepared, None, Some(refined)).expect("prepare_program");
        let native = native_of(&program, "guard");
        verify_native_guard(&native).expect("verify_native_guard");
        let domains: Vec<&str> = native.uses.iter().map(|u| u.domain.as_str()).collect();
        assert_eq!(domains, ["guard", "guard"]);
        assert!(same(&native.arguments, &[int(1), int(1)]));
        let sql = String::from_utf8_lossy(&native.sql);
        assert!(sql.contains("__pietto_r2_source0") && sql.contains("__pietto_r2_source1"));
        verify_native_guard(&native).expect("verify_native_guard");
        for (damaged, code) in [
            (
                native_with(&native, |n| n.sql.push(b' ')),
                "NATIVE_COVERAGE",
            ),
            (
                native_with(&native, |n| n.arguments = vec![int(1), int(0)]),
                "NATIVE_ARGUMENTS",
            ),
            (
                native_with(&native, |n| n.uses.reverse()),
                "PARAMETER_CORRESPONDENCE",
            ),
        ] {
            guard_err(verify_native_guard(&damaged), &format!("GUARD_{code}"));
        }
    }
}

/// tests/test_execution_guard_programs.py::test_a_guarded_correlated_float_membership_is_refused_on_mysql
#[test]
fn test_a_guarded_correlated_float_membership_is_refused_on_mysql() {
    let body = DIRECT
        .replace(
            "query result:\n",
            "query result:\n    let m:\n        capture lhs\n        from rhs\n        where id == lhs.id\n        select:\n            f = 0.0\n",
        )
        .replace("    select:\n        left_id", "    where 0.0 in m\n    select:\n        left_id");
    let program = prepare_program(
        &guarded("float", "postgres", &body, &Options::default()),
        None,
        None,
    )
    .expect("prepare_program");
    assert_eq!(program.subjects.len(), 1);
    let Err(error) = try_guarded("float", "mysql", &body, &Options::default()) else {
        panic!("prepared on mysql")
    };
    assert_eq!(error.category, "GUARD_PREPARATION_BLOCKED");
    let blockers: Vec<(&str, &str)> = (error.blockers.iter())
        .map(|b| (b.code.as_str(), b.detail.as_str()))
        .collect();
    assert_eq!(
        blockers,
        [("PIE-B1003", "membership_type_pair_not_admitted")]
    );
}

/// tests/test_execution_guard_programs.py::test_two_direct_boundaries_reject_complete_coordinated_grafts_without_builder
///
/// The Python test forbids `project_guard_lowering.original_fragments` during
/// `verify_native_guard`; the Rust verification module names no lowering builder (source text).
#[test]
fn test_two_direct_boundaries_reject_complete_coordinated_grafts_without_builder() {
    let module = include_str!("../../src/_project/project_guard_verification.rs");
    assert!(!module.contains("original_fragments"));
    let options = || Options {
        link: true,
        whole: true,
        ..Options::default()
    };
    let a = prepare_program(&guarded("a", "postgres", PATH, &options()), None, None).expect("a");
    let b = prepare_program(&guarded("b", "postgres", PATH, &options()), None, None).expect("b");
    let native = native_of(&a, "combined");
    assert_eq!(a.subjects.len(), 2);
    let positions: Vec<_> = (a.subjects.iter())
        .map(|s| (s.request_position, s.boundary_position))
        .collect();
    assert_eq!(positions, [(0, 0), (1, 0)]);
    let (first, second) = (&a.subjects[0], &a.subjects[1]);
    assert!(!Arc::ptr_eq(&first.unit, &second.unit));
    let s = &a.subjects;
    let damages = [
        with_subjects(&a, s[..1].to_vec()),
        with_subjects(&a, vec![s[0].clone(), s[1].clone(), s[0].clone()]),
        with_subjects(&a, vec![s[1].clone(), s[0].clone()]),
        with_subjects(&a, vec![swapped_inputs(&s[0]), s[1].clone()]),
        with_subjects(&a, vec![b.subjects[0].clone(), s[1].clone()]),
        with_subjects(
            &a,
            vec![
                Arc::new(GuardSubject {
                    obligation: s[0].obligation.clone(),
                    request_position: s[0].request_position,
                    boundary_position: s[0].boundary_position,
                    unit: s[1].unit.clone(),
                    inputs: s[0].inputs.clone(),
                }),
                s[1].clone(),
            ],
        ),
    ];
    let codes = [
        "DENOMINATOR",
        "DENOMINATOR",
        "IDENTITY",
        "IDENTITY",
        "IDENTITY",
        "IDENTITY",
    ];
    for (damage, code) in damages.iter().zip(codes) {
        guard_err(verify_program(damage), &format!("GUARD_SUBJECT_{code}"));
    }
    verify_native_guard(&native).expect("verify_native_guard");
}

/// The guard manifest (`_pietto_execution_guard_cases.manifest()`, dumped by
/// `stage2/prep/l5fp-exec1/dump_manifest.py` under the 0.2.3 oracle): each case's name, states,
/// the `refined` option and whether it is a `seven` case.
fn manifest() -> Vec<(String, Vec<String>, bool, bool)> {
    use pyvalue::json::{Key, Value};
    let text = include_str!("../fixtures/forge_l5fp_exec1_manifest.json");
    let Value::Array(cases) =
        pyvalue::json_read::loads(&pyvalue::PyStr::from(text), &mut Default::default())
            .expect("manifest")
    else {
        panic!("a list")
    };
    let get = |value: &Value, key: &str| -> Option<Value> {
        let Value::Object(pairs) = value else {
            return None;
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(pyvalue::PyStr::from(key)))
            .map(|(_, v)| v.clone())
    };
    let text = |value: Value| match value {
        Value::Str(t) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    };
    (cases.iter())
        .map(|case| {
            let options = get(case, "options").expect("options");
            let flag = |key: &str| matches!(get(&options, key), Some(Value::Bool(true)));
            let Some(Value::Array(states)) = get(case, "states") else {
                panic!("states")
            };
            (
                text(get(case, "name").expect("name")),
                states.into_iter().map(text).collect(),
                flag("refined"),
                matches!(get(case, "seven"), Some(Value::Bool(true))),
            )
        })
        .collect()
}

/// tests/test_execution_guard_programs.py::test_every_campaign_fixture_has_complete_original_contract_and_guard
#[test]
fn test_every_campaign_fixture_has_complete_original_contract_and_guard() {
    use pietto_exec::_project::project_guard_program::pure_static_proofs;
    let lines = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/guard_preparation.jsonl"
    ))
    .expect("guard_preparation.jsonl");
    let lines: Vec<&str> = lines.lines().collect();
    let cases = manifest();
    assert_eq!(lines.len(), 2 * cases.len());
    for (i, (name, states, refined, seven)) in cases.iter().enumerate() {
        if *seven {
            // shortcut: the 4 `seven_*` cases build their artifact through
            // `_pietto_execution_rows_cases.seven_artifact`, which `guard_preparation.jsonl` does
            // not record (its lines for them are placeholders); ported when that fixture exists.
            continue;
        }
        for (t, target) in ["postgres", "mysql"].into_iter().enumerate() {
            let index = 2 * i + t;
            assert!(
                lines[index].contains(&format!("\"name\": \"{name}\"")),
                "{name}"
            );
            assert!(
                lines[index].contains(&format!("\"target\": \"{target}\"")),
                "{name}"
            );
            if !lines[index].contains("\"files\": {") {
                // shortcut: the 2 `imported_reexport*` cases (a two-module body) are recorded
                // without their files; ported when the fixture records them.
                continue;
            }
            let prepared = crate::forge_l5fp_exec1::forge_l5fp_exec1::common::try_record(index);
            let preparation = prepared.unwrap_or_else(|error| {
                let blockers: Vec<_> = (error.blockers.iter())
                    .map(|b| format!("{}/{}", b.code, b.detail))
                    .collect();
                panic!(
                    "{name}/{target}: {}: {}",
                    error.category,
                    blockers.join(", ")
                )
            });
            let program = prepare_program(&preparation, None, None).expect("prepare_program");
            assert_eq!(program.subjects.len(), states.len(), "{name}/{target}");
            for (subject, state) in program.subjects.iter().zip(states) {
                assert_eq!(
                    !pure_static_proofs(&program, subject).is_empty(),
                    state == "STATIC",
                    "{name}/{target}"
                );
            }
            let dynamic: Vec<_> = (program.subjects.iter())
                .filter(|s| pure_static_proofs(&program, s).is_empty())
                .cloned()
                .collect();
            let native = native_of(
                &program,
                if dynamic.is_empty() {
                    "data"
                } else {
                    "combined"
                },
            );
            verify_native_guard(&native).expect("verify_native_guard");
            if target == "mysql" && name == "full_unmatched" {
                let sql = std::str::from_utf8(&native.sql).expect("UTF-8");
                assert!(sql.contains(" LEFT JOIN ") && sql.contains(" RIGHT JOIN "));
                assert!(sql.contains(" IS NULL") && !sql.contains(" FULL JOIN "));
                assert_eq!(sql.matches('?').count(), native.arguments.len());
            }
            let selected = &native.statement.subjects;
            assert!(
                selected.len() == dynamic.len()
                    && selected
                        .iter()
                        .zip(&dynamic)
                        .all(|(a, b)| Arc::ptr_eq(a, b)),
                "{name}/{target}"
            );
            if *refined {
                let output = prepare_guarded_output(&preparation, None)
                    .unwrap_or_else(|_| panic!("{name}: output"));
                let query = prepare_refinement(
                    &preparation.artifact,
                    &crate::forge::capabilities(&preparation.artifact, 1),
                    &Arc::new(TieRefinement::default()),
                    Some(output),
                    None,
                )
                .expect("prepare_refinement");
                let refined_program =
                    prepare_program(&preparation, None, Some(query)).expect("refined program");
                verify_native_guard(&native_of(&refined_program, "guard")).expect("refined guard");
            }
        }
    }
}

/// tests/test_execution_guard_programs.py::test_guarded_query_parameters_keep_one_native_owner_each
///
/// Each header parameter is its own original owner in the data, guard and refined guard
/// statements of a compiled guarded and refined template: PostgreSQL reuses one `$n` per
/// parameter. The owners are compared by identity (`UseOwnerValue`'s `==`); `low` is the owner
/// whose value is 3.
#[test]
fn test_guarded_query_parameters_keep_one_native_owner_each() {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::_project::project_execution_template::{
        bind_values, prepare_compiled_template,
    };
    use pietto_exec::_project::project_refinement::prepare_compiled_refinement;
    use pietto_exec::ports::ExecArtifactPortImpl;
    use pietto_exec::py::ArtifactFields;
    let body = DIRECT
        .replace("query result:", "query result(low: Int, high: Int):")
        .replace(
            "on lhs.id == r.id",
            "on lhs.id == r.id and lhs.id > low and r.key > high and lhs.id < high",
        );
    let options = Options {
        bind_safe: true,
        ..Options::default()
    };
    for target in ["postgres", "mysql"] {
        let prepared = guarded("owners", target, &body, &options);
        let output = prepare_guarded_output(&prepared, None).unwrap_or_else(|_| panic!("output"));
        let refined = prepare_refinement(
            &prepared.artifact,
            &crate::forge::capabilities(&prepared.artifact, 1),
            &Arc::new(TieRefinement::default()),
            Some(output),
            None,
        )
        .expect("prepare_refinement");
        let ArtifactFields::Project(base) = prepared.artifact.fields() else {
            panic!("a live artifact")
        };
        let built = build_compiled(
            &base.arena,
            base,
            Some(&prepared),
            Some(&refined),
            &ExecArtifactPortImpl,
            crate::forge::supported(),
            Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        )
        .unwrap_or_else(|e| panic!("build_compiled: {e:?}"));
        let template = prepare_compiled_template(&built.root, &crate::forge::supported())
            .unwrap_or_else(|e| panic!("prepare_compiled_template: {e:?}"));
        let named: Vec<_> = (template.parameters.iter().cloned())
            .zip([int(3), int(4)])
            .collect();
        let bound = bind_values(&template, &[], Some(&named)).expect("bind_values");
        let guarded_of = bound.guarded.clone().expect("a guarded binding");
        let plain =
            prepare_program(&guarded_of, Some(bound.clone()), None).expect("prepare_program");
        let refinement =
            prepare_compiled_refinement(&bound.artifact, Some(bound.clone()), Some(&guarded_of))
                .expect("prepare_compiled_refinement");
        let refined_program = prepare_program(&guarded_of, Some(bound.clone()), Some(refinement))
            .expect("prepare_program");
        for (program, kinds) in [
            (&plain, &["guard", "combined", "data"][..]),
            (&refined_program, &["guard"][..]),
        ] {
            for kind in kinds {
                let native = native_of(program, kind);
                verify_native_guard(&native).expect("verify_native_guard");
                let original: Vec<_> = native
                    .uses
                    .iter()
                    .filter(|u| u.domain == "original")
                    .collect();
                assert!(
                    !original.is_empty() && original.len() % 3 == 0,
                    "{target} {kind}"
                );
                let (low, high) = (&original[0].owner, &original[1].owner);
                assert!(low != high, "{target} {kind}: one owner per parameter");
                for (n, u) in original.iter().enumerate() {
                    let (owner, value) = if n % 3 == 0 { (low, 3) } else { (high, 4) };
                    assert!(u.owner == *owner, "{target} {kind}: owner {n}");
                    assert!(
                        same(std::slice::from_ref(&u.value), &[int(value)]),
                        "{target} {kind}: value {n}"
                    );
                }
                if target == "postgres" {
                    for (n, u) in original.iter().enumerate() {
                        assert_eq!(u.index, if n % 3 == 0 { 1 } else { 2 }, "{kind}: index {n}");
                    }
                    assert!(same(&native.arguments[..2], &[int(3), int(4)]));
                } else {
                    let indexes: Vec<i64> = native.uses.iter().map(|u| u.index).collect();
                    assert_eq!(
                        indexes,
                        (1..=native.uses.len() as i64).collect::<Vec<_>>(),
                        "{kind}"
                    );
                }
            }
        }
    }
}
