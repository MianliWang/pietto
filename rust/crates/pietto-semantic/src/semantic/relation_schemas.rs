//! Mirror of `pietto.semantic.relation_schemas` (`src/pietto/semantic/relation_schemas.py`, 820 lines; Pietto 191f0eed).
//!
//! Minimal row schema propagation for table and query definitions. Python's
//! frozen-dataclass sets and dicts keyed by nodes are keyed here by node
//! identity ([`Id`]), which their structural equality implies for parsed nodes.
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, DottedNameExpr, Expr, Id, JoinClause, NameExpr, Script, SelectItem, TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::semantic::type_aliases::{DepthExceeded, caller_frames};

use crate::semantic::model::{
    CheckMode, EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType,
    ValueTypeKind,
};

/// py: `semantic/relation_schemas.py:74` (`SourceDef | TableDef | QueryDef`)
pub type RelationDefinition = crate::py::SourceDefOrTableDefOrQueryDef;

/// py: `semantic/relation_schemas.py:75` (`TableDef | QueryDef`)
pub type DerivedRelation = crate::py::TableDefOrQueryDef;

/// py: `semantic/relation_schemas.py:76` — `builder(definition, schema_of)`, which reads the
/// arena (the analyzer's closure over its JOIN structures).
pub type JoinedInputBuilder<'a> = dyn Fn(
        &Ast,
        &DerivedRelation,
        &dyn Fn(&RelationDefinition) -> Arc<RowSchema>,
    ) -> Option<Arc<RowSchema>>
    + 'a;

type ValueTypes = IndexMap<Expr, Arc<ValueType>>;
type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;
type LetExpressions = IndexMap<String, Expr>;
type Reported = BTreeSet<Arc<Diagnostic>>;
type ReservedNames = IndexMap<DerivedRelation, BTreeSet<String>>;

/// py: `semantic/relation_schemas.py:80`
pub static _UNKNOWN_RESOLVED_TYPE: LazyLock<Arc<ResolvedType>> = LazyLock::new(|| {
    Arc::new(ResolvedType {
        name: "<unknown>".to_owned(),
        kind: TypeKind::Unknown,
        definition: None,
    })
});

/// `definition.join_clauses`.
fn join_clauses(ast: &Ast, definition: DerivedRelation) -> &[Id<JoinClause>] {
    match definition {
        DerivedRelation::TableDef(id) => &ast.get(id).join_clauses,
        DerivedRelation::QueryDef(id) => &ast.get(id).join_clauses,
    }
}

/// `definition.from_clause`.
fn from_clause(ast: &Ast, definition: DerivedRelation) -> Id<pietto_ast::ast_nodes::FromClause> {
    match definition {
        DerivedRelation::TableDef(id) => ast.get(id).from_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).from_clause,
    }
}

/// `definition.select_items`.
fn select_items(ast: &Ast, definition: DerivedRelation) -> Vec<Id<SelectItem>> {
    match definition {
        DerivedRelation::TableDef(id) => ast.get(id).select_items.clone(),
        DerivedRelation::QueryDef(id) => ast.get(id).select_items.clone(),
    }
}

/// `definition.group_by_clause is not None`.
fn grouped(ast: &Ast, definition: DerivedRelation) -> bool {
    match definition {
        DerivedRelation::TableDef(id) => ast.get(id).group_by_clause.is_some(),
        DerivedRelation::QueryDef(id) => ast.get(id).group_by_clause.is_some(),
    }
}

fn has_unsupported_join(ast: &Ast, definition: DerivedRelation) -> bool {
    use crate::_flat_relational_admission::unsupported_join;
    join_clauses(ast, definition)
        .iter()
        .any(|clause| unsupported_join(ast, *clause))
}

/// The Python frames `propagate_relation_schemas`' nested `infer` may hold with `check`'s
/// caller, measured on CPython 3.13.13 `check` of a file (`tools/aliasbound/lsp_threshold.py`):
/// a relation read through `from` holds 2 (`infer`, `schema_of`), so a chain of 492 accepts and
/// 493 raises RecursionError; one read through a JOIN 6 (`infer`, `build_joined_input`,
/// `join_input_row`, `_input_schemas`, its generator, `schema_of`): 164 accepts, 165 raises.
pub const MAX_RELATION_SCHEMA_FRAMES: usize = 984;

