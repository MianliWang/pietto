//! `tests/test_ir_relational_inspection.py` (base `c32efdd`): single-match retention, predicate
//! and scalar-any inspection over real sources, and pure-document forgeries (moved lets,
//! reversed calls, dropped fields, retargeted captures). Sources: inline, or `cases.tsv`.

use std::sync::Arc;

use pietto_observe::_project::project_query_block_ir_pure_boundary::{
    PROJECT_FLAT_RELATIONAL_IR_INSPECTION_FORMAT as FORMAT, ProjectQueryBlockIRPortableRef as Ref,
    ProjectQueryBlockIRPortableRefDomain as Domain, ProjectQueryBlockIRPureDocument as Document,
    ProjectQueryBlockIRPureField as Field, ProjectQueryBlockIRPureOutcome as Outcome,
    ProjectQueryBlockIRPureRecord as Record, ProjectQueryBlockIRPureStatus as Pure,
    ProjectQueryBlockIRPureTag as Tag, ProjectQueryBlockIRPureValue as Value,
    ProjectQueryBlockIRRecordKind as K, evaluate_project_query_block_ir_document as evaluate,
    project_query_block_ir_pure_enumeration as enumeration,
    project_query_block_ir_pure_integer as integer, project_query_block_ir_pure_ref as pure_ref,
    project_query_block_ir_pure_refs as refs, project_query_block_ir_pure_texts as texts,
};
use pietto_project_core::_project::project_join_conditions::ProjectRelationshipMinimumBound;
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchProofKind as Proof, ProjectSingleMatchRequest, ProjectSingleMatchScope,
    ProjectSingleMatchState as State,
};
use pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue as Candidate;
use pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as Binding;
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRQueryBlockEntry as Entry, ProjectIRQueryBlockTerminalBlocker as Blocker,
    ProjectIRQueryBlockTerminalReason,
};
use pietto_qbir::_project::project_query_block_ir_inspection::{
    ProjectIRQueryBlockInspectionProduct, build_project_query_block_ir_inspection,
};

use super::common::{query_block, request, requests, roots_case, source, with_requests};
use crate::forge::{Roots, roots_main};
use crate::replace;

/// The verified inspection product of `roots`.
fn product(roots: &Roots) -> Arc<ProjectIRQueryBlockInspectionProduct> {
    build_project_query_block_ir_inspection(&roots.bundle(), &roots.ast).expect("inspection")
}

fn value<'a>(record: &'a Record, key: &str) -> &'a Value {
    let found = record.fields.iter().find(|f| f.key.as_str() == Some(key));
    &found.unwrap_or_else(|| panic!("{key}")).value
}

fn text(record: &Record, key: &str) -> String {
    let value = value(record, key).text.as_ref().expect("text");
    value.as_str().expect("utf-8").to_owned()
}

fn field(record: &Record, key: &str, new: Value) -> Record {
    let mut record = record.clone();
    for item in &mut record.fields {
        if item.key.as_str() == Some(key) {
            item.value = new.clone();
        }
    }
    record
}

fn with_record(document: &Document, position: usize, record: Option<Record>) -> Document {
    let mut records = document.records.clone();
    match record {
        Some(record) => records[position] = record,
        None => {
            records.remove(position);
        }
    }
    Document {
        records,
        ..document.clone()
    }
}

/// `{declared_name: ref}` of the owner entries.
fn owners(document: &Document) -> Vec<(String, Ref)> {
    (document.records.iter())
        .filter(|r| r.kind == K::OwnerEntry)
        .map(|r| {
            (
                text(r, "declared_name"),
                value(r, "ref").r#ref.expect("ref"),
            )
        })
        .collect()
}

fn owner(owners: &[(String, Ref)], name: &str) -> Ref {
    owners.iter().find(|(n, _)| n == name).expect(name).1
}

