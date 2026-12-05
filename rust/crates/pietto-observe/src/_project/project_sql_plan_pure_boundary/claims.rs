//! `_existence_claims`, `_predicate_claims` and `_scalar_any_claims`.

use std::collections::HashSet;

use indexmap::IndexMap;

use super::Status;
use super::obj::{Cx, EXC, O, P, PInt, Rej, base, dict, exc, req};
use super::relationships::{Route, Routes, acyclic, all, any, column, is_range};

type Generated = IndexMap<O, O>;

/// `child if type(child) is tuple else (child,)`.
fn spread(child: &O) -> Vec<O> {
    match child {
        O::Tup(items) => items.to_vec(),
        other => vec![other.clone()],
    }
}

fn route(kind: &str, node: &O, evidence: &O) -> Route {
    (O::s(kind), node.clone(), evidence.clone())
}

/// The shared `conjuncts(root)`: the operands of a left-deep `and` chain.
fn conjuncts(cx: &Cx<'_>, root: &O) -> P<Vec<O>> {
    let (mut pending, mut seen, mut result) = (vec![root.clone()], HashSet::new(), Vec::new());
    while let Some(item) = pending.pop() {
        req(!seen.contains(&item))?;
        seen.insert(item.clone());
        let value = cx.f(&item)?;
        if cx.kind(&item)? == "binary_expr" && value.at("operator")?.is("and") {
            pending.extend([value.at("right")?.clone(), value.at("left")?.clone()]);
        } else {
            result.push(item);
        }
    }
    Ok(result)
}

const EXISTENCE_SYNTAX: &[&str] = &[
    "query_def",
    "table_def",
    "from_clause",
    "join_clause",
    "join_on_clause",
    "join_filter_clause",
    "where_clause",
    "let_clause",
    "let_binding",
    "select_item",
    "query_let_declaration",
    "any_expr",
    "literal_expr",
    "name_expr",
    "dotted_name_expr",
    "call_expr",
    "unary_expr",
    "binary_expr",
    "comparison_expr",
    "conditional_expr",
    "membership_expr",
    "cast_expr",
    "between_expr",
    "is_null_expr",
    "type_expr",
    "type_argument",
    "relationship_template",
    "relationship_parameter",
    "shape_def",
    "field_def",
];

/// `nodes(root)` of `_existence_claims`.
fn existence_nodes(cx: &Cx<'_>, root: &O) -> P<Vec<O>> {
    let (mut pending, mut seen, mut result) = (vec![root.clone()], HashSet::new(), Vec::new());
    while let Some(item) = pending.pop() {
        if !matches!(item, O::Ref(_)) || seen.contains(&item) {
            continue;
        }
        seen.insert(item.clone());
        if !EXISTENCE_SYNTAX.contains(&base(cx.kind(&item)?)) {
            continue;
        }
        for (name, value) in cx.f(&item)?.items().iter().rev() {
            if ["span", "binding_span", "target_binding_span", "relation_span", "name_span"].contains(name) {
                continue;
            }
            pending.extend(spread(value).into_iter().rev());
        }
        result.push(item);
    }
    Ok(result)
}

/// `_existence_claims`: the authored-to-generated ANY bridge and the
/// replay of checked LET captures.
#[allow(clippy::too_many_lines)]
pub(super) fn existence_claims(cx: &Cx<'_>) -> P<(Routes, Generated)> {
    let mut plans = cx.k("project_sql_plan_with_any").to_vec();
    plans.extend(cx.k("project_sql_plan_with_scalar_any").iter().cloned());
    if plans.is_empty() {
        req(cx.k("any_use_info").is_empty())?;
        return Ok((Routes::new(), Generated::new()));
    }
    req(plans.len() == 1)?;
    let plan = cx.f(&plans[0])?;
    let uses_value = plan.at("existence_generators")?;
    let uses = uses_value.items()?;
    req(uses.iter().collect::<HashSet<_>>().len() == uses_value.size()?)?;
    req(uses.iter().collect::<HashSet<_>>() == cx.k("any_use_info").iter().collect::<HashSet<_>>())?;

    let generator = |root: &O| -> P<Option<(O, &'static str)>> {
        if cx.kind(root)? == "any_expr" {
            return Ok(Some((root.clone(), "semi")));
        }
        let value = cx.f(root)?;
        if cx.kind(root)? == "unary_expr"
            && value.at("operator")?.is("not")
            && cx.kind(value.at("operand")?)? == "any_expr"
        {
            return Ok(Some((value.at("operand")?.clone(), "anti")));
        }
        Ok(None)
    };

    let mut condition_by_clause: IndexMap<O, Vec<(O, O)>> = IndexMap::new();
    for join_ref in plan.at("joins")?.items()?.iter() {
        let join = cx.f(join_ref)?;
        let condition_ref = cx.g(join.at("source")?, "condition")?;
        let condition = cx.f(condition_ref)?;
        let clause = cx.g(condition.at("use")?, "clause")?;
        condition_by_clause.entry(clause.clone()).or_default().push((join_ref.clone(), condition_ref.clone()));
    }
    let mut authored: HashSet<O> = HashSet::new();
    let synthetic: HashSet<O> = uses.iter().map(|u| cx.g(u, "clause").cloned()).collect::<P<_>>()?;
    for use_ref in uses.iter() {
        let used = cx.f(use_ref)?;
        authored.extend(existence_nodes(cx, used.at("authored_owner")?)?);
        for clause in used.at("normalized_joins")?.items()?.iter() {
            if !synthetic.contains(clause) {
                authored.extend(existence_nodes(cx, clause)?);
            }
        }
    }
    for template in cx.k("relationship_template") {
        authored.extend(existence_nodes(cx, template)?);
    }
    let (mut routes, mut generated) = (Routes::new(), Generated::new());
    let mut by_owner: IndexMap<O, Vec<O>> = IndexMap::new();
    for use_ref in uses.iter() {
        by_owner.entry(cx.g(use_ref, "owner")?.clone()).or_default().push(use_ref.clone());
    }
    for local in by_owner.values() {
        let first = cx.f(&local[0])?;
        let owner = cx.f(first.at("authored_owner")?)?;
        req(all(local, |r| {
            Ok(cx.g(r, "authored_owner")? == first.at("authored_owner")?
                && cx.g(r, "normalized_joins")? == first.at("normalized_joins")?)
        })?)?;
        let mut expected: Vec<(O, O, usize, &str)> = Vec::new();
        for prefix in 0..=owner.at("join_clauses")?.size()? {
            for context in owner.at("join_filters")?.items()?.iter() {
                if cx.g(context, "preceding_join_count")?.int()? == PInt::of(prefix) {
                    for item in conjuncts(cx, cx.g(context, "expression")?)? {
                        let Some((expression, kind)) = generator(&item)? else {
                            return Err(Rej::of(Status::InvalidRelation));
                        };
                        expected.push((expression, context.clone(), prefix, kind));
                    }
                }
            }
        }
        req(expected.len() == local.len())?;
        for (position, (use_ref, (expression, context, prefix, kind))) in local.iter().zip(&expected).enumerate() {
            let used = cx.f(use_ref)?;
            let ordinal = used.at("input_ordinal")?.int()?;
            req(used.at("expression")? == expression && used.at("context")? == context)?;
            req(used.at("preceding_join_count")?.int()? == PInt::of(*prefix)
                && ordinal == PInt::of(prefix + position + 1))?;
            req(PInt::of(0) < ordinal && ordinal <= PInt::of(used.at("normalized_joins")?.size()?) && {
                let at = ordinal.pred().index().ok_or(EXC)?;
                used.at("normalized_joins")?.at(at)? == *used.at("clause")?
            })?;
            req(cx.g(used.at("clause")?, "kind")?.is(kind))?;
        }
    }
    for use_ref in uses.iter() {
        let used = cx.f(use_ref)?;
        let matches = condition_by_clause.get(used.at("clause")?).map_or(&[][..], Vec::as_slice);
        req(matches.len() == 1)?;
        let (join_ref, condition_ref) = &matches[0];
        let condition = cx.f(condition_ref)?;
        req(cx.g(join_ref, "position")?.int()?.succ() == used.at("input_ordinal")?.int()?)?;
        let owner = cx.g(condition.at("use")?, "owner")?;
        req(cx.g(owner, "definition")? == used.at("owner")?)?;
        req(cx.kind(used.at("context")?)? == "join_filter_clause")?;
        let mut nodes = existence_nodes(cx, used.at("clause")?)?;
        nodes.extend(existence_nodes(cx, condition.at("expression")?)?);
        for node in nodes {
            if authored.contains(&node) {
                continue;
            }
            req(generated.entry(node.clone()).or_insert_with(|| use_ref.clone()) == use_ref)?;
            routes.entry(node).or_default().push(route(
                "existence_generator_expansion",
                used.at("expression")?,
                use_ref,
            ));
        }
    }
    Ok((routes, generated))
}

