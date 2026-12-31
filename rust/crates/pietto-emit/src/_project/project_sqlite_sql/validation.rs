//! Validate the SQLite statement and its expression graph before rendering.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// The test of a JOIN reads rows of the inputs that it joins, up to `alias`, and what its own
/// subqueries read, the inputs from `outer` on, which `nested_hold` keeps to them.
#[must_use]
pub fn _on_holds(on: &SQLiteExpression, alias: i64, outer: i64) -> bool {
    match on {
        E::SQLiteColumn(n) => n.input <= alias || n.input >= outer,
        E::SQLiteAggregate(_) | E::SQLiteWindow(_) => false,
        _ => (_children(on).iter()).all(|child| _on_holds(child, alias, outer)),
    }
}

fn contains_column(inputs: &[&[String]], column: &SQLiteColumn) -> bool {
    usize::try_from(column.input)
        .ok()
        .and_then(|input| inputs.get(input))
        .is_some_and(|fields| usize::try_from(column.field).is_ok_and(|n| n < fields.len()))
}

/// A test of an asof JOIN compares a field of an earlier input with one of the input `alias`,
/// and compares bytes where the field is text.
fn latest_holds(
    inputs: &[&[String]],
    test: &SQLiteMatch,
    alias: i64,
    text_fields: &BTreeSet<(i64, i64)>,
) -> bool {
    let reads = |column: &SQLiteColumn| {
        contains_column(inputs, column)
            && test.collate == text_fields.contains(&(column.input, column.field))
    };
    (0..alias).contains(&test.earlier.input)
        && test.joined.input == alias
        && reads(&test.earlier)
        && reads(&test.joined)
}

/// Whether the statement keeps the rules of its tree, where `text_fields` holds the text columns
/// of each SELECT in rendering order.
///
/// py: `_project/project_sqlite_sql.py:528`
#[must_use]
pub fn ast_rules_hold(
    ast: &SQLiteSelect,
    labels: &[String],
    text_fields: &[BTreeSet<(i64, i64)>],
    text_parameters: &BTreeSet<i64>,
) -> bool {
    let names = |select: &SQLiteSelect| -> Vec<String> {
        (0..select.results.len()).map(positional).collect()
    };
    let mut read = BTreeSet::new();
    let mut last_parameter = 0;
    let holds = ast
        .selects()
        .zip(text_fields)
        .enumerate()
        .all(|(n, (select, fields))| {
            let nested = n < ast.relations.len();
            let inputs = select.inputs();
            let inner_labels = nested.then(|| names(select));
            // A SELECT reads only the relations before it, under the names of their columns.
            // Only an operand of a set operation has a column of NULL alone.
            (!nested || select.relations.is_empty())
                && (nested || !select.results.iter().any(|result| is_null(&result.value)))
                && select.reads.iter().all(|(alias, relation)| {
                    read.insert(*relation);
                    *relation < n
                        && !select.values.contains_key(alias)
                        && inputs.get(*alias).is_some_and(|columns| {
                            *columns == names(&ast.relations[*relation].select).as_slice()
                        })
                })
                && select_holds(
                    select,
                    &inputs,
                    inner_labels.as_deref().unwrap_or(labels),
                    fields,
                    text_parameters,
                    &mut last_parameter,
                )
        });
    if !holds || text_fields.len() != ast.relations.len() + 1 || read.len() != ast.relations.len() {
        return false;
    }
    let materialized = stored(ast);
    let [once, joined] = fences(ast);
    materialized == once
        && (ast.relations.iter().map(|relation| relation.joins_one)).eq(joined)
        && totals_hold(ast)
        && (ast.relations.iter().map(|relation| &relation.cast)).eq(&casts(ast, &materialized))
}

/// Whether each relation writes the text of the totals that only result columns show and of
/// nothing else, and each column that reads such a text, and no other, is known as one.
fn totals_hold(ast: &SQLiteSelect) -> bool {
    let texts = texts(ast);
    let written = ast.relations.iter().enumerate().all(|(n, relation)| {
        (relation.select.results.iter().enumerate())
            .all(|(i, result)| result.decimal == texts.get(&(n, i)).copied())
    });
    written
        && ast.selects().all(|select| {
            let mut open = select.roots();
            open.extend(select.set.iter().flat_map(SQLiteSet::values).cloned());
            while let Some(node) = open.pop() {
                if let E::SQLiteColumn(column) = &node
                    && let Some(read) = select.relation_column(column)
                    && column.units != texts.get(&read).map(|text| (Storage::Text, text.shown))
                {
                    return false;
                }
                open.extend(_children(&node));
            }
            true
        })
}

