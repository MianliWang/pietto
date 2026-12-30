//! `_relationships`, first half: claims, plan inventory, demands, literals,
//! reports, set bodies, distincts and determinations. Each Python statement
//! keeps its place, so the first failing `require` or raising expression is
//! the same one.

use std::collections::HashSet;

use indexmap::IndexMap;

use super::obj::{Cx, EXC, O, P, PInt, Rec, base, counter, dict, exc, req};
use super::{claims, ordering, sources};
use crate::_project::project_sql_plan_portable_schema::{Data, Tag, Value};
use pyvalue::decimal::PyDecimal;
use pyvalue::{PyStr, float};

/// A source route: `(kind, node, evidence)`.
pub(super) type Route = (O, O, O);
pub(super) type Routes = IndexMap<O, Vec<Route>>;

/// `primary[x]`.
pub(super) fn pr<'a>(primary: &'a IndexMap<O, O>, x: &O) -> P<&'a O> {
    primary.get(x).ok_or(EXC)
}

/// `tuple(values) == tuple(range(len))`.
pub(super) fn is_range(values: &[PInt], len: usize) -> bool {
    values.len() == len && values.iter().enumerate().all(|(i, value)| *value == PInt::of(i))
}

/// `zip(a, b, strict=True)` driving `body`: the pairs first, the length
/// mismatch after them.
pub(super) fn zip_strict(a: &[O], b: &[O], mut body: impl FnMut(&O, &O) -> P<()>) -> P<()> {
    for (x, y) in a.iter().zip(b) {
        body(x, y)?;
    }
    if a.len() == b.len() { Ok(()) } else { exc() }
}

/// `all(test(x) for x in items)`.
pub(super) fn all(items: &[O], mut test: impl FnMut(&O) -> P<bool>) -> P<bool> {
    for item in items {
        if !test(item)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `any(test(x) for x in items)`.
pub(super) fn any(items: &[O], mut test: impl FnMut(&O) -> P<bool>) -> P<bool> {
    for item in items {
        if test(item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `tuple(fields[r][name] for r in items)`.
pub(super) fn column(cx: &Cx<'_>, items: &[O], name: &str) -> P<Vec<O>> {
    items.iter().map(|r| cx.g(r, name).cloned()).collect()
}

/// `{key(r): [r, ...]}` in first-key order.
fn grouped_by(cx: &Cx<'_>, collection: &O, name: &str) -> P<IndexMap<O, Vec<O>>> {
    let mut groups: IndexMap<O, Vec<O>> = IndexMap::new();
    for r in collection.items()?.iter() {
        groups.entry(cx.g(r, name)?.clone()).or_default().push(r.clone());
    }
    Ok(groups)
}

/// `_acyclic(edges)`: only declared execution dependencies use this rule.
pub(super) fn acyclic(edges: &IndexMap<O, O>) -> P<()> {
    let mut incoming: IndexMap<O, usize> = edges.keys().map(|node| (node.clone(), 0)).collect();
    for parents in edges.values() {
        for parent in parents.items()?.iter() {
            *incoming.entry(parent.clone()).or_insert(0) += 1;
        }
    }
    let mut pending: Vec<O> = incoming.iter().filter(|(_, count)| **count == 0).map(|(node, _)| node.clone()).collect();
    let mut visited = 0;
    while let Some(node) = pending.pop() {
        visited += 1;
        if let Some(parents) = edges.get(&node) {
            for parent in parents.items()?.iter() {
                let count = incoming.get_mut(parent).ok_or(EXC)?;
                *count -= 1;
                if *count == 0 {
                    pending.push(parent.clone());
                }
            }
        }
    }
    req(visited == incoming.len())
}

const AGGREGATE_NAMES: &[&str] = &[
    "count",
    "count_distinct",
    "sum",
    "avg",
    "min",
    "max",
    "stddev",
    "variance",
    "pvariance",
    "pstdev",
    "median",
    "quantile",
    "string_agg",
    "first",
    "last",
    "any",
    "all",
    "grouping",
    "grouping_id",
];

fn role_allowed(name: &str, kind: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "expression" if kind == "project_sql_order_item" => &["order_expression"],
        "left" | "right" if kind == "project_sql_relationship_match" => &["join_port"],
        "operand" if kind == "project_sql_set_input" => &["set_operand"],
        "parent" if kind == "project_sql_single_match_proof" => &["single_match_proof"],
        "expression" | "left" | "right" | "operand" | "parent" | "predicate" | "child" => &["expression"],
        "definition" | "producer" | "consumer" => &["definition"],
        "block" => &["select_block", "join"],
        "boundary" => &["select_block", "result_boundary", "set_body"],
        "input_use" => &["input_use"],
        "input_port" => &["input_port"],
        "source_port" => &["source_port", "export"],
        "export" => &["export"],
        "origin" => &["origin"],
        "ordering" => &["relation_order"],
        "distinct" => &["distinct"],
        "aggregation" => &["aggregation"],
        "window" => &["window"],
        "obligation" => &["single_match"],
        "join" => &["join"],
        "symbol" => &["symbol"],
        "body" => &["set_body"],
        _ => return None,
    })
}

pub(super) fn expression_roles(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "project_sql_unary" => &["operand"],
        "project_sql_binary" | "project_sql_comparison" => &["left", "right"],
        "project_sql_is_null" | "project_sql_cast" | "project_sql_relation_membership" => &["value"],
        "project_sql_between" => &["value", "lower", "upper"],
        "project_sql_conditional" => &["when_true", "condition", "when_false"],
        "project_sql_any" => &["predicate"],
        _ => return None,
    })
}

fn family(kind: &str) -> P<&'static str> {
    Ok(match kind {
        "project_sql_source_realization_demand" => "source_realization",
        "project_sql_export_representation_demand" => "export_representation",
        "project_sql_expression_demand" => "expression",
        "project_sql_stage_value_demand" => "stage_value",
        "project_sql_filter_demand" => "filter",
        "project_sql_scope_demand" => "scope",
        "project_sql_join_demand" => "join",
        "project_sql_aggregate_demand" => "aggregation",
        "project_sql_window_demand" => "window",
        "project_sql_result_demand" => "result",
        "project_sql_set_demand" => "set",
        "project_sql_literal_demand" => "fixed_literal_transport",
        _ => return exc(),
    })
}

const PRIMARY_NAMES: &[&str] = &[
    "definitions",
    "literal_sites",
    "literal_slots",
    "bind_uses",
    "blocks",
    "input_uses",
    "source_ports",
    "input_ports",
    "all_exports",
    "projections",
    "boundaries",
    "expression_block_uses",
    "symbols",
    "origins",
    "demands",
    "expression_sites",
    "expressions",
    "operands",
    "stage_ports",
    "let_values",
    "filters",
    "joins",
    "join_inputs",
    "join_ports",
    "relationship_matches",
    "join_tails",
    "single_matches",
    "single_match_proofs",
    "aggregations",
    "group_keys",
    "aggregates",
    "aggregate_projections",
    "aggregate_risks",
    "windows",
    "window_uses",
    "window_arguments",
    "window_policies",
    "window_projections",
    "result_boundaries",
    "result_ports",
    "distincts",
    "quotient_fields",
    "orders",
    "order_items",
    "order_expressions",
    "order_uses",
    "hidden_order_requirements",
    "result_limits",
    "result_exports",
    "set_bodies",
    "set_operands",
    "set_inputs",
    "set_columns",
    "values",
];

const PLAIN_DEMANDS: &[(&str, &str)] = &[
    ("sources", "project_sql_source_realization_demand"),
    ("all_exports", "project_sql_export_representation_demand"),
    ("expressions", "project_sql_expression_demand"),
    ("stage_ports", "project_sql_stage_value_demand"),
    ("filters", "project_sql_filter_demand"),
    ("blocks", "project_sql_scope_demand"),
    ("bind_uses", "project_sql_literal_demand"),
];

