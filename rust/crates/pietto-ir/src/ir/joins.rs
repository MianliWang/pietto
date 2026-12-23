//! Mirror of `pietto.ir.joins` (`src/pietto/ir/joins.py`, 284 lines; Pietto 191f0eed).
//!
//! Lowering of single-file JOIN facts into relation IR. The IR builder calls it for tables and
//! queries with JOIN clauses; join-free relations never reach it.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Expr, FromClause, Id, JoinClause, NameOrDotted, NodeId,
};
use pietto_semantic::_asof_join::conjuncts;
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::model::{
    JoinFieldRef, JoinInfo, RelationJoinsInfo, RowSchema, SemanticModel, ValueType, ValueTypeKind,
};
use pyvalue::{PyError, PyErrorKind};

use crate::ir::lowering::{Lowered, LoweringError, lower_span, lower_value_type, relation_name};
use crate::ir::model::*;

/// py: `ir/joins.py:45`: a JOIN fact that IR lowering cannot use; reported as PIE-I1000 at
/// `node`.
#[derive(Debug, Clone)]
pub struct JoinLoweringError {
    pub node: NodeId,
    pub message: String,
}

fn join_error(node: NodeId, message: &str) -> LoweringError {
    LoweringError::Join(JoinLoweringError {
        node,
        message: message.to_owned(),
    })
}

/// The FROM clause and JOIN clauses of a table or query.
fn join_parts(ast: &Ast, definition: TableDefOrQueryDef) -> (Id<FromClause>, &[Id<JoinClause>]) {
    match definition {
        TableDefOrQueryDef::TableDef(id) => (ast.get(id).from_clause, &ast.get(id).join_clauses),
        TableDefOrQueryDef::QueryDef(id) => (ast.get(id).from_clause, &ast.get(id).join_clauses),
    }
}

/// Python's `==` between two AST nodes (frozen dataclasses compare field values, spans
/// included): the same node, or two whose `pietto-ast-1` encodings are equal.
// shortcut: the encoding also carries an expression's inlined arguments and writes a node
// shared twice as `$ref`, which Python's `==` ignores; upgrade to a field walk if a case differs.
pub(crate) fn ast_value_eq(ast: &Ast, left: NodeId, right: NodeId) -> bool {
    left == right
        || pietto_ast::codec::encode_document(ast, Some(left)).ok()
            == pietto_ast::codec::encode_document(ast, Some(right)).ok()
}

/// py: `ir/joins.py:54`: the JOIN facts `definition` lowers from; None without JOIN clauses.
pub fn join_relation_facts(
    ast: &Ast,
    definition: TableDefOrQueryDef,
    semantic_model: &SemanticModel,
) -> Lowered<Option<Arc<RelationJoinsInfo>>> {
    let (_, clauses) = join_parts(ast, definition);
    let Some(first) = clauses.first() else {
        return Ok(None);
    };
    match semantic_model.relation_joins.get(&definition) {
        Some(info) if _facts_describe(ast, definition, info) => Ok(Some(info.clone())),
        _ => Err(join_error(first.raw(), "resolved JOIN facts")),
    }
}

/// py: `ir/joins.py:71`: the FROM input at the FROM clause, then each JOIN target at its JOIN
/// clause.
pub fn lower_join_inputs(
    ast: &Ast,
    definition: TableDefOrQueryDef,
    info: &RelationJoinsInfo,
) -> Vec<Arc<RelationInputIR>> {
    let (from_clause, _) = join_parts(ast, definition);
    info.inputs
        .iter()
        .map(|item| {
            Arc::new(RelationInputIR {
                ordinal: item.ordinal,
                role: if item.clause.is_none() {
                    RelationInputRoleIR::From
                } else {
                    RelationInputRoleIR::Target
                },
                target: Arc::new(SymbolId {
                    namespace: SymbolNamespace::Relation,
                    name: relation_name(ast, &item.relation).to_owned(),
                }),
                binding: item.binding.clone(),
                visible: item.visible,
                span: lower_span(match item.clause {
                    None => &ast.get(from_clause).span,
                    Some(clause) => &ast.get(clause).span,
                }),
            })
        })
        .collect()
}

/// py: `ir/joins.py:97`: the resolved field reads of one JOIN relation and the inputs they name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinReads {
    pub inputs: Vec<Arc<RelationInputIR>>,
    pub field_reads: IndexMap<Expr, Arc<JoinFieldRef>>,
    pub output_aliases: Option<IndexMap<String, Arc<TypeRefIR>>>,
}

