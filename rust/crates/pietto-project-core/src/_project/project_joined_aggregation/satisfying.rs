//! Bind and check SATISFYING references against the joined aggregation stage.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _builtin_value_type, _check_inlined_argument, _definition, _join_nullability, _let_expansions,
    _projection_output_name, _resolve, _resolved_field_dependencies, _select_items, Arc, Ast,
    BTreeSet, CallExpr, Checked, Diagnostic, Expr, HashSet, Id, IndexMap, LazyLock, NameExpr,
    NameExprOrDottedNameExpr, ProjectConcreteJoinedRowFilter, ProjectJoinedAggregateOccurrence,
    ProjectJoinedAggregationMode, ProjectJoinedNamespaceReferenceResolution,
    ProjectJoinedRowFieldSemantics, ProjectJoinedRowRetentionEffect,
    ProjectJoinedStageOutputOccurrence, ProjectSQLPredicateTruth, RowSchema, SatisfyingClause,
    Severity, TableDefOrQueryDef, ValueType, ValueTypeKind, comparison_diagnostic,
    comparison_literals, constants_follow, decimal_constant_type, encode_document, junction_way,
    query_parameter_value_type, resolved_comparison_value_type, semantic_aggregates,
    semantic_group_by, semantic_satisfying, value_error, with_way,
};

