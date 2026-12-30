//! The edit: a script with one change, and nothing else changed.

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, BlockRelationDef, CallExpr, ComparisonExpr, ConditionalExpr, Definition,
    DottedNameExpr, Expr, Id, JoinClause, JoinOnClause, LetRelationDef, LiteralExpr, LiteralValue,
    NameExpr, NameOrDotted, NodeId, QueryDef, RelationBody, RelationMembershipExpr, Script,
    SelectBody, SelectFrom, SelectItem, Span, TableDef, WhereClause,
};

use super::{Added, Change, Form, Shared, Test, Value};
use crate::semantic::data_rules::{after, and, from_alone, relation};
use crate::semantic::inline_functions::_rebuild;
use crate::semantic::window_stages::stage_key;

/// The output of a relation of keys, which no source can name. It tells a writer whose keys they
/// are: PostgreSQL stores the groups that a partner's keys pick.
pub const PARTNER_KEY: &str = "partner key";
pub const OWN_KEY: &str = "own key";

/// The row of the table in an added `any(...)`, which no source can name.
const ROW: &str = "kept row";

/// Where a relation stands in a script: a declaration, or a relation `let` of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub declaration: String,
    pub local: Option<String>,
}

impl At {
    /// The place of the relation `name`, a declaration or a `let` of the declaration `within`. A
    /// part of a query that the analysis split, which may be a `let` of it, stands where the query
    /// does.
    #[must_use]
    pub fn new(name: &str, within: Option<&str>) -> Self {
        let whole = stage_key(name);
        let within = within.filter(|within| whole != Some(within));
        let name = whole.unwrap_or(name).to_owned();
        match within {
            None => Self {
                declaration: name,
                local: None,
            },
            Some(declaration) => Self {
                declaration: declaration.to_owned(),
                local: Some(name),
            },
        }
    }

    /// The name of the relation of keys that [`with_added`] puts beside it.
    #[must_use]
    pub fn keys(&self) -> String {
        format!("{} keys", self.local.as_ref().unwrap_or(&self.declaration))
    }
}

/// `script` with `change` on the relation at `at`; None where the script has no such relation.
#[must_use]
pub fn with_added<R>(
    ast: &mut Ast,
    script: Id<Script>,
    at: &At,
    change: &Change<R>,
    file: bool,
) -> Option<Id<Script>> {
    let mut changed = ast.get(script).clone();
    let place = (changed.definitions.iter())
        .position(|definition| declared(ast, *definition) == Some(at.declaration.as_str()))?;
    let definition = changed.definitions.get_mut(place)?;
    let keys = match change {
        Change::Keys(added) => with_keys(ast, definition, at, added, file)?,
        Change::Shared(shared) => {
            *definition = with_shared(ast, *definition, at.local.as_deref(), shared)?;
            None
        }
    };
    if let Some((span, body)) = keys {
        let query = relation(ast, &span, at.keys(), body);
        changed.definitions.insert(place, query);
    }
    Some(ast.push(changed))
}

/// Add the tests on the input fields. If the condition also needs a read of
/// the keys, add `any(...)` in a file or `FIELD in KEYS` in a project. Return
/// the new relation of keys where it stands outside the definition.
fn with_keys<R>(
    ast: &mut Ast,
    definition: &mut Definition,
    at: &At,
    added: &Added<R>,
    file: bool,
) -> Option<Option<(Span, SelectBody)>> {
    // The new nodes stand at a test of the reader.
    let span = crate::py::span(ast, added.tests.first()?.written.raw()).clone();
    let input = input_name(ast, *definition, at.local.as_deref())?;
    let mut nodes = Nodes {
        ast,
        next: Box::new(after(&span)),
    };
    let mut tests = nodes.tests(&added.beside, &input);
    let keys = if matches!(added.form, Form::Transfer { .. }) {
        // The test of the key already stands in the input's WHERE.
        None
    } else {
        let field = nodes.key(added, &input, &added.field);
        if file {
            tests.push(nodes.any(added, field));
            None
        } else {
            tests.push(nodes.member(field, at.keys()));
            Some(nodes.keys(added, &span))
        }
    };
    let condition = nodes.all(tests)?;
    if at.local.is_some() {
        *definition = with_local(ast, *definition, at, condition, keys, &span)?;
        return Some(None);
    }
    *definition = filtered(ast, *definition, condition)?;
    Some(keys.map(|body| (span, body)))
}

