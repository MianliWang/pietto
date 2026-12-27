//! The `semantic.capability_*` ports against the oracle.
//!
//! `tests/fixtures/capabilities.jsonl.gz` is the 0.2.3 oracle's
//! `tools/sem3/dump_capabilities.py` output, frozen (it stands in for the retired Python
//! capability tests); `PIETTO_SEM3_CAPABILITIES=<OUT.jsonl>` reads a fresh dump instead.
//!
//! Each line is `{"t", "in", "out"}`; this rebuilds `out` from `in` with the Rust port and
//! compares the two documents (`json.dumps` bytes).

use std::collections::HashMap;
use std::sync::Arc;

use pietto_semantic::semantic::capability_aggregates as agg;
use pietto_semantic::semantic::capability_composition::{
    CapabilityProfileCompositionResult as Composed, compose_capability_profiles,
};
use pietto_semantic::semantic::capability_contexts as ctx;
use pietto_semantic::semantic::capability_facts::{
    CapabilityDisposition, CapabilityDispositionKind, CapabilityDomain, CapabilityEvidence,
    CapabilityEvidenceSource, CapabilityFact, CapabilityKey, CapabilityReasonCode,
    CapabilitySupport,
};
use pietto_semantic::semantic::capability_inventory as inv;
use pietto_semantic::semantic::capability_lookup::{
    Absent, CapabilityLookupResult, Conflict, Unknown, lookup_capability,
};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileBaseOccurrence, CapabilityProfileFactOccurrence, CapabilityProfileIdentity,
    CapabilityProfileKind, CapabilityProfileReference, CapabilityProfileSchemaVersion,
    CapabilityProfileTarget, CapabilityProfileTargetKind, CapabilityRequirementCollection,
    CapabilityRequirementCollectionIdentity, CapabilityRequirementOccurrence,
    StaticCapabilityProfile,
};
use pietto_semantic::semantic::capability_providers::{
    CanonicalCapabilityProviderInputs, canonical_capability_provider_inputs,
};
use pietto_semantic::semantic::capability_signatures as sig;
use pietto_semantic::semantic::capability_windows as win;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyError, PyInt, PyStr};

type Facts = Vec<Arc<CapabilityFact>>;

fn leaves() -> Vec<(&'static str, &'static [Arc<CapabilityFact>])> {
    vec![
        (
            "pietto.semantic.capability_inventory._LOGICAL_TYPE_FACTS",
            &inv::_LOGICAL_TYPE_FACTS,
        ),
        (
            "pietto.semantic.capability_inventory._LITERAL_FACTS",
            &inv::_LITERAL_FACTS,
        ),
        (
            "pietto.semantic.capability_inventory._PARAMETER_FACTS",
            &inv::_PARAMETER_FACTS,
        ),
        (
            "pietto.semantic.capability_inventory._NULLABILITY_FACTS",
            &inv::_NULLABILITY_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._SCALAR_FUNCTION_FACTS",
            &sig::_SCALAR_FUNCTION_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._CONVERSION_FACTS",
            &sig::_CONVERSION_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._UNARY_OPERATOR_FACTS",
            &sig::_UNARY_OPERATOR_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._BINARY_OPERATOR_FACTS",
            &sig::_BINARY_OPERATOR_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._COMPARISON_FACTS",
            &sig::_COMPARISON_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._NULL_TEST_FACTS",
            &sig::_NULL_TEST_FACTS,
        ),
        (
            "pietto.semantic.capability_contexts._EXPRESSION_STAGE_FACTS",
            &ctx::_EXPRESSION_STAGE_FACTS,
        ),
        (
            "pietto.semantic.capability_contexts._CLAUSE_CAPABILITY_FACTS",
            &ctx::_CLAUSE_CAPABILITY_FACTS,
        ),
        (
            "pietto.semantic.capability_aggregates._AGGREGATE_SIGNATURE_FACTS",
            &agg::_AGGREGATE_SIGNATURE_FACTS,
        ),
        (
            "pietto.semantic.capability_aggregates._AGGREGATE_ALGEBRA_FACTS",
            &agg::_AGGREGATE_ALGEBRA_FACTS,
        ),
        (
            "pietto.semantic.capability_windows._WINDOW_SIGNATURE_FACTS",
            &win::_WINDOW_SIGNATURE_FACTS,
        ),
        (
            "pietto.semantic.capability_windows._WINDOW_LOWERING_FACTS",
            &win::_WINDOW_LOWERING_FACTS,
        ),
    ]
}

