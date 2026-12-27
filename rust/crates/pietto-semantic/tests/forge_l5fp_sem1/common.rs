//! Helpers of lane l5fp-sem1 beyond the group's `forge` fixtures.
#![allow(dead_code)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AstNode, Expr, Id, QueryDef, SelectItem};
use pietto_diag::errors::Diagnostic;

use crate::forge;

/// `[item.code for item in diagnostics]`.
pub fn codes(diagnostics: &[Arc<Diagnostic>]) -> Vec<String> {
    diagnostics.iter().map(|item| item.code.clone()).collect()
}

/// `str(item.message)`.
pub fn message(diagnostic: &Diagnostic) -> String {
    diagnostic
        .message
        .as_str()
        .expect("a UTF-8 message")
        .to_owned()
}

/// `dataclasses.replace(node, ...)`: a changed copy of an arena node, pushed
/// through its `__post_init__` (as Python re-runs it).
pub fn replaced<T: AstNode + Clone>(
    ast: &mut Ast,
    id: Id<T>,
    change: impl FnOnce(&mut T),
) -> Id<T> {
    let mut forged = ast.get(id).clone();
    change(&mut forged);
    forge::push(ast, forged).expect("a valid forged node")
}

/// `max(index for index, item in enumerate(select_items) if type(item.expression) is WindowExpr)`.
pub fn last_window_ordinal(ast: &Ast, query: Id<QueryDef>) -> usize {
    ast.get(query)
        .select_items
        .iter()
        .rposition(|item| is_window(ast, *item))
        .expect("a window select item")
}

/// `type(item.expression) is WindowExpr`.
pub fn is_window(ast: &Ast, item: Id<SelectItem>) -> bool {
    matches!(ast.get(item).expression, Expr::WindowExpr(_))
}

// ---- the ranking, row_number, distribution and partition files' window programs

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    CallExpr, FromClause, GroupByClause, GroupByItem, LetBinding, LetClause, NameOrDotted,
    SatisfyingClause, Script,
};
use pietto_semantic::py::{
    SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef,
    WindowExpressionAnalysisOrAggregateWindowAnalysisEtc25bfe4 as Analysis,
};
use pietto_semantic::semantic::model::{RowSchema, ValueType};
use pietto_semantic::semantic::window_analysis as wa;
use pietto_semantic::semantic::window_semantics as ws;
use pyvalue::PyStr;

/// One `query <name>:` of the files' `_program(call=..., partition=..., order=...)`.
pub fn window_query(
    name: &str,
    alias: &str,
    call: &str,
    partition: &[&str],
    order: &[&str],
) -> String {
    window_relation("query", name, "rows", alias, call, partition, order)
}

/// One `<kind> <name>:` over `input` of the files' `_program(...)`.
pub fn window_relation(
    kind: &str,
    name: &str,
    input: &str,
    alias: &str,
    call: &str,
    partition: &[&str],
    order: &[&str],
) -> String {
    let mut lines = vec![
        format!("{kind} {name}:"),
        format!("    from {input}"),
        "    select:".to_owned(),
        format!("        {alias} = {call} window("),
    ];
    for (head, values) in [("partition by", partition), ("order by", order)] {
        if !values.is_empty() {
            lines.push(format!("            {head}"));
            lines.push(
                values
                    .iter()
                    .map(|value| format!("                {value}"))
                    .collect::<Vec<_>>()
                    .join(",\n"),
            );
        }
    }
    lines.last_mut().expect("a line").push(')');
    format!("{}\n", lines.join("\n"))
}

/// The `shape Row:` and `source rows` prefix with these field lines.
pub fn window_prefix(fields: &str) -> String {
    format!("shape Row:\n{fields}source rows: Row = postgres.table(\"rows\")\n")
}

/// `_call(function_name)`: `ntile(4)` or `name()`.
pub fn window_call(function_name: &str) -> String {
    if function_name == "ntile" {
        "ntile(4)".to_owned()
    } else {
        format!("{function_name}()")
    }
}

/// A parsed file and its relations: `_parsed_relation` plus `analyze(script)`.
pub struct Direct {
    pub ast: Ast,
    pub script: Id<Script>,
}

pub struct Outcome {
    pub result: Analysis,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub values: IndexMap<Expr, Arc<ValueType>>,
}

