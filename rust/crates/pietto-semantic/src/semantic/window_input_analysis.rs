//! Mirror of `pietto.semantic.window_input_analysis` (`src/pietto/semantic/window_input_analysis.py`, 684 lines; Pietto 191f0eed).
//!
//! The constructors Python runs here cannot fail on what this module passes them (names come
//! from schemas and `let:` keys), so they `expect`: a failure would be Python's own uncaught
//! `ValueError`.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{Ast, CallExpr, Expr, Id, NameOrDotted, SelectItem, TypeExpr};
use pietto_diag::errors::Diagnostic;
use pyvalue::PyError;

use crate::semantic::aggregates::{
    aggregate_composition_leaves, child_expressions, composes_typed_aggregates,
    contains_semantic_aggregate, generator_aggregate_result_value_type, is_semantic_aggregate_call,
    semantic_aggregate_call_name, semantic_projection_aggregate_result_value_type,
    with_quantile_digits,
};
use crate::semantic::capability_facts::value_error;
use crate::semantic::expressions::{
    _unknown_field_diagnostic, infer_row_expression, type_quantile_fraction,
};
pub use crate::semantic::group_by::DerivedRelation;
use crate::semantic::group_by::{composed_aggregate_output_field, project_grouped_schema};
use crate::semantic::member_reads::is_total;
use crate::semantic::model::{
    ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::row_lookup::{bare_field, qualified_field};

type LetExpressions = IndexMap<String, Expr>;
type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;

fn name_or_dotted(key: NameOrDotted) -> Expr {
    match key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// py: `semantic/window_input_analysis.py:71`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowInputBinding {
    pub name: String,
    pub value_type: Arc<ValueType>,
    pub origin: WindowInputOriginKind,
    pub target_name: String,
    pub source_field_name: Option<String>,
}
impl WindowInputBinding {
    pub fn new(
        name: &str,
        value_type: Arc<ValueType>,
        origin: WindowInputOriginKind,
        target_name: &str,
        source_field_name: Option<&str>,
    ) -> Result<Self, PyError> {
        let binding = Self {
            name: name.to_owned(),
            value_type,
            origin,
            target_name: target_name.to_owned(),
            source_field_name: source_field_name.map(str::to_owned),
        };
        binding.__post_init__()?;
        Ok(binding)
    }
    /// py: line 80
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.name.is_empty() {
            return Err(value_error("window input binding name must be nonblank"));
        }
        if self.target_name.is_empty() {
            return Err(value_error(
                "window input binding target_name must be nonblank",
            ));
        }
        if self.source_field_name.as_deref() == Some("") {
            return Err(value_error("source_field_name must be None or nonblank"));
        }
        Ok(())
    }
}

