//! Resolve the immutable single-file IR to the compile-only SQL subset.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::{
    Dialect, Expr, Frame, Input, Join, JoinKind, JoinOn, Kind, MEMBERS, Order, Result, Select,
    TEXT, TEXT_BYTES, render,
};
use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::postgres::{OUTPUT_LIMIT_BYTES, over_output_limit, refusal};
use crate::sql::relations::{_relation_dependencies, Relations, measure_apart};
use pietto_ast::ast_nodes::{WindowFrameBoundKind as Edge, WindowFrameUnit as Unit};
use pietto_ir::ir::model::{
    DefinitionIR, ExpressionIR as E, FieldRefIR, FileRelationsIR, JoinKindIR, NullabilityIR,
    OrderDirectionIR, RelationIR, RowSchemaIR, ScriptIR, SourceIR, SourceSpan, StaticValue,
    SymbolId, SymbolNamespace, TypeKindIR, TypeRefIR, WindowFrameBoundIR,
    WindowFrameBoundKindIR as Bound, WindowFrameExclusionIR, WindowFrameUnitIR,
    WindowNthDirectionIR, WindowNullTreatmentIR, WindowSpecIR,
};
use pietto_semantic::semantic::window_stages::is_window_stage;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

type Sources<'a> = HashMap<&'a SymbolId, &'a SourceIR>;

struct Columns<'a> {
    inputs: Vec<(&'a SymbolId, &'a RowSchemaIR)>,
    outputs: Vec<(String, Expr)>,
    remaining: usize,
    tied: &'a BTreeSet<SourceSpan>,
}

fn kind(ty: &TypeRefIR) -> Result<Kind> {
    if ty.canonical_kind != TypeKindIR::Builtin {
        return Err("A warehouse column needs a built-in scalar type.");
    }
    Kind::named(&ty.canonical_name, ty.digits)
}

fn literal(value: &StaticValue) -> Result<Expr> {
    match value {
        StaticValue::Int(i) => Ok(Expr::int(
            i64::try_from(*i).map_err(|_| "Int out of range.")?,
        )),
        StaticValue::Bool(b) => Ok(Expr::boolean(*b)),
        StaticValue::Date(y, m, d) => Expr::date(&StaticValue::date_isoformat(*y, *m, *d)),
        StaticValue::Decimal(n) => Expr::decimal(n),
        StaticValue::Str(s) if s.len() > TEXT_BYTES => Err(TEXT),
        StaticValue::Str(s) => Ok(Expr::text(s)),
        _ => Err("Expected a Boolean, Int, exact Decimal, Date or short Text literal."),
    }
}