/// `ast_rules_hold` for a SELECT that reads a set operation: it has no other clause, each operand
/// gives every column a value of its own input, and the operation compares text by its bytes.
fn set_holds(
    ast: &SQLiteSelect,
    inputs: &[&[String]],
    set: &SQLiteSet,
    text_fields: &BTreeSet<(i64, i64)>,
) -> bool {
    if set.operation == SetOperationKind::RecursiveUnion {
        let [seed, edges] = set.operands.as_slice() else {
            return false;
        };
        let Some(width) = pietto_ast::syntax_admission::recursive_width(set.columns.len()) else {
            return false;
        };
        let is_column = |value: &SQLiteExpression| matches!(value, E::SQLiteColumn(_));
        if set.all
            || set.columns.iter().any(|c| c.zero)
            || seed.values.len() != set.columns.len()
            || edges.values.len() != set.columns.len()
            || !seed.values.iter().take(width).all(is_column)
            || !seed.values.iter().skip(width).take(width).all(is_null)
            || seed
                .values
                .get(2 * width)
                .is_some_and(|value| !is_column(value))
            || set
                .columns
                .get(2 * width)
                .is_some_and(|column| column.collate)
            || !edges.values.iter().all(is_column)
            || !set
                .columns
                .iter()
                .take(width)
                .zip(set.columns.iter().skip(width))
                .all(|(v, k)| v.collate == k.collate)
        {
            return false;
        }
    }
    let bare = ast.table.is_empty()
        && !ast.values.contains_key(&0)
        && !ast.reads.contains_key(&0)
        && ast.joins.is_empty()
        && ast.r#where.is_none()
        && ast.group_by.is_empty()
        && ast.having.is_none()
        && ast.qualify.is_none()
        && ast.distinct.is_none()
        && ast.order_by.is_empty()
        && ast.limit.is_none()
        && ast.float_keys.is_empty()
        && ast.float_picks.is_empty();
    let one = |value: &SQLiteExpression| {
        matches!(value, E::SQLiteLiteral(n)
            if matches!(&n.value, LiteralValue::Int(n) if n.decimal_unlimited() == "1"))
    };
    let written = |field: i64| (set.columns.iter()).any(|own| count(own.position) == field);
    let shown = ast.results.iter().all(|result| {
        !result.collate
            && match &result.value {
                E::SQLiteColumn(n) => n.input == 0 && n.units.is_none() && written(n.field),
                value => ast.results.len() == 1 && one(value),
            }
    });
    let named = inputs[0].iter().enumerate();
    bare && shown
        && named.clone().all(|(at, name)| *name == positional(at))
        && (2..=COMPOUND).contains(&set.operands.len())
        && set.operands.len() == ast.nested.len()
        && !set.columns.is_empty()
        && set.columns.is_sorted_by(|a, b| a.position < b.position)
        && set.columns.iter().all(|own| own.position < inputs[0].len())
        && (set.operands.iter().zip(1..)).all(|(operand, alias)| {
            operand.values.len() == set.columns.len()
                && (operand.values.iter().zip(&set.columns)).all(|(value, own)| {
                    let column = match value {
                        E::SQLiteDecimal(n) if !n.counted && recipe_holds(n) => &n.operands[0],
                        E::SQLiteScaled(n) => &n.operand,
                        value => value,
                    };
                    match column {
                        E::SQLiteColumn(n) => {
                            let text = text_fields.contains(&(n.input, n.field));
                            n.input == count(alias)
                                && contains_column(inputs, n)
                                && own.collate == (set.compares() && text)
                                && (!own.zero || set.compares() && !text)
                        }
                        value if is_null(value) => own.collate <= set.compares(),
                        value => !set.compares() && set.columns.len() == 1 && one(value),
                    }
                })
        })
}