/// The state `propagate_relation_schemas`' nested `infer` shares (cells: the
/// JOIN input builder calls back into `schema_of`).
struct Propagation<'a> {
    ast: &'a Ast,
    mode: CheckMode,
    from_resolutions: &'a IndexMap<Id<pietto_ast::ast_nodes::FromClause>, RelationDefinition>,
    source_row_schemas: &'a IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    cyclic_relations: &'a BTreeSet<DerivedRelation>,
    expression_value_types: Option<&'a ValueTypes>,
    relation_let_expressions: Option<&'a IndexMap<DerivedRelation, LetExpressions>>,
    type_expansions: Option<&'a TypeExpansions>,
    reported_errors: Option<&'a Reported>,
    joined_input_builder: Option<&'a JoinedInputBuilder<'a>>,
    reserved_let_names: Option<&'a ReservedNames>,
    schemas: RefCell<IndexMap<DerivedRelation, Arc<RowSchema>>>,
    diagnostics: RefCell<Vec<Arc<Diagnostic>>>,
    visiting: RefCell<HashSet<DerivedRelation>>,
    /// The frames the `infer` calls in progress hold, and their most.
    frames: Cell<usize>,
    limit: usize,
    /// An `infer` passed `limit`: Python's RecursionError.
    too_deep: Cell<bool>,
}

impl Propagation<'_> {
    fn project(
        &self,
        definition: DerivedRelation,
        input_schema: &Arc<RowSchema>,
    ) -> Arc<RowSchema> {
        let (schema, relation_diagnostics) = _project_schema(
            self.ast,
            &definition,
            input_schema,
            self.mode,
            self.expression_value_types,
            self.relation_let_expressions,
            self.type_expansions,
            self.reported_errors,
            self.reserved_let_names,
            false,
        );
        self.schemas.borrow_mut().insert(definition, schema.clone());
        self.diagnostics.borrow_mut().extend(relation_diagnostics);
        schema
    }

    fn unknown(&self, definition: DerivedRelation) -> Arc<RowSchema> {
        let schema = _unknown_schema();
        self.schemas.borrow_mut().insert(definition, schema.clone());
        schema
    }

    fn infer(&self, definition: DerivedRelation) -> Arc<RowSchema> {
        if self.too_deep.get() || self.frames.get() + 2 > self.limit {
            self.too_deep.set(true);
            return _unknown_schema();
        }
        if let Some(schema) = self.schemas.borrow().get(&definition) {
            return schema.clone();
        }
        let joined =
            self.joined_input_builder.is_some() && !join_clauses(self.ast, definition).is_empty();
        if !joined && has_unsupported_join(self.ast, definition) {
            return self.unknown(definition);
        }
        if self.cyclic_relations.contains(&definition) {
            if joined {
                return self.unknown(definition);
            }
            return self.project(definition, &_unknown_schema());
        }
        if self.visiting.borrow().contains(&definition) {
            return _unknown_schema();
        }
        self.visiting.borrow_mut().insert(definition);
        let cost = if joined { 6 } else { 2 };
        self.frames.set(self.frames.get() + cost);
        let input_schema = match self.joined_input_builder {
            Some(builder) if joined => {
                let schema_of = |relation: &RelationDefinition| self.schema_of(relation);
                match builder(self.ast, &definition, &schema_of) {
                    Some(schema) => schema,
                    None => {
                        self.frames.set(self.frames.get() - cost);
                        self.visiting.borrow_mut().remove(&definition);
                        return self.unknown(definition);
                    }
                }
            }
            _ => match self
                .from_resolutions
                .get(&from_clause(self.ast, definition))
            {
                None => _unknown_schema(),
                Some(target) => self.schema_of(target),
            },
        };
        self.frames.set(self.frames.get() - cost);
        let (schema, relation_diagnostics) = _project_schema(
            self.ast,
            &definition,
            &input_schema,
            self.mode,
            self.expression_value_types,
            self.relation_let_expressions,
            self.type_expansions,
            self.reported_errors,
            self.reserved_let_names,
            false,
        );
        self.visiting.borrow_mut().remove(&definition);
        self.schemas.borrow_mut().insert(definition, schema.clone());
        self.diagnostics.borrow_mut().extend(relation_diagnostics);
        schema
    }

    fn schema_of(&self, definition: &RelationDefinition) -> Arc<RowSchema> {
        match definition {
            RelationDefinition::SourceDef(id) => self.source_row_schemas[id].clone(),
            RelationDefinition::TableDef(id) => self.infer(DerivedRelation::TableDef(*id)),
            RelationDefinition::QueryDef(id) => self.infer(DerivedRelation::QueryDef(*id)),
        }
    }
}

