//! Table facts of the `semantic.capability_*` providers, ported from the 0.2.3 Python tests
//! `test_semantic_logical_type_literal_parameter_nullability_inventory.py` (inventory),
//! `test_semantic_scalar_function_operator_signature_facts.py` (signatures),
//! `test_semantic_capability_facts.py` (facts) and `test_semantic_capability_catalog.py`
//! (catalog): their non-forge functions, each named in the doc line of its test. Expected
//! values are the Python tests' literals; `capabilities.rs` replays the whole oracle dump.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_semantic::semantic::capability_aggregates::_AGGREGATE_CAPABILITY_FACTS;
use pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlockerKind;
use pietto_semantic::semantic::capability_contexts::_CAPABILITY_CONTEXT_FACTS;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind as Dk, CapabilityDomain as D,
    CapabilityEvidence, CapabilityEvidenceSource as Src, CapabilityFact, CapabilityKey,
    CapabilityReasonCode as Rc, CapabilitySupport as Sup,
};
use pietto_semantic::semantic::capability_inventory as inv;
use pietto_semantic::semantic::capability_lookup::{
    Absent, CapabilityLookupResult as R, Conflict, Found, Unknown, lookup_capability,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileKind, CapabilityProfileTargetKind, CapabilityRequirementCollection,
    CapabilityRequirementCollectionIdentity,
};
use pietto_semantic::semantic::capability_providers::canonical_capability_provider_inputs;
use pietto_semantic::semantic::capability_signatures as sig;
use pietto_semantic::semantic::capability_windows::_WINDOW_CAPABILITY_FACTS;
use pietto_semantic::semantic::catalog::BUILTIN_FUNCTIONS;

type Fact = Arc<CapabilityFact>;

/// The evidence layer order both inventories lock (the Python tests' `rank` tuple).
const LAYERS: [Src; 11] = [
    Src::GrammarAst,
    Src::SemanticCatalog,
    Src::SemanticProcedure,
    Src::SemanticModel,
    Src::Ir,
    Src::Backend,
    Src::Project,
    Src::Public,
    Src::Roadmap,
    Src::Test,
    Src::Spec,
];

const PG_THEN_MYSQL: [(Option<&str>, Option<&str>); 2] = [
    (Some("postgresql"), Some("postgresql")),
    (Some("mysql"), Some("private-mysql")),
];

fn key(
    domain: D,
    subject: Option<&str>,
    operation: Option<&str>,
    operands: &[&str],
    context: Option<&str>,
) -> Arc<CapabilityKey> {
    Arc::new(CapabilityKey::new(domain, subject, operation, operands, context, None, None).unwrap())
}

/// `CapabilityKey(domain, subject, operation, operands, "expression")`.
fn expr(domain: D, subject: &str, operation: &str, operands: &[&str]) -> Arc<CapabilityKey> {
    key(
        domain,
        Some(subject),
        Some(operation),
        operands,
        Some("expression"),
    )
}

