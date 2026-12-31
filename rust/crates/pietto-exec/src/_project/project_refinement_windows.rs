//! Mirror of `pietto._project.project_refinement_windows` (`src/pietto/_project/project_refinement_windows.py`, 201 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr as AstExpr};
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_contract::{
    CompiledPreparedEmission, PreparedEmission,
};
use pietto_emit::_project::project_sql_emission_rows::SQLParameterRead;
use pietto_emit::_project::project_sql_emission_windows::WindowColumn;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;

use crate::_project::project_refinement_order::{Coordinate, KeyOrder, before, equality};
use crate::_project::project_refinement_rendering::{
    Arg, CTE, Expr, Order, Relation, Select, Source, conjunction, disjunction, integer,
    parameter_count, r#ref,
};
use crate::py::{IntOrExpr, SelectOrSetQuery, ValueError};

/// py: `_project/project_refinement_windows.py:22`
pub const CHOICE: &[&str] = &["row_number", "ntile", "lag", "lead"];

/// py: `_project/project_refinement_windows.py:23`
pub const PEERS: &[&str] = &["rank", "dense_rank", "percent_rank", "cume_dist"];

/// The prepared request whose plan holds the window policies (Python reads either's `plan`
/// and `family`).
#[derive(Clone, Copy)]
pub enum WindowRequest<'a> {
    Project(&'a PreparedEmission),
    Compiled(&'a CompiledPreparedEmission),
}

/// py: `_project/project_refinement_windows.py:26`
/// Native frame values over original members and coherent structural choices. `ast` is the
/// artifact's arena (Python reads the frame bounds' nodes directly). `misread` is `misread_rows` of
/// the rows that the window reads.
///
/// # Errors
/// The `REFINEMENT_*` categories (Python's ValueError), or `before`'s/`equality`'s.
pub fn lower_window(
    column: &Arc<WindowColumn>,
    request: WindowRequest<'_>,
    ast: &Ast,
    relation: &str,
    alias: &str,
    key_names: &[String],
    coordinates: &[Arc<Coordinate>],
    prefix: &str,
    misread: bool,
) -> Result<(Vec<Arc<CTE>>, Arc<Expr>), ValueError> {
    let specification = &column.specification;
    let partition_names: Vec<String> = specification
        .partitions
        .iter()
        .map(|(_, read)| read.name.clone())
        .collect();
    let order_names: Vec<String> = specification
        .orders
        .iter()
        .map(|item| item.read.name.clone())
        .collect();
    let own_orders = (specification.orders.iter())
        .map(|item| {
            let realization = (item.read.realization.as_deref())
                .ok_or_else(|| ValueError::new("REFINEMENT_WINDOW_ORDER"))?;
            KeyOrder::authored(&item.direction, item.nulls, realization)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let with_keys = |keyed: bool| -> (Vec<String>, Vec<KeyOrder>) {
        let (mut names, mut all) = (order_names.clone(), own_orders.clone());
        if keyed {
            names.extend(key_names.iter().cloned());
            all.extend(coordinates.iter().map(|c| KeyOrder::added(c)));
        }
        (names, all)
    };
    let reads = |scope: &str, names: &[String]| -> Vec<Arc<Expr>> {
        names.iter().map(|name| r#ref(scope, name)).collect()
    };
    let orders = |scope: &str, choice: bool| -> Vec<Arc<Order>> {
        let (names, all) = with_keys(choice);
        (reads(scope, &names).into_iter().zip(all))
            .map(|(value, order)| Arc::new(Order { value, order }))
            .collect()
    };
    let function = column.function.as_str();
    let choice = CHOICE.contains(&function);
    if choice || PEERS.contains(&function) {
        return Ok((
            Vec::new(),
            Expr::new(
                "window",
                vec![
                    Arg::Window(column.clone()),
                    Arg::Str(alias.to_owned()),
                    Arg::Exprs(reads(alias, &partition_names)),
                    Arg::Orders(orders(alias, choice)),
                    Arg::Bool(false),
                ],
            ),
        ));
    }
    if !["first_value", "last_value", "nth_value"].contains(&function) {
        return Err(ValueError::new("REFINEMENT_WINDOW_FUNCTION"));
    }
    let mut unit = "range";
    let mut bounds: Vec<(String, Option<PyValue>)> = vec![
        ("unbounded_preceding".to_owned(), None),
        ("current_row".to_owned(), None),
    ];
    let mut exclusion = None;
    // `p.window is column.window.ref`: a window of the other path is never the policy's.
    let plan = match request {
        WindowRequest::Project(request) => Some(request.plan().map_err(|e| ValueError(e.message))?),
        WindowRequest::Compiled(request) => {
            let window = match &column.window {
                OrCompiled::Compiled(subject) => Some(&subject.r#ref),
                OrCompiled::Project(_) => None,
            };
            let policies: Vec<_> = (request.plan().window_policies.iter())
                .filter(|p| window.is_some_and(|w| Arc::ptr_eq(&p.window, w)))
                .collect();
            let [policy] = policies[..] else {
                return Err(ValueError::new("REFINEMENT_WINDOW_POLICY"));
            };
            // A compiled frame is its own `resolved`; no frame keeps the default.
            if let Some(frame) = &policy.specification.frame {
                unit = frame.unit.value();
                bounds = [&frame.start, &frame.end]
                    .into_iter()
                    .map(|b| {
                        (
                            b.kind.value().to_owned(),
                            b.offset.as_ref().map(|o| o.value.clone()),
                        )
                    })
                    .collect();
                exclusion = frame.exclusion.map(|e| e.value());
            }
            None
        }
    };
    let policy = match &plan {
        Some(plan) => {
            let window = column.window.as_project();
            let policies: Vec<_> = (plan.window_policies.iter())
                .filter(|p| window.is_some_and(|w| Arc::ptr_eq(&p.window, &w.r#ref)))
                .collect();
            let [policy] = policies[..] else {
                return Err(ValueError::new("REFINEMENT_WINDOW_POLICY"));
            };
            Some(policy)
        }
        None => None,
    };
    let resolved = policy.map(|policy| match &policy.specification.frame {
        Frame::ValidatedFrame(frame) => &frame.resolved,
        Frame::ValidatedFrameNotApplicable(frame) => &frame.resolved,
    });
    if let Some((resolved, resolved_unit)) = resolved.and_then(|r| Some((r, r.unit?))) {
        unit = resolved_unit.value();
        bounds = [resolved.start, resolved.end]
            .into_iter()
            .map(|bound| {
                // Python's AttributeError on a missing bound; a validated frame has both.
                let bound = ast.get(bound.expect("a frame with a unit has both bounds"));
                // `getattr(bound.offset, "value", None)`: only a literal offset has a value.
                let offset = match bound.offset {
                    Some(AstExpr::LiteralExpr(id)) => Some((&ast.get(id).value).into()),
                    _ => None,
                };
                (bound.kind.value().to_owned(), offset)
            })
            .collect();
        exclusion = resolved.exclusion.map(|e| e.value());
    }

    let frame = specification.frame.as_ref();
    let [first, last] = frame.map_or(&[None, None], |frame| &frame.parameters);

    let (z, b) = (format!("{prefix}member"), format!("{prefix}endpoint"));
    let partition = equality(
        &reads(&z, &partition_names),
        &reads(alias, &partition_names),
    )?;
    let peer_equal = equality(&reads(&z, &order_names), &reads(alias, &order_names))?;
    let occurrence_equal = equality(&reads(&z, key_names), &reads(alias, key_names))?;
    let mut ctes = Vec::new();
    let mut endpoint_relation = relation.to_owned();
    if unit == "groups" {
        endpoint_relation = format!("{prefix}peers");
        let mut names: Vec<String> = Vec::new();
        for name in partition_names.iter().chain(&order_names) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        if names.is_empty() {
            return Err(ValueError::new("REFINEMENT_GROUPS_ORDER"));
        }
        let mut select = Select::new(
            names.iter().map(|n| (n.clone(), r#ref(&b, n))).collect(),
            Some(relation_source(relation, &b)),
        );
        select.make_distinct(misread, &endpoint_relation);
        ctes.push(Arc::new(CTE {
            name: endpoint_relation.clone(),
            columns: select
                .columns
                .iter()
                .map(|(name, _)| name.clone())
                .collect(),
            query: SelectOrSetQuery::Select(Arc::new(select)),
        }));
    }

    let (coordinate_names, coordinate_orders) = with_keys(unit == "rows");
    let at_or_after = |left: &[Arc<Expr>], right: &[Arc<Expr>]| -> Result<Arc<Expr>, ValueError> {
        if coordinate_names.is_empty() {
            return Ok(conjunction([]));
        }
        Ok(disjunction(vec![
            before(right, left, &coordinate_orders)?,
            equality(left, right)?,
        ]))
    };
    let not = |e: Arc<Expr>| Expr::new("not", vec![Arg::Expr(e)]);
    let membership_bound = |kind: &str,
                            offset: &Option<PyValue>,
                            parameter: &Option<Arc<SQLParameterRead>>,
                            lower: bool|
     -> Result<Arc<Expr>, ValueError> {
        if kind == "unbounded_preceding" || kind == "unbounded_following" {
            // Original frame verifier excludes the invalid start/end sides.
            return Ok(conjunction([]));
        }
        // `offset == 0` (Python's `False == 0.0 == 0`). shortcut: a Decimal zero offset reads
        // as nonzero here; the emitter admits only integer literal offsets.
        let zero = matches!(offset, Some(PyValue::Bool(false)))
            || matches!(offset, Some(PyValue::Float(f)) if *f == 0.0)
            || matches!(offset, Some(PyValue::Int(i)) if i.decimal_unlimited() == "0");
        if kind == "current_row" || (zero && parameter.is_none()) {
            let (left, right) = (
                reads(&z, &coordinate_names),
                reads(alias, &coordinate_names),
            );
            return if lower {
                at_or_after(&left, &right)
            } else {
                at_or_after(&right, &left)
            };
        }
        // How far the frame reaches, and how many of the rows from the first candidate on stand
        // before its end: a parameter can be 0, so the row itself is a candidate then.
        let (reach, skipped) = match (offset, parameter) {
            _ if !["offset_preceding", "offset_following"].contains(&kind) => None,
            (_, Some(read)) => {
                let count = parameter_count(read);
                Some((count.clone(), IntOrExpr::Expr(count)))
            }
            (Some(PyValue::Int(i)), None) => (i.decimal_unlimited().parse::<i64>().ok())
                .filter(|n| *n > 0)
                .map(|n| (integer(n), IntOrExpr::Int(n - 1))),
            _ => None,
        }
        .ok_or_else(|| ValueError::new("REFINEMENT_FRAME_OFFSET"))?;
        let preceding = kind == "offset_preceding";
        if unit == "range" {
            if order_names.len() != 1 {
                return Err(ValueError::new("REFINEMENT_RANGE_ORDER"));
            }
            let order = own_orders[0];
            let asc = !order.descending;
            let add = preceding != asc;
            let endpoint = Expr::new(
                if add { "+" } else { "-" },
                vec![
                    Arg::Expr(Expr::new(
                        "cast_integer",
                        vec![Arg::Expr(r#ref(alias, &order_names[0]))],
                    )),
                    Arg::Expr(reach),
                ],
            );
            // R15 already proves this signed64 threshold for the original complete key
            // domain. The cast prevents narrower SQL arithmetic.
            let operator = if lower == asc { ">=" } else { "<=" };
            let within = Expr::new(
                operator,
                vec![Arg::Expr(r#ref(&z, &order_names[0])), Arg::Expr(endpoint)],
            );
            if !order.nullable {
                return Ok(within);
            }
            // The bound of a row whose key is None is the end of its peers. For the other
            // rows, the peers without a key lie inside the bound or outside it as they sort.
            let inside = lower != order.nulls_first;
            let scope = if inside { &z } else { alias };
            let missing = vec![Arg::Expr(r#ref(scope, &order_names[0]))];
            return Ok(disjunction(vec![Expr::new("is_null", missing), within]));
        }
        let (candidates, anchor) = (
            reads(&b, &coordinate_names),
            reads(alias, &coordinate_names),
        );
        // Those before the row, or all but those after it.
        let side = if preceding == parameter.is_none() {
            before(&candidates, &anchor, &coordinate_orders)?
        } else {
            before(&anchor, &candidates, &coordinate_orders)?
        };
        let side = if parameter.is_some() { not(side) } else { side };
        let predicate = conjunction([
            equality(
                &reads(&b, &partition_names),
                &reads(alias, &partition_names),
            )?,
            side,
        ]);
        let seek: Vec<Arc<Order>> = candidates
            .iter()
            .zip(&coordinate_orders)
            .map(|(value, order)| {
                Arc::new(Order {
                    value: value.clone(),
                    order: if preceding { order.reversed() } else { *order },
                })
            })
            .collect();
        let select = |expression: Arc<Expr>| {
            let mut select = Select::new(
                vec![(format!("{prefix}value"), expression)],
                Some(relation_source(&endpoint_relation, &b)),
            );
            select.r#where = Some(predicate.clone());
            select.orders = seek.clone();
            select.limit = Some(IntOrExpr::Int(1));
            select.offset = skipped.clone();
            Arg::Query(SelectOrSetQuery::Select(Arc::new(select)))
        };
        let present = Expr::new(
            "is_not_null",
            vec![Arg::Expr(Expr::new(
                "scalar_query",
                vec![select(integer(1))],
            ))],
        );
        let endpoint: Vec<Arc<Expr>> = candidates
            .iter()
            .map(|c| Expr::new("scalar_query", vec![select(c.clone())]))
            .collect();
        let member = reads(&z, &coordinate_names);
        let included = if lower {
            at_or_after(&member, &endpoint)?
        } else {
            at_or_after(&endpoint, &member)?
        };
        // Before-start and after-end are structural sentinels, never nullable key values or
        // arithmetic positions that can wrap.
        Ok(if lower == preceding {
            disjunction(vec![Expr::new("not", vec![Arg::Expr(present)]), included])
        } else {
            conjunction([present, included])
        })
    };

    let start = membership_bound(&bounds[0].0, &bounds[0].1, first, true)?;
    let end = membership_bound(&bounds[1].0, &bounds[1].1, last, false)?;
    let mut members = conjunction([partition, start, end]);
    match exclusion {
        Some("current_row") => members = conjunction([members, not(occurrence_equal)]),
        Some("group") => members = conjunction([members, not(peer_equal)]),
        Some("ties") => {
            members = conjunction([
                members,
                disjunction(vec![not(peer_equal), occurrence_equal]),
            ]);
        }
        None | Some("no_others") => {}
        Some(_) => return Err(ValueError::new("REFINEMENT_FRAME_EXCLUSION")),
    }
    let value = Expr::new(
        "window",
        vec![
            Arg::Window(column.clone()),
            Arg::Str(z.clone()),
            Arg::Exprs(Vec::new()),
            Arg::Orders(orders(&z, true)),
            Arg::Bool(true),
        ],
    );
    let mut query = Select::new(
        vec![(format!("{prefix}value"), value)],
        Some(relation_source(relation, &z)),
    );
    query.r#where = Some(members);
    query.orders = orders(&z, true);
    query.limit = Some(IntOrExpr::Int(1));
    Ok((
        ctes,
        Expr::new(
            "scalar_query",
            vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(query)))],
        ),
    ))
}

/// `Relation((name,), alias)` as a FROM item.
fn relation_source(name: &str, alias: &str) -> Source {
    Source::Relation(Arc::new(Relation {
        name: vec![name.to_owned()],
        alias: alias.to_owned(),
    }))
}
