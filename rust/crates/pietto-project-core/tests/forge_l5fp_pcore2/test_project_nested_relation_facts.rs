//! `tests/test_project_nested_relation_facts.py`: the Collect / Unnest fact set, the nested
//! relation type and the semantic result's nested sidecar.

use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_core::_project::model::{
    ProjectNestedRelationElementField, ProjectNestedRelationType, ProjectResolvedType,
    ProjectResolvedTypeKind, ProjectRowFieldNullability, ProjectSemanticResult,
};
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleCollectReadFact, ProjectModuleRelationSemanticFacts,
    ProjectNestedRelationFactReason, ProjectNestedRelationFactStatus,
};
use pietto_project_core::_project::nested_relation_facts::ProjectNestedRelationFactSet;
use pietto_project_core::_project::project_row_equivalence::same_canonical_type;
use pyvalue::PyStr;

use crate::forge::{Project, Stages, py_panic};

const SOURCE: &str = "shape Row:\n    id: Int\n    note: Text | None\nsource rows: Row = postgres.table(\"rows\")\nquery parent:\n    let children:\n        from rows\n        select id, note\n        order by:\n            id\n    from rows\n    select:\n        nested = collect children\n";
/// `_semantic(tmp_path, source)`: `main.pietto` in a schema 2 project.
fn semantic(name: &str, source: &str) -> (Stages, Arc<ProjectSemanticResult>) {
    Project::new(name, &[("main.pietto", source)]).semantic()
}

/// `_facts(semantic)`.
fn facts(semantic: &ProjectSemanticResult) -> Arc<ProjectNestedRelationFactSet> {
    semantic
        .nested_relation_facts
        .clone()
        .expect("the nested sidecar")
}

/// `_expanded(join)`: [`SOURCE`] and a query unnesting `parent.nested`.
fn expanded(join: &str) -> String {
    format!(
        "{SOURCE}query expanded:\n    from parent\n    let child = unnest(parent.nested)\n    {join}\n    select:\n        id\n"
    )
}

/// `_relation_facts(semantic, name)` (not a let).
fn relation_facts(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = semantic
        .module_semantic_facts
        .as_ref()
        .expect("semantic facts");
    let found: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|item| {
            item.owner.identity.declared_name == name && item.owner.let_position.is_none()
        })
        .cloned()
        .collect();
    assert_eq!(found.len(), 1, "{name}");
    found[0].clone()
}

/// A forged Collect read fact: `read`'s fields with `nested_type` and `diagnostic` replaced.
fn collect_read(
    read: &ProjectModuleCollectReadFact,
    nested_type: Option<Arc<ProjectNestedRelationType>>,
    diagnostic: Option<Arc<Diagnostic>>,
) -> ProjectModuleCollectReadFact {
    ProjectModuleCollectReadFact {
        read: read.read.clone(),
        target: read.target.clone(),
        closed: read.closed,
        nested_type,
        order_by_clause: read.order_by_clause,
        limit_clause: read.limit_clause,
        diagnostic,
    }
}

