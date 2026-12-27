//! `tests/test_semantic_scalar_references.py`: scalar reference resolutions and the resolution
//! facts `analyze_project_scalar_expression` requires, over the `built` fixture
//! (`_pietto_ir_join_differential._build(PRIMARY_MAIN_SOURCE + TEXT_SOURCE)`).

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    BinaryExpr, CallExpr, ComparisonExpr, DottedNameExpr, Expr, LiteralExpr, LiteralValue,
    NameExpr, NameOrDotted, Span,
};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowResultRole, ProjectRowSchema,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_ir_construction::ProjectIRSingleRelationFragment;
use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape;
use pietto_project_core::_project::project_query_block::ProjectQueryBlockRowSource;
use pietto_project_core::_project::project_query_block::{
    ProjectQueryBlockConstructionResult, build_project_query_block_from_relation,
};
use pietto_project_core::_project::project_scalar_references::{
    ProjectConcreteScalarEnvironment, ProjectConcreteScalarTypeResult,
    ProjectNonConcreteScalarTypeResult, ProjectScalarEnvironment, ProjectScalarReferenceOccurrence,
    ProjectScalarReferenceResolution, ProjectScalarSourceField, ProjectScalarTypeNonConcreteReason,
    ProjectScalarTypeResult, analyze_project_scalar_expression, build_project_scalar_environment,
};
use pietto_project_core::_project::row_expression_type_facts::{
    project_row_field_to_semantic_value_type, project_row_schema_to_semantic_row_schema,
    scalar_field_reference_leaves,
};
use pietto_project_core::py::{
    NameExprOrDottedNameExpr,
    ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness,
};
use pietto_semantic::semantic::expressions::{Diags, TypeMap, infer_row_expression};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};

use crate::forge::{Project, Stages, py_panic};

/// `_pietto_ir_join_differential.PRIMARY_MAIN_SOURCE`.
const PRIMARY_MAIN_SOURCE: &str = include_str!("primary_main.pietto");
/// `_pietto_ir_join_differential.DISCONNECTED_SOURCE`.
const DISCONNECTED_SOURCE: &str = include_str!("z_disconnected.pietto");
/// `TEXT_SOURCE`.
const TEXT_SOURCE: &str = "\nshape LabelRow:\n    label: Text\nsource labels: LabelRow = postgres.table(\"labels\")\nquery label_query:\n    from labels\n    select:\n        label\n";

/// `_Built`.
struct Built {
    stages: Stages,
    ordinary_numeric: ProjectQueryBlockConstructionResult,
    ordinary_text: ProjectQueryBlockConstructionResult,
    joined: ProjectQueryBlockConstructionResult,
    non_concrete: ProjectQueryBlockConstructionResult,
}

/// The `built` fixture: `_build(root, PRIMARY_MAIN_SOURCE + TEXT_SOURCE, reverse_creation=False)`.
fn built(name: &str) -> Built {
    let source = format!("{PRIMARY_MAIN_SOURCE}{TEXT_SOURCE}");
    let (stages, completed) = Project::new(
        name,
        &[
            ("main.pietto", &source),
            ("z_disconnected.pietto", DISCONNECTED_SOURCE),
        ],
    )
    .completed();
    let ordinary = |relation: &str| {
        let matches: Vec<_> = (completed.completion.plan.fragments.iter())
            .filter(|fragment| match fragment {
                ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(item) => {
                    item.semantic_facts().owner.identity.declared_name == relation
                }
                _ => false,
            })
            .collect();
        assert_eq!(matches.len(), 1, "{relation}");
        let ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(item) =
            matches[0]
        else {
            unreachable!()
        };
        build_project_query_block_from_relation(
            &stages.ast,
            ProjectCompilationMode::ExplicitModules,
            &item.semantic_facts().owner,
            matches[0],
        )
    };
    let ordinary_numeric = ordinary("orders_by_customer");
    let ordinary_text = ordinary("label_query");
    let joined = joined_block(&completed, "unique_target_left");
    for block in [&ordinary_numeric, &ordinary_text, &joined] {
        assert!(matches!(
            block,
            ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(_)
        ));
    }
    // `_region(completed, "bad_relationship_join")`.
    let regions: Vec<_> = (completed.verification.root.join_regions.regions.iter())
        .filter(|region| region.ledger.owner.identity.declared_name == "bad_relationship_join")
        .collect();
    let [region] = regions[..] else {
        panic!("one non-concrete region")
    };
    let non_concrete =
        pietto_project_core::_project::project_query_block::build_project_query_block_from_join_region(
            &stages.ast,
            ProjectCompilationMode::ExplicitModules,
            &region.ledger.owner,
            &completed.verification,
            region,
        );
    assert!(matches!(
        non_concrete,
        ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(_)
    ));
    Built {
        stages,
        ordinary_numeric,
        ordinary_text,
        joined,
        non_concrete,
    }
}

