//! The window capability table and its lookup, ported from Pietto 0.2.3's
//! `tests/test_ir_window_dual_backend_lowering.py`
//! (`test_window_capability_fact_inventory_keys_evidence_and_privacy_are_exact` and
//! `test_window_capability_lookup_found_absent_unknown_and_conflict_are_exact`), whose subject
//! module `pietto.semantic.capability_windows` leaves the tree.

use std::collections::HashSet;
use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{
    CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence, CapabilityEvidenceSource,
    CapabilityFact, CapabilityKey, CapabilityReasonCode, CapabilitySupport,
};
use pietto_semantic::semantic::capability_lookup::{CapabilityLookupResult, lookup_capability};
use pietto_semantic::semantic::capability_windows::{
    _WINDOW_CAPABILITY_FACTS, window_lookup_inputs,
};

const IDENTITIES: [&str; 11] = [
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
];
const ORDER: [&str; 3] = ["WINDOW", "window_result", "mandatory_local_order"];
const ZERO: [&str; 2] = ["0", "no_argument"];
const OFFSET: [&str; 2] = ["1..3", "bounded_value_optional_offset_default"];
const OFFSET_NULLS: &str = "any_nullable_0_2_or_default_omitted_2";
const LOWERING: [&str; 4] = ["WindowCallIR", "OVER", "partition_by", "order_by"];
const POSTGRESQL_FRAME: &str = "rows_groups_offset_free_range_all_exclude";
const MYSQL_FRAME: &str = "rows_offset_free_range_omitted_exclude";

fn signature_operands(case: usize) -> Vec<&'static str> {
    let local = |arity: [&'static str; 2], result: &'static str, nulls: &'static str| {
        vec![
            arity[0], arity[1], result, nulls, ORDER[0], ORDER[1], ORDER[2],
        ]
    };
    let resolved = |arity: &'static str, shape: &'static str| {
        let order = "mandatory_resolved_order";
        vec![arity, shape, "T", "nullable", ORDER[0], ORDER[1], order]
    };
    match case {
        0..=2 => local(ZERO, "Int", "non_null"),
        3 | 4 => local(ZERO, "Float", "non_null"),
        5 => local(["1", "positive_int_literal"], "Int", "non_null"),
        6 | 7 => local(OFFSET, "T", OFFSET_NULLS),
        8 | 9 => resolved("1", "bounded_value"),
        _ => resolved("2", "bounded_value_positive_int_literal"),
    }
}

fn lowering_operands(subject: &str, dialect: &str) -> Vec<&'static str> {
    let mut operands = LOWERING.to_vec();
    match subject {
        "first_value" | "last_value" | "nth_value" => {
            operands.push(if dialect == "postgresql" {
                POSTGRESQL_FRAME
            } else {
                MYSQL_FRAME
            });
            operands.push("respect_nulls");
            operands.push(if subject == "nth_value" {
                "from_first"
            } else {
                "from_forbidden"
            });
        }
        "lag" | "lead" => operands.push("respect_nulls"),
        _ => {}
    }
    operands
}

fn key(
    subject: &str,
    operation: &str,
    operands: &[&str],
    context: &str,
    dialect: Option<&str>,
    extension: Option<&str>,
) -> Arc<CapabilityKey> {
    Arc::new(
        CapabilityKey::new(
            CapabilityDomain::WindowFunction,
            Some(subject),
            Some(operation),
            operands,
            Some(context),
            dialect,
            extension,
        )
        .expect("key"),
    )
}

fn lookup(key: &Arc<CapabilityKey>) -> CapabilityLookupResult {
    let (facts, complete, reason) = window_lookup_inputs(key);
    lookup_capability(key, facts, complete, reason).expect("lookup")
}