fn composites() -> Vec<(&'static str, &'static [Arc<CapabilityFact>])> {
    vec![
        (
            "pietto.semantic.capability_inventory._CAPABILITY_FACTS",
            &inv::_CAPABILITY_FACTS,
        ),
        (
            "pietto.semantic.capability_signatures._CAPABILITY_SIGNATURE_FACTS",
            &sig::_CAPABILITY_SIGNATURE_FACTS,
        ),
        (
            "pietto.semantic.capability_contexts._CAPABILITY_CONTEXT_FACTS",
            &ctx::_CAPABILITY_CONTEXT_FACTS,
        ),
        (
            "pietto.semantic.capability_aggregates._AGGREGATE_CAPABILITY_FACTS",
            &agg::_AGGREGATE_CAPABILITY_FACTS,
        ),
        (
            "pietto.semantic.capability_windows._WINDOW_CAPABILITY_FACTS",
            &win::_WINDOW_CAPABILITY_FACTS,
        ),
    ]
}

struct Index {
    all: Facts,
    index: HashMap<Arc<CapabilityFact>, usize>,
}

/// The facts that the dump lacks: exact Decimal `/` and `%`, and a `round` with a named mode.
fn newer(fact: &CapabilityFact) -> bool {
    let (key, decimal) = (&fact.key, "Decimal".to_owned());
    match (key.domain, key.operation.as_deref()) {
        (CapabilityDomain::BinaryOperator, Some("/" | "%")) => key.operands.contains(&decimal),
        (CapabilityDomain::ScalarFunction, Some("round")) => key.operands.len() == 4,
        _ => false,
    }
}

impl Index {
    fn new() -> Self {
        let mut all = Vec::new();
        let mut index = HashMap::new();
        for late in [false, true] {
            for fact in leaves().iter().flat_map(|(_, table)| table.iter()) {
                if newer(fact) == late && !index.contains_key(fact) {
                    index.insert(fact.clone(), all.len());
                    all.push(fact.clone());
                }
            }
        }
        Self { all, index }
    }
    fn of(&self, fact: &Arc<CapabilityFact>) -> Value {
        int(self.index[fact])
    }
    fn facts(&self, v: &Value) -> Facts {
        list(v)
            .iter()
            .map(|i| self.all[to_usize(i)].clone())
            .collect()
    }
}

// --- JSON helpers -----------------------------------------------------------------------------

fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = v else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .expect(name)
        .1
}
fn text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Str(s) => Some(s.as_str().expect("utf-8").to_owned()),
        _ => panic!("not a str: {v:?}"),
    }
}
fn list(v: &Value) -> &[Value] {
    let Value::Array(items) = v else {
        panic!("not a list: {v:?}")
    };
    items
}
fn to_i64(v: &Value) -> i64 {
    let Value::Int(i) = v else {
        panic!("not an int")
    };
    i.decimal_unlimited().parse().expect("i64")
}
fn to_usize(v: &Value) -> usize {
    to_i64(v) as usize
}
fn to_bool(v: &Value) -> bool {
    let Value::Bool(b) = v else {
        panic!("not a bool")
    };
    *b
}
fn s(v: Option<&str>) -> Value {
    v.map_or(Value::Null, |t| Value::Str(PyStr::from(t)))
}
fn int(i: usize) -> Value {
    Value::Int(PyInt::from(i as i64))
}
fn arr(items: Vec<Value>) -> Value {
    Value::Array(items)
}
fn error(e: PyError) -> Value {
    arr(vec![s(Some("error")), s(Some(&e.message))])
}
fn ok() -> Value {
    s(Some("ok"))
}
fn opt(v: &Value) -> Option<String> {
    text(v)
}

