//! The edit: the relation shows what its reader joined it for, and the reader reads that.

use std::collections::{BTreeSet, HashSet};

use pietto_ast::ast_nodes::{
    Ast, AuthoredWindowFrame, AuthoredWindowFrameExclusion, AuthoredWindowFrameKind, BinaryExpr,
    BlockRelationDef, CallExpr, ComparisonExpr, ConditionalExpr, Definition, DottedNameExpr, Expr,
    Id, IsNullExpr, LetRelationDef, LiteralExpr, LiteralValue, ModuleDeclarationKind, NameExpr,
    NameOrDotted, NodeId, Nullability, OrderItem, QueryDef, RelationBody, Script, SelectBody,
    SelectItem, Span, TypeExpr, ValuesBody, ValuesColumn, ValuesRow, WhereClause, WindowExpr,
    WindowSpec, WindowUseKind,
};

use super::super::edit::{At, declared};
use super::{Column, Once, Partner, Read, Step};
use crate::py::span;
use crate::semantic::aggregates::is_semantic_aggregate_call;
use crate::semantic::data_rules::{after, and, from_alone, relation};
use crate::semantic::inline_functions::{_last_occurrence, _rebuild, _tree_nodes};
use crate::semantic::join_fanout::_output_name;
use crate::semantic::window_navigation_analysis::builtin_identity;
use crate::semantic::window_stages::{select_body, stage_table};

/// The columns that the reader reads of its partners: the place of the partner, and the field.
pub(super) type Reads = BTreeSet<(usize, String)>;

/// The output of the relation that shows the field of a partner. No source can name it, so that it
/// meets no name of a program.
pub(super) fn shown_name(partner: &Partner, field: &str) -> String {
    format!("{}: {field}", partner.name)
}

impl At {
    /// The name of the relation as it was, beside the one that shows more.
    pub(super) fn rows(&self) -> String {
        format!("{} rows", self.local.as_ref().unwrap_or(&self.declaration))
    }
}

/// The scripts of the reader and of the relation, which may be one, with one read of the relation;
/// `places` are where the two stand. None where the reader reads something that the relation cannot
/// show, or where a name could have another meaning.
///
/// The `on` of an INNER JOIN says that the fields which it compares are never None, and a `where`
/// says nothing of that. So a project, whose columns tell it, keeps such a JOIN, with a relation of
/// one constant row. A `file`, whose text tells no such thing, has the condition in the `where`.
#[must_use]
pub fn with_one_read<R>(
    ast: &mut Ast,
    scripts: [Id<Script>; 2],
    places: [&At; 2],
    once: &Once<R>,
    file: bool,
) -> Option<[Id<Script>; 2]> {
    let one = scripts[0] == scripts[1];
    let mut reads = Reads::new();
    let mut constant = Vec::new();
    let mut reader = edited(ast, scripts[0], places[0], &mut |ast, body| {
        if !file {
            constant = kept_joins(ast, &body, once);
        }
        read_from_one(ast, body, once, &constant, &mut reads)
    })?;
    if !constant.is_empty() {
        reader = with_rows(ast, reader, places[0], &constant)?;
    }
    let reader = without_lets(ast, reader, places[0], once)?;
    let script = if one { reader } else { scripts[1] };
    let relation = with_shown(ast, script, places[1], once, &reads)?;
    Some([if one { relation } else { reader }, relation])
}

/// `script` with another body of the relation at `at`.
fn edited(
    ast: &mut Ast,
    script: Id<Script>,
    at: &At,
    edit: &mut dyn FnMut(&mut Ast, SelectBody) -> Option<SelectBody>,
) -> Option<Id<Script>> {
    let mut changed = ast.get(script).clone();
    let place = place_of(ast, script, at)?;
    let definition = changed.definitions.get_mut(place)?;
    *definition = match (*definition, &at.local) {
        (Definition::BlockRelationDef(id), local) => {
            let mut block = ast.get(id).clone();
            let body = match local {
                None => &mut block.body,
                Some(name) => {
                    let mut lets = block.let_relations.iter_mut();
                    let item = lets.find(|item| ast.get(**item).name == *name)?;
                    let mut local = ast.get(*item).clone();
                    local.body = edited_body(ast, local.body, edit)?;
                    *item = ast.push(local);
                    changed.definitions[place] = Definition::BlockRelationDef(ast.push(block));
                    return Some(ast.push(changed));
                }
            };
            *body = edited_body(ast, *body, edit)?;
            Definition::BlockRelationDef(ast.push(block))
        }
        (Definition::TableDef(id), None) => {
            let body = select_body(ast, id.raw())?;
            let body = edit(ast, ast.get(body).clone())?;
            let body = ast.push(body);
            let table = stage_table(ast, &ast.get(id).name, body)?;
            Definition::TableDef(ast.push(table))
        }
        (Definition::QueryDef(id), None) => {
            let body = select_body(ast, id.raw())?;
            let body = edit(ast, ast.get(body).clone())?;
            let QueryDef {
                span,
                name,
                parameters,
                ..
            } = ast.get(id).clone();
            let Definition::QueryDef(query) = relation(ast, &span, name, body) else {
                return None;
            };
            let query = QueryDef {
                parameters,
                ..ast.get(query).clone()
            };
            Definition::QueryDef(ast.push(query))
        }
        _ => return None,
    };
    Some(ast.push(changed))
}

