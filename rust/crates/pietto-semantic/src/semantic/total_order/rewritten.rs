//! The quick fixes of a refused aggregate: its query written as two, for one of the two readings,
//! or another call in its place. A query that has more than this module can move gets none.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{Ast, Expr, Id, NodeId, NodeKind, OrderItem, SelectItem, Span};
use pietto_diag::errors::{Edit, Fix, Piece, SourceLocation};

use super::OrderedRelation;
use super::once::{Ask, Body, Cause, Once, Repeats, Side, Value, asked, fields_of};
use super::repeated::{CONDITION, Described, Key, Level, Plan, Texts, free, lets_of, shown_names};
use crate::py::{TableDefOrQueryDef, span};
use crate::semantic::aggregates::{child_expressions, semantic_aggregate_call_name};
use crate::semantic::join_fanout::_output_name;
use crate::semantic::member_reads::ModelReads;

/// The most aggregates that a query can have for one of its fixes to write them all again.
const MOVED: usize = 32;

/// What stands in a query before its GROUP BY or SELECT, by its first and last line.
struct Head {
    first: u32,
    last: u32,
}

/// The second query, as edits of the author's, and what the first must select for it.
struct Second<'t, 'a> {
    text: &'t Texts<'a>,
    site: Expr,
    /// Whether each group of the first query is one row.
    one: bool,
    /// Whether the call adds a value as often as rows show it.
    weighed: bool,
    /// Whether the first query says of each group whether a row of it passes a test.
    tested: bool,
    keys: Vec<Key>,
    /// The names of the `let`s of the first query.
    lets: Vec<&'a str>,
    /// The aggregates of the first query, by name.
    parts: Vec<(String, String)>,
    edits: Vec<Edit>,
}