fn domain(v: &Value) -> CapabilityDomain {
    let t = text(v).unwrap();
    *CapabilityDomain::ALL
        .iter()
        .find(|d| d.value() == t)
        .unwrap()
}
fn reason(v: &Value) -> Option<CapabilityReasonCode> {
    text(v).map(|t| {
        *CapabilityReasonCode::ALL
            .iter()
            .find(|d| d.value() == t)
            .unwrap()
    })
}
fn source(v: &Value) -> CapabilityEvidenceSource {
    let t = text(v).unwrap();
    *CapabilityEvidenceSource::ALL
        .iter()
        .find(|d| d.value() == t)
        .unwrap()
}
fn disposition_kind(v: &Value) -> CapabilityDispositionKind {
    let t = text(v).unwrap();
    *CapabilityDispositionKind::ALL
        .iter()
        .find(|d| d.value() == t)
        .unwrap()
}

// --- Python's JSON shapes ---------------------------------------------------------------------

fn key_json(key: &CapabilityKey) -> Vec<Value> {
    vec![
        s(Some(key.domain.value())),
        s(key.subject.as_deref()),
        s(key.operation.as_deref()),
        arr(key.operands.iter().map(|o| s(Some(o))).collect()),
        s(key.context.as_deref()),
        s(key.dialect.as_deref()),
        s(key.extension.as_deref()),
    ]
}

fn fact_json(fact: &CapabilityFact) -> Value {
    let mut out = key_json(&fact.key);
    out.push(s(Some(fact.support.value())));
    let d = &fact.disposition;
    out.push(arr(vec![
        s(Some(d.kind.value())),
        s(d.owner.as_deref()),
        s(d.reason.as_deref()),
    ]));
    out.push(arr(fact
        .evidence
        .iter()
        .map(|e| {
            arr(vec![
                s(Some(e.source.value())),
                s(Some(&e.source_path)),
                s(Some(&e.source_reference)),
                s(e.reason.map(|r| r.value())),
                s(e.dialect.as_deref()),
                s(e.backend.as_deref()),
                s(e.extension.as_deref()),
            ])
        })
        .collect()));
    arr(out)
}

fn make_key(v: &Value) -> Result<CapabilityKey, PyError> {
    let a = list(v);
    let operands: Vec<String> = list(&a[3]).iter().map(|o| text(o).unwrap()).collect();
    let operands: Vec<&str> = operands.iter().map(String::as_str).collect();
    CapabilityKey::new(
        domain(&a[0]),
        opt(&a[1]).as_deref(),
        opt(&a[2]).as_deref(),
        &operands,
        opt(&a[4]).as_deref(),
        opt(&a[5]).as_deref(),
        opt(&a[6]).as_deref(),
    )
}

fn lookup_json(ix: &Index, result: &CapabilityLookupResult) -> Value {
    match result {
        CapabilityLookupResult::Found(found) => arr(vec![s(Some("found")), ix.of(&found.fact)]),
        CapabilityLookupResult::Absent(absent) => {
            arr(vec![s(Some("absent")), s(Some(absent.reason.value()))])
        }
        CapabilityLookupResult::Unknown(unknown) => {
            arr(vec![s(Some("unknown")), s(Some(unknown.reason.value()))])
        }
        CapabilityLookupResult::Conflict(conflict) => arr(vec![
            s(Some("conflict")),
            s(Some(conflict.reason.value())),
            arr(conflict.evidence.iter().map(|f| ix.of(f)).collect()),
        ]),
    }
}

fn key_case(ix: &Index, input: &Value) -> Value {
    let key = match make_key(input) {
        Ok(key) => Arc::new(key),
        Err(e) => return error(e),
    };
    let inputs = canonical_capability_provider_inputs(&key);
    let lookup = match lookup_capability(
        &key,
        &inputs.facts,
        inputs.domain_complete,
        inputs.unknown_reason,
    ) {
        Ok(result) => lookup_json(ix, &result),
        Err(e) => error(e),
    };
    arr(vec![
        arr(inputs
            .facts
            .iter()
            .filter(|f| !newer(f))
            .map(|f| ix.of(f))
            .collect()),
        Value::Bool(inputs.domain_complete),
        s(inputs.unknown_reason.map(|r| r.value())),
        lookup,
    ])
}

fn evidence(a: &[Value]) -> Result<CapabilityEvidence, PyError> {
    CapabilityEvidence::new(
        source(&a[0]),
        &text(&a[1]).unwrap(),
        &text(&a[2]).unwrap(),
        a.get(3).and_then(reason),
        a.get(4).and_then(opt).as_deref(),
        a.get(5).and_then(opt).as_deref(),
        a.get(6).and_then(opt).as_deref(),
    )
}

