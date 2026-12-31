//! Disambiguate names and suggest valid field, operand and function spellings.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::semantic::generators::GROUP_SOURCE;

/// [`read_way`] of the read `parts` of no field of `row_schema`.
#[must_use]
pub fn row_read_way(ast: &Ast, parts: &[String], row_schema: &RowSchema) -> Option<String> {
    let known = Operands {
        ast,
        row: Some(row_schema),
        types: None,
        lets: None,
        names: None,
        method_field: None,
        qualifier: None,
        binder: None,
        type_expansions: None,
    };
    read_way(parts, |receiver| {
        let field = known.field(&receiver.join("."))?;
        Some(known.type_name(&field))
    })
}

/// `diagnostic` with the `near_name_hint` for `read` after its message and as its suggestion.
#[must_use]
pub fn with_near_name_hint(diagnostic: &Diagnostic, read: &str) -> Arc<Diagnostic> {
    let hint = near_name_hint(read);
    Arc::new(Diagnostic {
        message: pyvalue::pycat!(diagnostic.message, "; ", hint),
        suggestion: Some(PyStr::from(hint)),
        ..diagnostic.clone()
    })
}

/// [`with_near_name_hint`] for `expression`, a read of no field: a generator over the group reads the
/// field `read` as a member.
#[must_use]
pub fn with_near_read_hint(
    ast: &Ast,
    expression: Expr,
    diagnostic: &Diagnostic,
    read: &str,
) -> Arc<Diagnostic> {
    let member = ast.member(expression.raw());
    match member.and_then(|raw| Expr::of(ast, raw)) {
        Some(Expr::DottedNameExpr(id)) => {
            with_near_name_hint(diagnostic, &format!("{}.{read}", ast.get(id).parts[0]))
        }
        _ => with_near_name_hint(diagnostic, read),
    }
}

/// py: `semantic/expressions.py:6660`
#[must_use]
pub fn _names_window_output(ast: &Ast, definition: DerivedRelation, name: &str) -> bool {
    relation(ast, definition).select_items.iter().any(|&item| {
        let (alias, expression) = select_item(ast, item);
        matches!(expression, Expr::WindowExpr(_)) && alias.as_deref() == Some(name)
    })
}

/// The input field a bare `name` of `input_schema` names alone, qualified (`qualified`).
fn qualified_input(
    ast: &Ast,
    name: &str,
    definition: DerivedRelation,
    input_schema: &RowSchema,
) -> Option<String> {
    if input_schema.joined {
        let mut fields = input_schema
            .fields
            .keys()
            .filter(|field| field.split_once('.').map_or("", |(_, tail)| tail) == name);
        let first = fields.next()?;
        return fields.next().is_none().then(|| first.clone());
    }
    if input_schema.fields.contains_key(name) {
        return Some(format!("{}.{name}", relation(ast, definition).qualifier));
    }
    None
}

/// py: `semantic/expressions.py:6667`
#[must_use]
pub fn order_output_ambiguity(
    ast: &Ast,
    key: Id<NameExpr>,
    definition: DerivedRelation,
    input_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
    let_names: &BTreeSet<String>,
) -> Option<Arc<Diagnostic>> {
    // ORDER BY has the same ambiguity checks and can always name the input.
    qualify_output_ambiguity(
        ast,
        key,
        definition,
        input_schema,
        let_expressions,
        let_names,
        None,
    )
}

/// Whether each output called `name` is the input field `qualified` itself, unchanged: then the
/// name has one meaning.
fn outputs_are_field(
    ast: &Ast,
    name: &str,
    qualified: &str,
    definition: DerivedRelation,
    input_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
) -> bool {
    (relation(ast, definition).select_items.iter())
        .filter(|&&item| _relation_projection_output_name(ast, item).as_deref() == Some(name))
        .all(|&item| {
            let (_, expression) = select_item(ast, item);
            if matches!(expression, Expr::WindowExpr(_)) {
                return false;
            }
            match let_value(ast, expression, input_schema, let_expressions) {
                Expr::NameExpr(id) => ast.get(id).name == *name,
                Expr::DottedNameExpr(id) => ast.get(id).parts.join(".") == qualified,
                _ => false,
            }
        })
}

/// py: `semantic/expressions.py:6719`
#[must_use]
pub fn qualify_output_ambiguity(
    ast: &Ast,
    key: Id<NameExpr>,
    definition: DerivedRelation,
    input_schema: &RowSchema,
    let_expressions: Option<&NameExprs>,
    let_names: &BTreeSet<String>,
    readable: Option<&RowSchema>,
) -> Option<Arc<Diagnostic>> {
    let name = &ast.get(key).name;
    if input_schema.is_unknown || let_names.contains(name) {
        return None;
    }
    let qualified = qualified_input(ast, name, definition, input_schema)?;
    if outputs_are_field(
        ast,
        name,
        &qualified,
        definition,
        input_schema,
        let_expressions,
    ) {
        return None;
    }
    let field = if input_schema.joined {
        &qualified
    } else {
        name
    };
    Some(order_output_ambiguity_diagnostic(
        ast,
        key,
        &qualified,
        readable.is_none_or(|readable| readable.fields.contains_key(field)),
    ))
}

/// py: `semantic/expressions.py:6763`
#[must_use]
pub fn order_output_ambiguity_diagnostic(
    ast: &Ast,
    key: Id<NameExpr>,
    qualified: &str,
    readable: bool,
) -> Arc<Diagnostic> {
    let node = ast.get(key);
    let remedy = if readable {
        format!("write {qualified}, or ")
    } else {
        String::new()
    };
    Arc::new(Diagnostic::new(
        "PIE-S2102",
        Severity::Error,
        format!(
            "Ambiguous field: {} is both the input field {qualified} and a SELECT output; {remedy}give the output another name",
            node.name
        ),
        _span_location(&node.span),
        None,
    ))
}

/// py: `semantic/expressions.py:6788` (sorted)
pub static _AGGREGATE_NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut names = SEMANTIC_AGGREGATE_NAMES.to_vec();
    names.sort_unstable();
    names.dedup();
    names
});
/// py: `semantic/expressions.py:6825`
pub const _GROUP_TEST_HABITS: &[(&str, &str)] = &[
    ("all", "all"),
    ("every", "all"),
    ("bool_and", "all"),
    ("any", "any"),
    ("bool_or", "any"),
];
/// Whether `outer` holds `inner`: one path, and `inner` starts and ends within `outer`.
pub fn encloses(outer: &Span, inner: &Span) -> bool {
    outer.path == inner.path
        && (outer.line, outer.column) <= (inner.line, inner.column)
        && (inner.end_line, inner.end_column) <= (outer.end_line, outer.end_column)
}