/// py: `semantic/window_input_analysis.py:96`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInputScope {
    pub kind: WindowInputScopeKind,
    pub row_schema: Arc<RowSchema>,
    pub bindings: Vec<Arc<WindowInputBinding>>,
    pub allows_qualified_fields: bool,
    pub has_valid_group_aggregate: bool,
    pub ambiguous_names: Vec<(String, String)>,
}
impl WindowInputScope {
    pub fn new(
        kind: WindowInputScopeKind,
        row_schema: Arc<RowSchema>,
        bindings: Vec<Arc<WindowInputBinding>>,
        allows_qualified_fields: bool,
        has_valid_group_aggregate: bool,
        ambiguous_names: Vec<(String, String)>,
    ) -> Result<Self, PyError> {
        let scope = Self {
            kind,
            row_schema,
            bindings,
            allows_qualified_fields,
            has_valid_group_aggregate,
            ambiguous_names,
        };
        scope.__post_init__()?;
        Ok(scope)
    }
    /// py: line 108
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.kind == WindowInputScopeKind::Row {
            if !self.allows_qualified_fields || self.has_valid_group_aggregate {
                return Err(value_error("ROW scope flags are inconsistent"));
            }
        } else if self.allows_qualified_fields {
            return Err(value_error("grouped-result scope forbids qualified inputs"));
        }
        Ok(())
    }
    /// py: line 128: first-winner bare bindings.
    pub fn bare_value_types(&self) -> IndexMap<String, Arc<ValueType>> {
        let mut values = IndexMap::new();
        for binding in &self.bindings {
            values
                .entry(binding.name.clone())
                .or_insert_with(|| binding.value_type.clone());
        }
        values
    }
    /// py: line 136
    pub fn resolve(
        &self,
        ast: &Ast,
        expression: Expr,
        field_qualifier: &str,
    ) -> Option<Arc<WindowInputBinding>> {
        #[cfg(feature = "forge-counters")]
        crate::forge_counters::hit("semantic.window_input_analysis.WindowInputScope.resolve");
        let (name, qualified) = match expression {
            Expr::NameExpr(id) => (&ast.get(id).name, false),
            Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
                [qualifier, name] if qualifier == field_qualifier => (name, true),
                _ => return None,
            },
            _ => return None,
        };
        // Over groups only a key has a qualified name, that of its field.
        let is_field = |item: &WindowInputBinding| {
            self.allows_qualified_fields
                || item.origin == WindowInputOriginKind::GroupKey
                    && item.source_field_name.as_ref() == Some(name)
        };
        (self.bindings.iter())
            .find(|item| item.name == *name && (!qualified || is_field(item)))
            .cloned()
    }

    /// The errors of an aggregate's arguments that read an output of groups by a qualified name
    /// which no field has, such as `u.n` for `n = count()`.
    pub fn qualified_output_reads(
        &self,
        ast: &Ast,
        call: Id<CallExpr>,
        field_qualifier: &str,
    ) -> Vec<Arc<Diagnostic>> {
        let is_output = |expression: Expr| {
            let Expr::DottedNameExpr(id) = expression else {
                return false;
            };
            qualified_field(&self.row_schema, &ast.get(id).parts, field_qualifier).is_some()
                && self.resolve(ast, expression, field_qualifier).is_none()
        };
        if self.allows_qualified_fields {
            return Vec::new();
        }
        let mut pending = ast.get(call).arguments.clone();
        pending.reverse();
        let mut found = Vec::new();
        while let Some(node) = pending.pop() {
            if is_output(node) {
                found.push(_unknown_field_diagnostic(ast, node));
            }
            pending.extend(child_expressions(ast, node).into_iter().rev());
        }
        found
    }
}

/// py: `semantic/window_input_analysis.py:158`. `let_extrema` is `project_grouped_schema`'s.
pub fn build_window_input_scope(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &IndexMap<Expr, Arc<ValueType>>,
    let_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    let_expressions: Option<&LetExpressions>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
) -> Arc<WindowInputScope> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("semantic.window_input_analysis.build_window_input_scope");
    let group_by_clause = match *definition {
        DerivedRelation::TableDef(id) => ast.get(id).group_by_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).group_by_clause,
    };
    if group_by_clause.is_none() {
        return _build_row_scope(
            ast,
            input_schema,
            field_qualifier,
            let_value_types,
            let_expressions,
        );
    }
    _build_grouped_scope(
        ast,
        definition,
        input_schema,
        field_qualifier,
        value_types,
        let_value_types,
        let_expressions,
        type_expansions,
        let_extrema,
    )
}

fn binding(
    name: &str,
    value_type: Arc<ValueType>,
    origin: WindowInputOriginKind,
    target_name: &str,
    source_field_name: Option<&str>,
) -> Arc<WindowInputBinding> {
    let binding = WindowInputBinding::new(name, value_type, origin, target_name, source_field_name);
    Arc::new(binding.expect("window input bindings carry nonblank names"))
}

