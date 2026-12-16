//! Structural observations for a reviewer. Nested expression reads, views,
//! triggers, search paths and grants cannot be inferred from FROM clauses.
use super::effects::object_name;
use serde_json::{Value, json};
use sqlparser::ast::{
    FromTable, Ident, JoinOperator, Query, SetExpr, Statement, TableFactor, TableWithJoins,
    UpdateTableFromKind,
};

fn label(id: &Ident) -> Value {
    if id.quote_style == Some('\'') {
        return Value::Null;
    }
    json!({"name":id.value,"quote":id.quote_style})
}

#[derive(Default)]
struct Review {
    inputs: Vec<Value>,
    blocks: Vec<Value>,
    unions: Vec<Value>,
    unknown_inputs: usize,
}

impl Review {
    fn factor(&mut self, t: &TableFactor, scope: &str, position: &str) {
        let (name, alias, kind) = match t {
            TableFactor::Table {
                name,
                alias,
                args: None,
                ..
            } => (object_name(name), alias, "named"),
            TableFactor::Derived {
                subquery, alias, ..
            } => {
                self.query(subquery, &format!("{scope}/derived/{}", self.inputs.len()));
                (Value::Null, alias, "derived")
            }
            _ => {
                self.unknown_inputs += 1;
                self.inputs
                    .push(json!({"kind":"unknown","scope":scope,"position":position}));
                return;
            }
        };
        if kind == "named" && name.is_null() {
            self.unknown_inputs += 1;
        }
        self.inputs.push(
            json!({"kind":kind,"scope":scope,"position":position,"name":name,
            "alias":alias.as_ref().map(|a|label(&a.name))}),
        );
    }
    fn tables(&mut self, tables: &[TableWithJoins], scope: &str) {
        use JoinOperator::*;
        for t in tables {
            self.factor(&t.relation, scope, "from");
            for j in &t.joins {
                let position = match j.join_operator {
                    Join(_) => "join",
                    Inner(_) => "inner",
                    Left(_) | LeftOuter(_) => "left",
                    Right(_) | RightOuter(_) => "right",
                    FullOuter(_) => "full",
                    CrossJoin(_) => "cross",
                    AsOf { .. } => "asof",
                    _ => "other_join",
                };
                self.factor(&j.relation, scope, position);
            }
        }
    }
    fn body(&mut self, set: &SetExpr, scope: &str) {
        match set {
            SetExpr::Select(s) => self.tables(&s.from, scope),
            SetExpr::Query(q) => self.query(q, scope),
            SetExpr::SetOperation {
                left,
                op,
                set_quantifier,
                right,
            } => {
                self.unions
                    .push(json!({"scope":scope,"operator":op.to_string(),
                    "quantifier":set_quantifier.to_string()}));
                self.body(left, &format!("{scope}/left"));
                self.body(right, &format!("{scope}/right"));
            }
            SetExpr::Insert(stmt)
            | SetExpr::Update(stmt)
            | SetExpr::Delete(stmt)
            | SetExpr::Merge(stmt) => self.statement(stmt, scope),
            SetExpr::Values(_) => {}
            SetExpr::Table(_) => self.unknown_inputs += 1,
        }
    }
    fn query(&mut self, q: &Query, scope: &str) {
        if let Some(with) = &q.with {
            for (idx, cte) in with.cte_tables.iter().enumerate() {
                let nested = format!("{scope}/with/{idx}");
                self.blocks
                    .push(json!({"scope":nested,"name":label(&cte.alias.name),
                    "recursive_keyword":with.recursive,"declared_columns":cte.alias.columns.len(),
                    "materialization_hint":cte.materialized.is_some()}));
                self.query(&cte.query, &nested);
            }
        }
        self.body(&q.body, scope);
    }
    fn statement(&mut self, stmt: &Statement, scope: &str) {
        match stmt {
            Statement::Query(q) => self.query(q, scope),
            Statement::Insert(i) => {
                if let Some(q) = &i.source {
                    self.query(q, scope);
                }
            }
            Statement::Update(u) => {
                self.tables(std::slice::from_ref(&u.table), scope);
                if let Some(UpdateTableFromKind::BeforeSet(t) | UpdateTableFromKind::AfterSet(t)) =
                    &u.from
                {
                    self.tables(t, &format!("{scope}/from"));
                }
            }
            Statement::Delete(d) => {
                let (FromTable::WithFromKeyword(t) | FromTable::WithoutKeyword(t)) = &d.from;
                self.tables(t, scope);
                if let Some(t) = &d.using {
                    self.tables(t, &format!("{scope}/using"));
                }
            }
            Statement::CreateView(v) => self.query(&v.query, scope),
            Statement::CreateTable(t) => {
                if let Some(q) = &t.query {
                    self.query(q, scope);
                }
            }
            Statement::Merge(m) => self.factor(&m.source, scope, "using"),
            _ => self.unknown_inputs += 1,
        }
    }
}

pub(super) fn inspect(stmt: &Statement, dialect: &str) -> Value {
    let mut report = Review::default();
    report.statement(stmt, "statement");
    json!({"target":dialect, "scope":"explicit_table_factors", "inputs":report.inputs,
        "unresolved_shapes":report.unknown_inputs,"complete_lineage":"unknown",
        "cte_blocks":report.blocks,"set_operations":report.unions})
}