/// SQL function names near a Pietto name that they do not mean, and that Pietto has no
/// spelling for; they get no `near_name` guess. Each name of the four engines' catalogues
/// (PostgreSQL `pg_proc`, MySQL's help tables, DuckDB `duckdb_functions()`, SQLite's
/// `pragma_function_list`) that would get a guess of another meaning is here.
pub const _SQL_ONLY_NAMES: &[&str] = &[
    "bin",
    "date_eq",
    "date_ge",
    "date_gt",
    "date_in",
    "date_le",
    "date_lt",
    "date_mi",
    "date_mii",
    "date_ne",
    "date_out",
    "dow",
    "doy",
    "eomonth",
    "in",
    "inetand",
    "int2le",
    "int4le",
    "int8le",
    "ln",
    "locate",
    "log",
    "loread",
    "ltrim",
    "mad",
    "map",
    "millisecond",
    "pow",
    "power",
    "rand",
    "row",
    "rpad",
    "rtrim",
    "sem",
    "to_number",
    "wavg",
];

/// py: `semantic/expressions.py:6953`
#[must_use]
pub fn _unknown_function_diagnostic(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Id<CallExpr>,
    function_name: &str,
    cx: Option<&Infer<'_>>,
    value_types: Option<&TypeMap>,
) -> Arc<Diagnostic> {
    let row_schema = cx.map(|cx| cx.row_schema);
    let lower = pyvalue::unicode::lower(&PyStr::from(function_name));
    let Some(lowered) = lower.as_str() else {
        // Only suggest a spelling that can be represented in the source.
        return _call_diagnostic(
            ast,
            expression,
            "PIE-S2103",
            &format!("Unknown function: {function_name}"),
        );
    };
    let span = &ast.get(expression).span;
    let imports = shadows.imports(ast);
    // The defs the call's file declares, but not one whose body holds the call, which cannot call
    // itself, and those it imports.
    let own: Vec<&str> = (shadows.callables.iter())
        .filter(|(_, declared)| declared.path == span.path && !encloses(declared, span))
        .map(|(name, _)| name.as_str())
        .chain(imports.iter().filter_map(|(path, kind, name)| {
            (*kind == ModuleDeclarationKind::Def && *path == span.path).then_some(name.as_str())
        }))
        .collect();
    if lowered == "concat" && in_concat_file(shadows, ast, expression.raw()) {
        // The 0.1.7 hint, in a file whose own callable `concat` the call names.
        let message =
            format!("Unknown function: {function_name}; string concatenation is not supported yet");
        return _call_diagnostic(ast, expression, "PIE-S2103", &message);
    }
    let known = Operands {
        ast,
        row: row_schema,
        types: value_types,
        lets: cx.and_then(Infer::lets),
        names: cx.and_then(|cx| cx.bare_value_types),
        method_field: cx.and_then(|cx| cx.method_field),
        qualifier: cx.and_then(|cx| cx.field_qualifier),
        binder: binder_of(ast, expression),
        type_expansions: cx.and_then(|cx| cx.type_expansions),
    };
    let callee = python_words::callee(function_name, lowered, |text| known.reads(text));
    let way = known
        .way(expression, &callee, function_name, &own)
        // A constructor whose name the program takes for itself is no word of Python.
        .filter(|way| !way.text.starts_with(&format!("write `{function_name}(")))
        .or_else(|| known.method_way(expression, &callee, function_name, &own));
    let whole = way.as_ref().is_none_or(|way| way.whole);
    let (mut hint, call) = way.map_or((None, None), |way| (Some(way.text), way.call));
    let test = _GROUP_TEST_HABITS
        .iter()
        .find(|(name, _)| *name == lowered)
        .map(|&(_, test)| test);
    if let Some(test) = test {
        let argument = match ast.get(expression).arguments.as_slice() {
            [one] => Some(*one),
            _ => None,
        };
        // A joined row's keys are `binding.field`.
        let last = |name: &str| name.rsplit('.').next().map(str::to_owned);
        // `having` and `ensure` read the groups, which hold no field of their rows, and `having`
        // takes no generator.
        let groups = (known.qualifier).is_some_and(crate::semantic::window_stages::holds_groups);
        let read = argument.and_then(|argument| {
            let name = written_name(ast, argument)?;
            let typed = value_types.and_then(|types| types.get(&argument));
            (groups
                || row_schema.is_none_or(|row| {
                    row.is_unknown || row.fields.keys().any(|key| last(key) == last(&name))
                })
                || typed.is_some_and(|typed| typed.kind == ValueTypeKind::Known))
            .then_some(name)
        });
        // Such as a relation's name: no value of a row.
        let read = read.unwrap_or("x".to_owned());
        let counted = groups || known.over_join();
        let way = crate::semantic::aggregates::group_test(test, &read, known.lets, counted);
        hint = Some(match argument {
            Some(Expr::GeneratorExpr(id))
                if test == "all" && ast.get(id).source != [GROUP_SOURCE] =>
            {
                "`all` reads the rows of a group alone: write `not` before an `any` with the opposite test"
                    .to_owned()
            }
            // The generator stays as it is.
            Some(Expr::GeneratorExpr(_)) => near_name_hint(test),
            _ => format!("write `{way}`"),
        });
    }
    // A name that SQL knows and Pietto spells otherwise, or not at all, is no misspelling.
    if hint.is_none() && !_SQL_ONLY_NAMES.contains(&lowered) {
        let builtins = crate::semantic::catalog::BUILTIN_FUNCTIONS
            .keys()
            .map(String::as_str);
        hint = near_name(
            function_name,
            builtins
                .chain(
                    crate::semantic::catalog::SPECIAL_BUILTIN_FUNCTION_NAMES
                        .iter()
                        .copied(),
                )
                .chain(_AGGREGATE_NAMES.iter().copied())
                .chain(
                    crate::semantic::aggregates::GROUP_TEST_AGGREGATE_NAMES
                        .iter()
                        .copied(),
                )
                .chain(
                    crate::semantic::window_semantics::WINDOW_FUNCTION_NAMES
                        .iter()
                        .copied(),
                )
                .chain(own),
        )
        .map(near_name_hint);
    }
    if hint.is_none() && _AGGREGATE_NAMES.contains(&lowered) {
        hint = Some(format!("write `{lowered}(...)` in lowercase"));
    }
    let message = match &hint {
        None => format!("Unknown function: {function_name}"),
        Some(hint) => format!("Unknown function: {function_name}; {hint}"),
    };
    let diagnostic = _call_diagnostic(ast, expression, "PIE-S2103", &message);
    // The way is also the JSON suggestion, and what an editor writes where it is the same value.
    let Some(hint) = hint else {
        return diagnostic;
    };
    if !whole {
        return diagnostic;
    }
    let diagnostic = with_suggestion(diagnostic, hint);
    match call {
        Some(call) => diagnostic.with_fix(format!("Write {call}"), _span_location(span), call),
        None => diagnostic,
    }
}