impl Outcome {
    /// `type(result) is WindowExpressionAnalysis` and `diagnostics == []`.
    pub fn analysis(&self) -> Arc<ws::WindowExpressionAnalysis> {
        assert!(
            self.diagnostics.is_empty(),
            "{:?}",
            codes(&self.diagnostics)
        );
        match &self.result {
            Analysis::WindowExpressionAnalysis(result) => Arc::clone(result),
            other => panic!("not a WindowExpressionAnalysis: {other:?}"),
        }
    }

    /// `isinstance(result, WindowExpressionUnsupported)` with these codes.
    pub fn assert_unsupported(&self, code: &str) {
        assert!(
            matches!(self.result, Analysis::WindowExpressionUnsupported(_)),
            "not unsupported: {:?}",
            self.result
        );
        assert_eq!(codes(&self.diagnostics), [code]);
    }
}

impl Direct {
    pub fn new(source: &str, path: &str) -> Self {
        let (ast, script) = forge::parse(source, path);
        Self { ast, script }
    }

    /// `parsed.ast.definitions[-1]`.
    pub fn last(&self) -> Id<QueryDef> {
        forge::last_query(&self.ast, self.script)
    }

    /// The query named `name`.
    pub fn query(&self, name: &str) -> Id<QueryDef> {
        self.ast
            .get(self.script)
            .definitions
            .iter()
            .find_map(|definition| match definition {
                pietto_ast::ast_nodes::Definition::QueryDef(query)
                    if self.ast.get(*query).name == name =>
                {
                    Some(*query)
                }
                _ => None,
            })
            .expect("a query")
    }

    /// `_input_schema(script, relation)`: `analyze(script)`'s row schema of
    /// the (parsed, unforged) relation's input.
    pub fn input_schema(&mut self, relation: Id<QueryDef>) -> Arc<RowSchema> {
        let from = self.ast.get(relation).from_clause;
        self.schema_of(from)
    }

    fn schema_of(&mut self, from: Id<FromClause>) -> Arc<RowSchema> {
        let semantic =
            pietto_semantic::semantic::analyzer::analyze(&mut self.ast, self.script, None);
        match semantic.model.from_resolutions[&from] {
            SourceDefOrTableDefOrQueryDef::SourceDef(source) => {
                Arc::clone(&semantic.model.source_row_schemas[&source])
            }
            SourceDefOrTableDefOrQueryDef::TableDef(table) => Arc::clone(
                &semantic.model.relation_row_schemas[&TableDefOrQueryDef::TableDef(table)],
            ),
            SourceDefOrTableDefOrQueryDef::QueryDef(query) => Arc::clone(
                &semantic.model.relation_row_schemas[&TableDefOrQueryDef::QueryDef(query)],
            ),
        }
    }

    /// `window_analysis.analyze_window_expression(definition=relation,
    /// item=relation.select_items[ordinal], selected_output_ordinal=ordinal,
    /// source_id=..., input_schema=_input_schema(script, original), ...)`;
    /// `ordinal` defaults to the first window item.
    pub fn analyze(
        &mut self,
        original: Id<QueryDef>,
        relation: Id<QueryDef>,
        ordinal: Option<usize>,
        source_id: &str,
    ) -> Outcome {
        let original_from = self.ast.get(original).from_clause;
        let from = self.ast.get(relation).from_clause;
        let items = self.ast.get(relation).select_items.clone();
        let definition = TableDefOrQueryDef::QueryDef(relation);
        self.analyze_items(original_from, from, &items, &definition, ordinal, source_id)
    }

    /// [`Direct::analyze`] of the file's last definition, a `table`.
    pub fn analyze_table(&mut self, source_id: &str) -> Outcome {
        let definitions = &self.ast.get(self.script).definitions;
        let Some(pietto_ast::ast_nodes::Definition::TableDef(table)) = definitions.last().copied()
        else {
            panic!("the last definition is not a table");
        };
        let from = self.ast.get(table).from_clause;
        let items = self.ast.get(table).select_items.clone();
        let definition = TableDefOrQueryDef::TableDef(table);
        self.analyze_items(from, from, &items, &definition, None, source_id)
    }