/// Check one SELECT, sharing the parameter sequence across the statement in rendering order.
fn select_holds(
    ast: &SQLiteSelect,
    inputs: &[&[String]],
    labels: &[String],
    text_fields: &BTreeSet<(i64, i64)>,
    text_parameters: &BTreeSet<i64>,
    last_parameter: &mut i64,
) -> bool {
    for (alias, rows) in &ast.values {
        let Some(columns) = inputs.get(*alias) else {
            return false;
        };
        if rows.is_empty()
            || columns.is_empty()
            || columns
                .iter()
                .enumerate()
                .any(|(i, c)| *c != format!("column{}", i + 1))
            || rows.iter().any(|row| {
                row.len() != columns.len() || row.iter().any(|lit| cell(&lit.value).is_none())
            })
        {
            return false;
        }
    }
    let outer = count(1 + ast.joins.len());
    if !ast
        .joins
        .iter()
        .zip(1..)
        .all(
            |(join, alias)| match (join.kind.as_str(), &join.on, &join.latest[..]) {
                ("CROSS", None, []) => true,
                ("INNER" | "LEFT" | "RIGHT" | "FULL", Some(on), []) => _on_holds(on, alias, outer),
                ("INNER" | "LEFT", None, [_, ..]) => join
                    .latest
                    .iter()
                    .all(|test| latest_holds(inputs, test, alias, text_fields)),
                _ => false,
            },
        )
        // Each form reads the JOINs before it four times.
        || ast.joins.iter().filter(|join| join.asof()).count() > 1
    {
        return false;
    }
    if ast.results.is_empty()
        || ast.results.len() != labels.len()
        || ast
            .results
            .iter()
            .zip(labels)
            .any(|(result, label)| result.label != *label)
    {
        return false;
    }
    if ast.group_by.iter().any(|k| k.descending.is_some())
        || ast.order_by.iter().any(|k| k.descending.is_none())
    {
        return false;
    }
    if !sets_hold(ast) {
        return false;
    }
    if ast.having.is_some() && ast.group_by.is_empty() {
        return false; // SQLite runs a HAVING with no GROUP BY; Pietto has none
    }
    if ast
        .limit
        .as_ref()
        .is_some_and(|limit| limit.value.sample() < 0)
    {
        return false;
    }
    if let Some(set) = &ast.set {
        return set_holds(ast, inputs, set, text_fields);
    }
    let text = |node: &SQLiteExpression| match node {
        E::SQLiteColumn(n) => text_fields.contains(&(n.input, n.field)),
        E::SQLiteRelationScalar(n) => text_fields.contains(&(n.column.input, n.column.field)),
        E::SQLiteParameter(n) => text_parameters.contains(&n.number),
        E::SQLiteAggregate(n) => {
            let first = matches!(n.function.as_str(), "first" | "last");
            n.function == "string_agg"
                || (matches!(n.function.as_str(), "min" | "max") && n.collate)
                || matches!(&n.argument, Some(E::SQLiteColumn(a))
                    if first && text_fields.contains(&(a.input, a.field)))
        }
        E::SQLiteLiteral(n) => matches!(
            n.value,
            LiteralValue::Str(_) | LiteralValue::Date(_) | LiteralValue::DateTime(_)
        ),
        E::SQLiteScalar(n) => n.text && n.function != "same_value",
        E::SQLiteWindow(n) => {
            let picks = matches!(
                n.function.as_str(),
                "first_value" | "last_value" | "nth_value" | "lag" | "lead" | "min" | "max"
            );
            let argument = n.argument.as_ref().filter(|_| picks);
            argument.is_some_and(|a| text_fields.contains(&(a.input, a.field)))
        }
        _ => false,
    };
    if !nested_hold(ast) {
        return false;
    }
    // DISTINCT compares the outputs, never an auxiliary ORDER BY value.
    if ast
        .results
        .iter()
        .any(|result| result.collate != (ast.distinct.is_some() && text(&result.value)))
    {
        return false;
    }
    if ast.distinct.is_some() {
        let fields: BTreeSet<_> = ast
            .results
            .iter()
            .filter_map(|result| match &result.value {
                E::SQLiteColumn(field) => Some((field.input, field.field)),
                _ => None,
            })
            .collect();
        if ast.order_by.iter().any(|key| match &key.value {
            E::SQLiteColumn(field) => !fields.contains(&(field.input, field.field)),
            value => !matches!(value, E::SQLiteLiteral(_)),
        }) {
            return false;
        }
    }
    // HAVING reads only GROUP BY keys and aggregates, never an output alias or
    // a column outside the keys, which SQLite would read from any row, and no
    // NOT or null test, which `check` refuses there.
    let grouped: BTreeSet<(i64, i64)> = ast
        .group_by
        .iter()
        .filter_map(|k| match &k.value {
            E::SQLiteColumn(n) => Some((n.input, n.field)),
            _ => None,
        })
        .collect();
    // Only a key, an extreme, a quantile and a row of a DISTINCT stand for equal rows.
    let mut merged: BTreeSet<Subject> = BTreeSet::new();
    let mut nodes = ast.roots();
    while let Some(node) = nodes.pop() {
        nodes.extend(_children(&node));
        let function = match &node {
            E::SQLiteAggregate(n) => n.function.as_str(),
            E::SQLiteWindow(n) => n.function.as_str(),
            _ => continue,
        };
        if matches!(
            function,
            "min" | "max" | "halved_median" | "halved_quantile"
        ) {
            merged.insert(node.subject());
        }
    }
    if ast.distinct.is_some() {
        merged.extend(ast.results.iter().map(|result| result.subject));
    }
    if !ast.float_keys.is_subset(&grouped) || !ast.float_picks.is_subset(&merged) {
        return false;
    }
    let mut having: Vec<SQLiteExpression> = ast.having.iter().cloned().collect();
    while let Some(node) = having.pop() {
        match &node {
            E::SQLiteColumn(n) if !grouped.contains(&(n.input, n.field)) => return false,
            E::SQLiteAggregate(_) => {}
            _ => having.extend(_children(&node)),
        }
    }
    // A window is a whole result field of a statement without grouping.
    let windows: Vec<*const SQLiteWindow> = ast
        .results
        .iter()
        .filter_map(|r| match r.value.unwrapped() {
            E::SQLiteWindow(n) => Some(Arc::as_ptr(n)),
            _ => None,
        })
        .collect();
    if let Some(q) = &ast.qualify
        && (!matches!(
            ast.results.get(q.position).map(|r| &r.value),
            Some(E::SQLiteWindow(_))
        ) || !has_value(OPERATORS, &q.operator)
            || !(matches!(&q.bound, E::SQLiteLiteral(l) if matches!(l.value, LiteralValue::Int(_)))
                || matches!(q.bound, E::SQLiteParameter(_)))
            || ast
                .order_by
                .iter()
                .any(|k| !matches!(k.value, E::SQLiteLiteral(_))))
    {
        return false;
    }
    let mut pending = ast.roots();
    if pending.iter().any(is_parts) {
        return false;
    }
    let mut aggregated = !ast.group_by.is_empty() || ast.having.is_some();
    // `ast_rules_hold` says where a result can be NULL.
    let mut position = 0;
    pending.retain(|root| {
        position += 1;
        position > ast.results.len() || !is_null(root)
    });
    pending.reverse();
    while let Some(node) = pending.pop() {
        // in rendering order
        match &node {
            E::SQLiteColumn(n) => {
                if !contains_column(inputs, n) {
                    return false;
                }
            }
            E::SQLiteLiteral(n) => {
                if literal_text(&n.value, false).is_none() {
                    return false;
                }
            }
            E::SQLiteUuid(_) => {}
            E::SQLiteParameter(n) => {
                // All numbers through the last one have appeared. A repeat is free and
                // only the next number can introduce a new parameter.
                if n.number < 1 || n.number > *last_parameter + 1 {
                    return false;
                }
                *last_parameter = (*last_parameter).max(n.number);
            }
            E::SQLiteComparison(n) => {
                if !has_value(OPERATORS, &n.operator) || n.collate != text(&n.left) {
                    return false;
                }
            }
            E::SQLiteBetween(n) => {
                if n.collate != text(&n.value) || (is_null(&n.lower) && is_null(&n.upper)) {
                    return false;
                }
            }
            E::SQLiteScalar(n) => {
                let name = n.function.as_str();
                if !scalar_arity(name, n.arguments.len()) {
                    return false;
                }
                if matches!(name, "like" | "not like")
                    && (!text(&n.arguments[0])
                        || !matches!(&n.arguments[1], E::SQLiteLiteral(p) if glob_pattern(&p.value).is_some()))
                {
                    return false;
                }
                if name == "lpad"
                    && !matches!(n.arguments.as_slice(), [arg @ (E::SQLiteColumn(_) | E::SQLiteLiteral(_) | E::SQLiteParameter(_)), E::SQLiteLiteral(w), E::SQLiteLiteral(f)]
                        if (text(arg) || is_null(arg)) && padding(&w.value, &f.value).is_some())
                {
                    return false;
                }
                if calendar_levels(name).is_some() && time_form(name, &n.arguments, true).is_none()
                {
                    return false;
                }
                let expected = match name {
                    "conditional" => n.arguments[1..].iter().any(text),
                    "coalesce" | "nullif" | "same_value" => n.arguments.iter().any(text),
                    "concat" | "replace" | "replace_null" | "trim" | "lower" | "upper"
                    | "substr" | "cast_text" | "lpad" => true,
                    name => gives_time(name),
                };
                if n.text != expected || (name == "same_value" && n.arguments.iter().any(is_null)) {
                    return false;
                }
            }
            E::SQLiteMembership(n) => {
                if n.collate != text(&n.value) || n.options.iter().all(is_null) {
                    return false;
                }
            }
            E::SQLiteRelationMembership(n) => {
                if n.collate != text(&n.value)
                    || n.collate != text(&E::SQLiteColumn(n.column.clone()))
                    || (n.collate && n.real)
                {
                    return false;
                }
            }
            E::SQLiteLogical(n) => {
                if !has_value(LOGICAL, &n.operator) {
                    return false;
                }
            }
            E::SQLiteArithmetic(n) => {
                if !ARITHMETIC.contains(&n.operator.as_str()) {
                    return false;
                }
                // A quotient or remainder requires integer operands. The
                // plan proves their ranges, including a nonzero divisor.
                if matches!(n.operator.as_str(), "/" | "%") {
                    for (mut value, divisor) in [(&n.left, false), (&n.right, true)] {
                        loop {
                            match value {
                                E::SQLiteNegative(x) => value = &x.operand,
                                E::SQLiteAbs(x) => value = &x.operand,
                                E::SQLiteArithmetic(_) => break,
                                E::SQLiteColumn(_)
                                | E::SQLiteParameter(_)
                                | E::SQLiteScalar(_)
                                | E::SQLiteAggregate(_)
                                | E::SQLiteRelationScalar(_)
                                    if !text(value) =>
                                {
                                    break;
                                }
                                E::SQLiteLiteral(lit)
                                    if matches!(&lit.value, LiteralValue::Int(i)
                                    if !divisor || i.decimal_unlimited() != "0") =>
                                {
                                    break;
                                }
                                _ => return false,
                            }
                        }
                    }
                }
            }
            E::SQLiteNegative(n) => {
                if let E::SQLiteLiteral(operand) = &n.operand {
                    if literal_text(&operand.value, true).is_none() {
                        return false;
                    }
                    continue;
                }
            }
            E::SQLiteWindow(n) => {
                if !windows.contains(&Arc::as_ptr(n)) || aggregated || !_window_holds(n, &text) {
                    return false;
                }
            }
            E::SQLiteAggregate(n) => {
                aggregated = true;
                let function = n.function.as_str();
                let halved = function.starts_with("halved_");
                if lookup(FUNCTIONS, function).is_none()
                    || (n.argument.is_none() && function != "count")
                    || (function != "count_distinct"
                        && (!n.remaining_arguments.is_empty()
                            || function != "decimal_sorted" && n.second_argument.is_some()
                            != matches!(
                                function,
                                "filtered_sum"
                                    | "filtered_split_sum"
                                    | "string_agg"
                                    | "quantile"
                                    | "halved_quantile"
                            )))
                    || ((halved || matches!(function, "median" | "quantile"))
                        && (!(halved || matches!(&n.argument, Some(E::SQLiteColumn(_))))
                            || n.second_argument.as_ref().is_some_and(|q| {
                                !matches!(q, E::SQLiteParameter(_) if !text(q))
                                    && !matches!(q, E::SQLiteLiteral(l) if l.value.binary64().is_some_and(|x| (0.0..=1.0).contains(&x)))
                            })))
                    || (function == "count_distinct"
                        && n.second_argument.is_some()
                        && (ast.results.len() != 1
                            || !ast.group_by.is_empty()
                            || !ast.order_by.is_empty()
                            || ast.having.is_some()
                            || !matches!(&ast.results[0].value, E::SQLiteAggregate(a) if Arc::ptr_eq(a,n))))
                    || (!n.remaining_arguments.is_empty() && n.second_argument.is_none())
                    || n.order_by.is_empty() == matches!(function, "string_agg" | "first" | "last")
                    || (matches!(function, "first" | "last")
                        && (!ast.joins.is_empty() || !ast.values.is_empty()
                            || !ast.results.iter().any(|r| matches!(&r.value, E::SQLiteAggregate(a) if a.same(n)))
                            || !matches!(n.argument, Some(E::SQLiteColumn(_)))
                            || n.order_by.iter().any(|k| {
                                k.descending.is_none()
                                    || !matches!(k.value, E::SQLiteColumn(_))
                                    || k.collate != text(&k.value)
                            })))
                    || (function == "string_agg"
                        && (!matches!(&n.argument,Some(arg @ E::SQLiteColumn(_)) if text(arg))
                            || !n.second_argument.as_ref().is_some_and(|arg| {
                                matches!(arg, E::SQLiteParameter(_) if text(arg))
                                    || matches!(arg, E::SQLiteLiteral(l) if matches!(l.value, LiteralValue::Str(_)))
                            })
                            || n.order_by.iter().any(|k| {
                                k.descending.is_none()
                                    || !matches!(k.value, E::SQLiteColumn(_))
                                    || k.collate != text(&k.value)
                            })))
                    || (function == "count_distinct"
                        && n.second_argument.is_some()
                        && n.arguments().any(|x| !matches!(x, E::SQLiteColumn(_))))
                    || n.argument
                        .iter()
                        .chain(&n.second_argument)
                        .any(|a| matches!(a, E::SQLiteAggregate(_) | E::SQLiteWindow(_)))
                    || n.collate
                        != (matches!(function, "count_distinct" | "min" | "max")
                            && n.argument.as_ref().is_some_and(text))
                {
                    return false;
                }
            }
            E::SQLiteIsNull(_)
            | E::SQLiteNot(_)
            | E::SQLiteAbs(_)
            | E::SQLiteFlag(_)
            | E::SQLiteExists(_)
            | E::SQLiteRelationScalar(_) => {}
            E::SQLiteScaled(n) => {
                if i64::from(n.power) > DIGITS || text(&n.operand) || is_null(&n.operand) {
                    return false;
                }
            }
            E::SQLiteDecimal(n) => {
                if !recipe_holds(n) || n.operands.iter().any(|x| text(x) || is_null(x)) {
                    return false;
                }
            }
            E::SQLiteName(_) => return false,
        }
        // Only a recipe reads the parts of an aggregate or a window.
        if !matches!(node, E::SQLiteDecimal(_)) && _children(&node).iter().any(is_parts) {
            return false;
        }
        // Standalone untyped NULL has no SQLite result representation.
        let options = matches!(node, E::SQLiteBetween(_) | E::SQLiteMembership(_));
        let scalar = matches!(node, E::SQLiteScalar(_));
        pending.extend(_children(&node).into_iter().enumerate().rev().filter_map(
            |(index, child)| {
                (!((scalar || (options && index > 0)) && is_null(&child))).then_some(child)
            },
        ));
    }
    if !windows.is_empty() && aggregated {
        return false;
    }
    ast.group_by.iter().chain(&ast.order_by).all(|k| {
        if let E::SQLiteLiteral(literal) = &k.value
            && let LiteralValue::Int(n) = &literal.value
        {
            let Some(result) = n
                .decimal_unlimited()
                .parse::<usize>()
                .ok()
                .and_then(|p| p.checked_sub(1))
                .and_then(|p| ast.results.get(p))
            else {
                return false;
            };
            return (ast.distinct.is_some()
                || !(aggregated
                    && matches!(result.value, E::SQLiteColumn(_) | E::SQLiteAggregate(_))))
                && k.descending.is_some()
                && k.collate == text(&result.value);
        }
        k.collate == text(&k.value) && !ordinal(&k.value)
    })
}

