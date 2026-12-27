//! `tests/test_sql_artifact_requirements.py` (base `c32efdd`).

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionArtifactBase, EmissionOutcome, serialize_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_ast::{GeneratedRequirement, OriginalRequirement};
use pietto_emit::_project::project_sql_emission_contract::{Premise, PreparedEmission};
use pietto_emit::_project::project_sql_emission_inspection::{
    EmissionInspection, InspectionArtifact, InspectionColumn, InspectionReference,
    InspectionRequest, SQLRange, inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::_project::project_sql_emission_rendering::{RenderedSQL, RenderingEvent, Subject};
use pietto_emit::_project::project_sql_emission_rows::PlanRef;
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_plan::_project::project_sql_emission_parameters::{NativeUse, OriginalRef, Slot};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLOriginProvenance, ProjectSQLOriginRole, ProjectSQLPlanRef,
};
use pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLPositionAvailability;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Mapped;
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{Case, Record, artifact_with, build_case, field, records, rendered_with, text};
use crate::forge_l5fp_emit1::FIXTURE;

const TARGETS: [&str; 2] = ["postgres", "mysql"];

/// `built[target, case]`: the module fixture's project, rebuilt.
fn built(target: &str, case: &str) -> Case {
    let test = format!("tests/test_sql_artifact_requirements.py::built[{target}-{case}]");
    let record = (records(FIXTURE).into_iter())
        .find(|r| r.test == test)
        .unwrap_or_else(|| panic!("no record {test}"));
    build_case(&record)
}

/// The recorded `build_case` input of one parametrized test (`[target]`).
fn record(function: &str, target: &str) -> Record {
    let test = format!("tests/test_sql_artifact_requirements.py::{function}[{target}]");
    (records(FIXTURE).into_iter())
        .find(|r| r.test == test)
        .unwrap_or_else(|| panic!("no record {test}"))
}

/// `CASES` (case names; the variants live in the recorded projects).
const CASES: [&str; 13] = [
    "G_emission_table_bag",
    "M_named_chain",
    "N_imported_chain",
    "T_row_direct",
    "W_join_shapes",
    "S_set_literals",
    "S_set_forms",
    "S_set_membership",
    "S_set_boundaries",
    "Z_aggregate_joined",
    "A_window_frame",
    "O_result_order",
    "R_fixed_direct",
];

/// No compiled artifact reaches these inspections.
struct ProjectOnly;
impl pietto_emit::ports::CompiledEmissionCheck for ProjectOnly {
    fn verify_compiled_emission(
        &self,
        _: &Arc<pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase>,
        _: &Arc<pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission>,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
        unreachable!("a project inspection")
    }
}

fn inspect(
    artifact: &Arc<dyn EmissionArtifact>,
    request: &Arc<PreparedEmission>,
) -> Result<pietto_emit::_project::project_sql_emission_inspection::EmissionInspection, String> {
    inspect_project_sql_emission(
        &InspectionArtifact::Project(artifact.clone()),
        &InspectionRequest::Project(request.clone()),
        &ProjectOnly,
    )
}

/// `public(outcome)`: the serialized document, decoded.
fn public(outcome: &Arc<EmissionOutcome>) -> Value {
    let bytes = serialize_project_sql_emission(outcome).expect("serialized");
    let text = std::str::from_utf8(&bytes).expect("UTF-8");
    loads(&PyStr::from(text), &mut Hooks::default()).expect("document")
}

fn first(value: &Value) -> &Value {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    &items[0]
}

/// `refused(changed, request)`: the complete verifier, the factory and the serializer all
/// reject `changed`.
fn refused(changed: EmissionArtifactBase, request: &Arc<PreparedEmission>, id: &str) {
    let changed: Arc<dyn EmissionArtifact> = Arc::new(changed);
    let verification = verify_project_sql_emission(&changed, request);
    assert!(!verification.issues.is_empty(), "{id}: verified");
    assert!(inspect(&changed, request).is_err(), "{id}: inspected");
    let outcome = Arc::new(EmissionOutcome {
        status: "VERIFIED".into(),
        diagnostics: request.verification.completed.diagnostics.clone(),
        artifact: Some(changed),
        blockers: vec![],
        cli_errors: vec![],
        family: None,
        written: Default::default(),
        changed: Default::default(),
    });
    let document = public(&outcome);
    assert_eq!(text(field(&document, "status")), "BLOCKED", "{id}");
    assert_eq!(
        text(field(first(field(&document, "blockers")), "code")),
        "PIE-B1008",
        "{id}"
    );
}

fn copy_original(item: &OriginalRequirement) -> OriginalRequirement {
    OriginalRequirement {
        entry: item.entry.clone(),
        rule: item.rule.clone(),
    }
}

fn copy_generated(item: &GeneratedRequirement) -> GeneratedRequirement {
    GeneratedRequirement {
        kind: item.kind.clone(),
        subject: item.subject.clone(),
        rule: item.rule.clone(),
        premises: item.premises.clone(),
        evidence: item.evidence.clone(),
    }
}

/// `replace(artifact, original_requirements=..., generated_requirements=...)`.
fn with_requirements(
    base: &EmissionArtifactBase,
    original: Option<Vec<OriginalRequirement>>,
    generated: Option<Vec<GeneratedRequirement>>,
) -> EmissionArtifactBase {
    let mut changed = artifact_with(base, None, None);
    if let Some(original) = original {
        changed.original_requirements = original;
    }
    if let Some(generated) = generated {
        changed.generated_requirements = generated;
    }
    changed
}