const PREDICATE_SYNTAX: &[&str] = &[
    "any_expr",
    "literal_expr",
    "name_expr",
    "dotted_name_expr",
    "call_expr",
    "unary_expr",
    "binary_expr",
    "comparison_expr",
    "conditional_expr",
    "membership_expr",
    "cast_expr",
    "between_expr",
    "is_null_expr",
    "type_expr",
    "type_argument",
];

/// The syntax `Ref`s among a record's values, skipping `skip` names.
fn syntax_children(cx: &Cx<'_>, node: &O, skip: &[&str]) -> P<Vec<O>> {
    let mut out = Vec::new();
    for (name, child) in cx.f(node)?.items() {
        if skip.contains(name) {
            continue;
        }
        for item in spread(child) {
            if matches!(item, O::Ref(_)) && PREDICATE_SYNTAX.contains(&cx.kind(&item)?) {
                out.push(item);
            }
        }
    }
    Ok(out)
}

/// Every syntax node reachable from `root` (`subtree` / `selected_nodes`).
fn reachable(cx: &Cx<'_>, root: &O) -> P<HashSet<O>> {
    let (mut pending, mut seen) = (vec![root.clone()], HashSet::new());
    while let Some(node) = pending.pop() {
        if seen.contains(&node) {
            continue;
        }
        seen.insert(node.clone());
        pending.extend(syntax_children(cx, &node, &["span"])?);
    }
    Ok(seen)
}

/// The mandatory equalities matching `binding` to the use's target.
fn equality_pairs(cx: &Cx<'_>, equalities: &O, binding: &O, target: &O) -> P<Vec<(O, &'static str)>> {
    let mut out = Vec::new();
    for p in equalities.items()?.iter() {
        for (side, other) in [("left", "right"), ("right", "left")] {
            if cx.g(cx.g(p, side)?, "binding")? == binding && {
                let other_binding = cx.g(cx.g(p, other)?, "binding")?;
                (binding == target && other_binding != target) || (binding != target && other_binding == target)
            } {
                out.push((p.clone(), side));
            }
        }
    }
    Ok(out)
}

