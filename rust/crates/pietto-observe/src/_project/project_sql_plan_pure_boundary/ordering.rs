//! `_provided_ordering_relationships`: provided ORDER authority in ordinary
//! and rebound property routes.
//!
//! Python walks `carriers` as a `set` of `Ref`s, whose order follows the
//! process's string-hash seed; this walks them in document order. Only a
//! document failing two different ways in two carriers can tell the two
//! apart, and then the oracle itself varies from run to run.

use std::collections::HashSet;

use indexmap::IndexMap;

use super::obj::{Cx, EXC, O, P, PInt, req};
use super::relationships::{Shared, column, is_range, pr};

type Key = (O, O, O);

fn owner_key(cx: &Cx<'_>, owner: &O) -> P<Key> {
    let value = cx.f(owner)?;
    Ok((
        value.at("module_position")?.clone(),
        value.at("declaration_position")?.clone(),
        value.at("let_position")?.clone(),
    ))
}

fn output_owner(cx: &Cx<'_>, output: &O) -> P<Key> {
    req(cx.kind(output)? == "project_ir_relation_row_output")?;
    let anchor = cx.g(cx.g(output, "occurrence")?, "anchor")?;
    req(cx.kind(anchor)? == "project_ir_relation_anchor")?;
    owner_key(cx, cx.g(anchor, "identity")?)
}

