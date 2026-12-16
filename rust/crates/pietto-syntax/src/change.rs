//! Typed, checked change blocks. A change is selected separately from the
//! read-only Script. Its table declarations never become query sources.
use crate::{
    cst::Cst,
    parser_api::{_MAX_NON_EOF_TOKENS, Diag},
    tokens::*,
};
use pietto_ast::ast_nodes::Span;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod check;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub namespace: Option<Name>,
    pub name: Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Text,
    Bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: Name,
    pub kind: Kind,
    pub nullable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Int(i64),
    Text(String),
    Bool(bool),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub value: Value,
    pub span: Span,
}

pub type Assignment = (Name, Literal);
pub type Filter = (Name, Predicate);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Predicate {
    Equal(Literal),
    Null { negated: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Create(Vec<Column>),
    Add(Column),
    Rename(Name, Name),
    Drop,
    Insert(Vec<Assignment>),
    Update(Vec<Assignment>, Filter),
    Delete(Filter),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapeReference {
    pub name: Name,
    pub declaration: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub span: Span,
    pub table: Relation,
    pub action: Action,
    /// The use site. Each copied column retains the field's own declaration.
    pub shape: Option<ShapeReference>,
    /// The table has no preceding CREATE in this block.
    pub external: bool,
    /// The typed declaration before any renames, for UPDATE and DELETE.
    pub predicate_declaration: Option<Span>,
}

/// Only checked blocks can enter the explicit SQL emitter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    name: Name,
    span: Span,
    statements: Vec<Statement>,
    external_tables: Vec<String>,
}

impl Change {
    pub fn name(&self) -> &str {
        &self.name.text
    }
    pub fn span(&self) -> &Span {
        &self.span
    }
    pub fn statements(&self) -> &[Statement] {
        &self.statements
    }
    pub fn external_tables(&self) -> &[String] {
        &self.external_tables
    }
}

type R<T> = Result<T, Diag>;

fn error(span: &Span, message: &str) -> Diag {
    Diag::err("PIE-P1000", message, span.line, span.column)
}

struct Builder<'c, 'a> {
    c: &'c Cst<'a>,
    path: Option<Arc<pyvalue::PyStr>>,
    shapes: BTreeMap<&'a str, Option<u32>>,
    shape_tokens_left: usize,
}

impl Builder<'_, '_> {
    fn span(&self, n: u32) -> Span {
        let begin = self.c.tk(self.c.n(n).start);
        let end = self
            .c
            .tk(self.c.last_sig(n).expect("a change item has a token"));
        Span {
            path: self.path.clone(),
            line: begin.line,
            column: begin.col + 1,
            end_line: end.line,
            end_column: end.col + 1 + end.text(self.c.src).chars().count() as u32,
            occurrence: 0,
        }
    }

    fn name(&self, n: u32) -> Name {
        Name {
            text: self.c.text(n),
            span: self.span(n),
        }
    }

    fn physical(&self, n: u32) -> R<Name> {
        let name = self.name(n);
        if name.text.len() > 63
            || !name.text.starts_with(|c: char| c.is_ascii_lowercase())
            || !name
                .text
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(error(
                &name.span,
                "Use a physical name of 1 to 63 lowercase ASCII letters, digits or underscores, starting with a letter.",
            ));
        }
        Ok(name)
    }

    fn relation(&self, n: u32) -> R<Relation> {
        let fields = self.c.rules(n, RULE_fieldName);
        let (namespace, name) = match fields.as_slice() {
            [name] => (None, *name),
            [prefix, name] => (Some(self.physical(*prefix)?), *name),
            _ => {
                return Err(error(
                    &self.span(n),
                    "Expected a table name with at most one namespace.",
                ));
            }
        };
        Ok(Relation {
            namespace,
            name: self.physical(name)?,
        })
    }

    fn column(&self, n: u32) -> R<Column> {
        let name = self.physical(self.c.rule(n, RULE_fieldName).unwrap())?;
        let ty = self.c.rule(n, RULE_typeExpression).unwrap();
        let base = self.c.rule(ty, RULE_typeReference).unwrap();
        let kind = match self.c.text(base).as_str() {
            "Int" => Kind::Int,
            "Text" => Kind::Text,
            "Bool" => Kind::Bool,
            _ => {
                return Err(error(
                    &self.span(ty),
                    "A change column needs Int, Bool or Text, optionally followed by '| None'.",
                ));
            }
        };
        let nullable = if let Some(modifier) = self.c.rule(ty, RULE_nullabilityModifier) {
            if !self.c.has_tok(modifier, PIPE) {
                return Err(error(
                    &self.span(modifier),
                    "Write '| None' for a nullable change column.",
                ));
            }
            true
        } else {
            false
        };
        Ok(Column {
            name,
            kind,
            nullable,
        })
    }

    fn shape_columns(&mut self, shape: Name) -> R<(ShapeReference, Vec<Column>)> {
        let Some(Some(node)) = self.shapes.get(shape.text.as_str()).copied() else {
            return Err(error(
                &shape.span,
                "CREATE TABLE needs exactly one shape of this name in the same file.",
            ));
        };
        // One short reference can repeat a large declaration many times.
        let definition = self.c.n(node);
        self.shape_tokens_left = self
            .shape_tokens_left
            .checked_sub((definition.end - definition.start) as usize)
            .ok_or_else(|| {
                error(
                    &shape.span,
                    "Expanded change shapes exceed the file's token budget.",
                )
            })?;
        let body = self.c.rule(node, RULE_shapeBody).unwrap();
        let mut columns = Vec::new();
        for item in self.c.rules(body, RULE_shapeItem) {
            let Some(field) = self.c.rule(item, RULE_fieldDefinition) else {
                return Err(error(
                    &self.span(item),
                    "A change shape cannot include checks, unique clauses or indexes.",
                ));
            };
            if self.c.rule(field, RULE_fieldModifier).is_some()
                || self.c.rule(field, RULE_fieldDeriveClause).is_some()
            {
                return Err(error(
                    &self.span(field),
                    "A change shape needs plain columns without derived values, annotations or constraints.",
                ));
            }
            columns.push(self.column(field)?);
        }
        Ok((
            ShapeReference {
                name: shape,
                declaration: self.span(node),
            },
            columns,
        ))
    }

    fn literal(&self, n: u32) -> R<Literal> {
        let span = self.span(n);
        let c = self.c;
        let value = match c.tk(c.n(n).start).ty {
            TRUE => Value::Bool(true),
            FALSE => Value::Bool(false),
            NONE => Value::None,
            STRING => {
                let raw = c.tk_text(c.n(n).start);
                if !raw.starts_with('"') || raw.contains('\\') || raw.chars().any(char::is_control)
                {
                    return Err(error(
                        &span,
                        "Use double-quoted change text without backslashes or control characters.",
                    ));
                }
                Value::Text(raw[1..raw.len() - 1].to_owned())
            }
            NUMBER | MINUS => {
                let raw = c.text(n);
                let digits = raw.strip_prefix('-').unwrap_or(&raw);
                let Some(number) = raw
                    .parse::<i64>()
                    .ok()
                    .filter(|_| digits.len() == 1 || !digits.starts_with('0'))
                else {
                    return Err(error(
                        &span,
                        "Use a signed 64-bit decimal integer without separators or leading zeros.",
                    ));
                };
                Value::Int(number)
            }
            _ => return Err(error(&span, "Expected a change literal.")),
        };
        Ok(Literal { value, span })
    }

    fn assignments(&self, n: u32) -> R<Vec<Assignment>> {
        self.c
            .rules(n, RULE_changeAssignment)
            .into_iter()
            .map(|item| {
                let name = self.physical(self.c.rule(item, RULE_fieldName).unwrap())?;
                let value = self.literal(self.c.rule(item, RULE_changeLiteral).unwrap())?;
                Ok((name, value))
            })
            .collect()
    }

    fn filter(&self, n: u32) -> R<Filter> {
        let condition = self.c.rule(n, RULE_changePredicate).unwrap();
        let name = self.physical(self.c.rule(condition, RULE_fieldName).unwrap())?;
        let predicate = if let Some(literal) = self.c.rule(condition, RULE_changeLiteral) {
            let literal = self.literal(literal)?;
            if literal.value == Value::None {
                return Err(error(
                    &literal.span,
                    "Use 'is None' instead of '== None' in a change predicate.",
                ));
            }
            Predicate::Equal(literal)
        } else {
            Predicate::Null {
                negated: self.c.has_tok(condition, NOT),
            }
        };
        Ok((name, predicate))
    }

    fn statement(&mut self, n: u32) -> R<Statement> {
        let c = self.c;
        let table = self.relation(c.rule(n, RULE_changeRelation).unwrap())?;
        let mut shape = None;
        let action = match c.tk(c.n(n).start).ty {
            CREATE => Action::Create(match c.rule(n, RULE_identifier) {
                Some(id) => {
                    let (reference, columns) = self.shape_columns(self.name(id))?;
                    shape = Some(reference);
                    columns
                }
                None => c
                    .rules(n, RULE_changeColumn)
                    .into_iter()
                    .map(|field| self.column(field))
                    .collect::<R<_>>()?,
            }),
            ALTER if c.has_tok(n, ADD) => {
                Action::Add(self.column(c.rule(n, RULE_changeColumn).unwrap())?)
            }
            ALTER => {
                let fields = c.rules(n, RULE_fieldName);
                Action::Rename(self.physical(fields[0])?, self.physical(fields[1])?)
            }
            DROP => Action::Drop,
            INSERT => Action::Insert(self.assignments(n)?),
            UPDATE => Action::Update(self.assignments(n)?, self.filter(n)?),
            DELETE => Action::Delete(self.filter(n)?),
            _ => return Err(error(&self.span(n), "Expected a change statement.")),
        };
        Ok(Statement {
            span: self.span(n),
            table,
            action,
            shape,
            external: false,
            predicate_declaration: None,
        })
    }

    fn block(&mut self, n: u32, name: Name) -> R<Change> {
        let mut statements = Vec::new();
        for item in self.c.rules(n, RULE_changeStatement) {
            if statements.len() == 256 {
                return Err(error(
                    &self.span(item),
                    "A single change may contain at most 256 statements.",
                ));
            }
            statements.push(self.statement(item)?);
        }
        let external_tables = check::validate(&mut statements)?;
        Ok(Change {
            name,
            span: self.span(n),
            statements,
            external_tables,
        })
    }
}