/// The one joined query block of `name` (`readiness.namespaces.binding_environment
/// .scalar_environment.query_block`).
fn joined_block(
    completed: &ProjectConcreteCompletedSemanticResult,
    name: &str,
) -> ProjectQueryBlockConstructionResult {
    let effective = &completed.effective_outputs;
    let matches: Vec<_> = (effective
        .current_regions
        .iter()
        .zip(&effective.current_readiness))
    .filter(|(region, _)| region.ledger.owner.identity.declared_name == name)
    .map(|(_, readiness)| match readiness {
        Readiness::ProjectConcreteJoinedRowSemantics(readiness) => readiness
            .namespaces
            .binding_environment
            .scalar_environment
            .query_block
            .clone(),
        Readiness::ProjectNonConcreteJoinedRowSemantics(_) => panic!("not concrete: {name}"),
    })
    .collect();
    assert_eq!(matches.len(), 1, "{name}");
    ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(matches[0].clone())
}

/// `_concrete_environment(query_block)`.
fn concrete_environment(
    block: &ProjectQueryBlockConstructionResult,
) -> Arc<ProjectConcreteScalarEnvironment> {
    match build_project_scalar_environment(block) {
        ProjectScalarEnvironment::ProjectConcreteScalarEnvironment(environment) => environment,
        _ => panic!("a concrete scalar environment"),
    }
}

/// `_span(column)`.
fn span(column: u32) -> Span {
    Span {
        path: Some(Arc::new(pyvalue::PyStr::from("slice3.pietto"))),
        line: 1,
        column,
        end_line: 1,
        end_column: column + 1,
        occurrence: 0,
    }
}

fn name_expr(stages: &mut Stages, column: u32, name: &str) -> NameExprOrDottedNameExpr {
    NameExprOrDottedNameExpr::NameExpr(stages.ast.push(NameExpr {
        span: span(column),
        name: name.to_owned(),
    }))
}

fn expr(name: &NameExprOrDottedNameExpr) -> Expr {
    match name {
        NameExprOrDottedNameExpr::NameExpr(id) => Expr::from(*id),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => Expr::from(*id),
    }
}

/// `_resolution(environment, expression, *positions)`.
fn resolution(
    environment: &Arc<ProjectConcreteScalarEnvironment>,
    expression: &NameExprOrDottedNameExpr,
    positions: &[usize],
) -> Arc<ProjectScalarReferenceResolution> {
    Arc::new(ProjectScalarReferenceResolution::new(
        Arc::new(ProjectScalarReferenceOccurrence::new(
            environment.clone(),
            expression.clone(),
        )),
        positions
            .iter()
            .map(|position| environment.fields[*position].clone())
            .collect(),
    ))
}

/// tests/test_semantic_scalar_references.py::test_resolution_rejects_duplicate_reordered_and_foreign_candidates
#[test]
fn test_resolution_rejects_duplicate_reordered_and_foreign_candidates() {
    let mut built = built("scalar_refs_candidates");
    let joined = concrete_environment(&built.joined);
    let ordinary = concrete_environment(&built.ordinary_numeric);
    let expression = name_expr(&mut built.stages, 5, "id");
    let reference = Arc::new(ProjectScalarReferenceOccurrence::new(
        joined.clone(),
        expression,
    ));
    let resolution_of = |candidates: Vec<_>| {
        py_panic(|| ProjectScalarReferenceResolution::new(reference.clone(), candidates))
    };
    assert_py_err!(
        resolution_of(vec![joined.fields[0].clone(), joined.fields[0].clone()]),
        ValueError,
        "cannot repeat"
    );
    assert_py_err!(
        resolution_of(vec![joined.fields[4].clone(), joined.fields[0].clone()]),
        ValueError,
        "environment order"
    );
    assert_py_err!(
        resolution_of(vec![ordinary.fields[0].clone()]),
        ValueError,
        "exact environment"
    );
}