    fn analyze_items(
        &mut self,
        original_from: Id<FromClause>,
        from: Id<FromClause>,
        items: &[Id<SelectItem>],
        definition: &TableDefOrQueryDef,
        ordinal: Option<usize>,
        source_id: &str,
    ) -> Outcome {
        let schema = self.schema_of(original_from);
        let ast = &mut self.ast;
        let ordinal = ordinal.unwrap_or_else(|| {
            items
                .iter()
                .position(|item| is_window(ast, *item))
                .expect("a window item")
        });
        let qualifier = ast.get(from).source_name.clone();
        let (mut values, mut diagnostics) = (IndexMap::new(), Vec::new());
        let result = wa::analyze_window_expression(
            ast,
            definition,
            items[ordinal],
            i64::try_from(ordinal).expect("an ordinal"),
            &PyStr::from(source_id),
            &schema,
            &qualifier,
            &mut values,
            &mut diagnostics,
            None,
            None,
            None,
            None,
            true,
            false,
            false,
            false,
        );
        Outcome {
            result,
            diagnostics,
            values,
        }
    }
}

/// The relation contexts the files graft into a copy of the parsed relation.
#[derive(Clone, Copy)]
pub enum Context {
    /// `group_by_clause=GroupByClause(items=(GroupByItem(key=NameExpr(name)),))`.
    GroupBy(&'static str),
    /// `select_items=(*select_items, SelectItem(alias="aggregate_value",
    /// expression=CallExpr(callee=NameExpr(name), arguments=...)))`:
    /// `count()` or `sum(id)`.
    Aggregate(&'static str),
    /// `satisfying_clause=SatisfyingClause(expression=NameExpr("id"))`.
    Satisfying,
    /// `let_clause=LetClause(bindings=(LetBinding("local_id", NameExpr("id")),))`.
    Let,
}

/// `dataclasses.replace(relation, <context>)`, every node at `relation.span`.
pub fn graft_context(ast: &mut Ast, relation: Id<QueryDef>, context: Context) -> Id<QueryDef> {
    let span = ast.get(relation).span.clone();
    match context {
        Context::GroupBy(key) => {
            let key = forge::name(ast, span.clone(), key);
            let item = ast.push(GroupByItem {
                span: span.clone(),
                key: NameOrDotted::NameExpr(key),
            });
            let clause = ast.push(GroupByClause {
                span,
                items: vec![item],
                grouping_sets: Vec::new(),
            });
            replaced(ast, relation, |query| query.group_by_clause = Some(clause))
        }
        Context::Aggregate(function) => {
            let callee = forge::name(ast, span.clone(), function);
            let arguments = if function == "count" {
                Vec::new()
            } else {
                vec![Expr::NameExpr(forge::name(ast, span.clone(), "id"))]
            };
            let call = ast.push(CallExpr {
                span: span.clone(),
                callee: NameOrDotted::NameExpr(callee),
                arguments,
                aggregate_order_by: Vec::new(),
                by: None,
            });
            let item = ast.push(SelectItem {
                span,
                alias: Some("aggregate_value".to_owned()),
                expression: Expr::CallExpr(call),
            });
            replaced(ast, relation, |query| query.select_items.push(item))
        }
        Context::Satisfying => {
            let id = forge::name(ast, span.clone(), "id");
            let clause = ast.push(SatisfyingClause {
                span,
                expression: Expr::NameExpr(id),
            });
            replaced(ast, relation, |query| {
                query.satisfying_clause = Some(clause)
            })
        }
        Context::Let => {
            let id = forge::name(ast, span.clone(), "id");
            let binding = ast.push(LetBinding {
                span: span.clone(),
                name: "local_id".to_owned(),
                expression: Expr::NameExpr(id),
            });
            let clause = ast.push(LetClause {
                span,
                bindings: vec![binding],
            });
            replaced(ast, relation, |query| query.let_clause = Some(clause))
        }
    }
}

/// `dataclasses.replace(relation, select_items=(first,
/// dataclasses.replace(first, alias=alias)))`, `first` the only item.
pub fn duplicate_window(ast: &mut Ast, relation: Id<QueryDef>, alias: &str) -> Id<QueryDef> {
    let first = ast.get(relation).select_items[0];
    let second = replaced(ast, first, |item| item.alias = Some(alias.to_owned()));
    replaced(ast, relation, |query| {
        query.select_items = vec![first, second]
    })
}