/// py: `_project/project_joined_aggregation.py:3644` (`eq=False`: identity)
///
/// One exact satisfying name resolved to one stage output occurrence.
pub struct ProjectJoinedSatisfyingOutputReference {
    pub expression: Id<NameExpr>,
    pub output: Arc<ProjectJoinedStageOutputOccurrence>,
}
pyvalue::identity_eq!(ProjectJoinedSatisfyingOutputReference);
impl ProjectJoinedSatisfyingOutputReference {
    /// py: line 3650
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if ast.get(self.expression).name != self.output.output_name {
            return Err(value_error(
                "Satisfying output reference requires exact name lookup.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3658` (`eq=False`: identity)
///
/// One approved aggregate-LET call resolved to an existing occurrence.
pub struct ProjectJoinedSatisfyingAggregateReference {
    pub expression: Id<CallExpr>,
    pub aggregate: Arc<ProjectJoinedAggregateOccurrence>,
}
pyvalue::identity_eq!(ProjectJoinedSatisfyingAggregateReference);
impl ProjectJoinedSatisfyingAggregateReference {
    /// py: line 3664
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        if semantic_aggregates::semantic_aggregate_call_name(ast, Expr::CallExpr(self.expression))
            .as_deref()
            != Some(self.aggregate.function_name.as_str())
        {
            return Err(value_error(
                "Satisfying aggregate reference requires an exact call.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3672`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedSatisfyingReference {
    ProjectJoinedSatisfyingOutputReference(Arc<ProjectJoinedSatisfyingOutputReference>),
    ProjectJoinedSatisfyingAggregateReference(Arc<ProjectJoinedSatisfyingAggregateReference>),
}

crate::project_str_enum! {
    /// py: `_project/project_joined_aggregation.py:3677`
    ProjectJoinedSatisfyingStatus {
        /// `CONCRETE`
        Concrete = "concrete",
        /// `NON_CONCRETE`
        NonConcrete = "non_concrete",
    }
}

/// py: `_project/project_joined_aggregation.py:3684`
pub static _SATISFYING_RETENTION_EFFECTS: LazyLock<Vec<Arc<ProjectJoinedRowRetentionEffect>>> =
    LazyLock::new(|| {
        [
            (ProjectSQLPredicateTruth::True, true),
            (ProjectSQLPredicateTruth::False, false),
            (ProjectSQLPredicateTruth::Unknown, false),
        ]
        .into_iter()
        .map(|(truth, retain_row)| {
            let effect = ProjectJoinedRowRetentionEffect { truth, retain_row };
            effect.__post_init__();
            Arc::new(effect)
        })
        .collect()
    });

/// `definition.satisfying_clause`.
fn _satisfying_clause(ast: &Ast, definition: &TableDefOrQueryDef) -> Option<Id<SatisfyingClause>> {
    match definition {
        TableDefOrQueryDef::TableDef(id) => ast.get(*id).satisfying_clause,
        TableDefOrQueryDef::QueryDef(id) => ast.get(*id).satisfying_clause,
    }
}

fn _semantic_relation(definition: &TableDefOrQueryDef) -> pietto_semantic::py::TableDefOrQueryDef {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => pietto_semantic::py::TableDefOrQueryDef::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => pietto_semantic::py::TableDefOrQueryDef::QueryDef(id),
    }
}

pub(super) fn _derived_relation(
    definition: &TableDefOrQueryDef,
) -> semantic_group_by::DerivedRelation {
    match *definition {
        TableDefOrQueryDef::TableDef(id) => semantic_group_by::DerivedRelation::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => semantic_group_by::DerivedRelation::QueryDef(id),
    }
}

/// Python's `==` of two expressions: frozen dataclasses compare by value, span included.
fn _same_expression(ast: &Ast, left: Expr, right: Expr) -> Checked<bool> {
    let encode = |expression: Expr| {
        encode_document(ast, Some(expression.raw()))
            .map_err(|_| value_error("Cannot compare aggregate expressions."))
    };
    Ok(left == right || encode(left)? == encode(right)?)
}

/// py: `_project/project_joined_aggregation.py:3701` (`eq=False`: identity)
///
/// Exact grouped-output predicate evidence without runtime evaluation.
pub struct ProjectJoinedSatisfyingAnalysis {
    pub input_filter: Arc<ProjectConcreteJoinedRowFilter>,
    pub mode: ProjectJoinedAggregationMode,
    pub stage_outputs: Vec<Arc<ProjectJoinedStageOutputOccurrence>>,
    pub aggregates: Vec<Arc<ProjectJoinedAggregateOccurrence>>,
    pub status: ProjectJoinedSatisfyingStatus,
    pub predicate_value_type: Arc<ValueType>,
    pub value_types: IndexMap<Expr, Arc<ValueType>>,
    pub references: Vec<ProjectJoinedSatisfyingReference>,
    /// Outputs read whose def argument does not fit: Unknown here, and their
    /// PIE-S2395 blocks the predicate.
    pub unfit_outputs: Vec<String>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub retention_effects: Vec<Arc<ProjectJoinedRowRetentionEffect>>,
}
pyvalue::identity_eq!(ProjectJoinedSatisfyingAnalysis);
impl ProjectJoinedSatisfyingAnalysis {
    /// py: line 3734
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), pyvalue::PyError> {
        let clause = _satisfying_clause(ast, &_definition(&self.input_filter)?);
        if !clause.is_some_and(|clause| {
            self.value_types
                .get(&ast.get(clause).expression)
                .is_some_and(|found| Arc::ptr_eq(found, &self.predicate_value_type))
        }) || self
            .stage_outputs
            .iter()
            .any(|output| !Arc::ptr_eq(&output.input_filter, &self.input_filter))
            || self
                .aggregates
                .iter()
                .any(|aggregate| !Arc::ptr_eq(&aggregate.input_filter, &self.input_filter))
        {
            return Err(value_error(
                "Satisfying analysis requires exact grouped-stage roots.",
            ));
        }
        if self.status == ProjectJoinedSatisfyingStatus::Concrete {
            if self.mode != ProjectJoinedAggregationMode::Grouped
                || self.predicate_value_type.kind != ValueTypeKind::Known
                || self.predicate_value_type.resolved_type.name != "Bool"
                || self
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.severity == Severity::Error)
                || !self.unfit_outputs.is_empty()
                || self.retention_effects != *_SATISFYING_RETENTION_EFFECTS
            {
                return Err(value_error(
                    "Concrete satisfying requires one known Bool result.",
                ));
            }
        } else if (self.diagnostics.is_empty()
            && self.unfit_outputs.is_empty()
            && self.predicate_value_type.kind != ValueTypeKind::Unknown)
            || !self.retention_effects.is_empty()
        {
            // A predicate of unknown type with no error of its own blocks
            // alone; the relation then fails closed with PIE-S2333.
            return Err(value_error(
                "Non-concrete satisfying requires exact blockers only.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_joined_aggregation.py:3791`
pub fn _authored_unsupported_output_names(
    ast: &Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    outputs: &[Arc<ProjectJoinedStageOutputOccurrence>],
) -> Checked<BTreeSet<String>> {
    let supported: HashSet<&str> = outputs
        .iter()
        .map(|output| output.output_name.as_str())
        .collect();
    Ok(_select_items(ast, &_definition(input_filter)?)
        .iter()
        .filter_map(|item| _projection_output_name(ast, *item))
        .filter(|name| !supported.contains(name.as_str()))
        .collect())
}

/// py: `_project/project_joined_aggregation.py:3804`
pub fn _matching_aggregate_reference(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    expression: Id<CallExpr>,
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
) -> Checked<Vec<Arc<ProjectJoinedAggregateOccurrence>>> {
    let Some(function_name) =
        semantic_aggregates::semantic_aggregate_call_name(ast, Expr::CallExpr(expression))
    else {
        return Ok(Vec::new());
    };
    let [argument] = ast.get(expression).arguments[..] else {
        return Ok(Vec::new());
    };
    let let_expansions = _let_expansions(ast, input_filter);
    if !semantic_aggregates::aggregate_argument_can_use_let_scope(
        ast,
        &function_name,
        argument,
        Some(&let_expansions),
    ) {
        return Ok(Vec::new());
    }
    let Expr::NameExpr(name) = argument else {
        return Err(value_error(
            "Approved aggregate LET reference lost its name root.",
        ));
    };
    if !matches!(
        _resolve(
            ast,
            &input_filter.namespace,
            &NameExprOrDottedNameExpr::NameExpr(name)
        ),
        ProjectJoinedNamespaceReferenceResolution::ProjectJoinedLetReferenceResolution(_)
    ) {
        return Ok(Vec::new());
    }
    let effective = semantic_aggregates::effective_semantic_aggregate_argument_expression(
        ast,
        &function_name,
        argument,
        Some(&let_expansions),
    );
    let satisfying_fields: Vec<Arc<ProjectJoinedRowFieldSemantics>> =
        _resolved_field_dependencies(ast, input_filter, &input_filter.namespace, argument, &[])?
            .into_iter()
            .map(|(_, _, _, field_semantics)| field_semantics)
            .collect();
    let mut found = Vec::new();
    for aggregate in aggregates {
        if aggregate.function_name != function_name {
            continue;
        }
        let [aggregate_argument] = ast.get(aggregate.call).arguments[..] else {
            continue;
        };
        let aggregate_effective =
            semantic_aggregates::effective_semantic_aggregate_argument_expression(
                ast,
                &function_name,
                aggregate_argument,
                Some(&let_expansions),
            );
        if _same_expression(ast, aggregate_effective, effective)?
            && aggregate.field_dependencies.len() == satisfying_fields.len()
            && aggregate
                .field_dependencies
                .iter()
                .zip(&satisfying_fields)
                .all(|(dependency, field_semantics)| {
                    Arc::ptr_eq(&dependency.field_semantics, field_semantics)
                })
        {
            found.push(aggregate.clone());
        }
    }
    Ok(found)
}

/// The read-only inputs of `_infer_satisfying_value` and `_infer_satisfying_predicate`.
pub struct _SatisfyingScope<'a> {
    pub input_filter: &'a Arc<ProjectConcreteJoinedRowFilter>,
    pub outputs: &'a [Arc<ProjectJoinedStageOutputOccurrence>],
    pub unsupported_names: &'a BTreeSet<String>,
    pub mismatched_names: &'a BTreeSet<String>,
    pub aggregates: &'a [Arc<ProjectJoinedAggregateOccurrence>],
}

/// `@checks_inlined_arguments` around one typer call: the type it records for the
/// expression is the checked one.
fn _checks_inlined_arguments(
    ast: &mut Ast,
    expression: Expr,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    infer: impl FnOnce(
        &mut Ast,
        &mut Vec<Arc<Diagnostic>>,
        &mut IndexMap<Expr, Arc<ValueType>>,
    ) -> Checked<Arc<ValueType>>,
) -> Checked<Arc<ValueType>> {
    let reported = diagnostics.len();
    let inferred = infer(ast, diagnostics, value_types)?;
    let value_type =
        _check_inlined_argument(ast, expression, inferred, diagnostics, None, Some(reported));
    value_types.insert(expression, value_type.clone());
    Ok(value_type)
}

/// py: `_project/project_joined_aggregation.py:3868` (`@checks_inlined_arguments`)
pub fn _infer_satisfying_value(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    _checks_inlined_arguments(
        ast,
        expression,
        diagnostics,
        value_types,
        |ast, diagnostics, value_types| {
            let value_type =
                _satisfying_value_body(ast, expression, scope, diagnostics, references)?;
            value_types.insert(expression, value_type.clone());
            Ok(value_type)
        },
    )
}

fn _satisfying_value_body(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    let unknown = || semantic_satisfying::_UNKNOWN_VALUE_TYPE.clone();
    Ok(match expression {
        Expr::LiteralExpr(id) => semantic_satisfying::_literal_value_type(ast, id),
        Expr::CastExpr(id) if let Some(value_type) = decimal_constant_type(ast, id) => value_type,
        Expr::ParameterRefExpr(id) => {
            let parameter = ast.get(id);
            query_parameter_value_type(
                &parameter.type_name,
                parameter.nullability,
                parameter.decimal,
            )
        }
        Expr::NameExpr(id) => {
            let name = ast.get(id).name.clone();
            let matches: Vec<&Arc<ProjectJoinedStageOutputOccurrence>> = scope
                .outputs
                .iter()
                .filter(|output| output.output_name == name)
                .collect();
            match matches[..] {
                [output] => {
                    let reference = ProjectJoinedSatisfyingOutputReference {
                        expression: id,
                        output: Arc::clone(output),
                    };
                    reference.__post_init__(ast)?;
                    references.push(
                        ProjectJoinedSatisfyingReference::ProjectJoinedSatisfyingOutputReference(
                            Arc::new(reference),
                        ),
                    );
                    output.value_type.clone()
                }
                [_, _, ..] => {
                    return Err(value_error(
                        "Concrete stage output names must remain unique.",
                    ));
                }
                // The output's def argument does not fit (PIE-S2395), so it is
                // Unknown here, as in a single file.
                [] if scope.mismatched_names.contains(&name) => unknown(),
                [] => {
                    let diagnostic = if scope.unsupported_names.contains(&name) {
                        semantic_satisfying::_unsupported_output_diagnostic(ast, id)
                    } else if scope
                        .input_filter
                        .namespace
                        .visible_fields()
                        .iter()
                        .any(|field| field.evidence.name == name)
                    {
                        semantic_satisfying::_input_field_reference_diagnostic(ast, id)
                    } else {
                        semantic_satisfying::_unknown_output_diagnostic(ast, id)
                    };
                    diagnostics.push(diagnostic);
                    unknown()
                }
            }
        }
        Expr::CallExpr(id) => {
            if !semantic_aggregates::is_semantic_aggregate_call(ast, expression) {
                diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                    ast, expression, None,
                ));
                return Ok(unknown());
            }
            let matches =
                _matching_aggregate_reference(ast, scope.input_filter, id, scope.aggregates)?;
            let [aggregate] = &matches[..] else {
                diagnostics.push(semantic_aggregates::invalid_context_diagnostic(
                    ast,
                    expression,
                    "having clause",
                ));
                return Ok(unknown());
            };
            let reference = ProjectJoinedSatisfyingAggregateReference {
                expression: id,
                aggregate: aggregate.clone(),
            };
            reference.__post_init__(ast)?;
            references.push(
                ProjectJoinedSatisfyingReference::ProjectJoinedSatisfyingAggregateReference(
                    Arc::new(reference),
                ),
            );
            // The `let:` name must fit each `def` parameter it is the
            // argument of, as wherever it is typed.
            let argument = *ast.get(id).arguments.first().ok_or_else(|| {
                value_error("Approved aggregate LET reference lost its argument.")
            })?;
            let Expr::NameExpr(argument_name) = argument else {
                return Err(value_error(
                    "Approved aggregate LET reference lost its name root.",
                ));
            };
            let argument_name = ast.get(argument_name).name.clone();
            for value in &scope.input_filter.namespace.let_values {
                if ast.get(value.occurrence.binding).name == argument_name {
                    _check_inlined_argument(
                        ast,
                        argument,
                        value.value_type.clone(),
                        diagnostics,
                        None,
                        None,
                    );
                }
            }
            aggregate.result_value_type.clone()
        }
        _ if semantic_aggregates::contains_semantic_aggregate(ast, expression) => {
            diagnostics.push(semantic_aggregates::invalid_context_diagnostic(
                ast,
                expression,
                "having clause",
            ));
            unknown()
        }
        _ => {
            diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                ast, expression, None,
            ));
            unknown()
        }
    })
}

/// py: `_project/project_joined_aggregation.py:3977` (`@checks_inlined_arguments`)
pub fn _infer_satisfying_predicate(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    _checks_inlined_arguments(
        ast,
        expression,
        diagnostics,
        value_types,
        |ast, diagnostics, value_types| {
            _satisfying_predicate_body(ast, expression, scope, diagnostics, value_types, references)
        },
    )
}

fn _satisfying_predicate_body(
    ast: &mut Ast,
    expression: Expr,
    scope: &_SatisfyingScope<'_>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    references: &mut Vec<ProjectJoinedSatisfyingReference>,
) -> Checked<Arc<ValueType>> {
    let unknown = || semantic_satisfying::_UNKNOWN_VALUE_TYPE.clone();
    let value_type = match expression {
        Expr::NameExpr(_)
        | Expr::LiteralExpr(_)
        | Expr::CastExpr(_)
        | Expr::ParameterRefExpr(_)
        | Expr::CallExpr(_) => {
            return _infer_satisfying_value(
                ast,
                expression,
                scope,
                diagnostics,
                value_types,
                references,
            );
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id).clone();
            if !semantic_satisfying::_ALLOWED_COMPARISON_OPERATORS.contains(&node.operator.as_str())
            {
                diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                    ast,
                    expression,
                    Some(&format!("comparison operator `{}`", node.operator)),
                ));
                unknown()
            } else {
                let left = _infer_satisfying_value(
                    ast,
                    node.left,
                    scope,
                    diagnostics,
                    value_types,
                    references,
                )?;
                let right = _infer_satisfying_value(
                    ast,
                    node.right,
                    scope,
                    diagnostics,
                    value_types,
                    references,
                )?;
                let mut operand_types = [left, right];
                let operands = [node.left, node.right];
                constants_follow(ast, &operands, &mut operand_types, value_types, None);
                let [left, right] = operand_types;
                if left.kind == ValueTypeKind::Unknown || right.kind == ValueTypeKind::Unknown {
                    unknown()
                } else {
                    let literals = comparison_literals(
                        ast,
                        node.left,
                        node.right,
                        &RowSchema::default(),
                        None,
                    );
                    let (value_type, expected) =
                        resolved_comparison_value_type(ast, &left, &right, None, Some(&literals));
                    if let Some(expected) = expected {
                        diagnostics.push(comparison_diagnostic(
                            ast,
                            expression,
                            expected,
                            [&left, &right],
                            &literals,
                            None,
                        ));
                    }
                    value_type
                }
            }
        }
        Expr::BinaryExpr(id) if matches!(ast.get(id).operator.as_str(), "and" | "or") => {
            let node = ast.get(id).clone();
            let left = _infer_satisfying_predicate(
                ast,
                node.left,
                scope,
                diagnostics,
                value_types,
                references,
            )?;
            let right = _infer_satisfying_predicate(
                ast,
                node.right,
                scope,
                diagnostics,
                value_types,
                references,
            )?;
            if left.kind == ValueTypeKind::Unknown || right.kind == ValueTypeKind::Unknown {
                unknown()
            } else if semantic_satisfying::_is_bool(ast, &left, None)
                && semantic_satisfying::_is_bool(ast, &right, None)
            {
                _builtin_value_type(
                    "Bool",
                    _join_nullability(&[left.nullability, right.nullability]),
                )
            } else {
                diagnostics.push(with_way(
                    semantic_satisfying::_invalid_operands_diagnostic(
                        ast,
                        expression,
                        &node.operator,
                        "Bool operands",
                    ),
                    junction_way(
                        ast,
                        &node.operator,
                        [(node.left, &left), (node.right, &right)],
                        None,
                    ),
                ));
                unknown()
            }
        }
        _ => {
            diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                ast, expression, None,
            ));
            unknown()
        }
    };
    value_types.insert(expression, value_type.clone());
    Ok(value_type)
}