impl JoinReads {
    /// py: line 105: the read as its input's field, qualified by the input's binding.
    pub fn field_ref(
        &self,
        ast: &Ast,
        expression: Expr,
        span: &Arc<SourceSpan>,
        value_type: &Arc<TypeRefIR>,
    ) -> Lowered<Arc<FieldRefIR>> {
        let Some(reference) = self.field_reads.get(&expression) else {
            if let (Some(aliases), Expr::NameExpr(name)) = (&self.output_aliases, expression) {
                let name = &ast.get(name).name;
                if let Some(alias_type) = aliases.get(name) {
                    return Ok(Arc::new(FieldRefIR {
                        name: name.clone(),
                        qualifier: Vec::new(),
                        field: None,
                        span: span.clone(),
                        value_type: alias_type.clone(),
                    }));
                }
            }
            return Err(join_error(expression.raw(), "resolved JOIN field read"));
        };
        Ok(_field_ref(&self.inputs, reference, span, value_type))
    }

    /// py: line 130: a field occurrence with its input identity.
    pub fn field_id(&self, expression: Expr) -> Lowered<Arc<FieldId>> {
        let Some(reference) = self.field_reads.get(&expression) else {
            return Err(join_error(expression.raw(), "resolved JOIN field read"));
        };
        Ok(Arc::new(FieldId {
            owner: Some(self.inputs[reference.input as usize].target.clone()),
            name: reference.field.clone(),
            input: Some(reference.input),
        }))
    }

    /// py: line 142: a resolved group key with the joined tail row's type.
    pub fn group_key_ref(
        &self,
        ast: &Ast,
        expression: NameOrDotted,
        semantic_model: &SemanticModel,
        row_schema: &RowSchema,
    ) -> Lowered<Arc<FieldRefIR>> {
        let expression = name_or_dotted_expr(expression);
        let identity = self.field_id(expression)?;
        let input = identity.input.expect("a JOIN field id names its input");
        let binding = &self.inputs[input as usize].binding;
        let Some(field) = row_schema
            .fields
            .get(&format!("{binding}.{}", identity.name))
        else {
            return Err(join_error(expression.raw(), "resolved JOIN field read"));
        };
        let value_type = lower_value_type(
            ast,
            &ValueType {
                resolved_type: field.resolved_type.clone(),
                nullability: field.nullability,
                kind: ValueTypeKind::Known,
                digits: field.digits,
            },
            semantic_model,
        );
        self.field_ref(
            ast,
            expression,
            &lower_span(pietto_semantic::py::span(ast, expression.raw())),
            &value_type,
        )
    }
}