fn same<T>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// tests/test_ir_relational_inspection.py::test_single_match_retains_actual_boundary_proof_and_warning
#[test]
fn test_single_match_retains_actual_boundary_proof_and_warning() {
    for scenario in [
        "unproved",
        "matched_key",
        "guarded_key",
        "right_limit",
        "global",
    ] {
        let text = match scenario {
            "unproved" => source("sm_unproved"),
            "matched_key" => source("sm_asym_unique"),
            "guarded_key" => source("sm_asym_unique").replace(
                "inner join r on Link(lhs, r)",
                "inner join r on Link(lhs, r) and r.id > 0",
            ),
            "right_limit" => source("sm_right_limit"),
            _ => source("sm_global"),
        };
        let original = roots_main(scenario, &text);
        let last = request(&original.completed, -1);
        let roots = with_requests(original, &[last.clone(), last]);
        assert!(roots.completed.ok, "{scenario}");
        let snapshot = &roots.snapshot;
        assert_eq!(snapshot.requirements.len(), 2);
        let entries = &roots.completed.single_matches.entries;
        assert_eq!(entries.len(), 2);
        for (requirement, assessment) in snapshot.requirements.iter().zip(entries) {
            assert!(Arc::ptr_eq(&requirement.assessment, assessment));
            assert_eq!(requirement.input_pairs().len(), 1);
            assert_eq!(requirement.proofs.len(), assessment.proofs.len());
            assert!(
                (requirement.proofs.iter().zip(&assessment.proofs))
                    .all(|(image, source)| Arc::ptr_eq(&image.source, source))
            );
            assert_eq!(
                assessment.downstream_enforcement_required,
                scenario == "unproved"
            );
            assert!(assessment.condition.is_some());
            let kinds: Vec<_> = assessment.proofs.iter().map(|p| p.kind).collect();
            match scenario {
                "matched_key" | "guarded_key" => assert_eq!(kinds, [Proof::MatchedKey]),
                "right_limit" => assert_eq!(kinds, [Proof::RightLimit]),
                "global" => assert_eq!(kinds, [Proof::RightGlobal]),
                _ => {}
            }
        }
        let product = product(&roots);
        assert!(same(
            &product.inspection.requirements,
            &snapshot.requirements
        ));
        assert_eq!(product.document.format_marker.as_str(), Some(FORMAT));
        if scenario == "unproved" {
            assert_eq!(roots.completed.diagnostics.len(), 1);
            let diagnostic = entries[0].diagnostic.as_ref().expect("a diagnostic");
            assert!(Arc::ptr_eq(&product.inspection.diagnostics[0], diagnostic));
            assert!(contains(&product.canonical_bytes, b"PIE-S2337"));
        }
    }
}