fn status<T>(r: Result<T, PyError>) -> Value {
    r.map_or_else(error, |_| ok())
}

fn ctor_case(ix: &Index, input: &Value) -> Value {
    let a = list(input);
    let kind = text(&a[0]).unwrap();
    match kind.as_str() {
        "evidence" => status(evidence(&a[1..])),
        "disposition" => status(CapabilityDisposition::new(
            disposition_kind(&a[1]),
            opt(&a[2]).as_deref(),
            opt(&a[3]).as_deref(),
        )),
        "fact" => {
            let entries = list(&a[1])
                .iter()
                .map(|e| evidence(list(e)).map(Arc::new))
                .collect::<Result<Vec<_>, _>>();
            status(entries.and_then(|entries| {
                CapabilityFact::new(
                    ix.all[0].key.clone(),
                    CapabilitySupport::Supported,
                    Arc::new(CapabilityDisposition::new(
                        CapabilityDispositionKind::None,
                        None,
                        None,
                    )?),
                    entries,
                )
            }))
        }
        "absent" => status(Absent::new(ix.all[0].key.clone(), reason(&a[1]).unwrap())),
        "unknown" => status(Unknown::new(reason(&a[1]).unwrap())),
        "conflict" => status(Conflict::new(reason(&a[1]).unwrap(), ix.facts(&a[2]))),
        "lookup" => match make_key(&a[1]) {
            Err(e) => error(e),
            Ok(key) => match lookup_capability(
                &Arc::new(key),
                &ix.facts(&a[2]),
                to_bool(&a[3]),
                reason(&a[4]),
            ) {
                Ok(result) => lookup_json(ix, &result),
                Err(e) => error(e),
            },
        },
        "provider_inputs" => status(make_key(&a[1]).and_then(|key| {
            CanonicalCapabilityProviderInputs::new(
                Arc::new(key),
                ix.facts(&a[2]),
                to_bool(&a[3]),
                reason(&a[4]),
            )
        })),
        "identity" => status(CapabilityProfileIdentity::new(
            &text(&a[1]).unwrap(),
            &text(&a[2]).unwrap(),
        )),
        "req_identity" => status(CapabilityRequirementCollectionIdentity::new(
            &text(&a[1]).unwrap(),
            &text(&a[2]).unwrap(),
        )),
        "reference" => status(
            CapabilityProfileIdentity::new("ns", "n").and_then(|identity| {
                CapabilityProfileReference::new(Arc::new(identity), &text(&a[1]).unwrap())
            }),
        ),
        "target" => status(target(&a[1..])),
        "requirements" => status(requirements(&a[1])),
        other => panic!("unknown ctor {other}"),
    }
}

fn target(a: &[Value]) -> Result<CapabilityProfileTarget, PyError> {
    let kind = match text(&a[0]).unwrap().as_str() {
        "database" => CapabilityProfileTargetKind::Database,
        _ => CapabilityProfileTargetKind::Extension,
    };
    CapabilityProfileTarget::new(
        kind,
        &text(&a[1]).unwrap(),
        &text(&a[2]).unwrap(),
        opt(&a[3]).as_deref(),
        opt(&a[4]).as_deref(),
    )
}

fn requirements(v: &Value) -> Result<CapabilityRequirementCollection, PyError> {
    let identity = Arc::new(CapabilityRequirementCollectionIdentity::new("ns", "req")?);
    let other = Arc::new(CapabilityRequirementCollectionIdentity::new("ns", "req")?);
    let mut occurrences = Vec::new();
    for item in list(v) {
        let o = list(item);
        let owner = if to_bool(&o[2]) {
            identity.clone()
        } else {
            other.clone()
        };
        occurrences.push(Arc::new(CapabilityRequirementOccurrence::new(
            owner,
            to_i64(&o[0]),
            Arc::new(make_key(&o[1])?),
        )?));
    }
    CapabilityRequirementCollection::new(identity, occurrences)
}

fn reference(v: &Value) -> Result<CapabilityProfileReference, PyError> {
    let r = list(v);
    let identity = CapabilityProfileIdentity::new(&text(&r[0]).unwrap(), &text(&r[1]).unwrap())?;
    CapabilityProfileReference::new(Arc::new(identity), &text(&r[2]).unwrap())
}

