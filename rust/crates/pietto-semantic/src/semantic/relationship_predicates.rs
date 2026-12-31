//! Mirror of `pietto.semantic.relationship_predicates` (`src/pietto/semantic/relationship_predicates.py`, 668 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, AuthoredJoinKind, CallExpr, ComparisonExpr, DottedNameExpr, Expr, Id, NameExpr,
    NameOrDotted, NodeId, NodeKind, RelationshipTemplate, Script, ShapeDef, Span, TypeDef,
    TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::PyStr;
use pyvalue::json::{self, DumpsOptions};

use crate::_builtin_shadows::{ShadowScope, copy_imported, imported_node};
use crate::py::{ShapeDefOrRowSchema, SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use crate::semantic::aggregates::contains_semantic_aggregate;
use crate::semantic::expressions::{infer_row_expression, written_name};
use crate::semantic::inline_functions::{_children, _rebuild, _tree_nodes, OccurrenceObserver};
use crate::semantic::model::{
    EffectiveNullability, RelationshipArgumentInfo, RelationshipCallInfo, RelationshipTemplateInfo,
    ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};

/// py: `semantic/relationship_predicates.py:39` — the adapter returns
/// existing occurrence and relation identities, with a source's declared
/// shape, a table or query's output columns, or None for a table or query row
/// whose columns are checked after typing (a single file).
pub type RowCandidate = (
    NodeId,
    SourceDefOrTableDefOrQueryDef,
    Option<ShapeDefOrRowSchema>,
);

/// py: `semantic/relationship_predicates.py:44` — it reads the AST the
/// binder is rebuilding, so it is handed that AST.
pub type RowResolver<'a> = &'a dyn Fn(&Ast, Id<NameExpr>) -> Vec<RowCandidate>;

/// py: `semantic/relationship_predicates.py:47` — check each declaration
/// against its resolved shapes, without query rows.
pub fn check_relationship_templates(
    ast: &Ast,
    templates: &[Id<RelationshipTemplate>],
    compositions: &crate::semantic::relationship_composition::Compositions,
    shape_candidates: &IndexMap<String, Vec<NodeId>>,
    type_resolutions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
) -> (Vec<Arc<RelationshipTemplateInfo>>, Vec<Arc<Diagnostic>>) {
    let mut checked = Vec::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut buckets: HashMap<&str, usize> = HashMap::new();
    for &declaration in templates {
        *buckets
            .entry(ast.get(declaration).name.as_str())
            .or_default() += 1;
    }
    for &declaration in templates {
        let node = ast.get(declaration);
        let start = diagnostics.len();
        if buckets[node.name.as_str()] > 1 {
            diagnostics.push(_diagnostic(
                ast,
                declaration.raw(),
                format!("Ambiguous relationship predicate name: {}", node.name),
            ));
        }
        let mut shapes: Vec<Id<ShapeDef>> = Vec::new();
        let mut names: HashSet<&str> = HashSet::new();
        let mut parameters: HashMap<&str, Arc<RowSchema>> = HashMap::new();
        if node.parameters.is_empty() {
            diagnostics.push(_diagnostic(
                ast,
                declaration.raw(),
                "A relationship predicate needs row parameters",
            ));
        }
        for &parameter in &node.parameters {
            let item = ast.get(parameter);
            if !names.insert(&item.name) {
                diagnostics.push(_diagnostic(
                    ast,
                    parameter.raw(),
                    format!("Duplicate relationship parameter: {}", item.name),
                ));
            }
            let candidates = shape_candidates
                .get(&item.shape_name)
                .map_or(&[][..], Vec::as_slice);
            let shape = match candidates {
                [only] => ast.cast::<ShapeDef>(*only),
                _ => None,
            };
            let Some(shape) = shape else {
                let kind = if candidates.is_empty() {
                    "Unknown"
                } else {
                    "Ambiguous"
                };
                diagnostics.push(_diagnostic(
                    ast,
                    parameter.raw(),
                    format!("{kind} relationship parameter shape: {}", item.shape_name),
                ));
                continue;
            };
            shapes.push(shape);
            parameters.insert(
                &item.name,
                parameter_row(
                    ast,
                    shape,
                    type_expansions,
                    type_nullability,
                    Some(type_resolutions),
                ),
            );
        }
        if diagnostics.len() != start {
            continue;
        }
        let declaration = match compositions.get(&declaration) {
            None => declaration,
            Some(Ok(expanded)) => *expanded,
            Some(Err(error)) => {
                diagnostics.push(error.clone());
                continue;
            }
        };
        let node = ast.get(declaration);
        let mut value_types: IndexMap<Expr, Arc<ValueType>> = IndexMap::new();
        if contains_semantic_aggregate(ast, node.body) {
            diagnostics.push(_diagnostic(
                ast,
                node.body.raw(),
                "A relationship predicate cannot aggregate rows",
            ));
        }
        for item in _tree_nodes(ast, node.body.raw()) {
            if let Some(read) = ast.cast::<DottedNameExpr>(item) {
                let parts = &ast.get(read).parts;
                let field = parameters
                    .get(parts[0].as_str())
                    .filter(|_| parts.len() == 2)
                    .and_then(|row| row.fields.get(&parts[1]));
                match field {
                    None => diagnostics.push(_diagnostic(
                        ast,
                        item,
                        format!("Unknown relationship parameter field: {}", parts.join(".")),
                    )),
                    Some(field) => {
                        value_types.insert(
                            Expr::DottedNameExpr(read),
                            Arc::new(ValueType {
                                resolved_type: field.resolved_type.clone(),
                                nullability: field.nullability,
                                kind: ValueTypeKind::Known,
                                digits: field.digits,
                            }),
                        );
                    }
                }
            } else if let Some(name) = ast.cast::<NameExpr>(item) {
                diagnostics.push(_diagnostic(
                    ast,
                    item,
                    format!(
                        "A relationship body requires a parameter field: {}",
                        ast.get(name).name
                    ),
                ));
            } else if matches!(
                ast.kind(item),
                NodeKind::RelationExistsExpr
                    | NodeKind::RelationScalarExpr
                    | NodeKind::RelationMembershipExpr
                    | NodeKind::CapturedFieldExpr
                    | NodeKind::ParameterRefExpr
                    | NodeKind::WindowExpr
                    | NodeKind::AnyExpr
            ) {
                diagnostics.push(_diagnostic(
                    ast,
                    item,
                    "A relationship predicate reads only its supplied rows",
                ));
            }
        }
        if diagnostics.len() != start {
            continue;
        }
        let empty = RowSchema {
            fields: IndexMap::new(),
            is_unknown: false,
            joined: false,
        };
        let result = infer_row_expression(
            ast,
            node.body,
            &empty,
            &mut value_types,
            &mut diagnostics,
            true,
            None,
            None,
            None,
            None,
            Some(type_expansions),
            None,
            None,
            &[],
        );
        if diagnostics.len() == start
            && (result.kind != ValueTypeKind::Known
                || result.resolved_type.kind != TypeKind::Builtin
                || result.resolved_type.name != "Bool")
        {
            diagnostics.push(_diagnostic(
                ast,
                node.body.raw(),
                "A relationship predicate body must have type Bool",
            ));
        }
        if diagnostics.len() == start {
            checked.push(Arc::new(RelationshipTemplateInfo {
                declaration,
                parameter_shapes: shapes,
            }));
        }
    }
    (checked, diagnostics)
}

/// py: `semantic/relationship_predicates.py:188` — the fields of a parameter
/// shape, each typed after alias expansion.
pub fn parameter_row(
    ast: &Ast,
    shape: Id<ShapeDef>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    type_nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
    type_resolutions: Option<&IndexMap<Id<TypeExpr>, Arc<ResolvedType>>>,
) -> Arc<RowSchema> {
    let mut fields = IndexMap::new();
    for field in ast.get(shape).fields() {
        let node = ast.get(field);
        let type_expr = node.type_expr;
        let resolved_type = type_expansions
            .get(&type_expr)
            .or_else(|| type_resolutions.and_then(|types| types.get(&type_expr)))
            .cloned()
            .unwrap_or_else(|| {
                Arc::new(ResolvedType {
                    name: ast.get(type_expr).name.clone(),
                    kind: TypeKind::Unknown,
                    definition: None,
                })
            });
        fields.insert(
            node.name.clone(),
            Arc::new(RowField {
                name: node.name.clone(),
                resolved_type,
                nullability: type_nullability
                    .get(&type_expr)
                    .copied()
                    .unwrap_or(EffectiveNullability::Unknown),
                definition: Some(field),
                elements: None,
                digits: Default::default(),
            }),
        );
    }
    Arc::new(RowSchema {
        fields,
        is_unknown: false,
        joined: false,
    })
}

/// py: `semantic/relationship_predicates.py:217` — why a table or query row
/// cannot bind a parameter: the first field, in declaration order, with no
/// output column of its name, or whose column has another type after alias
/// expansion or may be None where the field may not.
pub fn row_mismatch(
    ast: &Ast,
    fields: &Arc<RowSchema>,
    columns: &Arc<RowSchema>,
    type_expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
) -> Option<PyStr> {
    let expanded = |value: &Arc<ResolvedType>| -> Arc<ResolvedType> {
        if value.kind == TypeKind::TypeAlias
            && let Some(definition) = value.definition.and_then(|raw| ast.cast::<TypeDef>(raw))
        {
            return type_expansions
                .get(&ast.get(definition).base)
                .cloned()
                .unwrap_or_else(|| value.clone());
        }
        value.clone()
    };
    let text = |value: &ResolvedType, nullability: EffectiveNullability, origin: bool| -> PyStr {
        let mut suffix = PyStr::from(match nullability {
            EffectiveNullability::Nullable => " | None",
            EffectiveNullability::Unknown => " of unknown nullability",
            EffectiveNullability::NonNull => "",
        });
        if origin && let Some(definition) = value.definition {
            let path = match &crate::py::span(ast, definition).path {
                None => json::Value::Null,
                Some(path) => json::Value::Str((**path).clone()),
            };
            let options = DumpsOptions {
                ensure_ascii: false,
                ..DumpsOptions::default()
            };
            suffix.push_str(" from ");
            suffix.push_pystr(&json::dumps(&path, &options).expect("a str or None always dumps"));
        }
        let mut text = PyStr::from(value.name.as_str());
        text.push_pystr(&suffix);
        text
    };
    for (name, field) in &fields.fields {
        let Some(column) = columns.fields.get(name) else {
            return Some(PyStr::from(format!("no column {name}")));
        };
        let (have, want) = (
            expanded(&column.resolved_type),
            expanded(&field.resolved_type),
        );
        if have.kind == TypeKind::Unknown || want.kind == TypeKind::Unknown {
            continue;
        }
        let other_enum = have.kind == TypeKind::Enum && have.definition != want.definition;
        if have.kind != want.kind
            || have.name != want.name
            || other_enum
            || (field.nullability == EffectiveNullability::NonNull
                && column.nullability != EffectiveNullability::NonNull)
        {
            let origin = other_enum && have.name == want.name;
            let mut message = PyStr::from(format!("column {name} is "));
            message.push_pystr(&text(&have, column.nullability, origin));
            message.push_str(&format!(", field {name} is "));
            message.push_pystr(&text(&want, field.nullability, origin));
            return Some(message);
        }
    }
    None
}

/// py: `semantic/relationship_predicates.py:277`
#[derive(Debug)]
pub struct RelationshipCallFailure {
    pub call: Id<CallExpr>,
    pub expression: Id<CallExpr>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}
pyvalue::identity_eq!(RelationshipCallFailure);
impl RelationshipCallFailure {
    /// py: line 282 (the Rust types already hold the `type(..) is` checks)
    ///
    /// # Panics
    /// Python's `ValueError` when no diagnostic is an error.
    pub fn __post_init__(&self) {
        if !self
            .diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error)
        {
            panic!("ValueError: Failed relationship calls require exact calls and errors.");
        }
    }
}