/// Whether `node` is an aggregate or a window whose calls a recipe reads.
fn is_parts(node: &SQLiteExpression) -> bool {
    let function = match node {
        E::SQLiteAggregate(n) => n.function.as_str(),
        E::SQLiteWindow(n) => n.function.as_str(),
        _ => return false,
    };
    matches!(
        function,
        "decimal_mean" | "decimal_pairs" | "decimal_sorted"
    )
}

/// Whether the recipe has the operands that it reads, and an aggregate or a window reads as its
/// parts only in one that takes them.
fn recipe_holds(n: &SQLiteDecimal) -> bool {
    let reads = n.recipe.reads();
    let last = reads.iter().filter_map(|read| match read {
        Read::Operand(at) => Some(at + 1),
        _ => None,
    });
    let parts = n.recipe.parts();
    let count = last.max().unwrap_or(0).max(usize::from(parts.is_some()));
    let function = |node: &SQLiteExpression| match node {
        E::SQLiteAggregate(n) => Some(n.function.clone()),
        E::SQLiteWindow(n) => Some(n.function.clone()),
        _ => None,
    };
    n.recipe.fits()
        && n.operands.len() == count
        && (n.counted || count == 1)
        && parts.is_none_or(|parts| match n.operands.first() {
            Some(E::SQLiteColumn(column)) => {
                matches!(n.recipe, Recipe::Mean { .. }) && column.average.is_some()
            }
            operand => operand.and_then(function).as_deref() == Some(parts),
        })
}

