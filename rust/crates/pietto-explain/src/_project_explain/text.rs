//! Mirror of `pietto._project_explain.text` (`src/pietto/_project_explain/text.py`, 403 lines; Pietto 191f0eed).

use pietto_cli_text::_terminal_text::escape_unicode_controls;
use pyvalue::PyError;

use crate::_project_explain::compatibility_matrix_projection::{
    ProjectExplainCapabilityProfile, ProjectExplainLookupSummary,
};
use crate::_project_explain::composition::{
    ProjectExplainArtifactReference, ProjectExplainPayload,
};
use crate::_project_explain::extension_catalog_evidence_projection::{
    ProjectExplainExtensionCatalogSelector, ProjectExplainExtensionCatalogSelectorIdentity,
    ProjectExplainExtensionCatalogTypeReference,
};
use crate::_project_explain::model::{
    PROJECT_EXPLAIN_ARTIFACT_NAME, ProjectExplainDiagnostic, ProjectExplainEnvelope,
};
use crate::_project_explain::package_requirement_projection::ProjectExplainCapabilityKey;

/// py: `_project_explain/text.py:33`
pub fn _text(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "-".to_owned();
    };
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                escaped.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => escaped.push(c),
        }
    }
    escape_unicode_controls(&escaped)
}

fn t(value: &str) -> String {
    _text(Some(value))
}

/// py: `_project_explain/text.py:53`
pub fn _positions(values: &[i64]) -> String {
    let joined: Vec<String> = values.iter().map(i64::to_string).collect();
    format!("[{}]", joined.join(","))
}

/// py: `_project_explain/text.py:57`
pub fn _reference(reference: &ProjectExplainArtifactReference) -> String {
    format!(
        "{}{}",
        reference.kind.value(),
        _positions(&reference.positions)
    )
}

/// py: `_project_explain/text.py:61`
pub fn _key(key: &ProjectExplainCapabilityKey) -> String {
    let operands: Vec<String> = key.operands.iter().map(|value| t(value)).collect();
    format!(
        "domain={} subject={} operation={} operands=[{}] context={} dialect={} extension={}",
        key.domain.value(),
        _text(key.subject.as_deref()),
        _text(key.operation.as_deref()),
        operands.join(","),
        _text(key.context.as_deref()),
        _text(key.dialect.as_deref()),
        _text(key.extension.as_deref()),
    )
}

/// py: `_project_explain/text.py:71`
pub fn _profile(profile: &ProjectExplainCapabilityProfile) -> String {
    let extension = match &profile.extension_identity {
        None => String::new(),
        Some(identity) => format!(
            " extension={}@{}",
            t(identity),
            _text(profile.extension_release.as_deref())
        ),
    };
    format!(
        "{}/{}@{} kind={} target={}@{}{}",
        t(&profile.namespace),
        t(&profile.name),
        t(&profile.profile_release),
        profile.kind.value(),
        t(&profile.database_family),
        t(&profile.target_release),
        extension,
    )
}

/// py: `_project_explain/text.py:86`
pub fn _lookup(lookup: &ProjectExplainLookupSummary) -> String {
    let supports: Vec<&str> = lookup.supports.iter().map(|value| value.value()).collect();
    format!(
        "{} reason={} supports=[{}]",
        lookup.variant.value(),
        _text(lookup.reason.as_deref()),
        supports.join(",")
    )
}

/// py: `_project_explain/text.py:91`
pub fn _type_reference(reference: &ProjectExplainExtensionCatalogTypeReference) -> String {
    if let Some(logical_name) = &reference.logical_name {
        let kind = reference
            .logical_kind
            .expect("AssertionError: logical type references carry a kind");
        return format!(
            "{}:{}/{}",
            reference.kind.value(),
            t(logical_name),
            kind.value()
        );
    }
    let owner = match &reference.extension_identity {
        None => String::new(),
        Some(identity) => format!(" owner={}", t(identity)),
    };
    format!(
        "{}:{}{}",
        reference.kind.value(),
        _text(reference.physical_name.as_deref()),
        owner
    )
}

fn type_list(values: &[std::sync::Arc<ProjectExplainExtensionCatalogTypeReference>]) -> String {
    let rendered: Vec<String> = values.iter().map(|value| _type_reference(value)).collect();
    rendered.join(",")
}