/// tests/test_project_nested_relation_facts.py::test_a_collect_value_is_a_nested_relation_type_of_its_let_occurrence
///
/// The `SimpleNamespace` descriptor (`TypeError`) is type-enforced: `ProjectResolvedType.nested`
/// is `Option<Arc<ProjectNestedRelationType>>`; `container_nullability` is no field of it.
#[test]
fn test_a_collect_value_is_a_nested_relation_type_of_its_let_occurrence() {
    let source = format!(
        "{}query twin:\n    let children:\n        from rows\n        select id, note\n        order by:\n            id\n    from rows\n    select:\n        nested = collect children\n",
        SOURCE.replace(
            "nested = collect children",
            "first = collect children\n        second = collect children"
        )
    );
    let (_stages, semantic) = semantic("collect_type", &source);
    assert_eq!(ProjectResolvedTypeKind::ALL.len(), 6);
    assert_eq!(
        ProjectResolvedTypeKind::NestedRelation.value(),
        "nested_relation"
    );
    let parent = relation_facts(&semantic, "parent");
    let [first, second] = &parent.collect_reads[..] else {
        panic!("two reads")
    };
    let twin = relation_facts(&semantic, "twin").collect_reads[0].clone();
    let field = parent.state.schema.as_ref().expect("a schema").fields["first"].clone();
    let resolved = &field.resolved_type;
    assert_eq!(resolved.kind, ProjectResolvedTypeKind::NestedRelation);
    assert_eq!(resolved.name, "<nested relation>");
    assert!(resolved.symbol.is_none());
    assert!(Arc::ptr_eq(
        resolved.nested.as_ref().unwrap(),
        first.nested_type.as_ref().unwrap()
    ));
    assert_eq!(field.nullability, ProjectRowFieldNullability::NonNull);
    let hash = |value: &ProjectResolvedType| {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        BuildHasherDefault::<DefaultHasher>::default().hash_one(value)
    };
    let (first_type, second_type) = (
        first.resolved_type().unwrap(),
        second.resolved_type().unwrap(),
    );
    assert!(first_type == second_type);
    assert_eq!(hash(&first_type), hash(&second_type));
    assert!(first_type != twin.resolved_type().unwrap());
    let nested = first.nested_type.clone().unwrap();
    let typed = |name: &str, kind, nested| ProjectResolvedType {
        name: name.to_owned(),
        kind,
        symbol: None,
        nested,
        digits: Default::default(),
    };
    assert_py_err!(
        typed(
            "<nested relation>",
            ProjectResolvedTypeKind::NestedRelation,
            None
        )
        .__post_init__(),
        ValueError,
        "nested descriptor"
    );
    assert_py_err!(
        typed("Int", ProjectResolvedTypeKind::Builtin, Some(nested)).__post_init__(),
        ValueError,
        "nested descriptor"
    );
    assert!(!same_canonical_type(resolved, resolved));
}

/// tests/test_project_nested_relation_facts.py::test_collect_read_facts_are_the_one_authority_of_each_read
#[test]
fn test_collect_read_facts_are_the_one_authority_of_each_read() {
    let source = SOURCE.replace(
        "    from rows\n    select:\n        nested = collect children",
        "    let ids:\n        from rows\n        select id\n        order by id\n    from rows\n    select:\n        nested = collect children\n        just_ids = collect ids",
    );
    let (_stages, semantic) = semantic("collect_reads", &source);
    let reads = relation_facts(&semantic, "parent").collect_reads.clone();
    let [first, second] = &reads[..] else {
        panic!("two reads")
    };
    for read in &reads {
        let nested = read.nested_type.as_ref().expect("typed");
        assert!(read.diagnostic.is_none());
        assert!(read.closed);
        assert_eq!(read.multiplicity(), "bag");
        assert_eq!(
            read.container_nullability(),
            ProjectRowFieldNullability::NonNull
        );
        assert_eq!(nested.collection_depth, 1);
        let target = read.target.as_ref().expect("a target");
        assert_eq!(
            nested.element_relation.let_position,
            target.owner.let_position
        );
    }
    assert!(!Arc::ptr_eq(
        &first.target.as_ref().unwrap().owner,
        &second.target.as_ref().unwrap().owner
    ));
    let names: Vec<_> = (second.nested_type.as_ref().unwrap().element_fields.iter())
        .map(|field| field.identity.name.clone())
        .collect();
    assert_eq!(names, ["id"]);
    let collects = facts(&semantic).collect_facts.clone();
    assert_eq!(collects.len(), reads.len());
    for (item, read) in collects.iter().zip(&reads) {
        assert!(Arc::ptr_eq(&item.collect_read, read));
        assert!(Arc::ptr_eq(
            item.nested_type.as_ref().unwrap(),
            read.nested_type.as_ref().unwrap()
        ));
    }
    let refusal = Arc::new(Diagnostic {
        code: "PIE-S2804".to_owned(),
        severity: Severity::Error,
        message: PyStr::from("Relation let children read by `collect` has no ORDER BY."),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from("main.pietto")),
            line: 13,
            column: 18,
            end_line: None,
            end_column: None,
        }),
        suggestion: None,
        fixes: Vec::new(),
        related: Vec::new(),
    });
    let with_diagnostic = collect_read(first, first.nested_type.clone(), Some(refusal));
    assert_py_err!(
        py_panic(|| with_diagnostic.__post_init__()),
        ValueError,
        "no diagnostic"
    );
    let untyped = collect_read(first, None, None);
    assert_py_err!(
        py_panic(|| untyped.__post_init__()),
        ValueError,
        "names why"
    );
}