#[test]
fn window_capability_fact_inventory_keys_and_evidence_are_exact() {
    let facts = &*_WINDOW_CAPABILITY_FACTS;
    assert_eq!(facts.len(), 33);
    assert_eq!(facts.iter().collect::<HashSet<_>>().len(), 33);
    for (case, fact) in facts.iter().enumerate() {
        let at = format!("fact {case}");
        let key = &fact.key;
        assert_eq!(key.domain, CapabilityDomain::WindowFunction, "{at}");
        assert_eq!(fact.support, CapabilitySupport::Supported, "{at}");
        assert_eq!(
            fact.disposition.kind,
            CapabilityDispositionKind::None,
            "{at}"
        );
        assert_eq!(key.extension, None, "{at}");
        let subject = IDENTITIES[case % 11];
        assert_eq!(key.subject.as_deref(), Some(subject), "{at}");
        let operands: Vec<&str> = key.operands.iter().map(String::as_str).collect();
        if case < 11 {
            assert_eq!(key.operation.as_deref(), Some("signature"), "{at}");
            assert_eq!(key.context.as_deref(), Some("window_signature"), "{at}");
            assert_eq!(key.dialect, None, "{at}");
            assert_eq!(operands, signature_operands(case), "{at}");
            let sources: Vec<_> = fact.evidence.iter().map(|item| item.source).collect();
            assert_eq!(
                sources,
                [
                    CapabilityEvidenceSource::SemanticCatalog,
                    CapabilityEvidenceSource::SemanticProcedure,
                    CapabilityEvidenceSource::Ir,
                ],
                "{at}"
            );
            let last = &fact.evidence[2];
            assert_eq!(last.source_path, "src/pietto/ir/lowering.py", "{at}");
            assert_eq!(last.source_reference, "_lower_window_expr", "{at}");
        } else {
            let (dialect, backend, path, reference) = if case < 22 {
                let path = "src/pietto/sql/expressions.py";
                ("postgresql", "postgresql", path, "render_window_call_sql")
            } else {
                let path = "src/pietto/sql/mysql_expressions.py";
                ("mysql", "private-mysql", path, "render_mysql_window_call")
            };
            assert_eq!(key.operation.as_deref(), Some("lowering"), "{at}");
            assert_eq!(key.context.as_deref(), Some("window_lowering"), "{at}");
            assert_eq!(key.dialect.as_deref(), Some(dialect), "{at}");
            assert_eq!(operands, lowering_operands(subject, dialect), "{at}");
            let [evidence] = fact.evidence.as_slice() else {
                panic!("{at}: one evidence item")
            };
            assert_eq!(evidence.source, CapabilityEvidenceSource::Backend, "{at}");
            assert_eq!(
                (
                    evidence.source_path.as_str(),
                    evidence.source_reference.as_str(),
                    evidence.dialect.as_deref(),
                    evidence.backend.as_deref(),
                ),
                (path, reference, Some(dialect), Some(backend)),
                "{at}"
            );
        }
    }
}

#[test]
fn window_capability_lookup_found_absent_unknown_and_conflict_are_exact() {
    let facts = &*_WINDOW_CAPABILITY_FACTS;
    for index in [0, 11, 22] {
        let fact = &facts[index];
        let CapabilityLookupResult::Found(found) = lookup(&fact.key) else {
            panic!("fact {index} is found")
        };
        assert!(Arc::ptr_eq(&found.fact, fact), "fact {index}");
    }
    let mut float = signature_operands(0);
    float[2] = "Float";
    let absent = key(
        "row_number",
        "signature",
        &float,
        "window_signature",
        None,
        None,
    );
    let CapabilityLookupResult::Absent(result) = lookup(&absent) else {
        panic!("a Float row_number is absent")
    };
    assert_eq!(result.key, absent);
    assert_eq!(result.reason, CapabilityReasonCode::NoCatalogEntry);
    let unknown = [
        key(
            "future_rank",
            "signature",
            &signature_operands(0),
            "window_signature",
            None,
            None,
        ),
        key(
            "rank",
            "lowering",
            &LOWERING,
            "window_lowering",
            Some("sqlite"),
            None,
        ),
        key(
            "rank",
            "lowering",
            &LOWERING,
            "window_lowering",
            Some("postgresql"),
            Some("vendor.rank"),
        ),
    ];
    for key in &unknown {
        let CapabilityLookupResult::Unknown(result) = lookup(key) else {
            panic!("{key:?} is unknown")
        };
        assert_eq!(result.reason, CapabilityReasonCode::NotEvidenced, "{key:?}");
    }
    let first = facts[0].clone();
    let evidence = CapabilityEvidence::new(
        CapabilityEvidenceSource::Test,
        "rust/crates/pietto-semantic/tests/capability_windows.rs",
        "synthetic conflicting window evidence",
        None,
        None,
        None,
        None,
    )
    .expect("evidence");
    let second = Arc::new(CapabilityFact {
        evidence: vec![Arc::new(evidence)],
        ..(*first).clone()
    });
    let pair = [first.clone(), second.clone()];
    let CapabilityLookupResult::Conflict(result) =
        lookup_capability(&first.key, &pair, true, None).expect("lookup")
    else {
        panic!("two facts for one key conflict")
    };
    assert_eq!(result.reason, CapabilityReasonCode::ConflictingEvidence);
    assert_eq!(result.evidence, pair);
}