fn edited_body(
    ast: &mut Ast,
    body: RelationBody,
    edit: &mut dyn FnMut(&mut Ast, SelectBody) -> Option<SelectBody>,
) -> Option<RelationBody> {
    let RelationBody::SelectBody(id) = body else {
        return None;
    };
    let body = edit(ast, ast.get(id).clone())?;
    Some(RelationBody::SelectBody(ast.push(body)))
}

/// `script` without the relation `let`s of the reader's declaration that only the partners were: one that
/// nothing reads is refused.
fn without_lets<R>(
    ast: &mut Ast,
    script: Id<Script>,
    at: &At,
    once: &Once<R>,
) -> Option<Id<Script>> {
    let place = place_of(ast, script, at)?;
    let mut changed = ast.get(script).clone();
    let definition = changed.definitions.get_mut(place)?;
    let Definition::BlockRelationDef(id) = *definition else {
        return Some(script);
    };
    let mut block = ast.get(id).clone();
    block.let_relations.retain(|item| {
        let name = &ast.get(*item).name;
        !(once.partners.iter()).any(|partner| partner.relation.as_ref() == Some(name))
    });
    *definition = Definition::BlockRelationDef(ast.push(block));
    Some(ast.push(changed))
}

/// The place of the declaration at `at` in `script`.
pub(super) fn place_of(ast: &Ast, script: Id<Script>, at: &At) -> Option<usize> {
    let mut definitions = ast.get(script).definitions.iter();
    definitions.position(|definition| match *definition {
        Definition::SetRelationDef(id) => ast.get(id).name == at.declaration,
        other => declared(ast, other) == Some(at.declaration.as_str()),
    })
}