/// `definition` with the tests of `shared` in the `on` of the last JOIN, of its own or of its
/// relation `local`.
fn with_shared<R>(
    ast: &mut Ast,
    definition: Definition,
    local: Option<&str>,
    shared: &Shared<R>,
) -> Option<Definition> {
    Some(match definition {
        Definition::TableDef(id) if local.is_none() => {
            let mut node = ast.get(id).clone();
            joined(ast, &mut node.join_clauses, shared)?;
            Definition::TableDef(ast.push(node))
        }
        Definition::QueryDef(id) if local.is_none() => {
            let mut node = ast.get(id).clone();
            joined(ast, &mut node.join_clauses, shared)?;
            Definition::QueryDef(ast.push(node))
        }
        Definition::BlockRelationDef(id) => {
            let mut node = ast.get(id).clone();
            match local {
                None => node.body = joined_body(ast, node.body, shared)?,
                Some(name) => {
                    let mut lets = node.let_relations.iter_mut();
                    let local = lets.find(|item| ast.get(**item).name == name)?;
                    let mut changed = ast.get(*local).clone();
                    changed.body = joined_body(ast, changed.body, shared)?;
                    *local = ast.push(changed);
                }
            }
            Definition::BlockRelationDef(ast.push(node))
        }
        _ => return None,
    })
}

fn joined_body<R>(ast: &mut Ast, body: RelationBody, shared: &Shared<R>) -> Option<RelationBody> {
    let RelationBody::SelectBody(id) = body else {
        return None;
    };
    let mut node = ast.get(id).clone();
    joined(ast, &mut node.join_clauses, shared)?;
    Some(RelationBody::SelectBody(ast.push(node)))
}

/// The tests of `shared` after the condition of the last of `joins`: `True if TESTS else False` for
/// those of the joined row, and for those that read the left side too.
fn joined<R>(ast: &mut Ast, joins: &mut [Id<JoinClause>], shared: &Shared<R>) -> Option<()> {
    let last = joins.last_mut()?;
    let mut join = ast.get(*last).clone();
    let clause = ast.get(join.on_clause?).clone();
    if join.target_binding_name != shared.joined {
        return None;
    }
    let span = crate::py::span(ast, shared.tests().next()?.written.raw()).clone();
    let mut nodes = Nodes {
        ast,
        next: Box::new(after(&span)),
    };
    let mut tests = vec![clause.expression];
    for part in [&shared.own, &shared.others] {
        let part = nodes.tests(part, "");
        let Some(condition) = nodes.all(part) else {
            continue;
        };
        let [when_true, when_false] =
            [true, false].map(|value| nodes.literal(LiteralValue::Bool(value)));
        tests.push(Expr::ConditionalExpr(nodes.ast.push(ConditionalExpr {
            span: (nodes.next)(),
            when_true,
            condition,
            when_false,
        })));
    }
    let expression = nodes.all(tests)?;
    join.on_clause = Some(ast.push(JoinOnClause {
        expression,
        ..clause
    }));
    *last = ast.push(join);
    Some(())
}

/// The name of a relation that a script declares.
pub(super) fn declared(ast: &Ast, definition: Definition) -> Option<&str> {
    Some(match definition {
        Definition::TableDef(id) => &ast.get(id).name,
        Definition::QueryDef(id) => &ast.get(id).name,
        Definition::BlockRelationDef(id) => &ast.get(id).name,
        _ => return None,
    })
}

/// The name by which the relation reads its FROM.
fn input_name(ast: &Ast, definition: Definition, local: Option<&str>) -> Option<String> {
    let from = match definition {
        Definition::TableDef(id) => ast.get(id).from_clause,
        Definition::QueryDef(id) => ast.get(id).from_clause,
        Definition::BlockRelationDef(id) => {
            let block = ast.get(id);
            let body = match local {
                None => block.body,
                Some(name) => {
                    let mut lets = block.let_relations.iter().map(|item| ast.get(*item));
                    lets.find(|item| item.name == name)?.body
                }
            };
            match body {
                RelationBody::SelectBody(body) => match ast.get(body).from_clause {
                    SelectFrom::FromClause(from) => from,
                    SelectFrom::TableFunctionFromClause(_) => return None,
                },
                _ => return None,
            }
        }
        _ => return None,
    };
    let from = ast.get(from);
    Some(
        from.binding_name
            .as_ref()
            .unwrap_or(&from.source_name)
            .clone(),
    )
}