impl<S: Described> Once<'_, S> {
    /// The fix that writes `plan` for `site`, whose way is `title`.
    pub(super) fn rewritten(
        &mut self,
        level: &Level<'_, S::Id>,
        text: &Texts<'_>,
        chain: &[Repeats<S::Id>],
        site: Expr,
        plan: &Plan,
        title: &str,
    ) -> Option<Fix> {
        let title = title.split(", ").next().unwrap_or(title);
        let title = format!("{}{}", title.get(..1)?.to_uppercase(), title.get(1..)?);
        let place = own_span(self.ast, site.raw())?;
        if place.line != place.end_line || level.at != 0 {
            return None;
        }
        let fix = |text: &str, also| Fix {
            title,
            location: crate::py::location(place),
            text: text.to_owned(),
            open: false,
            read: None,
            also,
        };
        match plan {
            Plan::Call(call) => Some(fix(call, Vec::new())),
            Plan::Split {
                keys,
                value,
                call,
                one,
                weighed,
                tested,
            } => {
                let second = Second {
                    text,
                    site,
                    one: *one,
                    weighed: *weighed,
                    tested: *tested,
                    keys: keys.clone(),
                    lets: lets_of(self.ast, level),
                    parts: (value.split_once(" = "))
                        .map(|(name, value)| (name.to_owned(), value.to_owned()))
                        .into_iter()
                        .collect(),
                    edits: Vec::new(),
                };
                let edits = self.split(level, chain, second)?;
                Some(fix(call, edits))
            }
        }
    }

    /// The edits that write the query of `level` as two, but for the refused call itself.
    fn split(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        mut second: Second<'_, '_>,
    ) -> Option<Vec<Edit>> {
        let Body::Select(select) = &*level.body else {
            return None;
        };
        let definition = select.definition;
        // A relation `let` is known in its own query alone.
        let named = |relation: &S::Id| {
            let name = self
                .ast
                .node(S::node(relation))
                .text_field("name")
                .unwrap_or_default();
            !self.relations.is_let(relation) && (!name.contains('$') || name.contains("$values$"))
        };
        if !named(&level.id)
            || !select.inputs.iter().all(|(_, input)| named(input))
            || self.has_parameters(level)
        {
            return None;
        }
        let head = head(self.ast, definition)?;
        let refused = self.refused_too(level, chain, &second)?;
        if !self.at(level, |rows| second.write(rows?, definition, &refused))? {
            return None;
        }
        // The rows of the first query are those that the refused call reads once.
        let names: Vec<String> = second.keys.iter().map(|key| key.row.clone()).collect();
        let reads = second.one || second.weighed || second.tested;
        if !reads && !self.holds(level, &names, true) {
            return None;
        }
        let node = match definition {
            TableDefOrQueryDef::TableDef(id) => id.raw(),
            TableDefOrQueryDef::QueryDef(id) => id.raw(),
        };
        let own = own_span(self.ast, node)?;
        let first = first_name(self.ast, node)?;
        let selected = (second.keys.iter())
            .map(
                |key| match key.row.rsplit('.').next() == Some(key.shown.as_str()) {
                    true => key.row.clone(),
                    false => format!("{} = {}", key.shown, key.row),
                },
            )
            .chain(
                second
                    .parts
                    .iter()
                    .map(|(name, value)| format!("{name} = {value}")),
            );
        let query = format!(
            "    group by {}\n    select {}\n\n",
            names.join(", "),
            selected.collect::<Vec<_>>().join(", ")
        );
        let line = |first: u32, last: u32| {
            let path = own.path.as_deref().cloned();
            Arc::new(SourceLocation::new(
                path,
                first.into(),
                1,
                Some(last.into()),
                Some(1),
            ))
        };
        second.edits.push(Edit {
            location: line(own.line, own.line),
            text: vec![
                Piece::Text(format!("table {first}:\n")),
                Piece::Lines(head.first.into(), head.last.into()),
                Piece::Text(query),
            ],
        });
        second.edits.push(Edit {
            location: line(head.first, head.last + 1),
            text: vec![Piece::Text(format!("    from {first}\n"))],
        });
        Some(second.edits)
    }

    /// The other aggregates of the query that read a row more than once, each with whether the
    /// first query of `second` reads it once.
    fn refused_too(
        &mut self,
        level: &Level<'_, S::Id>,
        chain: &[Repeats<S::Id>],
        second: &Second<'_, '_>,
    ) -> Option<Vec<(Expr, Vec<String>)>> {
        let Body::Select(select) = &*level.body else {
            return None;
        };
        let asks = asked(self.ast, select.definition, &ModelReads::default());
        if asks.len() > MOVED {
            return None;
        }
        let mut found = Vec::new();
        for asked in asks {
            let Ask::Value(value) = &asked.ask else {
                continue;
            };
            if asked.site == second.site {
                continue;
            }
            let fields = self.at(level, |rows| Some(fields_of(rows?, value.value, true)))?;
            // Each first row is one row of the sides that it has the keys of. Of another side it
            // can add many, which an average would take for one.
            if second.one
                && !Texts::new(self.ast, asked.site).weighs()
                && let Some(Cause::Joins {
                    repeated,
                    repeating,
                }) = chain.last().map(|last| &last.cause)
            {
                let sides = [repeated.as_slice(), repeating].concat();
                (self.reads_only(level, chain, &fields, &sides)).then_some(())?;
            }
            let Err(repeats) = self.answer(&level.id, asked.ask.clone()) else {
                continue;
            };
            // Groups by the key of one row hold the values of that row alone.
            let other: Vec<_> = self.memo.chain(&repeats).into_iter().cloned().collect();
            let same = match (chain.last(), other.last()) {
                (Some(one), Some(other_last)) if one.relation == other_last.relation => {
                    match &one.cause {
                        Cause::Joins { repeated, .. } => {
                            self.reads_only(level, &other, &fields, repeated)
                        }
                        _ => false,
                    }
                }
                _ => false,
            };
            // Rows without the side that share a first row lose their constants there.
            let nothing = |once: &mut Self, repeated: &[Side]| {
                let own = Level {
                    value: value.value,
                    held: value.held.clone(),
                    id: level.id.clone(),
                    body: Arc::clone(&level.body),
                    ..*level
                };
                once.is_nothing_without(&own, chain, repeated, &Texts::new(once.ast, asked.site))
            };
            let same = same
                && matches!(chain.last().map(|last| &last.cause), Some(Cause::Joins { repeated, .. })
                    if nothing(self, repeated));
            (same || second.one).then_some(())?;
            let names: Vec<String> = (second.keys.iter().map(|key| key.row.clone()))
                .chain(fields.iter().cloned())
                .collect();
            let own = Value {
                names: if second.one {
                    names.iter().cloned().collect()
                } else {
                    Default::default()
                },
                apart: (!second.one).then(|| names.iter().cloned().collect()),
                ..value.clone()
            };
            // Its own reading may be the other one.
            (!second.weighed && self.answer(&level.id, Ask::Value(own)).is_ok()).then_some(())?;
            found.push((asked.site, fields));
        }
        Some(found)
    }
}