/// The `RelationshipCallFailure` of `failed(start)`.
fn failure(
    failures: &mut Vec<Arc<RelationshipCallFailure>>,
    diagnostics: &[Arc<Diagnostic>],
    call: Id<CallExpr>,
    expression: Id<CallExpr>,
    start: usize,
) -> NodeId {
    let failure = RelationshipCallFailure {
        call,
        expression,
        diagnostics: diagnostics[start..].to_vec(),
    };
    failure.__post_init__();
    failures.push(Arc::new(failure));
    expression.raw()
}

pub fn unchecked_relationship(name: &str) -> String {
    format!("Relationship predicate {name} has no unambiguous checked declaration")
}

/// py: `semantic/relationship_predicates.py:295` — bind every predicate
/// call; preserve the whole expression's value syntax.
///
/// `scope` is the `_builtin_shadows` state Python keeps in context
/// variables. `occurrence_observer` sees the outer rebuild and every
/// template body copy, as Python's does. The copied nodes are numbered after
/// `last_occurrence`, the greatest of a script that imports relationships: a
/// copy of a call, as an added query of a check and a `def` hold one, is no
/// node of an imported body.
pub fn bind_relationship_expression(
    ast: &mut Ast,
    scope: &ShadowScope,
    expression: Expr,
    templates: &[Arc<RelationshipTemplateInfo>],
    declared_names: &BTreeSet<String>,
    resolve_row: RowResolver<'_>,
    imported: Option<&IndexMap<String, Arc<RelationshipTemplateInfo>>>,
    owner: &TableDefOrQueryDef,
    context: NodeId,
    scalar_names: &BTreeSet<String>,
    scalar_argument_names: &BTreeSet<String>,
    scalar_argument_available: Option<&dyn Fn(&Ast, Id<NameExpr>) -> bool>,
    occurrence_observer: Option<OccurrenceObserver<'_>>,
    first_ordinal: i64,
    last_occurrence: u32,
    type_expansions: Option<&IndexMap<Id<TypeExpr>, Arc<ResolvedType>>>,
    type_nullability: Option<&IndexMap<Id<TypeExpr>, EffectiveNullability>>,
) -> (
    Expr,
    Vec<Arc<RelationshipCallInfo>>,
    Vec<Arc<Diagnostic>>,
    Vec<Arc<RelationshipCallFailure>>,
) {
    let mut buckets: HashMap<String, Vec<Arc<RelationshipTemplateInfo>>> = HashMap::new();
    for template in templates {
        buckets
            .entry(ast.get(template.declaration).name.clone())
            .or_default()
            .push(template.clone());
    }
    for (name, template) in imported.into_iter().flatten() {
        buckets
            .entry(name.clone())
            .or_default()
            .push(template.clone());
    }
    let foreign: HashSet<*const RelationshipTemplateInfo> = imported
        .into_iter()
        .flat_map(IndexMap::values)
        .map(Arc::as_ptr)
        .collect();
    let empty_expansions = IndexMap::new();
    let empty_nullability = IndexMap::new();
    let type_expansions = type_expansions.unwrap_or(&empty_expansions);
    let type_nullability = type_nullability.unwrap_or(&empty_nullability);
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut uses: Vec<Arc<RelationshipCallInfo>> = Vec::new();
    let mut failures: Vec<Arc<RelationshipCallFailure>> = Vec::new();
    let occurrences = Cell::new(last_occurrence);
    let mut mandatory_calls: HashSet<NodeId> = HashSet::new();
    if matches!(
        ast.kind(context),
        NodeKind::JoinOnClause | NodeKind::WhereClause
    ) {
        let mut pending = vec![expression];
        while let Some(node) = pending.pop() {
            match node {
                Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                    let node = ast.get(id);
                    pending.extend([node.right, node.left]);
                }
                Expr::CallExpr(id) => {
                    mandatory_calls.insert(id.raw());
                }
                _ => {}
            }
        }
    }
    let observer = RefCell::new(occurrence_observer);
    let observe = |ast: &Ast, original: NodeId, result: NodeId| {
        if let Some(observer) = observer.borrow_mut().as_mut() {
            observer(ast, original, result);
        }
    };
    let observing = observer.borrow().is_some();

    let mut bind = |ast: &mut Ast, original: NodeId, rebuilt: NodeId| -> NodeId {
        let rebuilt = _scalar_contracts(ast, original, rebuilt);
        let Some(call) = ast.cast::<CallExpr>(rebuilt) else {
            return rebuilt;
        };
        let NameOrDotted::NameExpr(callee) = ast.get(call).callee else {
            return rebuilt;
        };
        let name = ast.get(callee).name.clone();
        let original_call = ast.cast::<CallExpr>(original).expect("a CallExpr");
        // A def body calls no relationship, also when another module
        // declares it and this one has a relationship of the called name.
        if !declared_names.contains(&name) || imported_node(scope, ast, rebuilt) {
            return rebuilt;
        }
        let candidates = buckets.get(&name).cloned().unwrap_or_default();
        let arguments = ast.get(call).arguments.clone();
        let rows: Vec<Vec<RowCandidate>> = arguments
            .iter()
            .map(|argument| match argument {
                Expr::NameExpr(id) => resolve_row(ast, *id),
                _ => Vec::new(),
            })
            .collect();
        if scalar_names.contains(&name) {
            if rows.iter().all(Vec::is_empty) {
                return rebuilt;
            }
            if arguments.iter().all(|argument| match argument {
                Expr::NameExpr(id) => match scalar_argument_available {
                    Some(available) => available(ast, *id),
                    None => scalar_argument_names.contains(&ast.get(*id).name),
                },
                _ => true,
            }) {
                let start = diagnostics.len();
                diagnostics.push(_diagnostic(
                    ast,
                    rebuilt,
                    format!("Ambiguous scalar or relationship call: {name}"),
                ));
                return failure(&mut failures, &diagnostics, original_call, call, start);
            }
        }
        if candidates.len() != 1 {
            let start = diagnostics.len();
            diagnostics.push(_diagnostic(ast, rebuilt, unchecked_relationship(&name)));
            return failure(&mut failures, &diagnostics, original_call, call, start);
        }
        let template = candidates[0].clone();
        let declaration = ast.get(template.declaration);
        let (parameters, body) = (declaration.parameters.clone(), declaration.body);
        if parameters.len() != arguments.len() {
            let start = diagnostics.len();
            diagnostics.push(_diagnostic(
                ast,
                rebuilt,
                format!(
                    "Invalid arguments for relationship {name}: expected {}, got {}",
                    parameters.len(),
                    arguments.len()
                ),
            ));
            return failure(&mut failures, &diagnostics, original_call, call, start);
        }
        // `zip(..., strict=True)`
        assert_eq!(
            template.parameter_shapes.len(),
            parameters.len(),
            "zip() arguments differ in length"
        );
        let mut bound: Vec<Arc<RelationshipArgumentInfo>> = Vec::new();
        let start = diagnostics.len();
        for (((&parameter, &shape), &argument), actuals) in parameters
            .iter()
            .zip(&template.parameter_shapes)
            .zip(&arguments)
            .zip(&rows)
        {
            let parameter_name = ast.get(parameter).name.clone();
            if actuals.len() != 1 {
                let kind = if actuals.is_empty() {
                    "Unavailable"
                } else {
                    "Ambiguous"
                };
                diagnostics.push(_diagnostic(
                    ast,
                    argument.raw(),
                    format!(
                        "{kind} row argument for relationship {name} parameter {parameter_name}"
                    ),
                ));
                continue;
            }
            let (occurrence, relation, actual_shape) = actuals[0].clone();
            if let Some(ShapeDefOrRowSchema::RowSchema(columns)) = &actual_shape {
                let fields = parameter_row(ast, shape, type_expansions, type_nullability, None);
                if let Some(mismatch) = row_mismatch(ast, &fields, columns, type_expansions) {
                    let mut message = PyStr::from(format!(
                        "Unavailable row argument for relationship {name} parameter \
                         {parameter_name}: "
                    ));
                    message.push_pystr(&mismatch);
                    diagnostics.push(_diagnostic(ast, argument.raw(), message));
                    continue;
                }
            }
            let actual_shape = match actual_shape {
                Some(ShapeDefOrRowSchema::ShapeDef(id)) => id,
                _ => shape,
            };
            if actual_shape != shape {
                diagnostics.push(_diagnostic(
                    ast,
                    argument.raw(),
                    format!(
                        "Relationship {name} parameter {parameter_name} requires declared shape {}; \
                         the actual row has a different shape identity",
                        ast.get(shape).name
                    ),
                ));
                continue;
            }
            bound.push(Arc::new(RelationshipArgumentInfo {
                parameter,
                argument,
                occurrence,
                relation,
                shape: actual_shape,
            }));
        }
        if diagnostics.len() != start {
            return failure(&mut failures, &diagnostics, original_call, call, start);
        }
        let aliases: HashMap<String, String> = bound
            .iter()
            .map(|binding| {
                let Expr::NameExpr(argument) = binding.argument else {
                    unreachable!("a bound row argument is a name")
                };
                (
                    ast.get(binding.parameter).name.clone(),
                    ast.get(argument).name.clone(),
                )
            })
            .collect();
        // An `any(...)` before a later JOIN has a binder of the compiler's.
        let written: HashMap<String, String> = (bound.iter())
            .filter_map(|binding| {
                let name = aliases.get(&ast.get(binding.parameter).name)?;
                let written = written_name(ast, binding.argument)?;
                (written != *name).then(|| (name.clone(), written))
            })
            .collect();
        let call_span = ast.get(call).span.clone();
        let foreign_template = foreign.contains(&Arc::as_ptr(&template));
        let mut substitute = |ast: &mut Ast, before: NodeId, after: NodeId| -> NodeId {
            if ast.node(after).span().is_none() {
                return after;
            }
            // Every copied body node is an explicit located occurrence.
            occurrences.set(occurrences.get() + 1);
            let span = Span {
                occurrence: occurrences.get(),
                ..call_span.clone()
            };
            let copy = copy_body(ast, scope, before, after, span, &aliases, foreign_template);
            if let Some(read) = ast.cast::<DottedNameExpr>(copy)
                && let Some(binder) = written.get(&ast.get(read).parts[0])
            {
                let mut read = ast.get(read).clone();
                read.parts[0].clone_from(binder);
                let read = ast.push(read).raw();
                ast.note_written(copy, read);
            }
            copy
        };
        let mut inner_observer = observe;
        let expanded = _rebuild(
            ast,
            body.raw(),
            &mut substitute,
            observing.then_some(&mut inner_observer as OccurrenceObserver<'_>),
        );
        let replaced = ast
            .replace_span(expanded, call_span)
            .unwrap_or_else(|error| panic!("replace() raised: {error}"));
        let expanded = _scalar_contracts(ast, expanded, replaced);
        let mut expanded = Expr::of(ast, expanded).expect("a relationship body is an Expression");
        for slot in ast
            .inlined_arguments(Expr::CallExpr(original_call))
            .to_vec()
        {
            expanded = ast.with_inlined_argument(expanded, slot);
        }
        let mandatory_equalities = if mandatory_calls.contains(&original) {
            mandatory_field_equalities(ast, expanded)
        } else {
            Vec::new()
        };
        uses.push(Arc::new(RelationshipCallInfo {
            template: template.clone(),
            call: original_call,
            owner: *owner,
            context,
            ordinal: first_ordinal + i64::try_from(uses.len()).expect("a count fits i64"),
            arguments: bound,
            expanded,
            mandatory_equalities,
        }));
        expanded.raw()
    };
    let mut outer_observer = observe;
    let rewritten = _rebuild(
        ast,
        expression.raw(),
        &mut bind,
        observing.then_some(&mut outer_observer as OccurrenceObserver<'_>),
    );
    let rewritten = Expr::of(ast, rewritten).expect("an Expression rebuilds to one");
    (rewritten, uses, diagnostics, failures)
}

/// Both role-to-role and role-to-query copies retain scalar obligations.
pub(super) fn copy_body(
    ast: &mut Ast,
    scope: &ShadowScope,
    before: NodeId,
    after: NodeId,
    span: Span,
    aliases: &HashMap<String, String>,
    foreign_template: bool,
) -> NodeId {
    copy_imported(scope, ast, before, span.clone(), foreign_template);
    let alias = ast.cast::<DottedNameExpr>(after).and_then(|read| {
        let parts = &ast.get(read).parts;
        aliases.get(&parts[0]).map(|alias| {
            std::iter::once(alias.clone())
                .chain(parts[1..].iter().cloned())
                .collect::<Vec<_>>()
        })
    });
    let result = match alias {
        Some(parts) => ast
            .push_checked(DottedNameExpr { span, parts })
            .unwrap_or_else(|error| panic!("replace() raised: {error}"))
            .raw(),
        None => ast
            .replace_span(after, span)
            .unwrap_or_else(|error| panic!("replace() raised: {error}")),
    };
    _scalar_contracts(ast, before, result)
}

/// py: `semantic/relationship_predicates.py:524` — AST replacement must
/// retain existing scalar def argument obligations.
pub fn _scalar_contracts(ast: &mut Ast, before: NodeId, after: NodeId) -> NodeId {
    let (Some(before), Some(after)) = (Expr::of(ast, before), Expr::of(ast, after)) else {
        return after;
    };
    if before == after {
        return after.raw();
    }
    let mut after = after;
    for slot in ast.inlined_arguments(before).to_vec() {
        after = ast.with_inlined_argument(after, slot);
    }
    after.raw()
}

/// py: `semantic/relationship_predicates.py:537` — positive top-level
/// equality conjuncts only; OR/NOT add no key proof.
pub fn mandatory_field_equalities(ast: &Ast, expression: Expr) -> Vec<Id<ComparisonExpr>> {
    let mut found = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            Expr::BinaryExpr(id) if ast.get(id).operator == "and" => {
                let node = ast.get(id);
                pending.extend([node.right, node.left]);
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                if node.operator == "=="
                    && let (Expr::DottedNameExpr(left), Expr::DottedNameExpr(right)) =
                        (node.left, node.right)
                    && ast.get(left).parts.len() == 2
                    && ast.get(right).parts.len() == 2
                {
                    found.push(id);
                }
            }
            _ => {}
        }
    }
    found
}