/// The clause `where OLD and condition`.
fn narrowed(ast: &mut Ast, old: Option<Id<WhereClause>>, condition: Expr) -> Id<WhereClause> {
    let mut clause = match old {
        Some(old) => ast.get(old).clone(),
        None => WhereClause {
            span: crate::py::span(ast, condition.raw()).clone(),
            expression: condition,
        },
    };
    if old.is_some() {
        let span = clause.span.clone();
        clause.expression = and(ast, clause.expression, condition, &span);
    }
    ast.push(clause)
}

fn filtered(ast: &mut Ast, definition: Definition, condition: Expr) -> Option<Definition> {
    Some(match definition {
        Definition::TableDef(id) => {
            let filter = narrowed(ast, ast.get(id).where_clause, condition);
            let node = TableDef {
                where_clause: Some(filter),
                ..ast.get(id).clone()
            };
            Definition::TableDef(ast.push(node))
        }
        Definition::QueryDef(id) => {
            let filter = narrowed(ast, ast.get(id).where_clause, condition);
            let node = QueryDef {
                where_clause: Some(filter),
                ..ast.get(id).clone()
            };
            Definition::QueryDef(ast.push(node))
        }
        Definition::BlockRelationDef(id) => {
            let body = filtered_body(ast, ast.get(id).body, condition)?;
            let node = BlockRelationDef {
                body,
                ..ast.get(id).clone()
            };
            Definition::BlockRelationDef(ast.push(node))
        }
        _ => return None,
    })
}

fn filtered_body(ast: &mut Ast, body: RelationBody, condition: Expr) -> Option<RelationBody> {
    let RelationBody::SelectBody(id) = body else {
        return None;
    };
    let filter = narrowed(ast, ast.get(id).where_clause, condition);
    let node = SelectBody {
        where_clause: Some(filter),
        ..ast.get(id).clone()
    };
    Some(RelationBody::SelectBody(ast.push(node)))
}

/// The declaration with the condition on its relation `let`, and before that the one of the keys.
fn with_local(
    ast: &mut Ast,
    definition: Definition,
    at: &At,
    condition: Expr,
    keys: Option<SelectBody>,
    span: &Span,
) -> Option<Definition> {
    let Definition::BlockRelationDef(id) = definition else {
        return None;
    };
    let mut block = ast.get(id).clone();
    let place = (block.let_relations.iter())
        .position(|item| Some(&ast.get(*item).name) == at.local.as_ref())?;
    let local = block.let_relations.get_mut(place)?;
    let mut changed = ast.get(*local).clone();
    changed.body = filtered_body(ast, changed.body, condition)?;
    *local = ast.push(changed);
    if let Some(body) = keys {
        let body = ast.push(body);
        let relation = ast.push(LetRelationDef {
            span: span.clone(),
            name: at.keys(),
            captures: Vec::new(),
            body: RelationBody::SelectBody(body),
        });
        block.let_relations.insert(place, relation);
    }
    Some(Definition::BlockRelationDef(ast.push(block)))
}

/// Builds nodes at spans of their own.
struct Nodes<'a> {
    ast: &'a mut Ast,
    next: Box<dyn FnMut() -> Span>,
}