/// The numbers of operands, the least and the most, that the built-in function `name` takes.
fn operand_counts(name: &str) -> (usize, usize) {
    match name {
        "now" => (0, 0),
        "coalesce" | "concat" => (2, usize::MAX),
        "grouping_id" => (1, usize::MAX),
        "nullif" | "same_value" | "months_between" | "date_trunc" => (2, 2),
        "instant" | "date_bin" => (2, 3),
        "round" => (1, 3),
        _ => {
            let signature = crate::semantic::catalog::BUILTIN_FUNCTIONS.get(name);
            let count = signature.map_or(1, |signature| signature.parameter_types.len());
            (count, count)
        }
    }
}

/// The way for `round(value, places)` of a Float or an Int, which `round` does not take: Python
/// rounds a Float to digits, and an Int to tens. No `places` are such that no message repeats.
pub(super) fn rounding_way(value: Option<String>, of: &str, places: Option<i32>) -> Option<String> {
    let mut operands = vec![value];
    let word = match (of, places) {
        ("Float", Some(places @ 1..=9)) => {
            operands.push(Some(format!("{}.0", 10_i64.pow(places.unsigned_abs()))));
            "round digits"
        }
        ("Int", Some(0..)) => "round whole",
        ("Int", places) => {
            let places = places.filter(|places| *places >= -9);
            operands.push(places.map(|places| 10_i64.pow(places.unsigned_abs()).to_string()));
            "round Int"
        }
        _ => return None,
    };
    python_words::way(Kind::Operator, word, "", &operands).map(|way| way.text)
}

/// Whether the rows of a call are a direct source's, or projected from one without
/// a JOIN. Projection keeps a field's definition even when the JOIN repeated it.
fn unjoined_input(ast: &Ast, call: Id<CallExpr>, shape: &ShapeDef) -> Option<bool> {
    let at = &ast.get(call).span;
    // The owning script follows its definitions in the arena. A later query can have
    // any number of nodes, and a project can check HAVING outside the original scope.
    let script = ast
        .ids_after(call.raw())
        .find_map(|id| ast.cast::<Script>(id))?;
    let mut reads = HashMap::new();
    let mut input = None;
    for &definition in &ast.get(script).definitions {
        let (name, span, from, joined) = match definition {
            Definition::QueryDef(id) => {
                let q = ast.get(id);
                (&q.name, &q.span, q.from_clause, !q.join_clauses.is_empty())
            }
            Definition::TableDef(id) => {
                let q = ast.get(id);
                (&q.name, &q.span, q.from_clause, !q.join_clauses.is_empty())
            }
            Definition::SourceDef(id) => {
                let source = ast.get(id);
                if source.shape_name.as_ref() == Some(&shape.name)
                    && reads.insert(&source.name, None).is_some()
                {
                    return None;
                }
                continue;
            }
            _ => continue,
        };
        let from = &ast.get(from).source_name;
        if encloses(span, at) && input.replace(name).is_some() {
            return None;
        }
        if reads.insert(name, Some((from, joined))).is_some() {
            return None;
        }
    }
    // Removing each step also ends a cycle without assigning it a key.
    let mut name = input?;
    let mut steps = 0;
    while let Some((from, joined)) = reads.remove(name)? {
        if joined {
            return None;
        }
        name = from;
        steps += 1;
    }
    Some(steps == 1)
}

/// The fields of `row` that are a `unique(...)` key of the shape of its field `value`, or of its
/// first field from a shape, none of which may be None; and whether `row` is all of a source's.
#[must_use]
pub fn unique_key(
    ast: &Ast,
    call: Id<CallExpr>,
    row: &RowSchema,
    value: Option<&str>,
) -> Option<(Vec<String>, bool)> {
    // A shape proves a key of one input only. A JOIN can repeat even its non-null keys.
    if row.joined {
        return None;
    }
    let fields = &row.fields;
    let named = value.and_then(|name| fields.get(name.rsplit('.').next()?));
    let declared = named
        .into_iter()
        .chain(fields.values())
        .find_map(|field| field.definition)?;
    // A shape follows its fields, however many it declares.
    let shape = ast
        .ids_after(declared.raw())
        .find_map(|raw| ast.cast::<ShapeDef>(raw))
        .map(|shape| ast.get(shape))
        .filter(|shape| shape.fields().contains(&declared))?;
    let key = shape.uniques().into_iter().find_map(|unique| {
        let names = ast.get(unique).field_names.iter().map(|name| {
            let read = fields.get(name)?;
            (ast.get(read.definition?).name == *name
                && read.nullability == EffectiveNullability::NonNull)
                .then(|| name.clone())
        });
        names.collect::<Option<Vec<_>>>()
    })?;
    Some((key, unjoined_input(ast, call, shape)?))
}

/// A reason alone when there is no type-correct call to suggest.
fn incomplete_way(mut text: String, rest: &[Option<String>]) -> python_words::Way {
    if !rest.is_empty() {
        text.push_str(&python_words::leaves_out(rest));
    }
    python_words::Way {
        text,
        call: None,
        whole: false,
    }
}

/// What the message of a refused word reads of its operands.
struct Operands<'a> {
    method_field: Option<MethodField<'a>>,
    ast: &'a Ast,
    row: Option<&'a RowSchema>,
    types: Option<&'a TypeMap>,
    lets: Option<&'a NameExprs>,
    names: Option<&'a NameTypes>,
    qualifier: Option<&'a str>,
    /// The name of a member in the generator over the group that holds the call.
    binder: Option<&'a str>,
    type_expansions: Option<&'a TypeExpansions>,
}

/// The binder of the generator over the group in which `call` reads a member, also as the receiver
/// of a method.
fn binder_of(ast: &Ast, call: Id<CallExpr>) -> Option<&str> {
    let call = ast.get(call);
    let arguments = (call.arguments.iter()).map(|&argument| as_written(ast, argument).raw());
    let member = std::iter::once(call.callee.raw())
        .chain(arguments)
        .find_map(|read| ast.member(read))?;
    match Expr::of(ast, member)? {
        Expr::DottedNameExpr(member) => ast.get(member).parts.first().map(String::as_str),
        _ => None,
    }
}