impl Columns<'_> {
    fn field(&self, read: &FieldRefIR) -> Result<Expr> {
        let Some(field) = &read.field else {
            if read.qualifier.is_empty() {
                let mut found = self.outputs.iter().filter(|(name, _)| name == &read.name);
                if let (Some((_, expr)), None) = (found.next(), found.next()) {
                    return Ok(expr.clone());
                }
            }
            return Err("Expected an unambiguous output reference.");
        };
        let pos = match field.input {
            Some(n) => usize::try_from(n).map_err(|_| "Invalid input ordinal.")?,
            None if self.inputs.len() == 1 => 0,
            _ => return Err("Missing input ordinal."),
        };
        let (owner, schema) = *self.inputs.get(pos).ok_or("Missing query input.")?;
        if field.owner.as_deref() != Some(owner) || field.name != read.name {
            return Err("The field does not belong to this input.");
        }
        let column = schema
            .fields
            .iter()
            .find(|f| f.name == field.name)
            .ok_or("Unknown input column.")?;
        let value = kind(&column.type_ref)?;
        if value != kind(&read.value_type)? {
            return Err("The input column has a different type.");
        }
        Ok(Expr::column(value, pos, &field.name))
    }

    fn expr(&mut self, expr: &E, depth: usize) -> Result<Expr> {
        if depth > 48 {
            return Err("An expression in a file has at most 49 levels.");
        }
        if self.remaining == 0 {
            return Err(
                "A query step in a file expands to at most 4,096 expressions. A `let` counts at each read.",
            );
        }
        self.remaining -= 1;
        let next = depth + 1;
        match expr {
            E::FieldRefIR(f) => self.field(f),
            E::LiteralIR(l) => literal(&l.value),
            E::ComparisonIR(c) => self
                .expr(&c.left, next)?
                .binary(&c.operator, self.expr(&c.right, next)?),
            E::BinaryIR(b) => self
                .expr(&b.left, next)?
                .binary(&b.operator, self.expr(&b.right, next)?),
            E::BetweenIR(b) => self
                .expr(&b.value, next)?
                .between(self.expr(&b.lower, next)?, self.expr(&b.upper, next)?),
            E::CallIR(c)
                if c.callee == "coalesce"
                    && c.callee_symbol.as_deref().is_some_and(|s| {
                        s.namespace == SymbolNamespace::Callable && s.name == "coalesce"
                    }) =>
            {
                let [value, fallback] = c.arguments.as_slice() else {
                    return Err("Expected two coalesce arguments.");
                };
                self.expr(value, next)?.fill_int(self.expr(fallback, next)?)
            }
            E::ConditionalIR(c) => self.expr(&c.condition, next)?.choose(
                self.expr(&c.when_true, next)?,
                self.expr(&c.when_false, next)?,
            ),
            E::MembershipIR(m) if m.options.len() > 128 => Err(MEMBERS),
            E::MembershipIR(m) => {
                let options = m
                    .options
                    .iter()
                    .map(|v| self.expr(v, next))
                    .collect::<Result<_>>()?;
                self.expr(&m.value, next)?.membership(options, m.negated)
            }
            E::IsNullIR(n) => Ok(self.expr(&n.value, next)?.is_null(n.negated)),
            E::UnaryIR(u) if u.operator == "not" => self.expr(&u.operand, next)?.negate(),
            E::UnaryIR(u) if u.operator == "-" => match &u.operand {
                E::LiteralIR(l) => match &l.value {
                    StaticValue::Int(i) => literal(&StaticValue::Int(
                        i.checked_neg().ok_or("Int out of range.")?,
                    )),
                    StaticValue::Decimal(n) => Expr::decimal(&n.negated()),
                    _ => Err("Only numeric literals support a leading minus."),
                },
                _ => Err("Only numeric literals support a leading minus."),
            },
            E::AggregateCallIR(a)
                if (!a.or_zero || a.function == "sum") && a.order_by.is_empty() =>
            {
                let arg = match a.arguments.as_slice() {
                    [] => None,
                    [value] => Some(self.expr(value, next)?),
                    _ => return Err("Expected at most one aggregate argument."),
                };
                Expr::aggregate(&a.function, arg)
            }
            E::WindowCallIR(w)
                if (depth == 0 || !self.outputs.is_empty())
                    && w.identity.namespace.is_empty()
                    && w.null_treatment != Some(WindowNullTreatmentIR::IgnoreNulls)
                    && w.nth_direction != Some(WindowNthDirectionIR::FromLast) =>
            {
                let tied = self.tied.contains(&*w.span);
                self.window(&w.identity.name, &w.arguments, &w.spec, next, false, tied)
            }
            E::AggregateWindowCallIR(w) if depth == 0 || !self.outputs.is_empty() => {
                let tied = self.tied.contains(&*w.span);
                self.window(&w.function, &w.arguments, &w.spec, next, true, tied)
            }
            _ => Err("This expression has no exact warehouse lowering."),
        }
    }
    fn window(
        &mut self,
        function: &str,
        args: &[E],
        spec: &WindowSpecIR,
        depth: usize,
        aggregate: bool,
        tied: bool,
    ) -> Result<Expr> {
        let mut arguments = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            if i == 2 && matches!(arg, E::LiteralIR(l) if l.value == StaticValue::None) {
                continue;
            }
            arguments.push(self.expr(arg, depth)?);
        }
        let partition = spec
            .partition_by
            .iter()
            .map(|key| self.expr(key, depth))
            .collect::<Result<_>>()?;
        let order = spec
            .order_by
            .iter()
            .map(|key| {
                Ok(Order {
                    expr: self.expr(&key.expression, depth)?,
                    descending: key.direction == OrderDirectionIR::Desc,
                    nulls_first: key.nulls_first,
                })
            })
            .collect::<Result<_>>()?;
        let frame = match spec.frame.as_deref() {
            Some(f) if f.exclusion == WindowFrameExclusionIR::NoOthers => Some(Frame {
                unit: match f.unit {
                    WindowFrameUnitIR::Rows => Unit::Rows,
                    WindowFrameUnitIR::Range => Unit::Range,
                    WindowFrameUnitIR::Groups => Unit::Groups,
                },
                start: edge(&f.start)?,
                end: edge(&f.end)?,
            }),
            Some(_) => return Err("A warehouse frame cannot exclude rows."),
            // The IR omits the default frame of an aggregate window only.
            None if aggregate => Some(Frame {
                unit: Unit::Range,
                start: (Edge::UnboundedPreceding, None),
                end: (Edge::CurrentRow, None),
            }),
            None => None,
        };
        Expr::window(function, arguments, partition, order, frame, tied)
    }
}