impl Second<'_, '_> {
    /// Writes each clause after the head; false where one has what cannot be moved.
    fn write(
        &mut self,
        rows: &OrderedRelation<'_>,
        definition: TableDefOrQueryDef,
        refused: &[(Expr, Vec<String>)],
    ) -> Option<bool> {
        let ast = rows.ast;
        let grouped = rows.group.is_some();
        let window = self.text.window.is_some();
        // A first query by a key cannot stand under subtotals: its rows would be totalled again.
        let several = !rows.sets.is_empty();
        if rows.qualify.is_some() || rows.distinct || window && grouped || several {
            return Some(false);
        }
        let items: Vec<Id<SelectItem>> =
            of_definition!(ast, definition, |node| node.select_items.clone());
        // The rows of a window's query keep each field that it shows.
        let mut fields = IndexSet::new();
        for (_, more) in refused.iter().filter(|_| !self.one) {
            fields.extend(more.iter().cloned());
        }
        if window {
            for item in &items {
                let mut pending = vec![ast.get(*item).expression];
                while let Some(node) = pending.pop() {
                    match (rows.direct_field(node), node) {
                        (Some(field), _) => _ = fields.insert(field),
                        (None, Expr::WindowExpr(id)) if node != self.site => {
                            pending.extend(rows.window_reads(id));
                        }
                        (None, _) => pending.extend(child_expressions(ast, node)),
                    }
                }
            }
        }
        let names: IndexSet<String> = (self.keys.iter().map(|key| key.row.clone()))
            .chain(fields)
            .collect();
        let names: Vec<String> = names.into_iter().collect();
        let keys = shown_names(&names, &self.lets);
        // The refused call was written for the names of the shorter list.
        if (self.keys.iter()).any(|key| !keys.contains(key)) {
            return Some(false);
        }
        self.keys = keys;
        if (self.parts.iter()).any(|(name, _)| self.keys.iter().any(|key| key.shown == *name)) {
            return Some(false);
        }
        for key in rows.group.iter().flatten() {
            self.name(rows, *key)?;
        }
        for item in items {
            let node = ast.get(item);
            let own = matches!(node.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
            if own && node.alias.is_none() {
                let shown = self.shown(rows, node.expression)?;
                let output = _output_name(ast, item)?;
                let text = if shown == output {
                    shown
                } else {
                    format!("{output} = {shown}")
                };
                self.edit(ast, node.expression, text)?;
            } else {
                self.value(rows, node.expression, refused)?;
            }
        }
        let having = of_definition!(ast, definition, |node| node.satisfying_clause);
        if let Some(clause) = having {
            let mut pending = vec![ast.get(clause).expression];
            while let Some(node) = pending.pop() {
                match node {
                    Expr::NameExpr(_) => {}
                    Expr::DottedNameExpr(_) => return None,
                    _ if semantic_aggregate_call_name(ast, node).is_some() => {
                        self.value(rows, node, refused)?
                    }
                    _ => pending.extend(child_expressions(ast, node)),
                }
            }
        }
        let order = of_definition!(ast, definition, |node| node.order_by_clause);
        let plain = |item: Id<OrderItem>| matches!(ast.get(item).expression, Expr::NameExpr(_));
        Some(order.is_none_or(|clause| {
            let items = &ast.get(clause).items;
            items.iter().all(|item| plain(*item)) && (!window || items.is_empty())
        }))
    }

    /// The name that the first query gives to the key `value`.
    fn shown(&self, rows: &OrderedRelation<'_>, value: Expr) -> Option<String> {
        let name = super::repeated::row_name(rows, value)?;
        Some(self.keys.iter().find(|key| key.row == name)?.shown.clone())
    }

    fn name(&mut self, rows: &OrderedRelation<'_>, value: Expr) -> Option<()> {
        let shown = self.shown(rows, value)?;
        self.edit(rows.ast, value, shown)
    }

    /// Writes `text` for `value`, unless the source has it.
    fn edit(&mut self, ast: &Ast, value: Expr, text: String) -> Option<()> {
        if super::written(ast, value).as_ref() == Some(&text) {
            return Some(());
        }
        let place = own_span(ast, value.raw())?;
        self.edits.push(Edit {
            location: crate::py::location(place),
            text: vec![Piece::Text(text)],
        });
        Some(())
    }

    /// Writes what the second query reads for each name and aggregate of `value`.
    fn value(
        &mut self,
        rows: &OrderedRelation<'_>,
        value: Expr,
        refused: &[(Expr, Vec<String>)],
    ) -> Option<()> {
        let ast = rows.ast;
        let mut pending = vec![value];
        while let Some(node) = pending.pop() {
            if node == self.site {
                continue;
            }
            match node {
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) if rows.is_enum_member(node) => {}
                Expr::NameExpr(_) | Expr::DottedNameExpr(_) => self.name(rows, node)?,
                // Each row of the first query is one of the rows that it reads.
                Expr::WindowExpr(id) if self.one && ast.get(id).base.is_none() => {
                    let window = ast.get(id);
                    let (call, spec) = (ast.get(window.call), ast.get(window.spec));
                    let name = window.identity.name.as_str();
                    if ["sum", "avg", "count"].contains(&name) && !call.arguments.is_empty() {
                        let value = Texts::new(ast, node).one(rows, *call.arguments.first()?)?;
                        let part = self.part(&format!("{name}_value"), value);
                        let name = if name == "count" { "sum" } else { name };
                        self.edit(ast, Expr::CallExpr(window.call), format!("{name}({part})"))?;
                    } else {
                        pending.extend(&call.arguments);
                    }
                    pending.extend(&spec.partition_by);
                    pending.extend(spec.order_by.iter().map(|item| ast.get(*item).expression));
                }
                Expr::WindowExpr(_) => return None,
                _ => match semantic_aggregate_call_name(ast, node) {
                    Some(name) => {
                        let reads = refused.iter().any(|(site, _)| *site == node);
                        let text = self.aggregate(rows, node, &name, reads)?;
                        self.edit(ast, node, text)?;
                    }
                    None => pending.extend(child_expressions(ast, node)),
                },
            }
        }
        Some(())
    }