pub(crate) fn build(
    c: &Cst<'_>,
    root: u32,
    path: Option<&pyvalue::PyStr>,
) -> Result<Vec<Change>, Vec<Diag>> {
    let blocks = c.rules(root, RULE_changeDefinition);
    if blocks.is_empty() {
        return Ok(Vec::new());
    }
    let mut shapes = BTreeMap::new();
    for def in c.rules(root, RULE_definition) {
        if let Some(shape) = c.rule(def, RULE_shapeDefinition) {
            let id = c.rule(shape, RULE_identifier).unwrap();
            shapes
                .entry(c.tk_text(c.n(id).start))
                .and_modify(|entry| *entry = None)
                .or_insert(Some(shape));
        }
    }
    let mut builder = Builder {
        c,
        path: path.cloned().map(Arc::new),
        shapes,
        shape_tokens_left: _MAX_NON_EOF_TOKENS,
    };
    let mut seen = BTreeSet::new();
    let mut changes = Vec::new();
    let mut errors = Vec::new();
    for block in blocks {
        let name = builder.name(c.rule(block, RULE_identifier).unwrap());
        if !seen.insert(name.text.clone()) {
            errors.push(error(
                &name.span,
                "A change with this name already exists in the file.",
            ));
            continue;
        }
        match builder.block(block, name) {
            Ok(change) => changes.push(change),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(changes)
    } else {
        Err(errors)
    }
}