/// tests/test_semantic_scalar_references.py::test_missing_extra_reordered_and_foreign_resolution_facts_are_rejected
#[test]
fn test_missing_extra_reordered_and_foreign_resolution_facts_are_rejected() {
    let mut built = built("scalar_refs_facts");
    let numeric = concrete_environment(&built.ordinary_numeric);
    let text = concrete_environment(&built.ordinary_text);
    let left = name_expr(&mut built.stages, 50, "customer_id");
    let right = name_expr(&mut built.stages, 51, "order_count");
    let expression = Expr::from(built.stages.ast.push(BinaryExpr {
        span: span(52),
        left: expr(&left),
        operator: "+".to_owned(),
        right: expr(&right),
    }));
    let left_fact = resolution(&numeric, &left, &[0]);
    let right_fact = resolution(&numeric, &right, &[2]);
    let foreign_expression = name_expr(&mut built.stages, 53, "label");
    let foreign_fact = resolution(&text, &foreign_expression, &[0]);
    let ast = &built.stages.ast;
    let analyze = |expression: Expr, resolutions: Vec<Arc<ProjectScalarReferenceResolution>>| {
        py_panic(|| analyze_project_scalar_expression(ast, &numeric, expression, &resolutions))
    };
    assert_py_err!(
        analyze(expression, vec![left_fact.clone()]),
        ValueError,
        "one fact per reference"
    );
    assert_py_err!(
        analyze(expr(&left), vec![left_fact.clone(), right_fact.clone()]),
        ValueError,
        "one fact per reference"
    );
    assert_py_err!(
        analyze(expression, vec![right_fact, left_fact.clone()]),
        ValueError,
        "exact leaf order and root"
    );
    assert_py_err!(
        analyze(expression, vec![left_fact, foreign_fact]),
        ValueError,
        "exact leaf order and root"
    );
}

/// The address of a scalar field's source (Python's `is` on `source_field`).
fn source_address(field: &ProjectScalarSourceField) -> *const () {
    match field {
        ProjectScalarSourceField::ProjectIRRowField(f) => Arc::as_ptr(f).cast(),
        ProjectScalarSourceField::ProjectIRStageRowField(f) => Arc::as_ptr(f).cast(),
        ProjectScalarSourceField::ProjectIRJoinedRowField(f) => Arc::as_ptr(f).cast(),
    }
}

