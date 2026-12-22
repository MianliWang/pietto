//! What no source gives (PL.70): records that verify, lower and render although compile_query
//! never writes them. `prepare_compiled_template` runs this after `emit_compiled` and over
//! compile_query's own records too, so a bundle that another check refuses keeps that detail, and
//! a refusal here is the template's (`PIE-R1004`).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};

use indexmap::IndexSet;
use pietto_project_base::_project::project_compiled_schema::{
    Address, COLLECT_OPERATOR, Description, Record, Records, ScalarValue, SchemaError, Value,
    selected_relations, unit_position,
};
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_semantic::semantic::source_connectors::identifier_valid;
use pietto_syntax::ast_builder::{WALK_LAYERS, walk_layer};
use pietto_syntax::lexer::lex;
use pietto_syntax::sets::{IDENT, NAME, TS};
use pietto_syntax::tokens::EOF;
use pyvalue::PyStr;

use super::{
    at, fail, int, is, is_in, items, length, lookup, need, nth, points, raise, text, truthy,
};

type R<T> = Result<T, SchemaError>;

/// # Errors
/// `COMPILED_DECLARATION_NAME`, `COMPILED_MODULE_PATH`, `COMPILED_PARAMETER_HEADER`,
/// `COMPILED_ORDER_KEY`, `COMPILED_DISTINCT_ORDER`, `COMPILED_LITERAL_SLOTS`,
/// `COMPILED_GENERATED_NAME` or `COMPILED_OUTPUT_NAME`.
pub fn verify_source_query(description: &Description) -> R<()> {
    let records: &Records = &(description.records())
        .map(|r| (r.address.clone(), r.clone()))
        .collect();
    let entry = at(records, &Value::Address(description.query.clone()))?;
    let selected = selected_relations(records, entry)?;
    let executed: Vec<&Record> = (records.values())
        .filter(|r| selected.contains(&Value::Address(r.address.clone())))
        .collect();
    verify_declarations(records, entry, &executed)?;
    verify_orders(records, &executed)?;
    verify_literal_slots(records, &executed)?;
    verify_names(records, entry, &executed)
}

fn of<'a>(records: &'a Records, kind: &'a str) -> impl Iterator<Item = &'a Record> {
    records.values().filter(move |r| r.address.kind == kind)
}

fn address(value: &Value) -> R<&Address> {
    (value.address()).map_or_else(|| raise("AttributeError"), Ok)
}

/// Whether `value` is one word that the lexer reads as a token of `words`: `IDENT`, what a
/// declaration can be named, or `NAME`, what a field can.
fn is_word(value: &Value, words: TS) -> bool {
    text(value).is_some_and(|text| {
        matches!(&lex(text, 1).tokens[..], [word, end]
            if end.ty == EOF && words.has(word.ty) && word.text(text) == text)
    })
}

/// The namespace of a declaration of `kind` (`_classify_project_definition`).
fn namespace_of(kind: &Value) -> &'static str {
    match text(kind) {
        Some("source" | "table" | "query") => "relation",
        Some("constraint" | "derive") => "callable",
        _ => "type",
    }
}