/// Each grouping set occurs once. The SELECT computes with just its keys,
/// flags and aggregates before any later clause. A flag cannot be an aggregate input.
fn sets_hold(ast: &SQLiteSelect) -> bool {
    fn flagged(node: &SQLiteExpression) -> bool {
        matches!(node, E::SQLiteFlag(_)) || _children(node).iter().any(flagged)
    }
    fn grouped(ast: &SQLiteSelect, node: &SQLiteExpression) -> bool {
        match node {
            E::SQLiteColumn(_) => ast.key_place(node).is_some(),
            E::SQLiteFlag(n) => {
                !n.keys.is_empty() && n.keys.iter().all(|key| *key < ast.group_by.len())
            }
            E::SQLiteAggregate(_) => !flagged(node),
            _ => _children(node).iter().all(|child| grouped(ast, child)),
        }
    }
    let keys = ast.group_by.len();
    if ast.grouping_sets.is_empty() {
        return !ast.roots().iter().any(flagged);
    }
    let ascending = |set: &[usize]| {
        set.windows(2).all(|pair| pair[0] < pair[1]) && set.last().is_none_or(|last| *last < keys)
    };
    ast.grouping_sets.len() > 1
        && (ast.grouping_sets.iter().enumerate())
            .all(|(at, set)| ascending(set) && !ast.grouping_sets[..at].contains(set))
        && (0..keys).all(|key| ast.grouping_sets.iter().any(|set| set.contains(&key)))
        && (!ast.grouping_sets.iter().any(Vec::is_empty)
            || ast.results.iter().any(|result| totals(&result.value)))
        && ast.qualify.is_none()
        && ast.distinct.is_none()
        && ast.order_by.is_empty()
        && ast.limit.is_none()
        && ast.results.iter().all(|result| grouped(ast, &result.value))
}