/// tests/test_semantic_scalar_references.py::test_ordinary_and_joined_environments_retain_exact_occurrences
#[test]
fn test_ordinary_and_joined_environments_retain_exact_occurrences() {
    let built = built("scalar_refs_occurrences");
    let ordinary = concrete_environment(&built.ordinary_numeric);
    let ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(numeric) =
        &built.ordinary_numeric
    else {
        unreachable!()
    };
    let ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(ordinary_source) =
        &numeric.row_source
    else {
        panic!("an existing relation row source")
    };
    let ProjectIRCurrentRowShape::ProjectIRRowShape(shape) = &ordinary_source.output.row_shape
    else {
        panic!("a row shape")
    };
    let source_fields = &shape.fields;
    assert!(Arc::ptr_eq(&ordinary.query_block, numeric));
    let ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(retained) =
        &ordinary.row_source
    else {
        unreachable!()
    };
    assert!(Arc::ptr_eq(retained, ordinary_source));
    assert_eq!(ordinary.fields.len(), source_fields.len());
    for (position, (item, source)) in ordinary.fields.iter().zip(source_fields).enumerate() {
        assert_eq!(
            source_address(&item.source_field),
            Arc::as_ptr(source).cast()
        );
        assert_eq!(item.position, position as i64);
        assert!(Arc::ptr_eq(&item.evidence, &source.evidence));
    }

    let joined = concrete_environment(&built.joined);
    let ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(joined_block) =
        &built.joined
    else {
        unreachable!()
    };
    let ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(joined_source) =
        &joined_block.row_source
    else {
        panic!("a current joined row source")
    };
    let ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(retained) = &joined.row_source
    else {
        unreachable!()
    };
    assert!(Arc::ptr_eq(retained, joined_source));
    assert_eq!(joined.fields.len(), joined_source.fields.len());
    for (item, source) in joined.fields.iter().zip(&joined_source.fields) {
        assert_eq!(
            source_address(&item.source_field),
            Arc::as_ptr(source).cast()
        );
    }
    let id_positions: Vec<usize> = (joined.fields.iter().enumerate())
        .filter(|(_, item)| item.evidence.name == "id")
        .map(|(position, _)| position)
        .collect();
    assert_eq!(id_positions, [0, 4]);
    let (left_id, right_id) = (&joined.fields[0], &joined.fields[4]);
    assert!(!Arc::ptr_eq(left_id, right_id));
    assert_eq!(
        left_id.value_type.nullability,
        EffectiveNullability::NonNull
    );
    assert_eq!(
        right_id.evidence.nullability,
        ProjectRowFieldNullability::NonNull
    );
    assert_eq!(
        right_id.value_type.nullability,
        EffectiveNullability::Nullable
    );
}

/// tests/test_semantic_scalar_references.py::test_non_concrete_query_block_has_no_partial_scalar_environment
#[test]
fn test_non_concrete_query_block_has_no_partial_scalar_environment() {
    let built = built("scalar_refs_non_concrete");
    let ProjectQueryBlockConstructionResult::ProjectNonConcreteQueryBlock(block) =
        &built.non_concrete
    else {
        unreachable!()
    };
    let ProjectScalarEnvironment::ProjectNonConcreteScalarEnvironment(environment) =
        build_project_scalar_environment(&built.non_concrete)
    else {
        panic!("a non-concrete scalar environment")
    };
    assert!(Arc::ptr_eq(&environment.query_block, block));
    assert!(environment.state == block.state);
    assert!(environment.fields.is_empty());
}

/// tests/test_semantic_scalar_references.py::test_reference_occurrence_and_zero_one_many_resolution_are_exact
#[test]
fn test_reference_occurrence_and_zero_one_many_resolution_are_exact() {
    let mut built = built("scalar_refs_zero_one_many");
    let environment = concrete_environment(&built.joined);
    let absent_expression = name_expr(&mut built.stages, 1, "id");
    let concrete_expression =
        NameExprOrDottedNameExpr::DottedNameExpr(built.stages.ast.push(DottedNameExpr {
            span: span(2),
            parts: vec!["left".to_owned(), "id".to_owned()],
        }));
    let ambiguous_expression = name_expr(&mut built.stages, 3, "id");
    let absent = resolution(&environment, &absent_expression, &[]);
    let concrete = resolution(&environment, &concrete_expression, &[0]);
    let ambiguous = resolution(&environment, &ambiguous_expression, &[0, 4]);

    assert_eq!(absent.status, ProjectModuleCandidateBucketStatus::Absent);
    assert!(absent.target.is_none() && absent.candidates.is_empty());
    assert_eq!(
        concrete.status,
        ProjectModuleCandidateBucketStatus::Concrete
    );
    assert_eq!(concrete.reference.expression, concrete_expression);
    assert!(Arc::ptr_eq(&concrete.reference.environment, &environment));
    assert!(Arc::ptr_eq(
        &concrete.reference.query_block,
        &environment.query_block
    ));
    assert!(Arc::ptr_eq(&concrete.candidates[0], &environment.fields[0]));
    assert!(Arc::ptr_eq(
        concrete.target.as_ref().expect("a target"),
        &environment.fields[0]
    ));
    assert_eq!(
        ambiguous.status,
        ProjectModuleCandidateBucketStatus::Ambiguous
    );
    assert_eq!(ambiguous.candidates.len(), 2);
    assert!(Arc::ptr_eq(
        &ambiguous.candidates[1],
        &environment.fields[4]
    ));
    assert!(ambiguous.target.is_none());

    let unmatched = name_expr(&mut built.stages, 4, "not_looked_up_here");
    let supplied = resolution(&environment, &unmatched, &[4]);
    assert_eq!(
        supplied.status,
        ProjectModuleCandidateBucketStatus::Concrete
    );
    assert!(Arc::ptr_eq(
        supplied.target.as_ref().expect("a target"),
        &environment.fields[4]
    ));
}