/// tests/test_project_nested_relation_facts.py::test_fact_set_rejects_omitted_reordered_and_foreign_occurrences
#[test]
fn test_fact_set_rejects_omitted_reordered_and_foreign_occurrences() {
    let source = SOURCE.replace(
        "nested = collect children",
        "first = collect children\n        second = collect children",
    );
    let (stages, semantic) = semantic("fact_set", &source);
    let facts = facts(&semantic);
    assert_eq!(facts.collect_facts.len(), 2);
    assert_py_err!(
        replace!(&*facts => &stages.ast; collect_facts = facts.collect_facts[..1].to_vec()),
        ValueError,
        "every Collect occurrence"
    );
    assert_py_err!(
        replace!(&*facts => &stages.ast; collect_facts = crate::forge::reversed(&facts.collect_facts)),
        ValueError,
        "every Collect occurrence"
    );
    // Python's `tmp_path / "other"` project lives in the same heap: parse it into this arena.
    let mut stages = stages;
    let other_project = Project::new("fact_set_other", &[("main.pietto", SOURCE)]);
    let other_parsed = other_project.parse_into(&mut stages.ast);
    let other_semantic = stages
        .semantic_of((*other_parsed).clone())
        .expect("semantic");
    let other = self::facts(&other_semantic);
    assert_py_err!(
        replace!(&*facts => &stages.ast; semantic = other.semantic.clone()),
        ValueError,
        "semantic catalog authority"
    );
    assert_py_err!(
        replace!(&*other => &stages.ast; collect_facts = facts.collect_facts[..1].to_vec()),
        ValueError,
        "every Collect occurrence"
    );
}

/// tests/test_project_nested_relation_facts.py::test_fact_set_derives_every_status_reason_target_and_type
///
/// `replace(nested, collection_depth=True)` is type-enforced (`collection_depth: i64` holds no
/// bool); the same check is exercised with a second layer.
#[test]
fn test_fact_set_derives_every_status_reason_target_and_type() {
    let source = format!(
        "{}query other:\n    let children:\n        from rows\n        select:\n            id\n        order by id\n    from rows\n    select:\n        id\n        mine = collect children\n",
        expanded("cross join child")
    );
    let (stages, semantic) = semantic("derives", &source);
    let ast = &stages.ast;
    let facts = facts(&semantic);
    let [collect, other] = &facts.collect_facts[..] else {
        panic!("two Collect facts")
    };
    let [unnest] = &facts.unnest_inputs[..] else {
        panic!("one Unnest")
    };
    let unavailable = ProjectNestedRelationFactStatus::Unavailable;
    let nested = collect.nested_type.clone().expect("typed");
    assert!(other.nested_type.is_some());

    assert_py_err!(
        replace!(&**collect => ast; status = unavailable),
        ValueError,
        "availability must match its reason"
    );
    let forged = replace!(&**collect => ast;
        status = unavailable,
        reason = ProjectNestedRelationFactReason::TargetUnavailable,
        nested_type = None)
    .expect("well formed alone");
    assert_py_err!(
        replace!(&*facts => ast; collect_facts = vec![Arc::new(forged), other.clone()]),
        ValueError,
        "every Collect occurrence"
    );
    assert_py_err!(
        replace!(&**collect => ast; target = Some(collect.owner.clone())),
        ValueError,
        "resolved relation"
    );
    let mut renamed = (**collect.output.as_ref().expect("an output")).clone();
    renamed.name = "renamed".into();
    assert_py_err!(
        replace!(&**collect => ast; output = Some(Arc::new(renamed))),
        ValueError,
        "selected occurrence"
    );
    assert_py_err!(
        replace!(&*nested; collection_depth = 2),
        ValueError,
        "one collection layer"
    );
    assert_py_err!(
        replace!(&**collect => ast; nested_type = other.nested_type.clone()),
        ValueError,
        "resolved local let"
    );
    let mut copy = (*nested).clone();
    copy.element_fields = (nested.element_fields.iter())
        .map(|item| {
            Arc::new(ProjectNestedRelationElementField {
                field: Arc::new((*item.field).clone()),
                ..(**item).clone()
            })
        })
        .collect();
    assert_py_err!(
        replace!(&**collect => ast; nested_type = Some(Arc::new(copy))),
        ValueError,
        "resolved local let"
    );
    let mut forged_unnest = (**unnest).clone();
    forged_unnest.status = unavailable;
    forged_unnest.reason = ProjectNestedRelationFactReason::JoinUnavailable;
    assert_py_err!(
        replace!(&*facts => ast; unnest_inputs = vec![Arc::new(forged_unnest)]),
        ValueError,
        "every Unnest occurrence"
    );
    let mut copied_unnest = (**unnest).clone();
    copied_unnest.source_field = Some(Arc::new((**collect.output.as_ref().unwrap()).clone()));
    copied_unnest.nested_type = Some(nested.clone());
    assert_py_err!(
        replace!(&*facts => ast; unnest_inputs = vec![Arc::new(copied_unnest)]),
        ValueError,
        "every Unnest occurrence"
    );
    assert!(Arc::ptr_eq(
        unnest.collect_read.as_ref().unwrap(),
        &collect.collect_read
    ));
}