/// py: `_project_explain/text.py:106`
pub fn _selector(selector: &ProjectExplainExtensionCatalogSelector) -> String {
    use ProjectExplainExtensionCatalogSelectorIdentity as I;
    let rendered = match &selector.identity {
        I::TypeReference(identity) => _type_reference(identity),
        I::Callable(identity) => format!(
            "{}({})",
            t(&identity.sql_name),
            type_list(&identity.input_types)
        ),
        I::Operator(identity) => format!(
            "{}/{}({})",
            t(&identity.operator_name),
            identity.arity.value(),
            type_list(&identity.operand_types)
        ),
        I::Cast(identity) => format!(
            "{}->{}",
            _type_reference(&identity.source_type),
            _type_reference(&identity.target_type)
        ),
    };
    format!("{}:{}", selector.family.value(), rendered)
}

/// py: `_project_explain/text.py:133`
pub fn _diagnostic(diagnostic: &ProjectExplainDiagnostic, position: usize) -> String {
    let rendered_location = match &diagnostic.location {
        None => "-".to_owned(),
        Some(location) => {
            let mut rendered = location
                .path
                .as_ref()
                .map_or_else(|| "-".to_owned(), |path| t(&path.value));
            if let Some(line) = location.line {
                rendered.push_str(&format!(":{line}:{}", py_int(location.column)));
            }
            rendered
        }
    };
    let suggestion = match &diagnostic.suggestion {
        None => String::new(),
        Some(suggestion) => format!(" suggestion={}", t(suggestion)),
    };
    format!(
        "  [{position}] {} {} at={rendered_location}: {}{suggestion}",
        diagnostic.severity.value(),
        t(&diagnostic.code),
        t(&diagnostic.message),
    )
}

/// `str(value)` of an optional int.
fn py_int(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |value| value.to_string())
}

fn none_or<T>(lines: &mut Vec<String>, values: &[T], indent: &str) {
    if values.is_empty() {
        lines.push(format!("{indent}none"));
    }
}

/// py: `_project_explain/text.py:152`
pub fn _render_packages(lines: &mut Vec<String>, payload: &ProjectExplainPayload) {
    let section = &payload.package_requirements;
    lines.push(String::new());
    lines.push(format!("Packages ({})", section.packages.len()));
    for package in &section.packages {
        let coordinate = &package.coordinate;
        lines.push(format!(
            "  [{}] {} {}/{}@{} project_path={} content_sha256={}",
            package.position,
            package.role.value(),
            t(&coordinate.namespace),
            t(&coordinate.name),
            t(&coordinate.release),
            t(&package.project_path.value),
            package.content_digest
        ));
        lines.push(format!("    Assets ({})", package.assets.len()));
        none_or(lines, &package.assets, "      ");
        for asset in &package.assets {
            lines.push(format!(
                "      [{}] {} {}",
                asset.position,
                asset.kind.value(),
                t(&asset.path.value)
            ));
        }
        lines.push(format!("    Dependencies ({})", package.dependencies.len()));
        none_or(lines, &package.dependencies, "      ");
        for dependency in &package.dependencies {
            let coordinate = &dependency.coordinate;
            lines.push(format!(
                "      [{}] package[{}] {}/{}@{} locator={} project_path={} sha256={}",
                dependency.position,
                dependency.target_package_position,
                t(&coordinate.namespace),
                t(&coordinate.name),
                t(&coordinate.release),
                dependency.locator_kind.value(),
                t(&dependency.project_path.value),
                dependency.content_digest_pin
            ));
        }
    }
}

/// py: `_project_explain/text.py:186`
pub fn _render_requirements(lines: &mut Vec<String>, payload: &ProjectExplainPayload) {
    let section = &payload.package_requirements;
    lines.push(String::new());
    lines.push("Capability Requirements".to_owned());
    lines.push(format!(
        "  Collections ({})",
        section.requirement_collections.len()
    ));
    none_or(lines, &section.requirement_collections, "    ");
    for collection in &section.requirement_collections {
        lines.push(format!(
            "    package[{}] requested_by=package[{}] role={} identity={}/{} requirements={}",
            collection.declared_by,
            collection.requested_by,
            collection.package_role.value(),
            t(&collection.identity.namespace),
            t(&collection.identity.name),
            _positions(&collection.requirement_positions)
        ));
    }
    lines.push(format!("  Requests ({})", section.requirements.len()));
    none_or(lines, &section.requirements, "    ");
    for request in &section.requirements {
        lines.push(format!(
            "    [{}] package[{}] requested_by=package[{}] occurrence={} {}",
            request.position,
            request.declared_by,
            request.requested_by,
            request.occurrence_position,
            _key(&request.key)
        ));
    }
}