/// Names that the parser reads, each once in its module's namespace (PIE-S2001), lets and Unnest
/// bindings named apart from their module's relations (PIE-S2001, PIE-S2604) and from the other
/// local names of their declaration, one path for each module, and a header only where PIE-S2346
/// admits one.
fn verify_declarations(records: &Records, entry: &Record, executed: &[&Record]) -> R<()> {
    let owners = |kind: &'static str| {
        (of(records, kind).map(|r| address(r.get("owner")?))).collect::<R<HashSet<&Address>>>()
    };
    // A table function's declaration is its reader's binding, which may take a relation's name.
    let (functions, unnests) = (owners("table_function")?, owners("unnest")?);
    let (mut names, mut locals) = (HashSet::new(), Vec::new());
    let (mut paths, mut positions) = (HashMap::new(), HashMap::new());
    for declaration in of(records, "declaration") {
        let (module, label) = (declaration.get("module")?, declaration.get("label")?);
        let path = match module {
            Value::Path(path) => path.clone(),
            path => PyStr::from(text(path).unwrap_or_default()),
        };
        let position = declaration.get("module_position")?;
        need(
            ProjectModuleIdentity::new(&path).is_ok()
                && *paths.entry(position).or_insert(module) == module
                && *positions.entry(module).or_insert(position) == position,
            "MODULE_PATH",
        )?;
        let (namespace, is_let) = (
            declaration.get("namespace")?,
            !declaration.get("let")?.is_none(),
        );
        let layer =
            is_let && text(label).is_some_and(|l| (1..=WALK_LAYERS).any(|n| walk_layer(n) == l));
        need(
            (is_word(label, IDENT) || layer)
                && is(namespace, namespace_of(declaration.get("kind")?)),
            "DECLARATION_NAME",
        )?;
        let local = is_let || unnests.contains(&declaration.address);
        match (functions.contains(&declaration.address), local) {
            (true, _) => {}
            (false, true) => locals.push(declaration),
            (false, false) => need(names.insert((module, namespace, label)), "DECLARATION_NAME")?,
        }
    }
    let (relation, mut seen) = (Value::str("relation"), HashSet::new());
    for local in locals {
        let (module, label) = (local.get("module")?, local.get("label")?);
        need(
            !names.contains(&(module, &relation, label))
                && seen.insert((module, local.get("position")?, label)),
            "DECLARATION_NAME",
        )?;
    }
    // PIE-S2346: a header belongs to a query that reads a relation with FROM, not a VALUES or set
    // body, and in whose body and lets no table function is read.
    let query = at(records, entry.get("declaration")?)?;
    let block = |d: &'_ Record| -> R<(Value, Value)> {
        Ok((
            d.get("module_position")?.clone(),
            d.get("position")?.clone(),
        ))
    };
    let mut header = is(query.get("kind")?, "query");
    for unit in executed {
        match unit.address.kind.as_str() {
            "values" | "set" => header &= unit.get("owner")? != entry.get("declaration")?,
            "table_function" => header &= block(at(records, unit.get("owner")?)?)? != block(query)?,
            _ => {}
        }
    }
    for parameter in of(records, "parameter") {
        need(
            header && is_word(parameter.get("label")?, NAME),
            "PARAMETER_HEADER",
        )?;
    }
    Ok(())
}

/// An expression as it is written: its operators, each with its number of operands, and its leaves.
fn expression<'a>(records: &'a Records, value: &'a Value) -> R<Vec<(&'a Value, usize)>> {
    let (mut pending, mut found) = (vec![value], Vec::new());
    while let Some(value) = pending.pop() {
        let record = at(records, value)?;
        found.push(match record.address.kind.as_str() {
            "operation" => {
                let operands = record.get("operands")?.tuple().unwrap_or_default();
                pending.extend(operands);
                (record.get("operator")?, operands.len())
            }
            "read" => (record.get("port")?, 0),
            "literal" => (record.get("value")?, 0),
            "parameter_read" => (record.get("parameter")?, 0),
            _ => (value, 0),
        });
    }
    Ok(found)
}

/// Whether an ORDER BY key may be written as `expression`: it is no integer literal (an ordinal,
/// PIE-P1000), calls no `now()` (PIE-S2387), reads a field when it reads a parameter (PIE-S2355)
/// and, in a body without JOIN inputs, is no literal under its signs (PIE-S2380).
fn orderable(expression: &[(&Value, usize)], joined: bool) -> bool {
    let of_kind = |value: &Value, kind: &str| value.address().is_some_and(|a| a.kind == kind);
    let signed = |(operator, operands): &&(&Value, usize)| {
        *operands == 1 && (operator.is_pair("unary", "-") || operator.is_pair("unary", "+"))
    };
    let constant = (expression.iter().find(|node| !signed(node))).is_some_and(|(value, _)| {
        matches!(value, Value::Scalar(_)) || of_kind(value, "null_literal")
    });
    let ordinal =
        matches!(expression, [(Value::Scalar(s), _)] if matches!(s.value, ScalarValue::Int(_)));
    let reads = |kind: &str| expression.iter().any(|(value, _)| of_kind(value, kind));
    !ordinal
        && (joined || !constant)
        && !calls_now(expression)
        && (reads("port") || !reads("parameter"))
}

