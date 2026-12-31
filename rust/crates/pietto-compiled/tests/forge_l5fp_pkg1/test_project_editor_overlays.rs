use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::_Export;
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value};
use pietto_project_core::_project::model::{ProjectParseCheckResult, ProjectSemanticResult};
use pietto_project_core::_project::module_attribution::{
    _ProjectModuleAttributionAuthority, ProjectModuleAttributionFactSet,
};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::trusted_source::{ProjectOverlaySource, ProjectSource};

use crate::common::Exec;
use crate::forge::{artifact_with, build_case, cases};
use crate::forge_l5fp_pkg1::FIXTURE;

/// The artifact with `swap` of each source in its semantic result, attribution authority and
/// parse result (one consistent source tuple, as a parse with overlays leaves it), rebuilding
/// every ancestor up to the artifact and sharing everything else.
fn with_sources(
    base: &EmissionArtifactBase,
    swap: fn(&ProjectSource) -> ProjectSource,
) -> EmissionArtifactBase {
    let request = &base.request;
    let verification = &request.verification;
    let completed = &verification.completed;
    let semantic = &completed.semantic_result;
    let facts = (semantic.module_attribution_facts.as_ref()).expect("attribution facts");
    let authority = &facts._authority;
    let sources: Vec<ProjectSource> = semantic.trusted_source_snapshots.iter().map(swap).collect();
    let parse_result = Arc::new(ProjectParseCheckResult {
        trusted_source_snapshots: sources.clone(),
        ..(*authority.parse_result).clone()
    });
    let authority = Arc::new(_ProjectModuleAttributionAuthority {
        parse_result,
        trusted_source_snapshots: sources.clone(),
        ..(**authority).clone()
    });
    let facts = Arc::new(ProjectModuleAttributionFactSet {
        _authority: authority,
        ..(**facts).clone()
    });
    let semantic = Arc::new(ProjectSemanticResult {
        trusted_source_snapshots: sources,
        module_attribution_facts: Some(facts),
        ..(**semantic).clone()
    });
    let completed = Arc::new(ProjectConcreteCompletedSemanticResult {
        roots: completed.roots.clone(),
        single_match_requests: completed.single_match_requests.clone(),
        single_matches: completed.single_matches.clone(),
        semantic_result: semantic,
        verification: completed.verification.clone(),
        completion: completed.completion.clone(),
        effective_outputs: completed.effective_outputs.clone(),
        diagnostics: completed.diagnostics.clone(),
        listed: completed.listed,
        ok: completed.ok,
    });
    let verification = Arc::new(ProjectSQLPlanVerification {
        plan: verification.plan.clone(),
        completed,
        analysis_bundle: verification.analysis_bundle.clone(),
        selected_owner: verification.selected_owner.clone(),
        literal_policy: verification.literal_policy,
        envelope: verification.envelope.clone(),
        issues: verification.issues.clone(),
    });
    let request = Arc::new(PreparedEmission {
        arena: request.arena.clone(),
        verification,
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
    });
    EmissionArtifactBase {
        request,
        ..artifact_with(base, None, None)
    }
}

/// The editor overlay `check_project_parse_only(overlays=...)` makes of a module read from disk,
/// with the disk text.
fn overlay(source: &ProjectSource) -> ProjectSource {
    let ProjectSource::ProjectTrustedSourceSnapshot(snapshot) = source else {
        panic!("a trusted read")
    };
    ProjectSource::ProjectOverlaySource(Arc::new(ProjectOverlaySource {
        selected_input: snapshot.selected_input.clone(),
        source_text: snapshot.source_text.clone(),
    }))
}

/// `_Export.__init__`, where `build_compiled`'s check sits; with `run`, the export too.
fn exported(artifact: &EmissionArtifactBase, run: bool) -> Result<(), SchemaError> {
    let mut export = _Export::new(&artifact.arena, artifact, &Exec, vec![Value::Int(1)])?;
    if run {
        export.run()?;
    }
    Ok(())
}

/// tests/test_project_editor_overlays.py::test_a_compiled_build_refuses_an_overlay_by_type_past_emission
///
/// INDEX §4 stub: Python patches `check_project_parse_only` (overlays of the disk text) and
/// emission's `require_trusted_sources` (identity) so that an artifact over editor overlays
/// reaches `build_compiled`, which raises `TypeError` ("not editor buffers"). Here that artifact
/// is the probe's verified artifact with its one source tuple replaced by those overlays. The same
/// rebuild keeping the trusted reads passes `_Export.__init__`, so the compiled build's own
/// `require_trusted_sources` is the refusal (Python's last step patches it and builds; here the
/// unforged artifact exports, as a rebuilt graph fails the export's later identity checks).
/// `SchemaError::Python` holds the class only, not the message.
#[test]
fn test_a_compiled_build_refuses_an_overlay_by_type_past_emission() {
    let groups = cases(
        FIXTURE,
        "test_project_editor_overlays",
        "test_a_compiled_build_refuses_an_overlay_by_type_past_emission",
    );
    let case = build_case(&groups[0].1[0]);
    let artifact = case.artifact();
    assert_eq!(
        exported(&with_sources(artifact, overlay), false),
        Err(SchemaError::Python("TypeError"))
    );
    assert_eq!(
        exported(&with_sources(artifact, ProjectSource::clone), false),
        Ok(())
    );
    assert_eq!(exported(artifact, true), Ok(()));
}