/// The body of the reader without the partners: the condition of an INNER JOIN stands in the `where`,
/// and each field of a partner is one of the relation.
fn read_from_one<R>(
    ast: &mut Ast,
    mut body: SelectBody,
    once: &Once<R>,
    constant: &[String],
    reads: &mut Reads,
) -> Option<SelectBody> {
    let names = let_names(ast, &body);
    let mut bare: HashSet<&str> = HashSet::new();
    let fields = once.partners.iter().flat_map(|partner| &partner.bare);
    bare.extend(fields.map(String::as_str));
    // Only a JOIN's condition reads the field where a `let` has its name.
    let shadowed = |ast: &Ast, tests: Vec<Expr>| {
        let read = |node| match Expr::of(ast, node) {
            Some(Expr::NameExpr(id)) => names.contains(&ast.get(id).name),
            _ => false,
        };
        tests
            .into_iter()
            .any(|test| _tree_nodes(ast, test.raw()).into_iter().any(read))
    };
    let conditions = |ast: &Ast, body: &SelectBody| -> Vec<Expr> {
        let joins = body.join_clauses.iter();
        let on = joins.filter_map(|join| ast.get(*join).on_clause);
        let filters = body.join_filters.iter();
        (on.map(|on| ast.get(on).expression))
            .chain(filters.map(|filter| ast.get(*filter).expression))
            .collect()
    };
    if shadowed(ast, conditions(ast, &body)) {
        return None;
    }
    bare.retain(|name| !names.contains(*name));
    for partner in &once.partners {
        without_join(ast, &mut body, partner, constant.contains(&partner.name))?;
    }
    let root = ast.push(body);
    let nodes = _tree_nodes(ast, root.raw());
    let is_bare = |ast: &Ast, node: NodeId| match Expr::of(ast, node) {
        Some(Expr::NameExpr(id)) => bare.contains(ast.get(id).name.as_str()),
        _ => false,
    };
    // An output of the name of such a field may be what a later clause reads.
    for item in &ast.get(root).select_items {
        let field = match (_output_name(ast, *item), ast.get(*item).expression) {
            (Some(name), value) if bare.contains(name) => !matches!(value,
                Expr::NameExpr(_) | Expr::DottedNameExpr(_)
                    if field_of(ast, once, &bare, value.raw()).is_some_and(|(_, field)| field == name)),
            _ => false,
        };
        if field {
            return None;
        }
    }
    // The row of an `any(...)` may have the name of an input, or a field of the name.
    for node in &nodes {
        let row = match Expr::of(ast, *node) {
            Some(Expr::AnyExpr(id)) => &ast.get(id).binding_name,
            Some(Expr::GeneratorExpr(id)) => &ast.get(id).binding_name,
            _ => continue,
        };
        let taken = *row == once.binding || once.partners.iter().any(|item| item.name == *row);
        let within = _tree_nodes(ast, *node);
        if taken || within.into_iter().any(|node| is_bare(ast, node)) {
            return None;
        }
    }
    let mut known = true;
    let renamed = _rebuild(
        ast,
        root.raw(),
        &mut |ast, old, new| {
            if let Some((partner, field)) = field_of(ast, once, &bare, old) {
                let partner_of = once.partners.get(partner);
                let shown = partner_of.filter(|item| {
                    let mut columns = item.columns.iter();
                    columns.any(|(name, _)| *name == field)
                });
                let Some(shown) = shown else {
                    known = false;
                    return new;
                };
                let node = DottedNameExpr {
                    span: span(ast, old).clone(),
                    parts: vec![once.binding.clone(), shown_name(shown, &field)],
                };
                reads.insert((partner, field));
                return ast.push(node).raw();
            }
            let item = ast.cast::<SelectItem>(new).map(|id| ast.get(id));
            if let Some(item) = item.filter(|item| old != new && item.alias.is_none()) {
                let name = ast.cast::<SelectItem>(old);
                let alias = name.and_then(|id| _output_name(ast, id)).map(str::to_owned);
                let named = SelectItem {
                    alias,
                    ..item.clone()
                };
                return ast.push(named).raw();
            }
            new
        },
        None,
    );
    let body = ast.cast::<SelectBody>(renamed).filter(|_| known)?;
    Some(ast.get(body).clone())
}

/// The names of the scalar and relation `let`s of a body.
fn let_names(ast: &Ast, body: &SelectBody) -> HashSet<String> {
    let named = body.naming_declarations.iter();
    let bindings = body.let_clause.map(|clause| &ast.get(clause).bindings);
    (named.map(|item| ast.get(*item).name.clone()))
        .chain((bindings.into_iter().flatten()).map(|item| ast.get(*item).name.clone()))
        .collect()
}

/// The partner and its field that the node reads, by its name or bare, or by `scalar`.
pub(super) fn field_of<R>(
    ast: &Ast,
    once: &Once<R>,
    bare: &HashSet<&str>,
    node: NodeId,
) -> Option<(usize, String)> {
    let named = |name: &str, scalar: bool| {
        let mut partners = once.partners.iter();
        partners.position(|item| item.name == name && (item.read == Read::Scalar) == scalar)
    };
    match Expr::of(ast, node)? {
        Expr::DottedNameExpr(id) => match ast.get(id).parts.as_slice() {
            [name, field] => Some((named(name, false)?, field.clone())),
            _ => None,
        },
        Expr::NameExpr(id) => {
            let name = &ast.get(id).name;
            let mut partners = once.partners.iter();
            let own = partners.position(|partner| partner.bare.contains(name))?;
            (bare.contains(name.as_str())).then(|| (own, name.clone()))
        }
        Expr::RelationScalarExpr(id) => {
            let read = ast.get(id);
            Some((named(&read.relation_name, true)?, read.column_name.clone()))
        }
        _ => None,
    }
}

