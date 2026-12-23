//! `tests/test_project_window_semantic_carrier.py` (base `c32efdd`), its `_project.window_semantics`
//! rows (the `semantic.window_semantics` rows live in `pietto-semantic/tests/forge_l5fx_sem.rs`).
//!
//! Python's `_project_fact` builds the semantic fact by hand and the analysis and the semantic
//! provenance through `object.__new__`. Here one project's real facts are the base (`row_number()`,
//! `lag(score)` and `lag(score, 1, score)` for zero, one and three arguments), and the dependency
//! occurrences, edges, provenance and semantic fact are forged onto them with `replace!`, so the
//! fact's `__post_init__` checks the same forged values. The Python `TypeError` cases are
//! type-enforced; each test names its Rust types.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use pietto_ast::ast_nodes::Span;
use pietto_diag::errors::SourceLocation;
use pietto_project_core::_project::model::{
    ProjectRowFieldProvenance, ProjectRowFieldProvenanceKind as ProvenanceKind,
    ProjectRowResultRole as ResultRole, ProjectSemanticResult,
};
use pietto_project_core::_project::row_dependency_graph::{
    ProjectRowDependencyNode, ProjectRowDependencyNodeKind as Kind,
};
use pietto_project_core::_project::window_semantics::{
    WindowAnalysis, WindowDependencyEdge, WindowDependencyOccurrence, WindowDependencyRole as Role,
    WindowResultIdentity, WindowResultProjectFact, WindowSemanticProvenance,
    deduplicate_window_dependency_edges,
};
use pietto_project_core::py::TableDefOrQueryDef;
use pietto_semantic::semantic::model::{
    EffectiveNullability as Nullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::window_semantics::{
    WindowExpressionSemanticFact, WindowResultAvailability,
    WindowResultAvailabilityKind as AvailabilityKind,
};
use pyvalue::{PyError, PyStr};

use crate::forge::{self, Project, Stages};

const SOURCE: &str = "shape Row:\n    id: Int\n    account_id: Int\n    score: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery ranked:\n    from rows\n    select:\n        id\n        rn = row_number() window(partition by account_id order by id)\n        prior = lag(score) window(partition by account_id order by id)\n        prior3 = lag(score, 1, score) window(partition by account_id order by id)\ntable ranked_table:\n    from rows\n    select:\n        id\n        rn = row_number() window(order by id)\n";

type Occurrences = Vec<Arc<WindowDependencyOccurrence>>;

/// A flat (schema 1) project: its semantic result carries the model with the window facts.
fn project() -> Project {
    Project::new(
        "l5fx_sem_carrier",
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\nexclude = []\n",
            ),
            ("query.pietto", SOURCE),
        ],
    )
}

/// One parse of [`SOURCE`] and its semantic result.
struct Facts {
    stages: Stages,
    semantic: Arc<ProjectSemanticResult>,
}

impl Facts {
    fn of(project: &Project) -> Self {
        let (stages, semantic) = project.semantic();
        Self { stages, semantic }
    }

    fn fact(&self, relation: &str, output: &str) -> Arc<WindowResultProjectFact> {
        let definition = self.definition(relation);
        let model = (self.semantic.model.as_ref())
            .unwrap_or_else(|| panic!("no model: {:?}", self.semantic.diagnostics));
        model.relation_window_result_facts[&definition][output].clone()
    }

    fn definition(&self, relation: &str) -> TableDefOrQueryDef {
        forge::derived_definition(&self.stages.ast, &self.stages.parsed, relation)
    }

    /// The fact whose window takes `argument_count` arguments (`_semantic_fact(argument_count=...)`).
    fn base(&self, argument_count: usize) -> Arc<WindowResultProjectFact> {
        let output = match argument_count {
            0 => "rn",
            1 => "prior",
            3 => "prior3",
            _ => unreachable!("no window with {argument_count} arguments"),
        };
        self.fact("ranked", output)
    }

    /// `_project_fact(argument_count=..., occurrences=..., provenance=...)`.
    fn project_fact(
        &self,
        argument_count: usize,
        occurrences: Occurrences,
        provenance: Option<ProjectRowFieldProvenance>,
    ) -> Result<WindowResultProjectFact, PyError> {
        self.forge(&self.base(argument_count), occurrences, provenance)
    }

