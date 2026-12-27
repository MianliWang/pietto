//! Where the MySQL SQL of a single file took the labels of an `enum` by their letters in 0.2.8 and takes
//! them by the declaration now: a `<`, a range, and a sort key that is no column of a table. No text of
//! a source keeps the letters, so each place is only listed.

use std::collections::{HashMap, HashSet};

use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, JoinClause, LetClause, NameOrDotted, Node, NodeId,
    QueryLetDeclaration, SelectFrom, SelectItem, ShapeItem, TypeExpr,
};
use pietto_semantic::semantic::habit_warnings::_nodes;
use pietto_semantic::semantic::model::TypeKind;
use pietto_semantic::semantic::source_connectors::{connector_target, is_set};

use super::{Place, Source};

const TEST: &str = "goes by the order of the enum, where MySQL went by the letters";
const KEY: &str = "sorts by the order of the enum, where MySQL sorted by the letters";

/// Both MySQL changes need the same inputs for each query. Record the enum
/// orderings first, then the UUID comparisons.
pub(super) fn find_mysql(source: &Source<'_>) -> Vec<Place> {
    let ast = source.ast;
    let nodes = _nodes(ast, &[source.script.raw()]);
    // Neither enum columns nor these UUID comparisons were admitted in projects.
    if source.module || !reads_mysql(ast, &nodes) {
        return Vec::new();
    }
    let names = Names::of(source, &nodes);
    let mut places = Vec::new();
    let mut place = |value: NodeId, change| {
        // The parser copies the middle operand of a chain, including its inner tests.
        let span = pietto_semantic::py::span(ast, value);
        if span.occurrence != 0 || names.reads_other(value) {
            return;
        }
        let text = source.text;
        places.push(Place {
            bytes: text.bytes(text.at(span)),
            text: String::new(),
            change,
        });
    };
    for node in &nodes {
        // Follow bindings for operands without a recorded type, such as a name of a `let`.
        let of_enum = |operand: &Expr| {
            names
                .typed(*operand)
                .unwrap_or_else(|| names.held(*node, *operand).is_some())
        };
        match ast.node(*node) {
            Node::ComparisonExpr(test)
                if ["<", "<=", ">", ">="].contains(&test.operator.as_str())
                    && [test.left, test.right].iter().any(of_enum) =>
            {
                place(*node, TEST);
            }
            Node::BetweenExpr(test) if [test.value, test.lower, test.upper].iter().any(of_enum) => {
                place(*node, TEST);
            }
            Node::OrderItem(item) if names.held(*node, item.expression) == Some(Held::Text) => {
                place(item.expression.raw(), KEY);
            }
            _ => {}
        }
    }
    super::uuids::find(source, &nodes, place);
    places
}

/// Whether a source among `nodes` is a table of MySQL.
fn reads_mysql(ast: &Ast, nodes: &[NodeId]) -> bool {
    nodes.iter().any(|node| {
        matches!(ast.node(*node), Node::SourceDef(item)
            if connector_target(ast, item.connector).0 == Some("mysql"))
    })
}

/// What MySQL sorted where a value is an `enum`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The ENUM of a table's column, by its numbers.
    Column,
    /// A text that an expression, a window, a set or VALUES made, by its letters.
    Text,
}

/// What the names of a file stand for.
struct Names<'a> {
    source: &'a Source<'a>,
    /// Final ORDER BY keys, the only keys that can refer to outputs.
    orders: HashSet<NodeId>,
    declared: HashMap<&'a str, NodeId>,
    /// The body that a node stands in, and the relations that the `let` lines of a block name.
    around: HashMap<NodeId, NodeId>,
    local: HashMap<(NodeId, &'a str), NodeId>,
}

/// The clauses of a body that name values: each input with its binding, the `let`s and the outputs.
struct Body<'a> {
    inputs: Vec<(&'a str, &'a str)>,
    /// A `let` line, and the block that several share.
    lines: &'a [Id<QueryLetDeclaration>],
    lets: Option<Id<LetClause>>,
    items: &'a [Id<SelectItem>],
}