/// Takes the JOIN of `partner` out of `body`. The condition of an INNER one stands in the `where`,
/// before what the author wrote there: no JOIN after it is a RIGHT or FULL one, so the same rows pass.
/// With `constant` the JOIN stays, with the one row of that name.
fn without_join(
    ast: &mut Ast,
    body: &mut SelectBody,
    partner: &Partner,
    constant: bool,
) -> Option<()> {
    if partner.read == Read::Scalar {
        return Some(());
    }
    let mut joins = body.join_clauses.iter();
    let at = joins.position(|join| ast.get(*join).target_binding_name == partner.name)?;
    (body.naming_declarations).retain(|item| ast.get(*item).name != partner.name);
    if constant {
        let join = body.join_clauses.get_mut(at)?;
        let mut node = ast.get(*join).clone();
        node.target_relation_name = row_name(&partner.name);
        node.target_binding_name = row_name(&partner.name);
        *join = ast.push(node);
        return Some(());
    }
    let join = body.join_clauses.remove(at);
    let on = ast.get(join).on_clause.map(|on| ast.get(on).clone());
    let mut on = on.filter(|_| partner.read == Read::Joined);
    let last = body.join_clauses.len();
    let mut tests: Vec<(Span, Expr)> = Vec::new();
    for filter in std::mem::take(&mut body.join_filters) {
        let mut node = ast.get(filter).clone();
        let count = usize::try_from(node.preceding_join_count).ok()?;
        if count > at {
            node.preceding_join_count -= 1;
            tests.extend(on.take().map(|on| (on.span, on.expression)));
        }
        // What stands behind the last JOIN is part of the `where`.
        if count - usize::from(count > at) >= last {
            tests.push((node.span, node.expression));
        } else {
            body.join_filters.push(ast.push(node));
        }
    }
    tests.extend(on.map(|on| (on.span, on.expression)));
    let mut place = after(&last_step(ast, body)?);
    for (span, test) in tests.into_iter().rev() {
        body.where_clause = Some(match body.where_clause {
            Some(clause) => {
                let mut clause = ast.get(clause).clone();
                clause.expression = and(ast, test, clause.expression, &span);
                ast.push(clause)
            }
            None => ast.push(WhereClause {
                span: place(),
                expression: test,
            }),
        });
    }
    Some(())
}

/// The partners whose JOIN has a condition that stays.
fn kept_joins<R>(ast: &Ast, body: &SelectBody, once: &Once<R>) -> Vec<String> {
    let joined = |name: &String| {
        let mut partners = once.partners.iter();
        partners.any(|partner| partner.read == Read::Joined && partner.name == *name)
    };
    let joins = body.join_clauses.iter().map(|join| ast.get(*join));
    let conditions =
        joins.filter(|join| join.on_clause.is_some() && joined(&join.target_binding_name));
    conditions
        .map(|join| join.target_binding_name.clone())
        .collect()
}

/// The relation of one row that a JOIN has in place of `partner`.
pub(super) fn row_name(partner: &str) -> String {
    format!("{partner} row")
}

/// `script` with the relation of one constant row for each of `partners`, before the declaration at
/// `at` that reads them.
fn with_rows(
    ast: &mut Ast,
    script: Id<Script>,
    at: &At,
    partners: &[String],
) -> Option<Id<Script>> {
    let mut changed = ast.get(script).clone();
    let place = place_of(ast, script, at)?;
    let mut next = fresh(ast, script, *changed.definitions.get(place)?)?;
    for name in partners.iter().map(|partner| row_name(partner)) {
        let mut definitions = changed.definitions.iter();
        if definitions.any(|item| declared(ast, *item) == Some(name.as_str())) {
            continue;
        }
        let whole = TypeExpr {
            span: next(),
            name: "Int".to_owned(),
            arguments: Vec::new(),
            nullability: Nullability::NotNull,
        };
        let column = ValuesColumn {
            span: next(),
            name: "one".to_owned(),
            r#type: ast.push(whole),
        };
        let value = LiteralExpr {
            span: next(),
            value: LiteralValue::Int(1.into()),
        };
        let row = ValuesRow {
            span: next(),
            values: vec![Expr::LiteralExpr(ast.push(value))],
        };
        let body = ValuesBody {
            span: next(),
            columns: vec![ast.push(column)],
            rows: vec![ast.push(row)],
        };
        let relation = BlockRelationDef {
            span: next(),
            name,
            kind: ModuleDeclarationKind::Query,
            parameters: Vec::new(),
            let_relations: Vec::new(),
            body: RelationBody::ValuesBody(ast.push(body)),
        };
        let relation = Definition::BlockRelationDef(ast.push(relation));
        changed.definitions.insert(place, relation);
    }
    Some(ast.push(changed))
}