/// py: `_project_explain/text.py:212`
pub fn _render_compatibility(lines: &mut Vec<String>, payload: &ProjectExplainPayload) {
    let section = &payload.compatibility;
    lines.push(String::new());
    lines.push("Compatibility".to_owned());
    lines.push(format!("  Targets ({})", section.targets.len()));
    none_or(lines, &section.targets, "    ");
    for target in &section.targets {
        let overlays: Vec<String> = target
            .supplied_overlays
            .iter()
            .map(|value| _profile(value))
            .collect();
        lines.push(format!(
            "    [{}] {}@{} base={} overlays=[{}]",
            target.position,
            t(&target.database_family),
            t(&target.database_release),
            _profile(&target.base_profile),
            overlays.join(",")
        ));
    }
    lines.push(format!(
        "  Package Target Evaluations ({})",
        section.package_target_evaluations.len()
    ));
    none_or(lines, &section.package_target_evaluations, "    ");
    for evaluation in &section.package_target_evaluations {
        lines.push(format!(
            "    package[{}] target[{}] state={} posture={} availability={} blockers={}",
            evaluation.package_position,
            evaluation.target_position,
            evaluation.state.value(),
            evaluation.evidence_posture.value(),
            evaluation.availability.len(),
            evaluation.blockers.len()
        ));
    }
    lines.push(format!("  Matrix Rows ({})", section.rows.len()));
    none_or(lines, &section.rows, "    ");
    for row in &section.rows {
        lines.push(format!("    requirement[{}]", row.requirement_position));
        if row.cells.is_empty() {
            lines.push("      cells: none".to_owned());
        }
        for cell in &row.cells {
            let detail = match &cell.checked_evidence {
                None => String::new(),
                Some(evidence) => format!(
                    " target_lookup=({}) provider_complete={} provider_unknown={} provider_lookup=({})",
                    _lookup(&evidence.target_lookup),
                    evidence.provider_domain_complete,
                    _text(evidence.provider_unknown_reason.as_deref()),
                    _lookup(&evidence.provider_lookup)
                ),
            };
            let status = cell.checked_status.map_or("-", |status| status.value());
            lines.push(format!(
                "      target[{}] state={} status={status} posture={}{detail}",
                cell.target_position,
                cell.state.value(),
                cell.evidence_posture.value()
            ));
        }
    }
}

/// py: `_project_explain/text.py:263`
pub fn _render_catalogs(lines: &mut Vec<String>, payload: &ProjectExplainPayload) {
    let contexts = &payload.extension_catalog_evidence.contexts;
    lines.push(String::new());
    lines.push(format!("Extension Catalog Evidence ({})", contexts.len()));
    none_or(lines, contexts, "  ");
    for context in contexts {
        lines.push(format!(
            "  package[{}] target[{}] collection={}/{}",
            context.package_position,
            context.target_position,
            t(&context.collection.namespace),
            t(&context.collection.name)
        ));
        lines.push(format!("    Catalogs ({})", context.catalogs.len()));
        none_or(lines, &context.catalogs, "      ");
        for catalog in &context.catalogs {
            let (reference, target) = (&catalog.reference, &catalog.target);
            lines.push(format!(
                "      [{}] {}/{}@{} target={}@{} extension={}@{} sha256={} sources={}",
                catalog.position,
                t(&reference.namespace),
                t(&reference.name),
                t(&reference.release),
                t(&target.database_family),
                t(&target.database_release),
                t(&target.extension_identity),
                t(&target.extension_release),
                catalog.content_sha256,
                catalog.source_occurrences.len()
            ));
        }
        lines.push(format!("    Requirements ({})", context.requirements.len()));
        for requirement in &context.requirements {
            let exact_group = requirement
                .exact_group
                .as_ref()
                .map_or("-", |group| group.state.value());
            let completeness = requirement
                .completeness
                .as_ref()
                .map_or("-", |completeness| completeness.state.value());
            lines.push(format!(
                "      requirement[{}] selector={} selection={} selected_catalog={} exact_group={exact_group} unmodeled={} completeness={completeness}",
                requirement.requirement_position,
                _selector(&requirement.selector),
                requirement.selection.outcome.value(),
                _text(
                    requirement
                        .selected_catalog_position
                        .map(|position| position.to_string())
                        .as_deref()
                ),
                requirement.unmodeled_blockers.len()
            ));
        }
    }
}