/// py: `semantic/window_input_analysis.py:200`
pub fn _build_row_scope(
    ast: &Ast,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    let_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    let_expressions: Option<&LetExpressions>,
) -> Arc<WindowInputScope> {
    let empty = IndexMap::new();
    let let_expressions = let_expressions.unwrap_or(&empty);
    let mut bindings: Vec<_> = input_schema
        .fields
        .values()
        .filter(|field| _is_concrete_field(field))
        .map(|field| {
            let name = field.name.as_str();
            let origin = WindowInputOriginKind::UpstreamField;
            binding(name, _field_value_type(field), origin, name, Some(name))
        })
        .collect();
    // Over a single-file JOIN input row a window key stays a field.
    let keys = if input_schema.joined {
        BTreeSet::new()
    } else {
        computed_key_let_names(ast, let_expressions)
    };
    for (name, value_type) in let_value_types.into_iter().flatten() {
        let source_field_name = _resolve_field_backed_let(
            ast,
            name,
            input_schema,
            field_qualifier,
            let_expressions,
            &BTreeSet::new(),
        );
        if (source_field_name.is_none() && !keys.contains(name))
            || !_is_concrete_value_type(value_type)
        {
            continue;
        }
        let origin = WindowInputOriginKind::LetBinding;
        bindings.push(binding(
            name,
            value_type.clone(),
            origin,
            name,
            source_field_name.as_deref(),
        ));
    }
    let scope = WindowInputScope::new(
        WindowInputScopeKind::Row,
        input_schema.clone(),
        bindings,
        true,
        false,
        Vec::new(),
    );
    Arc::new(scope.expect("a ROW scope allows qualified fields"))
}