/// py: `semantic/relation_schemas.py:83` — propagate stable projection
/// names through table and query relations.
///
/// # Errors
/// [`DepthExceeded`] where Python raises RecursionError ([`MAX_RELATION_SCHEMA_FRAMES`]).
///
/// # Panics
/// `KeyError` when a source has no row schema, as Python raises.
pub fn propagate_relation_schemas(
    ast: &Ast,
    script: Id<Script>,
    mode: CheckMode,
    from_resolutions: &IndexMap<Id<pietto_ast::ast_nodes::FromClause>, RelationDefinition>,
    source_row_schemas: &IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
    cyclic_relations: &BTreeSet<DerivedRelation>,
    expression_value_types: Option<&ValueTypes>,
    relation_let_expressions: Option<&IndexMap<DerivedRelation, LetExpressions>>,
    type_expansions: Option<&TypeExpansions>,
    reported_errors: Option<&Reported>,
    joined_input_builder: Option<&JoinedInputBuilder>,
    reserved_let_names: Option<&ReservedNames>,
) -> Result<
    (
        IndexMap<DerivedRelation, Arc<RowSchema>>,
        Vec<Arc<Diagnostic>>,
    ),
    DepthExceeded,
> {
    let propagation = Propagation {
        ast,
        mode,
        from_resolutions,
        source_row_schemas,
        cyclic_relations,
        expression_value_types,
        relation_let_expressions,
        type_expansions,
        reported_errors,
        joined_input_builder,
        reserved_let_names,
        schemas: RefCell::new(IndexMap::new()),
        diagnostics: RefCell::new(Vec::new()),
        visiting: RefCell::new(HashSet::new()),
        frames: Cell::new(0),
        limit: MAX_RELATION_SCHEMA_FRAMES.saturating_sub(caller_frames()),
        too_deep: Cell::new(false),
    };
    for definition in &ast.get(script).definitions {
        if let Some(definition) = DerivedRelation::of(*definition) {
            propagation.infer(definition);
        }
    }
    if propagation.too_deep.get() {
        return Err(DepthExceeded);
    }
    Ok((
        propagation.schemas.into_inner(),
        propagation.diagnostics.into_inner(),
    ))
}

/// py: `semantic/relation_schemas.py:171` — whether propagation projects a
/// relation from its input's schema.
///
/// As in `propagate_relation_schemas`, a relation on a cycle reads an
/// Unknown input instead, and one with an unsupported join is Unknown itself.
pub fn reads_relation_input(
    ast: &Ast,
    definition: &DerivedRelation,
    cyclic_relations: &BTreeSet<DerivedRelation>,
    joined_input_builder: Option<&JoinedInputBuilder>,
) -> bool {
    if cyclic_relations.contains(definition) {
        return false;
    }
    if let Some(builder) = joined_input_builder
        && !join_clauses(ast, *definition).is_empty()
    {
        return builder(ast, definition, &|_| _unknown_schema()).is_some();
    }
    !has_unsupported_join(ast, *definition)
}

/// py: `semantic/relation_schemas.py:190` — project one relation's schema
/// from the schema it reads, as propagation does.
pub fn project_relation_schema(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    mode: CheckMode,
    expression_value_types: &ValueTypes,
    type_expansions: &TypeExpansions,
    joined_input_builder: Option<&JoinedInputBuilder>,
    reserved_let_names: Option<&ReservedNames>,
) -> Arc<RowSchema> {
    if !reads_relation_input(ast, definition, &BTreeSet::new(), joined_input_builder) {
        return _unknown_schema();
    }
    _project_schema(
        ast,
        definition,
        input_schema,
        mode,
        Some(expression_value_types),
        None,
        Some(type_expansions),
        None,
        reserved_let_names,
        false,
    )
    .0
}