impl Operands<'_> {
    /// The operands of `call` as they were written, the receiver of `callee` first, and the type of
    /// the first one, empty where it is not known.
    fn of_call(
        &self,
        call: Id<CallExpr>,
        callee: &python_words::Callee,
    ) -> (Vec<Option<String>>, String) {
        let arguments = &self.ast.get(call).arguments;
        let of = match (&callee.receiver, arguments.first()) {
            (Some(receiver), _) => (self.field(receiver))
                .map(|field| self.type_name(&field))
                .or_else(|| {
                    let ty = self.names?.get(receiver)?;
                    (ty.kind == ValueTypeKind::Known).then(|| self.type_name(&ty.resolved_type))
                })
                .or_else(|| Some(self.name(*self.lets?.get(receiver)?)))
                .unwrap_or_default(),
            (None, Some(&argument)) => self.name(argument),
            (None, None) => String::new(),
        };
        let receiver = callee.receiver.clone().map(Some);
        let arguments = arguments.iter().map(|&argument| self.written(argument));
        (receiver.into_iter().chain(arguments).collect(), of)
    }

    /// The way of the call of `callee`, which is none of the `own` functions of its file.
    fn way(
        &self,
        call: Id<CallExpr>,
        callee: &python_words::Callee,
        name: &str,
        own: &[&str],
    ) -> Option<python_words::Way> {
        // Pietto's own name behind a value or a module is no word of another language.
        let own_name = name.rsplit_once('.').map_or("", |(_, method)| method);
        let is_own = is_builtin_function_name(own_name) || _AGGREGATE_NAMES.contains(&own_name);
        if callee.words.iter().any(|word| own.contains(&word.as_str())) {
            return None;
        }
        let arguments = &self.ast.get(call).arguments;
        let (mut written, of) = self.of_call(call, callee);
        // Both the table and the built-in method fallback must be able to use these values.
        let method = callee.words.last()?.as_str();
        let args = &arguments[usize::from(callee.receiver.is_none()).min(arguments.len())..];
        let deviation = matches!(
            method,
            "std"
                | "stdev"
                | "stddev"
                | "stddev_samp"
                | "stddev_pop"
                | "pstddev"
                | "pstdev"
                | "var"
                | "variance"
                | "var_samp"
                | "var_pop"
                | "pvariance"
        );
        let aggregate = match method {
            "mean" | "fmean" => "avg",
            "sum_if" | "sumif" => "sum",
            _ => method,
        };
        if let Some(Some(value)) = written.first()
            && (deviation
                || matches!(aggregate, "sum" | "avg")
                    && self.lets.is_some_and(|lets| lets.contains_key(value)))
        {
            if deviation && !of.is_empty() && !_NUMBER_NAMES.contains(&of.as_str()) {
                return Some(incomplete_way(
                    format!("`{method}` cannot aggregate a value of type {of}"),
                    &written[1..],
                ));
            }
            let allowed = match self.lets.and_then(|lets| lets.get(value)) {
                Some(&expr) => crate::semantic::aggregates::numeric_way(
                    self.ast, expr, self.lets, aggregate, &of,
                ),
                None => !deviation || self.field(value).is_some(),
            };
            if of.is_empty() || !allowed {
                return Some(incomplete_way(
                    format!(
                        "`{method}` needs a numeric field or a supported expression; select the value in one query and aggregate its field in another"
                    ),
                    &written[1..],
                ));
            }
        }
        let total = matches!(method, "accumulate" | "cumsum");
        let navigation = matches!(
            method,
            "shift" | "diff" | "pct_change" | "ffill" | "bfill" | "interpolate"
        );
        let mut literal_window = false;
        if (total || navigation)
            && let Some(Some(value)) = written.first()
        {
            let reads_row = match self
                .lets
                .and_then(|lets| lets.get(value).map(|expr| (lets, expr)))
            {
                Some((lets, &expr)) => {
                    crate::semantic::window_stages::reads_row(self.ast, expr, lets)
                }
                None => self.field(value).is_some(),
            };
            if total
                && (!reads_row
                    || !crate::semantic::aggregates::is_supported_sum_argument(
                        &_builtin_value_type(&of, EffectiveNullability::NonNull),
                    ))
            {
                return Some(incomplete_way(
                    format!("`{method}` needs a number or Duration from the row for a running sum"),
                    &written[1..],
                ));
            }
            if navigation && !reads_row && !of.is_empty() {
                literal_window = callee.receiver.is_none()
                    && arguments.first().is_some_and(|&expr| {
                        matches!(as_written(self.ast, expr), Expr::LiteralExpr(_))
                    })
                    && value != "None";
                if !literal_window {
                    return Some(incomplete_way(
                        format!(
                            "`{method}` needs a field or a value computed from the row for `lag` or `lead`"
                        ),
                        &written[1..],
                    ));
                }
            }
        }
        if navigation && of.is_empty() {
            if let Some(value) = written.first_mut() {
                *value = None;
            }
        } else if matches!(method, "diff" | "pct_change")
            && !_NUMBER_NAMES.contains(&of.as_str())
            && !(method == "diff" && times::arithmetic("-", &of, &of).is_some())
        {
            let needs = if method == "diff" {
                "two values that Pietto can subtract"
            } else {
                "two numbers that Pietto can divide"
            };
            return Some(incomplete_way(
                format!("`{method}` needs {needs}"),
                written.get(1..).unwrap_or_default(),
            ));
        }
        let text_arguments = match method {
            "startswith" | "endswith" | "removeprefix" | "regexp_like" | "regexp_matches" => 1,
            // A bare misspelling of a built-in only suggests its name.
            "starts_with" | "ends_with" | "contains" | "matches" if name.contains('.') => 1,
            "replace" if name.contains('.') => 2,
            _ if matches!(
                callee.words.first().map(String::as_str),
                Some("re.search" | "re.match" | "re.fullmatch")
            ) =>
            {
                1
            }
            _ => 0,
        };
        let mut untyped = false;
        if text_arguments != 0 {
            let types = args.iter().take(text_arguments).map(|&arg| self.name(arg));
            let types: Vec<String> = std::iter::once(of.clone()).chain(types).collect();
            if types
                .iter()
                .any(|name| !matches!(name.as_str(), "Text" | ""))
            {
                return Some(incomplete_way(
                    format!("`{method}` needs Text values"),
                    written.get(text_arguments + 1..).unwrap_or_default(),
                ));
            }
            // Not every clause knows the type of a receiver.
            untyped = types.iter().any(String::is_empty);
        }
        // Only a quoted character can fill a pad or be counted by the change of length.
        let not_character = |text: &mut String| {
            !text
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .is_some_and(|s| s.chars().count() == 1)
        };
        let way = callee.words.iter().find_map(|word| {
            // A sign can move under lpad, and lower does not fold case.
            let same = !matches!(word.as_str(), "zfill" | "casefold");
            let mut word = word.as_str();
            let mut operands = written.clone();
            if word == "strftime"
                && callee.receiver.is_none()
                && let [Expr::LiteralExpr(_), _, ..] = arguments[..]
            {
                // SQLite writes the format before the time.
                operands.swap(0, 1);
                operands[0].take_if(|time| !self.reads(time));
            }
            let mut rest = Vec::new();
            let mut note = "";
            let second = operands.get(1).cloned().flatten();
            let original = word;
            let wrong_type = || {
                incomplete_way(
                    format!("`{original}` cannot aggregate a value of type {of}"),
                    written.get(1..).unwrap_or_default(),
                )
            };
            if !of.is_empty() {
                let aggregate = match word {
                    "mean" | "fmean" => "avg",
                    "sum_if" | "sumif" => "sum",
                    _ => word,
                };
                if _AGGREGATE_NAMES.contains(&aggregate)
                    && !matches!(
                        (aggregate, of.as_str()),
                        ("min" | "max", "Text") | ("avg", "Bool")
                    )
                    && !(deviation && of == "Decimal")
                    && !crate::semantic::aggregates::is_supported_semantic_aggregate_argument(
                        aggregate,
                        &_builtin_value_type(&of, EffectiveNullability::NonNull),
                    )
                {
                    return Some(wrong_type());
                }
            }
            match word {
                "date" | "weekday" | "isoweekday" | "time" if of == "Instant" => {
                    word = "Instant calendar";
                }
                // A name of a month or a day, `day.strftime("%B")`.
                "strftime"
                    if second.as_deref().is_some_and(|format| {
                        ["%B", "%b", "%A", "%a"]
                            .iter()
                            .any(|name| format.contains(name))
                    }) =>
                {
                    word = "strftime name";
                }
                "count" => {
                    if let Some(text) = operands.get_mut(1) {
                        text.take_if(not_character);
                    }
                }
                // An axis is no value to order by.
                "arg_max" | "argmax" | "max_by" | "idxmax" | "arg_min" | "argmin" | "min_by"
                | "idxmin" => {
                    let two = second.as_deref().is_some_and(|value| self.reads(value));
                    rest = operands.split_off(operands.len().min(1 + usize::from(two)));
                }
                "removeprefix" if operands.len() > 1 => {
                    let start = second.as_deref().and_then(|prefix| {
                        let prefix = prefix.strip_prefix('"')?.strip_suffix('"')?;
                        Some((prefix.chars().count() + 1).to_string())
                    });
                    if start.is_none() {
                        operands[1] = None;
                    }
                    operands.insert(2, start);
                }
                // pandas reads a pattern in both; a plain text finds the same.
                "str.contains" | "str.count" => {
                    let plain = second.as_deref().is_some_and(|text| {
                        text.strip_prefix('"').is_some_and(|text| {
                            !text.contains([
                                '.', '^', '$', '*', '+', '?', '{', '}', '[', ']', '|', '(', ')',
                            ])
                        })
                    });
                    if plain || callee.receiver.is_none() {
                        return None;
                    }
                    if word == "str.count" {
                        word = "count pattern";
                    }
                }
                "shift" | "diff" | "pct_change" if operands.len() > 1 => {
                    let rows = args
                        .first()
                        .and_then(|&arg| constant_value(self.ast, arg)?.integer::<i64>());
                    let count = rows.and_then(i64::checked_abs);
                    if count.is_some_and(|n| {
                        !crate::semantic::emission_warnings::_INT32.contains(&i128::from(n))
                    }) {
                        note = " (not on PostgreSQL)";
                    }
                    let reader = if rows.is_some_and(|n| n < 0) {
                        "lead"
                    } else {
                        "lag"
                    };
                    operands[1] = count.map(|n| n.to_string());
                    operands.insert(2, Some(reader.to_owned()));
                }
                "clip" if operands.len() > 1 => {
                    rest = operands.split_off(operands.len().min(3));
                    if of.is_empty() || operands[0].as_deref() == Some("None") {
                        operands[0] = None;
                    } else {
                        for (&arg, written) in args.iter().zip(&operands[1..]) {
                            if let Some(bound) = written.as_deref().filter(|s| *s != "None")
                                && let Some(reason) = self.clip_bound(&of, arg, bound)
                            {
                                return Some(incomplete_way(reason, &rest));
                            }
                        }
                    }
                    if operands.get(2).and_then(Option::as_deref) == Some("None") {
                        operands.pop();
                    }
                    if second.as_deref() == Some("None") {
                        operands.remove(1);
                        if operands.len() == 1 {
                            return Some(incomplete_way(
                                "neither bound is set, so there is nothing to clip".to_owned(),
                                &rest,
                            ));
                        }
                        word = "clip upper";
                    }
                }
                "np.where" | "where" | "iif" => {
                    if let (Some(&test), Some(first)) = (arguments.first(), operands.first_mut()) {
                        *first = self.test(test);
                    }
                }
                "count_if" | "countif" | "sum_if" | "sumif" => {
                    let at = usize::from(word.starts_with("sum"));
                    if callee.receiver.is_some()
                        || matches!(arguments[..], [Expr::GeneratorExpr(_)])
                    {
                        word = "count_if for";
                    } else if let (Some(&test), Some(operand)) =
                        (arguments.get(at), operands.get_mut(at))
                    {
                        *operand = self.test(test);
                    }
                }
                // `coalesce` takes no other type beside the value.
                "fillna" | "ifnull" | "isnull" | "nvl" if operands.len() == 2 => {
                    let given = arguments.last().map(|&argument| self.name(argument));
                    let given = given.unwrap_or_default();
                    let literal = arguments.last().is_some_and(|&arg| {
                        written_number(self.ast, as_written(self.ast, arg)).is_some()
                    });
                    if !of.is_empty() && !given.is_empty() && !beside(&of, &given, literal) {
                        operands[1] = None;
                    }
                }
                // `round` takes the digits as a literal.
                "trunc" | "truncate" if operands.len() == 2 => {
                    operands[1].take_if(|digits| {
                        !(digits.parse::<i8>()).is_ok_and(|digits| (-30..=30).contains(&digits))
                    });
                }
                "pow" | "math.pow" if operands.len() == 2 => {
                    let product = (operands.first().and_then(Option::as_deref))
                        .zip(second.as_deref())
                        .and_then(|(factor, power)| python_words::product(factor, power));
                    if let Some(product) = product {
                        word = "pow product";
                        operands = vec![Some(product)];
                    } else if let Some(factor) = operands.first_mut() {
                        factor.take_if(|factor| !self.reads(factor));
                    }
                }
                // `heapq.nlargest(3, m)`, and `m.nlargest(3)` and `ev.nlargest(3, "m")` of pandas.
                "nlargest"
                    if callee
                        .receiver
                        .as_ref()
                        .is_none_or(|value| !self.reads(value)) =>
                {
                    // Put the column first. The order has no place for a count or a tie policy.
                    let table = callee.receiver.is_some();
                    let mut args = operands.into_iter().skip(usize::from(table));
                    let count = args.next();
                    let key = args.next().flatten();
                    let key = if table {
                        key.map(|column| column.trim_matches('"').to_owned())
                    } else {
                        key
                    };
                    operands = vec![key.filter(|value| self.reads(value))];
                    operands.extend(count);
                    operands.extend(args);
                }
                "rolling" if operands.len() > 1 => {
                    rest = operands.split_off(2);
                    operands[1] = second
                        .and_then(|width| width.parse::<u32>().ok()?.checked_sub(1))
                        .map(|count| count.to_string());
                }
                "zfill" | "rjust" | "center" | "ljust" => {
                    // `lpad` fills with one character.
                    if word == "zfill" {
                        rest = operands.split_off(operands.len().min(2));
                    } else if let Some(fill) = operands.get_mut(2) {
                        fill.take_if(not_character);
                    }
                    let field = second.is_some_and(|width| self.reads(&width))
                        && arguments
                            .get(usize::from(callee.receiver.is_none()))
                            .is_some_and(|&width| self.name(width) == "Int");
                    if field && matches!(word, "zfill" | "rjust") {
                        if word == "zfill" {
                            operands.insert(2, Some("\"0\"".to_owned()));
                            note = ", for a text without a sign";
                        }
                        word = "pad to field";
                    } else if let Some(width) = operands.get_mut(1) {
                        let count = width.as_deref().and_then(|n| n.parse::<i128>().ok());
                        match count {
                            Some(n)
                                if n >= 0
                                    && crate::semantic::emission_warnings::_INT32.contains(&n) =>
                            {
                                // sqlite_render::padding expands a literal prefix up to 256.
                                if n > 256 {
                                    note = " (not on SQLite)";
                                }
                            }
                            _ => *width = None,
                        }
                    }
                }
                _ if deviation => {
                    self.floated(&mut operands, &of);
                }
                _ => {}
            }
            let value = operands.iter().flatten().find(|value| self.reads(value));
            let (key, source) = if python_words::WORDS
                .iter()
                .any(|row| row.words.contains(&word) && row.text.contains("{key"))
            {
                self.key(call, value.map(String::as_str))
            } else {
                Default::default()
            };
            let computed =
                crate::semantic::aggregates::computed_lets(self.ast, &operands, self.lets);
            let order = python_words::Order {
                key: &key,
                source,
                joined: self.over_join(),
                computed: &computed,
            };
            let way = |kind| python_words::ordered_way(kind, word, &of, &operands, order);
            let method = callee.receiver.as_ref().and_then(|_| way(Kind::Method));
            let call = || (!is_own || word != own_name).then(|| way(Kind::Call))?;
            let mut way = method.or_else(call)?;
            if literal_window {
                way.text.push_str(" (in projects only on DuckDB)");
            } else if navigation && matches!(of.as_str(), "UUID" | "Bytes") {
                way.text.push_str(" (not on DuckDB or SQLite)");
            }
            way.text.push_str(note);
            if !same {
                way.call = None;
            }
            if !rest.is_empty() {
                way.text.push_str(&python_words::leaves_out(&rest));
                way.call = None;
            }
            Some(way)
        });
        if !untyped {
            return way;
        }
        let way = way.or_else(|| self.method_way(call, callee, name, own))?;
        Some(incomplete_way(format!("for Text values {}", way.text), &[]))
    }

    /// A missing pandas threshold keeps the value. SQL min and max would lose it.
    fn clip_bound(&self, of: &str, arg: Expr, bound: &str) -> Option<String> {
        let given = self.name(arg);
        let literal = written_number(self.ast, as_written(self.ast, arg)).is_some();
        if given.is_empty() || !beside(of, &given, literal) {
            return Some(format!(
                "the clip bound `{bound}` needs the same comparable type as the value"
            ));
        }
        if literal && given == "Int" && bound.parse::<i64>().is_err() {
            return Some(format!(
                "the clip bound `{bound}` is outside the range of Int"
            ));
        }
        let known = self.types.and_then(|types| types.get(&arg));
        if !known.is_some_and(|ty| {
            ty.kind == ValueTypeKind::Known && ty.nullability == EffectiveNullability::NonNull
        }) {
            return Some(format!(
                "where the clip bound `{bound}` is None, pandas keeps the value; test the bound before applying it"
            ));
        }
        None
    }

    /// An Int or a Decimal in the place of the Float that a deviation or a variance takes on each
    /// target that has them.
    fn floated(&self, operands: &mut [Option<String>], of: &str) {
        if let (Some(Some(first)), "Int" | "Decimal") = (operands.first_mut(), of) {
            *first = format!("Float({first})");
        }
    }

    /// The way for `name`, such as `email.lower` and `np.abs`, which writes a function as a method
    /// or behind a module: the function is built in or one of the file's `own`.
    fn method_way(
        &self,
        call: Id<CallExpr>,
        callee: &python_words::Callee,
        name: &str,
        own: &[&str],
    ) -> Option<python_words::Way> {
        let (_, method) = name.rsplit_once('.')?;
        let (mut operands, of) = self.of_call(call, callee);
        let (least, mut most) = if own.contains(&method) {
            (0, usize::MAX)
        } else if _AGGREGATE_NAMES.contains(&method) {
            match method {
                "quantile" => (2, 2),
                "count_distinct" => (1, usize::MAX),
                // An axis or a second value is none of the aggregate's.
                _ => (1, 1),
            }
        } else if is_builtin_function_name(method) {
            operand_counts(method)
        } else {
            return None;
        };
        if operands.is_empty() && least > 0 {
            return None;
        }
        let mut note = "";
        let value = operands.iter().flatten().find(|value| self.reads(value));
        let (key, source) = if matches!(method, "max" | "min" | "first" | "last" | "string_agg") {
            self.key(call, value.map(String::as_str))
        } else {
            Default::default()
        };
        let computed = crate::semantic::aggregates::computed_lets(self.ast, &operands, self.lets);
        let order = python_words::Order {
            key: &key,
            source,
            joined: self.over_join(),
            computed: &computed,
        };
        if !own.contains(&method) {
            // What the function itself refuses has the way of its own message.
            let word = match (method, of.as_str()) {
                ("max", "Text") => "max Text",
                ("min", "Text") => "min Text",
                ("avg", "Bool") => "avg Bool",
                ("sign", "Float") => "sign Float",
                ("replace", _) if operands.len() == 4 => "replace count",
                _ => "",
            };
            if !word.is_empty() {
                let way = python_words::ordered_way(Kind::Operator, word, "", &operands, order)?;
                return Some(python_words::Way { call: None, ..way });
            }
            match method {
                "string_agg" | "first" | "last" => {
                    let (kind, word) = match method {
                        "string_agg" => (Kind::Call, "group_concat"),
                        word => (Kind::Method, word),
                    };
                    return python_words::ordered_way(kind, word, "", &operands, order);
                }
                "round" if matches!(of.as_str(), "Int" | "Float") => {
                    let places = match operands.get(1) {
                        Some(places) => places.as_deref().and_then(|places| places.parse().ok()),
                        None => Some(0),
                    };
                    if of == "Float" && places == Some(0) && operands.len() > 1 {
                        operands.remove(1);
                    }
                    if (operands.len() > 1 || of == "Int")
                        && let Some(mut text) =
                            rounding_way(operands.first().cloned().flatten(), &of, places)
                    {
                        if operands.len() > 2 {
                            text.push_str(&python_words::leaves_out(&operands[2..]));
                        }
                        let whole = python_words::suggestion(&text).is_some();
                        let call = None;
                        return Some(python_words::Way { text, call, whole });
                    }
                    most = 1;
                    note = " (not on SQLite)";
                }
                "stddev" | "variance" | "pstdev" | "pvariance" => {
                    self.floated(&mut operands, &of);
                    note = " (not on SQLite)";
                }
                "matches" | "now" => note = " (not on SQLite)",
                "count_distinct" if operands.len() > 1 => note = " (not on SQLite)",
                // The unit stands before the time.
                "date_trunc" | "date_bin" if callee.receiver.is_some() && operands.len() == 2 => {
                    operands.reverse();
                }
                _ => {}
            }
        }
        let rest = operands.split_off(operands.len().min(most));
        operands.resize(operands.len().max(least), None);
        let named = operands.iter().all(Option::is_some);
        let whole = rest.is_empty() && named;
        let operands: Vec<_> = (operands.into_iter())
            .map(|operand| operand.unwrap_or("...".to_owned()))
            .collect();
        let call = format!("{method}({})", operands.join(", "));
        let mut text = format!("write `{call}`{note}");
        if !rest.is_empty() {
            text.push_str(&python_words::leaves_out(&rest));
        }
        Some(python_words::Way {
            text,
            call: whole.then_some(call),
            whole: named,
        })
    }

    /// Whether the row is one of a JOIN: a project looks its fields up in the inputs.
    fn over_join(&self) -> bool {
        self.method_field.is_some() || self.row.is_some_and(|row| row.joined)
    }

    /// [`unique_key`] of the row, whose field or `let` is `value`.
    fn key(&self, call: Id<CallExpr>, value: Option<&str>) -> (Vec<String>, bool) {
        self.row
            .and_then(|row| unique_key(self.ast, call, row, value))
            .unwrap_or_default()
    }

    /// Whether `name` is a value of the row or of a `let`.
    fn reads(&self, name: &str) -> bool {
        self.field(name).is_some() || self.lets.is_some_and(|lets| lets.contains_key(name))
    }

    /// The field that `name` reads, alone, behind the name of its relation or as a member `o.f`.
    fn field(&self, name: &str) -> Option<Arc<ResolvedType>> {
        let name = match name.split_once('.') {
            Some((binder, field)) if self.binder == Some(binder) && !field.contains('.') => field,
            _ => name,
        };
        if let Some(lookup) = self.method_field {
            return lookup(name);
        }
        let row = self.row?;
        let field = match name.split_once('.') {
            None => bare_field(row, name)?,
            Some(_) if row.joined => row.fields.get(name)?.clone(),
            Some((source, field)) if self.qualifier.is_none_or(|q| q == source) => {
                row.fields.get(field)?.clone()
            }
            _ => return None,
        };
        Some(Arc::clone(&field.resolved_type))
    }

    /// The name of the type of `expression`, empty where it is not known.
    fn name(&self, expression: Expr) -> String {
        let read = match expression {
            Expr::NameExpr(id) => self.field(&self.ast.get(id).name),
            Expr::DottedNameExpr(id) => self.field(&self.ast.get(id).parts.join(".")),
            Expr::LiteralExpr(id) if matches!(self.ast.get(id).value, LiteralValue::Str(_)) => {
                return "Text".to_owned();
            }
            _ => None,
        };
        let typed = self.types.and_then(|types| types.get(&expression));
        typed
            .filter(|value_type| value_type.kind == ValueTypeKind::Known)
            .map(|value_type| &value_type.resolved_type)
            .or(read.as_ref())
            .map(|resolved| self.type_name(resolved))
            .unwrap_or_default()
    }

    /// The name of the type `resolved`, or of the type that its alias, which can name another one,
    /// stands for; empty for one that is not known.
    fn type_name(&self, resolved: &ResolvedType) -> String {
        if resolved.kind == TypeKind::Unknown {
            return String::new();
        }
        let alias = (resolved.definition).and_then(|id| self.ast.cast::<TypeDef>(id));
        let Some(alias) = alias else {
            return resolved.name.clone();
        };
        let base = self.ast.get(alias).base;
        (self.type_expansions.and_then(|types| types.get(&base))).map_or_else(
            || self.ast.get(base).name.clone(),
            |canonical| self.type_name(canonical),
        )
    }

    /// `expression` as it was written, if it is a name or a literal.
    fn written(&self, expression: Expr) -> Option<String> {
        written_operand(self.ast, expression)
    }

    /// The test `expression` as it was written, if it is a name or compares two operands.
    fn test(&self, expression: Expr) -> Option<String> {
        written_comparison(self.ast, expression).or_else(|| {
            // A value that is no Bool is no test.
            (self.written(expression))
                .filter(|_| matches!(self.name(expression).as_str(), "Bool" | ""))
        })
    }
}

