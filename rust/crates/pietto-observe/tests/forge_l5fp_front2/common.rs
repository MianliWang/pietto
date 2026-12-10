//! The differential harness's checks (`tests/_pietto_differential_harness.py`) over the oracle's
//! module dump (`tests/fixtures/module.vectors`, read by `support`).

use pietto_observe::_project::module_pure_boundary::{
    ProjectPureDocument, ProjectPureField, ProjectPureOutcome, ProjectPureRecord, ProjectPureTag, ProjectPureValue,
};
use pyvalue::PyStr;

pub use crate::support::{Case, Expected};

/// The committed dump of the frozen module vectors.
pub fn corpus() -> Vec<Case> {
    crate::support::dumps("module").swap_remove(0).1
}

/// The portable document of one dumped case.
pub fn document(case: &Case) -> ProjectPureDocument {
    let tag = |value: &str| match value {
        "s" => ProjectPureTag::Text,
        "i" => ProjectPureTag::Integer,
        "e" => ProjectPureTag::Enumeration,
        "b" => ProjectPureTag::Boolean,
        "n" => ProjectPureTag::Absent,
        other => panic!("unknown module tag {other:?}"),
    };
    ProjectPureDocument {
        records: (case.records.iter())
            .map(|record| ProjectPureRecord {
                kind: record.kind.clone(),
                fields: (record.fields.iter())
                    .map(|field| ProjectPureField {
                        key: PyStr::clone(&field.key),
                        value: ProjectPureValue {
                            tag: tag(&field.tag),
                            text: field.text.clone(),
                            integer: field.integer,
                            boolean: field.boolean,
                        },
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The expected status of a case (`None` for an expected exception).
pub fn status(case: &Case) -> Option<&str> {
    match &case.expected {
        Expected::Outcome { status, .. } => Some(status),
        Expected::Exception(_) => None,
    }
}

/// `validate_vector`: every schema violation of one case, empty when it is exact.
pub fn validate_case(case: &Case) -> Vec<&'static str> {
    let mut violations = Vec::new();
    if case.id.is_empty() {
        violations.push("vector identifier is empty");
    } else if !(case.id.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        violations.push("vector identifier is not lowercase ascii");
    }
    let Expected::Outcome { status, record, field, bytes } = &case.expected else {
        violations.push("vector expected status is not an exact status");
        return violations;
    };
    if status == "ok" {
        match bytes {
            None => violations.push("an accepted vector must store its expected payload"),
            Some(bytes) if !bytes.ends_with(b"\n") => {
                violations.push("an accepted vector payload must end with one newline");
            }
            Some(_) => {}
        }
        if record.is_some() {
            violations.push("an accepted vector carries no record coordinate");
        }
        if field.is_some() {
            violations.push("an accepted vector carries no field coordinate");
        }
        return violations;
    }
    if bytes.is_some() {
        violations.push("a rejected vector stores no payload");
    }
    if field.is_some() && record.is_none() {
        violations.push("a field coordinate requires its record coordinate");
    }
    if record.is_none() && !["empty_document", "missing_header_record"].contains(&status.as_str()) {
        violations.push("this rejection status requires a record coordinate");
    }
    violations
}

/// `validate_corpus`: fail closed on a malformed case or a duplicate case identifier.
pub fn validate_corpus(cases: &[Case]) -> Result<(), String> {
    if cases.is_empty() {
        return Err("the vector corpus must not be empty".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for (position, case) in cases.iter().enumerate() {
        let violations = validate_case(case);
        if !violations.is_empty() {
            return Err(format!("vector at position {position} is malformed: {}", violations.join("; ")));
        }
        if !seen.insert(&case.id) {
            return Err(format!("duplicate vector identifier at position {position}"));
        }
    }
    Ok(())
}

/// `_compare`: the first field where the outcome disagrees with the stored expectation.
pub fn compare(case: &Case, outcome: &ProjectPureOutcome) -> Option<&'static str> {
    let Expected::Outcome { status, record, field, bytes } = &case.expected else {
        return Some("status");
    };
    if outcome.status.value() != status {
        return Some("status");
    }
    if status == "ok" {
        return (outcome.canonical_bytes != *bytes).then_some("canonical_bytes");
    }
    if outcome.record_position != *record {
        return Some("record_position");
    }
    (outcome.field_position != *field).then_some("field_position")
}

/// `run_corpus(...).failed`: validated first, then each failure's (identifier, detail).
pub fn run_corpus(cases: &[Case]) -> Result<Vec<(String, &'static str)>, String> {
    validate_corpus(cases)?;
    let evaluate = pietto_observe::_project::module_pure_boundary::evaluate_pure_document;
    Ok((cases.iter())
        .filter_map(|case| {
            let outcome = evaluate(&document(case)).expect("the boundary is total");
            compare(case, &outcome).map(|detail| (case.id.clone(), detail))
        })
        .collect())
}
