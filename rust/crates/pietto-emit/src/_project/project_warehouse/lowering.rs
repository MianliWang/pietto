//! Resolve only the port identities of a verified SELECT. A repeated table has a distinct
//! input use on each side of the join. The two uses never share a column binding.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::super::project_asof_joins::latest_row;
use super::super::project_sql_emission_contract::site_block;
use super::super::project_sql_emission_windows::unsupported_modifier;
use super::{Arc, Ast, E, HashMap, Kind, Plan, Ref, Select, Tables};
use pietto_ast::ast_nodes::{
    AuthoredJoinKind as J, CallExpr, Expr as Syntax, Id as AstId, LiteralValue, WindowExpr,
};
use pietto_ir::ir::model::{SymbolId, SymbolNamespace};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDefinition as Definition, ProjectSQLPlanRefKind as Tag,
};
use pietto_plan::_project::project_sql_plan_aggregation::{aggregate_call, filtered_function};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLStageKind as Stage, read_parameter,
};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoinRows as Rows;
use pietto_plan::_project::project_sql_plan_windows::{
    ProjectSQLWindow, ProjectSQLWindowArgumentRole as Argument,
};
use pietto_project_core::_project::project_total_order::ProjectOrderSite;
use pietto_project_core::_project::window_semantics::WindowDependencyRole as Role;
use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
use pietto_semantic::semantic::aggregates::callee_name;
use pietto_semantic::semantic::total_order::OrderSite;
use pietto_semantic::semantic::window_semantics::WindowFrameExclusion;
use pietto_sql::sql::warehouse::{
    Expr, Frame as WindowFrame, Input, Join, JoinKind, JoinOn, MEMBERS, Order, Result, TEXT,
    TEXT_BYTES,
};
use std::collections::HashSet;

type Id = Arc<Ref>;
type Steps = HashMap<Id, (usize, Vec<(String, Kind)>)>;
const MISSING: &str = "A planned input is missing.";
const UNSUPPORTED: &str = "This query shape has no exact warehouse lowering.";
const PARAMETER: &str = "A limit, frame offset or window argument cannot read a query parameter.";
const EXPANDED: &str =
    "A project statement expands to at most 65,536 expressions. A `let` counts at each read.";

struct Scope<'a> {
    plan: &'a Plan,
    ast: &'a Ast,
    columns: HashMap<Id, Expr>,
    remaining: &'a mut usize,
    nested: &'a mut HashSet<Id>,
    /// The windows that take rows that tie.
    tied: &'a HashSet<AstId<WindowExpr>>,
}

fn pos(id: &Ref) -> Result<usize> {
    usize::try_from(id.position).map_err(|_| MISSING)
}