/// Python `dataclasses.replace(key, ...)`: the edit, then the carrier's own validation.
fn replace(key: &CapabilityKey, edit: impl FnOnce(&mut CapabilityKey)) -> Arc<CapabilityKey> {
    let mut key = key.clone();
    edit(&mut key);
    key.__post_init__().unwrap();
    Arc::new(key)
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn scoped(key: &CapabilityKey, dialect: &str, extension: Option<&str>) -> Arc<CapabilityKey> {
    replace(key, |k| {
        k.dialect = Some(dialect.to_owned());
        k.extension = extension.map(str::to_owned);
    })
}

fn inv_lookup(key: &Arc<CapabilityKey>) -> R {
    let (facts, complete) = inv::inventory_lookup_inputs(key);
    lookup_capability(key, facts, complete, None).unwrap()
}

fn sig_lookup(key: &Arc<CapabilityKey>) -> R {
    let (facts, complete, reason) = sig::signature_lookup_inputs(key);
    lookup_capability(key, facts, complete, reason).unwrap()
}

fn found(result: R) -> Fact {
    match result {
        R::Found(found) => found.fact.clone(),
        other => panic!("not Found: {other:?}"),
    }
}

fn unknown(reason: Rc) -> R {
    R::Unknown(Arc::new(Unknown::new(reason).unwrap()))
}

fn absent(key: &Arc<CapabilityKey>) -> R {
    R::Absent(Arc::new(
        Absent::new(key.clone(), Rc::NoCatalogEntry).unwrap(),
    ))
}

fn reasons(fact: &CapabilityFact) -> HashSet<Option<Rc>> {
    fact.evidence.iter().map(|entry| entry.reason).collect()
}

fn backends(fact: &CapabilityFact) -> Vec<&CapabilityEvidence> {
    fact.evidence
        .iter()
        .filter(|entry| entry.source == Src::Backend)
        .map(|entry| &**entry)
        .collect()
}

fn backend_scopes(fact: &CapabilityFact) -> Vec<(Option<&str>, Option<&str>)> {
    backends(fact)
        .iter()
        .map(|entry| (entry.dialect.as_deref(), entry.backend.as_deref()))
        .collect()
}

fn unique<T: std::hash::Hash + Eq>(items: &[T]) -> bool {
    items.iter().collect::<HashSet<_>>().len() == items.len()
}

/// Nonempty, duplicate-free evidence in the locked layer order. 0.2.3 also required each
/// `source_path` to be a file of its checkout; those name the Python sources the switch removes,
/// so only their relative form is kept.
fn assert_evidence_layered(fact: &CapabilityFact) {
    assert!(!fact.evidence.is_empty(), "{fact:?}");
    assert!(unique(&fact.evidence), "{fact:?}");
    let rank: Vec<usize> = fact
        .evidence
        .iter()
        .map(|entry| {
            LAYERS
                .iter()
                .position(|layer| *layer == entry.source)
                .unwrap()
        })
        .collect();
    assert!(rank.is_sorted(), "{fact:?}");
    for entry in &fact.evidence {
        let path = &entry.source_path;
        assert!(!path.starts_with('/') && !path.contains(".."), "{path}");
    }
}

fn concat(families: &[&[Fact]]) -> Vec<Fact> {
    families
        .iter()
        .flat_map(|family| family.iter().cloned())
        .collect()
}

fn subject_of(fact: &CapabilityFact) -> &str {
    fact.key.subject.as_deref().unwrap_or_default()
}

fn operation_of(fact: &CapabilityFact) -> &str {
    fact.key.operation.as_deref().unwrap_or_default()
}

// ---- inventory: logical types, literals, parameters, nullability ----

/// py: `test_four_fact_tuples_counts_order_and_combined_identity_are_exact`
#[test]
fn inventory_families_counts_order_and_combined_identity() {
    let lens = [
        inv::_LOGICAL_TYPE_FACTS.len(),
        inv::_LITERAL_FACTS.len(),
        inv::_PARAMETER_FACTS.len(),
        inv::_NULLABILITY_FACTS.len(),
    ];
    assert_eq!(lens, [22, 13, 3, 3]);
    let combined = &*inv::_CAPABILITY_FACTS;
    assert_eq!(
        *combined,
        concat(&[
            &inv::_LOGICAL_TYPE_FACTS,
            &inv::_LITERAL_FACTS,
            &inv::_PARAMETER_FACTS,
            &inv::_NULLABILITY_FACTS,
        ])
    );
    assert_eq!(combined.len(), 41);
    assert!(unique(combined));
    let first: Vec<&str> = combined[..11].iter().map(|f| subject_of(f)).collect();
    assert_eq!(
        first,
        [
            "Any",
            "Bool",
            "Bytes",
            "Date",
            "Decimal",
            "Float",
            "Int",
            "Json",
            "Text",
            "Timestamp",
            "UUID"
        ]
    );
}

fn membership(subject: &str) -> Arc<CapabilityKey> {
    key(
        D::LogicalType,
        Some(subject),
        Some("catalog_membership"),
        &[],
        Some("builtin_registry"),
    )
}

/// py: `test_builtin_catalog_membership_facts_are_supported`
#[test]
fn builtin_catalog_membership_facts_are_supported() {
    for subject in [
        "Any",
        "Bool",
        "Bytes",
        "Date",
        "Decimal",
        "Float",
        "Int",
        "Json",
        "Text",
        "Timestamp",
        "UUID",
    ] {
        let fact = found(inv_lookup(&membership(subject)));
        assert_eq!(fact.support, Sup::Supported, "{subject}");
        assert_eq!(fact.disposition.kind, Dk::None, "{subject}");
    }
}

/// py: `test_declaration_kind_facts_are_supported`
#[test]
fn declaration_kind_facts_are_supported() {
    for subject in ["type_alias", "enum", "shape"] {
        let key = key(
            D::LogicalType,
            Some(subject),
            Some("declaration_kind"),
            &[],
            Some("semantic_model"),
        );
        assert_eq!(found(inv_lookup(&key)).support, Sup::Supported, "{subject}");
    }
}

/// py: `test_internal_and_deferred_logical_type_facts_fail_closed`
#[test]
fn internal_and_deferred_logical_types_fail_closed() {
    for (subject, reason, disposition) in [
        ("<unknown>", Rc::UnresolvedExpression, Dk::None),
        ("Null", Rc::NullLiteralNoConcreteType, Dk::None),
        ("DateTime", Rc::NoCatalogEntry, Dk::Deferred),
        ("Time", Rc::NoCatalogEntry, Dk::Deferred),
        ("Interval", Rc::NoCatalogEntry, Dk::Deferred),
        ("Money", Rc::NoCatalogEntry, Dk::Deferred),
        ("Currency", Rc::NoCatalogEntry, Dk::Deferred),
    ] {
        let fact = found(inv_lookup(&membership(subject)));
        assert_eq!(fact.support, Sup::ExplicitlyUnsupported, "{subject}");
        assert_eq!(fact.disposition.kind, disposition, "{subject}");
        assert!(reasons(&fact).contains(&Some(reason)), "{subject}");
    }
}

/// py: `test_supported_literal_results_are_exact`
#[test]
fn supported_literal_results_are_exact() {
    for (subject, operands) in [
        ("integer", ["Int", "non_null"]),
        ("float", ["Float", "non_null"]),
        ("text", ["Text", "non_null"]),
        ("boolean", ["Bool", "non_null"]),
        ("null", ["no_concrete_type", "unknown"]),
    ] {
        let key = expr(D::Literal, subject, "result", &operands);
        assert_eq!(found(inv_lookup(&key)).support, Sup::Supported, "{subject}");
    }
}

/// py: `test_unsupported_literal_categories_are_explicit`
#[test]
fn unsupported_literal_categories_are_explicit() {
    for (subject, disposition) in [
        ("Any", Dk::None),
        ("Bytes", Dk::None),
        ("Date", Dk::Deferred),
        ("Decimal", Dk::None),
        ("Json", Dk::None),
        ("Timestamp", Dk::Deferred),
        ("UUID", Dk::None),
        ("Enum", Dk::None),
    ] {
        let fact = found(inv_lookup(&expr(D::Literal, subject, "result", &[])));
        assert_eq!(fact.support, Sup::ExplicitlyUnsupported, "{subject}");
        assert_eq!(fact.disposition.kind, disposition, "{subject}");
        assert!(
            reasons(&fact).contains(&Some(Rc::NotEvidenced)),
            "{subject}"
        );
    }
}

fn declare(subject: &str) -> Arc<CapabilityKey> {
    key(
        D::Parameter,
        Some(subject),
        Some("declare"),
        &["name", "TypeExpr"],
        Some("callable_declaration"),
    )
}

/// py: `test_callable_declaration_parameter_facts_are_supported`
#[test]
fn callable_declaration_parameter_facts_are_supported() {
    for subject in ["constraint", "derive"] {
        assert_eq!(found(inv_lookup(&declare(subject))).support, Sup::Supported);
    }
}

/// py: `test_runtime_sql_parameter_substitution_is_explicitly_out_of_scope`
#[test]
fn runtime_sql_parameter_substitution_is_out_of_scope() {
    let key = key(
        D::Parameter,
        Some("runtime_sql_parameter"),
        Some("substitute"),
        &[],
        Some("runtime_execution"),
    );
    let fact = found(inv_lookup(&key));
    assert_eq!(fact.support, Sup::ExplicitlyUnsupported);
    let expected = CapabilityDisposition::new(
        Dk::OutOfScope,
        Some("Pietto charter"),
        Some(
            "runtime substitution and prepared-statement execution are host/database responsibilities",
        ),
    )
    .unwrap();
    assert_eq!(*fact.disposition, expected);
}

fn nullability(subject: &str, result: &str) -> Arc<CapabilityKey> {
    key(
        D::LogicalType,
        Some(subject),
        Some("effective_nullability"),
        &[result],
        Some("type_expression"),
    )
}

/// py: `test_declared_nullability_mappings_are_exact`
#[test]
fn declared_nullability_mappings_are_exact() {
    for (subject, result, reason) in [
        ("implicit", "unknown", Some(Rc::UnknownNullability)),
        ("nullable", "nullable", None),
        ("not_null", "non_null", None),
    ] {
        let fact = found(inv_lookup(&nullability(subject, result)));
        assert_eq!(fact.support, Sup::Supported, "{subject}");
        assert!(reasons(&fact).contains(&reason), "{subject}");
    }
}

/// py: `test_null_literal_is_distinct_from_null_and_unknown_logical_spellings`
#[test]
fn null_literal_is_distinct_from_logical_null_and_unknown() {
    let literal = inv::_LITERAL_FACTS
        .iter()
        .find(|f| subject_of(f) == "null")
        .unwrap();
    assert_eq!(
        literal.key.operands,
        owned(&["no_concrete_type", "unknown"])
    );
    assert_eq!(literal.support, Sup::Supported);
    let logical: HashSet<&str> = inv::_LOGICAL_TYPE_FACTS
        .iter()
        .filter(|f| operation_of(f) == "catalog_membership")
        .map(|f| subject_of(f))
        .collect();
    assert!(logical.contains("Null") && logical.contains("<unknown>"));
    assert!(!logical.contains("null"));
}

/// py: `test_each_fact_has_unique_evidence_in_locked_layer_order`
#[test]
fn inventory_evidence_is_unique_and_layered() {
    for fact in inv::_CAPABILITY_FACTS.iter() {
        assert_evidence_layered(fact);
    }
}

/// py: `test_supported_literals_have_ordered_postgresql_and_private_mysql_scope`
#[test]
fn supported_literals_have_ordered_postgresql_and_private_mysql_scope() {
    for subject in ["integer", "float", "text", "boolean", "null"] {
        let fact = inv::_LITERAL_FACTS
            .iter()
            .find(|f| subject_of(f) == subject)
            .unwrap();
        assert_eq!(backend_scopes(fact), PG_THEN_MYSQL, "{subject}");
    }
}

/// py: `test_every_inventory_fact_resolves_to_found_with_exact_identity`
#[test]
fn every_inventory_fact_is_found_by_identity() {
    for fact in inv::_CAPABILITY_FACTS.iter() {
        assert!(Arc::ptr_eq(&found(inv_lookup(&fact.key)), fact), "{fact:?}");
    }
}

/// py: `test_unlisted_complete_builtin_catalog_spelling_resolves_absent`
#[test]
fn unlisted_complete_inventory_spellings_are_absent() {
    let keys = [
        membership("FutureScalar"),
        key(
            D::LogicalType,
            Some("future_kind"),
            Some("declaration_kind"),
            &[],
            Some("semantic_model"),
        ),
        expr(D::Literal, "integer", "result", &["Float", "non_null"]),
        nullability("implicit", "nullable"),
    ];
    for key in &keys {
        assert_eq!(inv_lookup(key), absent(key), "{key:?}");
    }
}

/// py: `test_incomplete_query_parameter_binding_resolves_unknown`
#[test]
fn incomplete_query_parameter_binding_is_unknown() {
    let key = key(
        D::Parameter,
        Some("query_placeholder"),
        Some("bind"),
        &[],
        Some("query_expression"),
    );
    let (facts, complete) = inv::inventory_lookup_inputs(&key);
    assert_eq!(facts, inv::_PARAMETER_FACTS.as_slice());
    assert!(!complete);
    assert_eq!(inv_lookup(&key), unknown(Rc::NotEvidenced));
}

/// py: `test_dialect_and_extension_keyed_zero_matches_resolve_unknown`
#[test]
fn dialect_and_extension_keyed_inventory_zero_matches_are_unknown() {
    let keys = [
        scoped(
            &expr(D::Literal, "integer", "result", &["Int", "non_null"]),
            "postgresql",
            None,
        ),
        scoped(&membership("Int"), "postgresql", Some("future")),
        scoped(&declare("constraint"), "postgresql", None),
        scoped(
            &nullability("implicit", "unknown"),
            "postgresql",
            Some("future"),
        ),
    ];
    for key in &keys {
        let (facts, complete) = inv::inventory_lookup_inputs(key);
        assert!(!facts.is_empty() && !complete, "{key:?}");
        assert_eq!(inv_lookup(key), unknown(Rc::NotEvidenced), "{key:?}");
    }
}

/// py: `test_lookup_folds_duplicates_and_preserves_distinct_same_key_conflicts`
#[test]
fn lookup_folds_duplicates_and_keeps_same_key_conflicts() {
    let fact = &inv::_CAPABILITY_FACTS[0];
    let twice = [fact.clone(), fact.clone()];
    assert_eq!(
        lookup_capability(&fact.key, &twice, true, None).unwrap(),
        R::Found(Arc::new(Found::new(fact.clone())))
    );
    let evidence = CapabilityEvidence::new(
        Src::Test,
        "tests/test_semantic_logical_type_literal_parameter_nullability_inventory.py",
        "injected distinct same-key conflict",
        Some(Rc::ConflictingEvidence),
        None,
        None,
        None,
    )
    .unwrap();
    let conflict = Arc::new(
        CapabilityFact::new(
            fact.key.clone(),
            Sup::ExplicitlyUnsupported,
            fact.disposition.clone(),
            vec![Arc::new(evidence)],
        )
        .unwrap(),
    );
    let pair = vec![fact.clone(), conflict];
    let expected = Conflict::new(Rc::ConflictingEvidence, pair.clone()).unwrap();
    assert_eq!(
        lookup_capability(&fact.key, &pair, true, None).unwrap(),
        R::Conflict(Arc::new(expected))
    );
}

// ---- signatures: scalar functions, operators, comparisons, null tests, conversions ----

fn assert_fact(
    fact: &CapabilityFact,
    domain: D,
    subject: &str,
    operation: &str,
    operands: &[&str],
) {
    assert_eq!(*fact.key, *expr(domain, subject, operation, operands));
    assert_eq!(fact.support, Sup::Supported);
    assert_eq!(fact.disposition.kind, Dk::None);
    assert_eq!(fact.disposition.owner, None);
    assert_eq!(fact.disposition.reason, None);
}

/// py: `test_signature_families_are_ordered_and_have_no_duplicate_facts`
#[test]
fn signature_families_are_ordered_and_duplicate_free() {
    let combined = &*sig::_CAPABILITY_SIGNATURE_FACTS;
    assert_eq!(
        *combined,
        concat(&[
            &sig::_SCALAR_FUNCTION_FACTS,
            &sig::_UNARY_OPERATOR_FACTS,
            &sig::_BINARY_OPERATOR_FACTS,
            &sig::_COMPARISON_FACTS,
            &sig::_NULL_TEST_FACTS,
            &sig::_CONVERSION_FACTS,
        ])
    );
    assert!(unique(combined));
    // Each domain is one contiguous run.
    let mut runs: Vec<D> = combined.iter().map(|f| f.key.domain).collect();
    runs.dedup();
    assert!(unique(&runs), "{runs:?}");
}

/// py: `test_fixed_tail_key_encoding_preserves_identity_arity_result_and_nullability`
#[test]
fn signature_keys_end_in_result_type_and_nullability() {
    let result_types = [
        "Int",
        "Float",
        "Decimal",
        "Text",
        "Bool",
        "Date",
        "Timestamp",
        "ValueTypeKind.KNOWN",
    ];
    for fact in sig::_CAPABILITY_SIGNATURE_FACTS.iter() {
        let key = &fact.key;
        let operands = &key.operands;
        assert!(key.subject.is_some() && operands.len() >= 2, "{key:?}");
        assert!(operands[..operands.len() - 2].iter().all(|o| !o.is_empty()));
        assert!(
            result_types.contains(&operands[operands.len() - 2].as_str()),
            "{key:?}"
        );
        assert!(
            ["unknown", "non_null", "preserve_operand"]
                .contains(&operands[operands.len() - 1].as_str()),
            "{key:?}"
        );
        assert_eq!(key.context.as_deref(), Some("expression"));
        assert_eq!((&key.dialect, &key.extension), (&None, &None));
    }
}

/// The closed builtins that no fact claims, so a capability lookup finds them absent. Emission does
/// not read the facts: each target's own renderer admits or refuses the calls.
const CHECK_ONLY: [&str; 11] = [
    "second",
    "microsecond",
    "microseconds",
    "milliseconds",
    "seconds",
    "minutes",
    "hours",
    "days",
    "weeks",
    "total_seconds",
    "local",
];

/// py: `test_scalar_function_facts_cover_the_closed_builtin_catalog`
#[test]
fn scalar_function_facts_cover_the_closed_builtin_catalog() {
    let mut expected: Vec<(&str, &str, &[&str])> = vec![
        ("Text", "lower", &["Text", "unknown"]),
        ("Text", "upper", &["Text", "unknown"]),
        ("Text", "trim", &["Text", "unknown"]),
        ("Text", "len", &["Int", "unknown"]),
        ("Text", "substr", &["Int", "Int", "Text", "unknown"]),
        ("Text", "replace", &["Text", "Text", "Text", "unknown"]),
        ("Text", "lpad", &["Int", "Text", "Text", "unknown"]),
        ("Text", "concat", &["Text", "Text", "unknown"]),
        ("Text", "contains", &["Text", "Bool", "unknown"]),
        ("Text", "starts_with", &["Text", "Bool", "unknown"]),
        ("Text", "ends_with", &["Text", "Bool", "unknown"]),
        ("Decimal", "abs", &["Decimal", "unknown"]),
        ("Int", "abs", &["Int", "unknown"]),
        ("Float", "abs", &["Float", "unknown"]),
        ("Timestamp", "date_of", &["Date", "unknown"]),
        ("Timestamp", "hour", &["Int", "unknown"]),
        ("Timestamp", "minute", &["Int", "unknown"]),
        ("Date", "add_months", &["Int", "Date", "unknown"]),
        ("Text", "matches", &["Text", "Bool", "unknown"]),
        (
            "ValueTypeKind.KNOWN",
            "coalesce",
            &["ValueTypeKind.KNOWN", "ValueTypeKind.KNOWN", "unknown"],
        ),
        (
            "ValueTypeKind.KNOWN",
            "nullif",
            &["ValueTypeKind.KNOWN", "ValueTypeKind.KNOWN", "unknown"],
        ),
        ("Int", "sign", &["Int", "unknown"]),
        ("Decimal", "sign", &["Int", "unknown"]),
        ("Decimal", "round", &["Decimal", "unknown"]),
        ("Decimal", "round", &["Int", "Decimal", "unknown"]),
        ("Decimal", "round", &["Int", "Text", "Decimal", "unknown"]),
        ("Float", "round", &["Float", "unknown"]),
        ("Text", "date_trunc", &["Date", "Date", "unknown"]),
        ("Text", "date_trunc", &["Timestamp", "Timestamp", "unknown"]),
        (
            "ValueTypeKind.KNOWN",
            "conditional",
            &["Bool", "ValueTypeKind.KNOWN", "unknown"],
        ),
        ("ValueTypeKind.KNOWN", "in", &["Bool", "unknown"]),
        ("ValueTypeKind.KNOWN", "not in", &["Bool", "unknown"]),
    ];
    for subject in ["Timestamp", "Date"] {
        for name in ["year", "month", "day"] {
            expected.push((subject, name, &["Int", "unknown"]));
        }
    }
    let expected: HashSet<(String, String, Vec<String>)> = expected
        .into_iter()
        .map(|(s, o, ops)| (s.to_owned(), o.to_owned(), owned(ops)))
        .collect();
    let actual: HashSet<(String, String, Vec<String>)> = sig::_SCALAR_FUNCTION_FACTS
        .iter()
        .map(|f| {
            (
                subject_of(f).to_owned(),
                operation_of(f).to_owned(),
                f.key.operands.clone(),
            )
        })
        .collect();
    assert_eq!(actual, expected);
    let builtins: HashSet<&str> = BUILTIN_FUNCTIONS.keys().map(String::as_str).collect();
    let catalog: HashSet<&str> = [
        "lower",
        "upper",
        "trim",
        "len",
        "substr",
        "replace",
        "contains",
        "starts_with",
        "ends_with",
        "abs",
        "date_of",
        "hour",
        "minute",
        "matches",
        "lpad",
        "add_months",
    ]
    .into_iter()
    .chain(CHECK_ONLY)
    .collect();
    assert_eq!(builtins, catalog);
    assert!(
        actual
            .iter()
            .all(|(_, operation, _)| !CHECK_ONLY.contains(&operation.as_str()))
    );
}

/// py: `test_unary_operator_fact_is_exact`
#[test]
fn unary_operator_facts_are_exact() {
    for (index, subject, operation, result) in [
        (0, "Int", "+", "Int"),
        (1, "Float", "+", "Float"),
        (2, "Int", "-", "Int"),
        (3, "Float", "-", "Float"),
        (5, "Decimal", "+", "Decimal"),
        (6, "Decimal", "-", "Decimal"),
    ] {
        assert_fact(
            &sig::_UNARY_OPERATOR_FACTS[index],
            D::UnaryOperator,
            subject,
            operation,
            &[result, "preserve_operand"],
        );
    }
}

/// py: `test_binary_operator_fact_is_exact`
#[test]
fn binary_operator_facts_are_exact() {
    let rows: [(&str, &str, &str, &str); 35] = [
        ("Int", "+", "Int", "Int"),
        ("Int", "+", "Float", "Float"),
        ("Float", "+", "Int", "Float"),
        ("Float", "+", "Float", "Float"),
        ("Decimal", "+", "Decimal", "Decimal"),
        ("Decimal", "+", "Int", "Decimal"),
        ("Int", "+", "Decimal", "Decimal"),
        ("Int", "-", "Int", "Int"),
        ("Int", "-", "Float", "Float"),
        ("Float", "-", "Int", "Float"),
        ("Float", "-", "Float", "Float"),
        ("Decimal", "-", "Decimal", "Decimal"),
        ("Decimal", "-", "Int", "Decimal"),
        ("Int", "-", "Decimal", "Decimal"),
        ("Int", "*", "Int", "Int"),
        ("Int", "*", "Float", "Float"),
        ("Float", "*", "Int", "Float"),
        ("Float", "*", "Float", "Float"),
        ("Decimal", "*", "Decimal", "Decimal"),
        ("Int", "%", "Int", "Int"),
        ("Float", "%", "Float", "Float"),
        ("Decimal", "%", "Decimal", "Decimal"),
        ("Decimal", "%", "Int", "Decimal"),
        ("Int", "%", "Decimal", "Decimal"),
        ("Int", "/", "Int", "Int"),
        ("Int", "/", "Float", "Float"),
        ("Float", "/", "Int", "Float"),
        ("Float", "/", "Float", "Float"),
        ("Decimal", "/", "Decimal", "Decimal"),
        ("Decimal", "/", "Int", "Decimal"),
        ("Int", "/", "Decimal", "Decimal"),
        ("Bool", "and", "Bool", "Bool"),
        ("Bool", "or", "Bool", "Bool"),
        ("Decimal", "*", "Int", "Decimal"),
        ("Int", "*", "Decimal", "Decimal"),
    ];
    for (index, (subject, operation, right, result)) in rows.into_iter().enumerate() {
        assert_fact(
            &sig::_BINARY_OPERATOR_FACTS[index],
            D::BinaryOperator,
            subject,
            operation,
            &[right, result, "unknown"],
        );
    }
}

/// py: `test_comparison_facts_cover_each_supported_predicate`
#[test]
fn comparison_facts_cover_each_supported_predicate() {
    let operations: HashSet<&str> = sig::_COMPARISON_FACTS
        .iter()
        .map(|f| operation_of(f))
        .collect();
    let expected: HashSet<&str> = [
        "==", "!=", "<", "<=", ">", ">=", "like", "not like", "between",
    ]
    .into();
    assert_eq!(operations, expected);
}

/// py: `test_null_test_fact_is_exact`
#[test]
fn null_test_facts_are_exact() {
    for (index, operation) in [(0, "is null"), (1, "is not null")] {
        assert_fact(
            &sig::_NULL_TEST_FACTS[index],
            D::NullTest,
            "Expression",
            operation,
            &["Bool", "non_null"],
        );
    }
}

/// py: `test_explicit_int_conversions_are_the_closed_conversion_facts`
#[test]
fn explicit_int_conversions_are_the_closed_conversion_facts() {
    assert_eq!(sig::_CONVERSION_FACTS.len(), 2);
    for (fact, target) in sig::_CONVERSION_FACTS.iter().zip(["Float", "Text"]) {
        assert_fact(fact, D::Conversion, "Int", "cast", &[target, "unknown"]);
    }
}

/// py: `test_scalar_function_fact_is_found`
#[test]
fn scalar_function_facts_are_found() {
    let cases: [(&str, &str, &[&str]); 5] = [
        ("Decimal", "round", &["Decimal", "unknown"]),
        ("Decimal", "round", &["Int", "Decimal", "unknown"]),
        ("Float", "round", &["Float", "unknown"]),
        ("Text", "date_trunc", &["Date", "Date", "unknown"]),
        ("Text", "date_trunc", &["Timestamp", "Timestamp", "unknown"]),
    ];
    for (subject, operation, operands) in cases {
        let fact = sig::_SCALAR_FUNCTION_FACTS
            .iter()
            .find(|f| {
                subject_of(f) == subject
                    && operation_of(f) == operation
                    && f.key.operands == owned(operands)
            })
            .unwrap();
        assert_fact(fact, D::ScalarFunction, subject, operation, operands);
        assert_eq!(
            sig_lookup(&fact.key),
            R::Found(Arc::new(Found::new(fact.clone())))
        );
    }
}

#[test]
fn mysql_scalar_lowerings_and_conversion_gap_have_distinct_provenance() {
    let lowered = ["round", "date_trunc", "concat", "lpad", "add_months"];
    for fact in sig::_SCALAR_FUNCTION_FACTS
        .iter()
        .filter(|f| lowered.contains(&operation_of(f)))
    {
        assert_eq!(backend_scopes(fact), PG_THEN_MYSQL, "{fact:?}");
        assert!(
            backends(fact).iter().all(|e| e.reason.is_none()),
            "{fact:?}"
        );
    }
    let cast = &sig::_CONVERSION_FACTS[1];
    assert_eq!(backend_scopes(cast), PG_THEN_MYSQL);
    let reasons: Vec<Option<Rc>> = backends(cast).iter().map(|e| e.reason).collect();
    assert_eq!(reasons, [None, Some(Rc::DialectLoweringGap)]);
}

/// py: `test_scalar_catalog_excludes_aggregates_connectors_and_user_callables`
#[test]
fn scalar_catalog_excludes_aggregates_connectors_and_user_callables() {
    let operations: HashSet<&str> = sig::_SCALAR_FUNCTION_FACTS
        .iter()
        .map(|f| operation_of(f))
        .collect();
    assert!(
        BUILTIN_FUNCTIONS
            .keys()
            .filter(|name| !CHECK_ONLY.contains(&name.as_str()))
            .all(|name| operations.contains(name.as_str()))
    );
    for name in ["coalesce", "nullif", "sign", "year", "month", "day"] {
        assert!(operations.contains(name), "{name}");
    }
    for name in [
        "count",
        "count_distinct",
        "sum",
        "avg",
        "min",
        "max",
        "connector",
        "user_callable",
    ] {
        assert!(!operations.contains(name), "{name}");
    }
}

/// py: `test_like_and_matches_backend_ledgers_are_scoped_without_precedence`
#[test]
fn like_and_matches_backend_ledgers_are_scoped() {
    let matches = sig::_SCALAR_FUNCTION_FACTS
        .iter()
        .find(|f| operation_of(f) == "matches")
        .unwrap();
    let like = sig::_COMPARISON_FACTS
        .iter()
        .find(|f| operation_of(f) == "like")
        .unwrap();
    for fact in [matches, like] {
        assert_eq!((&fact.key.dialect, &fact.key.extension), (&None, &None));
        assert_eq!(backend_scopes(fact), PG_THEN_MYSQL);
        assert!(backends(fact).iter().all(|e| e.reason.is_none()));
    }
}

/// py: `test_omitted_operator_family_remains_incomplete`
#[test]
fn omitted_operator_families_stay_incomplete() {
    for (subject, operation) in [("Bool", "/"), ("Text", "+")] {
        let key = expr(
            D::BinaryOperator,
            subject,
            operation,
            &[subject, subject, "unknown"],
        );
        let (facts, complete, _) = sig::signature_lookup_inputs(&key);
        assert!(std::ptr::eq(facts, sig::_BINARY_OPERATOR_FACTS.as_slice()));
        assert!(!complete);
        assert!(matches!(sig_lookup(&key), R::Unknown(_)), "{key:?}");
    }
}

/// py: `test_generic_comparison_and_between_do_not_claim_concrete_pair_compatibility`
#[test]
fn generic_comparison_and_between_claim_no_concrete_pair() {
    let keys = [
        expr(D::Comparison, "Int", "==", &["Int", "Bool", "unknown"]),
        expr(
            D::Comparison,
            "ValueTypeKind.KNOWN",
            "between",
            &[
                "ValueTypeKind.UNKNOWN",
                "ValueTypeKind.KNOWN",
                "Bool",
                "unknown",
            ],
        ),
    ];
    for key in &keys {
        let (facts, complete, reason) = sig::signature_lookup_inputs(key);
        assert!(std::ptr::eq(facts, sig::_COMPARISON_FACTS.as_slice()));
        assert_eq!((complete, reason), (false, None));
        assert_eq!(sig_lookup(key), unknown(Rc::NotEvidenced));
    }
}

/// py: `test_null_tests_preserve_non_null_bool_and_distinct_three_valued_truth`
#[test]
fn null_tests_are_non_null_bool_with_three_valued_truth() {
    for fact in sig::_NULL_TEST_FACTS.iter() {
        assert_eq!(fact.key.operands, owned(&["Bool", "non_null"]));
        let reasons = reasons(fact);
        assert!(reasons.contains(&Some(Rc::NullLiteralNoConcreteType)));
        assert!(reasons.contains(&Some(Rc::SqlThreeValuedTruth)));
        assert!(!reasons.contains(&Some(Rc::UnknownNullability)));
    }
    assert!(
        sig::_CAPABILITY_SIGNATURE_FACTS
            .iter()
            .all(|f| subject_of(f) != "Null")
    );
}

/// py: `test_evidence_order_uniqueness_and_paths_are_exact`
#[test]
fn signature_evidence_is_layered_and_scoped() {
    let allowed = [
        None,
        Some(Rc::UnknownNullability),
        Some(Rc::DialectLoweringGap),
        Some(Rc::SqlThreeValuedTruth),
        Some(Rc::NullLiteralNoConcreteType),
    ];
    for fact in sig::_CAPABILITY_SIGNATURE_FACTS.iter() {
        assert_evidence_layered(fact);
        for entry in &fact.evidence {
            assert_eq!(entry.extension, None);
            assert!(allowed.contains(&entry.reason), "{entry:?}");
            assert!(
                !matches!(entry.source, Src::Project | Src::Public),
                "{entry:?}"
            );
        }
        assert_eq!(backend_scopes(fact), PG_THEN_MYSQL, "{fact:?}");
    }
}

/// py: `test_all_inventory_keys_lookup_as_found`
#[test]
fn every_signature_fact_is_found_by_identity() {
    for fact in sig::_CAPABILITY_SIGNATURE_FACTS.iter() {
        assert!(Arc::ptr_eq(&found(sig_lookup(&fact.key)), fact), "{fact:?}");
    }
}

/// py: `test_no_aggregate_stage_clause_or_window_fact_is_present`
#[test]
fn signatures_hold_no_aggregate_stage_clause_or_window_fact() {
    let forbidden = [
        D::Aggregate,
        D::Clause,
        D::ExpressionStage,
        D::WindowFunction,
    ];
    for fact in sig::_CAPABILITY_SIGNATURE_FACTS.iter() {
        assert!(!forbidden.contains(&fact.key.domain), "{fact:?}");
        assert!(
            fact.key.operands.iter().all(|o| !o.contains("window")),
            "{fact:?}"
        );
    }
    for domain in forbidden {
        let key = key(domain, Some("Expression"), None, &[], Some("expression"));
        let (facts, complete, reason) = sig::signature_lookup_inputs(&key);
        assert_eq!(
            (facts.len(), complete, reason),
            (0, false, None),
            "{domain:?}"
        );
    }
}

/// py: `test_slice4_inventory_fact_count_and_completeness_are_unchanged`
#[test]
fn inventory_count_and_completeness_are_unchanged() {
    let combined = &*inv::_CAPABILITY_FACTS;
    assert_eq!(combined.len(), 41);
    assert!(unique(combined));
    assert!(inv::inventory_lookup_inputs(&combined[0].key).1);
    let incomplete = key(
        D::Parameter,
        Some("query"),
        Some("binding"),
        &[],
        Some("runtime"),
    );
    assert!(!inv::inventory_lookup_inputs(&incomplete).1);
}

// ---- facts: carrier vocabularies ----

/// py: `test_exact_enum_member_inventories_are_locked` (the Python member names are the
/// upper-case values, so the values in declaration order carry both).
#[test]
fn enum_member_inventories_are_locked() {
    let domains: Vec<&str> = D::ALL.iter().map(|d| d.value()).collect();
    assert_eq!(
        domains,
        [
            "logical_type",
            "literal",
            "parameter",
            "scalar_function",
            "unary_operator",
            "binary_operator",
            "comparison",
            "null_test",
            "clause",
            "aggregate",
            "window_function",
            "expression_stage",
            "conversion",
            "dialect_lowering",
            "extension_signature",
        ]
    );
    let supports: Vec<&str> = Sup::ALL.iter().map(|s| s.value()).collect();
    assert_eq!(supports, ["supported", "explicitly_unsupported"]);
    let kinds: Vec<&str> = Dk::ALL.iter().map(|k| k.value()).collect();
    assert_eq!(kinds, ["none", "deferred", "out_of_scope"]);
    let sources: Vec<&str> = Src::ALL.iter().map(|s| s.value()).collect();
    assert_eq!(
        sources,
        [
            "grammar_ast",
            "semantic_catalog",
            "semantic_procedure",
            "semantic_model",
            "ir",
            "backend",
            "project",
            "public",
            "roadmap",
            "test",
            "spec",
        ]
    );
    assert_eq!(Src::ALL, LAYERS);
}

/// py: `test_support_and_disposition_are_orthogonal`
#[test]
fn support_and_disposition_are_orthogonal() {
    let key = Arc::new(
        CapabilityKey::new(D::LogicalType, Some("Int"), None, &[], None, None, None).unwrap(),
    );
    let evidence = Arc::new(
        CapabilityEvidence::new(
            Src::Spec,
            "docs/spec/phase52-private-capability-key-disposition-evidence-fact-foundation-v1.md",
            "Capability Key Contract",
            None,
            None,
            None,
            None,
        )
        .unwrap(),
    );
    let dispositions = [
        CapabilityDisposition::new(Dk::None, None, None).unwrap(),
        CapabilityDisposition::new(Dk::Deferred, Some("Phase 53"), Some("later")).unwrap(),
        CapabilityDisposition::new(Dk::OutOfScope, Some("runtime"), Some("owned")).unwrap(),
    ];
    for support in Sup::ALL {
        for disposition in &dispositions {
            let disposition = Arc::new(disposition.clone());
            let fact = CapabilityFact::new(
                key.clone(),
                *support,
                disposition.clone(),
                vec![evidence.clone()],
            )
            .unwrap();
            assert_eq!(fact.support, *support);
            assert!(Arc::ptr_eq(&fact.disposition, &disposition));
        }
    }
}

/// py: `test_reason_codes_are_exact_private_non_diagnostic_vocabulary`
#[test]
fn reason_codes_are_a_private_non_diagnostic_vocabulary() {
    let values: Vec<&str> = Rc::ALL.iter().map(|r| r.value()).collect();
    assert_eq!(
        values,
        [
            "no_catalog_entry",
            "not_evidenced",
            "no_current_result_rule",
            "unresolved_expression",
            "null_literal_no_concrete_type",
            "unknown_nullability",
            "sql_three_valued_truth",
            "dialect_lowering_gap",
            "conflicting_evidence",
            "extension_catalog_undeclared",
            "extension_catalog_selection_ambiguous",
            "extension_catalog_selection_conflict",
            "extension_catalog_target_mismatch",
            "extension_catalog_not_provider_eligible",
            "extension_cataloged_unmodeled",
            "extension_catalog_completeness_incomplete",
            "extension_catalog_completeness_conflict",
            "extension_catalog_completeness_unavailable",
        ]
    );
    assert!(values.iter().all(|v| !v.starts_with("PIE-")));
}

// ---- catalog: every provider family together ----

fn provider_families() -> [&'static [Fact]; 5] {
    [
        &inv::_CAPABILITY_FACTS,
        &sig::_CAPABILITY_SIGNATURE_FACTS,
        &_CAPABILITY_CONTEXT_FACTS,
        &_AGGREGATE_CAPABILITY_FACTS,
        &_WINDOW_CAPABILITY_FACTS,
    ]
}

/// py: `test_foundation_provider_counts_and_no_winner_semantics_are_exact`
#[test]
fn provider_families_are_unique_and_lookups_pick_no_winner() {
    let families = provider_families();
    assert!(families.iter().all(|family| !family.is_empty()));
    let facts = concat(&families);
    assert!(unique(&facts));

    let windows = [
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
    let mut expected = Vec::new();
    for (operation, dialect) in [
        ("signature", None),
        ("lowering", Some("postgresql")),
        ("lowering", Some("mysql")),
    ] {
        for identity in windows {
            expected.push((D::WindowFunction, identity, operation, dialect));
        }
    }
    let actual: Vec<_> = families[4]
        .iter()
        .map(|f| {
            (
                f.key.domain,
                subject_of(f),
                operation_of(f),
                f.key.dialect.as_deref(),
            )
        })
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(Sup::ALL, [Sup::Supported, Sup::ExplicitlyUnsupported]);
    assert_eq!(Dk::ALL, [Dk::None, Dk::Deferred, Dk::OutOfScope]);

    let composed = CapabilityKey::new(D::Conversion, Some("Café"), None, &[], None, None, None);
    let decomposed = CapabilityKey::new(
        D::Conversion,
        Some("Cafe\u{301}"),
        None,
        &[],
        None,
        None,
        None,
    );
    assert_ne!(composed.unwrap(), decomposed.unwrap());

    let mut counts: HashMap<&CapabilityKey, usize> = HashMap::new();
    for fact in &facts {
        *counts.entry(&*fact.key).or_default() += 1;
    }
    let conflict_keys: Vec<&CapabilityKey> = counts
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(k, _)| k)
        .collect();
    assert!(!conflict_keys.is_empty());
    for conflict_key in conflict_keys {
        let same: Vec<Fact> = facts
            .iter()
            .filter(|f| *f.key == *conflict_key)
            .cloned()
            .collect();
        let key = Arc::new(conflict_key.clone());
        match lookup_capability(&key, &facts, true, None).unwrap() {
            R::Conflict(conflict) => assert_eq!(conflict.evidence, same),
            other => panic!("not Conflict: {other:?}"),
        }
    }

    for domain in [D::Conversion, D::DialectLowering, D::ExtensionSignature] {
        let key = key(domain, Some("future"), Some("lookup"), &[], None);
        let provider = canonical_capability_provider_inputs(&key);
        assert!(Arc::ptr_eq(&provider.key, &key));
        assert!(provider.facts.iter().all(|f| f.key != key));
        assert!(!provider.domain_complete);
        assert_eq!(provider.unknown_reason, None);
        let result = lookup_capability(
            &key,
            &provider.facts,
            provider.domain_complete,
            provider.unknown_reason,
        );
        assert_eq!(result.unwrap(), unknown(Rc::NotEvidenced), "{domain:?}");
    }
}

/// py: `test_profiles_composition_availability_and_package_ownership_are_closed` (the profile and
/// composition half; the availability and manifest half is
/// `pietto-capability/tests/capability_ownership.rs` and `pietto-package/tests/manifest_capability_keys.rs`).
#[test]
fn profiles_and_composition_are_closed() {
    assert_eq!(
        CapabilityProfileKind::ALL,
        [CapabilityProfileKind::Base, CapabilityProfileKind::Overlay]
    );
    assert_eq!(
        CapabilityProfileTargetKind::ALL,
        [
            CapabilityProfileTargetKind::Database,
            CapabilityProfileTargetKind::Extension
        ]
    );
    let identity = CapabilityRequirementCollectionIdentity::new("consumer", "empty").unwrap();
    let empty = CapabilityRequirementCollection::new(Arc::new(identity), vec![]).unwrap();
    assert!(empty.occurrences.is_empty());

    let blockers: HashSet<&str> = CapabilityProfileCompositionBlockerKind::ALL
        .iter()
        .map(|b| b.value())
        .collect();
    for value in [
        "unresolved_base",
        "ambiguous_base_reference",
        "cycle",
        "target_family_mismatch",
        "target_release_mismatch",
        "exact_duplicate_capability_fact",
    ] {
        assert!(blockers.contains(value), "{value}");
    }
    let source = include_str!("../src/semantic/capability_composition.rs").to_lowercase();
    for forbidden in ["override", "winner", "precedence"] {
        assert!(!source.contains(forbidden), "{forbidden}");
    }
}