fn build_profile(ix: &Index, spec: &Value) -> Result<StaticCapabilityProfile, PyError> {
    let a = list(spec);
    assert_eq!(
        text(&a[0]).unwrap(),
        CapabilityProfileSchemaVersion::ProfileV1.value()
    );
    let profile = Arc::new(reference(&a[1])?);
    let owner = if to_bool(&a[6]) {
        profile.clone()
    } else {
        Arc::new((*profile).clone())
    };
    let target = Arc::new(target(list(&a[2]))?);
    let kind = if text(&a[3]).unwrap() == "base" {
        CapabilityProfileKind::Base
    } else {
        CapabilityProfileKind::Overlay
    };
    let mut bases = Vec::new();
    for item in list(&a[4]) {
        let b = list(item);
        bases.push(Arc::new(CapabilityProfileBaseOccurrence::new(
            owner.clone(),
            to_i64(&b[0]),
            Arc::new(reference(&b[1])?),
        )?));
    }
    let mut facts = Vec::new();
    for item in list(&a[5]) {
        let f = list(item);
        facts.push(Arc::new(CapabilityProfileFactOccurrence::new(
            owner.clone(),
            to_i64(&f[0]),
            ix.all[to_usize(&f[1])].clone(),
        )?));
    }
    StaticCapabilityProfile::new(
        CapabilityProfileSchemaVersion::ProfileV1,
        profile,
        target,
        kind,
        bases,
        facts,
    )
}

fn compose_case(ix: &Index, input: &Value) -> Value {
    let mut profiles: Vec<Arc<StaticCapabilityProfile>> = Vec::new();
    for (position, spec) in list(field(input, "profiles")).iter().enumerate() {
        match build_profile(ix, spec) {
            Ok(profile) => profiles.push(Arc::new(profile)),
            Err(e) => return arr(vec![s(Some("error")), int(position), s(Some(&e.message))]),
        }
    }
    let selected: Vec<usize> = list(field(input, "selected"))
        .iter()
        .map(to_usize)
        .collect();
    let overlays: Vec<_> = selected[1..].iter().map(|i| profiles[*i].clone()).collect();
    let pidx = |p: &Arc<StaticCapabilityProfile>| {
        int(profiles.iter().position(|q| Arc::ptr_eq(p, q)).unwrap())
    };
    let base_where = |o: &Arc<CapabilityProfileBaseOccurrence>| {
        for (pi, p) in profiles.iter().enumerate() {
            if let Some(oi) = p.base_occurrences.iter().position(|q| Arc::ptr_eq(o, q)) {
                return arr(vec![int(pi), int(oi)]);
            }
        }
        panic!("unowned base occurrence")
    };
    let fact_where = |o: &Arc<CapabilityProfileFactOccurrence>| {
        for (pi, p) in profiles.iter().enumerate() {
            if let Some(oi) = p
                .capability_occurrences
                .iter()
                .position(|q| Arc::ptr_eq(o, q))
            {
                return (pi, oi);
            }
        }
        panic!("unowned fact occurrence")
    };
    let refj = |r: &CapabilityProfileReference| {
        arr(vec![
            s(Some(&r.identity.namespace)),
            s(Some(&r.identity.name)),
            s(Some(&r.release)),
        ])
    };
    match compose_capability_profiles(&profiles[selected[0]], &overlays) {
        Composed::CapabilityProfileCompositionBlocked(blocked) => arr(vec![
            s(Some("blocked")),
            arr(blocked
                .blockers
                .iter()
                .map(|b| {
                    arr(vec![
                        s(Some(b.kind.value())),
                        arr(b.profiles.iter().map(pidx).collect()),
                        arr(b.base_occurrences.iter().map(base_where).collect()),
                        arr(b
                            .fact_occurrences
                            .iter()
                            .map(|o| {
                                let (p, i) = fact_where(o);
                                arr(vec![int(p), int(i)])
                            })
                            .collect()),
                        arr(b.reference_chain.iter().map(|r| refj(r)).collect()),
                    ])
                })
                .collect()),
        ]),
        Composed::CapabilityProfileCompositionSuccess(success) => arr(vec![
            s(Some("success")),
            arr(success.dependency_order.iter().map(pidx).collect()),
            arr(success
                .effective_occurrences
                .iter()
                .map(|item| {
                    arr(vec![
                        pidx(&item.profile),
                        int(fact_where(&item.occurrence).1),
                    ])
                })
                .collect()),
            arr(success.facts().iter().map(|f| ix.of(f)).collect()),
        ]),
    }
}