fn literal(stages: &mut Stages, column: u32, value: i64) -> Expr {
    Expr::from(stages.ast.push(LiteralExpr {
        span: span(column),
        value: LiteralValue::Int(pyvalue::PyInt::from(value)),
    }))
}

fn binary(stages: &mut Stages, column: u32, left: Expr, operator: &str, right: Expr) -> Expr {
    Expr::from(stages.ast.push(BinaryExpr {
        span: span(column),
        left,
        operator: operator.to_owned(),
        right,
    }))
}

fn comparison(stages: &mut Stages, column: u32, left: Expr, operator: &str, right: Expr) -> Expr {
    Expr::from(stages.ast.push(ComparisonExpr {
        span: span(column),
        left,
        operator: operator.to_owned(),
        right,
    }))
}

fn call(stages: &mut Stages, column: u32, callee: &str, argument: Expr) -> (Expr, Expr) {
    let NameExprOrDottedNameExpr::NameExpr(name) = name_expr(stages, column - 1, callee) else {
        unreachable!()
    };
    let expression = Expr::from(stages.ast.push(CallExpr {
        span: span(column),
        callee: NameOrDotted::NameExpr(name),
        arguments: vec![argument],
        aggregate_order_by: Vec::new(),
        by: None,
    }));
    (expression, Expr::from(name))
}

fn concrete_result(result: ProjectScalarTypeResult) -> Arc<ProjectConcreteScalarTypeResult> {
    match result {
        ProjectScalarTypeResult::ProjectConcreteScalarTypeResult(result) => result,
        ProjectScalarTypeResult::ProjectNonConcreteScalarTypeResult(result) => {
            panic!("not concrete: {:?}", result.diagnostics)
        }
    }
}

fn non_concrete_result(result: ProjectScalarTypeResult) -> Arc<ProjectNonConcreteScalarTypeResult> {
    match result {
        ProjectScalarTypeResult::ProjectNonConcreteScalarTypeResult(result) => result,
        ProjectScalarTypeResult::ProjectConcreteScalarTypeResult(_) => panic!("concrete"),
    }
}

/// tests/test_semantic_scalar_references.py::test_direct_nested_boolean_and_builtin_call_reuse_existing_kernel
#[test]
fn test_direct_nested_boolean_and_builtin_call_reuse_existing_kernel() {
    let mut built = built("scalar_refs_kernel");
    let numeric = concrete_environment(&built.ordinary_numeric);
    let text = concrete_environment(&built.ordinary_text);
    let stages = &mut built.stages;

    let direct_leaf = name_expr(stages, 10, "candidate_discovery_is_later");
    let direct = concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &numeric,
        expr(&direct_leaf),
        &[resolution(&numeric, &direct_leaf, &[0])],
    ));
    assert!(Arc::ptr_eq(
        &direct.value_type,
        &numeric.fields[0].value_type
    ));
    assert!(Arc::ptr_eq(
        &direct.value_types[&expr(&direct_leaf)],
        &numeric.fields[0].value_type
    ));

    let left = name_expr(stages, 11, "customer_id");
    let right = name_expr(stages, 12, "order_count");
    let one = literal(stages, 15, 1);
    let inner = binary(stages, 14, expr(&right), "+", one);
    let nested = binary(stages, 13, expr(&left), "+", inner);
    let nested_result = concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &numeric,
        nested,
        &[
            resolution(&numeric, &left, &[0]),
            resolution(&numeric, &right, &[2]),
        ],
    ));
    assert_eq!(nested_result.value_type.resolved_type.name, "Int");
    assert_eq!(
        nested_result.value_type.nullability,
        EffectiveNullability::NonNull
    );

    let first = name_expr(stages, 16, "customer_id");
    let second = name_expr(stages, 17, "order_count");
    let zero = literal(stages, 20, 0);
    let first_positive = comparison(stages, 19, expr(&first), ">", zero);
    let zero = literal(stages, 22, 0);
    let second_positive = comparison(stages, 21, expr(&second), ">", zero);
    let predicate = binary(stages, 18, first_positive, "and", second_positive);
    let predicate_result = concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &numeric,
        predicate,
        &[
            resolution(&numeric, &first, &[0]),
            resolution(&numeric, &second, &[2]),
        ],
    ));
    assert_eq!(predicate_result.value_type.resolved_type.name, "Bool");

    let argument = name_expr(stages, 23, "label");
    let (call_expression, callee) = call(stages, 25, "len", expr(&argument));
    assert_eq!(
        scalar_field_reference_leaves(&stages.ast, call_expression),
        std::slice::from_ref(&argument)
    );
    let call_result = concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &text,
        call_expression,
        &[resolution(&text, &argument, &[0])],
    ));
    assert_eq!(call_result.value_type.resolved_type.name, "Int");
    assert!(!call_result.value_types.contains_key(&callee));
}