/// tests/test_ir_relational_inspection.py::test_explicit_join_requirements_keep_distinct_composed_boundaries
#[test]
fn test_explicit_join_requirements_keep_distinct_composed_boundaries() {
    for both_unique in [false, true] {
        let original = roots_case(if both_unique {
            "path_unique"
        } else {
            "path_any"
        });
        let requests = requests(&original.completed);
        assert_eq!(requests.len(), 2);
        assert!(
            requests
                .iter()
                .all(|r| r.scope == ProjectSingleMatchScope::DirectBinary)
        );
        let base = original.completed.clone();
        let roots = with_requests(original, &requests);
        assert!(roots.completed.ok);
        let assessments = &roots.completed.single_matches.entries;
        let kinds: Vec<Vec<_>> = (assessments.iter())
            .map(|a| a.proofs.iter().map(|p| p.kind).collect())
            .collect();
        let second_kinds = if both_unique {
            vec![Proof::MatchedKey]
        } else {
            vec![]
        };
        assert_eq!(kinds, [vec![Proof::MatchedKey], second_kinds]);
        let enforcement: Vec<_> = assessments
            .iter()
            .map(|a| a.downstream_enforcement_required)
            .collect();
        assert_eq!(enforcement, [false, !both_unique]);
        let snapshot = &roots.snapshot;
        let entry = query_block(&roots, "result");
        let [first, second] = &entry.join_prefix.as_ref().expect("join prefix").joins[..] else {
            panic!("two joins")
        };
        assert!(second.inputs[0].r#use.output == first.output.occurrence);
        assert!(first.inputs[0].r#use.output == second.inputs[1].r#use.output);
        assert!(!Arc::ptr_eq(
            &first.inputs[0].r#use,
            &second.inputs[1].r#use
        ));
        assert_eq!(snapshot.requirements.len(), 2);
        for (((request, assessment), retained), boundary) in (requests.iter().zip(assessments))
            .zip(&snapshot.requirements)
            .zip([first, second])
        {
            assert!(Arc::ptr_eq(&assessment.request, request));
            assert!(Arc::ptr_eq(&retained.assessment, assessment));
            let Some(Entry::ProjectIRCompletedQueryBlockOutput(owner)) = &retained.owner_entry
            else {
                panic!("the owner entry")
            };
            assert!(Arc::ptr_eq(owner, &entry));
            assert!(
                retained.boundaries.len() == 1 && Arc::ptr_eq(&retained.boundaries[0], boundary)
            );
            let pairs = retained.input_pairs();
            assert_eq!(pairs.len(), 1);
            assert!(Arc::ptr_eq(&pairs[0].0, &boundary.inputs[0].r#use));
            assert!(Arc::ptr_eq(&pairs[0].1, &boundary.inputs[1].r#use));
            assert!(assessment.condition.is_some());
            assert_eq!(retained.proofs.len(), assessment.proofs.len());
            for (image, proof) in retained.proofs.iter().zip(&assessment.proofs) {
                assert!(Arc::ptr_eq(&image.source, proof) && proof.kind == Proof::MatchedKey);
            }
        }
        assert_eq!(assessments[0].state, State::Proved);
        let second_state = if both_unique {
            State::Proved
        } else {
            State::LegalUnproved
        };
        assert_eq!(assessments[1].state, second_state);
        let codes: Vec<_> = roots
            .completed
            .diagnostics
            .iter()
            .map(|d| d.code.to_string())
            .collect();
        assert_eq!(
            codes,
            if both_unique {
                vec![]
            } else {
                vec!["PIE-S2337".to_string()]
            }
        );
        let product = product(&roots);
        assert!(contains(&product.canonical_bytes, b"direct_binary"));
        assert!(contains(&product.canonical_bytes, b"matched_key"));
        let (left, right) = assessments[0].input_pairs[0].clone();
        for wrong_pairs in [vec![(right, left)], assessments[1].input_pairs.clone()] {
            let forged: Arc<ProjectSingleMatchRequest> =
                Arc::new(replace!(requests[0], input_pairs = Some(wrong_pairs)));
            let rejected = pietto_project_core::_project::project_completed_semantics::with_project_single_match_requests(
                &roots.ast, &base, &[forged],
            );
            assert_eq!(rejected.single_matches.entries[0].state, State::Invalid);
            let codes: Vec<_> = rejected
                .diagnostics
                .iter()
                .map(|d| d.code.to_string())
                .collect();
            assert_eq!(codes, ["PIE-S2338"]);
        }
    }
}

/// tests/test_ir_relational_inspection.py::test_invalid_request_blocks_owner_and_all_set_membership_dependencies
#[test]
fn test_invalid_request_blocks_owner_and_all_set_membership_dependencies() {
    let text = source("join_true").replace("query result:", "table invalid_owner:")
        + "table blocked:\n    union all invalid_owner, invalid_owner\nquery valid:\n    from lhs\n    select:\n        id\n";
    let original = roots_main("invalid_request", &text);
    let forged = Arc::new(replace!(
        request(&original.completed, 0),
        input_pairs = Some(vec![])
    ));
    let roots = with_requests(original, &[forged]);
    assert!(!roots.completed.ok);
    let terminal = |name: &str| match roots.entry(name) {
        Entry::ProjectIRQueryBlockTerminal(entry) => entry,
        _ => panic!("{name}: not a terminal"),
    };
    let (bad, blocked) = (terminal("invalid_owner"), terminal("blocked"));
    assert_eq!(
        bad.reason,
        ProjectIRQueryBlockTerminalReason::InvalidSingleMatch
    );
    let Blocker::Terminals(blockers) = &blocked.blocker else {
        panic!("input terminals")
    };
    assert!(same(blockers, &[bad.clone(), bad.clone()]));
    assert!(Arc::ptr_eq(
        &bad.starting_allocation,
        &bad.ending_allocation
    ));
    assert!(Arc::ptr_eq(
        &blocked.starting_allocation,
        &blocked.ending_allocation
    ));
    assert!(!matches!(
        roots.entry("valid"),
        Entry::ProjectIRQueryBlockTerminal(_)
    ));
    assert!(contains(&product(&roots).canonical_bytes, b"PIE-S2338"));
}

/// `_moved_lets(document, pairs)`: the let records rewritten as (owner position, let position).
fn moved_lets(document: &Document, pairs: &[(i128, i128)]) -> Document {
    let first = document
        .records
        .iter()
        .position(|r| r.kind == K::OwnerLet)
        .expect("a let");
    let rest: Vec<_> = document
        .records
        .iter()
        .filter(|r| r.kind != K::OwnerLet)
        .cloned()
        .collect();
    let moved = pairs.iter().map(|&(owner, position)| Record {
        kind: K::OwnerLet,
        fields: vec![
            Field {
                key: "owner".into(),
                value: pure_ref(Ref {
                    domain: Domain::OwnerEntry,
                    position: owner,
                }),
            },
            Field {
                key: "let_position".into(),
                value: integer(position),
            },
        ],
    });
    let records = (rest[..first].iter().cloned())
        .chain(moved)
        .chain(rest[first..].iter().cloned())
        .collect();
    Document {
        records,
        ..document.clone()
    }
}

/// tests/test_ir_relational_inspection.py::test_a_let_coordinate_is_never_dropped_moved_or_swapped
#[test]
fn test_a_let_coordinate_is_never_dropped_moved_or_swapped() {
    // `LET_SET`: `_pietto_project_join.BASE` and a union of two relation lets.
    let base = source("join_true")
        .split_once("query result:")
        .expect("base")
        .0
        .to_owned();
    let text = base
        + "query result:\n    let left_rows:\n        from lhs\n        select:\n            id\n            key\n    let right_rows:\n        from rhs\n        select:\n            id\n            key\n    union distinct left_rows, right_rows\n";
    let document = (*product(&roots_main("let_set", &text)).document).clone();
    let owners = owners(&document);
    let position = |name: &str| owner(&owners, name).position;
    let (left, right, result) = (
        position("left_rows"),
        position("right_rows"),
        position("result"),
    );
    assert!(left < right);
    let mut onto_declaration = vec![(result, 0), (right, 1)];
    onto_declaration.sort();
    for (pairs, status) in [
        (vec![], Pure::InvalidEntry),
        // The declaration takes the let coordinate its own let lost.
        (onto_declaration, Pure::InvalidRef),
        (vec![(left, 2), (right, 1)], Pure::InvalidRef),
        (vec![(left, 1), (right, 0)], Pure::InvalidRef),
        (vec![(right, 1), (left, 0)], Pure::InvalidRef),
    ] {
        let outcome = evaluate(&moved_lets(&document, &pairs));
        assert_eq!(outcome.status, status, "{pairs:?}");
        assert!(outcome.canonical_bytes.is_none());
    }
}

/// tests/test_ir_relational_inspection.py::test_predicate_inspection_retains_all_calls_keys_and_located_equalities
#[test]
fn test_predicate_inspection_retains_all_calls_keys_and_located_equalities() {
    let original = roots_main(
        "predicate_calls",
        "shape Row:\n    id: Int\n    row_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Same(a: Row, b: Row):\n    a.id == b.id and b.id > 0\nquery result:\n    from lhs\n    inner join rhs on Same(lhs, rhs) and Same(lhs, rhs)\n    where Same(lhs, rhs) or not Same(lhs, rhs)\n    select:\n        matched = Same(lhs, rhs)\n        id = lhs.id\n",
    );
    assert!(original.completed.ok);
    let first = request(&original.completed, 0);
    let roots = with_requests(original, &[first.clone(), first]);
    for assessment in &roots.completed.single_matches.entries {
        let kinds: Vec<_> = assessment.proofs.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [Proof::MatchedKey]);
    }
    let product = product(&roots);
    let observed = &product.inspection;
    let Conditions::ProjectJoinConditionSet(set) = &roots.completed.roots.join_conditions else {
        panic!("a join condition set")
    };
    let expected: Vec<_> = set
        .predicate_expressions
        .iter()
        .flat_map(|r| r.calls.clone())
        .collect();
    assert_eq!(expected.len(), 5);
    assert!(same(&observed.predicate_calls, &expected));
    let ordinals: Vec<_> = observed.predicate_calls.iter().map(|c| c.ordinal).collect();
    assert_eq!(ordinals, [0, 1, 2, 3, 4]);
    let positions: Vec<_> = observed
        .predicate_equalities
        .iter()
        .map(|p| p.conjunct_position)
        .collect();
    assert_eq!(positions, [0, 2]);
    assert!(same(
        &observed.predicate_equalities[0].calls,
        &expected[..1]
    ));
    assert!(same(
        &observed.predicate_equalities[1].calls,
        &expected[1..2]
    ));
    let bindings: Vec<_> = (observed.predicate_key_matches.iter())
        .map(|p| p.binding.identity.binding_position)
        .collect();
    assert_eq!(bindings, [0, 1]);
    assert!(
        (observed.predicate_key_matches.iter())
            .all(|p| p.minimum == ProjectRelationshipMinimumBound::ZeroAllowed)
    );
    let mandatory: Vec<_> = expected
        .iter()
        .map(|c| c.mandatory_equalities.len())
        .collect();
    assert_eq!(mandatory, [1, 1, 0, 0, 0]);
    let document = &product.document;
    let position = (document.records.iter())
        .position(|r| r.kind == K::PredicateExpression)
        .expect("a predicate expression");
    let original = &document.records[position];
    let reversed: Vec<_> = value(original, "calls")
        .refs
        .iter()
        .rev()
        .cloned()
        .collect();
    let damaged = with_record(
        document,
        position,
        Some(field(original, "calls", refs(reversed))),
    );
    assert_ne!(evaluate(&damaged).status, Pure::Ok);
}

/// tests/test_ir_relational_inspection.py::test_predicate_equalities_keep_only_comparisons_that_keep_key_distinctions
#[test]
fn test_predicate_equalities_keep_only_comparisons_that_keep_key_distinctions() {
    for (index, (on, positions, matched)) in [
        ("lhs.f == rhs.id and lhs.id == rhs.id", vec![1], vec![0, 1]),
        ("rhs.id == lhs.f and lhs.d == rhs.id", vec![1], vec![1]),
        ("lhs.f == rhs.id or lhs.id == rhs.id", vec![], vec![]),
        ("lhs.f == rhs.id", vec![], vec![]),
        ("lhs.x == rhs.id", vec![], vec![]),
        ("lhs.x == rhs.x and lhs.id == rhs.id", vec![1], vec![0, 1]),
        ("lhs.ts == rhs.day", vec![0], vec![1]),
    ]
    .into_iter()
    .enumerate()
    {
        let text = format!(
            "shape Row:\n    id: Int\n    f: Float\n    d: Decimal(30, 0)\n    x: Any\n    ts: Timestamp\n    day: Date\n    row_key = unique(id)\n    day_key = unique(day)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nquery result:\n    from lhs\n    inner join rhs on {on}\n    select:\n        id = lhs.id\n"
        );
        let original = roots_main(&format!("key_distinctions_{index}"), &text);
        assert!(original.completed.ok, "{on}");
        let first = request(&original.completed, 0);
        let roots = with_requests(original, &[first]);
        let product = product(&roots);
        let observed = &product.inspection;
        let found: Vec<i64> = observed
            .predicate_equalities
            .iter()
            .map(|p| p.conjunct_position)
            .collect();
        assert_eq!(found, positions, "{on}");
        let mut keys: Vec<i64> = (observed.predicate_key_matches.iter())
            .map(|m| m.binding.identity.binding_position)
            .collect();
        keys.sort();
        assert_eq!(keys, matched, "{on}");
        let [assessment] = &roots.completed.single_matches.entries[..] else {
            panic!("one assessment")
        };
        let kinds: Vec<_> = assessment.proofs.iter().map(|p| p.kind).collect();
        let expected = if matched.is_empty() {
            vec![]
        } else {
            vec![Proof::MatchedKey]
        };
        assert_eq!(kinds, expected, "{on}");
        assert_eq!(evaluate(&product.document).status, Pure::Ok);
    }
}

/// tests/test_ir_relational_inspection.py::test_scalar_any_inspection_keeps_nested_bindings_and_rejects_missing_field
#[test]
fn test_scalar_any_inspection_keeps_nested_bindings_and_rejects_missing_field() {
    let roots = roots_main(
        "scalar_any_nested",
        "shape Row:\n    id: Int\nsource orders: Row = postgres.table(\"orders\")\nsource customers: Row = postgres.table(\"customers\")\nquery result:\n    from orders\n    where orders.id > 0 or any(any(other.id == buyer.id for other in customers) and buyer.id == orders.id for buyer in customers)\n    select id = orders.id\n",
    );
    assert!(roots.completed.ok);
    let product = product(&roots);
    let inspection = &product.inspection;
    let [outer, inner] = &inspection.scalar_existence_values[..] else {
        panic!("two scalar existence values")
    };
    assert!(same(&outer.nested, std::slice::from_ref(inner)));
    assert!(Arc::ptr_eq(
        &outer.input.binding.origin,
        &inspection.scalar_existence_uses[0]
    ));
    assert!(Arc::ptr_eq(
        &inner.input.binding.origin,
        &inspection.scalar_existence_uses[1]
    ));
    assert!(outer.references.len() == 2 && inner.references.len() == 2);
    let Some(Candidate::ProjectAnyField(target)) = inner.references[1].target() else {
        panic!("a field target")
    };
    assert!(
        matches!(&target.binding, Binding::ProjectAnyRowBinding(b) if Arc::ptr_eq(b, &outer.input.binding))
    );
    let document = &product.document;
    assert_eq!(evaluate(document).status, Pure::Ok);
    let records = &document.records;
    let position = records
        .iter()
        .position(|r| r.kind == K::ScalarAnyField)
        .expect("a field");
    assert_ne!(
        evaluate(&with_record(document, position, None)).status,
        Pure::Ok
    );
    let uses: Vec<_> = (records.iter())
        .filter(|r| r.kind == K::ScalarAnyUse)
        .map(|r| value(r, "ref").r#ref.expect("ref"))
        .collect();
    let [outer_use, inner_use] = &uses[..] else {
        panic!("two uses")
    };
    let inner_record = (records.iter())
        .find(|r| r.kind == K::ScalarAnyValue && value(r, "use").r#ref.as_ref() == Some(inner_use))
        .expect("the inner value");
    let inner_references = &value(inner_record, "references").refs;
    let candidate_position = (records.iter())
        .position(|r| {
            r.kind == K::ScalarAnyCandidate
                && value(r, "local").tag == Tag::Ref
                && value(r, "local").r#ref.as_ref() == Some(outer_use)
                && text(r, "name") == "buyer"
                && inner_references.contains(value(r, "reference").r#ref.as_ref().expect("ref"))
        })
        .expect("the outer buyer candidate");
    let changed = field(&records[candidate_position], "local", pure_ref(*inner_use));
    let graft = with_record(document, candidate_position, Some(changed));
    assert_ne!(evaluate(&graft).status, Pure::Ok);
}

/// `(record position, field key, new value)` changes of one damage.
type Damage = Vec<(usize, &'static str, Value)>;

const CAPTURE_SOURCE: &str = "shape Row:\n    id: Int\nsource orders: Row = postgres.table(\"orders\")\nsource customers: Row = postgres.table(\"customers\")\nsource regions: Row = postgres.table(\"regions\")\nquery result:\n    from orders\n    inner join regions on orders.id == regions.id\n    where any(buyer.id == orders.id and buyer.id == regions.id for buyer in customers)\n    select id = orders.id\n";

fn invalid_document() -> Outcome {
    Outcome {
        status: Pure::InvalidDocument,
        canonical_bytes: None,
        record_position: Some(0),
        field_position: Some(0),
    }
}

/// tests/test_ir_relational_inspection.py::test_scalar_any_outer_capture_cannot_be_retargeted
#[test]
fn test_scalar_any_outer_capture_cannot_be_retargeted() {
    let roots = roots_main("capture_retarget", CAPTURE_SOURCE);
    assert!(roots.completed.ok);
    let document = (*product(&roots).document).clone();
    assert_eq!(evaluate(&document).status, Pure::Ok);
    let owners = owners(&document);
    for captured in ["orders", "regions"] {
        let positions: Vec<_> = (document.records.iter().enumerate())
            .filter(|(_, r)| r.kind == K::ScalarAnyCandidate && text(r, "name") == captured)
            .map(|(i, _)| i)
            .collect();
        let [position] = positions[..] else {
            panic!("one {captured} candidate")
        };
        let candidate = &document.records[position];
        assert_eq!(
            value(candidate, "target").r#ref,
            Some(owner(&owners, captured))
        );
        let changed = field(candidate, "target", pure_ref(owner(&owners, "customers")));
        let damaged = with_record(&document, position, Some(changed));
        assert_eq!(evaluate(&damaged), invalid_document(), "{captured}");
    }
}

/// tests/test_ir_relational_inspection.py::test_scalar_any_capture_is_bound_to_its_verified_input_fields
#[test]
fn test_scalar_any_capture_is_bound_to_its_verified_input_fields() {
    let shape = CAPTURE_SOURCE.replace(
        "    id: Int\n",
        "    id: Int\n    code: Text | None\n    rank: Int\n",
    );
    let roots = roots_main("capture_inputs", &shape);
    assert!(roots.completed.ok);
    let document = (*product(&roots).document).clone();
    let records = &document.records;
    let owners = owners(&document);
    let customers = pure_ref(owner(&owners, "customers"));
    for captured in ["orders", "regions", "buyer"] {
        let position = (records.iter())
            .position(|r| r.kind == K::ScalarAnyCandidate && text(r, "name") == captured)
            .expect("the candidate");
        let candidate = &records[position];
        let names: Vec<_> = value(candidate, "input_names")
            .texts
            .iter()
            .map(|t| t.as_str().unwrap_or(""))
            .collect();
        assert_eq!(names, ["id", "code", "rank"]);
        let nullability = value(candidate, "nullability")
            .enumeration
            .as_ref()
            .and_then(|e| e.as_str());
        assert_eq!(nullability, Some("non_null"));
        let mut damages: Vec<(&str, Damage)> = vec![
            (
                "nullability",
                vec![(position, "nullability", enumeration("nullable".into()))],
            ),
            (
                "extra name",
                vec![(
                    position,
                    "input_names",
                    texts(vec!["id".into(), "code".into(), "rank".into(), "x".into()]),
                )],
            ),
            (
                "rotated names",
                vec![(
                    position,
                    "input_names",
                    texts(vec!["id".into(), "rank".into(), "code".into()]),
                )],
            ),
        ];
        if captured != "buyer" {
            assert_eq!(
                value(candidate, "target").r#ref,
                Some(owner(&owners, captured))
            );
            let dependencies: Vec<_> = (records.iter().enumerate())
                .filter(|(_, r)| {
                    r.kind == K::Dependency
                        && value(r, "consumer").r#ref == Some(owner(&owners, "result"))
                        && value(r, "ordinal").integer == value(candidate, "position").integer
                })
                .map(|(i, _)| i)
                .collect();
            let [dependency] = dependencies[..] else {
                panic!("one dependency")
            };
            assert_eq!(
                value(&records[dependency], "target").r#ref,
                Some(owner(&owners, captured))
            );
            damages.push((
                "dependency",
                vec![(dependency, "target", customers.clone())],
            ));
            damages.push((
                "target and dependency",
                vec![
                    (position, "target", customers.clone()),
                    (dependency, "target", customers.clone()),
                ],
            ));
        }
        for (name, changes) in damages {
            let mut damaged = records.clone();
            for (at, key, new) in changes {
                damaged[at] = field(&damaged[at], key, new);
            }
            let damaged = Document {
                records: damaged,
                ..document.clone()
            };
            assert_eq!(evaluate(&damaged), invalid_document(), "{captured} {name}");
        }
    }
}