/// py: `semantic/relation_schemas.py:217` — build ordered output fields from
/// stable projection names.
pub fn _project_schema(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    mode: CheckMode,
    expression_value_types: Option<&ValueTypes>,
    relation_let_expressions: Option<&IndexMap<DerivedRelation, LetExpressions>>,
    type_expansions: Option<&TypeExpansions>,
    reported_errors: Option<&Reported>,
    reserved_let_names: Option<&ReservedNames>,
    order_output_ports: bool,
) -> (Arc<RowSchema>, Vec<Arc<Diagnostic>>) {
    use crate::semantic::aggregates::contains_semantic_aggregate;
    use crate::semantic::expressions::rejected_let_names;
    use crate::semantic::group_by::{passes_unfit_field, project_grouped_schema};
    use crate::semantic::row_lookup::has_bare_field;

    let let_expansions = _let_expansions_for_definition(
        ast,
        definition,
        input_schema,
        relation_let_expressions,
        reserved_let_names.and_then(|names| names.get(definition)),
    );
    let let_names: BTreeSet<&String> = let_expansions.iter().flat_map(IndexMap::keys).collect();
    let rejected_lets = rejected_let_names(ast, *definition, let_expansions.as_ref());
    if grouped(ast, *definition) {
        return project_grouped_schema(
            ast,
            definition,
            input_schema,
            expression_value_types,
            let_expansions.as_ref(),
            &rejected_lets,
            type_expansions,
            false,
            reported_errors,
            order_output_ports,
        );
    }

    let mut fields: IndexMap<String, Arc<RowField>> = IndexMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut named_items: Vec<(Id<SelectItem>, String)> = Vec::new();
    let (aggregate_diagnostics, invalid_aggregate_items) = _aggregate_projection_diagnostics(
        ast,
        definition,
        input_schema,
        expression_value_types,
        let_expansions.as_ref(),
        type_expansions,
        reported_errors,
    );
    diagnostics.extend(aggregate_diagnostics);

    for item in select_items(ast, *definition) {
        let Some(output_name) = _projection_output_name(ast, item) else {
            if !contains_semantic_aggregate(ast, ast.get(item).expression)
                && let Some(diagnostic) = _unnamed_projection_diagnostic(ast, item, mode)
            {
                diagnostics.push(diagnostic);
            }
            continue;
        };
        if seen_names.contains(&output_name) {
            diagnostics.push(_duplicate_projection_diagnostic(ast, item, &output_name));
            continue;
        }
        seen_names.insert(output_name.clone());
        named_items.push((item, output_name));
    }

    let mut has_unknown_field = false;
    for (item, output_name) in named_items {
        let expression = ast.get(item).expression;
        if input_schema.is_unknown {
            fields.insert(output_name.clone(), _unknown_row_field(&output_name));
            continue;
        }
        let input_field = _projection_input_field(ast, definition, item, input_schema);
        if invalid_aggregate_items.contains(&item) {
            fields.insert(output_name.clone(), _unknown_row_field(&output_name));
            continue;
        }
        let Some(input_field) = input_field else {
            match expression {
                Expr::NameExpr(id) => {
                    // An aliased read of an input field of any type, an
                    // admitted let or a typed name is a computed output; only
                    // a name that is none of these is unknown.
                    let name = &ast.get(id).name;
                    if has_bare_field(input_schema, name)
                        || let_names.contains(name)
                        || _has_known_expression_type(ast, expression, expression_value_types)
                    {
                        fields.insert(
                            output_name.clone(),
                            _computed_row_field(
                                ast,
                                &output_name,
                                expression,
                                expression_value_types,
                            ),
                        );
                        continue;
                    }
                    if !rejected_lets.contains(name) {
                        diagnostics.push(_unknown_field_diagnostic(ast, id));
                    }
                    has_unknown_field = true;
                }
                Expr::DottedNameExpr(_) => has_unknown_field = true,
                _ => {}
            }
            fields.insert(
                output_name.clone(),
                _computed_row_field(ast, &output_name, expression, expression_value_types),
            );
            continue;
        };
        let field = if passes_unfit_field(ast, expression, &input_field, expression_value_types) {
            _unknown_row_field(&output_name)
        } else {
            _projected_row_field(&output_name, &input_field)
        };
        fields.insert(output_name, field);
    }

    (
        Arc::new(RowSchema {
            fields,
            is_unknown: input_schema.is_unknown || has_unknown_field,
            joined: false,
        }),
        diagnostics,
    )
}

/// py: `semantic/relation_schemas.py:344`
pub fn _let_expansions_for_definition(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    relation_let_expressions: Option<&IndexMap<DerivedRelation, LetExpressions>>,
    reserved_names: Option<&BTreeSet<String>>,
) -> Option<LetExpressions> {
    use crate::semantic::let_bindings::{
        DerivedRelation as LetRelation, admitted_relation_let_expressions, join_reserved_let_names,
    };

    if let Some(relation_let_expressions) = relation_let_expressions {
        return relation_let_expressions.get(definition).cloned();
    }
    let definition = match *definition {
        DerivedRelation::TableDef(id) => LetRelation::TableDef(id),
        DerivedRelation::QueryDef(id) => LetRelation::QueryDef(id),
    };
    let reserved = match reserved_names {
        Some(names) => names.clone(),
        None if input_schema.joined => join_reserved_let_names(ast, &definition, &[]),
        None => BTreeSet::new(),
    };
    Some(admitted_relation_let_expressions(
        ast,
        &definition,
        input_schema,
        &reserved,
    ))
}