const SUBKIND_DEMANDS: &[(&str, &str, &str)] = &[
    ("joins", "project_sql_join_demand", "join_rows"),
    ("join_inputs", "project_sql_join_demand", "match_input"),
    ("relationship_matches", "project_sql_join_demand", "relationship_equality"),
    ("join_tails", "project_sql_join_demand", "post_match_scope"),
    ("single_matches", "project_sql_join_demand", "single_match"),
    ("single_match_proofs", "project_sql_join_demand", "proof_context"),
    ("aggregations", "project_sql_aggregate_demand", "grouping_and_empty_input"),
    ("group_keys", "project_sql_aggregate_demand", "group_comparison"),
    ("aggregates", "project_sql_aggregate_demand", "aggregate_operation"),
    ("aggregate_projections", "project_sql_aggregate_demand", "result_projection"),
    ("aggregate_risks", "project_sql_aggregate_demand", "retained_risk"),
    ("windows", "project_sql_window_demand", "input_bag_and_result"),
    ("window_uses", "project_sql_window_demand", "input_use"),
    ("window_arguments", "project_sql_window_demand", "argument"),
    ("window_policies", "project_sql_window_demand", "frame_modifiers_named_components"),
    ("window_projections", "project_sql_window_demand", "result_projection"),
    ("result_boundaries", "project_sql_result_demand", "result_scope_and_membership"),
    ("result_ports", "project_sql_result_demand", "result_value_representation"),
    ("distincts", "project_sql_result_demand", "visible_row_quotient"),
    ("quotient_fields", "project_sql_result_demand", "field_equivalence_nulls_and_type_sources"),
    ("orders", "project_sql_result_demand", "relation_order_scope"),
    ("order_items", "project_sql_result_demand", "order_direction_nulls_and_ties"),
    ("order_expressions", "project_sql_result_demand", "order_expression_type_and_operands"),
    ("order_uses", "project_sql_result_demand", "order_value_use"),
    ("hidden_order_requirements", "project_sql_result_demand", "pending_strict_fd_order_realization"),
    ("result_limits", "project_sql_result_demand", "static_row_count_upper_bound"),
    ("result_exports", "project_sql_result_demand", "canonical_result_image"),
    ("set_operands", "project_sql_set_demand", "set_operand_membership"),
    ("set_inputs", "project_sql_set_demand", "set_input_type_null_and_representation"),
    ("set_columns", "project_sql_set_demand", "set_positional_column_and_value_sources"),
];

const SPECIALIZED_ROLES: &[&str] = &[
    "aggregate_argument",
    "satisfying",
    "qualify",
    "window_argument",
    "window_partition",
    "window_order",
    "frame",
    "relation_order",
    "limit",
    "connector",
    "type_argument",
];

const LITERAL_REQUIREMENTS: &[&str] = &[
    "exact_data_representation",
    "original_nullability",
    "exact_range_and_precision",
    "typed_operator_and_operand_context",
    "applicable_collation_and_overload",
];

/// `next(f.value for f in declared[x].fields if f.name == "value")`; every
/// kind a checked `literal` or `values` reference can name has the field.
pub(super) fn value_field<'d>(cx: &Cx<'d>, x: &O) -> P<&'d Value> {
    let record = cx.record(x)?;
    record
        .fields
        .iter()
        .find(|field| field.name.as_surrogatepass_bytes() == b"value")
        .map(|field| &field.value)
        .ok_or(EXC)
}

fn strs(items: &[&str]) -> O {
    O::tup(items.iter().map(|item| O::s(item)).collect())
}