/// py: `semantic/window_input_analysis.py:254`
pub fn _build_grouped_scope(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &IndexMap<Expr, Arc<ValueType>>,
    let_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    let_expressions: Option<&LetExpressions>,
    type_expansions: Option<&TypeExpansions>,
    let_extrema: bool,
) -> Arc<WindowInputScope> {
    use WindowInputOriginKind as Origin;
    let mut scratch_types = value_types.clone();
    // A computed key has the type of its `let` value.
    for (name, value) in let_expressions.into_iter().flatten() {
        if let Some(value_type) = let_value_types.and_then(|types| types.get(name)) {
            scratch_types
                .entry(*value)
                .or_insert_with(|| value_type.clone());
        }
    }
    _populate_aggregate_value_types(
        ast,
        definition,
        input_schema,
        field_qualifier,
        &mut scratch_types,
        let_value_types,
        let_expressions,
        type_expansions,
    );
    let (grouped_schema, _) = project_grouped_schema(
        ast,
        definition,
        input_schema,
        Some(&scratch_types),
        let_expressions,
        &BTreeSet::new(),
        type_expansions,
        let_extrema,
        None,
        false,
    );
    let select_items = match *definition {
        DerivedRelation::TableDef(id) => &ast.get(id).select_items,
        DerivedRelation::QueryDef(id) => &ast.get(id).select_items,
    };
    let output_names: Vec<_> = select_items
        .iter()
        .map(|item| _projection_output_name(ast, *item))
        .collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for name in output_names.iter().flatten() {
        *counts.entry(name).or_default() += 1;
    }
    let empty = IndexMap::new();
    let lets = let_expressions.unwrap_or(&empty);
    let group_key_identities =
        _group_key_identities(ast, definition, input_schema, field_qualifier, lets);

    let mut output_bindings = Vec::new();
    let mut has_valid_group_aggregate = false;
    for (item, output_name) in select_items.iter().zip(&output_names) {
        let expression = ast.get(*item).expression;
        let Some(output_name) = output_name else {
            continue;
        };
        if counts[output_name.as_str()] != 1 || matches!(expression, Expr::WindowExpr(_)) {
            continue;
        }
        let Some(field) = grouped_schema.fields.get(output_name) else {
            continue;
        };
        if !_is_concrete_field(field) {
            // A composition that only lacks a type of its own.
            if composes_typed_aggregates(ast, expression, &scratch_types) {
                let (_, refused, _) = composed_aggregate_output_field(
                    ast,
                    *item,
                    definition,
                    input_schema,
                    Some(&scratch_types),
                    let_expressions,
                    type_expansions,
                    let_extrema,
                    None,
                );
                has_valid_group_aggregate |= refused.is_empty();
            }
            continue;
        }
        let (origin, source_field_name) = if contains_semantic_aggregate(ast, expression) {
            // A composed aggregate, which no window reads, admits the group's windows too.
            has_valid_group_aggregate = true;
            if !(matches!(expression, Expr::CallExpr(_))
                && is_semantic_aggregate_call(ast, expression)
                && ast.get(*item).alias.is_some())
            {
                continue;
            }
            (Origin::AggregateResult, None)
        } else {
            let source = _resolve_field_expression(
                ast,
                expression,
                input_schema,
                field_qualifier,
                lets,
                &BTreeSet::new(),
            );
            if !source
                .as_ref()
                .is_some_and(|source| group_key_identities.contains(source))
            {
                continue;
            }
            (Origin::GroupKey, source)
        };
        output_bindings.push(binding(
            output_name,
            _field_value_type(field),
            origin,
            output_name,
            source_field_name.as_deref(),
        ));
    }

    let ambiguous_names = _ambiguous_output_names(&output_bindings, input_schema, field_qualifier);
    output_bindings.retain(|item| !ambiguous_names.iter().any(|(name, _)| *name == item.name));
    let mut bindings = output_bindings.clone();
    let mut occupied: IndexSet<String> = bindings.iter().map(|item| item.name.clone()).collect();
    let group_key_outputs: Vec<_> = output_bindings
        .iter()
        .filter(|item| item.origin == Origin::GroupKey)
        .collect();
    for (name, value_type) in let_value_types.into_iter().flatten() {
        if occupied.contains(name) || !_is_concrete_value_type(value_type) {
            continue;
        }
        let source_field_name = _resolve_field_backed_let(
            ast,
            name,
            input_schema,
            field_qualifier,
            lets,
            &BTreeSet::new(),
        );
        let Some(matched) = group_key_outputs
            .iter()
            .find(|item| item.source_field_name == source_field_name)
        else {
            continue;
        };
        bindings.push(binding(
            name,
            matched.value_type.clone(),
            Origin::GroupKey,
            &matched.target_name,
            source_field_name.as_deref(),
        ));
        occupied.insert(name.clone());
    }

    let mut fields = IndexMap::new();
    for item in &output_bindings {
        let field = RowField {
            name: item.name.clone(),
            resolved_type: item.value_type.resolved_type.clone(),
            nullability: item.value_type.nullability,
            definition: None,
            elements: None,
            digits: item.value_type.digits,
        };
        fields.insert(item.name.clone(), Arc::new(field));
    }
    let row_schema = RowSchema {
        fields,
        is_unknown: false,
        joined: false,
    };
    let scope = WindowInputScope::new(
        WindowInputScopeKind::GroupedResult,
        Arc::new(row_schema),
        bindings,
        false,
        has_valid_group_aggregate,
        ambiguous_names,
    );
    Arc::new(scope.expect("a grouped-result scope forbids qualified fields"))
}