fn json(v: &Value) -> String {
    let text = dumps(v, &DumpsOptions::default()).expect("dumps");
    text.as_str().expect("ascii").to_owned()
}

fn oracle_cases() -> String {
    if let Ok(path) = std::env::var("PIETTO_SEM3_CAPABILITIES") {
        return std::fs::read_to_string(path).expect("read");
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/capabilities.jsonl.gz"
    );
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(std::fs::File::open(path).expect("fixture")),
        &mut text,
    )
    .expect("gunzip");
    text
}

/// Only MySQL's recorded lowering gaps for these scalar functions changed.
/// The signatures are dialect-neutral, so a dialect-qualified lookup still
/// has no match. It now reports the ordinary reason for missing evidence.
fn mysql_scalar(key: &[Value]) -> Option<&str> {
    let [
        Value::Str(domain),
        _,
        Value::Str(name),
        _,
        Value::Str(context),
        _,
        Value::Null,
        ..,
    ] = key
    else {
        return None;
    };
    if domain.as_str()? != "scalar_function" || context.as_str()? != "expression" {
        return None;
    }
    let name = name.as_str()?;
    matches!(
        name,
        "lpad" | "concat" | "add_months" | "matches" | "round" | "date_trunc"
    )
    .then_some(name)
}

/// Change only the reviewed evidence slots in the frozen leaf and composite.
fn mysql_evidence(fact: &mut Value) {
    let Value::Array(row) = fact else {
        unreachable!()
    };
    let Some(operation) = mysql_scalar(row).map(str::to_owned) else {
        return;
    };
    let Value::Array(entries) = &mut row[9] else {
        unreachable!()
    };
    if !matches!(entries.get(8),Some(Value::Array(e)) if e[3..] == [
        s(Some("dialect_lowering_gap")), s(Some("mysql")), s(Some("private-mysql")), Value::Null
    ]) {
        return;
    }
    let mut revise = |i: usize, path: &str, reference: &str| {
        let Value::Array(e) = &mut entries[i] else {
            unreachable!()
        };
        e[1] = s(Some(path));
        e[2] = s(Some(reference));
        e[3] = Value::Null;
    };
    if operation == "matches" {
        revise(
            8,
            "rust/crates/pietto-sql/src/sql/mysql_expressions.rs",
            "_render_call uses REGEXP_LIKE with case-sensitive matching",
        );
        revise(
            12,
            "tests/test_sql_mysql_relations.py",
            "test_matches_relation_uses_case_sensitive_native_regexp",
        );
        revise(14, "docs/language.md", "matches(value, pattern)");
    } else {
        revise(
            8,
            "rust/crates/pietto-emit/src/_project/project_sql_emission_rows.rs",
            &format!("resolved_scalar_call_realization {operation} branch"),
        );
        let reference = match operation.as_str() {
            "lpad" => "test_project_lpad_and_now_keep_other_blockers",
            "concat" => "test_mysql_concat_declares_the_sum_of_character_bounds",
            "add_months" => "test_mysql_project_sql_adds_months_from_literals_and_fields",
            _ => return,
        };
        revise(
            12,
            "tests/test_sql_project_scalar_expressions.py",
            reference,
        );
    }
}

/// A recorded key or fact, with a `sum` over no rows as 0: the dump gives the fact to the key that
/// says NULL, and each such pair of words trades places.
fn sum_of_no_rows(value: &Value) -> Value {
    let Value::Array(items) = value else {
        return value.clone();
    };
    let mut items: Vec<Value> = items.iter().map(sum_of_no_rows).collect();
    let word = |at: usize| {
        items.get(at).and_then(|item| match item {
            Value::Str(text) => text.as_str(),
            _ => None,
        })
    };
    let pair = match [word(0), word(1), word(2)] {
        [Some("aggregate"), Some("sum"), Some("signature")] => ["nullable", "non_null"],
        [Some("aggregate"), Some("sum"), Some("empty_input_result")] => ["sql_null", "zero"],
        [
            _,
            _,
            Some("aggregate_result_value_type sum nullable result"),
        ] => {
            items[2] = s(Some("aggregate_result_value_type sum of no rows is zero"));
            return Value::Array(items);
        }
        _ => return Value::Array(items),
    };
    if let Some(Value::Array(operands)) = items.get_mut(3) {
        for operand in operands {
            if let Some(at) = pair.iter().position(|word| *operand == s(Some(word))) {
                *operand = s(Some(pair[1 - at]));
            }
        }
    }
    Value::Array(items)
}