fn edge(bound: &WindowFrameBoundIR) -> Result<(Edge, Option<i64>)> {
    let kind = match bound.kind {
        Bound::UnboundedPreceding => Edge::UnboundedPreceding,
        Bound::OffsetPreceding => Edge::OffsetPreceding,
        Bound::CurrentRow => Edge::CurrentRow,
        Bound::OffsetFollowing => Edge::OffsetFollowing,
        Bound::UnboundedFollowing => Edge::UnboundedFollowing,
    };
    let offset = bound
        .offset
        .as_ref()
        .map(|e| {
            crate::sql::expressions::int_value(e)
                .and_then(|n| i64::try_from(n).ok())
                .ok_or("Use an integer frame offset.")
        })
        .transpose()?;
    Ok((kind, offset))
}

fn select(
    d: Dialect,
    r: &RelationIR,
    sources: &Sources<'_>,
    blocks: &FileRelationsIR,
    prior: &HashMap<&SymbolId, (usize, &RowSchemaIR)>,
) -> Result<Select> {
    if let Some(rows) = blocks.values.get(&r.name) {
        let fields = &r.row_schema.fields;
        let mut names = Vec::new();
        for field in fields {
            if kind(&field.type_ref)? != Kind::Int || field.nullability == NullabilityIR::Unknown {
                return Err("Literal rows require known integer columns.");
            }
            names.push(field.name.clone());
        }
        let mut data = Vec::new();
        for row in rows {
            if row.len() != fields.len() {
                return Err("Missing integer column.");
            }
            let mut values = Vec::new();
            for (field, value) in fields.iter().zip(row) {
                values.push(match value {
                    StaticValue::None if field.nullability == NullabilityIR::Nullable => None,
                    StaticValue::Int(n) => {
                        Some(i64::try_from(*n).map_err(|_| "Int out of range.")?)
                    }
                    _ => return Err("Expected an integer literal or an allowed NULL."),
                });
            }
            data.push(values);
        }
        return Select::integers(names, data);
    }
    if blocks.walk_layers.contains(&r.name) {
        return Err("A recursive let over tables needs PostgreSQL, MySQL, DuckDB or SQLite.");
    }
    if r.set.is_some() || !r.grouping_sets.is_empty() {
        return Err("Expected one SELECT without sets or grouping sets.");
    }
    let mut cols = Columns {
        inputs: Vec::new(),
        outputs: Vec::new(),
        remaining: 4096,
        tied: &blocks.tied,
    };
    let targets = if r.inputs.is_empty() {
        vec![r.source.target.as_ref()]
    } else {
        r.inputs.iter().map(|i| i.target.as_ref()).collect()
    };
    if targets.len() != r.joins.len() + 1
        || targets.first().copied() != Some(r.source.target.as_ref())
    {
        return Err("Expected one input per join.");
    }
    let mut inputs = Vec::new();
    for id in targets {
        let (input, schema) = if let Some(source) = sources.get(id) {
            let connector = &source.connector;
            if connector.name.strip_suffix(".table") != Some(d.family()) {
                return Err("The connector does not belong to this warehouse dialect.");
            }
            let [StaticValue::Str(name)] = connector.arguments.as_slice() else {
                return Err("Expected one literal table path.");
            };
            (Input::Table(name.to_string()), source.row_schema.as_ref())
        } else if let Some(&(pos, schema)) = prior.get(id) {
            (Input::Step(pos), schema)
        } else {
            return Err("A warehouse input needs a table or an earlier query.");
        };
        if schema.is_unknown {
            return Err("A warehouse input needs a known row schema.");
        }
        d.check_names(schema.fields.iter().map(|f| f.name.as_str()))?;
        cols.inputs.push((id, schema));
        inputs.push(input);
    }
    let mut inputs = inputs.into_iter();
    let from = inputs.next().ok_or("Missing FROM input.")?;
    let mut joins = Vec::new();
    for (i, (j, input)) in r.joins.iter().zip(inputs).enumerate() {
        if usize::try_from(j.target_input) != Ok(i + 1) {
            return Err("Missing join target.");
        }
        let kind = match j.kind {
            JoinKindIR::Inner => JoinKind::Inner,
            JoinKindIR::Left => JoinKind::Left,
            JoinKindIR::Right => JoinKind::Right,
            JoinKindIR::Full => JoinKind::Full,
            JoinKindIR::Cross => JoinKind::Cross,
            _ => return Err("This join kind has no warehouse lowering."),
        };
        if let Some(latest) = &j.latest {
            let bad = "Expected direct ASOF equality keys followed by a time comparison.";
            if !j.hops.is_empty() {
                return Err(bad);
            }
            let terms = crate::sql::latest_rows::conjuncts(j.condition.as_ref().ok_or(bad)?);
            let mut pairs = Vec::new();
            for (n, term) in terms.iter().enumerate() {
                let E::ComparisonIR(test) = term else {
                    return Err(bad);
                };
                let (E::FieldRefIR(a), E::FieldRefIR(b)) = (&test.left, &test.right) else {
                    return Err(bad);
                };
                let swapped = a.field.as_ref().and_then(|f| f.input) == Some(j.target_input);
                let (lhs, rhs) = if swapped { (b, a) } else { (a, b) };
                if n + 1 == terms.len() {
                    if test.operator != (if swapped { "<=" } else { ">=" })
                        || rhs.field != latest.field
                    {
                        return Err(bad);
                    }
                } else if test.operator != "==" {
                    return Err(bad);
                }
                pairs.push((cols.field(lhs)?, cols.field(rhs)?));
            }
            joins.push(Join {
                kind,
                input,
                on: JoinOn::Latest(pairs),
            });
            continue;
        }
        let mut on = j.condition.as_ref().map(|c| cols.expr(c, 0)).transpose()?;
        for (n, eq) in j.hops.iter().flat_map(|h| &h.equalities).enumerate() {
            if n >= 32 {
                return Err("A join has at most 32 relationship keys.");
            }
            let test = cols.field(&eq.left)?.binary("=", cols.field(&eq.right)?)?;
            on = Some(match on {
                Some(left) => left.binary("and", test)?,
                None => test,
            });
        }
        joins.push(Join {
            kind,
            input,
            on: JoinOn::Test(on),
        });
    }
    let filter = r
        .filter
        .as_ref()
        .map(|f| cols.expr(&f.expression, 0))
        .transpose()?;
    let group = r
        .group_keys
        .iter()
        .map(|e| cols.expr(e, 0))
        .collect::<Result<Vec<_>>>()?;
    let columns = r
        .projections
        .iter()
        .map(|p| {
            let name = p.name.clone().ok_or("Name each projected expression.")?;
            Ok((name, cols.expr(&p.expression, 0)?))
        })
        .collect::<Result<Vec<_>>>()?;
    cols.outputs = columns;
    let having = r
        .result_predicate
        .as_ref()
        .map(|p| cols.expr(&p.expression, 0))
        .transpose()?;
    let qualify = r
        .qualify
        .as_ref()
        .map(|q| cols.expr(&q.expression, 0))
        .transpose()?;
    let order = r
        .order_by
        .iter()
        .map(|o| {
            Ok(Order {
                expr: cols.expr(&o.expression, 0)?,
                descending: o.direction == OrderDirectionIR::Desc,
                nulls_first: o.nulls_first,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let limit = r
        .limit
        .as_ref()
        .map(|n| u64::try_from(n.value).map_err(|_| "A limit must be nonnegative."))
        .transpose()?;
    Select {
        from,
        joins,
        filter,
        group,
        having,
        columns: cols.outputs,
        distinct: r.distinct.is_some(),
        order,
        limit,
    }
    .qualify(qualify)
}

fn statement(
    d: Dialect,
    r: &RelationIR,
    sources: &Sources<'_>,
    relations: &Relations,
    blocks: &FileRelationsIR,
) -> Result<String> {
    let dependencies =
        _relation_dependencies(r, relations).map_err(|_| "Invalid relation dependencies.")?;
    if dependencies.len() >= 64 {
        return Err("At most 64 query steps are supported.");
    }
    let mut prior = HashMap::new();
    let mut steps = Vec::new();
    for item in &dependencies {
        steps.push(select(d, item, sources, blocks, &prior)?);
        prior.insert(
            item.symbol.as_ref(),
            (prior.len(), item.row_schema.as_ref()),
        );
    }
    steps.push(select(d, r, sources, blocks, &prior)?);
    render(d, &steps, &[]).map(|(sql, _)| sql)
}

pub fn emit_file(d: Dialect, ir: &ScriptIR, blocks: &FileRelationsIR) -> SqlResult {
    let mut sources = Sources::new();
    let mut relations = Relations::new();
    for def in &ir.definitions {
        match def {
            DefinitionIR::SourceIR(s) => {
                sources.insert(s.symbol.as_ref(), s.as_ref());
            }
            DefinitionIR::RelationIR(r) => {
                relations.insert(r.symbol.clone(), r.clone());
            }
            _ => {}
        }
    }
    let mut diagnostics = Vec::new();
    let mut artifacts = Vec::new();
    let mut size = 0usize;
    for def in &ir.definitions {
        let DefinitionIR::RelationIR(r) = def else {
            continue;
        };
        if blocks.locals.contains(&r.name) || is_window_stage(&r.name) {
            continue;
        }
        if let Some(error) = measure_apart(d.name(), r, &relations, blocks) {
            diagnostics.push(error);
            continue;
        }
        match statement(d, r, &sources, &relations, blocks) {
            Ok(sql) => {
                size = size.saturating_add(sql.len());
                if size > OUTPUT_LIMIT_BYTES {
                    return over_output_limit(d.name(), def, diagnostics);
                }
                artifacts.push(Arc::new(SqlArtifact {
                    name: r.name.clone(),
                    kind: SqlArtifactKind::Relation,
                    sql,
                }));
            }
            Err(reason) => diagnostics.push(refusal(d.name(), def, reason)),
        }
    }
    SqlResult {
        artifacts,
        diagnostics,
    }
}