/// The locals the second half of `_relationships` reads.
pub(super) struct Shared<'c> {
    pub(super) root: O,
    pub(super) p: &'c Rec,
    pub(super) source_map: &'c Rec,
    pub(super) envelope: &'c Rec,
    pub(super) primary: IndexMap<O, O>,
    pub(super) predicate_sources: IndexMap<O, Vec<Route>>,
    pub(super) composition_nodes: IndexMap<O, Vec<O>>,
    pub(super) source_associations: IndexMap<O, Vec<O>>,
    pub(super) window_use_groups: IndexMap<O, Vec<O>>,
    pub(super) window_argument_groups: IndexMap<O, Vec<O>>,
    pub(super) aggregate_groups: IndexMap<O, Vec<O>>,
    pub(super) group_key_groups: IndexMap<O, Vec<O>>,
    pub(super) risk_groups: IndexMap<O, Vec<O>>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn relationships(cx: &Cx<'_>) -> P<()> {
    for r in cx.k("project_aggregate_leaf_fact") {
        let leaf = cx.f(r)?;
        let call = cx.f(leaf.at("call")?)?;
        let callee = cx.f(call.at("callee")?)?;
        req(callee.get("name") == leaf.at("function")?)?;
        req(cx.g(leaf.at("result_value_type")?, "kind")?.is("known"))?;
        let arguments = call.at("arguments")?.items()?;
        req(all(&arguments, |argument| Ok(dict(leaf.at("argument_value_types")?)?.contains_key(argument)))?)?;
    }
    let mut composition_names: IndexMap<O, O> = IndexMap::new();
    let mut composition_nodes: IndexMap<O, Vec<O>> = IndexMap::new();
    for r in cx.k("project_aggregate_composition_result_fact") {
        let composition = cx.f(r)?;
        let values = dict(composition.at("expression_value_types")?)?;
        req(values.contains_key(composition.at("expression")?))?;
        req(cx.g(values.get(composition.at("expression")?).ok_or(EXC)?, "kind")?.is("known"))?;
        let (mut expected, mut names, mut pending) =
            (Vec::new(), Vec::new(), vec![composition.at("expression")?.clone()]);
        let mut observed_nodes = Vec::new();
        let mut seen_nodes: HashSet<O> = HashSet::new();
        while let Some(node) = pending.pop() {
            req(!seen_nodes.contains(&node))?;
            seen_nodes.insert(node.clone());
            observed_nodes.push(node.clone());
            let (value, kind) = (cx.f(&node)?, cx.kind(&node)?);
            req(values.contains_key(&node))?;
            if kind == "call_expr" || kind == "ordered_call_expr" {
                if cx.f(value.at("callee")?)?.get("name").is_any(AGGREGATE_NAMES) {
                    expected.push(node);
                    continue;
                }
                pending.extend(value.at("arguments")?.items()?.iter().rev().cloned());
            } else if kind == "binary_expr" {
                req(value.at("operator")?.is_any(&["+", "-", "*", "/", "%", "and", "or"]))?;
                pending.extend([value.at("right")?.clone(), value.at("left")?.clone()]);
            } else if kind == "comparison_expr" {
                pending.extend([value.at("right")?.clone(), value.at("left")?.clone()]);
            } else if kind == "conditional_expr" {
                for part in ["when_false", "condition", "when_true"] {
                    pending.push(value.at(part)?.clone());
                }
            } else if kind == "between_expr" {
                for part in ["upper", "lower", "value"] {
                    pending.push(value.at(part)?.clone());
                }
            } else if kind == "membership_expr" {
                pending.extend(value.at("options")?.items()?.iter().rev().cloned());
                pending.push(value.at("value")?.clone());
            } else if kind == "unary_expr" {
                req(value.at("operator")?.is_any(&["+", "-", "not"]))?;
                pending.push(value.at("operand")?.clone());
            } else if kind == "cast_expr" || kind == "is_null_expr" {
                pending.push(value.at("value")?.clone());
            } else {
                req(["name_expr", "dotted_name_expr", "literal_expr", "parameter_ref_expr"].contains(&kind))?;
                if kind == "name_expr" || kind == "dotted_name_expr" {
                    names.push(node);
                }
            }
        }
        composition_names.insert(r.clone(), O::tup(names.clone()));
        composition_nodes.insert(r.clone(), observed_nodes);
        req(composition.at("grouped")?.truthy() || names.is_empty())?;
        let leaves = composition.at("leaves")?.items()?;
        req(expected == column(cx, &leaves, "call")?)?;
        req(all(&leaves, |leaf| Ok(values.get(cx.g(leaf, "call")?).ok_or(EXC)? == cx.g(leaf, "result_value_type")?))?)?;
    }

    for r in cx.k("project_joined_composition_output_occurrence") {
        let output = cx.f(r)?;
        let composition = cx.f(output.at("composition")?)?;
        req(output.at("aggregate")?.none()
            && output.at("group_key")?.none()
            && output.at("role")?.is("aggregate_result"))?;
        req(cx.g(output.at("item")?, "expression")? == composition.at("expression")?)?;
        req(output.at("value_type")?
            == dict(composition.at("expression_value_types")?)?.get(composition.at("expression")?).ok_or(EXC)?)?;
        let leaves = composition.at("leaves")?.items()?;
        let aggregates = output.at("composition_aggregates")?.items()?;
        req(column(cx, &leaves, "call")? == column(cx, &aggregates, "call")?)?;
        zip_strict(&leaves, &aggregates, |leaf, occurrence| {
            req(cx.g(leaf, "result_value_type")? == cx.g(occurrence, "result_value_type")?)?;
            req(cx.g(occurrence, "item")? == output.at("item")?
                && cx.g(occurrence, "input_filter")? == output.at("input_filter")?)
        })?;
        let keys = output.at("composition_group_keys")?.items()?;
        let expressions: Vec<O> = keys.iter().map(|pair| Ok(pair.pair()?.0)).collect::<P<_>>()?;
        req(O::tup(expressions) == *composition_names.get(output.at("composition")?).ok_or(EXC)?)?;
        for pair in keys.iter() {
            let (expression, key) = pair.pair()?;
            req(cx.g(&key, "input_filter")? == output.at("input_filter")?)?;
            req(dict(composition.at("expression_value_types")?)?.get(&expression).ok_or(EXC)?
                == cx.g(&key, "value_type")?)?;
        }
    }

    for r in cx.k("named_join_clause") {
        req(matches!(cx.g(r, "uses_named_input")?, O::Bool(true)) && cx.g(r, "source_binding_name")?.none())?;
    }
    let (existence_sources, mut generated_any) = claims::existence_claims(cx)?;
    let (scalar_sources, generated_scalar) = claims::scalar_any_claims(cx)?;
    generated_any.extend(generated_scalar);
    let predicate_routes = claims::predicate_claims(cx)?;
    let mut combined: Routes = existence_sources;
    for (r, values) in scalar_sources {
        combined.entry(r).or_default().extend(values);
    }
    for (r, routes) in predicate_routes {
        for (kind, node, evidence) in routes {
            let (mut kind, mut node, mut evidence) = (kind, node, evidence);
            if let Some(use_ref) = generated_any.get(&node) {
                let fallback = cx.g(use_ref, "expression")?;
                let used = cx.f(use_ref)?;
                node = if used.has("authored_expression") { used.get("authored_expression") } else { fallback }.clone();
                if kind.is("relationship_predicate_call") {
                    kind = O::s("relationship_predicate_generated_call");
                } else if kind.is("relationship_predicate_argument") {
                    kind = O::s("relationship_predicate_generated_argument");
                } else {
                    kind = O::s(if cx.kind(use_ref)? == "any_value_info" {
                        "existence_value_expansion"
                    } else {
                        "existence_generator_expansion"
                    });
                    evidence = use_ref.clone();
                }
            }
            combined.entry(r.clone()).or_default().push((kind, node, evidence));
        }
    }
    let predicate_sources: Routes = combined
        .into_iter()
        .map(|(r, routes)| {
            let mut seen = HashSet::new();
            (r, routes.into_iter().filter(|route| seen.insert(route.clone())).collect())
        })
        .collect();

    let one = |kind: &str| -> P<O> {
        let values = cx.k(kind);
        req(values.len() == 1)?;
        Ok(values[0].clone())
    };

    // A relation let shares its declaration's positions; only `let_position`
    // tells the two blocks apart, so no two occurrences may share all three.
    let coordinates: Vec<O> = cx
        .k("project_declaration_occurrence")
        .iter()
        .map(|r| {
            ["module_position", "declaration_position", "let_position"]
                .iter()
                .map(|name| cx.g(r, name).cloned())
                .collect::<P<Vec<O>>>()
                .map(O::tup)
        })
        .collect::<P<_>>()?;
    req(coordinates.iter().collect::<HashSet<_>>().len() == coordinates.len())?;

    for (position, record) in cx.doc.records.iter().enumerate() {
        let kind = record.kind.as_str().unwrap_or("");
        for (name, value) in cx.f(&O::Ref(position))?.items() {
            if !matches!(value, O::Ref(_)) || cx.kind(value)? != "project_sql_plan_ref" {
                continue;
            }
            if let Some(allowed) = role_allowed(name, kind) {
                req(cx.g(value, "kind")?.is_any(allowed))?;
            }
        }
    }

    let root = one("observation")?;
    req(root == O::Ref(0))?;
    let p = cx.f(&one("project_sql_plan")?)?;
    let report = cx.f(cx.g(&root, "report")?)?;
    let source_map = cx.f(&one("project_sql_source_map")?)?;
    {
        let (a, b) = (cx.g(&root, "plan")?, report.at("plan")?);
        req(a == b && {
            let c = source_map.at("plan")?;
            b == c && *c == one("project_sql_plan")?
        })?;
    }
    req(cx.kind(cx.g(&root, "report")?)? == "project_sql_requirement_report")?;
    req(*cx.g(&root, "source_map")? == one("project_sql_source_map")?)?;
    {
        let (a, b) = (p.at("literal_policy")?, report.at("literal_policy")?);
        req(a == b && b == source_map.at("literal_policy")?)?;
        let (a, b) = (p.at("fixed_envelope")?, report.at("envelope")?);
        req(a == b && b == source_map.at("envelope")?)?;
    }
    req(p.at("input_uses")? == report.at("input_uses")?)?;
    let bindings = cx.f(p.at("bindings")?)?;

    let operand_groups = grouped_by(cx, p.at("operands")?, "parent")?;
    let window_use_groups = grouped_by(cx, p.at("window_uses")?, "window")?;
    let window_argument_groups = grouped_by(cx, p.at("window_arguments")?, "window")?;
    let aggregate_groups = grouped_by(cx, p.at("aggregates")?, "aggregation")?;
    let group_key_groups = grouped_by(cx, p.at("group_keys")?, "aggregation")?;
    let risk_groups = grouped_by(cx, p.at("aggregate_risks")?, "aggregation")?;
    let source_associations = grouped_by(cx, source_map.at("associations")?, "entry")?;
    {
        let (a, b) = (p.at("scope")?, bindings.at("scope")?);
        req(a == b && *b == one("project_sql_plan_scope")?)?;
    }
    for name in
        ["sources", "input_uses", "source_ports", "input_ports", "all_exports", "boundaries", "expression_block_uses"]
    {
        req(p.at(name)? == bindings.at(name)?)?;
    }
    {
        let head = p.at("symbols")?;
        let len = isize::try_from(bindings.at("symbols")?.size()?).map_err(|_| EXC)?;
        req(head.slice(None, Some(len))? == *bindings.at("symbols")?)?;
    }

    // Every plan reference has one primary declaration. Source descriptors and
    // report/map endpoints refer back to it and are not second declarations.
    let mut primary: IndexMap<O, O> = IndexMap::new();
    for &name in PRIMARY_NAMES {
        let values = match name {
            "definitions" => bindings.at(name)?,
            "values" => cx.g(p.at("fixed_envelope")?, name)?,
            _ => p.at(name)?,
        };
        for value in values.items()?.iter() {
            let r = cx.g(value, "ref")?;
            req(!primary.contains_key(r))?;
            primary.insert(r.clone(), value.clone());
        }
    }
    let plan_refs = cx.k("project_sql_plan_ref");
    req(primary.keys().collect::<HashSet<_>>() == plan_refs.iter().collect::<HashSet<_>>())?;
    if cx.kind(&root)? == "rewritten_observation" {
        rewrite(cx, cx.g(&root, "rewrite")?)?;
    }
    let mut positions: IndexMap<O, Vec<PInt>> = IndexMap::new();
    for r in plan_refs {
        let item = cx.f(r)?;
        req(item.at("scope")? == p.at("scope")?)?;
        // Plan ordinals are domain-local authority order, independent of the
        // portable record's breadth-first allocation order.
        let group = positions.entry(item.at("kind")?.clone()).or_default();
        group.push(item.at("position")?.int()?);
    }
    for values in positions.values() {
        let mut sorted = values.clone();
        sorted.sort();
        req(is_range(&sorted, values.len()))?;
    }

    let mut expression_edges: IndexMap<O, O> = IndexMap::new();
    for r in p.at("expressions")?.items()?.iter() {
        let expression = cx.f(r)?;
        let kind = cx.kind(r)?;
        let children_of = |source: &Rec| -> P<O> {
            let mut children = O::tup(
                expression_roles(kind).unwrap_or(&[]).iter().map(|name| source.at(name).cloned()).collect::<P<_>>()?,
            );
            if kind == "project_sql_aggregate_argument_call" || kind == "project_sql_scalar_call" {
                children = source.at("arguments")?.clone();
            } else if kind == "project_sql_membership" {
                let mut items = vec![source.at("value")?.clone()];
                items.extend(source.at("options")?.items()?.iter().cloned());
                children = O::tup(items);
            }
            Ok(children)
        };
        let children = children_of(expression)?;
        expression_edges.insert(expression.at("ref")?.clone(), children.clone());
        let source_children = children_of(cx.f(expression.at("expression")?)?)?;
        let site = cx.f(expression.at("site")?)?;
        let mut expansions: IndexMap<O, O> = IndexMap::new();
        if site.get("role").is("satisfying") {
            let references =
                if site.has("references") { site.get("references").items()?.into_owned() } else { Vec::new() };
            for reference in &references {
                let evidence = cx.f(reference)?;
                let mut fact = evidence.get("aggregate_result_fact").clone();
                if fact.none() && cx.kind(reference)? == "project_joined_satisfying_output_reference" {
                    fact = cx.f(evidence.at("output")?)?.get("composition").clone();
                }
                if !fact.none() && cx.kind(&fact)? == "project_aggregate_composition_result_fact" {
                    let fallback = evidence.get("expression");
                    let authored =
                        if evidence.has("source_occurrence") { evidence.get("source_occurrence") } else { fallback };
                    req(!authored.none())?;
                    expansions.insert(authored.clone(), cx.g(&fact, "expression")?.clone());
                }
            }
        }
        zip_strict(&children.items()?, &source_children.items()?, |child, source_child| {
            req(cx.g(child, "kind")?.is("expression"))?;
            req(cx.g(pr(&primary, child)?, "expression")? == expansions.get(source_child).unwrap_or(source_child))
        })?;
        let operands = operand_groups.get(expression.at("ref")?).map_or(&[][..], Vec::as_slice);
        req(O::tup(column(cx, operands, "child")?) == children)?;
        let ordinals = operands.iter().map(|item| cx.g(item, "position")?.int()).collect::<P<Vec<_>>>()?;
        req(is_range(&ordinals, children.size()?))?;
    }
    acyclic(&expression_edges)?;
    let mut dependencies: IndexMap<O, Vec<O>> = IndexMap::new();
    for d in bindings.at("definitions")?.items()?.iter() {
        dependencies.insert(cx.g(d, "ref")?.clone(), Vec::new());
    }
    let mut uses = p.at("input_uses")?.items()?.into_owned();
    uses.extend(p.at("expression_block_uses")?.items()?.iter().cloned());
    for use_ref in &uses {
        let consumer = cx.g(use_ref, "consumer")?;
        let producer = cx.g(use_ref, "producer")?.clone();
        dependencies.get_mut(consumer).ok_or(EXC)?.push(producer);
    }
    acyclic(&dependencies.into_iter().map(|(k, v)| (k, O::tup(v))).collect())?;
    let mut chained = p.at("blocks")?.items()?.into_owned();
    chained.extend(p.at("result_boundaries")?.items()?.iter().cloned());
    let mut predecessors: IndexMap<O, O> = IndexMap::new();
    for r in &chained {
        let key = cx.g(r, "ref")?.clone();
        let predecessor = cx.g(r, "predecessor")?;
        predecessors.insert(key, O::tup(if predecessor.none() { Vec::new() } else { vec![predecessor.clone()] }));
    }
    acyclic(&predecessors)?;

    req(bindings.at("definitions")?.truthy() && p.at("exports")?.truthy())?;
    let selected_owner = cx.g(p.at("scope")?, "selected_owner")?;
    let selected_kind = cx.kind(cx.g(selected_owner, "definition")?)?;
    req(["table_def", "query_def", "set_relation_def"].contains(&base(selected_kind)))?;
    let definitions = bindings.at("definitions")?.items()?;
    let mut selected_definitions = Vec::new();
    for r in definitions.iter() {
        if cx.g(cx.g(r, "entry")?, "owner")? == selected_owner {
            selected_definitions.push(r.clone());
        }
    }
    req(selected_definitions.len() == 1 && cx.g(&selected_definitions[0], "exports")? == p.at("exports")?)?;
    let blocks_by_definition = grouped_by(cx, p.at("blocks")?, "definition")?;
    let sets_by_definition = grouped_by(cx, p.at("set_bodies")?, "definition")?;
    let sources_by_definition = grouped_by(cx, p.at("sources")?, "ref")?;
    for r in definitions.iter() {
        let definition = cx.f(r)?;
        let owner = cx.f(cx.g(definition.at("entry")?, "owner")?)?;
        let kind = base(cx.kind(owner.at("definition")?)?);
        let group = |groups: &IndexMap<O, Vec<O>>| -> P<Vec<O>> {
            Ok(groups.get(definition.at("ref")?).cloned().unwrap_or_default())
        };
        let (blocks, bodies, sources) =
            (group(&blocks_by_definition)?, group(&sets_by_definition)?, group(&sources_by_definition)?);
        if kind == "source_def" {
            req(sources.len() == 1 && blocks.is_empty() && bodies.is_empty())?;
        } else if kind == "set_relation_def" {
            req(bodies.len() == 1 && blocks.is_empty() && sources.is_empty())?;
            req(cx.g(&bodies[0], "source")? == definition.at("entry")?)?;
            req(cx.g(cx.g(&bodies[0], "operation")?, "owner")? == cx.g(definition.at("entry")?, "owner")?)?;
        } else {
            req((kind == "table_def" || kind == "query_def")
                && !blocks.is_empty()
                && bodies.is_empty()
                && sources.is_empty())?;
        }
    }
    let entries = report.at("entries")?.items()?;
    req(O::tup(column(cx, &entries, "demand")?) == *p.at("demands")?)?;
    let demands = p.at("demands")?.items()?;
    zip_strict(&entries, &demands, |entry, demand| {
        req(cx.g(entry, "ref")? == cx.g(demand, "ref")?)?;
        req(cx.g(entry, "subject")? == cx.g(demand, "subject")?)?;
        let family = family(cx.kind(demand)?)?;
        req(cx.g(entry, "family")?.is(family))?;
        let data = cx.f(demand)?;
        let subkind = match family {
            "expression" | "filter" => cx.g(data.at("site")?, "role")?,
            "stage_value" | "scope" => cx.g(pr(&primary, data.at("subject")?)?, "kind")?,
            "fixed_literal_transport" => cx.g(cx.g(data.at("use")?, "slot")?, "tag")?,
            _ => data.get("kind"),
        };
        req(cx.g(entry, "subkind")? == subkind)?;
        req(cx.g(entry, "origin")? == pr(&primary, data.at("origin")?)?)?;
        let scope = cx.f(cx.g(entry, "scope")?)?;
        req(cx.g(cx.g(pr(&primary, scope.at("definition")?)?, "entry")?, "owner")?
            == cx.g(cx.g(entry, "origin")?, "owner")?)?;
        req(all(&scope.at("stages")?.items()?, |r| {
            Ok(cx.g(pr(&primary, r)?, "definition")? == scope.at("definition")?)
        })?)?;
        req(all(&scope.at("input_uses")?.items()?, |r| {
            Ok(cx.g(pr(&primary, r)?, "consumer")? == scope.at("definition")?)
        })?)
    })?;
    req(O::tup(column(cx, &source_map.at("entries")?.items()?, "original")?) == *p.at("origins")?)?;
    req(cx.g(report.at("summary")?, "target")?.is("not_assessed"))?;
    req(cx.g(report.at("summary")?, "demand_count")?.int()? == PInt::of(p.at("demands")?.size()?))?;

    let mut expected_demands: Vec<(O, O, O)> = Vec::new();
    for &(collection, kind) in PLAIN_DEMANDS {
        for r in p.at(collection)?.items()?.iter() {
            expected_demands.push((O::s(kind), cx.g(r, "ref")?.clone(), O::None));
        }
    }
    for &(collection, kind, subkind) in SUBKIND_DEMANDS {
        for r in p.at(collection)?.items()?.iter() {
            expected_demands.push((O::s(kind), cx.g(r, "ref")?.clone(), O::s(subkind)));
        }
    }
    for r in p.at("join_ports")?.items()?.iter() {
        let subkind = if cx.g(r, "kind")?.is("match") { "match_field" } else { "output_field" };
        expected_demands.push((O::s("project_sql_join_demand"), cx.g(r, "ref")?.clone(), O::s(subkind)));
    }
    for r in p.at("set_bodies")?.items()?.iter() {
        let mut kinds_for_body =
            vec!["set_operation_quantifier_multiplicity_and_membership", "set_properties_and_row_domain"];
        if cx.g(r, "requires_equivalence")?.truthy() {
            kinds_for_body.push("set_whole_row_equivalence");
        }
        for kind in kinds_for_body {
            expected_demands.push((O::s("project_sql_set_demand"), cx.g(r, "ref")?.clone(), O::s(kind)));
        }
    }
    let mut actual_demands: Vec<(O, O, O)> = Vec::new();
    for (position, r) in demands.iter().enumerate() {
        let demand = cx.f(r)?;
        req(cx.g(demand.at("ref")?, "position")?.int()? == PInt::of(position))?;
        actual_demands.push((O::s(cx.kind(r)?), demand.at("subject")?.clone(), demand.get("kind").clone()));
        if demand.has("witness") {
            req(cx.g(demand.at("witness")?, "ref")? == demand.at("subject")?)?;
        }
    }
    req(counter(actual_demands) == counter(expected_demands))?;

    let mut images: IndexMap<O, O> = IndexMap::new();
    for r in p.at("result_exports")?.items()?.iter() {
        let entry = cx.f(r)?;
        req(!images.contains_key(entry.at("canonical")?))?;
        let canonical = cx.f(entry.at("canonical")?)?;
        req(canonical.at("owner")? == entry.at("definition")?)?;
        req(primary.contains_key(entry.at("port")?))?;
        req(cx.g(entry.at("port")?, "kind")?.is_any(&["export", "result_port"]))?;
        images.insert(entry.at("canonical")?.clone(), entry.at("port")?.clone());
    }
    req(images.keys().collect::<HashSet<_>>() == p.at("all_exports")?.items()?.iter().collect::<HashSet<_>>())?;
    for r in p.at("input_uses")?.items()?.iter() {
        let entry = cx.f(r)?;
        req(cx.g(entry.at("producer")?, "kind")?.is("definition"))?;
        req(cx.g(entry.at("consumer")?, "kind")?.is("definition"))?;
        req(entry.at("producer")? != entry.at("consumer")?)?;
        let exports = cx.g(pr(&primary, entry.at("producer")?)?, "exports")?;
        req(exports.size()? == entry.at("ports")?.size()?)?;
        zip_strict(&entry.at("ports")?.items()?, &exports.items()?, |port, canonical| {
            req(cx.g(port, "owner")? == entry.at("ref")?)?;
            req(cx.g(port, "producer_port")? == cx.g(canonical, "ref")?)
        })?;
    }

    let envelope = cx.f(p.at("fixed_envelope")?)?;
    req(envelope.at("scope")? == p.at("scope")? && envelope.at("policy")? == p.at("literal_policy")?)?;
    req(envelope.at("slots")? == p.at("literal_slots")?)?;
    req(envelope.at("values")?.size()? == p.at("literal_slots")?.size()?)?;
    let literal_slots = p.at("literal_slots")?.items()?;
    zip_strict(&literal_slots, &envelope.at("values")?.items()?, |slot, fixed| {
        let (s, v) = (cx.f(slot)?, cx.f(fixed)?);
        req(v.at("slot")? == slot && v.at("tag")? == s.at("tag")?)?;
        let value = value_field(cx, fixed)?;
        let tag = s.at("tag")?;
        let expected = if tag.is("Bool") {
            Tag::Boolean
        } else if tag.is("Int") {
            Tag::Integer
        } else if tag.is("Float") {
            Tag::Float
        } else if tag.is("Text") {
            Tag::Text
        } else if tag.is("Decimal") {
            Tag::Decimal
        } else {
            return exc();
        };
        req(value.tag == expected)?;
        req(cx.g(s.at("site")?, "disposition")?.is("bound"))?;
        let position = cx.f(cx.g(s.at("site")?, "position")?)?;
        let literal = value_field(cx, position.at("literal")?)?;
        // A literal written with a dot is a Float beside one, so its slot holds the nearest one.
        let nearest = match &literal.data {
            Data::Text(digits) if literal.tag == Tag::Decimal && expected == Tag::Float => {
                digits.as_str().and_then(PyDecimal::from_literal).map(|number| PyStr::from(float::hex(number.to_f64())))
            }
            _ => None,
        };
        req(match nearest {
            Some(nearest) => value.data == Data::Text(nearest),
            None => value == literal,
        })
    })?;
    let literal_sites = p.at("literal_sites")?.items()?;
    let mut specialized_literals: HashSet<O> = HashSet::new();
    for site in literal_sites.iter() {
        let position = cx.g(site, "position")?;
        if cx.g(position, "role")?.is_any(SPECIALIZED_ROLES) {
            specialized_literals.insert(cx.g(position, "literal")?.clone());
        }
    }
    for site in literal_sites.iter() {
        if specialized_literals.contains(cx.g(cx.g(site, "position")?, "literal")?) {
            req(!cx.g(site, "disposition")?.is("bound"))?;
        }
    }
    let mut bound_sites = Vec::new();
    for r in literal_sites.iter() {
        if cx.g(r, "disposition")?.is("bound") {
            bound_sites.push(r.clone());
        }
    }
    req(column(cx, &literal_slots, "site")? == bound_sites)?;
    if p.at("literal_policy")?.is("preserve_literals") {
        req(bound_sites.is_empty() && !p.at("bind_uses")?.truthy())?;
    }
    let expressions = p.at("expressions")?.items()?;
    let mut bound = Vec::new();
    for r in expressions.iter() {
        if cx.kind(r)? == "project_sql_bound_literal" {
            bound.push(r.clone());
        }
    }
    req(O::tup(column(cx, &bound, "use")?) == *p.at("bind_uses")?)?;
    zip_strict(&bound, &p.at("bind_uses")?.items()?, |expression, use_ref| {
        req(cx.g(use_ref, "expression")? == cx.g(expression, "ref")?)?;
        req(p.at("literal_slots")?.contains(cx.g(use_ref, "slot")?)?)?;
        req(cx.g(expression, "value_type")? == cx.g(cx.g(use_ref, "slot")?, "value_type")?)
    })?;
    let mut literal_demands = Vec::new();
    for r in demands.iter() {
        if cx.kind(r)? == "project_sql_literal_demand" {
            literal_demands.push(r.clone());
        }
    }
    req(O::tup(column(cx, &literal_demands, "use")?) == *p.at("bind_uses")?)?;
    let expression_sites: HashSet<O> = p.at("expression_sites")?.items()?.iter().cloned().collect();
    let mut context_demands: IndexMap<O, Vec<O>> = IndexMap::new();
    for r in demands.iter() {
        if cx.kind(r)? == "project_sql_expression_demand" {
            let demand = cx.f(r)?;
            let key = O::tup(vec![cx.g(demand.at("site")?, "ref")?.clone(), demand.at("expression")?.clone()]);
            context_demands.entry(key).or_default().push(r.clone());
        }
    }
    let mut predicate_roots: IndexMap<O, O> = IndexMap::new();
    for r in cx.k("project_relationship_predicate_expression") {
        let predicate = cx.f(r)?;
        if !predicate.at("parent")?.none() {
            continue;
        }
        let key = O::tup(vec![predicate.at("owner")?.clone(), predicate.at("context")?.clone()]);
        req(!predicate_roots.contains_key(&key))?;
        predicate_roots.insert(key, r.clone());
    }
    let mut literal_contexts: IndexMap<O, Vec<O>> = IndexMap::new();
    for r in &literal_demands {
        let contexts = literal_context(
            cx,
            r,
            &Literals {
                envelope,
                expression_sites: &expression_sites,
                primary: &primary,
                predicate_roots: &predicate_roots,
                context_demands: &context_demands,
                expression_edges: &expression_edges,
            },
        )?;
        literal_contexts.insert(r.clone(), contexts);
    }

    // Each report has its own entry/link identities, even when an assessment
    // carries a second report of the same plan. Full positions include proof links.
    for report_ref in cx.k("project_sql_requirement_report") {
        let local = cx.f(report_ref)?;
        req(local.at("plan")? == cx.g(&root, "plan")?)?;
        let local_entries = local.at("entries")?.items()?;
        req(O::tup(column(cx, &local_entries, "demand")?) == *p.at("demands")?)?;
        let mut entries: IndexMap<O, O> = IndexMap::new();
        let mut join_entries: IndexMap<O, O> = IndexMap::new();
        for (ordinal, entry_ref) in local_entries.iter().enumerate() {
            let entry = cx.f(entry_ref)?;
            req(entry.at("position")?.int()? == PInt::of(ordinal))?;
            req(entry.at("ref")? == cx.g(entry.at("demand")?, "ref")?)?;
            req(!entries.contains_key(entry.at("demand")?))?;
            entries.insert(entry.at("demand")?.clone(), entry_ref.clone());
            if cx.kind(entry.at("demand")?)? == "project_sql_join_demand" {
                req(!join_entries.contains_key(entry.at("subject")?))?;
                join_entries.insert(entry.at("subject")?.clone(), entry_ref.clone());
            }
        }
        let mut expected_links: Vec<Route> = Vec::new();
        for (demand_ref, entry_ref) in &entries {
            if let Some(contexts) = literal_contexts.get(demand_ref) {
                for context_ref in contexts {
                    let target = entries.get(context_ref).ok_or(EXC)?;
                    expected_links.push((O::s("literal_ancestor_context"), entry_ref.clone(), target.clone()));
                }
            } else if cx.kind(demand_ref)? == "project_sql_join_demand" {
                let demand = cx.f(demand_ref)?;
                if demand.at("kind")?.is_any(&["single_match", "proof_context"]) {
                    let proof_root = demand.at("kind")?.is("single_match");
                    let witness = cx.f(demand.at("witness")?)?;
                    for subject in witness.at(if proof_root { "proofs" } else { "children" })?.items()?.iter() {
                        req(join_entries.contains_key(subject))?;
                        let kind = if proof_root { "single_match_root_proof" } else { "single_match_child_proof" };
                        let target = join_entries.get(subject).ok_or(EXC)?;
                        expected_links.push((O::s(kind), entry_ref.clone(), target.clone()));
                    }
                }
            }
        }
        req(local.at("links")?.size()? == expected_links.len())?;
        let links = local.at("links")?.items()?;
        for (ordinal, (link_ref, expected)) in links.iter().zip(&expected_links).enumerate() {
            let link = cx.f(link_ref)?;
            req(link.at("position")?.int()? == PInt::of(ordinal))?;
            let found = (link.at("kind")?.clone(), link.at("source")?.clone(), link.at("target")?.clone());
            req(found == *expected)?;
        }
    }

    for r in p.at("set_bodies")?.items()?.iter() {
        set_body(cx, r, &primary)?;
    }

    for r in p.at("distincts")?.items()?.iter() {
        let item = cx.f(r)?;
        let quotient = item.at("fields")?.items()?.iter().map(|f| pr(&primary, f).cloned()).collect::<P<Vec<_>>>()?;
        req(!quotient.is_empty())?;
        let ordinals = quotient.iter().map(|q| cx.g(q, "position")?.int()).collect::<P<Vec<_>>>()?;
        req(is_range(&ordinals, quotient.len()))?;
        for q in &quotient {
            let field = cx.f(q)?;
            req(field.at("distinct")? == item.at("ref")?)?;
            req(cx.g(pr(&primary, field.at("input")?)?, "canonical")? == field.at("canonical")?)?;
            req(cx.g(pr(&primary, field.at("output")?)?, "canonical")? == field.at("canonical")?)?;
            req(p.at("all_exports")?.contains(field.at("canonical")?)?)?;
        }
    }
    for r in cx.k("project_row_equivalence_field") {
        let item = cx.f(r)?;
        req(item.at("parents")? == cx.g(item.at("selected")?, "type_sources")?)?;
        for parent in item.at("parents")?.items()?.iter() {
            req(cx.g(parent, "types")? == item.at("types")?)?;
        }
        if !item.at("decimal")?.none() {
            let decimal = cx.f(item.at("decimal")?)?;
            let zero = PInt::of(0);
            req(zero < decimal.at("precision")?.int()? && {
                let scale = decimal.at("scale")?.int()?;
                zero <= scale && scale <= decimal.at("precision")?.int()?
            })?;
            if item.at("parents")?.truthy() && item.at("reason")?.none() {
                req(item.at("decimal")? == cx.g(&item.at("parents")?.at(0)?, "decimal")?)?;
            }
        }
    }
    for r in cx.k("project_ir_output_determination_result") {
        let result = cx.f(r)?;
        let (seed, requested, closure) =
            (cx.f(result.at("seed")?)?, cx.f(result.at("requested")?)?, cx.f(result.at("closure")?)?);
        req(closure.at("seed")? == result.at("seed")?)?;
        let last = cx.f(closure.at("classes")?)?;
        req(seed.at("index")? == requested.at("index")? && requested.at("index")? == last.at("index")?)?;
        let index = cx.f(seed.at("index")?)?;
        let mut available: HashSet<O> = seed.at("classes")?.items()?.iter().cloned().collect();
        for step in closure.at("witness")?.items()?.iter() {
            let witness = cx.f(step)?;
            let fact = cx.f(witness.at("fact")?)?;
            req(index.at("facts")?.contains(witness.at("fact")?)? && fact.at("strength")?.is("strict"))?;
            req(fact.at("supports")?.truthy() && {
                let determinants = fact.at("determinants")?.items()?;
                determinants.iter().all(|d| available.contains(d))
            })?;
            let dependents: Vec<O> =
                fact.at("dependents")?.items()?.iter().filter(|r| !available.contains(*r)).cloned().collect();
            req(O::tup(dependents) == *witness.at("derived")?)?;
            req(witness.at("derived")?.truthy())?;
            available.extend(witness.at("derived")?.items()?.iter().cloned());
        }
        let universe: Vec<O> =
            index.at("universe")?.items()?.iter().filter(|r| available.contains(*r)).cloned().collect();
        req(O::tup(universe) == *last.at("classes")?)?;
        let covered = requested.at("classes")?.items()?.iter().all(|c| available.contains(c));
        req(covered == result.at("status")?.is("proven"))?;
    }
    for r in p.at("hidden_order_requirements")?.items()?.iter() {
        let item = cx.f(r)?;
        let proof = cx.f(item.at("proof")?)?;
        req(proof.at("status")?.is("proven"))?;
        let heads = item.at("determinants")?.items()?.iter().map(|pair| pair.at(0)).collect::<P<Vec<_>>>()?;
        req(O::tup(heads) == *cx.g(proof.at("seed")?, "classes")?)?;
        for pair in item.at("determinants")?.items()?.iter() {
            let (_, ports) = pair.pair()?;
            req(ports.truthy())?;
            req(ports.items()?.iter().all(|port| primary.contains_key(port)))?;
        }
        req(cx.g(proof.at("requested")?, "classes")? == item.at("requested")?)?;
        req(cx.g(pr(&primary, item.at("item")?)?, "value")? == item.at("ref")?)?;
        let ports = column(cx, &p.at("result_exports")?.items()?, "port")?;
        req(!ports.contains(item.at("ref")?))?;
    }
    for r in p.at("order_items")?.items()?.iter() {
        let item = cx.f(r)?;
        let determination = item.at("determination")?;
        if !determination.none() {
            let size = determination.size()?;
            req((size == 2 || size == 3) && determination.at(0)? == *item.at("source")?)?;
            if determination.size()? == 2 {
                req(cx.g(item.at("value")?, "kind")?.is("hidden_order_requirement"))?;
                req(*cx.g(pr(&primary, item.at("value")?)?, "proof")? == determination.at(1)?)?;
            } else {
                let wider: HashSet<O> = determination.at(1)?.items()?.iter().cloned().collect();
                let narrower = determination.at(2)?;
                req(narrower.items()?.iter().all(|x| wider.contains(x)))?;
            }
        }
    }
    let shared = Shared {
        root,
        p,
        source_map,
        envelope,
        primary,
        predicate_sources,
        composition_nodes,
        source_associations,
        window_use_groups,
        window_argument_groups,
        aggregate_groups,
        group_key_groups,
        risk_groups,
    };
    ordering::provided_ordering_relationships(cx, &shared)?;
    sources::rest(cx, &shared)
}