fn expected(ix: &Index, t: &str, input: &Value, out: &Value) -> String {
    if t == "key"
        && mysql_scalar(list(input)).is_some()
        && list(input)[5] == s(Some("mysql"))
        && list(out)[2..]
            == [
                s(Some("dialect_lowering_gap")),
                arr(vec![s(Some("unknown")), s(Some("dialect_lowering_gap"))]),
            ]
    {
        let mut fields = list(out).to_vec();
        fields[2] = Value::Null;
        fields[3] = arr(vec![s(Some("unknown")), s(Some("not_evidenced"))]);
        return json(&arr(fields));
    }
    // The dump has no result rule for a Decimal `/`.
    if let Some(at) = ix
        .all
        .iter()
        .position(|fact| t == "key" && newer(fact) && list(&fact_json(fact))[..7] == *list(input))
    {
        let mut fields = list(out).to_vec();
        fields[1] = Value::Bool(true);
        fields[2] = Value::Null;
        fields[3] = arr(vec![s(Some("found")), int(at)]);
        return json(&arr(fields));
    }
    if t == "table"
        && matches!(
            text(input).as_deref(),
            Some(
                "pietto.semantic.capability_signatures._SCALAR_FUNCTION_FACTS"
                    | "pietto.semantic.capability_signatures._CAPABILITY_SIGNATURE_FACTS"
            )
        )
    {
        let mut facts = list(out).to_vec();
        facts.iter_mut().for_each(mysql_evidence);
        return json(&arr(facts));
    }
    json(out)
}

#[test]
fn capabilities_match_the_oracle() {
    let ix = Index::new();
    let tables: HashMap<&str, &[Arc<CapabilityFact>]> =
        leaves().into_iter().chain(composites()).collect();
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    let mut shown = 0;
    for line in oracle_cases().lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let t = text(field(&case, "t")).unwrap();
        let [input, out] = ["in", "out"].map(|name| sum_of_no_rows(field(&case, name)));
        let input = &input;
        let got = match t.as_str() {
            "table" => arr(tables[text(input).unwrap().as_str()]
                .iter()
                .filter(|f| !newer(f))
                .map(|f| fact_json(f))
                .collect()),
            "key" => key_case(&ix, input),
            "ctor" => ctor_case(&ix, input),
            "compose" => compose_case(&ix, input),
            other => panic!("unknown case {other}"),
        };
        let (want, got) = (expected(&ix, &t, input, &out), json(&got));
        let entry = counts.entry(t).or_default();
        entry.0 += 1;
        if want == got {
            entry.1 += 1;
        } else if shown < 10 {
            shown += 1;
            eprintln!("MISMATCH in={}\n  want={want}\n  got ={got}", json(input));
        }
    }
    let mut summary: Vec<_> = counts.into_iter().collect();
    summary.sort();
    eprintln!("{summary:?}");
    assert_eq!(summary.len(), 4, "{summary:?}");
    assert!(summary.iter().all(|(_, (n, m))| n == m), "{summary:?}");
}

#[test]
fn tables_load_and_blank_is_python_isspace() {
    assert_eq!(inv::_CAPABILITY_FACTS.len(), 41);
    let key = CapabilityKey::new(
        CapabilityDomain::LogicalType,
        Some("\u{1c}"),
        None,
        &[],
        None,
        None,
        None,
    );
    assert_eq!(
        key.unwrap_err().message,
        "subject requires exact nonblank text"
    );
    let key = CapabilityKey::new(
        CapabilityDomain::LogicalType,
        Some("\u{200b}"),
        None,
        &[],
        None,
        None,
        None,
    );
    assert!(key.is_ok(), "U+200B is not str.isspace");
}