/// Each nested input belongs to one subquery in a result of an ungrouped statement or in the WHERE,
/// and only that subquery reads its columns, also through one nested in it.
fn nested_hold(ast: &SQLiteSelect) -> bool {
    fn walk(
        node: &SQLiteExpression,
        visible: &mut Vec<i64>,
        seen: &mut BTreeSet<i64>,
        inputs: (i64, i64),
        allowed: bool,
    ) -> bool {
        let mut own =
            |input: i64| allowed && (inputs.0..inputs.1).contains(&input) && seen.insert(input);
        match node {
            E::SQLiteColumn(n) => n.input < inputs.0 || visible.contains(&n.input),
            E::SQLiteRelationScalar(n) => own(n.column.input),
            E::SQLiteRelationMembership(n) => {
                own(n.column.input) && walk(&n.value, visible, seen, inputs, allowed)
            }
            E::SQLiteExists(n) => {
                if !own(n.input) {
                    return false;
                }
                visible.push(n.input);
                let holds = (n.predicate.iter())
                    .all(|predicate| walk(predicate, visible, seen, inputs, allowed));
                visible.pop();
                holds
            }
            _ => {
                let allowed =
                    allowed && !matches!(node, E::SQLiteAggregate(_) | E::SQLiteWindow(_));
                _children(node)
                    .iter()
                    .all(|child| walk(child, visible, seen, inputs, allowed))
            }
        }
    }
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let outer = count(1 + ast.joins.len());
    let inputs = (outer, outer.saturating_add(count(ast.nested.len())));
    let grouped = !ast.group_by.is_empty()
        || ast
            .results
            .iter()
            .any(|r| matches!(r.value.unwrapped(), E::SQLiteAggregate(_)));
    let mut seen = BTreeSet::new();
    let open = (ast.results.iter().map(|r| (&r.value, !grouped))).chain(
        (ast.r#where.iter())
            .chain(ast.joins.iter().filter_map(|j| j.on.as_ref()))
            .map(|w| (w, true)),
    );
    let closed = (ast.having.iter())
        .chain(ast.qualify.iter().map(|q| &q.bound))
        .chain(ast.group_by.iter().chain(&ast.order_by).map(|k| &k.value))
        .map(|node| (node, false));
    open.chain(closed)
        .all(|(node, allowed)| walk(node, &mut Vec::new(), &mut seen, inputs, allowed))
        && seen.len() == ast.nested.len()
}

/// py: `_project/project_sqlite_sql.py:658`
#[must_use]
pub fn _window_holds(node: &SQLiteWindow, text: &dyn Fn(&SQLiteExpression) -> bool) -> bool {
    let (function, frame) = (node.function.as_str(), &node.frame);
    let argument = node.argument.iter().cloned().map(E::SQLiteColumn).next();
    if lookup(WINDOWS, function).is_none()
        || node.collate
            != (matches!(function, "min" | "max") && argument.as_ref().is_some_and(text))
        || !window_signature(
            function,
            node.argument.is_some(),
            node.count.as_ref().map(|(n, _)| n.sample()),
        )
    {
        return false;
    }
    if let Some(default) = &node.default {
        if !matches!(function, "lag" | "lead") || node.count.is_none() {
            return false;
        }
        let of_text = match default {
            E::SQLiteLiteral(n) if matches!(n.value, LiteralValue::None) => None,
            E::SQLiteLiteral(n) if literal_text(&n.value, false).is_none() => return false,
            E::SQLiteLiteral(n) => Some(matches!(n.value, LiteralValue::Str(_))),
            // -0.0
            E::SQLiteScalar(n)
                if n.function == "negative_float"
                    && matches!(&n.arguments[..], [E::SQLiteLiteral(zero)]
                        if matches!(zero.value, LiteralValue::Float(zero) if zero == 0.0)) =>
            {
                Some(false)
            }
            E::SQLiteDecimal(n) if matches!(n.recipe, Recipe::Constant(_)) => None,
            E::SQLiteParameter(_) => Some(text(default)),
            _ => return false,
        };
        if let Some(of_text) = of_text {
            let Some(field) = &node.argument else {
                return false;
            };
            if of_text != text(&E::SQLiteColumn(field.clone())) {
                return false;
            }
        }
    }
    for key in node.partition_by.iter().chain(&node.order_by) {
        let admitted = match &key.value {
            E::SQLiteColumn(_)
            | E::SQLiteArithmetic(_)
            | E::SQLiteNegative(_)
            | E::SQLiteAbs(_) => true,
            E::SQLiteDecimal(n) => n.counted,
            E::SQLiteScalar(n) => [CHECKED_INT, CHECKED_DECIMAL]
                .iter()
                .any(|table| table.iter().any(|(_, name)| *name == n.function)),
            _ => false,
        };
        if !admitted || key.collate != text(&key.value) {
            return false;
        }
    }
    if node.partition_by.iter().any(|k| k.descending.is_some())
        || node.order_by.iter().any(|k| k.descending.is_none())
    {
        return false;
    }
    if unframed(function) {
        return frame.is_none();
    }
    let Some(frame) = frame else { return false };
    if lookup(UNITS, &frame.unit).is_none() {
        return false;
    }
    for (kind, offset) in [&frame.start, &frame.end] {
        if lookup(BOUNDS, kind).is_none() || offset.is_none() == kind.starts_with("offset_") {
            return false;
        }
        if (offset.as_ref()).is_some_and(|offset| offset.sample() < 0 || frame.unit == "range") {
            return false;
        }
    }
    if node.argument.is_none() && node.partition_by.is_empty() && node.order_by.is_empty() {
        let (unit, start, end) = WHOLE;
        return frame.unit == unit
            && frame.start == (start.to_owned(), None)
            && frame.end == (end.to_owned(), None);
    }
    // An `Int` sum over any frame has a range proof or is split in two.
    !matches!(function, "avg" | "float_sum" | "float_avg")
        || (frame.start.0 == "unbounded_preceding"
            && matches!(frame.end.0.as_str(), "current_row" | "unbounded_following"))
}