/// tests/test_project_nested_relation_facts.py::test_semantic_result_requires_the_nested_relation_sidecar
///
/// The `SimpleNamespace` look-alike (`TypeError`) is type-enforced:
/// `ProjectSemanticResult.nested_relation_facts` is `Option<Arc<ProjectNestedRelationFactSet>>`.
#[test]
fn test_semantic_result_requires_the_nested_relation_sidecar() {
    let (_stages, semantic) = semantic("sidecar", &expanded("cross join child"));
    assert_py_err!(
        replace!(&*semantic; nested_relation_facts = None),
        ValueError,
        "require all module sidecars"
    );
    let extra = Arc::new(Diagnostic {
        code: "PIE-S2301".to_owned(),
        severity: Severity::Error,
        message: PyStr::from("Unknown relation: ghost"),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from("main.pietto")),
            line: 16,
            column: 5,
            end_line: None,
            end_column: None,
        }),
        suggestion: None,
        fixes: Vec::new(),
        related: Vec::new(),
    });
    let mut diagnostics = semantic.diagnostics.clone();
    diagnostics.push(extra);
    assert_py_err!(
        replace!(&*semantic; diagnostics = diagnostics),
        ValueError,
        "exact ordered root projection"
    );
}

/// `_key_facts(semantic)` as typed values: the phase-62 key and FD subjects with their key and FD
/// counts, and the parent's IR keys, FDs, value classes and FD universe, by name. Python's
/// `repr(keys.candidate_keys).count("Candidate")` (two names per key) is the key count here, and
/// `repr(fds).count("FunctionalDependency")` (always 0: no class has that name) is the FD-fact count.
type Names = Vec<Vec<String>>;
type KeyFacts = (
    Vec<String>,
    usize,
    Vec<String>,
    usize,
    Vec<Names>,
    Vec<(Names, Names)>,
    Names,
    Names,
);
fn key_facts(stages: &mut Stages, semantic: &Arc<ProjectSemanticResult>) -> KeyFacts {
    use pietto_project_core::_project::project_completed_semantics::{
        ProjectCompletedSemanticResult, build_project_completed_semantic_result,
    };
    use pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass;
    use pietto_project_core::_project::project_row_keys::build_project_row_keys;
    use pietto_project_core::_project::project_value_fds::build_project_value_fds;

    let keys = build_project_row_keys(&stages.ast, semantic).expect("bind row keys");
    let fds = build_project_value_fds(&keys).expect("derive functional dependencies");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut stages.ast, semantic)
            .expect("complete project")
    else {
        panic!("not concrete")
    };
    let found: Vec<_> = (completed.effective_outputs.base.entries.iter())
        .filter_map(|entry| match entry {
            ProjectEffectiveOutputEntry::ProjectExistingEffectiveOutput(entry)
                if entry.owner.identity.declared_name == "parent"
                    && entry.owner.let_position.is_none() =>
            {
                Some(entry.properties.clone())
            }
            _ => None,
        })
        .collect();
    let [properties] = &found[..] else {
        panic!("one parent output")
    };
    let names = |classes: &[Arc<ProjectIROutputValueClass>]| -> Names {
        (classes.iter())
            .map(|item| {
                (item.members.iter())
                    .map(|member| member.evidence.name.clone())
                    .collect()
            })
            .collect()
    };
    (
        (keys.subjects.iter())
            .map(|subject| {
                let identity = subject.identity().expect("a concrete subject");
                identity.source.identity.declared_name.to_string()
            })
            .collect(),
        keys.candidate_keys.len(),
        (fds.bases.iter())
            .map(|basis| {
                basis
                    .universe
                    .scope
                    .owner
                    .identity
                    .declared_name
                    .to_string()
            })
            .collect(),
        fds.bases.iter().map(|basis| basis.facts.len()).sum(),
        (properties.keys.iter())
            .map(|key| names(&key.determinants))
            .collect(),
        (properties.fds.iter())
            .map(|fd| (names(&fd.determinants), names(&fd.dependents)))
            .collect(),
        names(&properties.value_classes),
        names(&properties.fd_index.universe),
    )
}