/// py: `_project_explain/text.py:316`
pub fn _render_portability(lines: &mut Vec<String>, payload: &ProjectExplainPayload) {
    let portability = &payload.portability;
    lines.push(String::new());
    lines.push("Portability".to_owned());
    lines.push(format!(
        "  project: {} reason={} requirements={}",
        portability.classification.value(),
        _text(portability.reason.map(|reason| reason.value())),
        portability.requirements_evaluated
    ));
    lines.push(format!(
        "  Requirements ({})",
        portability.requirements.len()
    ));
    none_or(lines, &portability.requirements, "    ");
    for requirement in &portability.requirements {
        let gaps: Vec<String> = requirement
            .definite_gaps
            .iter()
            .map(|gap| format!("target[{}]={}", gap.target_position, gap.status.value()))
            .collect();
        lines.push(format!(
            "    [{}] {} reason={} definite_gaps=[{}]",
            requirement.requirement_position,
            requirement.classification.value(),
            _text(requirement.reason.map(|reason| reason.value())),
            gaps.join(",")
        ));
    }
}

/// py: `_project_explain/text.py:345`
pub fn _render_explanations(lines: &mut Vec<String>, payload: &ProjectExplainPayload) {
    let explanations = &payload.requirement_explanations;
    lines.push(String::new());
    lines.push(format!("Requirement Explanations ({})", explanations.len()));
    none_or(lines, explanations, "  ");
    for (position, explanation) in explanations.iter().enumerate() {
        lines.push(format!(
            "  [{position}] request={} declared_by={} requested_by={} portability={}",
            _reference(&explanation.request),
            _reference(&explanation.declared_by),
            _reference(&explanation.requested_by),
            _reference(&explanation.portability)
        ));
        if explanation.targets.is_empty() {
            lines.push("    targets: none".to_owned());
        }
        for target in &explanation.targets {
            let extension = target
                .extension_evidence
                .as_ref()
                .map_or_else(|| "-".to_owned(), |reference| _reference(reference));
            let sources: Vec<String> = target
                .source_evidence
                .iter()
                .map(|reference| _reference(reference))
                .collect();
            lines.push(format!(
                "    target={} evaluation={} cell={} extension={extension} sources=[{}]",
                _reference(&target.target),
                _reference(&target.evaluation),
                _reference(&target.matrix_cell),
                sources.join(",")
            ));
        }
    }
}

/// py: `_project_explain/text.py:369`
pub fn render_project_explain_text(envelope: &ProjectExplainEnvelope) -> Result<String, PyError> {
    envelope.__post_init__()?;
    let mut lines = vec![
        PROJECT_EXPLAIN_ARTIFACT_NAME.to_owned(),
        format!("format: {}", envelope.format.value()),
        format!(
            "status: {}",
            if envelope.ok { "success" } else { "failure" }
        ),
        String::new(),
        format!("Diagnostics ({})", envelope.diagnostics.len()),
    ];
    none_or(&mut lines, &envelope.diagnostics, "  ");
    for (position, diagnostic) in envelope.diagnostics.iter().enumerate() {
        lines.push(_diagnostic(diagnostic, position));
    }
    if !envelope.ok {
        lines.extend([
            String::new(),
            "Payload".to_owned(),
            "  unavailable".to_owned(),
        ]);
        return Ok(lines.join("\n") + "\n");
    }
    let Some(payload) = &envelope.payload else {
        return Err(crate::_project_explain::model::type_error(
            "Successful Project Explain text requires an exact payload.",
        ));
    };
    _render_packages(&mut lines, payload);
    _render_requirements(&mut lines, payload);
    _render_compatibility(&mut lines, payload);
    _render_catalogs(&mut lines, payload);
    _render_portability(&mut lines, payload);
    _render_explanations(&mut lines, payload);
    Ok(lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    /// Controls are escaped and a backslash doubled, so every value reads back one way (ported
    /// from `tests/test_cli_project_explain.py`).
    #[test]
    fn text_values_escape_controls_and_keep_backslashes_unambiguous() {
        assert_eq!(
            super::_text(Some("a\\b\t\u{7f}\u{9b}\u{202e}\u{2028}")),
            "a\\\\b\\t\\x7f\\u009b\\u202e\\u2028"
        );
        assert_eq!(super::_text(None), "-");
    }
}