/// py: `semantic/relation_schemas.py:366` — validate the direct aliased
/// no-GROUP aggregate projection shape.
pub fn _aggregate_projection_diagnostics(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    expression_value_types: Option<&ValueTypes>,
    let_expansions: Option<&LetExpressions>,
    type_expansions: Option<&TypeExpansions>,
    reported_errors: Option<&Reported>,
) -> (Vec<Arc<Diagnostic>>, BTreeSet<Id<SelectItem>>) {
    use crate::semantic::aggregates::{
        RefusedArgument, accepts_projection_argument, aggregate_alias_required_diagnostic,
        composes_typed_aggregates, contains_semantic_aggregate, deferred_argument,
        extremum_refuses_let, is_constant_output, is_count_distinct_tuple,
        is_semantic_aggregate_call, is_supported_semantic_aggregate_argument,
        is_supported_semantic_aggregate_arity, mixed_projection_diagnostic,
        nested_aggregate_diagnostic, nested_semantic_aggregate, quantile_fraction_diagnostic,
        semantic_aggregate_call_name, unknown_places_diagnostic, unknown_row_generator_diagnostic,
        wrong_argument_type_diagnostic, wrong_arity_diagnostic,
    };
    use crate::semantic::expressions::_canonical_value_type;
    use crate::semantic::group_by::{
        composed_aggregate_output_field, count_distinct_tuple_checked, open_input_schema,
        unknown_row_aggregate, unknown_row_arguments, unknown_to_aggregate, unread_let_diagnostics,
    };

    let mut diagnostics: Vec<Arc<Diagnostic>> = Vec::new();
    let mut invalid_items: BTreeSet<Id<SelectItem>> = BTreeSet::new();
    let mut valid_aggregate_items: Vec<Id<SelectItem>> = Vec::new();
    let open_schema = input_schema
        .is_unknown
        .then(|| open_input_schema(ast, definition));
    let single = !input_schema.is_unknown && !input_schema.joined;
    let known = |value_type: Option<&Arc<ValueType>>| {
        value_type.is_some_and(|value_type| value_type.kind == ValueTypeKind::Known)
    };
    let items = select_items(ast, *definition);

    for &item in &items {
        let expression = ast.get(item).expression;
        if !contains_semantic_aggregate(ast, expression) {
            continue;
        }
        if let Some(nested) = nested_semantic_aggregate(ast, expression) {
            diagnostics.push(nested_aggregate_diagnostic(ast, nested));
            invalid_items.insert(item);
            continue;
        }
        if !is_semantic_aggregate_call(ast, expression) {
            let (_, found, valid) = composed_aggregate_output_field(
                ast,
                item,
                definition,
                input_schema,
                expression_value_types,
                let_expansions,
                type_expansions,
                false,
                reported_errors,
            );
            let accepted = found.is_empty() && ast.get(item).alias.is_some();
            diagnostics.extend(found);
            // Without a type of its own it is an aggregate projection all the same.
            if valid
                || accepted
                    && (expression_value_types)
                        .is_some_and(|types| composes_typed_aggregates(ast, expression, types))
            {
                valid_aggregate_items.push(item);
            }
            if !valid {
                invalid_items.insert(item);
            }
            continue;
        }
        let Expr::CallExpr(call) = expression else {
            panic!("AssertionError: an aggregate call is a CallExpr");
        };
        let function_name = semantic_aggregate_call_name(ast, expression)
            .expect("AssertionError: an aggregate call has a name");
        if ast.get(item).alias.is_none() {
            diagnostics.push(aggregate_alias_required_diagnostic(ast, call));
            invalid_items.insert(item);
            continue;
        }
        if input_schema.is_unknown
            && let Some(unknown_row) = unknown_row_generator_diagnostic(ast, call)
        {
            diagnostics.push(unknown_row);
            invalid_items.insert(item);
            continue;
        }
        let arguments = ast.get(call).arguments.clone();
        let arity = i64::try_from(arguments.len()).expect("a call has under 2**63 arguments");
        if !is_supported_semantic_aggregate_arity(&function_name, arity) {
            if !_has_unknown_argument(ast, call, expression_value_types, let_expansions)
                || open_schema.as_ref().is_some_and(|open_schema| {
                    unknown_row_arguments(
                        ast,
                        &function_name,
                        call,
                        definition,
                        open_schema,
                        let_expansions,
                        expression_value_types,
                        type_expansions,
                    )
                })
            {
                diagnostics.push(wrong_arity_diagnostic(ast, call));
            }
            invalid_items.insert(item);
            continue;
        }
        if quantile_fraction_diagnostic(ast, call).is_some() {
            // Its typing reports the fraction (PIE-S2104).
            invalid_items.insert(item);
            continue;
        }
        if is_count_distinct_tuple(ast, expression) {
            let (valid, tuple_errors) = count_distinct_tuple_checked(
                ast,
                call,
                expression_value_types,
                type_expansions,
                let_expansions,
                open_schema.is_some(),
            );
            diagnostics.extend(tuple_errors);
            if valid {
                valid_aggregate_items.push(item);
            } else {
                invalid_items.insert(item);
            }
            continue;
        }
        if function_name == "string_agg"
            && let Some(value_types) = expression_value_types
        {
            let argument_types: Vec<Option<&Arc<ValueType>>> = arguments
                .iter()
                .map(|argument| value_types.get(argument))
                .collect();
            let texts: Vec<bool> = argument_types
                .iter()
                .map(|value_type| {
                    known(*value_type)
                        && _canonical_value_type(
                            ast,
                            value_type.expect("a known type"),
                            type_expansions,
                            true,
                        )
                        .resolved_type
                        .name
                            == "Text"
                })
                .collect();
            if !texts.iter().all(|text| *text) {
                // Without a type only because it reads fields of a row of
                // unknown type, it is still an aggregate projection, which
                // cannot be mixed with another projection (PIE-S2312).
                if let Some(open_schema) = &open_schema
                    && texts
                        .iter()
                        .zip(&argument_types)
                        .all(|(text, value_type)| *text || !known(*value_type))
                    && unknown_row_arguments(
                        ast,
                        &function_name,
                        call,
                        definition,
                        open_schema,
                        let_expansions,
                        expression_value_types,
                        type_expansions,
                    )
                {
                    valid_aggregate_items.push(item);
                }
                invalid_items.insert(item);
                continue;
            }
        }
        if let Some(&argument) = arguments.first() {
            let unread = if input_schema.is_unknown {
                unread_let_diagnostics(ast, &function_name, argument, let_expansions)
            } else {
                Vec::new()
            };
            let authored_type = expression_value_types.and_then(|types| types.get(&argument));
            if !unread.is_empty() {
                diagnostics.extend(unread);
                if let Some(authored_type) = authored_type
                    && authored_type.kind == ValueTypeKind::Known
                    && !is_supported_semantic_aggregate_argument(
                        &function_name,
                        &_canonical_value_type(ast, authored_type, type_expansions, true),
                    )
                {
                    diagnostics.push(wrong_argument_type_diagnostic(
                        ast,
                        call,
                        &crate::semantic::expressions::shown_type_name(ast, authored_type),
                        &_canonical_value_type(ast, authored_type, type_expansions, true),
                        let_expansions,
                        Some(input_schema),
                    ));
                }
                invalid_items.insert(item);
                continue;
            }
            let checked = open_schema.as_ref().and_then(|open_schema| {
                unknown_row_aggregate(
                    ast,
                    &function_name,
                    call,
                    definition,
                    open_schema,
                    let_expansions,
                    expression_value_types,
                    type_expansions,
                    reported_errors,
                )
            });
            let Some(authored_type) = authored_type.filter(|value_type| known(Some(value_type)))
            else {
                if let Some((valid, errors)) = checked {
                    diagnostics.extend(errors);
                    if valid {
                        valid_aggregate_items.push(item);
                    } else {
                        invalid_items.insert(item);
                    }
                    continue;
                }
                if !unknown_to_aggregate(
                    ast,
                    &function_name,
                    argument,
                    definition,
                    input_schema,
                    let_expansions,
                    expression_value_types,
                    type_expansions,
                    reported_errors,
                    false,
                ) {
                    diagnostics.push(deferred_argument(input_schema.joined)(
                        ast,
                        call,
                        RefusedArgument::Untyped(expression_value_types, type_expansions),
                        let_expansions,
                        single,
                    ));
                }
                invalid_items.insert(item);
                continue;
            };
            // An aggregate reads a type alias argument as the type it expands to.
            let argument_type = _canonical_value_type(ast, authored_type, type_expansions, true);
            if !is_supported_semantic_aggregate_argument(&function_name, &argument_type) {
                diagnostics.push(wrong_argument_type_diagnostic(
                    ast,
                    call,
                    &crate::semantic::expressions::shown_type_name(ast, authored_type),
                    &argument_type,
                    let_expansions,
                    Some(input_schema),
                ));
                invalid_items.insert(item);
                continue;
            }
            if let Some(refusal) = unknown_places_diagnostic(ast, call, &argument_type) {
                diagnostics.push(refusal);
                invalid_items.insert(item);
                continue;
            }
            // The argument-form check builds let-substituted nodes, so it runs on a scratch
            // arena, which shares the nodes of this one.
            if extremum_refuses_let(ast, &function_name, argument, let_expansions, input_schema)
                || !accepts_projection_argument(
                    &mut ast.clone(),
                    &function_name,
                    argument,
                    &argument_type,
                    let_expansions,
                    single,
                )
            {
                diagnostics.push(deferred_argument(input_schema.joined)(
                    ast,
                    call,
                    RefusedArgument::Typed(&argument_type),
                    let_expansions,
                    single,
                ));
                invalid_items.insert(item);
                continue;
            }
            if let Some((false, errors)) = checked {
                // A call typed by its signature beside a field of the row
                // has a type that no field type may give it.
                diagnostics.extend(errors);
                invalid_items.insert(item);
                continue;
            }
        }
        valid_aggregate_items.push(item);
    }

    // A private total puts independent total(...) arguments side by side.
    // An unresolved argument belongs to its own field diagnostic. It gives
    // no evidence that the author selected a row next to an aggregate.
    let private_total = ast
        .node(definition.raw())
        .text_field("name")
        .is_some_and(crate::semantic::window_stages::is_total_stage);
    let unresolved = |item, expression| {
        if !private_total
            || input_schema.is_unknown
            || _has_known_expression_type(ast, expression, expression_value_types)
        {
            return false;
        }
        match expression {
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                !crate::semantic::row_lookup::has_bare_field(input_schema, name)
                    && !let_expansions.is_some_and(|lets| lets.contains_key(name))
            }
            Expr::DottedNameExpr(_) => {
                _projection_input_field(ast, definition, item, input_schema).is_none()
            }
            _ => reported_errors.is_some_and(|errors| {
                crate::semantic::expressions::_reads_reported_unknown_name(
                    ast,
                    expression,
                    &errors.iter().cloned().collect::<Vec<_>>(),
                )
            }),
        }
    };
    let has_non_aggregate_projection = items.iter().any(|item| {
        let expression = ast.get(*item).expression;
        !contains_semantic_aggregate(ast, expression)
            && !is_constant_output(ast, expression)
            && !unresolved(*item, expression)
    });
    if let Some(first) = valid_aggregate_items.first()
        && has_non_aggregate_projection
    {
        diagnostics.push(mixed_projection_diagnostic(ast, ast.get(*first).expression));
        invalid_items.extend(valid_aggregate_items);
    }
    (diagnostics, invalid_items)
}