/// A `NameExpr | DottedNameExpr` as an expression.
pub(crate) fn name_or_dotted_expr(expression: NameOrDotted) -> Expr {
    match expression {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// py: `ir/joins.py:169`: each JOIN in source order, with its `on`.
pub fn lower_joins(
    ast: &Ast,
    info: &RelationJoinsInfo,
    lower_condition: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Vec<Arc<JoinIR>>> {
    info.joins
        .iter()
        .map(|join| _lower_join(ast, join, lower_condition))
        .collect()
}

/// py: `ir/joins.py:179`: a `RelationIR` invariant a JOIN relation breaks becomes a lowering
/// error at its first JOIN; other `ValueError`s pass unchanged.
pub fn report_join_invariants<T>(
    ast: &Ast,
    definition: TableDefOrQueryDef,
    result: Result<T, PyError>,
) -> Lowered<T> {
    match result {
        Err(error) if error.kind == PyErrorKind::ValueError => {
            let (_, clauses) = join_parts(ast, definition);
            match clauses.first() {
                None => Err(LoweringError::Py(error)),
                Some(first) => Err(join_error(
                    first.raw(),
                    &format!("JOIN invariant: {}", error.message),
                )),
            }
        }
        Err(error) => Err(LoweringError::Py(error)),
        Ok(value) => Ok(value),
    }
}

/// py: `ir/joins.py:194`: whether the facts hold one target input and one JOIN per JOIN
/// clause, in order, with the clause's target, kind and `on`, no relationship hop, and field
/// references to these inputs only.
pub fn _facts_describe(
    ast: &Ast,
    definition: TableDefOrQueryDef,
    info: &RelationJoinsInfo,
) -> bool {
    let (_, clauses) = join_parts(ast, definition);
    if info.joins.len() != clauses.len() || info.inputs.len() != clauses.len() + 1 {
        return false;
    }
    for ((item, join), clause_id) in info.inputs[1..].iter().zip(&info.joins).zip(clauses) {
        let clause = ast.get(*clause_id);
        let on = clause.on_clause.map(|on| ast.get(on).expression);
        let same_condition = match (join.condition, on) {
            (None, None) => true,
            (Some(left), Some(right)) => ast_value_eq(ast, left.raw(), right.raw()),
            _ => false,
        };
        if !item
            .clause
            .is_some_and(|item_clause| ast_value_eq(ast, item_clause.raw(), clause_id.raw()))
            || !ast_value_eq(ast, join.clause.raw(), clause_id.raw())
            || relation_name(ast, &item.relation) != clause.target_relation_name
            || item.binding != clause.target_binding_name
            || join.kind != clause.kind
            || !same_condition
            || (clause.on_clause.is_none() && clause.kind != AuthoredJoinKind::Cross)
            || join.relationship.is_some()
            || !join.equalities.is_empty()
            || clause.asof != join.latest.is_some()
        {
            return false;
        }
        if let Some(latest) = &join.latest {
            let Some(time) = joined_time(ast, *clause_id, latest) else {
                return false;
            };
            if latest.input != item.ordinal
                || info.field_reads.get(&time).map(Arc::as_ref) != Some(latest.as_ref())
            {
                return false;
            }
        }
    }
    let ordinals = 0..info.inputs.len() as i64;
    info.field_reads
        .values()
        .all(|reference| ordinals.contains(&reference.input))
}

/// The joined field of the last time comparison, at its authored occurrence.
fn joined_time(ast: &Ast, clause: Id<JoinClause>, latest: &JoinFieldRef) -> Option<Expr> {
    let clause = ast.get(clause);
    let on = ast.get(clause.on_clause?).expression;
    let Expr::ComparisonExpr(comparison) = *conjuncts(ast, on).last()? else {
        return None;
    };
    let comparison = ast.get(comparison);
    let field = match comparison.operator.as_str() {
        ">=" => comparison.right,
        "<=" => comparison.left,
        _ => return None,
    };
    let Expr::DottedNameExpr(id) = field else {
        return None;
    };
    let parts = &ast.get(id).parts;
    (parts.len() == 2 && parts[0] == clause.target_binding_name && parts[1] == latest.field)
        .then_some(field)
}

fn join_kind(kind: AuthoredJoinKind) -> JoinKindIR {
    match kind {
        AuthoredJoinKind::Inner => JoinKindIR::Inner,
        AuthoredJoinKind::Left => JoinKindIR::Left,
        AuthoredJoinKind::Cross => JoinKindIR::Cross,
        AuthoredJoinKind::Right => JoinKindIR::Right,
        AuthoredJoinKind::Full => JoinKindIR::Full,
        AuthoredJoinKind::Semi => JoinKindIR::Semi,
        AuthoredJoinKind::Anti => JoinKindIR::Anti,
    }
}

/// py: `ir/joins.py:244`
pub fn _lower_join(
    ast: &Ast,
    join: &JoinInfo,
    lower_condition: &dyn Fn(Expr) -> Lowered<ExpressionIR>,
) -> Lowered<Arc<JoinIR>> {
    let mut latest = None;
    if let Some(reference) = &join.latest {
        let time = joined_time(ast, join.clause, reference)
            .ok_or_else(|| join_error(join.clause.raw(), "asof JOIN time field"))?;
        match lower_condition(time)? {
            ExpressionIR::FieldRefIR(field) => latest = Some(field),
            _ => return Err(join_error(join.clause.raw(), "asof JOIN time field")),
        }
    }
    let condition = join.condition.map(lower_condition).transpose()?;
    Ok(Arc::new(JoinIR {
        ordinal: join.ordinal,
        kind: join_kind(join.kind),
        source_input: join.source_input,
        source_inferred: join.source_inferred,
        target_input: join.target_input,
        hops: Vec::new(),
        condition,
        null_extends: join.null_extends.clone(),
        span: lower_span(&ast.get(join.clause).span),
        latest,
    }))
}

/// py: `ir/joins.py:270`
pub fn _field_ref(
    inputs: &[Arc<RelationInputIR>],
    reference: &JoinFieldRef,
    span: &Arc<SourceSpan>,
    value_type: &Arc<TypeRefIR>,
) -> Arc<FieldRefIR> {
    let item = &inputs[reference.input as usize];
    Arc::new(FieldRefIR {
        span: span.clone(),
        value_type: value_type.clone(),
        name: reference.field.clone(),
        qualifier: vec![item.binding.clone()],
        field: Some(Arc::new(FieldId {
            owner: Some(item.target.clone()),
            name: reference.field.clone(),
            input: Some(reference.input),
        })),
    })
}