/// py: `_project/project_joined_aggregation.py:4094`
pub fn _build_satisfying_analysis(
    ast: &mut Ast,
    input_filter: &Arc<ProjectConcreteJoinedRowFilter>,
    mode: ProjectJoinedAggregationMode,
    outputs: &[Arc<ProjectJoinedStageOutputOccurrence>],
    aggregates: &[Arc<ProjectJoinedAggregateOccurrence>],
    mismatched_names: &BTreeSet<String>,
) -> Checked<Option<Arc<ProjectJoinedSatisfyingAnalysis>>> {
    let definition = _definition(input_filter)?;
    let Some(clause) = _satisfying_clause(ast, &definition) else {
        return Ok(None);
    };
    let predicate = ast.get(clause).expression;
    let analysis = |ast: &Ast,
                    status,
                    predicate_value_type,
                    value_types,
                    references,
                    unfit_outputs,
                    diagnostics,
                    retention_effects| {
        let analysis = ProjectJoinedSatisfyingAnalysis {
            input_filter: input_filter.clone(),
            mode,
            stage_outputs: outputs.to_vec(),
            aggregates: aggregates.to_vec(),
            status,
            predicate_value_type,
            value_types,
            references,
            unfit_outputs,
            diagnostics,
            retention_effects,
        };
        analysis.__post_init__(ast)?;
        Ok(Some(Arc::new(analysis)))
    };
    if let Some(diagnostic) =
        semantic_satisfying::no_group_satisfying_diagnostic(ast, _semantic_relation(&definition))
    {
        let unknown = semantic_satisfying::_UNKNOWN_VALUE_TYPE.clone();
        let value_types = IndexMap::from([(predicate, unknown.clone())]);
        return analysis(
            ast,
            ProjectJoinedSatisfyingStatus::NonConcrete,
            unknown,
            value_types,
            Vec::new(),
            Vec::new(),
            vec![diagnostic],
            Vec::new(),
        );
    }

    let mut diagnostics = Vec::new();
    let mut value_types = IndexMap::new();
    let mut references = Vec::new();
    let unsupported_names = _authored_unsupported_output_names(ast, input_filter, outputs)?;
    let scope = _SatisfyingScope {
        input_filter,
        outputs,
        unsupported_names: &unsupported_names,
        mismatched_names,
        aggregates,
    };
    let value_type = _infer_satisfying_predicate(
        ast,
        predicate,
        &scope,
        &mut diagnostics,
        &mut value_types,
        &mut references,
    )?;
    if diagnostics.is_empty() {
        if let Some(bool_diagnostic) =
            semantic_satisfying::_bool_predicate_diagnostic(ast, predicate, &value_type, None)
        {
            diagnostics.push(bool_diagnostic);
        } else if value_type.kind == ValueTypeKind::Unknown {
            // As in a single file, a null literal compared or combined in the
            // predicate is PIE-S2327; any other predicate of unknown type
            // leaves the relation to its completion's PIE-S2333.
            if let Some(null_literal) = semantic_satisfying::_null_literal_leaf(ast, predicate) {
                diagnostics.push(semantic_satisfying::_unsupported_expression_diagnostic(
                    ast,
                    Expr::LiteralExpr(null_literal),
                    Some("null literal"),
                ));
            }
        }
    }
    let status = if diagnostics.is_empty()
        && value_type.kind == ValueTypeKind::Known
        && value_type.resolved_type.name == "Bool"
    {
        ProjectJoinedSatisfyingStatus::Concrete
    } else {
        ProjectJoinedSatisfyingStatus::NonConcrete
    };
    let mut unfit_outputs: Vec<String> = Vec::new();
    for expression in value_types.keys() {
        if let Expr::NameExpr(id) = expression {
            let name = &ast.get(*id).name;
            if mismatched_names.contains(name) && !unfit_outputs.contains(name) {
                unfit_outputs.push(name.clone());
            }
        }
    }
    let retention_effects = if status == ProjectJoinedSatisfyingStatus::Concrete {
        _SATISFYING_RETENTION_EFFECTS.clone()
    } else {
        Vec::new()
    };
    analysis(
        ast,
        status,
        value_type,
        value_types,
        references,
        unfit_outputs,
        diagnostics,
        retention_effects,
    )
}