/// py: `semantic/relation_schemas.py:630` — whether an argument has no
/// type, other than a value of only `None`, whose arity is still checked.
pub fn _has_unknown_argument(
    ast: &Ast,
    expression: Id<CallExpr>,
    expression_value_types: Option<&ValueTypes>,
    let_expansions: Option<&LetExpressions>,
) -> bool {
    use crate::semantic::expressions::_reads_only_null;

    let Some(value_types) = expression_value_types else {
        return false;
    };
    let no_lets = IndexMap::new();
    ast.get(expression).arguments.iter().any(|argument| {
        value_types
            .get(argument)
            .is_none_or(|value_type| value_type.kind == ValueTypeKind::Unknown)
            && !_reads_only_null(ast, *argument, let_expansions.unwrap_or(&no_lets))
    })
}

/// py: `semantic/relation_schemas.py:651` — the input field referenced by a
/// simple projection, if any.
pub fn _projection_input_field(
    ast: &Ast,
    definition: &DerivedRelation,
    item: Id<SelectItem>,
    input_schema: &Arc<RowSchema>,
) -> Option<Arc<RowField>> {
    use crate::semantic::row_lookup::bare_field;

    let node = ast.get(item);
    match node.expression {
        Expr::NameExpr(id) if node.alias.is_none() => bare_field(input_schema, &ast.get(id).name),
        Expr::DottedNameExpr(id) => {
            _qualified_projection_input_field(ast, definition, id, input_schema)
        }
        _ => None,
    }
}