    /// `base` with the occurrences, their first-occurrence edges and the provenance (by default
    /// `DERIVED_EXPRESSION` at the occurrence's location) forged in.
    fn forge(
        &self,
        base: &WindowResultProjectFact,
        occurrences: Occurrences,
        provenance: Option<ProjectRowFieldProvenance>,
    ) -> Result<WindowResultProjectFact, PyError> {
        let edges = deduplicate_window_dependency_edges(&occurrences);
        let provenance = provenance.unwrap_or_else(|| ProjectRowFieldProvenance {
            kind: ProvenanceKind::DerivedExpression,
            symbol: None,
            location: Some(Arc::new(span_location(&base.semantic_fact.occurrence.span))),
            untyped_null: false,
        });
        replace!(base => &self.stages.ast;
            dependency_occurrences = occurrences,
            dependency_edges = edges,
            provenance = Arc::new(provenance),
        )
    }
}

/// `_location(span)`.
fn span_location(span: &Span) -> SourceLocation {
    SourceLocation::new(
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    )
}

/// `_location()`.
fn location() -> SourceLocation {
    SourceLocation::new(Some(PyStr::from("query.pietto")), 3, 9, Some(3), Some(43))
}

/// `_node(kind)`.
fn node(kind: Kind) -> Arc<ProjectRowDependencyNode> {
    let text = |value: &str| Some(value.to_owned());
    let mut node = ProjectRowDependencyNode {
        kind,
        name: String::new(),
        relation_name: None,
        output_name: None,
        binding_name: None,
        source_name: None,
        field_name: None,
    };
    match kind {
        Kind::RelationInput => {
            node.name = "rows".to_owned();
            node.relation_name = text("rows");
            node.source_name = text("rows");
        }
        Kind::LetBinding => {
            node.name = "local_score".to_owned();
            node.relation_name = text("ranked");
            node.binding_name = text("local_score");
        }
        Kind::OutputField => {
            node.name = "ranked.rn".to_owned();
            node.relation_name = text("ranked");
            node.output_name = text("rn");
        }
        _ => {
            node.name = "rows.score".to_owned();
            node.relation_name = text("rows");
            node.field_name = text("score");
        }
    }
    Arc::new(node)
}

/// `WindowDependencyOccurrence(...)` as given (its `__post_init__` not yet run).
fn occurrence_values(
    global_ordinal: i64,
    role_ordinal: i64,
    role: Role,
    target: Arc<ProjectRowDependencyNode>,
) -> WindowDependencyOccurrence {
    WindowDependencyOccurrence {
        global_ordinal,
        role_ordinal,
        role,
        target,
        location: Arc::new(location()),
        target_result_role: None,
        computation: None,
        expression: None,
        binding: None,
    }
}

/// The constructor: `__post_init__`, then the carrier.
fn construct(
    values: WindowDependencyOccurrence,
) -> Result<Arc<WindowDependencyOccurrence>, PyError> {
    values.__post_init__().map(|()| Arc::new(values))
}

/// `_dependency(global_ordinal=..., role_ordinal=..., role=...)`.
fn dependency(
    global_ordinal: i64,
    role_ordinal: i64,
    role: Role,
) -> Arc<WindowDependencyOccurrence> {
    let kind = if role == Role::RelationInput {
        Kind::RelationInput
    } else {
        Kind::UpstreamField
    };
    construct(occurrence_values(
        global_ordinal,
        role_ordinal,
        role,
        node(kind),
    ))
    .expect("a dependency")
}