impl Scope<'_> {
    fn read(&mut self, id: &Id) -> Result<Expr> {
        self.resolve(id, 0)
    }

    fn resolve(&mut self, id: &Id, depth: usize) -> Result<Expr> {
        if depth >= 64 {
            return Err(
                "An expression in a project has at most 64 levels with the path to its columns. Each later join on that path takes two.",
            );
        }
        if *self.remaining == 0 {
            return Err(EXPANDED);
        }
        *self.remaining -= 1;
        if let Some(value) = self.columns.get(id) {
            return Ok(value.clone());
        }
        let next = depth + 1;
        let p = self.plan;
        let i = pos(id)?;
        // A plan ref is an occurrence, not merely a number in a collection.
        macro_rules! at {
            ($items:ident) => {{
                p.$items
                    .get(i)
                    .filter(|v| Arc::ptr_eq(&v.r#ref, id))
                    .ok_or(MISSING)?
            }};
        }
        let read = match id.kind {
            Tag::StagePort => &at!(stage_ports).source,
            Tag::ResultPort => &at!(result_ports).source,
            Tag::Projection => &at!(projections).expression,
            Tag::AggregateProjection => &at!(aggregate_projections).input,
            Tag::WindowProjection => &at!(window_projections).input,
            Tag::Window => return self.window(at!(windows), next),
            Tag::GroupKey => &at!(group_keys).input,
            Tag::LetValue => &at!(let_values).expression,
            Tag::JoinPort => &at!(join_ports).source,
            Tag::Aggregate => {
                let a = at!(aggregates);
                let call = aggregate_call(self.ast, &a.source);
                if !a.order_by.is_empty()
                    || filtered_function(self.ast, Syntax::CallExpr(call)).is_some()
                {
                    return Err(UNSUPPORTED);
                }
                let arg = match a.arguments.as_slice() {
                    [] => None,
                    [only] => Some(self.resolve(only, next)?),
                    _ => return Err(UNSUPPORTED),
                };
                return Expr::aggregate(&callee_name(self.ast, call), arg);
            }
            Tag::OrderExpression => {
                let key = at!(order_expressions);
                if !key.operands.is_empty()
                    || !matches!(
                        key.expression,
                        Syntax::NameExpr(_) | Syntax::DottedNameExpr(_)
                    )
                {
                    return Err("Use a direct ordering column or output name.");
                }
                let target = key.r#use.as_ref().ok_or(MISSING)?;
                let usage = p
                    .order_uses
                    .get(pos(target)?)
                    .filter(|u| Arc::ptr_eq(&u.r#ref, target))
                    .ok_or(MISSING)?;
                let [port] = usage.ports.as_slice() else {
                    return Err(UNSUPPORTED);
                };
                port
            }
            Tag::Expression => {
                let node = p
                    .expressions
                    .get(i)
                    .filter(|e| Arc::ptr_eq(e.r#ref(), id))
                    .ok_or(MISSING)?;
                match node {
                    E::ProjectSQLReference(v) => &v.port,
                    E::ProjectSQLJoinedReference(v) => &v.port,
                    E::ProjectSQLMatchReference(v) => &v.port,
                    E::ProjectSQLResultReference(v) => &v.port,
                    E::ProjectSQLWindowReference(v) => &v.port,
                    E::ProjectSQLParameterRead(v) => {
                        let parameter = read_parameter(self.ast, &p.parameters, v.expression)
                            .map_err(|_| MISSING)?;
                        if !Arc::ptr_eq(&parameter, &v.parameter) {
                            return Err(MISSING);
                        }
                        return Ok(Expr::parameter(
                            Kind::named(&parameter.tag, parameter.value_type.digits)?,
                            usize::try_from(parameter.ordinal).map_err(|_| MISSING)?,
                        ));
                    }
                    E::ProjectSQLLiteral(v) => {
                        return self.literal(&self.ast.get(v.expression).value);
                    }
                    E::ProjectSQLCast(cast) => {
                        use pietto_semantic::semantic::{
                            constant_expressions::constant_value,
                            expressions::decimal_constant_type,
                        };
                        let value = self.ast.get(cast.expression).value;
                        p.expressions
                            .get(pos(&cast.value)?)
                            .filter(|v| {
                                Arc::ptr_eq(v.r#ref(), &cast.value) && v.expression() == value
                            })
                            .ok_or(MISSING)?;
                        let ty =
                            decimal_constant_type(self.ast, cast.expression).ok_or(UNSUPPORTED)?;
                        let Kind::Decimal { scale, .. } = Kind::named("Decimal", ty.digits)? else {
                            return Err(UNSUPPORTED);
                        };
                        let (negative, LiteralValue::Decimal(number)) =
                            constant_value(self.ast, value)
                                .and_then(|n| n.at_scale(scale as usize))
                                .and_then(|n| n.written())
                                .ok_or(UNSUPPORTED)?
                        else {
                            return Err(UNSUPPORTED);
                        };
                        return if negative {
                            Expr::decimal(&number.negated())
                        } else {
                            Expr::decimal(&number)
                        };
                    }
                    E::ProjectSQLBetween(v) => {
                        return self
                            .resolve(&v.value, next)?
                            .between(self.resolve(&v.lower, next)?, self.resolve(&v.upper, next)?);
                    }
                    E::ProjectSQLScalarCall(v) => {
                        return self.call(&v.callee_symbol, v.expression, &v.arguments, next);
                    }
                    E::ProjectSQLAggregateArgumentCall(v) => {
                        return self.call(&v.callee_symbol, v.expression, &v.arguments, next);
                    }
                    E::ProjectSQLConditional(v) => {
                        return self.resolve(&v.condition, next)?.choose(
                            self.resolve(&v.when_true, next)?,
                            self.resolve(&v.when_false, next)?,
                        );
                    }
                    E::ProjectSQLMembership(v) if v.options.len() > 128 => return Err(MEMBERS),
                    E::ProjectSQLMembership(v) => {
                        let options = v
                            .options
                            .iter()
                            .map(|item| self.resolve(item, next))
                            .collect::<Result<_>>()?;
                        return self
                            .resolve(&v.value, next)?
                            .membership(options, self.ast.get(v.expression).negated);
                    }
                    E::ProjectSQLComparison(v) => {
                        return self.resolve(&v.left, next)?.binary(
                            &self.ast.get(v.expression).operator,
                            self.resolve(&v.right, next)?,
                        );
                    }
                    E::ProjectSQLBinary(v) => {
                        return self.resolve(&v.left, next)?.binary(
                            &self.ast.get(v.expression).operator,
                            self.resolve(&v.right, next)?,
                        );
                    }
                    E::ProjectSQLIsNull(v) => {
                        return Ok(self
                            .resolve(&v.value, next)?
                            .is_null(self.ast.get(v.expression).negated));
                    }
                    E::ProjectSQLUnary(v) if self.ast.get(v.expression).operator == "not" => {
                        return self.resolve(&v.operand, next)?.negate();
                    }
                    E::ProjectSQLUnary(v) if self.ast.get(v.expression).operator == "-" => {
                        let Some(E::ProjectSQLLiteral(l)) = p.expressions.get(pos(&v.operand)?)
                        else {
                            return Err(UNSUPPORTED);
                        };
                        if !Arc::ptr_eq(&l.r#ref, &v.operand) {
                            return Err(MISSING);
                        }
                        let n = match &self.ast.get(l.expression).value {
                            LiteralValue::Int(n) => n,
                            LiteralValue::Decimal(n) if n.quotient().is_none() => {
                                return Expr::decimal(&n.negated());
                            }
                            _ => return Err(UNSUPPORTED),
                        };
                        let number = n
                            .decimal_unlimited()
                            .parse::<i128>()
                            .ok()
                            .and_then(i128::checked_neg)
                            .and_then(|n| i64::try_from(n).ok())
                            .ok_or("Int out of range.")?;
                        return Ok(Expr::int(number));
                    }
                    _ => return Err(UNSUPPORTED),
                }
            }
            _ => return Err(MISSING),
        };
        self.resolve(read, next)
    }

    fn call(
        &mut self,
        symbol: &SymbolId,
        call: AstId<CallExpr>,
        arguments: &[Id],
        next: usize,
    ) -> Result<Expr> {
        let [value, fallback] = arguments else {
            return Err(UNSUPPORTED);
        };
        if symbol.namespace != SymbolNamespace::Callable
            || symbol.name != "coalesce"
            || callee_name(self.ast, call) != "coalesce"
        {
            return Err(UNSUPPORTED);
        }
        self.resolve(value, next)?
            .fill_int(self.resolve(fallback, next)?)
    }

    fn literal(&mut self, literal: &LiteralValue) -> Result<Expr> {
        match literal {
            LiteralValue::Bool(value) => Ok(Expr::boolean(*value)),
            LiteralValue::Decimal(n) if n.quotient().is_none() => Expr::decimal(n),
            LiteralValue::Date(day) => Expr::date(&day.isoformat()),
            LiteralValue::Int(n) => Ok(Expr::int(
                n.decimal_unlimited()
                    .parse()
                    .map_err(|_| "Int out of range.")?,
            )),
            LiteralValue::Str(value) if value.len() > TEXT_BYTES => Err(TEXT),
            LiteralValue::Str(value) => {
                *self.remaining = self
                    .remaining
                    .checked_sub(value.len() / 16)
                    .ok_or(EXPANDED)?;
                Ok(Expr::text(value))
            }
            _ => Err("Expected a Boolean, Int, exact Decimal, Date or short Text literal."),
        }
    }

    fn window(&mut self, window: &ProjectSQLWindow, depth: usize) -> Result<Expr> {
        let p = self.plan;
        let policy = p
            .window_policies
            .get(pos(&window.policy)?)
            .filter(|v| {
                Arc::ptr_eq(&v.r#ref, &window.policy) && Arc::ptr_eq(&v.window, &window.r#ref)
            })
            .ok_or(MISSING)?;
        if !window.function.namespace.is_empty()
            || unsupported_modifier(policy.modifiers.as_deref()).is_some()
        {
            return Err(UNSUPPORTED);
        }
        if !policy.frame_parameters.is_empty() {
            return Err(PARAMETER);
        }
        let frame = match &policy.specification.frame {
            Frame::ValidatedFrame(f) => {
                let spec = &f.resolved;
                if spec.exclusion != Some(WindowFrameExclusion::NoOthers) {
                    return Err(UNSUPPORTED);
                }
                let edge = |id: Option<
                    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowFrameBound>,
                >|
                 -> Result<_> {
                    let bound = self.ast.get(id.ok_or(MISSING)?);
                    let offset = bound
                        .offset
                        .map(|expr| {
                            let Syntax::LiteralExpr(value) = expr else {
                                return Err(UNSUPPORTED);
                            };
                            let LiteralValue::Int(n) = &self.ast.get(value).value else {
                                return Err(UNSUPPORTED);
                            };
                            n.decimal_unlimited()
                                .parse::<i64>()
                                .map_err(|_| UNSUPPORTED)
                        })
                        .transpose()?;
                    Ok((bound.kind, offset))
                };
                Some(WindowFrame {
                    unit: spec.unit.ok_or(MISSING)?,
                    start: edge(spec.start)?,
                    end: edge(spec.end)?,
                })
            }
            Frame::ValidatedFrameNotApplicable(_) => None,
        };
        let mut value = None;
        // Take the ports of this exact occurrence, not the spelling of a
        // key, which can occur on both sides of a self-join.
        let mut partition = Vec::new();
        let mut order = Vec::new();
        for id in &window.uses {
            let item = p
                .window_uses
                .get(pos(id)?)
                .filter(|v| Arc::ptr_eq(&v.r#ref, id) && Arc::ptr_eq(&v.window, &window.r#ref))
                .ok_or(MISSING)?;
            match item.role {
                Role::RelationInput if item.input.is_none() => {}
                Role::WindowArgument if value.is_none() && item.role_position == 0 => {
                    value = Some(item);
                }
                Role::WindowPartition if item.role_position == partition.len() as i64 => {
                    partition.push(self.resolve(item.input.as_ref().ok_or(MISSING)?, depth)?);
                }
                Role::WindowOrder if item.role_position == order.len() as i64 => {
                    let key = policy.orders.get(order.len()).ok_or(MISSING)?;
                    order.push(Order {
                        expr: self.resolve(item.input.as_ref().ok_or(MISSING)?, depth)?,
                        descending: key.effective_direction == "desc",
                        nulls_first: self.ast.get(key.order_item).null_order().is_first(),
                    });
                }
                _ => return Err(UNSUPPORTED),
            }
        }
        if partition.len() != policy.partitions.len() || order.len() != policy.orders.len() {
            return Err(MISSING);
        }
        let mut arguments = Vec::new();
        for (position, id) in window.arguments.iter().enumerate() {
            let arg = p
                .window_arguments
                .get(pos(id)?)
                .filter(|v| {
                    Arc::ptr_eq(&v.r#ref, id)
                        && Arc::ptr_eq(&v.window, &window.r#ref)
                        && v.position == position as i64
                })
                .ok_or(MISSING)?;
            if arg.parameter.is_some() {
                return Err(PARAMETER);
            }
            if arg.role == Argument::Value {
                let use_of = value.take().ok_or(UNSUPPORTED)?;
                if position != 0
                    || !arg
                        .r#use
                        .as_ref()
                        .is_some_and(|key| Arc::ptr_eq(key, &use_of.r#ref))
                {
                    return Err(MISSING);
                }
                arguments.push(self.resolve(use_of.input.as_ref().ok_or(MISSING)?, depth)?);
            } else {
                let Syntax::LiteralExpr(literal) = arg.expression else {
                    return Err(UNSUPPORTED);
                };
                if arg.r#use.is_some() {
                    return Err(MISSING);
                }
                let literal = &self.ast.get(literal).value;
                if arg.role == Argument::Default && matches!(literal, LiteralValue::None) {
                    continue;
                }
                arguments.push(self.literal(literal)?);
            }
        }
        if value.is_some() {
            return Err(MISSING);
        }
        let tied = self.tied.contains(&window.authored);
        Expr::window(
            &window.function.name,
            arguments,
            partition,
            order,
            frame,
            tied,
        )
    }
}

impl Scope<'_> {
    fn inputs(
        &mut self,
        def: &Definition,
        tables: &Tables,
        steps: &Steps,
    ) -> Result<(Input, Vec<Join>)> {
        let p = self.plan;
        let uses: Vec<_> = p
            .input_uses
            .iter()
            .filter(|u| u.consumer == def.r#ref)
            .collect();
        let mut joins: Vec<_> = p
            .joins
            .iter()
            .filter(|j| j.definition == def.r#ref)
            .collect();
        joins.sort_by_key(|j| j.position);
        if joins.len() > 32 {
            return Err("A query step has at most 32 joins.");
        }
        if uses.len() != joins.len() + 1 {
            return Err("Expected a direct chain of joins.");
        }
        let mut inputs = Vec::new();
        let mut seen = HashSet::new();
        for alias in 0..uses.len() {
            let left = alias == 0;
            let side = if left {
                joins.first().map(|j| &j.inputs.0)
            } else {
                joins.get(alias - 1).map(|j| &j.inputs.1)
            };
            let read = match side {
                Some(id) => Some(
                    p.join_inputs
                        .get(pos(id)?)
                        .filter(|j| Arc::ptr_eq(&j.r#ref, id))
                        .ok_or(MISSING)?,
                ),
                None => None,
            };
            let use_of = match read {
                Some(item) => uses.iter().copied().find(|u| {
                    item.binding_use.as_ref() == Some(&u.r#ref)
                        && item.producer.as_ref() == Some(&u.producer)
                }),
                None => uses.first().copied(),
            }
            .ok_or(MISSING)?;
            if !seen.insert(&use_of.r#ref) {
                return Err(MISSING);
            }
            let (input, fields) = if let Some(table) = tables.get(&use_of.producer) {
                (Input::Table(table.name.clone()), &table.fields)
            } else {
                let (idx, fields) = steps.get(&use_of.producer).ok_or(MISSING)?;
                (Input::Step(*idx), fields)
            };
            let producer = p
                .bindings
                .definitions
                .iter()
                .find(|d| d.r#ref == use_of.producer)
                .ok_or(MISSING)?;
            if fields.len() != use_of.ports.len()
                || producer.exports.len() != fields.len()
                || read.is_some_and(|item| item.ports.len() != fields.len())
            {
                return Err(MISSING);
            }
            for (k, (port, (name, kind))) in use_of.ports.iter().zip(fields).enumerate() {
                let origin = &producer.exports.get(k).ok_or(MISSING)?.r#ref;
                if port.producer_port.as_ref() != Some(origin) {
                    return Err(MISSING);
                }
                let column = Expr::column(*kind, alias, name);
                if let Some(item) = read {
                    let id = item.ports.get(k).ok_or(MISSING)?;
                    let slot = p
                        .join_ports
                        .get(pos(id)?)
                        .filter(|j| Arc::ptr_eq(&j.r#ref, id))
                        .ok_or(MISSING)?;
                    if &slot.source != origin || slot.input.as_ref() != Some(&item.r#ref) {
                        return Err(MISSING);
                    }
                    self.columns.insert(id.clone(), column.clone());
                }
                self.columns.insert(port.r#ref.clone(), column);
            }
            inputs.push(input);
        }
        let mut inputs = inputs.into_iter();
        let from = inputs.next().ok_or(MISSING)?;
        let mut written = Vec::new();
        let mut previous = None;
        for (j, input) in joins.into_iter().zip(inputs) {
            let left = p.join_inputs.get(pos(&j.inputs.0)?).ok_or(MISSING)?;
            if left.predecessor.as_ref() != previous {
                return Err(UNSUPPORTED);
            }
            previous = Some(&j.r#ref);
            let kind = match (j.kind, j.rows) {
                (J::Inner, Rows::MatchedPairs) => JoinKind::Inner,
                (J::Left, Rows::LeftPreserved) => JoinKind::Left,
                (J::Right, Rows::RightPreserved) => JoinKind::Right,
                (J::Full, Rows::BothPreserved) => JoinKind::Full,
                (J::Cross, Rows::CartesianPairs) => JoinKind::Cross,
                _ => return Err(UNSUPPORTED),
            };
            if self.ast.get(j.source.source.r#use.clause).asof {
                let latest = latest_row(self.ast, p, j, Arc::ptr_eq).ok_or(UNSUPPORTED)?;
                if !j.equalities.is_empty() || !self.nested.remove(&latest.any.r#use) {
                    return Err(UNSUPPORTED);
                }
                let pairs = latest
                    .sides
                    .iter()
                    .map(|(a, b)| Ok((self.read(a)?, self.read(b)?)))
                    .collect::<Result<_>>()?;
                written.push(Join {
                    kind,
                    input,
                    on: JoinOn::Latest(pairs),
                });
                continue;
            }
            let mut on = j.on.as_ref().map(|id| self.read(id)).transpose()?;
            if j.equalities.len() > 32 {
                return Err("A join has at most 32 relationship keys.");
            }
            for key in &j.equalities {
                let pair = p
                    .relationship_matches
                    .get(pos(key)?)
                    .filter(|v| v.r#ref == *key && v.join == j.r#ref)
                    .ok_or(MISSING)?;
                let test = self
                    .read(&pair.left)?
                    .binary("=", self.read(&pair.right)?)?;
                on = Some(match on {
                    Some(existing) => existing.binary("and", test)?,
                    None => test,
                });
            }
            written.push(Join {
                kind,
                input,
                on: JoinOn::Test(on),
            });
        }
        Ok((from, written))
    }
}

impl Scope<'_> {
    fn select(mut self, def: &Definition, tables: &Tables, steps: &Steps) -> Result<Select> {
        let p = self.plan;
        let (from, joins) = self.inputs(def, tables, steps)?;
        let own = |id: &Id| {
            p.blocks
                .iter()
                .find(|b| b.r#ref == *id && b.definition == def.r#ref)
        };
        let mut filter = None;
        let mut having = None;
        let mut qualify = None;
        for f in &p.filters {
            let node = p.expressions.get(pos(&f.predicate)?).ok_or(MISSING)?;
            let Some(block) = own(&site_block(&node.site())) else {
                continue;
            };
            let slot = match block.kind {
                Stage::Where => &mut filter,
                Stage::Satisfying => &mut having,
                Stage::Qualify => &mut qualify,
                _ => return Err(UNSUPPORTED),
            };
            if slot.replace(self.read(&f.predicate)?).is_some() {
                return Err(UNSUPPORTED);
            }
        }
        let mut group = Vec::new();
        let mut aggregating = false;
        for a in p.aggregations.iter().filter(|a| a.definition == def.r#ref) {
            if aggregating || !a.sets.is_empty() {
                return Err(UNSUPPORTED);
            }
            aggregating = true;
            for id in &a.keys {
                group.push(self.read(id)?);
            }
        }
        let mut columns = Vec::new();
        for output in &def.exports {
            let direct = p
                .projections
                .iter()
                .find(|r| r.export == output.r#ref)
                .map(|r| &r.r#ref);
            let aggregate = p
                .aggregate_projections
                .iter()
                .find(|r| r.export == output.r#ref)
                .map(|r| &r.r#ref);
            let window = p
                .window_projections
                .iter()
                .find(|r| r.export == output.r#ref)
                .map(|r| &r.r#ref);
            let id = match (direct, aggregate, window) {
                (Some(id), None, None) | (None, Some(id), None) | (None, None, Some(id)) => id,
                _ => return Err("Expected one projection per result column."),
            };
            let value = self.read(id)?;
            columns.push((output.identity.name.clone(), value));
        }
        let boundary = |id: &Id| {
            p.result_boundaries
                .iter()
                .any(|b| b.r#ref == *id && b.definition == def.r#ref)
        };
        let distinct = p.distincts.iter().any(|d| boundary(&d.boundary));
        let mut order = Vec::new();
        for ordering in p.orders.iter().filter(|o| boundary(&o.boundary)) {
            if !order.is_empty() {
                return Err(UNSUPPORTED);
            }
            for id in &ordering.items {
                let item = p
                    .order_items
                    .get(pos(id)?)
                    .filter(|i| i.r#ref == *id)
                    .ok_or(MISSING)?;
                order.push(Order {
                    expr: self.read(&item.value)?,
                    descending: item.source.direction.value() == "desc",
                    nulls_first: self.ast.get(item.source.item).null_order().is_first(),
                });
            }
        }
        let mut limit = None;
        for item in p.result_limits.iter().filter(|i| boundary(&i.boundary)) {
            if limit.is_some() {
                return Err(UNSUPPORTED);
            }
            if item.parameter.is_some() {
                return Err(PARAMETER);
            }
            limit = Some(u64::try_from(item.value.ok_or(MISSING)?).map_err(|_| UNSUPPORTED)?);
        }
        Select {
            from,
            joins,
            filter,
            group,
            having,
            columns,
            distinct,
            order,
            limit,
        }
        .qualify(qualify)
    }
}

fn integers(
    plan: &Plan,
    def: &Definition,
    body: &pietto_plan::_project::project_sql_plan_values::ProjectSQLValuesBody,
) -> Result<Select> {
    use pietto_project_core::_project::project_values::ProjectValuesLiteral as V;
    if body.function.is_some() || body.columns.len() != def.exports.len() {
        return Err(UNSUPPORTED);
    }
    let mut names = Vec::new();
    let mut nullable = Vec::new();
    for (i, (key, port)) in body.columns.iter().zip(&def.exports).enumerate() {
        let column = plan
            .values_columns
            .get(pos(key)?)
            .filter(|c| {
                c.r#ref == *key
                    && c.body == body.r#ref
                    && c.position == i as i64
                    && body.outputs.get(i) == Some(&c.output)
                    && Arc::ptr_eq(&c.field, &port.field)
            })
            .ok_or(MISSING)?;
        if column.source.logical_type != "Int" || column.source.name != port.identity.name {
            return Err("Literal rows require known integer columns.");
        }
        names.push(column.source.name.clone());
        nullable.push(column.source.nullable);
    }
    let mut rows = Vec::new();
    for row in &body.rows {
        if row.len() != names.len() {
            return Err(MISSING);
        }
        let mut values = Vec::new();
        for (value, allows_null) in row.iter().zip(&nullable) {
            values.push(match value {
                V::None if *allows_null => None,
                V::Int(_) => Some(value.as_i64().ok_or("Int out of range.")?),
                _ => return Err("Expected an integer literal or an allowed NULL."),
            });
        }
        rows.push(values);
    }
    Select::integers(names, rows)
}

pub(super) fn lower(ast: &Ast, plan: &Plan, tables: &Tables) -> Result<Vec<Select>> {
    if !plan.bind_uses.is_empty()
        || !plan.captures.is_empty()
        || !plan.single_matches.is_empty()
        || !plan.set_bodies.is_empty()
        || !plan.collects.is_empty()
        || !plan.unnests.is_empty()
    {
        return Err(UNSUPPORTED);
    }
    if plan.bindings.definitions.len() > 128 {
        return Err("A project statement reads at most 128 sources and query steps.");
    }
    if plan.expressions.len() > 4096 {
        return Err("A project statement has at most 4,096 names, literals and operations.");
    }
    let tied = (plan.scope.completed.roots.order_proofs.iter())
        .filter_map(|proof| match proof.site {
            ProjectOrderSite::Relation(OrderSite::Window(window)) if proof.tied => Some(window),
            _ => None,
        })
        .collect();
    // Count expanded visits across the entire statement, including repeated
    // reads of a let value and the bytes copied from its text literals.
    let mut remaining = 65_536;
    // Only the verified second read of an ASOF source may consume a nested use.
    let mut nested = plan
        .expression_block_uses
        .iter()
        .map(|u| u.r#ref.clone())
        .collect();
    let mut found = Steps::new();
    let mut steps = Vec::new();
    for def in &plan.bindings.definitions {
        if tables.contains_key(&def.r#ref) {
            continue;
        }
        if steps.len() >= 64 {
            return Err("At most 64 query steps are supported.");
        }
        let scope = Scope {
            ast,
            plan,
            columns: HashMap::new(),
            remaining: &mut remaining,
            nested: &mut nested,
            tied: &tied,
        };
        let step = if let Some(body) = plan
            .values_bodies
            .iter()
            .find(|b| b.definition == def.r#ref)
        {
            integers(plan, def, body)?
        } else {
            scope.select(def, tables, &found)?
        };
        let fields = step
            .columns
            .iter()
            .map(|(label, expr)| (label.clone(), expr.kind))
            .collect();
        found.insert(def.r#ref.clone(), (steps.len(), fields));
        steps.push(step);
    }
    if !nested.is_empty() {
        return Err(UNSUPPORTED);
    }
    let final_def = plan
        .bindings
        .definitions
        .iter()
        .rev()
        .find(|d| found.contains_key(&d.r#ref))
        .ok_or(MISSING)?;
    if final_def.exports.len() != plan.exports.len()
        || !final_def
            .exports
            .iter()
            .zip(&plan.exports)
            .all(|(a, b)| a.r#ref == b.r#ref)
    {
        return Err("The final step does not own the planned result.");
    }
    Ok(steps)
}