/// py: `semantic/relation_schemas.py:670` — resolve a two-part projection
/// against the visible input bindings.
pub fn _qualified_projection_input_field(
    ast: &Ast,
    definition: &DerivedRelation,
    expression: Id<DottedNameExpr>,
    input_schema: &Arc<RowSchema>,
) -> Option<Arc<RowField>> {
    use crate::semantic::row_lookup::qualified_field;

    let clause = ast.get(from_clause(ast, *definition));
    let qualifier = match &clause.binding_name {
        Some(name) if !name.is_empty() => name,
        _ => &clause.source_name,
    };
    qualified_field(input_schema, &ast.get(expression).parts, qualifier)
}

/// py: `semantic/relation_schemas.py:684` — preserve input field facts while
/// honoring the projection output name.
pub fn _projected_row_field(output_name: &str, input_field: &Arc<RowField>) -> Arc<RowField> {
    if output_name == input_field.name {
        return input_field.clone();
    }
    Arc::new(RowField {
        name: output_name.to_owned(),
        resolved_type: input_field.resolved_type.clone(),
        nullability: input_field.nullability,
        definition: input_field.definition,
        elements: None,
        digits: input_field.digits,
    })
}

/// py: `semantic/relation_schemas.py:697`
pub fn _projection_output_name(ast: &Ast, item: Id<SelectItem>) -> Option<String> {
    let item = ast.get(item);
    if let Some(alias) = &item.alias {
        return Some(alias.clone());
    }
    match item.expression {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    }
}