/// tests/test_semantic_scalar_references.py::test_duplicate_joined_spellings_keep_distinct_occurrence_nullability
#[test]
fn test_duplicate_joined_spellings_keep_distinct_occurrence_nullability() {
    let mut built = built("scalar_refs_duplicate_spellings");
    let environment = concrete_environment(&built.joined);
    let left = name_expr(&mut built.stages, 30, "id");
    let right = name_expr(&mut built.stages, 31, "id");
    let expression = comparison(&mut built.stages, 32, expr(&left), "==", expr(&right));
    let result = concrete_result(analyze_project_scalar_expression(
        &built.stages.ast,
        &environment,
        expression,
        &[
            resolution(&environment, &left, &[0]),
            resolution(&environment, &right, &[4]),
        ],
    ));
    let (left_type, right_type) = (
        &result.value_types[&expr(&left)],
        &result.value_types[&expr(&right)],
    );
    assert!(Arc::ptr_eq(left_type, &environment.fields[0].value_type));
    assert!(Arc::ptr_eq(right_type, &environment.fields[4].value_type));
    assert_eq!(left_type.nullability, EffectiveNullability::NonNull);
    assert_eq!(right_type.nullability, EffectiveNullability::Nullable);
    assert_eq!(result.value_type.resolved_type.name, "Bool");
}

/// tests/test_semantic_scalar_references.py::test_resolution_blockers_and_kernel_diagnostics_publish_no_partial_type
///
/// Type-enforced: `value_type is None` (`ProjectNonConcreteScalarTypeResult.value_type: ()`).
#[test]
fn test_resolution_blockers_and_kernel_diagnostics_publish_no_partial_type() {
    let mut built = built("scalar_refs_blockers");
    let environment = concrete_environment(&built.ordinary_text);
    let stages = &mut built.stages;
    let text_leaf = name_expr(stages, 40, "label");

    let absent = resolution(&environment, &text_leaf, &[]);
    let absent_result = non_concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &environment,
        expr(&text_leaf),
        std::slice::from_ref(&absent),
    ));
    assert_eq!(
        absent_result.reason,
        ProjectScalarTypeNonConcreteReason::ReferenceResolutionNonConcrete
    );
    assert_eq!(absent_result.blocking_resolutions.len(), 1);
    assert!(Arc::ptr_eq(&absent_result.blocking_resolutions[0], &absent));
    assert!(absent_result.kernel_value_type.is_none());

    let one = literal(stages, 42, 1);
    let invalid = binary(stages, 41, expr(&text_leaf), "+", one);
    let invalid_result = non_concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &environment,
        invalid,
        &[resolution(&environment, &text_leaf, &[0])],
    ));
    assert_eq!(
        invalid_result.reason,
        ProjectScalarTypeNonConcreteReason::TypeKernelNonConcrete
    );
    let codes: Vec<&str> = invalid_result
        .diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, ["PIE-S2105"]);

    let argument = name_expr(stages, 43, "label");
    let (unknown_call, _) = call(stages, 44, "not_a_builtin", expr(&argument));
    let unknown_result = non_concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &environment,
        unknown_call,
        &[resolution(&environment, &argument, &[0])],
    ));
    let codes: Vec<&str> = unknown_result
        .diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, ["PIE-S2103"]);

    let aggregate_argument = name_expr(stages, 46, "label");
    let (aggregate, _) = call(stages, 47, "sum", expr(&aggregate_argument));
    non_concrete_result(analyze_project_scalar_expression(
        &stages.ast,
        &environment,
        aggregate,
        &[resolution(&environment, &aggregate_argument, &[0])],
    ));
}