/// `all(any(fields[member]["field_position"] in matched for member in
/// fields[group]["members"]) for group in determinants)`.
fn determined(cx: &Cx<'_>, determinants: &O, matched: &HashSet<O>) -> P<bool> {
    all(&determinants.items()?, |group| {
        for m in cx.g(group, "members")?.items()?.iter() {
            if matched.contains(cx.g(m, "field_position")?) {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

/// By position: a materialized input's current field stands for the member of
/// its properties at that position.
fn matched_fields(cx: &Cx<'_>, pairs: &[(O, &str)]) -> P<HashSet<O>> {
    pairs.iter().map(|(p, side)| cx.g(cx.g(cx.g(p, side)?, "input_field")?, "field_position").cloned()).collect()
}

/// `len(a) == len(b) == ...` with Python's left-to-right short circuit.
fn same_lengths(first: &O, rest: &[&O]) -> P<bool> {
    let mut previous = first.size()?;
    for item in rest {
        let size = item.size()?;
        if size != previous {
            return Ok(false);
        }
        previous = size;
    }
    Ok(true)
}

/// `_predicate_claims`: formal call binding, normalization and proof
/// claims, checked independently.
#[allow(clippy::too_many_lines)]
pub(super) fn predicate_claims(cx: &Cx<'_>) -> P<Routes> {
    let mut provenance = Routes::new();
    let mut owned_calls: Vec<O> = Vec::new();
    let mut contexts: HashSet<O> = HashSet::new();
    let mut owner_ordinals: IndexMap<O, Vec<PInt>> = IndexMap::new();
    let equalities = |root: &O| -> P<Vec<O>> {
        let mut out = Vec::new();
        for node in conjuncts(cx, root)? {
            if cx.kind(&node)? == "comparison_expr"
                && cx.g(&node, "operator")?.is("==")
                && cx.kind(cx.g(&node, "left")?)? == "dotted_name_expr"
                && cx.kind(cx.g(&node, "right")?)? == "dotted_name_expr"
            {
                out.push(node);
            }
        }
        Ok(out)
    };

    for reference in cx.k("project_relationship_predicate_expression") {
        let value = cx.f(reference)?;
        let (owner, context) = (value.at("owner")?, value.at("context")?);
        let parent = value.at("parent")?;
        if parent.none() {
            let context_key = O::tup(vec![owner.clone(), context.clone()]);
            req(!contexts.contains(&context_key))?;
            contexts.insert(context_key);
            req(value.at("authored")? == cx.g(context, "expression")?)?;
        } else {
            let original = cx.f(parent)?;
            req(original.at("parent")?.none() && original.at("owner")? == owner && original.at("context")? == context)?;
            let subtree = reachable(cx, original.at("authored")?)?;
            req(subtree.contains(value.at("authored")?))?;
            let selected_nodes = reachable(cx, value.at("authored")?)?;
            let original_calls = original.at("calls")?.items()?;
            let mut expected_calls = Vec::new();
            for call in original_calls.iter() {
                if selected_nodes.contains(cx.g(call, "call")?) {
                    expected_calls.push(call.clone());
                }
            }
            req(O::tup(expected_calls.clone()) == *value.at("calls")?)?;
            let left = value.at("argument_bindings")?;
            let mut kept = Vec::new();
            let original_bindings = original.at("argument_bindings")?.items()?;
            for (call, bindings) in original_calls.iter().zip(original_bindings.iter()) {
                if expected_calls.contains(call) {
                    kept.push(bindings.clone());
                }
            }
            if original_calls.len() != original_bindings.len() {
                return exc();
            }
            req(*left == O::tup(kept))?;
        }
        let images =
            if value.has("any_expressions") { value.get("any_expressions").clone() } else { O::tup(Vec::new()) };
        let bindings = if value.has("any_bindings") { value.get("any_bindings").clone() } else { O::tup(Vec::new()) };
        req(bindings.size()? == images.size()?)?;
        let (mut authored_any, mut observed_any) = (Vec::new(), Vec::new());
        let mut pending_any = vec![(value.at("authored")?.clone(), false)];
        let mut seen_any: HashSet<O> = HashSet::new();
        while let Some((node, finished)) = pending_any.pop() {
            if finished {
                if cx.kind(&node)? == "any_expr" {
                    observed_any.push(node);
                }
                continue;
            }
            req(!seen_any.contains(&node))?;
            seen_any.insert(node.clone());
            if cx.kind(&node)? == "any_expr" {
                authored_any.push(node.clone());
            }
            pending_any.push((node.clone(), true));
            let children = syntax_children(cx, &node, &["span", "binding_span", "relation_span", "callee"])?;
            pending_any.extend(children.into_iter().rev().map(|child| (child, false)));
        }
        let image_items = images.items()?;
        let heads = image_items.iter().map(|pair| pair.at(0)).collect::<P<Vec<_>>>()?;
        req(heads == observed_any)?;
        let binding_items = bindings.items()?;
        let reads = binding_items
            .iter()
            .map(|b| cx.g(cx.g(cx.g(b, "resolution")?, "read")?, "expression").cloned())
            .collect::<P<Vec<_>>>()?;
        req(reads == authored_any)?;
        req(all(&binding_items, |b| Ok(cx.g(b, "owner")? == owner))?)?;
        req(all(&image_items, |pair| Ok(pair.size()? == 2))?)?;
        req({
            let firsts = image_items.iter().map(|pair| pair.at(0)).collect::<P<HashSet<_>>>()?;
            firsts.len() == image_items.len() && {
                let seconds = image_items.iter().map(|pair| pair.at(1)).collect::<P<HashSet<_>>>()?;
                image_items.len() == seconds.len()
            }
        })?;
        req(value.at("calls")?.size()? == value.at("argument_bindings")?.size()?)?;
        if !value.at("calls")?.truthy() {
            req(value.at("authored")? == value.at("expression")?)?;
            continue;
        }
        let mut call_roots: IndexMap<O, O> = IndexMap::new();
        let calls = value.at("calls")?.items()?;
        let argument_bindings = value.at("argument_bindings")?.items()?;
        for (call_ref, call_bindings) in calls.iter().zip(argument_bindings.iter()) {
            let call = cx.f(call_ref)?;
            if parent.none() {
                req(!owned_calls.contains(call_ref))?;
                owned_calls.push(call_ref.clone());
            }
            req(call.at("owner")? == cx.g(owner, "definition")? && call.at("context")? == context)?;
            req(!call_roots.contains_key(call.at("call")?))?;
            call_roots.insert(call.at("call")?.clone(), call_ref.clone());
            if parent.none() {
                owner_ordinals.entry(owner.clone()).or_default().push(call.at("ordinal")?.int()?);
            }
            let template = cx.f(call.at("template")?)?;
            let parameters = cx.g(template.at("declaration")?, "parameters")?;
            let shapes = template.at("parameter_shapes")?;
            let actuals = cx.g(call.at("call")?, "arguments")?;
            req(same_lengths(call.at("arguments")?, &[parameters, shapes, actuals, call_bindings])?)?;
            let columns = [
                call.at("arguments")?.items()?,
                parameters.items()?,
                shapes.items()?,
                actuals.items()?,
                call_bindings.items()?,
            ];
            for i in 0..columns.iter().map(|c| c.len()).min().unwrap_or(0) {
                let (argument_ref, parameter, shape, actual, binding_ref) =
                    (&columns[0][i], &columns[1][i], &columns[2][i], &columns[3][i], &columns[4][i]);
                let (argument, binding) = (cx.f(argument_ref)?, cx.f(binding_ref)?);
                req(argument.at("parameter")? == parameter
                    && argument.at("shape")? == shape
                    && argument.at("argument")? == actual)?;
                req(cx.kind(actual)? == "name_expr")?;
                let target = match cx.kind(binding_ref)? {
                    "project_relation_binding_occurrence" => {
                        req(binding.at("owner")? == owner && argument.at("occurrence")? == binding.at("site")?)?;
                        req(cx.g(actual, "name")? == binding.at("name")?)?;
                        binding.at("target")?
                    }
                    "project_any_row_binding" => {
                        let resolution = cx.f(binding.at("resolution")?)?;
                        let source = cx.f(resolution.at("read")?)?;
                        req(source.at("owner")? == owner && argument.at("occurrence")? == source.at("expression")?)?;
                        req(cx.g(actual, "name")? == cx.g(source.at("expression")?, "binding_name")?)?;
                        resolution.at("target_symbol")?
                    }
                    _ => {
                        let source = cx.f(binding.at("reference")?)?;
                        req(source.at("owner")? == owner && argument.at("occurrence")? == source.at("from_clause")?)?;
                        let source_clause = cx.f(source.at("from_clause")?)?;
                        let fallback = source_clause.at("source_name")?;
                        let name = if source_clause.has("binding_name") {
                            source_clause.get("binding_name")
                        } else {
                            fallback
                        };
                        req(cx.g(actual, "name")? == name)?;
                        binding.at("target_symbol")?
                    }
                };
                req(!target.none())?;
                req(argument.at("relation")? == cx.g(cx.g(target, "target_occurrence")?, "definition")?)?;
            }
            if columns.iter().any(|c| c.len() != columns[0].len()) {
                return exc();
            }
        }
        if calls.len() != argument_bindings.len() {
            return exc();
        }
        let mandatory: HashSet<O> = if ["join_on_clause", "where_clause"].contains(&cx.kind(context)?) {
            let root = if parent.none() { value.at("authored")? } else { cx.g(parent, "authored")? };
            conjuncts(cx, root)?.into_iter().collect()
        } else {
            HashSet::new()
        };
        for call_ref in calls.iter() {
            let call = cx.f(call_ref)?;
            let left = call.at("mandatory_equalities")?;
            let right =
                if mandatory.contains(call.at("call")?) { equalities(call.at("expanded")?)? } else { Vec::new() };
            req(*left == O::tup(right))?;
        }

        let mut observed_calls = Vec::new();
        let mut visited: HashSet<(O, O, O)> = HashSet::new();
        let mut pending = vec![(value.at("authored")?.clone(), value.at("expression")?.clone(), O::None)];
        while let Some((authored, normalized, expansion)) = pending.pop() {
            match &authored {
                O::Ref(_) => {
                    req(matches!(normalized, O::Ref(_)))?;
                    let identity = (authored.clone(), normalized.clone(), expansion.clone());
                    req(!visited.contains(&identity))?;
                    visited.insert(identity);
                    if expansion.none() && call_roots.contains_key(&authored) {
                        let call_ref = call_roots.get(&authored).ok_or(EXC)?;
                        let call = cx.f(call_ref)?;
                        req(normalized == *call.at("expanded")?)?;
                        observed_calls.push(call_ref.clone());
                        let template = cx.f(cx.g(call.at("template")?, "declaration")?)?;
                        pending.push((template.at("body")?.clone(), normalized.clone(), call_ref.clone()));
                        continue;
                    }
                    req(cx.kind(&authored)? == cx.kind(&normalized)?)?;
                    req(PREDICATE_SYNTAX.contains(&cx.kind(&authored)?))?;
                    let (before, after) = (cx.f(&authored)?, cx.f(&normalized)?);
                    if cx.kind(&authored)? == "any_expr" {
                        req(images.contains(&O::tup(vec![authored.clone(), normalized.clone()]))?)?;
                    }
                    if !expansion.none() {
                        let call = cx.f(&expansion)?;
                        req(cx.f(after.at("span")?)? == cx.f(cx.g(call.at("call")?, "span")?)?)?;
                        if parent.none() {
                            provenance.entry(normalized.clone()).or_default().extend([
                                route("relationship_predicate_call", call.at("call")?, &expansion),
                                route("relationship_predicate_body", &authored, &expansion),
                            ]);
                        }
                    } else if authored != normalized {
                        req(before.at("span")? == after.at("span")?)?;
                        if parent.none() {
                            provenance.entry(normalized.clone()).or_default().push(route(
                                "normalized_expression",
                                &authored,
                                reference,
                            ));
                        }
                    }
                    for (key, _) in before.items().iter().rev() {
                        let key = *key;
                        if key == "span" {
                            continue;
                        }
                        if key == "binding_span" || key == "relation_span" {
                            req(before.at(key)? == after.at(key)?)?;
                            continue;
                        }
                        if key == "callee" && cx.kind(&authored)? == "call_expr" {
                            req(before.at(key)? == after.at(key)?)?;
                            continue;
                        }
                        if key == "parts" && !expansion.none() {
                            let argument_refs = cx.g(&expansion, "arguments")?.items()?;
                            for a in argument_refs.iter() {
                                cx.f(a)?;
                            }
                            let mut replacements = Vec::new();
                            for a in argument_refs.iter() {
                                if *cx.g(cx.g(a, "parameter")?, "name")? == before.at(key)?.at(0)? {
                                    replacements.push(a.clone());
                                }
                            }
                            if !replacements.is_empty() {
                                req(replacements.len() == 1)?;
                                let argument = cx.f(&replacements[0])?;
                                let mut image = vec![cx.g(argument.at("argument")?, "name")?.clone()];
                                image.extend(before.at(key)?.slice(Some(1), None)?.items()?.iter().cloned());
                                req(*after.at(key)? == O::tup(image))?;
                                if parent.none() {
                                    provenance.get_mut(&normalized).ok_or(EXC)?.push(route(
                                        "relationship_predicate_argument",
                                        argument.at("argument")?,
                                        &replacements[0],
                                    ));
                                }
                                continue;
                            }
                        }
                        pending.push((before.at(key)?.clone(), after.at(key)?.clone(), expansion.clone()));
                    }
                }
                O::Tup(items) => {
                    req(matches!(&normalized, O::Tup(other) if other.len() == items.len()))?;
                    let others = normalized.items()?;
                    pending.extend(
                        items.iter().zip(others.iter()).rev().map(|(a, b)| (a.clone(), b.clone(), expansion.clone())),
                    );
                }
                _ => req(authored == normalized)?,
            }
        }
        req(O::tup(observed_calls) == *value.at("calls")?)?;
    }
    req(owned_calls.iter().collect::<HashSet<_>>() == cx.k("relationship_call_info").iter().collect::<HashSet<_>>())?;
    for ordinals in owner_ordinals.values() {
        let mut sorted = ordinals.clone();
        sorted.sort();
        req(is_range(&sorted, ordinals.len()))?;
    }

    let calls_of = |r: &O| -> P<O> {
        let predicate = cx.g(r, "predicate_expression")?;
        Ok(if predicate.none() { O::tup(Vec::new()) } else { cx.g(predicate, "calls")?.clone() })
    };
    let mut predicate_conditions = cx.k("project_predicate_join_condition").to_vec();
    for r in cx.k("project_any_join_condition") {
        if calls_of(r)?.truthy() || cx.g(r, "mandatory_equalities")?.truthy() {
            predicate_conditions.push(r.clone());
        }
    }
    for condition_ref in &predicate_conditions {
        let condition = cx.f(condition_ref)?;
        let calls = calls_of(condition_ref)?;
        req(calls.truthy() || condition.at("mandatory_equalities")?.truthy())?;
        let used = cx.f(condition.at("use")?)?;
        if !condition.at("predicate_expression")?.none() {
            let predicate = cx.f(condition.at("predicate_expression")?)?;
            req(condition.at("expression")? == predicate.at("expression")?)?;
            req(predicate.at("owner")? == used.at("owner")?
                && predicate.at("context")? == cx.g(used.at("clause")?, "on_clause")?)?;
        }
        let mut resolved: IndexMap<O, O> = IndexMap::new();
        for r in condition.at("references")?.items()?.iter() {
            resolved.insert(cx.g(r, "expression")?.clone(), cx.g(r, "target")?.clone());
        }
        let resolves = |x: &O| resolved.get(x).is_some_and(|target| !target.none());
        // Every top-level equality of two exactly resolved field reads, written
        // by hand or in a mandatory call's body, is a match equality.
        let mut required = Vec::new();
        for e in conjuncts(cx, condition.at("expression")?)? {
            if cx.kind(&e)? == "comparison_expr"
                && cx.g(&e, "operator")?.is("==")
                && resolves(cx.g(&e, "left")?)
                && resolves(cx.g(&e, "right")?)
            {
                required.push(e);
            }
        }
        let proofs = condition.at("mandatory_equalities")?.items()?;
        for proof in proofs.iter() {
            cx.f(proof)?;
        }
        req(column(cx, &proofs, "comparison")? == required)?;
        for proof_ref in proofs.iter() {
            let proof = cx.f(proof_ref)?;
            let comparison = proof.at("comparison")?;
            req(proof.at("condition")? == condition_ref)?;
            let position = proof.at("conjunct_position")?.int()?;
            req(PInt::of(0) <= position && position < PInt::of(conjuncts(cx, condition.at("expression")?)?.len()))?;
            let all_conjuncts = conjuncts(cx, condition.at("expression")?)?;
            req(all_conjuncts.get(usize::try_from(position.index().ok_or(EXC)?).map_err(|_| EXC)?).ok_or(EXC)?
                == comparison)?;
            req(proof.at("left")? == resolved.get(cx.g(comparison, "left")?).ok_or(EXC)? && {
                proof.at("right")? == resolved.get(cx.g(comparison, "right")?).ok_or(EXC)?
            })?;
            let mut expected = Vec::new();
            for c in calls.items()?.iter() {
                if cx.g(c, "mandatory_equalities")?.contains(comparison)? {
                    expected.push(c.clone());
                }
            }
            req(*proof.at("calls")? == O::tup(expected))?;
        }
        let inputs = condition.at("match_inputs")?.items()?;
        req(all(&inputs, |pair| Ok(pair.size()? == 2))?)?;
        let binding_positions = inputs
            .iter()
            .map(|pair| cx.g(cx.g(&pair.pair()?.0, "identity")?, "binding_position")?.int())
            .collect::<P<Vec<_>>>()?;
        let mut unique: Vec<PInt> = binding_positions.iter().cloned().collect::<HashSet<_>>().into_iter().collect();
        unique.sort();
        req(binding_positions == unique)?;
        let mut expected_matches: Vec<(O, O, O)> = Vec::new();
        let target = used.at("target_binding")?;
        for pair in inputs.iter() {
            let (binding, properties_ref) = pair.pair()?;
            req(*cx.g(&binding, "owner")? == *used.at("owner")?)?;
            let properties = cx.f(&properties_ref)?;
            let pairs = equality_pairs(cx, condition.at("mandatory_equalities")?, &binding, target)?;
            let matched = matched_fields(cx, &pairs)?;
            for key in properties.at("keys")?.items()?.iter() {
                // A key matches only where an `on` equality reads the input, as
                // `key_matches`.
                if !matched.is_empty() && determined(cx, cx.g(key, "determinants")?, &matched)? {
                    expected_matches.push((binding.clone(), properties_ref.clone(), key.clone()));
                }
            }
        }
        let key_matches = condition.at("key_matches")?.items()?;
        let actual = key_matches
            .iter()
            .map(|m| Ok((cx.g(m, "binding")?.clone(), cx.g(m, "properties")?.clone(), cx.g(m, "key")?.clone())))
            .collect::<P<Vec<_>>>()?;
        req(actual == expected_matches)?;
        for match_ref in key_matches.iter() {
            let found = cx.f(match_ref)?;
            req(found.at("condition")? == condition_ref
                && found.at("minimum")?.is("zero_allowed")
                && found.at("maximum")?.is("at_most_one"))?;
            let (properties, key) = (cx.f(found.at("properties")?)?, cx.f(found.at("key")?)?);
            req(properties.at("keys")?.contains(found.at("key")?)? && key.at("output")? == properties.at("output")?)?;
            let target = used.at("target_binding")?;
            let pairs = equality_pairs(cx, condition.at("mandatory_equalities")?, found.at("binding")?, target)?;
            req(*found.at("equalities")? == O::tup(pairs.iter().map(|(p, _)| p.clone()).collect()))?;
            let matched = matched_fields(cx, &pairs)?;
            req(determined(cx, key.at("determinants")?, &matched)?)?;
        }
    }
    for kind in ["project_predicate_joined_namespace_expression", "project_predicate_no_join_scalar_expression"] {
        for r in cx.k(kind) {
            let value = cx.f(r)?;
            let predicate = cx.f(value.at("predicate_expression")?)?;
            req(predicate.at("calls")?.truthy()
                && value.at("expression")? == predicate.at("authored")?
                && value.at("normalized_expression")? == predicate.at("expression")?)?;
        }
    }
    for r in cx.k("project_predicate_aggregate_expression_analysis") {
        let value = cx.f(r)?;
        let predicate = cx.f(value.at("predicate_expression")?)?;
        req(!predicate.at("parent")?.none() && predicate.at("calls")?.truthy())?;
        req(value.at("effective_argument")? == predicate.at("expression")?
            && predicate.at("context")? == value.at("item")?)?;
    }
    for r in cx.k("project_predicate_no_join_replay") {
        let value = cx.f(r)?;
        let expressions = value.at("predicate_expressions")?.items()?;
        req(any(&expressions, |p| Ok(cx.g(p, "calls")?.truthy()))?)?;
        req(all(&expressions, |p| Ok(cx.g(p, "owner")? == value.at("owner")?))?)?;
    }
    for r in cx.k("project_single_match_proof") {
        let value = cx.f(r)?;
        if !value.at("kind")?.is("matched_key") {
            continue;
        }
        let roots = value.at("roots")?;
        req(roots.size()? >= 4
            && ["project_predicate_join_condition", "project_any_join_condition"].contains(&cx.kind(&roots.at(0)?)?)
            && cx.kind(&roots.at(1)?)? == "project_join_condition_key_match")?;
        let (condition, found) = (cx.f(&roots.at(0)?)?, cx.f(&roots.at(1)?)?);
        req(*found.at("condition")? == roots.at(0)?
            && condition.at("key_matches")?.contains(&roots.at(1)?)?
            && *found.at("key")? == roots.at(2)?
            && *found.at("equalities")? == roots.slice(Some(3), None)?)?;
        req(found.at("binding")? == cx.g(condition.at("use")?, "target_binding")?)?;
    }
    Ok(provenance)
}

/// `syntax_nodes(root)` of `_scalar_any_claims`.
fn scalar_syntax_nodes(cx: &Cx<'_>, root: &O) -> P<Vec<O>> {
    let (mut pending, mut seen, mut result) = (vec![root.clone()], HashSet::new(), Vec::new());
    while let Some(node) = pending.pop() {
        if !matches!(node, O::Ref(_)) || seen.contains(&node) {
            continue;
        }
        seen.insert(node.clone());
        let kind = base(cx.kind(&node)?);
        if !(kind.ends_with("_expr") || kind == "type_expr" || kind == "type_argument") {
            continue;
        }
        for (name, child) in cx.f(&node)?.items().iter().rev() {
            if !["span", "binding_span", "relation_span"].contains(name) {
                pending.extend(spread(child).into_iter().rev());
            }
        }
        result.push(node);
    }
    Ok(result)
}

/// The most nodes one predicate walk of `_scalar_any_claims` visits before
/// it is taken for a cycle.
// shortcut: the walk keeps no visited set, so on a cyclic document CPython
// grows its stack until MemoryError (RESOURCE_LIMIT) after an unbounded
// wait; a fixed bound answers the same status at once. Revisit if a real
// predicate tree ever needs more nodes than a document can hold records.
const WALK_LIMIT: usize = 8 * 131_072;

/// `_scalar_any_claims`: actual ANY operations, lexical references and
/// complete origin facts.
#[allow(clippy::too_many_lines)]
pub(super) fn scalar_any_claims(cx: &Cx<'_>) -> P<(Routes, Generated)> {
    let plans = cx.k("project_sql_plan_with_scalar_any");
    if plans.is_empty() {
        req(cx.k("project_sql_any").is_empty() && cx.k("any_value_info").is_empty())?;
        return Ok((Routes::new(), Generated::new()));
    }
    req(plans.len() == 1)?;
    let plan = cx.f(&plans[0])?;
    let traces = plan.at("scalar_existence_generators")?;
    let trace_items = traces.items()?;
    req(trace_items.iter().collect::<HashSet<_>>().len() == traces.size()?
        && trace_items.iter().collect::<HashSet<_>>() == cx.k("any_value_info").iter().collect::<HashSet<_>>())?;
    let plan_expressions = plan.at("expressions")?.items()?;
    let mut operations = Vec::new();
    for r in plan_expressions.iter() {
        if cx.kind(r)? == "project_sql_any" {
            operations.push(r.clone());
        }
    }
    let mut references = Vec::new();
    for r in plan_expressions.iter() {
        if cx.kind(r)? == "project_sql_any_reference" {
            references.push(r.clone());
        }
    }
    req(operations.iter().collect::<HashSet<_>>() == cx.k("project_sql_any").iter().collect::<HashSet<_>>())?;
    req(references.iter().collect::<HashSet<_>>() == cx.k("project_sql_any_reference").iter().collect::<HashSet<_>>())?;
    let by_ref = |items: &[O]| -> P<IndexMap<O, O>> {
        let mut out = IndexMap::new();
        for r in items {
            out.insert(cx.g(r, "ref")?.clone(), r.clone());
        }
        Ok(out)
    };
    let uses = by_ref(&plan.at("expression_block_uses")?.items()?)?;
    let expressions = by_ref(&plan_expressions)?;
    let mut port_refs = plan.at("stage_ports")?.items()?.into_owned();
    port_refs.extend(plan.at("join_ports")?.items()?.iter().cloned());
    let ports = by_ref(&port_refs)?;
    let definitions = by_ref(&cx.g(plan.at("bindings")?, "definitions")?.items()?)?;
    let lookup = |map: &IndexMap<O, O>, key: &O| map.get(key).cloned().ok_or(EXC);
    let mut value_by_expression: IndexMap<O, O> = IndexMap::new();
    let mut trace_operations: IndexMap<O, Vec<O>> = IndexMap::new();

    for operation in &operations {
        let value = cx.f(operation)?;
        let evidence = cx.f(value.at("evidence")?)?;
        let input_value = cx.f(evidence.at("input")?)?;
        let binding = cx.f(input_value.at("binding")?)?;
        let trace_ref = binding.at("origin")?;
        req(traces.contains(trace_ref)? && !evidence.at("diagnostics")?.truthy())?;
        let trace = cx.f(trace_ref)?;
        let resolution = cx.f(binding.at("resolution")?)?;
        let read = cx.f(resolution.at("read")?)?;
        let use_ref = lookup(&uses, value.at("use")?)?;
        let used = cx.f(&use_ref)?;
        let edge = cx.f(used.at("edge")?)?;
        let core_use = cx.f(edge.at("use")?)?;
        let site = cx.f(value.at("site")?)?;
        req(read.at("expression")? == trace.at("expression")? && {
            let (a, b) = (read.at("owner")?, binding.at("owner")?);
            a == b && b == site.at("owner")?
        })?;
        req(cx.g(binding.at("owner")?, "definition")? == trace.at("owner")?)?;
        req(core_use.at("evidence")? == binding.at("resolution")? && core_use.at("consumer")? == site.at("owner")?)?;
        req(cx.g(cx.g(&lookup(&definitions, used.at("consumer")?)?, "entry")?, "owner")? == site.at("owner")?)?;
        req(!resolution.at("target_symbol")?.none()
            && cx.g(resolution.at("target_symbol")?, "target_occurrence")? == core_use.at("target")?)?;
        req(value.at("expression")? == evidence.at("expression")?
            && value.at("value_type")? == evidence.at("value_type")?)?;
        let value_type = cx.f(value.at("value_type")?)?;
        let resolved = cx.f(value_type.at("resolved_type")?)?;
        req(value_type.at("kind")?.is("known")
            && value_type.at("nullability")?.is("non_null")
            && resolved.at("kind")?.is("builtin")
            && resolved.at("name")?.is("Bool")
            && resolved.at("definition")?.none())?;
        req(dict(evidence.at("value_types")?)?.get(evidence.at("expression")?).unwrap_or(&O::None)
            == value.at("value_type")?)?;
        req(cx.g(&lookup(&expressions, value.at("predicate")?)?, "expression")?
            == cx.g(evidence.at("expression")?, "predicate")?)?;
        req(!value_by_expression.contains_key(evidence.at("expression")?))?;
        value_by_expression.insert(evidence.at("expression")?.clone(), operation.clone());
        trace_operations.entry(trace_ref.clone()).or_default().push(operation.clone());
        let producer = cx.f(&lookup(&definitions, used.at("producer")?)?)?;
        let output_fields = column(cx, &producer.at("exports")?.items()?, "field")?;
        let mut position = 0;
        req(all(&output_fields, |field| {
            let ok = cx.g(field, "output")? == edge.at("output")?
                && cx.g(field, "field_position")?.int()? == PInt::of(position);
            position += 1;
            Ok(ok)
        })?)?;
        let schema_fields = cx.g(input_value.at("schema")?, "fields")?.items()?;
        let seconds = schema_fields.iter().map(|pair| Ok(pair.pair()?.1)).collect::<P<Vec<_>>>()?;
        req(seconds == column(cx, &output_fields, "evidence")?)?;
        let evidence_fields = evidence.at("fields")?.items()?;
        req(all(&evidence_fields, |field| Ok(cx.g(field, "binding")? == input_value.at("binding")?))?)?;
        let sources = column(cx, &evidence_fields, "source_field")?;
        let schema_fields = cx.g(input_value.at("schema")?, "fields")?.items()?;
        let seconds = schema_fields.iter().map(|pair| Ok(pair.pair()?.1)).collect::<P<Vec<_>>>()?;
        req(sources == seconds)?;
    }
    req(trace_operations.keys().collect::<HashSet<_>>() == trace_items.iter().collect::<HashSet<_>>())?;
    let evidences = operations.iter().map(|op| cx.g(op, "evidence").cloned()).collect::<P<HashSet<_>>>()?;
    req(evidences == cx.k("project_any_value").iter().cloned().collect::<HashSet<_>>())?;
    let mut expected_refs = Vec::new();
    for operation in &operations {
        let value = cx.f(operation)?;
        let evidence = cx.f(value.at("evidence")?)?;
        let (mut direct_nodes, mut nested) = (Vec::new(), Vec::new());
        let mut pending = vec![cx.g(evidence.at("expression")?, "predicate")?.clone()];
        let mut walked = 0;
        while let Some(node) = pending.pop() {
            walked += 1;
            if walked > WALK_LIMIT {
                return Err(Rej::of(Status::ResourceLimit));
            }
            if cx.kind(&node)? == "any_expr" {
                req(value_by_expression.contains_key(&node))?;
                nested.push(cx.g(value_by_expression.get(&node).ok_or(EXC)?, "evidence")?.clone());
                continue;
            }
            if ["name_expr", "dotted_name_expr"].contains(&cx.kind(&node)?) {
                direct_nodes.push(node.clone());
            }
            for (name, child) in cx.f(&node)?.items().iter().rev() {
                if *name == "span" || *name == "callee" {
                    continue;
                }
                for item in spread(child).into_iter().rev() {
                    if matches!(item, O::Ref(_)) && cx.kind(&item)?.ends_with("_expr") {
                        pending.push(item);
                    }
                }
            }
        }
        req(O::tup(nested) == *evidence.at("nested")?)?;
        req(column(cx, &evidence.at("references")?.items()?, "expression")? == direct_nodes)?;
        expected_refs.extend(evidence.at("references")?.items()?.iter().cloned());
    }
    req(expected_refs.len() == references.len())?;
    let actual_refs = column(cx, &references, "reference")?;
    req({
        let actual: HashSet<&O> = actual_refs.iter().collect();
        actual == expected_refs.iter().collect::<HashSet<_>>() && actual.len() == actual_refs.len()
    })?;
    let mut parent_by_expression: IndexMap<O, O> = IndexMap::new();
    for operation in &operations {
        let evidence = cx.f(cx.g(operation, "evidence")?)?;
        for nested in evidence.at("nested")?.items()?.iter() {
            let expression = cx.g(nested, "expression")?;
            req(!parent_by_expression.contains_key(expression))?;
            parent_by_expression.insert(expression.clone(), evidence.at("expression")?.clone());
        }
    }
    acyclic(&parent_by_expression.iter().map(|(k, v)| (k.clone(), O::tup(vec![v.clone()]))).collect())?;
    for r in &references {
        scalar_reference(
            cx,
            r,
            &ScalarScope {
                plan,
                operations: &operations,
                ports: &ports,
                value_by_expression: &value_by_expression,
                parent_by_expression: &parent_by_expression,
            },
        )?;
    }
    let members =
        cx.k("project_sql_source_site").iter().map(|r| cx.g(r, "occurrence").cloned()).collect::<P<HashSet<_>>>()?;
    let (mut routes, mut generated) = (Routes::new(), Generated::new());
    for trace_ref in trace_items.iter() {
        let trace = cx.f(trace_ref)?;
        req(members.contains(trace.at("authored_expression")?))?;
        for operation in trace_operations.get(trace_ref).ok_or(EXC)? {
            let mut nodes = scalar_syntax_nodes(cx, trace.at("expression")?)?;
            nodes.extend(scalar_syntax_nodes(cx, cx.g(operation, "expression")?)?);
            for node in nodes {
                if members.contains(&node) {
                    continue;
                }
                generated.insert(node.clone(), trace_ref.clone());
                routes.entry(node).or_default().push(route(
                    "existence_value_expansion",
                    trace.at("authored_expression")?,
                    trace_ref,
                ));
            }
        }
    }
    Ok((routes, generated))
}

struct ScalarScope<'a, 'c> {
    plan: &'c super::obj::Rec,
    operations: &'a [O],
    ports: &'a IndexMap<O, O>,
    value_by_expression: &'a IndexMap<O, O>,
    parent_by_expression: &'a IndexMap<O, O>,
}

/// One `project_sql_any_reference`'s lexical scope and target checks.
#[allow(clippy::too_many_lines)]
fn scalar_reference(cx: &Cx<'_>, r: &O, s: &ScalarScope<'_, '_>) -> P<()> {
    let value = cx.f(r)?;
    let checked = cx.f(value.at("reference")?)?;
    req(checked.at("candidates")?.size()? == 1
        && *checked.at("target")? == checked.at("candidates")?.at(0)?
        && checked.at("expression")? == value.at("expression")?)?;
    let mut scopes = Vec::new();
    for op in s.operations {
        if cx.g(cx.g(op, "evidence")?, "references")?.contains(value.at("reference")?)? {
            scopes.push(op.clone());
        }
    }
    req(scopes.len() == 1 && cx.g(&scopes[0], "site")? == value.at("site")?)?;
    let scope_evidence = cx.f(cx.g(&scopes[0], "evidence")?)?;
    req(dict(scope_evidence.at("value_types")?)?.get(value.at("expression")?).unwrap_or(&O::None)
        == value.at("value_type")?)?;
    let mut current = cx.g(&scopes[0], "expression")?.clone();
    let mut lexical = Vec::new();
    while !current.none() {
        lexical.push(s.value_by_expression.get(&current).ok_or(EXC)?.clone());
        current = s.parent_by_expression.get(&current).cloned().unwrap_or(O::None);
    }
    let target_ref = checked.at("target")?;
    let target = cx.f(target_ref)?;
    if cx.kind(target_ref)? == "project_any_field" && cx.kind(target.at("binding")?)? == "project_any_row_binding" {
        let mut matching = Vec::new();
        for op in &lexical {
            if cx.g(cx.g(cx.g(op, "evidence")?, "input")?, "binding")? == target.at("binding")? {
                matching.push(op.clone());
            }
        }
        req(matching.len() == 1 && value.at("use")? == cx.g(&matching[0], "use")? && value.at("port")?.none())?;
        let expression = cx.f(value.at("expression")?)?;
        let binder = cx.g(cx.g(&matching[0], "expression")?, "binding_name")?;
        req(cx.kind(value.at("expression")?)? == "dotted_name_expr"
            && *expression.at("parts")?
                == O::tup(vec![binder.clone(), cx.g(target.at("source_field")?, "name")?.clone()]))?;
        let mut nearest = Vec::new();
        for op in &lexical {
            if cx.g(cx.g(op, "expression")?, "binding_name")? == binder {
                nearest.push(op.clone());
            }
        }
        req(!nearest.is_empty() && nearest[0] == matching[0])?;
        let schema_ref = cx.g(cx.g(cx.g(&matching[0], "evidence")?, "input")?, "schema")?;
        let ordered =
            cx.g(schema_ref, "fields")?.items()?.iter().map(|pair| Ok(pair.pair()?.1)).collect::<P<Vec<_>>>()?;
        let position = value.at("position")?.int()?;
        req(PInt::of(0) <= position && position < PInt::of(ordered.len()) && {
            let at = usize::try_from(position.index().ok_or(EXC)?).map_err(|_| EXC)?;
            ordered[at] == *target.at("source_field")?
        })?;
        return Ok(());
    }
    req(value.at("use")?.none() && value.at("position")?.none() && s.ports.contains_key(value.at("port")?))?;
    let port = cx.f(s.ports.get(value.at("port")?).ok_or(EXC)?)?;
    let key;
    if cx.kind(target_ref)? == "project_any_field" {
        key = target.at("source_field")?;
        let source = cx.f(key)?;
        let binding = cx.f(target.at("binding")?)?;
        let field;
        match cx.kind(key)? {
            "project_join_condition_field" => {
                req(source.at("binding")? == target.at("binding")?)?;
                field = cx.f(cx.g(source.at("input_field")?, "evidence")?)?;
            }
            "project_scalar_environment_field" => {
                req(cx.kind(target.at("binding")?)? == "project_relation_binding_occurrence")?;
                field = cx.f(source.at("evidence")?)?;
                let joined = cx.f(source.at("source_field")?)?;
                req(joined.has("introduction_use"))?;
                let introduction = joined.at("introduction_use")?;
                let mut inputs = Vec::new();
                for item in s.plan.at("join_inputs")?.items()?.iter() {
                    let item_source = cx.g(item, "source")?;
                    if cx.g(item_source, "source")? == introduction || cx.g(item_source, "use")? == introduction {
                        inputs.push(item.clone());
                    }
                }
                req(inputs.len() == 1)?;
                let mut introductions = Vec::new();
                for item in s.plan.at("joins")?.items()?.iter() {
                    if cx.g(item, "ref")? == cx.g(&inputs[0], "join")? {
                        introductions.push(item.clone());
                    }
                }
                req(introductions.len() == 1)?;
                let use_ref = cx.g(cx.g(cx.g(&introductions[0], "source")?, "condition")?, "use")?;
                let introduced = cx.f(use_ref)?;
                req(binding.at("owner")? == introduced.at("owner")?)?;
                if cx.g(&inputs[0], "ordinal")?.int()? == PInt::of(1) {
                    req(target.at("binding")? == introduced.at("target_binding")?)?;
                } else {
                    req(*cx.g(&introductions[0], "position")? == O::int_of(0)
                        && cx.g(binding.at("identity")?, "binding_position")?.int()? == PInt::of(0))?;
                }
            }
            kind => {
                req(kind == "project_row_field"
                    && cx.kind(target.at("binding")?)? == "project_resolved_module_relation_reference")?;
                field = source;
                let consumer = cx.g(&scopes[0], "site")?;
                let owner = cx.g(consumer, "owner")?;
                req(cx.g(binding.at("reference")?, "owner")? == owner)?;
                let mut inputs = Vec::new();
                for item in s.plan.at("input_uses")?.items()?.iter() {
                    if cx.g(item, "binding")? == binding.at("target_symbol")?
                        && cx.g(cx.g(item, "dependency")?, "evidence")? == target.at("binding")?
                    {
                        inputs.push(item.clone());
                    }
                }
                req(inputs.len() == 1
                    && any(&cx.g(&inputs[0], "ports")?.items()?, |item| {
                        Ok(cx.g(cx.g(item, "field")?, "evidence")? == key)
                    })?)?;
            }
        }
        let binder = if cx.kind(target.at("binding")?)? == "project_relation_binding_occurrence" {
            binding.at("name")?.clone()
        } else {
            let clause = cx.f(cx.g(binding.at("reference")?, "from_clause")?)?;
            let fallback = cx.g(cx.g(binding.at("reference")?, "from_clause")?, "source_name")?;
            if clause.has("binding_name") { clause.get("binding_name") } else { fallback }.clone()
        };
        let expression = cx.f(value.at("expression")?)?;
        if cx.kind(value.at("expression")?)? == "dotted_name_expr" {
            req(*expression.at("parts")? == O::tup(vec![binder.clone(), field.at("name")?.clone()]))?;
        } else {
            req(expression.at("name")? == field.at("name")?)?;
        }
        req(all(&lexical, |op| Ok(*cx.g(cx.g(op, "expression")?, "binding_name")? != binder))?)?;
    } else {
        let authority = cx.f(target.at("authority")?)?;
        key = if authority.has("occurrence") { authority.at("occurrence")? } else { target.at("binding")? };
        let expression = cx.f(value.at("expression")?)?;
        req(cx.kind(value.at("expression")?)? == "name_expr"
            && expression.at("name")? == cx.g(target.at("binding")?, "name")?)?;
        req(target.at("value_type")? == value.at("value_type")?
            && all(&lexical, |op| Ok(cx.g(cx.g(op, "expression")?, "binding_name")? != expression.at("name")?))?)?;
    }
    let fallback = port.get("join");
    let block = if port.has("block") { port.get("block") } else { fallback };
    req(port.at("key")? == key && block == cx.g(value.at("site")?, "block")?)
}