/// py: `semantic/relation_schemas.py:709` — a named output field whose
/// expression type is not inferred yet.
pub fn _unknown_row_field(name: &str) -> Arc<RowField> {
    Arc::new(RowField {
        name: name.to_owned(),
        resolved_type: _UNKNOWN_RESOLVED_TYPE.clone(),
        nullability: EffectiveNullability::Unknown,
        definition: None,
        elements: None,
        digits: Default::default(),
    })
}

/// py: `semantic/relation_schemas.py:719` — an alias field from a known
/// computed expression when available.
pub fn _computed_row_field(
    _ast: &Ast,
    output_name: &str,
    expression: Expr,
    expression_value_types: Option<&ValueTypes>,
) -> Arc<RowField> {
    match expression_value_types.and_then(|types| types.get(&expression)) {
        Some(value_type) if value_type.kind != ValueTypeKind::Unknown => Arc::new(RowField {
            name: output_name.to_owned(),
            resolved_type: value_type.resolved_type.clone(),
            nullability: value_type.nullability,
            definition: None,
            elements: None,
            digits: value_type.column_digits(),
        }),
        _ => _unknown_row_field(output_name),
    }
}

/// py: `semantic/relation_schemas.py:741`
pub fn _has_known_expression_type(
    _ast: &Ast,
    expression: Expr,
    expression_value_types: Option<&ValueTypes>,
) -> bool {
    expression_value_types
        .and_then(|types| types.get(&expression))
        .is_some_and(|value_type| value_type.kind != ValueTypeKind::Unknown)
}

/// py: `semantic/relation_schemas.py:754` — an immutable Unknown row schema.
pub fn _unknown_schema() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    })
}

/// py: `semantic/relation_schemas.py:760` — an unknown bare projection
/// field at its expression span.
pub fn _unknown_field_diagnostic(ast: &Ast, expression: Id<NameExpr>) -> Arc<Diagnostic> {
    let node = ast.get(expression);
    Arc::new(crate::py::diagnostic(
        &node.span,
        "PIE-S2102",
        Severity::Error,
        format!("Unknown field: {}", node.name),
        None,
    ))
}

/// py: `semantic/relation_schemas.py:778` — the mode-sensitive policy for
/// unnamed computed projections.
pub fn _unnamed_projection_diagnostic(
    ast: &Ast,
    item: Id<SelectItem>,
    mode: CheckMode,
) -> Option<Arc<Diagnostic>> {
    let severity = match mode {
        CheckMode::Loose => return None,
        CheckMode::Checked => Severity::Warning,
        CheckMode::Strict => Severity::Error,
    };
    Some(Arc::new(crate::py::diagnostic(
        &ast.get(item).span,
        "PIE-S2304",
        severity,
        "Computed projection requires an explicit alias",
        None,
    )))
}

/// py: `semantic/relation_schemas.py:802` — a repeated projection output
/// name at the later select item.
pub fn _duplicate_projection_diagnostic(
    ast: &Ast,
    item: Id<SelectItem>,
    output_name: &str,
) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        &ast.get(item).span,
        "PIE-S2305",
        Severity::Error,
        format!("Duplicate projection field: {output_name}"),
        None,
    ))
}