/// `ProjectRowField(name=name, resolved_type=ProjectResolvedType(name=type_name, kind=kind),
/// nullability=NON_NULL)`.
fn row_field(name: &str, type_name: &str, kind: ProjectResolvedTypeKind) -> Arc<ProjectRowField> {
    Arc::new(ProjectRowField {
        name: name.to_owned(),
        resolved_type: Arc::new(ProjectResolvedType {
            name: type_name.to_owned(),
            kind,
            symbol: None,
            nested: None,
            digits: Default::default(),
        }),
        nullability: ProjectRowFieldNullability::NonNull,
        field_def: None,
        provenance: None,
        result_role: ProjectRowResultRole::OrdinaryRowValue,
    })
}

/// tests/test_semantic_scalar_references.py::test_project_field_adapter_reuses_existing_type_and_nullability_semantics
#[test]
fn test_project_field_adapter_reuses_existing_type_and_nullability_semantics() {
    for (project, semantic) in [
        (
            ProjectRowFieldNullability::NonNull,
            EffectiveNullability::NonNull,
        ),
        (
            ProjectRowFieldNullability::Nullable,
            EffectiveNullability::Nullable,
        ),
        (
            ProjectRowFieldNullability::Unknown,
            EffectiveNullability::Unknown,
        ),
    ] {
        let field = row_field("value", "Int", ProjectResolvedTypeKind::Builtin);
        let value_type = project_row_field_to_semantic_value_type(&field, project, false);
        assert_eq!(value_type.resolved_type.name, "Int");
        assert_eq!(value_type.resolved_type.kind, TypeKind::Builtin);
        assert_eq!(value_type.nullability, semantic);
        assert_eq!(value_type.kind, ValueTypeKind::Known);
    }
}

/// `infer_row_expression(expression, schema, value_types, diagnostics, report_unknown_name=True)`.
fn infer(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: Expr,
    schema: &Arc<ProjectRowSchema>,
) -> (
    Arc<pietto_semantic::semantic::model::ValueType>,
    TypeMap,
    Diags,
) {
    let (mut value_types, mut diagnostics) = (TypeMap::default(), Diags::new());
    let value_type = infer_row_expression(
        ast,
        expression,
        &project_row_schema_to_semantic_row_schema(schema, false),
        &mut value_types,
        &mut diagnostics,
        true,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        &[],
    );
    (value_type, value_types, diagnostics)
}

/// tests/test_semantic_scalar_references.py::test_unknown_project_field_adapter_matches_existing_kernel_result
#[test]
fn test_unknown_project_field_adapter_matches_existing_kernel_result() {
    let field = row_field("custom", "CustomType", ProjectResolvedTypeKind::TypeAlias);
    let adapted = project_row_field_to_semantic_value_type(
        &field,
        ProjectRowFieldNullability::Nullable,
        false,
    );
    let mut stages = Project::new("scalar_refs_unknown_adapter", &[]).parse();
    let expression = name_expr(&mut stages, 60, "custom");
    let schema = Arc::new(ProjectRowSchema {
        fields: [("custom".to_owned(), field)].into_iter().collect(),
        is_unknown: false,
    });
    let (expected, _, diagnostics) = infer(&stages.ast, expr(&expression), &schema);
    assert_eq!(*adapted, *expected);
    assert_eq!(adapted.kind, ValueTypeKind::Unknown);
    assert_eq!(adapted.resolved_type.name, "<unknown>");
    assert_eq!(adapted.nullability, EffectiveNullability::Unknown);
    assert!(diagnostics.is_empty());
}