/// py: `semantic/relationship_predicates.py:559` — calls a scalar def must
/// leave for exact row binding, including bad rows (Python's `id()`s are the
/// calls' node ids).
pub fn deferred_row_calls(ast: &Ast, script: Id<Script>) -> BTreeSet<NodeId> {
    let script = ast.get(script);
    if script.relationship_templates.is_empty() {
        return BTreeSet::new();
    }
    let names: HashSet<&str> = script
        .relationship_templates
        .iter()
        .map(|&template| ast.get(template).name.as_str())
        .collect();
    let mut deferred = BTreeSet::new();
    for &template in &script.relationship_templates {
        let node = ast.get(template);
        let parameters: HashSet<_> = node
            .parameters
            .iter()
            .map(|&id| &ast.get(id).name)
            .collect();
        for site in _tree_nodes(ast, node.body.raw()) {
            if let Some(call) = ast.cast::<CallExpr>(site)
                && let NameOrDotted::NameExpr(callee) = ast.get(call).callee
                && names.contains(ast.get(callee).name.as_str())
                && ast.get(call).arguments.iter().any(|arg| {
                    matches!(arg, Expr::NameExpr(id) if parameters.contains(&ast.get(*id).name))
                })
            {
                deferred.insert(site);
            }
        }
    }
    for &definition in &script.definitions {
        let Some(definition) = TableDefOrQueryDef::of(definition) else {
            continue;
        };
        macro_rules! fields {
            (|$b:ident| $e:expr) => {
                match &definition {
                    TableDefOrQueryDef::TableDef(id) => {
                        let $b = ast.get(*id);
                        $e
                    }
                    TableDefOrQueryDef::QueryDef(id) => {
                        let $b = ast.get(*id);
                        $e
                    }
                }
            };
        }
        let (from, joins, where_clause, qualify, satisfying, select_items, let_clause) =
            fields!(|b| (
                b.from_clause,
                b.join_clauses.clone(),
                b.where_clause,
                b.qualify_clause,
                b.satisfying_clause,
                b.select_items.clone(),
                b.let_clause
            ));
        // `(name, occurrence, visible)` of the FROM input, then each JOIN's.
        let from_node = ast.get(from);
        let mut inputs: Vec<(String, NodeId, bool)> = vec![(
            from_node
                .binding_name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| from_node.source_name.clone()),
            from.raw(),
            true,
        )];
        for &join in &joins {
            let node = ast.get(join);
            inputs.push((
                node.target_binding_name.clone(),
                join.raw(),
                !matches!(node.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti),
            ));
        }
        let mut scoped: HashMap<NodeId, (Id<CallExpr>, BTreeSet<String>)> = HashMap::new();
        let mut collect = |root: NodeId, visible: BTreeSet<String>| {
            let mut pending: Vec<(NodeId, BTreeSet<String>)> = vec![(root, visible)];
            while let Some((node, readable)) = pending.pop() {
                if let Some(test) = ast.cast::<AnyExpr>(node) {
                    let test = ast.get(test);
                    let mut readable = readable;
                    readable.insert(test.binding_name.clone());
                    pending.push((test.predicate.raw(), readable));
                    continue;
                }
                if let Some(call) = ast.cast::<CallExpr>(node)
                    && let NameOrDotted::NameExpr(callee) = ast.get(call).callee
                    && names.contains(ast.get(callee).name.as_str())
                {
                    scoped.insert(node, (call, readable.clone()));
                }
                pending.extend(
                    _children(ast, node)
                        .into_iter()
                        .rev()
                        .map(|child| (child, readable.clone())),
                );
            }
        };
        // Non-row contexts, including ORDER BY scalar calls, remain scalar.
        collect(definition.raw(), BTreeSet::new());
        let tail: BTreeSet<String> = inputs
            .iter()
            .filter(|(_, _, visible)| *visible)
            .map(|(name, ..)| name.clone())
            .collect();
        let contexts = where_clause
            .map(Id::raw)
            .into_iter()
            .chain(qualify.map(Id::raw))
            .chain(satisfying.map(Id::raw))
            .chain(select_items.iter().map(|item| item.raw()));
        for context in contexts {
            collect(context, tail.clone());
        }
        for (position, &join) in joins.iter().enumerate() {
            let position = position + 1;
            if let Some(on) = ast.get(join).on_clause {
                let visible = inputs
                    .iter()
                    .enumerate()
                    .filter(|(ordinal, (_, _, visible))| {
                        *ordinal <= position && (*visible || *ordinal == position)
                    })
                    .map(|(_, (name, ..))| name.clone())
                    .collect();
                collect(on.raw(), visible);
            }
        }
        if let Some(clause) = let_clause {
            for &binding in &ast.get(clause).bindings {
                let at = &ast.get(binding).span;
                let visible = inputs
                    .iter()
                    .filter(|(_, occurrence, visible)| {
                        let span = crate::py::span(ast, *occurrence);
                        *visible && (span.line, span.column) <= (at.line, at.column)
                    })
                    .map(|(name, ..)| name.clone())
                    .collect();
                collect(binding.raw(), visible);
            }
        }
        deferred.extend(
            scoped
                .into_iter()
                .filter(|(_, (call, visible))| {
                    ast.get(*call).arguments.iter().any(|argument| {
                        matches!(argument, Expr::NameExpr(id) if visible.contains(&ast.get(*id).name))
                    })
                })
                .map(|(identity, _)| identity),
        );
    }
    deferred
}

/// py: `semantic/relationship_predicates.py:655`
pub fn _diagnostic(ast: &Ast, node: NodeId, message: impl Into<PyStr>) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, node),
        "PIE-S2604",
        Severity::Error,
        message,
        None,
    ))
}