struct Literals<'a, 'c> {
    envelope: &'c Rec,
    expression_sites: &'a HashSet<O>,
    primary: &'a IndexMap<O, O>,
    predicate_roots: &'a IndexMap<O, O>,
    context_demands: &'a IndexMap<O, Vec<O>>,
    expression_edges: &'a IndexMap<O, O>,
}

/// One literal demand's checks; its ancestor context demands.
#[allow(clippy::too_many_lines)]
fn literal_context(cx: &Cx<'_>, r: &O, l: &Literals<'_, '_>) -> P<Vec<O>> {
    let primary = l.primary;
    let demand = cx.f(r)?;
    req(*demand.at("requirements")? == strs(LITERAL_REQUIREMENTS))?;
    req(l.envelope.at("values")?.contains(demand.at("value")?)?)?;
    req(cx.g(demand.at("value")?, "slot")? == cx.g(demand.at("use")?, "slot")?)?;
    let use_rec = cx.f(demand.at("use")?)?;
    let slot = cx.f(use_rec.at("slot")?)?;
    let position = cx.f(cx.g(slot.at("site")?, "position")?)?;
    let context = position.at("context")?;
    req(l.expression_sites.contains(context))?;
    let site = cx.f(context)?;
    let context_kind = cx.kind(context)?;
    req(["project_sql_expression_site", "project_sql_joined_site", "project_sql_match_site"].contains(&context_kind)
        || (context_kind == "project_sql_aggregate_site"
            && site.at("role")?.is("select")
            && cx.kind(site.at("evidence")?)? == "project_aggregate_composition_result_fact"))?;
    req(site.at("role")?.is_any(&["select", "let", "where", "match"]))?;
    req(position.at("context_ref")? == site.at("ref")?
        && position.at("owner")? == site.at("owner")?
        && position.at("evidence")? == site.at("evidence")?
        && *position.at("role")? == if site.at("role")?.is("match") { O::s("on") } else { site.at("role")?.clone() })?;
    req(cx.g(cx.g(pr(primary, position.at("definition")?)?, "entry")?, "owner")? == site.at("owner")?
        && cx.g(pr(primary, site.at("block")?)?, "definition")? == position.at("definition")?)?;
    req(demand.at("subject")? == use_rec.at("ref")?)?;
    req(position.at("expression")? == use_rec.at("expression")?)?;
    let bound_ref = pr(primary, use_rec.at("expression")?)?;
    let bound_expression = cx.f(bound_ref)?;
    req(cx.kind(bound_ref)? == "project_sql_bound_literal"
        && bound_expression.at("site")? == context
        && bound_expression.at("expression")? == position.at("literal")?
        && bound_expression.at("use")? == demand.at("use")?
        && bound_expression.at("value_type")? == position.at("value_type")?)?;
    // Positions follow each checked carrier's root. Predicate expansion
    // may rebuild ancestors while sharing untouched authored subtrees.
    let authored = cx.g(site.at("occurrence")?, "expression")?;
    let predicate_ref = l.predicate_roots.get(&O::tup(vec![site.at("owner")?.clone(), site.at("occurrence")?.clone()]));
    let predicate = predicate_ref.map(|r| cx.f(r)).transpose()?;
    let evidence = cx.f(site.at("evidence")?)?;
    let evidence_kind = base(cx.kind(site.at("evidence")?)?);
    let mut current = authored.clone();
    let predicate_or = |predicate: Option<&super::obj::Rec>| -> P<O> {
        Ok(match predicate {
            None => authored.clone(),
            Some(predicate) => predicate.at("expression")?.clone(),
        })
    };
    if context_kind == "project_sql_match_site" {
        let join_use = cx.f(evidence.at("use")?)?;
        req(join_use.at("owner")? == site.at("owner")?
            && cx.g(join_use.at("clause")?, "on_clause")? == site.at("occurrence")?)?;
        current = evidence.at("expression")?.clone();
    } else if evidence_kind == "project_no_join_scalar_expression"
        || evidence_kind == "project_concrete_joined_namespace_expression"
    {
        req(evidence.at("expression")? == authored)?;
        current = if evidence.has("normalized_expression") { evidence.get("normalized_expression") } else { authored }
            .clone();
    } else if evidence_kind == "project_joined_let_value" {
        let occurrence = cx.f(evidence.at("occurrence")?)?;
        req(occurrence.at("owner")? == site.at("owner")?
            && occurrence.at("binding")? == site.at("occurrence")?
            && occurrence.at("expression")? == authored)?;
        current = predicate_or(predicate)?;
        if evidence.has("normalized_expression") {
            req(*evidence.at("normalized_expression")? == current)?;
        }
    } else if evidence_kind == "project_module_let_binding_fact" {
        req(evidence.at("owner")? == site.at("owner")?
            && evidence.at("binding")? == site.at("occurrence")?
            && cx.g(evidence.at("scope_facts")?, "bindings")?.contains(site.at("occurrence")?)?)?;
        current = predicate_or(predicate)?;
    }
    if let Some(predicate) = predicate {
        req(predicate.at("authored")? == authored)?;
        if context_kind == "project_sql_aggregate_site" {
            // Relationships expand inside the arguments. Bound literals of the
            // result composition follow its authored tree above those calls.
            req(site.at("expression")? == authored && evidence.at("expression")? == authored)?;
        } else {
            req(*predicate.at("expression")? == current)?;
        }
    }
    let mut contexts = Vec::new();
    // Follow only this recorded scalar path, never stage-port references or
    // transitive producer uses. The context root also rejects shortened paths.
    let mut steps = position.at("ancestry")?.items()?.into_owned();
    steps.push(O::tup(vec![position.at("literal")?.clone(), O::None]));
    for step in &steps {
        req(matches!(step, O::Tup(items) if items.len() == 2))?;
        let (parent, ordinal) = step.pair()?;
        req(parent == current)?;
        let key = O::tup(vec![site.at("ref")?.clone(), parent.clone()]);
        let matches = l.context_demands.get(&key).map_or(&[][..], Vec::as_slice);
        req(matches.len() == 1)?;
        let context_demand = cx.f(&matches[0])?;
        let expression_ref = context_demand.at("subject")?;
        let expression = cx.f(pr(primary, expression_ref)?)?;
        req({
            let (a, b) = (context_demand.at("site")?, expression.at("site")?);
            a == b && b == context
        } && {
            let (a, b) = (context_demand.at("expression")?, expression.at("expression")?);
            a == b && *b == parent
        } && context_demand.at("value_type")? == expression.at("value_type")?)?;
        contexts.push(matches[0].clone());
        if ordinal.none() {
            req(expression_ref == use_rec.at("expression")?)?;
        } else {
            req(matches!(ordinal, O::Str(_)))?;
            req(expression_roles(cx.kind(pr(primary, expression_ref)?)?).is_some())?;
            let children = l.expression_edges.get(expression_ref).ok_or(EXC)?;
            let child_position = ordinal.int()?;
            req(PInt::of(0) <= child_position && child_position < PInt::of(children.size()?))?;
            let child = cx.f(pr(primary, &children.at(child_position.index().ok_or(EXC)?)?)?)?;
            req(child.at("site")? == context)?;
            current = child.at("expression")?.clone();
        }
    }
    req(*demand.at("contexts")? == O::tup(contexts.clone()))?;
    Ok(contexts)
}