impl<'a> Names<'a> {
    fn of(source: &'a Source<'a>, nodes: &[NodeId]) -> Self {
        let ast = source.ast;
        let mut names = Self {
            source,
            orders: HashSet::new(),
            declared: HashMap::new(),
            around: HashMap::new(),
            local: HashMap::new(),
        };
        for node in nodes {
            let (name, own, body) = match ast.node(*node) {
                Node::OrderByClause(order) => {
                    names.orders.extend(order.items.iter().map(|id| id.raw()));
                    continue;
                }
                Node::EnumDef(item) => (Some(&item.name), *node, None),
                Node::TypeDef(item) => (Some(&item.name), *node, None),
                Node::ShapeDef(item) => (Some(&item.name), *node, None),
                Node::SourceDef(item) => (Some(&item.name), *node, None),
                Node::SetRelationDef(item) => (Some(&item.name), item.body.raw(), None),
                Node::TableDef(item) => (Some(&item.name), *node, Some(*node)),
                Node::QueryDef(item) => (Some(&item.name), *node, Some(*node)),
                Node::SelectBody(_) => (None, *node, Some(*node)),
                Node::CheckRuleDef(item) => (None, *node, Some(item.body.raw())),
                Node::BlockRelationDef(item) => {
                    let lets: Vec<_> = (item.let_relations.iter())
                        .map(|id| (ast.get(*id).name.as_str(), ast.get(*id).body.raw()))
                        .collect();
                    for reader in lets.iter().map(|(_, body)| *body).chain([item.body.raw()]) {
                        (names.local)
                            .extend(lets.iter().map(|(name, body)| ((reader, *name), *body)));
                    }
                    (Some(&item.name), item.body.raw(), None)
                }
                _ => continue,
            };
            if let Some(name) = name {
                names.declared.insert(name, own);
            }
            if let Some(body) = body {
                // Parents come first, so the innermost body stays.
                (names.around).extend(_nodes(ast, &[*node]).into_iter().map(|inner| (inner, body)));
            }
        }
        names
    }