/// The occurrence `_project_fact` gets for `argument_count` arguments in the provenance tests.
fn single_dependency(argument_count: usize) -> Occurrences {
    let role = if argument_count == 0 {
        Role::RelationInput
    } else {
        Role::WindowArgument
    };
    vec![dependency(0, 0, role)]
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// tests/test_project_window_semantic_carrier.py::test_window_result_identity_requires_explicit_alias_and_occurrence
///
/// `wrong_occurrence` (`occurrence=object()`, a `TypeError`) is type-enforced:
/// `WindowResultIdentity::occurrence: Arc<WindowOccurrenceIdentity>`.
#[test]
fn test_window_result_identity_requires_explicit_alias_and_occurrence() {
    let project = project();
    let facts = Facts::of(&project);
    let ast = &facts.stages.ast;
    // table
    let occurrence = facts
        .fact("ranked_table", "rn")
        .semantic_fact
        .occurrence
        .clone();
    let identity = WindowResultIdentity {
        definition: facts.definition("ranked_table"),
        output_name: "rn".to_owned(),
        occurrence: occurrence.clone(),
        role: ResultRole::WindowResult,
    };
    identity.__post_init__(ast).expect("a table identity");
    assert!(matches!(
        identity.definition,
        TableDefOrQueryDef::TableDef(_)
    ));
    assert_eq!(identity.output_name, "rn");
    assert!(Arc::ptr_eq(&identity.occurrence, &occurrence));
    assert_eq!(identity.role, ResultRole::WindowResult);
    // blank_alias
    let base = facts.base(0);
    let blank = replace!(&*base.result_identity => ast; output_name = " ".to_owned());
    assert_py_err!(blank, ValueError, "^output_name must be nonblank$");
}

/// tests/test_project_window_semantic_carrier.py::test_project_row_result_role_window_result_extension_is_exact
///
/// Python's count of `WINDOW_RESULT = "window_result"` in `model.py` is a pin on its own
/// source text; the Rust image is the one `WindowResult` variant of the inventory below.
#[test]
fn test_project_row_result_role_window_result_extension_is_exact() {
    assert_eq!(
        ResultRole::ALL,
        [
            ResultRole::OrdinaryRowValue,
            ResultRole::GroupKey,
            ResultRole::AggregateResult,
            ResultRole::WindowResult,
        ]
    );
    let values: Vec<_> = ResultRole::ALL.iter().map(|role| role.value()).collect();
    assert_eq!(
        values,
        [
            "ordinary_row_value",
            "group_key",
            "aggregate_result",
            "window_result"
        ]
    );
    let project = project();
    let facts = Facts::of(&project);
    let base = facts.base(0);
    let refused = replace!(&*base.result_identity => &facts.stages.ast;
        role = ResultRole::AggregateResult);
    assert_py_err!(
        refused,
        ValueError,
        "^window result identity role must be WINDOW_RESULT$"
    );
}

/// tests/test_project_window_semantic_carrier.py::test_window_dependency_occurrence_role_payload_negative_matrix_fails_closed
///
/// The `TypeError` scenarios are type-enforced: `global_bool`, `global_float` and
/// `role_bool`, `role_float` (`global_ordinal`/`role_ordinal: i64`), `role_string`
/// (`role: WindowDependencyRole`), `target_object` (`target: Arc<ProjectRowDependencyNode>`) and
/// `location_object` (`location: Arc<SourceLocation>`).
#[test]
fn test_window_dependency_occurrence_role_payload_negative_matrix_fails_closed() {
    const RELATION: &str = "^RELATION_INPUT requires a relation-input target$";
    const BOUNDED: &str = "^window expression dependencies require bounded field targets$";
    let cases: &[(&str, i64, i64, Role, Kind, &str)] = &[
        (
            "global_negative",
            -1,
            0,
            Role::WindowArgument,
            Kind::UpstreamField,
            "^global_ordinal must be nonnegative$",
        ),
        (
            "role_negative",
            0,
            -1,
            Role::WindowArgument,
            Kind::UpstreamField,
            "^role_ordinal must be nonnegative$",
        ),
        (
            "relation_upstream",
            0,
            0,
            Role::RelationInput,
            Kind::UpstreamField,
            RELATION,
        ),
        (
            "relation_let",
            0,
            0,
            Role::RelationInput,
            Kind::LetBinding,
            RELATION,
        ),
        (
            "argument_relation",
            0,
            0,
            Role::WindowArgument,
            Kind::RelationInput,
            BOUNDED,
        ),
        (
            "default_relation",
            0,
            0,
            Role::WindowDefault,
            Kind::RelationInput,
            BOUNDED,
        ),
        (
            "partition_relation",
            0,
            0,
            Role::WindowPartition,
            Kind::RelationInput,
            BOUNDED,
        ),
        (
            "order_relation",
            0,
            0,
            Role::WindowOrder,
            Kind::RelationInput,
            BOUNDED,
        ),
        (
            "argument_output",
            0,
            0,
            Role::WindowArgument,
            Kind::OutputField,
            "^OUTPUT_FIELD window dependency requires GROUP_KEY or AGGREGATE_RESULT$",
        ),
    ];
    for &(scenario, global_ordinal, role_ordinal, role, kind, pattern) in cases {
        let refused = construct(occurrence_values(
            global_ordinal,
            role_ordinal,
            role,
            node(kind),
        ));
        assert!(refused.is_err(), "{scenario}");
        assert_py_err!(refused, ValueError, pattern);
    }
}

/// tests/test_project_window_semantic_carrier.py::test_window_dependency_global_and_role_local_ordering_matrix_is_exact
#[test]
fn test_window_dependency_global_and_role_local_ordering_matrix_is_exact() {
    const GLOBAL: &str = "^dependency global ordinals must be contiguous$";
    const ROLE: &str = "^dependency role ordinals must be contiguous$";
    let project = project();
    let facts = Facts::of(&project);
    let first = dependency(0, 0, Role::WindowArgument);
    let second = dependency(1, 0, Role::WindowPartition);
    // valid
    let occurrences = vec![first.clone(), second];
    let fact = facts
        .project_fact(1, occurrences.clone(), None)
        .expect("a fact");
    assert_eq!(fact.dependency_occurrences, occurrences);
    let cases: Vec<(&str, Occurrences, &str)> = vec![
        (
            "global_starts_one",
            vec![dependency(1, 0, Role::WindowArgument)],
            GLOBAL,
        ),
        (
            "global_gap",
            vec![first.clone(), dependency(2, 0, Role::WindowPartition)],
            GLOBAL,
        ),
        (
            "role_starts_one",
            vec![dependency(0, 1, Role::WindowArgument)],
            ROLE,
        ),
        (
            "role_duplicate",
            vec![first.clone(), dependency(1, 0, Role::WindowArgument)],
            ROLE,
        ),
        (
            "role_block_reverse",
            vec![
                dependency(0, 0, Role::WindowOrder),
                dependency(1, 0, Role::WindowPartition),
            ],
            "^dependency occurrences must preserve role block order$",
        ),
    ];
    for (scenario, occurrences, pattern) in cases {
        let refused = facts.project_fact(1, occurrences, None);
        assert!(refused.is_err(), "{scenario}");
        assert_py_err!(refused, ValueError, pattern);
    }
}

/// tests/test_project_window_semantic_carrier.py::test_repeated_dependency_occurrences_are_preserved_and_edges_first_deduped
#[test]
fn test_repeated_dependency_occurrences_are_preserved_and_edges_first_deduped() {
    let project = project();
    let facts = Facts::of(&project);
    for repeat_count in 1..=5 {
        let target = node(Kind::UpstreamField);
        let occurrences: Occurrences = (0..repeat_count)
            .map(|index| {
                construct(occurrence_values(
                    index,
                    index,
                    Role::WindowArgument,
                    target.clone(),
                ))
                .expect("an occurrence")
            })
            .collect();
        let edges = deduplicate_window_dependency_edges(&occurrences);
        assert_eq!(
            occurrences.len(),
            usize::try_from(repeat_count).expect("small")
        );
        let expected = WindowDependencyEdge {
            role: Role::WindowArgument,
            target,
            target_result_role: None,
        };
        expected.__post_init__().expect("an edge");
        assert_eq!(edges, [Arc::new(expected)]);
        let fact = facts.project_fact(1, occurrences, None).expect("a fact");
        assert_eq!(fact.dependency_edges, edges);
    }
}

/// tests/test_project_window_semantic_carrier.py::test_zero_argument_relation_input_readiness_and_failure_matrix_is_exact
#[test]
fn test_zero_argument_relation_input_readiness_and_failure_matrix_is_exact() {
    let project = project();
    let facts = Facts::of(&project);
    let relation = dependency(0, 0, Role::RelationInput);
    let ready = [
        vec![relation.clone()],
        vec![
            relation.clone(),
            dependency(1, 0, Role::WindowPartition),
            dependency(2, 0, Role::WindowOrder),
        ],
    ];
    for occurrences in ready {
        let fact = facts.project_fact(0, occurrences, None).expect("a fact");
        let relations = (fact.dependency_occurrences.iter())
            .filter(|item| item.role == Role::RelationInput)
            .count();
        assert_eq!(relations, 1);
    }
    let refused = [
        ("missing_relation", vec![]),
        (
            "two_relations",
            vec![relation.clone(), dependency(1, 1, Role::RelationInput)],
        ),
    ];
    for (scenario, occurrences) in refused {
        let refused = facts.project_fact(0, occurrences, None);
        assert!(refused.is_err(), "{scenario}");
        assert_py_err!(
            refused,
            ValueError,
            "^dependency-free window readiness requires one relation input$"
        );
    }
}

/// tests/test_project_window_semantic_carrier.py::test_same_select_and_nested_window_dependencies_are_nonrepresentable
#[test]
fn test_same_select_and_nested_window_dependencies_are_nonrepresentable() {
    const PATTERN: &str = "^OUTPUT_FIELD window dependency requires GROUP_KEY or AGGREGATE_RESULT$";
    for role in [
        Role::WindowArgument,
        Role::WindowDefault,
        Role::WindowPartition,
        Role::WindowOrder,
    ] {
        let occurrence = construct(occurrence_values(0, 0, role, node(Kind::OutputField)));
        assert_py_err!(occurrence, ValueError, PATTERN);
        let edge = WindowDependencyEdge {
            role,
            target: node(Kind::OutputField),
            target_result_role: None,
        };
        assert_py_err!(edge.__post_init__(), ValueError, PATTERN);
    }
}

/// tests/test_project_window_semantic_carrier.py::test_window_result_uses_existing_derived_expression_provenance
#[test]
fn test_window_result_uses_existing_derived_expression_provenance() {
    let project = project();
    let facts = Facts::of(&project);
    for argument_count in [0, 1, 3] {
        let fact = facts
            .project_fact(argument_count, single_dependency(argument_count), None)
            .expect("a fact");
        assert_eq!(fact.provenance.kind, ProvenanceKind::DerivedExpression);
        assert_eq!(
            fact.provenance.location.as_deref(),
            Some(&span_location(&fact.semantic_fact.occurrence.span))
        );
    }
    assert!(
        ProvenanceKind::ALL
            .iter()
            .all(|kind| kind.value() != "window_result")
    );
}

/// tests/test_project_window_semantic_carrier.py::test_window_result_provenance_mismatch_matrix_fails_closed
///
/// `wrong_type` (`provenance=object()`) and `wrong_symbol_type` (`symbol=object()`), both
/// `TypeError`s, are type-enforced: `WindowResultProjectFact::provenance:
/// Arc<ProjectRowFieldProvenance>` and `ProjectRowFieldProvenance::symbol:
/// Option<Arc<ProjectSymbol>>`.
#[test]
fn test_window_result_provenance_mismatch_matrix_fails_closed() {
    const LOCATION: &str = "^provenance location must match occurrence location$";
    let project = project();
    let facts = Facts::of(&project);
    // `_location()`: the occurrence's own location, as Python's `_span()` defaults are.
    let expected = span_location(&facts.base(1).semantic_fact.occurrence.span);
    let provenance = |kind, location: Option<SourceLocation>| ProjectRowFieldProvenance {
        kind,
        symbol: None,
        location: location.map(Arc::new),
        untyped_null: false,
    };
    let cases = [
        (
            "wrong_kind",
            provenance(ProvenanceKind::Aggregate, Some(expected.clone())),
            "^window result provenance must be DERIVED_EXPRESSION$",
        ),
        (
            "missing_location",
            provenance(ProvenanceKind::DerivedExpression, None),
            LOCATION,
        ),
        (
            "wrong_path",
            provenance(
                ProvenanceKind::DerivedExpression,
                Some(SourceLocation {
                    path: Some(PyStr::from("other.pietto")),
                    ..expected.clone()
                }),
            ),
            LOCATION,
        ),
        (
            "wrong_line",
            provenance(
                ProvenanceKind::DerivedExpression,
                Some(SourceLocation {
                    line: expected.line + 1,
                    end_line: expected.end_line.map(|line| line + 1),
                    ..expected.clone()
                }),
            ),
            LOCATION,
        ),
    ];
    for (scenario, provenance, pattern) in cases {
        let refused = facts.project_fact(1, single_dependency(1), Some(provenance));
        assert!(refused.is_err(), "{scenario}");
        assert_py_err!(refused, ValueError, pattern);
    }
}

/// tests/test_project_window_semantic_carrier.py::test_window_result_project_fact_is_frozen_hashable_and_repeatable
///
/// Python's two `_project_fact` calls build two fact graphs: here two parses of one project.
/// The frozen `setattr` (`FrozenInstanceError`) is type-enforced: the fact is shared as
/// `Arc<WindowResultProjectFact>`, which gives no `&mut` access.
#[test]
fn test_window_result_project_fact_is_frozen_hashable_and_repeatable() {
    let project = project();
    let (one, two) = (Facts::of(&project), Facts::of(&project));
    for argument_count in [0, 1] {
        let first = one
            .project_fact(argument_count, single_dependency(argument_count), None)
            .expect("a fact");
        let second = two
            .project_fact(argument_count, single_dependency(argument_count), None)
            .expect("a fact");
        assert_eq!(first, second);
        assert_eq!(hash_of(&first), hash_of(&second));
        assert_eq!(format!("{first:?}"), format!("{second:?}"));
    }
}

/// `_project_fact(semantic_fact=...)`: the analysis and the semantic provenance rebuilt around
/// the given semantic fact, as Python's `object.__new__` analysis holds it.
fn with_semantic_fact(
    base: &WindowResultProjectFact,
    semantic_fact: Arc<WindowExpressionSemanticFact>,
) -> WindowResultProjectFact {
    let analysis = match &base.analysis {
        WindowAnalysis::WindowExpressionAnalysis(analysis) => {
            WindowAnalysis::WindowExpressionAnalysis(Arc::new(
                pietto_semantic::semantic::window_semantics::WindowExpressionAnalysis {
                    semantic_fact: semantic_fact.clone(),
                    ..(**analysis).clone()
                },
            ))
        }
        WindowAnalysis::AggregateWindowAnalysis(_) => unreachable!("a window function"),
    };
    let semantic_provenance = Arc::new(WindowSemanticProvenance {
        analysis: analysis.clone(),
        ..(*base.semantic_provenance).clone()
    });
    WindowResultProjectFact {
        semantic_fact,
        analysis,
        semantic_provenance,
        ..base.clone()
    }
}

/// tests/test_project_window_semantic_carrier.py::test_slice7_and_slice12_construction_readiness_matrix_is_exact
#[test]
fn test_slice7_and_slice12_construction_readiness_matrix_is_exact() {
    let project = project();
    let facts = Facts::of(&project);
    let concrete = |nullability| WindowResultAvailability {
        kind: AvailabilityKind::Concrete,
        value_type: Some(Arc::new(ValueType {
            resolved_type: Arc::new(ResolvedType {
                name: "Int".to_owned(),
                kind: TypeKind::Builtin,
                definition: None,
            }),
            nullability,
            kind: ValueTypeKind::Known,
            digits: Default::default(),
        })),
        reason: None,
    };
    let reasoned = |kind, reason: &str| WindowResultAvailability {
        kind,
        value_type: None,
        reason: Some(reason.to_owned()),
    };
    let cases = [
        ("ranking_concrete", 0, concrete(Nullability::NonNull)),
        ("navigation_nullable", 1, concrete(Nullability::Nullable)),
        (
            "slice12_unknown",
            1,
            reasoned(
                AvailabilityKind::Unknown,
                "future generic binding unavailable",
            ),
        ),
        (
            "slice12_deferred",
            1,
            reasoned(
                AvailabilityKind::Deferred,
                "future nullability evaluation unavailable",
            ),
        ),
    ];
    for (scenario, argument_count, result) in cases {
        result.__post_init__().expect(scenario);
        let result = Arc::new(result);
        let base = facts.base(argument_count);
        let semantic_fact = WindowExpressionSemanticFact {
            result: result.clone(),
            ..(*base.semantic_fact).clone()
        };
        semantic_fact
            .__post_init__(&facts.stages.ast)
            .expect(scenario);
        let base = with_semantic_fact(&base, Arc::new(semantic_fact));
        let fact = facts
            .forge(&base, single_dependency(argument_count), None)
            .expect(scenario);
        assert!(
            Arc::ptr_eq(&fact.semantic_fact.result, &result),
            "{scenario}"
        );
    }
}