/// The way for `operand`, a value of a known type that is no Bool, where a condition stands.
#[must_use]
pub fn condition_way(
    ast: &Ast,
    operand: Expr,
    value_type: &Arc<ValueType>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<String> {
    if value_type.kind == ValueTypeKind::Unknown {
        return None;
    }
    let of = _canonical_value_type(ast, value_type, type_expansions, false);
    let name = written_name(ast, operand);
    let way = python_words::way(Kind::Operator, "condition", &of.resolved_type.name, &[name])?;
    Some(way.text)
}

/// [`condition_way`] in a message that stands at the operator, and so names the `operand`.
#[must_use]
pub(super) fn operand_condition_way(
    ast: &Ast,
    operand: Expr,
    value_type: &Arc<ValueType>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<String> {
    let way = condition_way(ast, operand, value_type, type_expansions)?;
    Some(match written_name(ast, operand) {
        Some(name) => format!("{way} for `{name}`"),
        None => way,
    })
}

/// The way for `a or b` and `a and b` over a value that is no Bool: Python's `or` gives the first
/// value that is true.
#[must_use]
pub fn junction_way(
    ast: &Ast,
    operator: &str,
    operands: [(Expr, &Arc<ValueType>); 2],
    type_expansions: Option<&TypeExpansions>,
) -> Option<String> {
    let known = operands.map(|(_, value_type)| {
        (value_type.kind != ValueTypeKind::Unknown)
            .then(|| _canonical_value_type(ast, value_type, type_expansions, false))
    });
    let [left, right] = [0, 1].map(|side| {
        let known = known[side].as_ref();
        known.map(|value_type| value_type.resolved_type.name.as_str())
    });
    let written = operands.map(|(operand, _)| written_operand(ast, operand));
    if let Some(way) = second_value_way(ast, operator, operands.map(|(operand, _)| operand)) {
        return Some(way);
    }
    if let ("or", Some(left), Some(right)) = (operator, left, right)
        && left != "Bool"
        && right != "Bool"
    {
        let literal = written_name(ast, operands[1].0).is_none() && written[1].is_some();
        let mut written = written;
        if !beside(left, right, literal) {
            // A Float beside an exact number needs the other one as a Float; no value of another
            // type stands for one.
            let side = usize::from(left == "Float");
            if ![left, right].contains(&"Float") || !is_exact([left, right][side]) {
                return None;
            }
            written[side] = written[side].take().map(|text| format!("Float({text})"));
        }
        return python_words::way(Kind::Operator, "or", left, &written).map(|way| way.text);
    }
    let (operand, value_type) = (operands.into_iter().zip([left, right]))
        .find(|(_, name)| name.is_some_and(|name| name != "Bool"))?
        .0;
    // A literal beside a test has no test that is worth a name.
    let literal = written_name(ast, operand).is_none() && written_operand(ast, operand).is_some();
    (!literal).then(|| operand_condition_way(ast, operand, value_type, type_expansions))?
}

fn is_exact(name: &str) -> bool {
    matches!(name, "Int" | "Decimal")
}

/// Whether `coalesce` takes a value of the type `right`, a `literal` or not, beside one of the type
/// `left`: one type, exact numbers, and a number literal beside each number.
fn beside(left: &str, right: &str, literal: bool) -> bool {
    left == right
        || is_exact(right) && (is_exact(left) || literal && left == "Float")
        || literal && right == "Float" && is_exact(left)
}

/// The way for `kind == "a" or "b"` and `kind != "a" and "b"`, whose literal is a second value of
/// the comparison beside it.
fn second_value_way(ast: &Ast, operator: &str, operands: [Expr; 2]) -> Option<String> {
    let (Expr::ComparisonExpr(id), value) = (match operands {
        [left @ Expr::ComparisonExpr(_), right] => (left, right),
        [left, right] => (right, left),
    }) else {
        return None;
    };
    let node = ast.get(id);
    let word = match (operator, node.operator.as_str()) {
        ("or", "==") => "second value",
        ("and", "!=") => "not second value",
        _ => return None,
    };
    let (field, first) = match written_name(ast, node.left) {
        Some(field) => (field, node.right),
        None => (written_name(ast, node.right)?, node.left),
    };
    let literal = |operand| match written_name(ast, operand) {
        None => written_operand(ast, operand),
        Some(_) => None,
    };
    let mut values = [literal(first)?, literal(value)?];
    if values[0].starts_with('"') != values[1].starts_with('"') {
        return None;
    }
    if matches!(operands[1], Expr::ComparisonExpr(_)) {
        values.reverse();
    }
    let operands = [Some(field), Some(values.join(", "))];
    python_words::way(Kind::Operator, word, "", &operands).map(|way| way.text)
}

/// The way for a Text times an Int, which repeats the text in Python.
pub(super) fn repeated_text_way(ast: &Ast, operands: [(Expr, &str); 2]) -> Option<String> {
    let [(left, one), (right, two)] = operands;
    let (text, count) = match (one, two) {
        ("Text", "Int") => (left, right),
        ("Int", "Text") => (right, left),
        _ => return None,
    };
    let count = match count {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::Int(count) => count.decimal_unlimited().parse::<usize>().ok(),
            _ => None,
        },
        _ => None,
    };
    let text = written_operand(ast, text);
    let (word, operand) = match count.filter(|count| (2..=5).contains(count)) {
        Some(count) => {
            let copy = text.unwrap_or("...".to_owned());
            ("* text", Some(vec![copy; count].join(", ")))
        }
        None => ("* text often", text),
    };
    python_words::way(Kind::Operator, word, "", &[operand]).map(|way| way.text)
}

/// The way for the read `parts` of no field: `len(group)` of Python, and `ts.year` and `ts.dt.year`
/// of a Date or a Timestamp, whose type `typed` gives for the parts before the last one.
#[must_use]
pub fn read_way(parts: &[String], typed: impl Fn(&[String]) -> Option<String>) -> Option<String> {
    if parts == ["group"] {
        return python_words::way(Kind::Operator, "len group", "", &[]).map(|way| way.text);
    }
    let (part, receiver) = parts.split_last()?;
    let (function, timed) = match part.as_str() {
        part @ ("year" | "quarter" | "month" | "day") => (part, false),
        "weekday" | "dayofweek" | "day_of_week" => ("weekday", false),
        "dayofyear" | "day_of_year" => ("day_of_year", false),
        "week" => ("iso_week", false),
        part @ ("hour" | "minute" | "second" | "microsecond") => (part, true),
        "date" => ("date_of", true),
        _ => return None,
    };
    let read = |receiver: &[String]| match typed(receiver)?.as_str() {
        "Timestamp" => Some(()),
        "Date" if !timed => Some(()),
        _ => None,
    };
    let receiver = match receiver.split_last() {
        Some((dt, rest)) if dt == "dt" && read(rest).is_some() => rest,
        _ => read(receiver).map(|()| receiver)?,
    };
    let operands = [Some(receiver.join(".")), Some(function.to_owned())];
    python_words::way(Kind::Operator, "calendar part", "", &operands).map(|way| way.text)
}

/// `expression` as it was written, if it is a name.
pub(crate) fn written_name(ast: &Ast, expression: Expr) -> Option<String> {
    let name = matches!(
        as_read(ast, expression),
        Expr::NameExpr(_) | Expr::DottedNameExpr(_)
    );
    name.then(|| written_operand(ast, expression))?
}

/// `expression` as it was written, if it is a name or a literal that a message can repeat.
pub(crate) fn written_operand(ast: &Ast, expression: Expr) -> Option<String> {
    match as_read(ast, expression) {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => Some(ast.get(id).parts.join(".")),
        literal @ Expr::LiteralExpr(id) if stands_there(ast, literal) => match &ast.get(id).value {
            LiteralValue::Int(value) => Some(value.decimal_unlimited()),
            LiteralValue::Decimal(value) => Some(value.format_f()),
            LiteralValue::Str(text) => python_words::text_literal(text),
            LiteralValue::Bool(true) => Some("True".to_owned()),
            LiteralValue::Bool(false) => Some("False".to_owned()),
            LiteralValue::None => Some("None".to_owned()),
            _ => None,
        }
        .filter(|text| text.len() <= 42),
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
            let operand = ast.get(id).operand;
            matches!(operand, Expr::LiteralExpr(_))
                .then(|| written_operand(ast, operand))?
                .map(|number| format!("-{number}"))
        }
        _ => None,
    }
}

/// `expression` as it was written, if it compares two operands that a message can repeat.
pub(crate) fn written_comparison(ast: &Ast, expression: Expr) -> Option<String> {
    let Expr::ComparisonExpr(id) = expression else {
        return None;
    };
    let node = ast.get(id);
    let (left, right) = (
        written_operand(ast, node.left)?,
        written_operand(ast, node.right)?,
    );
    Some(format!("{left} {} {right}", node.operator))
}