/// The expression of the column `port`, as it is written.
fn column_expression<'a>(records: &'a Records, port: &Value) -> R<Vec<(&'a Value, usize)>> {
    expression(records, at(records, port)?.get("source")?)
}

fn calls_now(expression: &[(&Value, usize)]) -> bool {
    (expression.iter()).any(|(value, _)| value.is_pair("scalar_call", "now"))
}

/// A result's columns that its select list leaves out are the ORDER BY's own: it reads each, or a
/// column whose expression reads what that one does. A DISTINCT selects its projection's columns,
/// all and in their order, and orders by some of them: a grouped one by any that calls no
/// `now()`; another by the first that reads a field, or by the only one that has an expression
/// over selected fields, when a key may be written so.
fn verify_orders(records: &Records, executed: &[&Record]) -> R<()> {
    let owners = |kind: &str| {
        (executed.iter())
            .filter(|r| r.address.kind == kind)
            .map(|r| r.get("owner"))
            .collect::<R<HashSet<&Value>>>()
    };
    let (grouped, joined) = (owners("aggregate")?, owners("join")?);
    for result in executed.iter().filter(|r| r.address.kind == "result") {
        let columns = items(at(records, result.get("input")?)?.get("outputs")?)?;
        let selected = (items(result.get("projection")?)?.iter())
            .map(|read| at(records, read)?.get("port"))
            .collect::<R<Vec<&Value>>>()?;
        let ordered = (items(result.get("ordering")?)?.iter())
            .map(|item| at(records, &nth(item, 0)?)?.get("port"))
            .collect::<R<HashSet<&Value>>>()?;
        // A key keeps a column for each field it reads, and reads the selected column written
        // like it, if any, in place of its own (`s = id * low` ... `order by id * low`).
        let mut leaves = HashSet::new();
        for key in &ordered {
            let expression = column_expression(records, key)?;
            leaves.extend(
                expression
                    .into_iter()
                    .filter(|(_, n)| *n == 0)
                    .map(|(v, _)| v),
            );
        }
        for column in columns.iter() {
            if !selected.contains(&column) && !ordered.contains(column) {
                let expression = column_expression(records, column)?;
                need(
                    !ordered.is_empty()
                        && (expression.iter()).all(|(v, n)| *n > 0 || leaves.contains(v)),
                    "ORDER_KEY",
                )?;
            }
        }
        if !truthy(result.get("distinct")?) {
            continue;
        }
        need(columns.iter().eq(selected), "DISTINCT_ORDER")?;
        let mut written: HashMap<Vec<(&Value, usize)>, Vec<&Value>> = HashMap::new();
        for column in columns.iter() {
            let source = at(records, column)?.get("source")?;
            (written.entry(expression(records, source)?).or_default()).push(column);
        }
        let mut keys: HashSet<&Value> = HashSet::new();
        if grouped.contains(result.get("owner")?) {
            for (expression, same) in &written {
                if !calls_now(expression) {
                    keys.extend(same);
                }
            }
        } else {
            let field = |leaf: &Value| leaf.address().is_some_and(|a| a.kind == "port");
            let joined = joined.contains(result.get("owner")?);
            for (expression, same) in &written {
                let visible = (expression.iter())
                    .all(|leaf| !field(leaf.0) || written.contains_key(&[*leaf][..]));
                if visible
                    && (same.len() == 1 || field(expression[0].0))
                    && orderable(expression, joined)
                {
                    keys.insert(same[0]);
                }
            }
        }
        for item in items(result.get("ordering")?)?.iter() {
            let key = at(records, &nth(item, 0)?)?.get("port")?;
            need(keys.contains(key), "DISTINCT_ORDER")?;
        }
    }
    Ok(())
}

/// Each literal that `value` reads, and whether a call holds it.
fn literals<'a>(records: &'a Records, value: &'a Value) -> R<Vec<(&'a Record, bool)>> {
    let (mut pending, mut found) = (vec![(value, false)], Vec::new());
    while let Some((value, called)) = pending.pop() {
        let Some(record) = value.address().and_then(|a| records.get(a)) else {
            continue;
        };
        match record.address.kind.as_str() {
            "operation" => {
                let role = nth(record.get("operator")?, 0)?;
                let called = called || is_in(&role, &["scalar_call", "list"]);
                let operands = record.get("operands")?.tuple().unwrap_or_default();
                pending.extend(operands.iter().map(|operand| (operand, called)));
            }
            "literal" => found.push((record, called)),
            _ => {}
        }
    }
    Ok(found)
}