/// tests/test_project_nested_relation_facts.py::test_nested_fields_never_reach_keys_dependencies_or_inspection_kinds
///
/// The keys and FDs are those of the relation without its Collect item (AC-10); counts from the
/// 0.2.3 oracle (`stage2/prep/l5fp-pcore2/nested_keys_dump.py`: one candidate key, one FD fact).
/// The "unknown_enumeration" refusal is the test helper `_pietto_ir_inspection`'s (no 0.2.3 product
/// module, no Rust counterpart; the held test-helper-model class, L3-RULINGS 2026-12-07): the
/// product chain it runs on, plan through `verify_project_ir_stage`, is asserted verified here.
#[test]
fn test_nested_fields_never_reach_keys_dependencies_or_inspection_kinds() {
    use pietto_project_core::_project::project_ir::ProjectIRSnapshotScope;
    use pietto_project_core::_project::project_ir_composition::build_project_ir_project_plan;
    use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
    use pietto_project_core::_project::project_ir_evaluation_context::build_project_ir_evaluation_context_stage;
    use pietto_project_core::_project::project_ir_verification::{
        ProjectIRVerificationStatus, verify_project_ir_stage,
    };

    let keyed = SOURCE
        .replace(
            "    note: Text | None\n",
            "    note: Text | None\n    row_key = unique(id)\n",
        )
        .replace(
            "        nested = collect children\n",
            "        id\n        note\n        nested = collect children\n",
        );
    let (mut stages, with_collect) = semantic("keys_with", &keyed);
    let (mut without_stages, without) = semantic(
        "keys_without",
        &keyed.replace("        nested = collect children\n", ""),
    );

    let observed = key_facts(&mut stages, &with_collect);
    assert!(observed == key_facts(&mut without_stages, &without));
    let one = |name: &str| vec![vec![name.to_owned()]];
    assert_eq!(observed.0, ["rows"]);
    assert_eq!(observed.2, ["rows"]);
    assert_eq!((observed.1, observed.3), (1, 1));
    assert_eq!(observed.4, [one("id")]);
    assert_eq!(observed.5, [(one("id"), one("note"))]);
    let both = vec![vec!["id".to_owned()], vec!["note".to_owned()]];
    assert_eq!((&observed.6, &observed.7), (&both, &both));
    assert!(!format!("{observed:?}").contains("nested"));

    let plan = build_project_ir_project_plan(
        &stages.ast,
        with_collect.module_semantic_facts.as_ref().expect("facts"),
        (with_collect.module_attribution_facts.as_ref()).expect("attribution"),
        &ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 0, 0, 0, 0),
    );
    let verification = verify_project_ir_stage(
        &stages.ast,
        &build_project_ir_evaluation_context_stage(&plan),
    );
    assert_eq!(verification.status, ProjectIRVerificationStatus::Verified);
    assert!(verification.issues.is_empty());
}