/// tests/test_sql_artifact_requirements.py::test_completeness_of_both_denominators_is_enforced
#[test]
fn test_completeness_of_both_denominators_is_enforced() {
    for case in [
        "G_emission_table_bag",
        "M_named_chain",
        "T_row_direct",
        "S_set_membership",
    ] {
        let built_case = built("postgres", case);
        let other_case = built("mysql", case);
        let artifact = built_case.artifact();
        let other = other_case.artifact();
        let original: Vec<_> = artifact
            .original_requirements
            .iter()
            .map(copy_original)
            .collect();
        let generated: Vec<_> = (artifact.generated_requirements.iter())
            .map(copy_generated)
            .collect();
        assert!(!original.is_empty() && !generated.is_empty(), "{case}");
        let last = generated.last().unwrap();
        let same_kind = (other.generated_requirements.iter())
            .find(|g| g.kind == last.kind)
            .expect("a same-kind requirement");
        let concat = |a: &[OriginalRequirement], b: &[OriginalRequirement]| {
            a.iter().chain(b).map(copy_original).collect::<Vec<_>>()
        };
        let concat_g = |a: &[GeneratedRequirement], b: &[GeneratedRequirement]| {
            a.iter().chain(b).map(copy_generated).collect::<Vec<_>>()
        };
        let n = generated.len();
        let mutations: Vec<(&str, Option<Vec<_>>, Option<Vec<_>>)> = vec![
            ("drop_original", Some(concat(&original[1..], &[])), None),
            (
                "drop_generated",
                None,
                Some(concat_g(&generated[..n - 1], &[])),
            ),
            (
                "drop_matching_pair",
                Some(concat(&original[..original.len() - 1], &[])),
                Some(concat_g(&generated[..n - 1], &[])),
            ),
            (
                "duplicate_original",
                Some(concat(&original, &original[..1])),
                None,
            ),
            (
                "duplicate_generated",
                None,
                Some(concat_g(&generated, &generated[n - 1..])),
            ),
            (
                "reorder_generated",
                None,
                Some(generated.iter().rev().map(copy_generated).collect()),
            ),
            (
                "foreign_original_entry",
                Some(
                    std::iter::once(OriginalRequirement {
                        entry: other.original_requirements[0].entry.clone(),
                        rule: original[0].rule.clone(),
                    })
                    .chain(original[1..].iter().map(copy_original))
                    .collect(),
                ),
                None,
            ),
            (
                "foreign_generated_subject",
                None,
                Some(
                    (generated[..n - 1].iter().map(copy_generated))
                        .chain([GeneratedRequirement {
                            subject: same_kind.subject.clone(),
                            ..copy_generated(last)
                        }])
                        .collect(),
                ),
            ),
            (
                "foreign_generated_kind",
                None,
                Some(
                    (generated[..n - 1].iter().map(copy_generated))
                        .chain([GeneratedRequirement {
                            kind: "checked_rule".into(),
                            ..copy_generated(last)
                        }])
                        .collect(),
                ),
            ),
            ("empty_both", Some(vec![]), Some(vec![])),
        ];
        assert_eq!(mutations.len(), 10);
        for (mutation, original, generated) in mutations {
            let changed = with_requirements(artifact, original, generated);
            refused(changed, &artifact.request, &format!("{case} {mutation}"));
        }
    }
}

/// tests/test_sql_artifact_requirements.py::test_byte_mutations_with_correct_sidecars_are_refused
#[test]
fn test_byte_mutations_with_correct_sidecars_are_refused() {
    for target in TARGETS {
        let quote = if target == "postgres" { "\"" } else { "`" };
        let g = built(target, "G_emission_table_bag");
        let t = built(target, "T_row_direct");
        let s = built(target, "S_set_membership");
        for mutation in [
            "set_quantifier",
            "equality_operator",
            "grouping",
            "separator",
            "identifier",
            "comment",
            "direct_keyword",
            "parameter",
        ] {
            let (artifact, old, new): (&EmissionArtifactBase, Vec<u8>, Vec<u8>) = match mutation {
                "direct_keyword" => (g.artifact(), b" FROM ".to_vec(), b" JOIN ".to_vec()),
                "parameter" if target == "postgres" => {
                    (t.artifact(), b"$1".to_vec(), b"$2".to_vec())
                }
                "parameter" => (t.artifact(), b"?".to_vec(), b"1".to_vec()),
                _ => {
                    let artifact = s.artifact();
                    let rendered = &artifact.rendered;
                    let first = (rendered.events.iter())
                        .find(|e| e.kind == "identifier")
                        .expect("an identifier");
                    let spelled = rendered.sql[first.start as usize..first.end as usize].to_vec();
                    let (old, new) = match mutation {
                        "set_quantifier" => {
                            (b" EXCEPT DISTINCT ".to_vec(), b" EXCEPT ALL      ".to_vec())
                        }
                        "equality_operator" => (b" = ".to_vec(), b" < ".to_vec()),
                        "grouping" => (b"(SELECT ".to_vec(), b" SELECT ".to_vec()),
                        "separator" => (b", ".to_vec(), b"; ".to_vec()),
                        "identifier" => {
                            let mut new = format!("{quote}z").into_bytes();
                            new.extend_from_slice(&spelled[2..]);
                            (spelled, new)
                        }
                        _ => (b" AS ".to_vec(), b"--AS".to_vec()),
                    };
                    (artifact, old, new)
                }
            };
            let sql = &artifact.rendered.sql;
            let at = (sql.windows(old.len()))
                .position(|w| w == old.as_slice())
                .unwrap_or_else(|| panic!("{target} {mutation}: no {old:?}"));
            assert_eq!(old.len(), new.len());
            let mut changed_sql = sql.clone();
            changed_sql[at..at + old.len()].copy_from_slice(&new);
            let rendered = Arc::new(rendered_with(&artifact.rendered, changed_sql));
            let changed = artifact_with(artifact, Some(rendered), None);
            refused(changed, &artifact.request, &format!("{target} {mutation}"));
        }
    }
}