/// Every node of the expression `value`: itself and the operands under each operation.
fn nodes<'a>(records: &'a Records, value: &'a Value) -> R<Vec<&'a Value>> {
    let (mut pending, mut found) = (vec![value], Vec::new());
    while let Some(value) = pending.pop() {
        found.push(value);
        if let Some(record) = lookup(records, value).filter(|r| r.address.kind == "operation") {
            pending.extend(record.get("operands")?.tuple().unwrap_or_default());
        }
    }
    Ok(found)
}

/// The port that `port` copies, through the reads of the stages before it.
fn origin<'a>(records: &'a Records, mut port: &'a Value) -> R<&'a Value> {
    for _ in 0..records.len() {
        let source = at(records, port)?.get("source")?;
        if !source.address().is_some_and(|a| a.kind == "read") {
            break;
        }
        port = at(records, source)?.get("port")?;
    }
    Ok(port)
}

/// Whether HAVING's `node` restates `select`, a SELECT calculation: the same operators over the
/// same literals and over reads of the columns that the SELECT reads.
fn restates(records: &Records, node: &Value, select: &Value) -> R<bool> {
    if node == select {
        return Ok(true);
    }
    let (Some(node), Some(select)) = (lookup(records, node), lookup(records, select)) else {
        return Ok(false);
    };
    match (node.address.kind.as_str(), select.address.kind.as_str()) {
        ("read", "read") => {
            Ok(origin(records, node.get("port")?)? == origin(records, select.get("port")?)?)
        }
        ("operation", "operation") => {
            let left = node.get("operands")?.tuple().unwrap_or_default();
            let right = select.get("operands")?.tuple().unwrap_or_default();
            if node.get("operator")? != select.get("operator")? || left.len() != right.len() {
                return Ok(false);
            }
            for (left, right) in left.iter().zip(right) {
                if !restates(records, left, right)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// `preserve` keeps every literal in the text. `bind-safe` binds each one that a SELECT, `let`,
/// WHERE or ON expression reads outside a call, but for the signed minimum and for those of a
/// SELECT calculation that HAVING restates (`having m > 4`).
fn verify_literal_slots(records: &Records, executed: &[&Record]) -> R<()> {
    let policy = at(records, &Value::Address(Address::new("policy", 0)))?;
    let binds = is(policy.get("literal_policy")?, "bind_safe_literals");
    for literal in of(records, "literal") {
        let site = at(records, literal.get("site")?)?;
        // A window argument is kept for its place under either policy.
        let kept = !binds && !is(site.get("role")?, "window_argument");
        need(
            is(site.get("reason")?, "preserve_policy") == kept,
            "LITERAL_SLOTS",
        )?;
    }
    let (mut having, mut selects, mut read) = (Vec::new(), Vec::new(), Vec::new());
    for relation in executed {
        match relation.address.kind.as_str() {
            "row" if is(relation.get("stage")?, "satisfying") => {
                having.extend(nodes(records, relation.get("predicate")?)?);
            }
            "row" if is_in(relation.get("stage")?, &["let", "where", "projection"]) => {
                let values = relation.get("values")?.tuple().unwrap_or_default();
                if is(relation.get("stage")?, "projection") {
                    selects.extend(values);
                }
                for value in values {
                    read.extend(literals(records, value)?);
                }
                read.extend(literals(records, relation.get("predicate")?)?);
            }
            "join" => read.extend(literals(records, relation.get("predicate")?)?),
            _ => {}
        }
    }
    let mut named = HashSet::new();
    for select in selects {
        let held = literals(records, select)?;
        for node in having.iter().filter(|_| !held.is_empty()) {
            if restates(records, node, select)? {
                named.extend(held.iter().map(|(literal, _)| &literal.address));
                break;
            }
        }
    }
    for (literal, called) in read {
        let minimum = matches!(literal.get("value")?, Value::Scalar(s)
            if matches!(s.value, ScalarValue::Int(i64::MIN)));
        let site = at(records, literal.get("site")?)?;
        need(
            is(site.get("disposition")?, "bound")
                == (binds && !called && !minimum && !named.contains(&literal.address)),
            "LITERAL_SLOTS",
        )?;
    }
    Ok(())
}

/// `<letter><number>`, a name that emission generates.
fn name(letter: char, number: i64) -> Value {
    Value::Str(format!("{letter}{number}"))
}

/// Whether `unit` reads `input` as another declaration's relation, not as its own earlier stage.
fn reads_relation(records: &Records, unit: &Record, input: &Value) -> R<bool> {
    let input = at(records, input)?;
    Ok(input.address.kind == "source" || input.get("owner")? != unit.get("owner")?)
}

/// The declarations that the requirement ledger names in `role`, in the plan's order.
fn ledger<'a>(records: &'a Records, role: &str) -> R<IndexSet<&'a Address>> {
    let mut owners = IndexSet::new();
    for origin in of(records, "requirement_origin") {
        if is(origin.get("role")?, role) {
            owners.insert(address(origin.get("owner")?)?);
        }
    }
    Ok(owners)
}

/// The plan defines a declaration after those whose relations its units read, a block after its
/// lets: the schedule's order, which no record holds but where the edges pin it.
fn verify_definition_order(
    records: &Records,
    executed: &[&Record],
    owners: &IndexSet<&Address>,
) -> R<()> {
    let executed: HashSet<&Address> = executed.iter().map(|r| &r.address).collect();
    for edge in of(records, "use").chain(of(records, "expression_block_use")) {
        let consumer = at(records, edge.get("consumer")?)?;
        let producer = at(records, edge.get("producer")?)?;
        if !executed.contains(&consumer.address) || producer.address.kind == "source" {
            continue;
        }
        let (reader, read) = (
            address(consumer.get("owner")?)?,
            address(producer.get("owner")?)?,
        );
        need(
            reader == read
                || matches!((owners.get_index_of(read), owners.get_index_of(reader)),
                    (Some(read), Some(reader)) if read < reader),
            "GENERATED_NAME",
        )?;
    }
    Ok(())
}

/// The number of each declaration's first relation use. The plan numbers the uses module by
/// module, in the order in which each module writes their readers, a block's lets before it; the
/// lets of one block come in the order of the semantic facts, which no record holds.
fn first_uses<'a>(records: &'a Records, executed: &[&Record]) -> R<HashMap<&'a Address, i64>> {
    let executed: HashSet<&Address> = executed.iter().map(|r| &r.address).collect();
    let mut uses: HashMap<&Address, i64> = HashMap::new();
    for r#use in of(records, "use") {
        let unit = at(records, r#use.get("consumer")?)?;
        if executed.contains(&unit.address)
            && reads_relation(records, unit, r#use.get("producer")?)?
        {
            *uses.entry(address(unit.get("owner")?)?).or_default() += 1;
        }
    }
    let (mut first, mut modules, mut places) = (HashMap::new(), IndexSet::new(), Vec::new());
    let mut count = 0;
    for reader in ledger(records, "input_use")? {
        let Some(own) = uses.get(reader) else {
            continue;
        };
        first.insert(reader, count);
        count += own;
        let declaration = at(records, &Value::Address(reader.clone()))?;
        let module = modules.insert_full(declaration.get("module_position")?).0;
        let block = declaration.get("let")?.is_none();
        places.push((module, int(declaration.get("position")?), block));
    }
    need(places.is_sorted(), "GENERATED_NAME")?;
    Ok(first)
}

/// Each executed unit has the layout and the column names that emission generates, their numbers
/// counted over the units in plan order, and a result has the names of its select list.
fn verify_names(records: &Records, entry: &Record, executed: &[&Record]) -> R<()> {
    for window in of(records, "window_definition") {
        let generated = int(window.get("ordinal")?).map(|i| name('w', i));
        need(
            generated.as_ref() == Some(window.get("label")?),
            "GENERATED_NAME",
        )?;
    }
    let mut collected = HashSet::new();
    for block in of(records, "expression_block_use") {
        let operator = at(records, block.get("operation")?)?.get("operator")?;
        if operator.is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1) {
            collected.insert(address(block.get("producer")?)?);
        }
    }
    let mut units: HashMap<&Address, Vec<&Record>> = HashMap::new();
    for unit in executed.iter().filter(|r| r.address.kind != "source") {
        (units.entry(address(unit.get("owner")?)?).or_default()).push(unit);
    }
    let first_use = first_uses(records, executed)?;
    let owners = ledger(records, "definition")?;
    verify_definition_order(records, executed, &owners)?;
    let mut counts: HashMap<&str, i64> = HashMap::new();
    let mut take = |kind: &'static str, n: usize| {
        let next = counts.entry(kind).or_default();
        *next += n as i64;
        *next - n as i64
    };
    let mut position = 0;
    for owner in owners {
        let mut tail = None;
        for unit in units.remove(owner).unwrap_or_default() {
            let alias = match unit.address.kind.as_str() {
                "row" | "aggregate" | "window" => {
                    let (block, input) = (take("block", 1), unit.get("input")?);
                    let alias = if reads_relation(records, unit, input)? {
                        first_use.get(owner).map(|first| name('s', *first))
                    } else if input.kind()? == "join" {
                        tail.map(|tail| name('t', tail))
                    } else {
                        Some(name('t', block))
                    };
                    alias.map_or_else(|| fail("COMPILED_GENERATED_NAME"), Ok)?
                }
                "result" => {
                    let boundaries = usize::from(truthy(unit.get("distinct")?))
                        + usize::from(truthy(unit.get("ordering")?))
                        + usize::from(!unit.get("limit")?.is_none());
                    name('t', take("boundary", boundaries))
                }
                "join" => {
                    if tail.is_none() {
                        tail = Some(take("tail", 1));
                    }
                    let left = take("input", 2);
                    Value::Tuple(vec![name('m', left), name('m', left + 1)])
                }
                "set" => {
                    let n = length(unit.get("operands")?)?;
                    let first = take("operand", n);
                    Value::Tuple((0..n as i64).map(|i| name('o', first + i)).collect())
                }
                "values" => name('v', take("body", 1)),
                // A table function keeps the name that its reader gives it, which PostgreSQL, the
                // only target that has one, must be able to spell.
                _ => {
                    take("body", 1);
                    let label = at(records, unit.get("owner")?)?.get("label")?;
                    need(
                        text(label).is_some_and(|l| identifier_valid(l, "postgres", false, false)),
                        "DECLARATION_NAME",
                    )?;
                    label.clone()
                }
            };
            let last = points(entry.get("terminal")?, &unit.address);
            let inline = unit_position(unit)?.is_none();
            let authored = last || collected.contains(&unit.address);
            let (mut labels, mut columns) = (HashSet::new(), Vec::new());
            for (i, port) in items(unit.get("outputs")?)?.iter().enumerate() {
                let (port, generated) = (at(records, port)?, name('c', i as i64));
                let label = port.get("label")?;
                if authored {
                    // PIE-S2305 compares the names of a select list as they are written.
                    need(is_word(label, NAME) && labels.insert(label), "OUTPUT_NAME")?;
                } else {
                    need(*label == generated, "GENERATED_NAME")?;
                }
                // The CTE of a JOIN leaves out the collection that its Unnest withholds.
                let withheld = unit.address.kind == "join" && port.get("source")?.kind()? == "port";
                if !last && !inline && !withheld {
                    columns.push(generated);
                }
            }
            let (cte, place) = match (inline, last) {
                (true, _) => (Value::None, Value::None),
                (false, true) => (Value::None, Value::Int(position)),
                (false, false) => (name('p', position), Value::Int(position)),
            };
            position += i64::from(!inline);
            let layout = vec![cte, Value::Tuple(columns), alias, Value::Bool(last), place];
            need(
                *unit.get("layout")? == Value::Tuple(layout),
                "GENERATED_NAME",
            )?;
        }
    }
    need(units.is_empty(), "GENERATED_NAME")?;
    Ok(())
}