/// tests/test_semantic_scalar_references.py::test_slice3_adapter_matches_ordinary_row_schema_kernel
#[test]
fn test_slice3_adapter_matches_ordinary_row_schema_kernel() {
    let mut built = built("scalar_refs_adapter_kernel");
    let environment = concrete_environment(&built.ordinary_numeric);
    let ProjectQueryBlockConstructionResult::ProjectConcreteQueryBlock(numeric) =
        &built.ordinary_numeric
    else {
        unreachable!()
    };
    let ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(row_source) =
        &numeric.row_source
    else {
        panic!("an existing relation row source")
    };
    let schema = (row_source.semantic_facts.state.schema.clone()).expect("a schema");
    let left = name_expr(&mut built.stages, 70, "customer_id");
    let right = name_expr(&mut built.stages, 71, "order_count");
    let expression = binary(&mut built.stages, 72, expr(&left), "+", expr(&right));
    let adapted = concrete_result(analyze_project_scalar_expression(
        &built.stages.ast,
        &environment,
        expression,
        &[
            resolution(&environment, &left, &[0]),
            resolution(&environment, &right, &[2]),
        ],
    ));
    let (direct, direct_types, direct_diagnostics) = infer(&built.stages.ast, expression, &schema);
    assert_eq!(*adapted.value_type, *direct);
    assert_eq!(adapted.diagnostics, direct_diagnostics);
    assert_eq!(adapted.value_types.len(), direct_types.len());
    for ((key, value), (direct_key, direct_value)) in adapted.value_types.iter().zip(&direct_types)
    {
        assert_eq!(key, direct_key);
        assert_eq!(**value, **direct_value);
    }
}

/// tests/test_semantic_scalar_references.py::test_slice3_scope_dependency_and_contract_are_exact
///
/// The Python test reads the module's source facts: the same checks on the Rust module's source
/// (`__all__ == ()` is type-enforced: the crate's visibility). The importer list is the Rust
/// modules that mirror the Python ones; a type path stands where Python types a field `object`.
#[test]
fn test_slice3_scope_dependency_and_contract_are_exact() {
    let source = include_str!("../../src/_project/project_scalar_references.rs");
    assert!(source.contains("infer_row_expression"));
    assert!(source.contains("project_row_field_to_semantic_value_type"));
    assert!(source.contains("scalar_field_reference_leaves"));
    assert!(!source.contains("HashMap<String") && !source.contains("IndexMap<String"));
    let folded = source.to_lowercase();
    for forbidden in [
        "resolve_name",
        "lookup_name",
        "qualifier_map",
        "visible_name",
        "alias_map",
        "binding_table",
        "effective_output",
        "projectsemanticresult",
        "qualify",
        "serializer",
        "registry",
        "cache",
        "executor",
    ] {
        assert!(!folded.contains(forbidden), "{forbidden}");
    }
    for importer in [
        include_str!("../../src/_project/project_query_block.rs"),
        include_str!("../../src/_project/project_ir_properties.rs"),
        include_str!("../../src/_project/module_semantic_fact_preservation.rs"),
        include_str!("../../../pietto-semantic/src/semantic/expressions.rs"),
        include_str!("../../../pietto-semantic/src/semantic/aggregates.rs"),
        include_str!("../../../pietto-semantic/src/semantic/model.rs"),
    ] {
        // Only a type may be named (`module_semantic_fact_preservation`'s
        // `ProjectNestedCarryReference`, a Python `object` field): no `use` and no function call.
        assert!(!importer.contains("use crate::_project::project_scalar_references"));
        for (at, _) in importer.match_indices("project_scalar_references::") {
            let next = importer[at + "project_scalar_references::".len()..]
                .chars()
                .next();
            assert!(
                next.is_some_and(char::is_uppercase),
                "{}",
                &importer[at..at + 60]
            );
        }
    }
    let adapter = include_str!("../../src/_project/row_expression_type_facts.rs");
    assert!(adapter.contains("pub fn project_row_field_to_semantic_value_type("));
    assert!(adapter.contains("infer_row_expression"));
}