/// Places after `definition` that no node of the script has.
fn fresh(
    ast: &Ast,
    script: Id<Script>,
    definition: Definition,
) -> Option<impl FnMut() -> Span + use<>> {
    let occurrence = _last_occurrence(ast, script.raw()).checked_add(1)?;
    Some(after(&Span {
        occurrence,
        ..span(ast, definition.raw()).clone()
    }))
}

/// The place of the last step of `body` before its `where`: its FROM, a JOIN or a `let`.
fn last_step(ast: &Ast, body: &SelectBody) -> Option<Span> {
    let joins = body.join_clauses.iter().map(|join| join.raw());
    let names = body.naming_declarations.iter().map(|item| item.raw());
    let windows = body.named_windows.iter().map(|item| item.raw());
    let lets = body.let_clause.iter().map(|clause| clause.raw());
    let steps = std::iter::once(body.from_clause.raw())
        .chain(joins)
        .chain(windows);
    let spans = steps.chain(names).chain(lets).map(|node| span(ast, node));
    let last = spans.max_by_key(|span| (span.end_line, span.end_column));
    last.cloned()
}

/// `script` where the relation at `at` has the name of its rows, and one of its own name shows
/// them with the columns that `reads` names.
fn with_shown<R>(
    ast: &mut Ast,
    script: Id<Script>,
    at: &At,
    once: &Once<R>,
    reads: &Reads,
) -> Option<Id<Script>> {
    let mut changed = ast.get(script).clone();
    let place = place_of(ast, script, at)?;
    let definition = *changed.definitions.get(place)?;
    let mut next = fresh(ast, script, definition)?;
    let whole = next();
    let rows = at.rows();
    let mut nodes = Shown {
        next: Box::new(next),
        ast,
        rows: &rows,
    };
    let body = nodes.body(&whole, once, reads)?;
    if let Some(local) = &at.local {
        let Definition::BlockRelationDef(id) = definition else {
            return None;
        };
        let mut block = ast.get(id).clone();
        let own = (block.let_relations.iter()).position(|item| ast.get(*item).name == *local)?;
        let item = block.let_relations.get_mut(own)?;
        let shown = LetRelationDef {
            span: whole,
            name: local.clone(),
            captures: Vec::new(),
            body: RelationBody::SelectBody(ast.push(body)),
        };
        let below = LetRelationDef {
            name: rows,
            ..ast.get(*item).clone()
        };
        *item = ast.push(below);
        let shown = ast.push(shown);
        block.let_relations.insert(own + 1, shown);
        let block = Definition::BlockRelationDef(ast.push(block));
        *changed.definitions.get_mut(place)? = block;
    } else {
        let (below, shown) = renamed(ast, definition, &rows, &whole, body)?;
        *changed.definitions.get_mut(place)? = below;
        changed.definitions.insert(place + 1, shown);
    }
    Some(ast.push(changed))
}

/// `definition` under the name `rows`, and `body` as one of its name and kind; none for a query
/// with parameters, which no other relation reads.
fn renamed(
    ast: &mut Ast,
    definition: Definition,
    rows: &str,
    whole: &Span,
    body: SelectBody,
) -> Option<(Definition, Definition)> {
    let block = |ast: &mut Ast, name: String, kind, body: SelectBody| {
        let body = ast.push(body);
        Definition::BlockRelationDef(ast.push(BlockRelationDef {
            span: whole.clone(),
            name,
            kind,
            parameters: Vec::new(),
            let_relations: Vec::new(),
            body: RelationBody::SelectBody(body),
        }))
    };
    Some(match definition {
        Definition::TableDef(id) => {
            let mut below = ast.get(id).clone();
            let name = std::mem::replace(&mut below.name, rows.to_owned());
            let body = ast.push(body);
            let shown = stage_table(ast, &name, body)?;
            let below = Definition::TableDef(ast.push(below));
            (below, Definition::TableDef(ast.push(shown)))
        }
        Definition::QueryDef(id) if ast.get(id).parameters.is_empty() => {
            let mut below = ast.get(id).clone();
            let name = std::mem::replace(&mut below.name, rows.to_owned());
            let shown = relation(ast, whole, name, body);
            (Definition::QueryDef(ast.push(below)), shown)
        }
        Definition::SetRelationDef(id) => {
            let mut below = ast.get(id).clone();
            let name = std::mem::replace(&mut below.name, rows.to_owned());
            let shown = block(ast, name, below.kind, body);
            (Definition::SetRelationDef(ast.push(below)), shown)
        }
        Definition::BlockRelationDef(id) if ast.get(id).parameters.is_empty() => {
            let mut below = ast.get(id).clone();
            let name = std::mem::replace(&mut below.name, rows.to_owned());
            let shown = block(ast, name, below.kind, body);
            (Definition::BlockRelationDef(ast.push(below)), shown)
        }
        _ => return None,
    })
}