/// A rewritten statement's certificates (Phase88): each site, its record's first occurrence,
/// rewritten once, and every occurrence and cited plan node of a kind a rule cites. The
/// producer's independent check re-read each certificate's premises before encoding it.
fn rewrite(cx: &Cx<'_>, r: &O) -> P<()> {
    const CITABLE: &[&str] = &["expression", "filter", "expression_block_use", "distinct"];
    let mut sites = HashSet::new();
    for record in cx.g(r, "records")?.items()?.iter() {
        let occurrences = cx.g(record, "occurrences")?.items()?;
        req(occurrences.first().is_some_and(|site| sites.insert(site.clone())))?;
        let mut cited = occurrences.to_vec();
        for evidence in cx.g(record, "evidence")?.items()?.iter() {
            let evidence = cx.f(evidence)?;
            let field = ["ref", "distinct"].into_iter().find(|name| evidence.has(name)).unwrap_or("expression");
            cited.push(evidence.at(field)?.clone());
        }
        for item in &cited {
            req(cx.g(item, "kind")?.is_any(CITABLE))?;
        }
    }
    Ok(())
}

fn set_body(cx: &Cx<'_>, r: &O, primary: &IndexMap<O, O>) -> P<()> {
    let body = cx.f(r)?;
    let operands = body.at("operands")?.items()?.iter().map(|x| pr(primary, x).cloned()).collect::<P<Vec<_>>>()?;
    let columns = body.at("columns")?.items()?.iter().map(|x| pr(primary, x).cloned()).collect::<P<Vec<_>>>()?;
    req(operands.len() >= 2 && !columns.is_empty())?;
    let recursive = body.at("kind")?.is("recursive_union");
    req(recursive == body.at("multiplicity")?.is("recursive_union_distinct"))?;
    if recursive {
        req(operands.len() == 2 && (2..=9).contains(&columns.len()) && body.at("quantifier")?.is("distinct"))?;
        if !columns.len().is_multiple_of(2) {
            let depth = cx.g(columns.last().ok_or(EXC)?, "field")?;
            let field = cx.f(cx.g(depth, "evidence")?)?;
            let resolved = cx.f(field.at("resolved_type")?)?;
            req(field.at("name")?.is("distance")
                && field.at("nullability")?.is("non_null")
                && resolved.at("kind")?.is("builtin")
                && resolved.at("name")?.is("Int"))?;
        }
    }
    req(body.at("fold")?.is("source_order_left_fold"))?;
    let body_ref = body.at("ref")?;
    req(column(cx, &operands, "body")? == vec![body_ref.clone(); operands.len()])?;
    let ordinals = operands.iter().map(|x| cx.g(x, "position")?.int()).collect::<P<Vec<_>>>()?;
    req(is_range(&ordinals, operands.len()))?;
    req(column(cx, &columns, "body")? == vec![body_ref.clone(); columns.len()])?;
    let ordinals = columns.iter().map(|x| cx.g(x, "position")?.int()).collect::<P<Vec<_>>>()?;
    req(is_range(&ordinals, columns.len()))?;
    req(O::tup(column(cx, &columns, "output")?) == *body.at("outputs")?)?;
    for operand in &operands {
        let item = cx.f(operand)?;
        req(item.at("fields")?.size()? == columns.len())?;
        req(cx.g(item.at("use")?, "producer")? == item.at("producer")?)?;
        for field in item.at("fields")?.items()?.iter() {
            let source = cx.f(pr(primary, field)?)?;
            req(source.at("operand")? == item.at("ref")?)?;
            let terminal = cx.f(source.at("terminal")?)?;
            req(primary.contains_key(terminal.at("ref")?))?;
            req(cx.g(terminal.at("ref")?, "kind")?.is_any(&["export", "source_port", "result_port"]))?;
        }
    }
    for (position, column_ref) in columns.iter().enumerate() {
        let item = cx.f(column_ref)?;
        let index = isize::try_from(position).map_err(|_| EXC)?;
        let inputs = operands.iter().map(|x| cx.g(x, "fields")?.at(index)).collect::<P<Vec<_>>>()?;
        req(*item.at("inputs")? == O::tup(inputs.clone()))?;
        let value_inputs = if body.at("kind")?.is("except") { inputs[..inputs.len().min(1)].to_vec() } else { inputs };
        req(*item.at("value_inputs")? == O::tup(value_inputs))?;
        let output = cx.f(pr(primary, item.at("output")?)?)?;
        req(!output.at("canonical")?.none())?;
        req(output.at("definition")? == body.at("definition")?)?;
        req(cx.g(output.at("canonical")?, "field")? == item.at("field")?)?;
        req(cx.g(output.at("canonical")?, "identity")? == cx.g(item.at("semantic")?, "identity")?)?;
    }
    Ok(())
}

/// `{key: [values]}` lookups the second half shares.
pub(super) fn group<'a>(groups: &'a IndexMap<O, Vec<O>>, key: &O) -> &'a [O] {
    groups.get(key).map_or(&[], Vec::as_slice)
}