impl Nodes<'_> {
    fn field(&mut self, binding: &str, name: &str) -> Expr {
        Expr::DottedNameExpr(self.ast.push(DottedNameExpr {
            span: (self.next)(),
            parts: vec![binding.to_owned(), name.to_owned()],
        }))
    }

    fn literal(&mut self, value: LiteralValue) -> Expr {
        Expr::LiteralExpr(self.ast.push(LiteralExpr {
            span: (self.next)(),
            value,
        }))
    }

    /// The key `name` of the row `binding` as the condition compares it: `coalesce(KEY, NONE)`
    /// for the relation's own rows.
    fn key<R>(&mut self, added: &Added<R>, binding: &str, name: &str) -> Expr {
        let field = self.field(binding, name);
        match &added.form {
            Form::Own { none } => {
                let none = self.literal(none.clone());
                let callee = NameOrDotted::NameExpr(self.ast.push(NameExpr {
                    span: (self.next)(),
                    name: "coalesce".to_owned(),
                }));
                Expr::CallExpr(self.ast.push(CallExpr {
                    span: (self.next)(),
                    callee,
                    arguments: vec![field, none],
                    aggregate_order_by: Vec::new(),
                    by: None,
                }))
            }
            Form::Partner { .. } | Form::Transfer { .. } => field,
        }
    }

    /// The conditions of `tests`, over the row `binding` or, where their fields name their own, over
    /// the rows of a JOIN.
    fn tests(&mut self, tests: &[Test], binding: &str) -> Vec<Expr> {
        let values = tests.iter().map(|test| &test.value);
        values.map(|value| self.value(value, binding)).collect()
    }

    fn value(&mut self, value: &Value, binding: &str) -> Expr {
        match value {
            Value::Field(name) => match name.split_once('.') {
                Some((binding, name)) => self.field(binding, name),
                None => self.field(binding, name),
            },
            Value::Constant(node) => self.copy(*node, None),
            Value::Node(node, parts) => {
                let parts = parts.iter().map(|part| self.value(part, binding).raw());
                let parts = parts.collect();
                self.copy(*node, Some(parts))
            }
        }
    }

    /// `node` anew, over `operands` in place of its own if they are given.
    fn copy(&mut self, node: Expr, operands: Option<Vec<NodeId>>) -> Expr {
        let Self { ast, next } = self;
        let mut anew =
            |ast: &mut Ast, _: NodeId, node: NodeId| ast.replace_span(node, next()).unwrap_or(node);
        let copied = match operands {
            None => _rebuild(ast, node.raw(), &mut anew, None),
            Some(operands) => {
                let mut operands = operands.into_iter();
                let replaced = ast.replace_children(node.raw(), &mut |field, old| {
                    let operand = (field != "callee").then(|| operands.next()).flatten();
                    operand.unwrap_or(old)
                });
                let replaced = replaced.unwrap_or(node.raw());
                anew(ast, node.raw(), replaced)
            }
        };
        Expr::of(ast, copied).unwrap_or(node)
    }

    fn all(&mut self, tests: Vec<Expr>) -> Option<Expr> {
        tests.into_iter().reduce(|left, right| {
            let span = (self.next)();
            and(self.ast, left, right, &span)
        })
    }

    /// `any(KEY == FIELD and TESTS for ROW in TABLE)`.
    fn any<R>(&mut self, added: &Added<R>, field: Expr) -> Expr {
        let key = self.key(added, ROW, &added.key);
        let equal = Expr::ComparisonExpr(self.ast.push(ComparisonExpr {
            span: (self.next)(),
            left: key,
            operator: "==".to_owned(),
            right: field,
        }));
        let mut tests = vec![equal];
        tests.extend(self.tests(&added.tests, ROW));
        let predicate = self.all(tests).unwrap_or(equal);
        Expr::AnyExpr(self.ast.push(AnyExpr {
            span: (self.next)(),
            predicate,
            binding_name: ROW.to_owned(),
            binding_span: (self.next)(),
            relation_name: added.table.clone(),
            relation_span: (self.next)(),
        }))
    }

    fn member(&mut self, value: Expr, relation_name: String) -> Expr {
        Expr::RelationMembershipExpr(self.ast.push(RelationMembershipExpr {
            span: (self.next)(),
            value,
            relation_name,
            negated: false,
        }))
    }

    /// The body of the relation of keys: `from TABLE where TESTS select KEY`.
    fn keys<R>(&mut self, added: &Added<R>, span: &Span) -> SelectBody {
        let mut body = from_alone(self.ast, span, &added.table);
        let tests = self.tests(&added.tests, &added.table);
        body.where_clause = self.all(tests).map(|expression| {
            self.ast.push(WhereClause {
                span: (self.next)(),
                expression,
            })
        });
        let key = self.key(added, &added.table, &added.key);
        let label = match added.form {
            Form::Partner { .. } | Form::Transfer { .. } => PARTNER_KEY,
            Form::Own { .. } => OWN_KEY,
        };
        body.select_items.push(self.ast.push(SelectItem {
            span: (self.next)(),
            alias: Some(label.to_owned()),
            expression: key,
        }));
        body
    }
}