/// Builds the relation that shows more, each node at a span of its own.
struct Shown<'a> {
    ast: &'a mut Ast,
    next: Box<dyn FnMut() -> Span>,
    rows: &'a str,
}

impl Shown<'_> {
    /// `from ROWS select` each field and each column that is read.
    fn body<R>(&mut self, whole: &Span, once: &Once<R>, reads: &Reads) -> Option<SelectBody> {
        let mut body = from_alone(self.ast, whole, self.rows);
        for (field, _) in &once.fields {
            let value = self.field(field);
            self.item(&mut body, field.clone(), value);
        }
        let mut shown: Vec<(String, &Column)> = Vec::new();
        for (partner, field) in reads {
            let partner = once.partners.get(*partner)?;
            let (_, column) = partner.columns.iter().find(|(name, _)| name == field)?;
            let name = shown_name(partner, field);
            // A total that a JOIN and a `scalar` read by one name.
            if let Some((_, other)) = shown.iter().find(|(other, _)| *other == name) {
                if *other != column {
                    return None;
                }
                continue;
            }
            let never = |field: &String| once.fields.contains(&(field.clone(), true));
            let value = self.column(column, partner.read, &never);
            self.item(&mut body, name.clone(), value);
            shown.push((name, column));
        }
        (!shown.is_empty()).then_some(body)
    }

    fn item(&mut self, body: &mut SelectBody, name: String, expression: Expr) {
        let item = SelectItem {
            span: (self.next)(),
            alias: Some(name),
            expression,
        };
        body.select_items.push(self.ast.push(item));
    }

    fn field(&mut self, name: &str) -> Expr {
        let node = DottedNameExpr {
            span: (self.next)(),
            parts: vec![self.rows.to_owned(), name.to_owned()],
        };
        Expr::DottedNameExpr(self.ast.push(node))
    }

    fn literal(&mut self, value: LiteralValue) -> Expr {
        let node = LiteralExpr {
            span: (self.next)(),
            value,
        };
        Expr::LiteralExpr(self.ast.push(node))
    }

    /// The value of a column; `never` tells whether a field of the relation is never None.
    fn column(&mut self, column: &Column, read: Read, never: &dyn Fn(&String) -> bool) -> Expr {
        match column {
            Column::Total(value) => self.total(*value),
            Column::Before(step, field, more) => {
                let mut value = self.before(step, field);
                if *more != 0 {
                    value = self.plus(value, *more);
                } else if read == Read::Joined && never(field) {
                    // An INNER JOIN keeps its condition, which no first row meets.
                    let own = self.field(field);
                    value = self.call("coalesce", vec![value, own]);
                }
                // A row without a number may stand behind the largest one, to which its reader adds 1.
                if read == Read::Kept || *field == step.order && !never(field) {
                    let condition = self.stands_before(step);
                    let when_false = self.literal(LiteralValue::None);
                    value = Expr::ConditionalExpr(self.ast.push(ConditionalExpr {
                        span: (self.next)(),
                        when_true: value,
                        condition,
                        when_false,
                    }));
                }
                value
            }
        }
    }

    /// `value` with each aggregate as a window over all rows.
    fn total(&mut self, value: Expr) -> Expr {
        let Self { ast, next, rows } = self;
        let total = _rebuild(
            ast,
            value.raw(),
            &mut |ast, old, new| {
                let field = match Expr::of(ast, old) {
                    Some(Expr::NameExpr(id)) => Some(ast.get(id).name.clone()),
                    Some(Expr::DottedNameExpr(id)) => ast.get(id).parts.last().cloned(),
                    _ => None,
                };
                if let Some(field) = field {
                    let node = DottedNameExpr {
                        span: next(),
                        parts: vec![(*rows).to_owned(), field],
                    };
                    return ast.push(node).raw();
                }
                let new = ast.replace_span(new, next()).unwrap_or(new);
                match Expr::of(ast, new) {
                    Some(call @ Expr::CallExpr(id)) if is_semantic_aggregate_call(ast, call) => {
                        over(ast, id, Vec::new(), Vec::new(), next()).raw()
                    }
                    _ => new,
                }
            },
            None,
        );
        Expr::of(ast, total).unwrap_or(value)
    }

    fn call(&mut self, name: &str, arguments: Vec<Expr>) -> Expr {
        let callee = NameExpr {
            span: (self.next)(),
            name: name.to_owned(),
        };
        let callee = NameOrDotted::NameExpr(self.ast.push(callee));
        let call = CallExpr {
            span: (self.next)(),
            callee,
            arguments,
            aggregate_order_by: Vec::new(),
            by: None,
        };
        Expr::CallExpr(self.ast.push(call))
    }

    /// `lag(field) window(partition by PARTS order by ORDER)`.
    fn before(&mut self, step: &Step, field: &str) -> Expr {
        let field = self.field(field);
        let parts = step.parts.iter().map(|part| self.field(part)).collect();
        let order = OrderItem {
            span: (self.next)(),
            expression: self.field(&step.order),
            direction: None,
            nulls: None,
        };
        let order = vec![self.ast.push(order)];
        let call = self.call("lag", vec![field]);
        match call {
            Expr::CallExpr(id) => Expr::WindowExpr(over(self.ast, id, parts, order, (self.next)())),
            other => other,
        }
    }

    fn plus(&mut self, value: Expr, more: i64) -> Expr {
        let right = self.literal(LiteralValue::Int(more.unsigned_abs().into()));
        let node = BinaryExpr {
            span: (self.next)(),
            left: value,
            operator: if more < 0 { "-" } else { "+" }.to_owned(),
            right,
        };
        Expr::BinaryExpr(self.ast.push(node))
    }

    /// Whether the row before is the one that the JOIN takes: `PART is not None and ORDER is not None
    /// and lag(ORDER) + 1 == ORDER`. The sum cannot pass the type, since a larger number follows: a
    /// row without one can stand behind the largest of all.
    fn stands_before(&mut self, step: &Step) -> Expr {
        let last = self.before(step, &step.order);
        let left = self.plus(last, 1);
        let right = self.field(&step.order);
        let mut all = Expr::ComparisonExpr(self.ast.push(ComparisonExpr {
            span: (self.next)(),
            left,
            operator: "==".to_owned(),
            right,
        }));
        for field in std::iter::once(&step.order).chain(&step.parts) {
            let value = self.field(field);
            let test = Expr::IsNullExpr(self.ast.push(IsNullExpr {
                span: (self.next)(),
                value,
                negated: true,
            }));
            let span = (self.next)();
            all = and(self.ast, test, all, &span);
        }
        all
    }
}