/// py: `semantic/window_input_analysis.py:403`: the grouped outputs named as an input field
/// whose value they are not.
pub fn _ambiguous_output_names(
    outputs: &[Arc<WindowInputBinding>],
    input_schema: &RowSchema,
    field_qualifier: &str,
) -> Vec<(String, String)> {
    if input_schema.is_unknown {
        return Vec::new();
    }
    let mut found = Vec::new();
    for output in outputs {
        let (qualified, field) = if input_schema.joined {
            // `key.partition(".")[2]`: the text after the first dot, or "" without one.
            let mut keys = input_schema
                .fields
                .iter()
                .filter(|(key, _)| key.split_once('.').map_or("", |(_, rest)| rest) == output.name);
            let (Some((key, field)), None) = (keys.next(), keys.next()) else {
                continue;
            };
            (key.clone(), field)
        } else {
            let Some(field) = input_schema.fields.get(&output.name) else {
                continue;
            };
            (format!("{field_qualifier}.{}", output.name), field)
        };
        if output.origin == WindowInputOriginKind::GroupKey
            && output.source_field_name.as_deref() == Some(field.name.as_str())
        {
            continue;
        }
        found.push((output.name.clone(), qualified));
    }
    found
}

/// py: `semantic/window_input_analysis.py:443`
pub fn _populate_aggregate_value_types(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    let_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    let_expressions: Option<&LetExpressions>,
    type_expansions: Option<&TypeExpansions>,
) {
    let select_items = match *definition {
        DerivedRelation::TableDef(id) => &ast.get(id).select_items,
        DerivedRelation::QueryDef(id) => &ast.get(id).select_items,
    };
    let infer = |expression, value_types: &mut IndexMap<Expr, Arc<ValueType>>| {
        infer_row_expression(
            ast,
            expression,
            input_schema,
            value_types,
            &mut Vec::new(), // the kernel appends to a list Python drops
            true,
            Some(field_qualifier),
            let_value_types,
            let_expressions,
            None,
            type_expansions,
            None,
            None,
            &[],
        )
    };
    let outputs = (select_items.iter().map(|item| ast.get(*item).expression))
        .filter(|output| contains_semantic_aggregate(ast, *output));
    let leaves = |output| aggregate_composition_leaves(ast, output);
    for expression in outputs.clone().filter_map(leaves).flatten() {
        let Expr::CallExpr(call) = expression else {
            continue;
        };
        if !is_semantic_aggregate_call(ast, expression) {
            continue;
        }
        let function_name =
            semantic_aggregate_call_name(ast, expression).expect("an aggregate call is named");
        let node = ast.get(call);
        let arguments = node.arguments.iter().copied().chain(
            node.aggregate_order_by
                .iter()
                .map(|order| ast.get(*order).expression),
        );
        let argument_types: Vec<_> = arguments
            .map(|argument| infer(argument, value_types))
            .collect();
        let argument_type = argument_types.first().map(|value_type| &**value_type);
        let result = semantic_projection_aggregate_result_value_type(&function_name, argument_type)
            // `any` and `all` test the group.
            .or_else(|| generator_aggregate_result_value_type(&function_name, argument_type?));
        if let Some(result) = result {
            let result = with_quantile_digits(ast, call, argument_type, result);
            if let ("quantile", [_, fraction], Some(value)) =
                (&*function_name, &*node.arguments, argument_type)
            {
                type_quantile_fraction(ast, *fraction, value, value_types);
            }
            value_types.insert(expression, result);
        }
    }
    // Then the values composed of them.
    for output in outputs.filter(|output| leaves(*output).is_some()) {
        infer(output, value_types);
    }
}

/// py: `semantic/window_input_analysis.py:487`
pub fn _group_key_identities(
    ast: &Ast,
    definition: &DerivedRelation,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    let_expressions: &LetExpressions,
) -> BTreeSet<String> {
    let clause = match *definition {
        DerivedRelation::TableDef(id) => ast.get(id).group_by_clause,
        DerivedRelation::QueryDef(id) => ast.get(id).group_by_clause,
    };
    let clause = clause.expect("a grouped relation has its GROUP BY clause");
    ast.get(clause)
        .items
        .iter()
        .filter_map(|item| {
            _resolve_field_expression(
                ast,
                name_or_dotted(ast.get(*item).key),
                input_schema,
                field_qualifier,
                let_expressions,
                &BTreeSet::new(),
            )
        })
        .collect()
}