    /// The text of another aggregate over the rows of the first query.
    fn aggregate(
        &mut self,
        rows: &OrderedRelation<'_>,
        node: Expr,
        name: &str,
        refused: bool,
    ) -> Option<String> {
        let texts = Texts::new(rows.ast, node);
        let arguments = &rows.ast.get(texts.call?).arguments;
        let group = rows.group.as_deref().unwrap_or_default();
        let Some(value) = arguments.first() else {
            let lines = self.part("lines", "count()".to_owned());
            return Some(format!("sum({lines})"));
        };
        if refused && !self.one {
            return texts.over_keys(rows, *value, group, &self.keys, None);
        }
        let outer = match name {
            "sum" | "count" => "sum",
            "min" | "max" => name,
            "avg" | "median" | "stddev" | "variance" | "pstdev" | "pvariance" if self.one => name,
            _ => return None,
        };
        let text = texts.value(rows, *value, None, CONDITION)?;
        let inner = if ["count", "min", "max"].contains(&name) {
            name
        } else {
            "sum"
        };
        let part = self.part(&format!("{name}_value"), format!("{inner}({text})"));
        Some(format!("{outer}({part})"))
    }

    /// The name of `value`, an aggregate that the first query selects.
    fn part(&mut self, name: &str, value: String) -> String {
        if let Some((name, _)) = self.parts.iter().find(|(_, known)| *known == value) {
            return name.clone();
        }
        let taken: Vec<Key> = (self.parts.iter())
            .map(|(name, _)| Key {
                row: name.clone(),
                shown: name.clone(),
            })
            .chain(self.keys.iter().cloned())
            .collect();
        let name = free(name, &taken, &self.lets);
        self.parts.push((name.clone(), value));
        name
    }
}

/// The span of a node that the author wrote in this place.
fn own_span(ast: &Ast, node: NodeId) -> Option<&Span> {
    Some(span(ast, node)).filter(|span| span.occurrence == 0)
}

fn head(ast: &Ast, definition: TableDefOrQueryDef) -> Option<Head> {
    let nodes: Vec<NodeId> = of_definition!(ast, definition, |node| {
        if !node.named_windows.is_empty() {
            return None;
        }
        (node.naming_declarations.iter().map(|id| id.raw()))
            .chain([node.from_clause.raw()])
            .chain(node.join_clauses.iter().map(|id| id.raw()))
            .chain(node.join_filters.iter().map(|id| id.raw()))
            .chain(
                (node.let_clause.iter())
                    .flat_map(|id| &ast.get(*id).bindings)
                    .map(|id| id.raw()),
            )
            .chain(node.where_clause.map(|id| id.raw()))
            .collect()
    });
    let spans: Option<Vec<&Span>> = nodes.into_iter().map(|node| own_span(ast, node)).collect();
    let spans = spans?;
    Some(Head {
        first: spans.iter().map(|span| span.line).min()?,
        last: spans.iter().map(|span| span.end_line).max()?,
    })
}

/// A name for the first query of `node` that no other relation has.
fn first_name(ast: &Ast, node: NodeId) -> Option<String> {
    let own = ast.node(node).text_field("name")?;
    let taken: HashSet<&str> = (ast.ids())
        .map(|id| ast.node(id))
        .filter(|node| {
            matches!(
                node.kind(),
                NodeKind::TableDef
                    | NodeKind::QueryDef
                    | NodeKind::SourceDef
                    | NodeKind::SetRelationDef
                    | NodeKind::ValuesRelationDef
            )
        })
        .filter_map(|node| node.text_field("name"))
        .collect();
    ["first", "rows", "parts"]
        .iter()
        .map(|end| format!("{own}_{end}"))
        .find(|name| !taken.contains(name.as_str()))
}