/// `call window(partition by PARTS order by ORDER)`. Its place holds those of all its parts, as that
/// of a written window does: what the analysis says of a part is said of the window.
fn over(
    ast: &mut Ast,
    call: Id<CallExpr>,
    partition_by: Vec<Expr>,
    order_by: Vec<Id<OrderItem>>,
    mut span: Span,
) -> Id<WindowExpr> {
    let parts = partition_by.iter().map(|part| part.raw());
    let orders = order_by.iter().map(|item| item.raw());
    for part in std::iter::once(call.raw()).chain(parts).chain(orders) {
        for node in _tree_nodes(ast, part) {
            let Some(own) = ast.node(node).span() else {
                continue;
            };
            if (own.line, own.column) < (span.line, span.column) {
                (span.line, span.column) = (own.line, own.column);
            }
            if (own.end_line, own.end_column) > (span.end_line, span.end_column) {
                (span.end_line, span.end_column) = (own.end_line, own.end_column);
            }
        }
    }
    let frame = ast.push(AuthoredWindowFrame {
        kind: AuthoredWindowFrameKind::Omitted,
        unit: None,
        start: None,
        end: None,
        exclusion: AuthoredWindowFrameExclusion::Omitted,
    });
    let spec = ast.push(WindowSpec {
        span: span.clone(),
        partition_by,
        order_by,
        frame,
    });
    let identity = builtin_identity(&crate::semantic::aggregates::callee_name(ast, call));
    ast.push(WindowExpr {
        span,
        call,
        spec,
        identity,
        use_kind: WindowUseKind::Inline,
        base: None,
        nth_direction: None,
        null_treatment: None,
    })
}