/// py: `semantic/window_input_analysis.py:512`: the `let:` names whose value, after the
/// bindings it names, is not a field reference.
pub fn computed_let_names(ast: &Ast, let_expressions: &LetExpressions) -> BTreeSet<String> {
    // Each name is resolved once; an alias chain shares its end's answer, and a chain that
    // meets itself again ends at no value.
    let mut computed: IndexMap<&str, bool> = IndexMap::new();
    for name in let_expressions.keys() {
        let mut chain: IndexSet<&str> = IndexSet::new();
        let mut current = name.as_str();
        while !computed.contains_key(current) && !chain.contains(current) {
            chain.insert(current);
            let expression = let_expressions[current];
            match expression {
                Expr::NameExpr(id) if let_expressions.contains_key(&ast.get(id).name) => {
                    current = ast.get(id).name.as_str();
                }
                _ => {
                    let field_reference =
                        matches!(expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
                    computed.insert(current, !field_reference);
                    break;
                }
            }
        }
        let value = computed.get(current).copied().unwrap_or(false);
        for link in chain {
            computed.insert(link, value);
        }
    }
    computed
        .into_iter()
        .filter(|(_, value)| *value)
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// py: `semantic/window_input_analysis.py:539`
pub fn _resolve_field_backed_let(
    ast: &Ast,
    name: &str,
    input_schema: &RowSchema,
    field_qualifier: &str,
    let_expressions: &LetExpressions,
    stack: &BTreeSet<String>,
) -> Option<String> {
    if stack.contains(name) {
        return None;
    }
    let expression = *let_expressions.get(name)?;
    let mut stack = stack.clone();
    stack.insert(name.to_owned());
    _resolve_field_expression(
        ast,
        expression,
        input_schema,
        field_qualifier,
        let_expressions,
        &stack,
    )
}

/// py: `semantic/window_input_analysis.py:561`
pub fn _resolve_field_expression(
    ast: &Ast,
    expression: Expr,
    input_schema: &RowSchema,
    field_qualifier: &str,
    let_expressions: &LetExpressions,
    stack: &BTreeSet<String>,
) -> Option<String> {
    match expression {
        Expr::NameExpr(id) => {
            let name = &ast.get(id).name;
            match bare_field(input_schema, name) {
                Some(field) => Some(field.name.clone()),
                None => _resolve_field_backed_let(
                    ast,
                    name,
                    input_schema,
                    field_qualifier,
                    let_expressions,
                    stack,
                ),
            }
        }
        Expr::DottedNameExpr(id) => {
            qualified_field(input_schema, &ast.get(id).parts, field_qualifier)
                .map(|field| field.name.clone())
        }
        _ => None,
    }
}

/// py: `semantic/window_input_analysis.py:587`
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

/// py: `semantic/window_input_analysis.py:597`
pub fn _is_concrete_field(field: &RowField) -> bool {
    field.resolved_type.kind != TypeKind::Unknown
}

/// py: `semantic/window_input_analysis.py:601`
pub fn _is_concrete_value_type(value_type: &ValueType) -> bool {
    value_type.kind == ValueTypeKind::Known && value_type.resolved_type.kind != TypeKind::Unknown
}

/// py: `semantic/window_input_analysis.py:608` (`ResolvedType` copied field by field: equal).
pub fn _field_value_type(field: &RowField) -> Arc<ValueType> {
    Arc::new(ValueType {
        // A new `ResolvedType` object, as Python builds.
        resolved_type: Arc::new((*field.resolved_type).clone()),
        nullability: field.nullability,
        kind: ValueTypeKind::Known,
        digits: field.digits,
    })
}

/// py: `semantic/window_input_analysis.py:621` (`_KEY_VALUE_FORMS`): the value forms a window key
/// may compute from: input fields, literals, operators, conditional expressions, casts and
/// scalar (built-in or `def`) calls.
fn _key_value_form(expression: Expr) -> bool {
    matches!(
        expression,
        Expr::LiteralExpr(_)
            | Expr::ParameterRefExpr(_)
            | Expr::NameExpr(_)
            | Expr::DottedNameExpr(_)
            | Expr::CallExpr(_)
            | Expr::UnaryExpr(_)
            | Expr::ConditionalExpr(_)
            | Expr::BinaryExpr(_)
            | Expr::ComparisonExpr(_)
            | Expr::BetweenExpr(_)
            | Expr::IsNullExpr(_)
            | Expr::MembershipExpr(_)
            | Expr::CastExpr(_)
    )
}

/// py: `semantic/window_input_analysis.py:639`: the computed `let:` names a window PARTITION BY or
/// ORDER BY key may name.
pub fn computed_key_let_names(ast: &Ast, let_expressions: &LetExpressions) -> BTreeSet<String> {
    computed_let_names(ast, let_expressions)
        .into_iter()
        .filter(|name| {
            is_key_value(
                ast,
                let_expressions[name.as_str()],
                let_expressions,
                &BTreeSet::from([name.clone()]),
            )
        })
        .collect()
}

/// py: `semantic/window_input_analysis.py:650`: whether a window key may compute `value`. The
/// walk's order only decides how soon a refusal returns, so the children come from
/// `aggregates.child_expressions` (the same `Expression` fields for these forms).
pub fn is_key_value(
    ast: &Ast,
    value: Expr,
    let_expressions: &LetExpressions,
    expanded: &BTreeSet<String>,
) -> bool {
    let (mut pending, mut seen, mut reads_field) = (vec![value], expanded.clone(), false);
    while let Some(node) = pending.pop() {
        if !_key_value_form(node) {
            return false;
        }
        match node {
            Expr::CallExpr(id) => {
                let call = ast.get(id);
                // A total of a model measure has no visible aggregate in its
                // argument. It still cannot become a private row binding.
                if is_semantic_aggregate_call(ast, node)
                    || is_total(ast, id.raw())
                    || !call.aggregate_order_by.is_empty()
                {
                    return false;
                }
                pending.extend(call.arguments.iter().copied());
            }
            Expr::DottedNameExpr(_) => reads_field = true,
            Expr::NameExpr(id) => {
                let name = &ast.get(id).name;
                match let_expressions.get(name) {
                    None => reads_field = true,
                    Some(bound) => {
                        if seen.insert(name.clone()) {
                            pending.push(*bound);
                        }
                    }
                }
            }
            _ => pending.extend(child_expressions(ast, node)),
        }
    }
    reads_field
}

/// py: `semantic/window_input_analysis.py:54`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowInputScopeKind {
    /// `ROW`
    Row,
    /// `GROUPED_RESULT`
    GroupedResult,
}
impl WindowInputScopeKind {
    pub const ALL: &'static [Self] = &[Self::Row, Self::GroupedResult];
    pub fn value(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::GroupedResult => "grouped_result",
        }
    }
}
impl PartialOrd for WindowInputScopeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowInputScopeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/window_input_analysis.py:61`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowInputOriginKind {
    /// `UPSTREAM_FIELD`
    UpstreamField,
    /// `LET_BINDING`
    LetBinding,
    /// `GROUP_KEY`
    GroupKey,
    /// `AGGREGATE_RESULT`
    AggregateResult,
}
impl WindowInputOriginKind {
    pub const ALL: &'static [Self] = &[
        Self::UpstreamField,
        Self::LetBinding,
        Self::GroupKey,
        Self::AggregateResult,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UpstreamField => "upstream_field",
            Self::LetBinding => "let_binding",
            Self::GroupKey => "group_key",
            Self::AggregateResult => "aggregate_result",
        }
    }
}
impl PartialOrd for WindowInputOriginKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowInputOriginKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}