    fn body(&self, relation: NodeId) -> Option<Body<'a>> {
        let ast = self.source.ast;
        let (from, joins, lines, lets, items) = match ast.node(relation) {
            Node::TableDef(of) => (
                Some(of.from_clause),
                &of.join_clauses,
                &of.naming_declarations,
                of.let_clause,
                &of.select_items,
            ),
            Node::QueryDef(of) => (
                Some(of.from_clause),
                &of.join_clauses,
                &of.naming_declarations,
                of.let_clause,
                &of.select_items,
            ),
            Node::SelectBody(of) => {
                let from = match of.from_clause {
                    SelectFrom::FromClause(from) => Some(from),
                    SelectFrom::TableFunctionFromClause(_) => None,
                };
                (
                    from,
                    &of.join_clauses,
                    &of.naming_declarations,
                    of.let_clause,
                    &of.select_items,
                )
            }
            _ => return None,
        };
        // The authored tree still has the aliases which modern_inputs follows during checking.
        // Each one can only refer to an earlier line.
        let target = |mut name: &'a str| {
            for line in lines.iter().rev().map(|id| ast.get(*id)) {
                if line.name == name
                    && let Expr::NameExpr(id) = line.expression
                {
                    name = &ast.get(id).name;
                }
            }
            name
        };
        let from = from.map(|from| {
            let from = ast.get(from);
            let binding = from.binding_name.as_ref().unwrap_or(&from.source_name);
            (binding.as_str(), target(&from.source_name))
        });
        let joined = |join: &Id<JoinClause>| {
            let join = ast.get(*join);
            (
                join.target_binding_name.as_str(),
                target(&join.target_relation_name),
            )
        };
        Some(Body {
            inputs: from.into_iter().chain(joins.iter().map(joined)).collect(),
            lines,
            lets,
            items,
        })
    }

    /// The value of the output that a body calls `field`.
    fn output(&self, body: &Body<'a>, field: &str) -> Option<Expr> {
        let mut items = body.items.iter().map(|item| self.source.ast.get(*item));
        let shown = items.find(|item| match &item.alias {
            Some(alias) => alias == field,
            None => self
                .name(item.expression)
                .is_some_and(|(_, name)| name == field),
        });
        Some(shown?.expression)
    }

    /// The value of the `let` that a body calls `name`.
    fn binding(&self, body: &Body<'a>, name: &str) -> Option<Expr> {
        let ast = self.source.ast;
        let lines = body.lines.iter().map(|id| ast.get(*id));
        let lines = lines.map(|item| (&item.name, item.expression));
        let block = body.lets.into_iter().flat_map(|id| &ast.get(id).bindings);
        let block = block.map(|id| (&ast.get(*id).name, ast.get(*id).expression));
        let mut lets = lines.chain(block);
        Some(lets.find(|(own, _)| *own == name)?.1)
    }

    /// A name, with the binding before it.
    fn name(&self, value: Expr) -> Option<(Option<&'a str>, &'a str)> {
        match value {
            Expr::NameExpr(id) => Some((None, &self.source.ast.get(id).name)),
            Expr::DottedNameExpr(id) => match self.source.ast.get(id).parts.as_slice() {
                [binding, field] => Some((Some(binding), field)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether a declaration is an `enum`, or a `type` of one.
    fn is_enum(&self, mut name: &'a str) -> bool {
        let ast = self.source.ast;
        for _ in 0..=self.declared.len() {
            match self.declared.get(name).map(|node| ast.node(*node)) {
                Some(Node::EnumDef(_)) => return true,
                Some(Node::TypeDef(item)) => name = &ast.get(item.base).name,
                _ => break,
            }
        }
        false
    }

    /// Whether the check gave `value` an `enum` type; None where it kept no type.
    fn typed(&self, value: Expr) -> Option<bool> {
        let found = &self
            .source
            .types
            .get(&self.source.span(value))?
            .resolved_type;
        Some(match found.kind {
            TypeKind::Enum => true,
            TypeKind::TypeAlias => self.is_enum(&found.name),
            _ => false,
        })
    }

    /// A part of a computed value that has its type: the check keeps none of a window's value and of
    /// what a `let` names.
    fn part(&self, value: Expr) -> Option<Expr> {
        let ast = self.source.ast;
        let call = |id: Id<CallExpr>| ast.get(id).arguments.clone();
        let parts = match value {
            Expr::WindowExpr(window) => call(ast.get(window).call),
            Expr::CallExpr(id)
                if matches!(ast.get(id).callee, NameOrDotted::NameExpr(name)
                if ["coalesce", "nullif"].contains(&ast.get(name).name.as_str())) =>
            {
                call(id)
            }
            Expr::ConditionalExpr(id) => vec![ast.get(id).when_true, ast.get(id).when_false],
            _ => return None,
        };
        (parts.into_iter()).find(|part| !matches!(part, Expr::LiteralExpr(_)))
    }

    /// How MySQL had the `enum` that `value` is at `node`; None for a value of another type. A name is
    /// followed to its output, its `let` and the relation that has it, up to a table.
    fn held(&self, node: NodeId, mut value: Expr) -> Option<Held> {
        if self.typed(value) == Some(false) {
            return None;
        }
        let mut relation = *self.around.get(&node)?;
        let mut held = Held::Column;
        // The final ORDER BY sees outputs. Windows and ordered aggregates see inputs.
        let mut shown = !matches!(self.source.ast.node(node), Node::OrderItem(_))
            || self.orders.contains(&node);
        // Each step goes to an earlier declaration.
        for _ in 0..=self.around.len() {
            let Some((binding, field)) = self.name(value) else {
                if let Some(of_enum) = self.typed(value) {
                    return of_enum.then_some(Held::Text);
                }
                (value, held, shown) = (self.part(value)?, Held::Text, false);
                continue;
            };
            let body = self.body(relation)?;
            // Only the reader's own clauses read an output.
            let output = shown.then(|| self.output(&body, field)).flatten();
            shown = false;
            if binding.is_none()
                && let Some(own) = output.or_else(|| self.binding(&body, field))
            {
                value = own;
                continue;
            }
            let mut inputs = (body.inputs.iter())
                .filter(|(name, _)| binding.is_none_or(|binding| binding == *name))
                .filter_map(|(_, target)| self.column(relation, target, field));
            let (found, text) = inputs.next()?;
            if text {
                held = Held::Text;
            }
            match found {
                Column::Declared(of) => {
                    return self.is_enum(&self.source.ast.get(of).name).then_some(held);
                }
                Column::Output(body, own) => (relation, value) = (body, own),
            }
        }
        None
    }

    fn named(&self, reader: NodeId, name: &'a str) -> Option<NodeId> {
        let local = self.local.get(&(reader, name));
        local.or_else(|| self.declared.get(name)).copied()
    }

    /// A file can declare sources for several targets. Follow the inputs of this body only.
    fn reads_other(&self, node: NodeId) -> bool {
        let ast = self.source.ast;
        let mut pending: Vec<_> = self.around.get(&node).copied().into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(reader) = pending.pop() {
            if !seen.insert(reader) {
                continue;
            }
            let named = |name| self.named(reader, name);
            match ast.node(reader) {
                Node::SourceDef(source) => {
                    if connector_target(ast, source.connector)
                        .0
                        .is_some_and(|t| t != "mysql")
                    {
                        return true;
                    }
                }
                Node::SetOperationBody(set) => {
                    pending.extend(
                        set.operands
                            .iter()
                            .filter_map(|id| named(&ast.get(*id).relation_name)),
                    );
                }
                _ => {
                    if let Some(body) = self.body(reader) {
                        pending.extend(body.inputs.into_iter().filter_map(|(_, name)| named(name)));
                    }
                }
            }
        }
        false
    }

    /// The column `field` of what `reader` calls `target`, and whether a set or VALUES makes it.
    fn column(&self, reader: NodeId, target: &'a str, field: &str) -> Option<(Column, bool)> {
        let ast = self.source.ast;
        let mut node = self.named(reader, target)?;
        let mut text = false;
        for _ in 0..=self.declared.len() {
            match ast.node(node) {
                // Its first operand names the columns.
                Node::SetOperationBody(set) => {
                    text = true;
                    node = self.named(node, &ast.get(*set.operands.first()?).relation_name)?;
                }
                Node::ValuesBody(values) => {
                    let mut columns = values.columns.iter().map(|column| ast.get(*column));
                    let column = columns.find(|column| column.name == field)?;
                    return Some((Column::Declared(column.r#type), true));
                }
                Node::SourceDef(source) => {
                    let shape = self.declared.get(source.shape_name.as_deref()?)?;
                    let Node::ShapeDef(shape) = ast.node(*shape) else {
                        return None;
                    };
                    let mut fields = shape.items.iter().filter_map(|item| match item {
                        ShapeItem::FieldDef(id) => Some(ast.get(*id)),
                        _ => None,
                    });
                    let found = fields.find(|item| item.name == field)?;
                    let set = ast.cast(node).is_some_and(|id| is_set(ast, id));
                    return Some((Column::Declared(found.type_expr), text || set));
                }
                _ => {
                    let own = self.output(&self.body(node)?, field)?;
                    return Some((Column::Output(node, own), text));
                }
            }
        }
        None
    }
}

/// What a relation has under the name of a column.
enum Column {
    Declared(Id<TypeExpr>),
    /// An output of the body, with its value there.
    Output(NodeId, Expr),
}