#[allow(clippy::too_many_lines)]
pub(super) fn provided_ordering_relationships(cx: &Cx<'_>, s: &Shared<'_>) -> P<()> {
    let (plan, primary) = (s.p, &s.primary);
    let carrier_list = cx.k("project_ir_provided_relation_ordering");
    let carriers: HashSet<&O> = carrier_list.iter().collect();
    let mut linked: HashSet<O> = HashSet::new();

    let mut orders: IndexMap<O, Vec<O>> = IndexMap::new();
    for r in plan.at("orders")?.items()?.iter() {
        let order = cx.f(r)?;
        let source = cx.f(order.at("source")?)?;
        orders.entry(source.at("owner")?.clone()).or_default().push(r.clone());
    }
    let mut authored: IndexMap<O, Vec<O>> = IndexMap::new();
    for r in s.source_map.at("sites")?.items()?.iter() {
        authored.entry(cx.g(r, "occurrence")?.clone()).or_default().push(r.clone());
    }

    for r in carrier_list {
        let provided = cx.f(r)?;
        let owner = cx.g(provided.at("evidence")?, "owner")?;
        req(output_owner(cx, provided.at("output")?)? == owner_key(cx, owner)?)?;
        let owner_kind = cx.kind(cx.g(owner, "definition")?)?;
        req(["table_def", "query_def"].contains(&super::obj::base(owner_kind)))?;
        let matches = orders.get(owner).map_or(&[][..], Vec::as_slice);
        req(matches.len() == 1)?;
        let order = cx.f(&matches[0])?;
        let source = cx.f(order.at("source")?)?;
        let clause = cx.f(source.at("clause")?)?;
        req(provided.at("items")?.truthy() && provided.at("items")? == clause.at("items")?)?;
        let mut found = false;
        for site in authored.get(source.at("clause")?).map_or(&[][..], Vec::as_slice) {
            if cx.g(site, "declaration")? == owner && cx.g(site, "container")? == cx.g(owner, "definition")? {
                found = true;
                break;
            }
        }
        req(found)?;
        let source_items = source.at("items")?.items()?;
        req(O::tup(column(cx, &source_items, "item")?) == *provided.at("items")?)?;
        let ordinals = source_items.iter().map(|r| cx.g(r, "source_ordinal")?.int()).collect::<P<Vec<PInt>>>()?;
        req(is_range(&ordinals, provided.at("items")?.size()?))?;
        let sources = order
            .at("items")?
            .items()?
            .iter()
            .map(|r| cx.g(pr(primary, r)?, "source").cloned())
            .collect::<P<Vec<_>>>()?;
        req(O::tup(sources) == *source.at("items")?)?;
        for item_ref in source_items.iter() {
            let item = cx.f(item_ref)?;
            let original = cx.f(item.at("item")?)?;
            req(item.at("owner")? == owner && item.at("clause")? == source.at("clause")?)?;
            req(item.at("expression")? == original.at("expression")?)?;
            let direction = original.at("direction")?;
            req(*item.at("direction")? == if direction.none() { O::s("asc") } else { direction.clone() })?;
        }
        let boundary = cx.f(pr(primary, order.at("boundary")?)?)?;
        req(boundary.at("kind")?.is("relation_ordering"))?;
        req(cx.g(cx.g(pr(primary, boundary.at("definition")?)?, "entry")?, "owner")? == owner)?;
    }

    // An ordinary PropertyStage is the complete fragment inventory, shared by
    // its ORDER and LIMIT boundaries. Row-shape order retains operator order;
    // scalar shape records between row groups do not create new row stages.
    let mut stage_users: IndexMap<O, Vec<O>> = IndexMap::new();
    let mut result_users: IndexMap<O, Vec<(O, O)>> = IndexMap::new();
    let mut operator_ordering: IndexMap<O, IndexMap<O, bool>> = IndexMap::new();
    for r in plan.at("result_boundaries")?.items()?.iter() {
        let boundary = cx.f(r)?;
        let entry_ref = cx.g(pr(primary, boundary.at("definition")?)?, "entry")?;
        if !["project_ir_reused_effective_output", "project_ir_rebound_existing_output"].contains(&cx.kind(entry_ref)?)
        {
            continue;
        }
        let entry = cx.f(entry_ref)?;
        req(entry.at("operators")?.contains(boundary.at("operator")?)?)?;
        let operator = cx.f(boundary.at("operator")?)?;
        req(operator.at("kind")? == boundary.at("kind")?)?;
        req(cx.g(operator.at("evidence")?, "owner")? == entry.at("owner")?)?;
        if !operator_ordering.contains_key(entry_ref) {
            let mut active = false;
            let mut values = IndexMap::new();
            for item_ref in entry.at("operators")?.items()?.iter() {
                let kind = cx.g(item_ref, "kind")?;
                active =
                    kind.is("relation_ordering") || (active && kind.is_any(&["row_filter", "result_filter", "limit"]));
                values.insert(item_ref.clone(), active);
            }
            operator_ordering.insert(entry_ref.clone(), values);
        }
        let properties = boundary.at("properties")?;
        if cx.kind(properties)? == "project_ir_property_stage" {
            stage_users.entry(properties.clone()).or_default().push(entry_ref.clone());
        } else {
            result_users.entry(properties.clone()).or_default().push((entry_ref.clone(), r.clone()));
        }
    }

    for stage_ref in cx.k("project_ir_property_stage") {
        let stage = cx.f(stage_ref)?;
        let provided_items = stage.at("provided")?.items()?;
        let members: Vec<O> = provided_items.iter().filter(|r| carriers.contains(r)).cloned().collect();
        let users = stage_users.get(stage_ref).map_or(&[][..], Vec::as_slice);
        let entries: HashSet<&O> = users.iter().collect();
        if members.is_empty() && entries.is_empty() {
            continue;
        }
        req(entries.len() == 1)?;
        let entry_ref = users[0].clone();
        let entry = cx.f(&entry_ref)?;
        let mut rows = Vec::new();
        for r in provided_items.iter() {
            if cx.kind(r)? == "project_ir_provided_output_shape"
                && cx.kind(cx.g(r, "output")?)? == "project_ir_relation_row_output"
            {
                rows.push(cx.g(r, "output")?.clone());
            }
        }
        req(rows.len() == entry.at("operators")?.size()? && rows.iter().collect::<HashSet<_>>().len() == rows.len())?;
        let mut by_output: IndexMap<O, Vec<O>> = IndexMap::new();
        for member in &members {
            by_output.entry(cx.g(member, "output")?.clone()).or_default().push(member.clone());
        }
        let mut expected = Vec::new();
        let operators = entry.at("operators")?.items()?;
        for (operator_ref, output) in operators.iter().zip(&rows) {
            req(output_owner(cx, output)? == owner_key(cx, entry.at("owner")?)?)?;
            let matches = by_output.get(output).map_or(&[][..], Vec::as_slice);
            let ordered = *operator_ordering.get(&entry_ref).and_then(|v| v.get(operator_ref)).ok_or(EXC)?;
            if ordered {
                req(matches.len() == 1)?;
                req(cx.g(&matches[0], "evidence")? == cx.g(operator_ref, "evidence")?)?;
                expected.push(matches[0].clone());
            } else {
                req(matches.is_empty())?;
            }
        }
        if operators.len() != rows.len() {
            return Err(EXC);
        }
        req(expected == members)?;
        linked.extend(members);
    }

    for r in cx.k("project_ir_query_block_result_properties") {
        let properties = cx.f(r)?;
        let member = properties.at("ordering")?;
        if carriers.contains(member) {
            let output = cx.g(properties.at("relational")?, "output")?;
            req(cx.g(member, "output")? == output)?;
            req(cx.g(properties.at("effect")?, "output")? == output)?;
        }
        for (entry_ref, boundary_ref) in result_users.get(r).map_or(&[][..], Vec::as_slice) {
            let operator = cx.g(boundary_ref, "operator")?;
            let expected = *operator_ordering.get(entry_ref).and_then(|v| v.get(operator)).ok_or(EXC)?;
            req(carriers.contains(member) == expected)?;
            if expected {
                req(cx.g(member, "evidence")? == cx.g(operator, "evidence")?)?;
                linked.insert(member.clone());
            }
        }
    }
    req(linked.iter().collect::<HashSet<_>>() == carriers)
}