/// tests/test_sql_artifact_requirements.py::test_shared_premise_roots_keep_separate_uses_and_refuse_substitutes
///
/// `rule_to_rule` (a `GeneratedRequirement` as a premise) and `original_as_root` (an
/// `OriginalRequirement` as a premise) are type-enforced: `GeneratedRequirement.premises` is
/// `Vec<Arc<Premise>>`, as is the Python check that every premise is exactly a `Premise`.
#[test]
fn test_shared_premise_roots_keep_separate_uses_and_refuse_substitutes() {
    for target in TARGETS {
        let case = built(target, "M_named_chain");
        let artifact = case.artifact();
        let request = &artifact.request;
        let generated = &artifact.generated_requirements;
        let users = |premise: &Arc<Premise>| {
            (generated.iter().enumerate())
                .filter(|(_, g)| g.premises.iter().any(|x| Arc::ptr_eq(x, premise)))
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        // `max(users.values(), key=len)`: the first premise with the most users.
        let shared = (request.premises.iter())
            .map(users)
            .fold(Vec::new(), |best, next| {
                if next.len() > best.len() { next } else { best }
            });
        assert!(shared.len() >= 2, "{target}");
        for &index in &shared {
            assert!(
                (generated[index].premises.iter())
                    .all(|p| request.premises.iter().any(|x| Arc::ptr_eq(p, x))),
                "{target}"
            );
        }
        let index = shared[0];
        let root = &generated[index].premises[0];
        let copied = Arc::new(Premise {
            position: root.position,
            key: root.key.clone(),
            scope: root.scope.clone(),
            value: root.value.clone(),
        });
        let extra: Vec<_> = (generated[index].premises.iter())
            .chain(request.premises.iter())
            .cloned()
            .collect();
        for (label, premises) in [
            ("copied_root", vec![copied]),
            ("emptied", vec![]),
            ("extra_declared", extra),
        ] {
            let mut forged: Vec<_> = generated.iter().map(copy_generated).collect();
            forged[index].premises = premises;
            let changed = with_requirements(artifact, None, Some(forged));
            refused(changed, request, &format!("{target} {label}"));
        }
    }
}

/// `graft(request, ...)`: a copy of the prepared request (`copy` then `object.__setattr__`).
fn graft_request(
    request: &PreparedEmission,
    change: impl FnOnce(&mut PreparedEmission),
) -> Arc<PreparedEmission> {
    let mut copy = PreparedEmission {
        arena: request.arena.clone(),
        verification: request.verification.clone(),
        accepted_bytes: request.accepted_bytes.clone(),
        normalized_bytes: request.normalized_bytes.clone(),
        family: request.family.clone(),
        release: request.release.clone(),
        sources: request.sources.clone(),
        premises: request.premises.clone(),
        target_request: request.target_request.clone(),
        report: request.report.clone(),
        source_map: request.source_map.clone(),
        assessment: request.assessment.clone(),
        layout: request.layout.clone(),
        input_blockers: request.input_blockers.clone(),
        scalar_meaning: request.scalar_meaning.clone(),
        rewrite: request.rewrite.clone(),
        early: request.early,
        proven: Default::default(),
    };
    change(&mut copy);
    Arc::new(copy)
}

/// `graft(artifact, request=request)`.
fn with_request(
    base: &EmissionArtifactBase,
    request: Arc<PreparedEmission>,
) -> EmissionArtifactBase {
    let mut changed = artifact_with(base, None, None);
    changed.request = request;
    changed
}

#[test]
fn malformed_retained_source_descriptions_fail_verification() {
    use pietto_emit::_project::project_sql_emission::realize_project_sql;
    use pietto_emit::_project::project_sql_emission_verification::prepared_current;

    for target in TARGETS {
        let case = built(target, "G_emission_table_bag");
        let artifact = case.artifact();
        let original = &artifact.request;
        assert!(prepared_current(&original.arena, original).unwrap());
        for bytes in [
            &[0xff][..],
            b"{",
            b"[]",
            b"{}",
            br#"{"sources":{}}"#,
            br#"{"sources":[{}]}"#,
            br#"{"sources":[{"selector":{},"relation":{},"fields":42}]}"#,
        ] {
            let request = graft_request(original, |r| r.normalized_bytes = bytes.to_vec());
            assert!(!prepared_current(&original.arena, &request).unwrap());
            let outcome = realize_project_sql(&original.arena, &request);
            assert_eq!(outcome.status, "INPUT_REJECTED");
            assert_eq!(outcome.cli_errors[0].kind, "emission_selector");
            refused(
                with_request(artifact, request.clone()),
                &request,
                "retained sources",
            );
        }
    }
}

#[test]
fn retained_contract_requires_exact_premises_and_field_descriptions() {
    use pietto_emit::_project::project_sql_emission::realize_project_sql;
    use pietto_emit::_project::project_sql_emission_verification::prepared_current;

    for target in TARGETS {
        let case = built(target, "G_emission_table_bag");
        let artifact = case.artifact();
        let original = &artifact.request;
        let contract = std::str::from_utf8(&original.normalized_bytes).unwrap();
        let padded = graft_request(original, |r| r.accepted_bytes.push(b'\n'));
        let emitted = realize_project_sql(&original.arena, &padded);
        assert_eq!(emitted.status, "VERIFIED");
        assert_eq!(
            emitted
                .artifact
                .as_ref()
                .unwrap()
                .base()
                .unwrap()
                .rendered
                .sql,
            artifact.rendered.sql
        );

        let reject = |request: Arc<PreparedEmission>, reason: &str| {
            assert!(
                !prepared_current(&original.arena, &request).unwrap(),
                "{reason}"
            );
            let outcome = realize_project_sql(&original.arena, &request);
            assert_eq!(outcome.status, "INPUT_REJECTED", "{reason}");
            assert_eq!(outcome.cli_errors[0].kind, "emission_selector");
            assert!(serialize_project_sql_emission(&outcome).is_ok());
        };
        let stale = contract.replacen(r#""builtin_only""#, r#""changed""#, 1);
        reject(
            graft_request(original, |r| r.accepted_bytes = stale.into_bytes()),
            "accepted input",
        );
        // Change both copies so a valid JSON mutation passes the byte comparison
        // and must be caught by the original bindings, before producing any artifact.
        for (before, after) in [
            (r#""builtin_only""#, "NaN"),
            (r#""builtin_only""#, r#""\ud800""#),
            (r#""builtin_only""#, r#""changed""#),
            (r#""scope":"statement""#, r#""scope":"source""#),
            (r#""scope":"source""#, r#""scope":"statement""#),
            (r#""value":true"#, r#""value":1"#),
            (r#""value":true"#, r#""value":true,"value":true"#),
            (r#""ordinal":0"#, r#""ordinal":false"#),
            (r#""nullable":false"#, r#""nullable":0"#),
            (r#""relation_rows""#, r#""unknown""#),
        ] {
            let changed = contract.replacen(before, after, 1);
            assert_ne!(changed, contract, "{target}: {before}");
            reject(
                graft_request(original, |r| {
                    r.normalized_bytes = changed.into_bytes();
                    r.accepted_bytes.clone_from(&r.normalized_bytes);
                }),
                after,
            );
        }
    }
}

#[test]
fn ordinal_errors_follow_field_order_for_known_and_missing_sources() {
    use pietto_emit::_project::project_sql_emission_contract::{
        Preparation, prepare_project_sql_emission,
    };

    let case = built("postgres", "G_emission_table_bag");
    let request = &case.artifact().request;
    let contract = std::str::from_utf8(&request.normalized_bytes)
        .unwrap()
        .replace(r#""ordinal":1"#, r#""ordinal":18446744073709551616"#)
        .replace(r#""ordinal":2"#, r#""ordinal":18446744073709551616"#)
        .replace(r#""ordinal":3"#, r#""ordinal":-1"#)
        .replace(r#""ordinal":4"#, r#""ordinal":0"#);
    let missing = contract.replace(r#""name":"rows""#, r#""name":"missing""#);
    for (doc, first) in [
        (contract, "sources/0/fields/1/ordinal"),
        (missing, "sources/0/selector"),
    ] {
        let Preparation::Failure(failure) = prepare_project_sql_emission(
            &request.arena,
            &request.verification,
            doc.as_bytes(),
            Some(request.target_request.clone()),
            request.scalar_meaning.clone(),
            false,
        ) else {
            panic!("invalid field ordinals")
        };
        let paths: Vec<_> = failure
            .errors
            .iter()
            .map(|error| error.path.as_ref().unwrap().as_str().unwrap())
            .collect();
        assert_eq!(
            paths,
            [
                first,
                "sources/0/fields/2/ordinal",
                "sources/0/fields/3/ordinal",
                "sources/0/fields/4/ordinal",
            ]
        );
    }
}

#[test]
fn retained_resource_limits_must_match_the_validated_contract() {
    use pietto_emit::_project::project_sql_emission::realize_project_sql;
    use pietto_emit::_project::project_sql_emission_contract::{
        Preparation, canonical, prepare_project_sql_emission, read_contract,
    };

    for target in TARGETS {
        let case = built(target, "G_emission_table_bag");
        let artifact = case.artifact();
        let original = &artifact.request;
        let (mut contract, _) = read_contract(&original.normalized_bytes).unwrap();
        let Value::Object(fields) = &mut contract else {
            panic!("contract")
        };
        let (_, Value::Array(environment)) = fields
            .iter_mut()
            .find(|(key, _)| *key == pyvalue::json::Key::Str("environment".into()))
            .unwrap()
        else {
            panic!("environment")
        };
        let position = environment.len();
        environment.push(read_contract(
            br#"{"key":"resource_limits","scope":"statement","value":{"nodes":9223372036854775808}}"#,
        ).unwrap().0);
        let Preparation::Prepared(prepared) = prepare_project_sql_emission(
            &original.arena,
            &original.verification,
            &canonical(&contract).unwrap(),
            Some(original.target_request.clone()),
            original.scalar_meaning.clone(),
            false,
        ) else {
            panic!("wide limit should not constrain the query")
        };
        let emitted = realize_project_sql(&original.arena, &prepared);
        assert_eq!(emitted.status, "VERIFIED");
        let base = emitted.artifact.as_ref().unwrap().base().unwrap();
        assert_eq!(base.rendered.sql, artifact.rendered.sql);
        let limit = &prepared.premises[position];
        assert_eq!(limit.key, "resource_limits");
        for value in [b"{".as_slice(), br#"{"nodes":-1}"#, br#"{"nodes":200}"#] {
            let stale = graft_request(&prepared, |r| {
                r.premises[position] = Arc::new(Premise {
                    value: value.to_vec(),
                    position: limit.position,
                    key: limit.key.clone(),
                    scope: limit.scope.clone(),
                });
            });
            assert_eq!(
                realize_project_sql(&original.arena, &stale).status,
                "INPUT_REJECTED"
            );
            refused(
                with_request(base, stale.clone()),
                &stale,
                "retained resource limit",
            );
        }
    }
}

/// tests/test_sql_artifact_requirements.py::test_grafted_stale_and_decoded_roots_are_refused
///
/// `foreign_artifact_request` and `foreign_verification_root` read one project's plan nodes in
/// another's arena unless the request's own `arena` and retained verification bind it
/// (`project_sql_emission_verification::bound`, D-l5fp-emit1-1 (a)).
///
/// `decoded_document` (the public JSON dict as the artifact) and `outcome_as_artifact` (the
/// `EmissionOutcome` as the artifact) are type-enforced: the artifact is
/// `InspectionArtifact::{Project(Arc<dyn EmissionArtifact>), Compiled(..)}`.
#[test]
fn test_grafted_stale_and_decoded_roots_are_refused() {
    let g = built("postgres", "G_emission_table_bag");
    let h = built("postgres", "M_named_chain");
    let artifact = g.artifact();
    let request = &artifact.request;
    let foreign = h.artifact();
    for mutation in [
        "foreign_request",
        "foreign_artifact_request",
        "foreign_verification_root",
        "target_binding",
        "premise_root",
        "stale_bytes",
    ] {
        let (changed, bound) = match mutation {
            "foreign_request" => (artifact_with(artifact, None, None), foreign.request.clone()),
            "foreign_artifact_request" => (
                with_request(artifact, foreign.request.clone()),
                foreign.request.clone(),
            ),
            "foreign_verification_root" => {
                let bound = graft_request(request, |r| r.verification = h.checked.clone());
                (with_request(artifact, bound.clone()), bound)
            }
            "target_binding" => {
                let text = std::str::from_utf8(&request.normalized_bytes).expect("UTF-8");
                let mut document = loads(&PyStr::from(text), &mut Hooks::default()).unwrap();
                let Value::Object(fields) = &mut document else {
                    panic!("an object")
                };
                let (_, target) = (fields.iter_mut())
                    .find(|(k, _)| *k == pyvalue::json::Key::Str("target".into()))
                    .expect("target");
                let Value::Object(target) = target else {
                    panic!("an object")
                };
                let (_, release) = (target.iter_mut())
                    .find(|(k, _)| *k == pyvalue::json::Key::Str("release".into()))
                    .expect("release");
                *release = Value::Str("17.0".into());
                let encoded = pyvalue::json::dumps_canonical(&document).unwrap();
                assert_ne!(encoded, request.normalized_bytes);
                let bound = graft_request(request, |r| r.normalized_bytes = encoded);
                (with_request(artifact, bound.clone()), bound)
            }
            "premise_root" => {
                let premises = (request.premises.iter())
                    .map(|p| {
                        Arc::new(Premise {
                            position: p.position,
                            key: p.key.clone(),
                            scope: p.scope.clone(),
                            value: p.value.clone(),
                        })
                    })
                    .collect();
                let bound = graft_request(request, |r| r.premises = premises);
                (with_request(artifact, bound.clone()), bound)
            }
            _ => {
                let mut sql = artifact.rendered.sql.clone();
                let at = sql.windows(6).position(|w| w == b"SELECT").expect("SELECT");
                sql[at..at + 6].copy_from_slice(b"select");
                let rendered = Arc::new(rendered_with(&artifact.rendered, sql));
                (
                    artifact_with(artifact, Some(rendered), None),
                    request.clone(),
                )
            }
        };
        let changed: Arc<dyn EmissionArtifact> = Arc::new(changed);
        let inspected = inspect(&changed, &bound);
        assert!(inspected.is_err(), "{mutation}: inspected");
        let verification = verify_project_sql_emission(&changed, &bound);
        assert!(!verification.issues.is_empty(), "{mutation}: verified");
        if mutation.starts_with("foreign_") && mutation != "foreign_request" {
            // D-l5fp-emit1-1: a request bound to another arena or verification is refused, with
            // the 0.2.3 oracle's issues and message (`stage2/prep/l5fp-emit1/hold_messages.py`).
            assert_eq!(
                verification.issues,
                ["plan_ast_correspondence", "requirement_denominators"],
                "{mutation}"
            );
            assert_eq!(
                inspected.err().as_deref(),
                Some(
                    "Emission inspection requires a verified artifact: \
                     plan_ast_correspondence, requirement_denominators"
                ),
                "{mutation}"
            );
        }
    }
}

/// tests/test_sql_artifact_requirements.py::test_view_is_immutable_with_bounded_repr
///
/// The two `FrozenInstanceError` assignments are type-enforced: `inspect_project_sql_emission`
/// returns the view by value, and `ranges` holds `Arc<SQLRange>` (no interior mutability), so
/// neither `view.ranges` of a shared view nor `item.start` behind the `Arc` can be assigned.
#[test]
fn test_view_is_immutable_with_bounded_repr() {
    let case = built("postgres", "M_named_chain");
    let artifact = case.outcome.artifact.clone().expect("an artifact");
    let view = inspect(&artifact, &case.artifact().request).expect("a view");
    let text = view.__repr__();
    assert!(text == view.__repr__() && text.len() < 300, "{text}");
    assert!(
        text.starts_with("EmissionInspection(artifact=..., request=..."),
        "{text}"
    );
    assert!(
        text.contains(&format!("ranges=<{}>", view.ranges.len())),
        "{text}"
    );
    let item = view.ranges[0].__repr__();
    assert!(
        item.len() < 200 && item.starts_with("SQLRange(position=0"),
        "{item}"
    );
}

/// `view_of(outcome)`: the inspection of an outcome's exact artifact with its own request.
fn view_of(
    case: &Case,
) -> pietto_emit::_project::project_sql_emission_inspection::EmissionInspection {
    let artifact = case.outcome.artifact.clone().expect("an artifact");
    inspect(&artifact, &case.artifact().request).expect("a view")
}

fn list(value: &Value) -> &Vec<Value> {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

/// `a is b` for two emission subjects.
fn same(a: &Subject, b: &Subject) -> bool {
    match (a, b) {
        (Subject::Scope(a), Subject::Scope(b)) => Arc::ptr_eq(a, b),
        (Subject::Ref(PlanRef::Project(a)), Subject::Ref(PlanRef::Project(b))) => Arc::ptr_eq(a, b),
        (Subject::Ref(PlanRef::Compiled(a)), Subject::Ref(PlanRef::Compiled(b))) => {
            Arc::ptr_eq(a, b)
        }
        (Subject::CompiledScope, Subject::CompiledScope) => true,
        _ => false,
    }
}

fn of_subject(subject: &Subject) -> InspectionReference {
    InspectionReference::Subject(subject.clone())
}

fn project_request(view: &EmissionInspection) -> &Arc<PreparedEmission> {
    let InspectionRequest::Project(request) = &view.request else {
        panic!("a project request")
    };
    request
}

/// `(column.ordinal, column.label)` of a view column.
fn ordinal_label(column: &InspectionColumn) -> (i64, String) {
    use pietto_emit::_project::project_sql_emission_ast::RowColumn as Rc;
    use pietto_emit::py::{ResultColumnOrResultGroupColumn as R, SQLColumnOrSQLLiteralColumn as C};
    macro_rules! pair {
        ($c:expr) => {
            ($c.ordinal, $c.label.clone())
        };
    }
    match column {
        InspectionColumn::Select(C::SQLColumn(c)) => pair!(c),
        InspectionColumn::Select(C::SQLLiteralColumn(c)) => pair!(c),
        InspectionColumn::Row(Rc::Carry(c)) => pair!(c),
        InspectionColumn::Row(Rc::Value(c)) => pair!(c),
        InspectionColumn::Row(Rc::AggregateKey(c)) => pair!(c),
        InspectionColumn::Row(Rc::AggregateProjection(c)) => pair!(c),
        InspectionColumn::Row(Rc::AggregateValue(c)) => pair!(c),
        InspectionColumn::Row(Rc::Window(c)) => pair!(c),
        InspectionColumn::Row(Rc::WindowProjection(c)) => pair!(c),
        InspectionColumn::Row(Rc::Collect(c)) => pair!(c),
        InspectionColumn::Row(Rc::ResultGroup(c)) => pair!(c),
        InspectionColumn::Result(R::ResultColumn(c)) => pair!(c),
        InspectionColumn::Result(R::ResultGroupColumn(c)) => pair!(c),
        InspectionColumn::Join(JoinOutput::Group(c)) => pair!(c),
        InspectionColumn::Set(c) => pair!(c),
        InspectionColumn::Values(c) => pair!(c),
        InspectionColumn::Join(_) => panic!("AttributeError: a JOIN body column has no ordinal"),
    }
}

/// `single_match_build(item)`: `build_case` with one single-match request per JOIN condition
/// (the one injected upstream fact).
fn single_match_build(record: &Record) -> Arc<EmissionOutcome> {
    use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
    use pietto_project::_project::check::check_project_parse_only;
    use pietto_project::py::StrOrPath;
    use pietto_project_core::_project::model::build_empty_project_semantic_result;
    use pietto_project_core::_project::project_completed_semantics::{
        ProjectCompletedSemanticResult, build_project_completed_semantic_result,
        with_project_single_match_requests,
    };
    use pietto_project_core::_project::project_single_match::{
        ProjectSingleMatchRequest, ProjectSingleMatchScope, ProjectSingleMatchUnit,
    };
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
    use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
    use pietto_qbir::_project::project_query_block_ir_verification::{
        build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
    };
    let root = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge_l5fp_emit1_single_{}", std::process::id()))
        .join(&record.test[record.test.len() - 6..record.test.len() - 1]);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("config");
    for (name, body) in &record.files {
        std::fs::write(root.join(name), body).expect("module");
    }
    let mut ast = pietto_ast::ast_nodes::Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root.clone()),
        None,
        &std::collections::BTreeSet::new(),
    );
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("a concrete completion")
    };
    let ast = Arc::new(ast);
    let entries = match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(set) => set.entries.clone(),
    };
    let requests: Vec<_> = (entries.iter())
        .map(|c| {
            Arc::new(ProjectSingleMatchRequest {
                owner: c.r#use.owner.clone(),
                r#use: c.r#use.clone(),
                scope: ProjectSingleMatchScope::DirectBinary,
                unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                condition: None,
                input_pairs: None,
            })
        })
        .collect();
    assert_eq!(requests.len(), 1);
    let completed = with_project_single_match_requests(&ast, &completed, &requests);
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, &ast).expect("verified ir"),
    )
    .expect("bundle");
    let owners: Vec<_> = (ir.owners.iter())
        .filter(|o| o.identity.declared_name == "result")
        .collect();
    let [selected] = owners[..] else {
        panic!("one result owner")
    };
    let policy = match record.policy.as_str() {
        "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
        _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
    };
    let plan = build_project_sql_plan(&ast, &completed, &bundle, selected, policy).expect("plan");
    let checked = verify_project_sql_plan(&ast, &plan, &completed, &bundle, selected, policy, None)
        .expect("plan verification");
    let outcome = emit_project_sql(&ast, &checked, record.contract.as_bytes(), None, None);
    let _ = std::fs::remove_dir_all(&root);
    outcome
}

/// tests/test_sql_artifact_requirements.py::test_membership_enforcement_and_ordinary_risk_keep_their_meanings
#[test]
fn test_membership_enforcement_and_ordinary_risk_keep_their_meanings() {
    for target in TARGETS {
        // EXCEPT-right membership: its read of the complete SET terminal is an obligation.
        let case = built(target, "S_set_membership");
        let artifact = case.artifact();
        let generated = &artifact.generated_requirements;
        let right: Vec<usize> = (generated.iter().enumerate())
            .filter(|(_, g)| g.kind == "exists")
            .map(|(i, _)| i)
            .collect();
        assert!(
            right.len() == 1 && generated[right[0]].rule == "R11",
            "{target}"
        );
        assert_eq!(
            (generated.iter())
                .filter(|g| g.kind == "set_row_equivalence")
                .count(),
            1
        );
        let kept = (generated.iter().enumerate())
            .filter(|(i, _)| !right.contains(i))
            .map(|(_, g)| copy_generated(g))
            .collect();
        let changed = with_requirements(artifact, None, Some(kept));
        refused(changed, &artifact.request, &format!("{target} right"));
        // LIMIT 0 inside an operand waives no original demand and no static limit.
        let case = built(target, "S_set_boundaries");
        let artifact = case.artifact();
        assert!(
            (artifact.generated_requirements.iter()).any(|g| g.kind == "static_limit"),
            "{target}"
        );
        let plan = artifact.request.plan().expect("plan");
        let count = artifact.original_requirements.len();
        assert!(count == plan.demands.len() && count > 0, "{target}");
        let original = artifact.original_requirements[..count - 1]
            .iter()
            .map(copy_original)
            .collect();
        let changed = with_requirements(artifact, Some(original), None);
        refused(changed, &artifact.request, &format!("{target} limit"));
        // LEGAL_UNPROVED enforcement blocks usable SQL while its warning is retained.
        let unproved = single_match_build(&record(
            "test_membership_enforcement_and_ordinary_risk_keep_their_meanings",
            target,
        ));
        assert!(
            unproved.status == "BLOCKED" && unproved.artifact.is_none(),
            "{target}"
        );
        let blockers: Vec<_> = (unproved.blockers.iter())
            .map(|b| (b.code.as_str(), b.detail.as_str()))
            .collect();
        assert_eq!(blockers, [("PIE-B1006", "requirement_enforcement_missing")]);
        let document = public(&unproved);
        assert_eq!(text(field(&document, "status")), "BLOCKED");
        let diagnostics: Vec<_> = (list(field(&document, "diagnostics")).iter())
            .map(|d| (text(field(d, "code")), text(field(d, "severity"))))
            .collect();
        assert_eq!(
            diagnostics,
            [("PIE-S2337".to_owned(), "warning".to_owned())]
        );
        // Ordinary aggregate risk records are inspectable, not blockers.
        let case = built(target, "Z_aggregate_joined");
        let artifact = case.artifact();
        let summary = &artifact.request.report.report.summary;
        assert!(
            !summary.aggregate_evidence.is_empty() && summary.enforcement_required.is_empty(),
            "{target}"
        );
        let outcome = &case.outcome;
        assert_eq!(outcome.status, "VERIFIED");
        // The published outcome carries the project's retained diagnostics by identity; a
        // substituted list, even one holding another project's real retained warning, is refused.
        let retained = &artifact.request.verification.completed.diagnostics;
        assert!(
            outcome.diagnostics.len() == retained.len()
                && (outcome.diagnostics.iter().zip(retained)).all(|(a, b)| Arc::ptr_eq(a, b))
        );
        let lost = public(&Arc::new(EmissionOutcome {
            status: outcome.status.clone(),
            diagnostics: unproved.diagnostics.clone(),
            artifact: outcome.artifact.clone(),
            blockers: outcome.blockers.clone(),
            cli_errors: outcome.cli_errors.clone(),
            family: outcome.family.clone(),
            written: Default::default(),
            changed: Default::default(),
        }));
        assert_eq!(text(field(&lost, "status")), "BLOCKED");
        let blocker = first(field(&lost, "blockers"));
        assert_eq!(
            text(field(field(blocker, "subject"), "detail")),
            "internal_artifact_correspondence"
        );
    }
}

/// tests/test_sql_artifact_requirements.py::test_ranges_are_utf8_byte_offsets_into_the_exact_sql
///
/// The non-integer offsets of the last loop (`True`, `1.5`, `"3"`, `(1, 2)`) are type-enforced:
/// `EmissionInspection::at(offset: i64)` and `overlapping(start: i64, end: i64)`.
#[test]
fn test_ranges_are_utf8_byte_offsets_into_the_exact_sql() {
    for target in TARGETS {
        let item = record(
            "test_ranges_are_utf8_byte_offsets_into_the_exact_sql",
            target,
        );
        let case = build_case(&item);
        assert_eq!(case.outcome.status, "VERIFIED", "{target}");
        let view = view_of(&case);
        let (quote, wide) = if target == "postgres" {
            ('"', "𝒳é")
        } else {
            ('`', "é")
        };
        let relation = format!("ph{quote}ase\n{wide}");
        let column = format!(
            "te{quote}xt\n{}",
            if target == "postgres" { "𝒳" } else { "é" }
        );
        let sql_text = std::str::from_utf8(&view.sql).expect("UTF-8");
        let options = pyvalue::json::DumpsOptions {
            ensure_ascii: false,
            ..Default::default()
        };
        let dumped = |s: &str| {
            pyvalue::json::dumps(&Value::Str(PyStr::from(s)), &options)
                .expect("dumps")
                .as_str()
                .expect("UTF-8")
                .to_owned()
        };
        let encoded = dumped(sql_text);
        for (role, spelled) in [("relation", &relation), ("column", &column)] {
            let doubled = spelled.replace(quote, &format!("{quote}{quote}"));
            let token = format!("{quote}{doubled}{quote}");
            let found: Vec<_> = (view.ranges.iter())
                .filter(|r| {
                    r.kind == "identifier"
                        && r.role == role
                        && view.sql[r.start as usize..r.end as usize] == *token.as_bytes()
                })
                .collect();
            let [item_range] = found[..] else {
                panic!("{target} {role}: one range")
            };
            // Independent oracle: the byte offset is the UTF-8 length of the prefix.
            let byte_index = sql_text.find(&token).expect("token");
            let character_index = sql_text[..byte_index].chars().count() as i64;
            assert_eq!(item_range.start, byte_index as i64);
            assert_eq!(item_range.end, item_range.start + token.len() as i64);
            if role == "relation" {
                assert_ne!(character_index, item_range.start, "{target}");
            }
            // JSON escaping moves the text; its offsets are never SQL byte offsets.
            let escaped = dumped(&token);
            let escaped = &escaped[1..escaped.len() - 1];
            let at = encoded
                .find(escaped)
                .map_or(-1, |b| encoded[..b].chars().count() as i64);
            assert!(at != -1 && at != item_range.start, "{target} {role}");
            // An interior byte of a multi-byte character hits its containing range.
            let marker = if target == "postgres" { "𝒳" } else { "é" }.as_bytes();
            let rest = &view.sql[item_range.start as usize..];
            let interior = item_range.start
                + rest
                    .windows(marker.len())
                    .position(|w| w == marker)
                    .expect("marker") as i64
                + 1;
            assert!(view.at(interior).expect("at").contains(item_range));
            // A mid-codepoint emitted endpoint is refused by the byte verifier.
            let InspectionArtifact::Project(project) = &view.artifact else {
                panic!("a project artifact")
            };
            let base = project.base().expect("an exact artifact");
            let mut events = base.rendered.events.clone();
            let index = (events.iter())
                .position(|e| Arc::ptr_eq(e, &item_range.event))
                .expect("event");
            let event = &item_range.event;
            events[index] = Arc::new(RenderingEvent {
                kind: event.kind.clone(),
                role: event.role.clone(),
                subject: event.subject.clone(),
                start: event.start,
                end: interior,
                origins: event.origins.clone(),
            });
            let rendered = RenderedSQL {
                ast: base.rendered.ast.clone(),
                sql: base.rendered.sql.clone(),
                events,
                expression_ranges: base.rendered.expression_ranges.clone(),
            };
            let changed = artifact_with(base, Some(Arc::new(rendered)), None);
            refused(changed, project_request(&view), &format!("{target} {role}"));
            // Parser coordinates of the authored origin are character positions in the
            // authored module, not SQL byte offsets.
            let lines: Vec<&str> = item.files["main.pietto"].lines().collect();
            let located: Vec<_> = (item_range.origins.iter())
                .flat_map(|(_, associations)| associations)
                .filter(|a| {
                    a.site.location.availability == ProjectSQLPositionAvailability::Complete
                })
                .collect();
            assert!(!located.is_empty(), "{target} {role}");
            for association in located {
                let location = &association.site.location;
                let path = location.path.as_ref().expect("path");
                assert!(path.as_str().expect("UTF-8").ends_with(".pietto"));
                let (line, column) = (
                    location.line.expect("line"),
                    location.column.expect("column"),
                );
                assert!(line >= 1 && column >= 1);
                let text: String = lines[line as usize - 1]
                    .chars()
                    .skip(column as usize - 1)
                    .collect();
                assert!(!text.trim().is_empty(), "{target} {role}");
            }
        }
        let length = view.sql.len() as i64;
        assert!(view.at(length).expect("at").is_empty());
        assert!(view.overlapping(4, 4).expect("overlapping").is_empty());
        for bad in [-1, length + 1] {
            assert!(view.at(bad).is_err(), "{target} at({bad})");
            assert!(
                view.overlapping(0, bad).is_err(),
                "{target} overlapping(0, {bad})"
            );
        }
        assert!(view.overlapping(5, 2).is_err());
    }
}

/// tests/test_sql_artifact_requirements.py::test_forward_and_reverse_queries_preserve_every_occurrence
///
/// The non-reference lookups (`object()`, `"s0"`, `0`, `[]`, `{"kind": "symbol"}`) are
/// type-enforced: `ranges_of(&InspectionReference)` takes `Entry(..)` or `Subject(..)` only.
#[test]
fn test_forward_and_reverse_queries_preserve_every_occurrence() {
    for target in TARGETS {
        let case = built(target, "T_row_direct");
        let view = view_of(&case);
        // Equal spellings are distinct hits; forward lookup returns exactly the subject's own
        // occurrences and nothing that merely shares a spelling.
        let mut spellings: Vec<(&[u8], Vec<&Arc<SQLRange>>)> = Vec::new();
        for item in view.ranges.iter().filter(|r| r.kind == "identifier") {
            let spelled = &view.sql[item.start as usize..item.end as usize];
            match spellings.iter_mut().find(|(s, _)| *s == spelled) {
                Some((_, items)) => items.push(item),
                None => spellings.push((spelled, vec![item])),
            }
        }
        let repeated = (spellings.iter().map(|(_, items)| items))
            .fold(None::<&Vec<&Arc<SQLRange>>>, |best, next| match best {
                Some(best) if best.len() >= next.len() => Some(best),
                _ => Some(next),
            })
            .expect("an identifier");
        let positions: BTreeSet<i64> = repeated.iter().map(|r| r.position).collect();
        assert!(
            repeated.len() > 1 && positions.len() == repeated.len(),
            "{target}"
        );
        for item in repeated {
            let hits = view.ranges_of(&of_subject(&item.subject)).expect("hits");
            let expected: Vec<_> = (view.ranges.iter())
                .filter(|r| same(&r.subject, &item.subject))
                .cloned()
                .collect();
            assert_eq!(hits, expected);
            assert!(hits.contains(item));
        }
        // Nested overlays: a byte inside the innermost span hits its token and every enclosing
        // overlay, in retained order, tokens before overlays.
        let overlays: Vec<_> = (view.ranges.iter())
            .filter(|r| r.kind == "expression_range")
            .collect();
        let inner = *(overlays.iter())
            .find(|o| {
                (overlays.iter())
                    .any(|x| !Arc::ptr_eq(x, o) && x.start <= o.start && o.end <= x.end)
            })
            .expect("a nested overlay");
        let hits = view.at(inner.start).expect("at");
        assert!(hits.contains(inner));
        assert!(hits.iter().filter(|h| h.kind == "expression_range").count() >= 2);
        let positions: Vec<_> = hits.iter().map(|h| h.position).collect();
        assert!(positions.is_sorted());
        let flags: Vec<_> = hits.iter().map(|h| h.kind == "expression_range").collect();
        assert!(flags.is_sorted());
        let expected: Vec<_> = (view.ranges.iter())
            .filter(|r| r.start <= inner.start && inner.start < r.end)
            .cloned()
            .collect();
        assert_eq!(hits, expected);
        let window = view
            .overlapping(inner.start, inner.end)
            .expect("overlapping");
        let expected: Vec<_> = (view.ranges.iter())
            .filter(|r| r.start < inner.end && inner.start < r.end)
            .cloned()
            .collect();
        assert_eq!(window, expected);
        // A forged reference with equal kind and ordinal is foreign, not a no-hit.
        let subject = (view.ranges.iter())
            .find_map(|r| match &r.subject {
                Subject::Ref(PlanRef::Project(subject)) => Some(subject.clone()),
                _ => None,
            })
            .expect("a plan ref subject");
        let forged = Arc::new(ProjectSQLPlanRef {
            scope: subject.scope.clone(),
            kind: subject.kind,
            position: subject.position,
        });
        let forged = Subject::Ref(PlanRef::Project(forged));
        assert!(view.ranges_of(&of_subject(&forged)).is_err(), "{target}");
        // A valid current subject that emitted nothing is an honest empty result.
        let request = project_request(&view);
        let indexes = &request.source_map.source_map.indexes;
        let silent = (indexes.subjects.keys())
            .map(|s| match s {
                Mapped::ProjectSQLPlanScope(scope) => Subject::Scope(scope.clone()),
                Mapped::ProjectSQLPlanRef(r) => Subject::Ref(PlanRef::Project(r.clone())),
            })
            .find(|s| !view.ranges.iter().any(|r| same(&r.subject, s)))
            .expect("a silent subject");
        assert!(
            view.ranges_of(&of_subject(&silent))
                .expect("ranges")
                .is_empty()
        );
        // Origins: lookup by the retained entry and by its ORIGIN-kind reference; a foreign
        // entry with the same ordinal is refused.
        let item = (view.ranges.iter())
            .find(|r| !r.origins.is_empty())
            .expect("an origin");
        let entry = &item.origins[0].0;
        let by_entry = (view.ranges_of(&InspectionReference::Entry(entry.clone()))).expect("entry");
        assert!(by_entry.contains(item));
        let by_ref = view
            .ranges_of(&of_subject(&Subject::Ref(PlanRef::Project(entry.r#ref()))))
            .expect("ref");
        assert_eq!(by_entry, by_ref);
        let expected: Vec<_> = (view.ranges.iter())
            .filter(|r| r.event.origins.iter().any(|e| Arc::ptr_eq(e, entry)))
            .cloned()
            .collect();
        assert_eq!(by_entry, expected);
        let other_case = built(target, "G_emission_table_bag");
        let other = view_of(&other_case);
        let foreign_entry =
            project_request(&other).source_map.source_map.entries[entry.position as usize].clone();
        assert!(
            view.ranges_of(&InspectionReference::Entry(foreign_entry))
                .is_err()
        );
        // Imported/re-exported producers keep their retained access route.
        let imported_case = built(target, "N_imported_chain");
        let imported = view_of(&imported_case);
        assert!(
            (imported.ranges.iter())
                .flat_map(|r| &r.origins)
                .flat_map(|(_, associations)| associations)
                .any(|a| a.path.is_some() || a.hop.is_some()),
            "{target}"
        );
        // Generated scaffolding keeps its causal association without an authored span of its
        // own: the SELECT keyword's subject is the selected plan.
        let scaffold = (view.ranges.iter())
            .find(|r| r.role == "select")
            .expect("SELECT");
        assert_eq!(scaffold.kind, "syntax");
        assert!(scaffold.origins.iter().all(|(entry, _)| {
            matches!(
                entry.original.provenance,
                ProjectSQLOriginProvenance::GeneratedStructure
            ) || entry.generated_reason.is_some()
                || matches!(entry.original.role, ProjectSQLOriginRole::SelectedOwner)
        }));
    }
}

/// tests/test_sql_artifact_requirements.py::test_parameter_and_result_chains_through_the_view
#[test]
fn test_parameter_and_result_chains_through_the_view() {
    let _floats = pietto_syntax::forge_float_literals::read();
    for target in TARGETS {
        let case = built(target, "R_fixed_direct");
        let view = view_of(&case);
        let document = public(&case.outcome);
        let artifact = case.artifact();
        let plan = project_request(&view).plan().expect("plan");
        let slots: Vec<_> = artifact.fixed_values.iter().map(|v| &v.slot).collect();
        assert_eq!(view.parameter_uses.len(), 18, "{target}");
        for (ordinal, (r#use, token)) in view.parameter_uses.iter().enumerate() {
            assert_eq!(r#use.ordinal, ordinal as i64);
            let Some(Slot::Project(slot)) = &r#use.slot else {
                panic!("a project slot")
            };
            assert!(slots.iter().any(|s| Arc::ptr_eq(s, slot)));
            // The token belongs to the original literal site of this exact use.
            let original = r#use.original.r#ref();
            let sites: Vec<_> = (plan.literal_sites.iter())
                .filter(|s| {
                    (s.position.expression.as_ref())
                        .is_some_and(|e| original == OriginalRef::Project(e.clone()))
                })
                .collect();
            let [site] = sites[..] else {
                panic!("{target}: one literal site")
            };
            assert_eq!(token.kind, "parameter");
            assert!(same(
                &token.subject,
                &Subject::Ref(PlanRef::Project(site.r#ref.clone()))
            ));
            let spelled = &view.sql[token.start as usize..token.end as usize];
            if target == "mysql" {
                assert!(spelled == b"?" && r#use.server_index == ordinal as i64 + 1);
            } else {
                assert_eq!(spelled, format!("${}", r#use.server_index).as_bytes());
            }
        }
        let published: Vec<_> = (list(field(&document, "parameter_uses")).iter())
            .map(|u| int(field(u, "server_index")))
            .collect();
        let viewed: Vec<_> = (view.parameter_uses.iter())
            .map(|(u, _)| u.server_index)
            .collect();
        assert_eq!(viewed, published);
        let uses = &artifact.parameter_uses;
        let mut swapped = uses.clone();
        swapped.swap(0, 1);
        let mut changed = artifact_with(artifact, None, None);
        changed.parameter_uses = swapped;
        refused(changed, &artifact.request, &format!("{target} swapped"));
        let wrong = Arc::new(NativeUse {
            ordinal: uses[0].ordinal,
            original: uses[0].original.clone(),
            slot: uses[0].slot.clone(),
            physical_type: uses[0].physical_type.clone(),
            server_index: uses[0].server_index + 1,
            parameter: uses[0].parameter.clone(),
        });
        let mut changed = artifact_with(artifact, None, None);
        changed.parameter_uses = std::iter::once(wrong)
            .chain(uses[1..].iter().cloned())
            .collect();
        refused(changed, &artifact.request, &format!("{target} wrong"));
        // One shared producer keeps one literal token, one slot and one server index across two
        // operand uses.
        let shared_case = built(target, "S_set_literals");
        let shared = view_of(&shared_case);
        assert_eq!(
            (shared.generated_requirements().iter())
                .filter(|g| g.kind == "set_operand")
                .count(),
            2
        );
        assert_eq!(
            shared.ranges.iter().filter(|r| r.kind == "literal").count(),
            1
        );
        // Positional result columns equal the published visible tuple everywhere.
        for name in CASES {
            let item = built(target, name);
            let item_view = view_of(&item);
            let columns: Vec<_> = (list(field(&public(&item.outcome), "columns")).iter())
                .map(|c| (int(field(c, "ordinal")), text(field(c, "label"))))
                .collect();
            let viewed: Vec<_> = item_view.columns.iter().map(ordinal_label).collect();
            assert_eq!(viewed, columns, "{target} {name}");
        }
    }
}
