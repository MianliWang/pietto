//! `_relationships`, second half: limits, windows, aggregations, joins,
//! single-match proofs, source locations and the source map, the target
//! assessment and the final reachability walk.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use indexmap::IndexMap;

use super::Status;
use super::obj::{Cx, EXC, O, P, PInt, Rec, Rej, base, dict, exc, req};
use super::relationships::{Route, Shared, all, any, column, group, pr, value_field};
use crate::_project::project_sql_plan_portable_schema::{Data, Tag, Value};

/// `data == other` for a `str`, `bool` or `None` payload.
fn data_is(data: &Data, other: &O) -> bool {
    match (data, other) {
        (Data::Text(a), O::Str(b)) => a == b,
        (Data::Bool(a), _) => O::Bool(*a) == *other,
        (Data::None, O::None) => true,
        _ => false,
    }
}

const SOURCE_SYNTAX: &[&str] = &[
    "expression",
    "let_value",
    "filter",
    "projection",
    "group_key",
    "aggregate",
    "aggregate_projection",
    "window",
    "window_use",
    "window_argument",
    "window_projection",
    "relationship_match",
    "distinct",
    "relation_order",
    "order_item",
    "order_expression",
    "result_limit",
];

const CONTAINERS: &[&str] = &[
    "source_def",
    "query_def",
    "table_def",
    "set_relation_def",
    "shape_def",
    "type_def",
    "enum_def",
    "ConstraintDef",
    "DeriveDef",
    "field_def",
    "named_window_declaration",
    "import_statement",
    "export_statement",
    "relationship_metadata",
    "relationship_template",
    "function_def",
    "any_expr",
];

const EXPANDED: &[&str] = &[
    "relationship_predicate_call",
    "relationship_predicate_body",
    "relationship_predicate_argument",
    "normalized_expression",
    "existence_generator_expansion",
    "existence_value_expansion",
    "relationship_predicate_generated_call",
    "relationship_predicate_generated_argument",
];

const UNRESOLVED_ISSUES: &[&str] =
    &["explicit_target_profile_missing", "profile_target_family_or_release_mismatch", "profile_composition_blocked"];

const OUTCOME_ORDER: &[&str] = &[
    "satisfied_exact_subproposition",
    "exact_negative",
    "complete_provider_domain_absent",
    "incomplete_lookup_unknown",
    "conflicting_facts",
    "unmapped_proposition",
    "inapplicable_declared_evidence",
    "explicit_input_unresolved",
    "not_assessed",
];

fn ints(cx: &Cx<'_>, refs: &[O], name: &str) -> P<Vec<PInt>> {
    refs.iter().map(|r| cx.g(r, name)?.int()).collect()
}

/// Whether one of the several grouping `sets` over `keys` keys has none: each of them comes once, with
/// places of keys in rising order, and each key is in one.
fn grouping_sets(sets: &O, keys: usize) -> P<bool> {
    let mut seen: Vec<Vec<PInt>> = Vec::new();
    for set in sets.items()?.iter() {
        let places = set.items()?.iter().map(O::int).collect::<P<Vec<_>>>()?;
        req(places.windows(2).all(|pair| pair[0] < pair[1]) && !seen.contains(&places))?;
        seen.push(places);
    }
    let held = |place: usize| seen.iter().any(|set| set.contains(&PInt::of(place)));
    let known = |place: &PInt| PInt::of(0) <= *place && *place < PInt::of(keys);
    req(seen.len() > 1 && (0..keys).all(held) && seen.iter().flatten().all(known))?;
    Ok(seen.iter().any(Vec::is_empty))
}

#[allow(clippy::too_many_lines)]
pub(super) fn rest(cx: &Cx<'_>, s: &Shared<'_>) -> P<()> {
    let (p, primary) = (s.p, &s.primary);
    for r in p.at("result_limits")?.items()?.iter() {
        let limit = cx.f(r)?;
        req({
            let value = limit.at("value")?.int()?;
            PInt::of(0) <= value && value <= limit.at("maximum")?.int()?
        } && limit.at("value")? == limit.at("row_count_upper_bound")?)?;
        let literal = value_field(cx, limit.at("literal")?)?;
        req(literal.tag == Tag::Integer && data_is(&literal.data, limit.at("value")?))?;
    }

    for r in p.at("windows")?.items()?.iter() {
        let window = cx.f(r)?;
        req(primary.contains_key(window.at("result")?))?;
        let policy = cx.f(pr(primary, window.at("policy")?)?)?;
        req(policy.at("window")? == window.at("ref")?)?;
        req(O::tup(column(cx, group(&s.window_use_groups, window.at("ref")?), "ref")?) == *window.at("uses")?)?;
        req(O::tup(column(cx, group(&s.window_argument_groups, window.at("ref")?), "ref")?)
            == *window.at("arguments")?)?;
        for (position, use_ref) in window.at("uses")?.items()?.iter().enumerate() {
            req(cx.g(pr(primary, use_ref)?, "position")?.int()? == PInt::of(position))?;
        }
    }
    req(column(cx, &p.at("window_policies")?.items()?, "window")? == column(cx, &p.at("windows")?.items()?, "ref")?)?;
    for r in p.at("aggregations")?.items()?.iter() {
        let item = cx.f(r)?;
        let authority = cx.f(item.at("authority")?)?;
        req(item.at("mode")? == authority.at("mode")?)?;
        let sets = item.get("sets");
        let set_of_no_key = !sets.none() && grouping_sets(sets, item.at("keys")?.size()?)?;
        req(sets.none() || item.at("mode")?.is("grouped"))?;
        let empty = if item.at("mode")?.is("global") || set_of_no_key { "one_global_row" } else { "no_groups" };
        req(item.at("empty_input")?.is(empty))?;
        req(O::tup(column(cx, group(&s.aggregate_groups, item.at("ref")?), "ref")?) == *item.at("aggregates")?)?;
        req(O::tup(column(cx, group(&s.group_key_groups, item.at("ref")?), "ref")?) == *item.at("keys")?)?;
        let sources = |name: &str| -> P<O> {
            let refs = item.at(name)?.items()?;
            Ok(O::tup(refs.iter().map(|r| cx.g(pr(primary, r)?, "source").cloned()).collect::<P<_>>()?))
        };
        for output in authority.at("outputs")?.items()?.iter() {
            let output = cx.f(output)?;
            for name in ["fact", "aggregate_fact", "composition"] {
                let fact = output.get(name);
                req(fact.none() || cx.g(fact, "grouped")?.truthy() == item.at("mode")?.is("grouped"))?;
            }
        }
        req(sources("keys")? == *authority.at("keys")?)?;
        req(sources("aggregates")? == *authority.at("aggregates")?)?;
        req(O::tup(column(cx, group(&s.risk_groups, item.at("ref")?), "source")?) == *authority.at("risks")?)?;
    }
    for r in cx.k("project_joined_group_protection") {
        let protection = cx.f(r)?;
        let properties = cx.f(protection.at("input_properties")?)?;
        let mut strict = Vec::new();
        for key in properties.at("keys")?.items()?.iter() {
            if cx.g(key, "strength")?.is("strict") {
                strict.push(key.clone());
            }
        }
        req(*protection.at("strict_keys")? == O::tup(strict.clone())
            && protection.at("determinations")?.size()? == strict.len())?;
        let determinations = protection.at("determinations")?.items()?;
        for (key, proof) in strict.iter().zip(determinations.iter()) {
            req(cx.g(proof, "seed")? == protection.at("seed")?)?;
            req(cx.g(cx.g(proof, "requested")?, "classes")? == cx.g(key, "determinants")?)?;
        }
        if strict.len() != determinations.len() {
            return exc();
        }
        if !any(&determinations, |r| Ok(cx.g(r, "status")?.is("proven")))? {
            req(!protection.at("protected_factors")?.truthy())?;
        }
    }

    for r in p.at("joins")?.items()?.iter() {
        join(cx, r, primary)?;
    }
    for r in p.at("single_matches")?.items()?.iter() {
        let found = cx.f(r)?;
        let original = cx.f(found.at("assessment")?)?;
        req(cx.g(found.at("source")?, "assessment")? == found.at("assessment")?)?;
        req(original.at("request")? == found.at("request")?)?;
        req(original.at("diagnostic")? == found.at("diagnostic")?)?;
        req(original.at("downstream_enforcement_required")? == found.at("downstream_enforcement_required")?)?;
        let proved = original.at("state")?.is("proved");
        req(original.at("state")?.is_any(&["proved", "legal_unproved"]))?;
        let (a, b) = (found.at("proofs")?.truthy(), original.at("proofs")?.truthy());
        req(a == b && b == proved)?;
        req(*found.at("downstream_enforcement_required")? == O::Bool(!proved))?;
        let joins = found.at("joins")?.items()?;
        let pairs = joins.iter().map(|j| cx.g(pr(primary, j)?, "inputs").cloned()).collect::<P<Vec<_>>>()?;
        req(*found.at("input_pairs")? == O::tup(pairs))?;
        let proofs = found.at("proofs")?.items()?;
        let sources = proofs.iter().map(|r| cx.g(pr(primary, r)?, "source").cloned()).collect::<P<Vec<_>>>()?;
        req(O::tup(sources) == *cx.g(found.at("source")?, "proofs")?)?;
        for proof in proofs.iter() {
            req(cx.g(pr(primary, proof)?, "obligation")? == found.at("ref")?)?;
            req(cx.g(pr(primary, proof)?, "parent")?.none())?;
        }
    }
    for r in p.at("single_match_proofs")?.items()?.iter() {
        single_match_proof(cx, r, primary)?;
    }

    for kind in ["span", "source_location"] {
        for r in cx.k(kind) {
            let location = cx.f(r)?;
            let one = PInt::of(1);
            req(location.at("line")?.int()? >= one && location.at("column")?.int()? >= one)?;
            let mut ends = true;
            for name in ["end_line", "end_column"] {
                let value = location.at(name)?;
                if !(value.none() || value.int()? >= one) {
                    ends = false;
                    break;
                }
            }
            req(ends)?;
            if kind == "span" {
                req(!location.at("end_line")?.none() && !location.at("end_column")?.none())?;
            }
            if !location.at("end_line")?.none() {
                req(location.at("end_line")?.int()? >= location.at("line")?.int()?)?;
                if !location.at("end_column")?.none() {
                    let end = (location.at("end_line")?.int()?, location.at("end_column")?.int()?);
                    let start = (location.at("line")?.int()?, location.at("column")?.int()?);
                    req(end >= start)?;
                }
            }
        }
    }
    for r in cx.k("project_sql_source_position") {
        let position = cx.f(r)?;
        let coordinates = ["line", "column", "end_line", "end_column"]
            .iter()
            .map(|n| position.at(n).cloned())
            .collect::<P<Vec<_>>>()?;
        if position.at("original")?.none() {
            req(position.at("availability")?.is("unavailable")
                && position.at("path")?.none()
                && coordinates.iter().all(O::none))?;
        } else {
            let partial = coordinates.iter().any(O::none);
            req(position.at("availability")?.is(if partial { "partial" } else { "complete" }))?;
            req(all(&coordinates[..2], |v| Ok(!v.none() && v.int()? >= PInt::of(1)))?)?;
            req(all(&coordinates[2..], |v| Ok(v.none() || v.int()? >= PInt::of(1)))?)?;
        }
    }
    let source_map = s.source_map;
    let entries = source_map.at("entries")?.items()?;
    for entry in entries.iter() {
        let item = cx.f(entry)?;
        let role = cx.g(item.at("original")?, "role")?;
        let syntax = role.is_any(SOURCE_SYNTAX);
        req(item.at("nature")?.is(if syntax { "syntax_correspondence" } else { "generated_structure" }))?;
        req(item.at("generated_reason")? == if syntax { &O::None } else { role })?;
    }
    for site in source_map.at("sites")?.items()?.iter() {
        source_site(cx, site, source_map)?;
    }
    for r in source_map.at("associations")?.items()?.iter() {
        let association = cx.f(r)?;
        req(source_map.at("entries")?.contains(association.at("entry")?)?
            && source_map.at("sites")?.contains(association.at("site")?)?)?;
        let site = cx.f(association.at("site")?)?;
        if association.at("kind")?.is("effective_to_authored_window") {
            let window = cx.f(association.at("evidence")?)?;
            req(site.at("occurrence")? == window.at("authored")?
                && association.at("observed")? == window.at("effective")?)?;
        }
    }
    let composition_source_routes = composition_routes(cx, s)?;
    let mut origin_entries: IndexMap<O, O> = IndexMap::new();
    for r in entries.iter() {
        origin_entries.insert(cx.g(cx.g(r, "original")?, "ref")?.clone(), r.clone());
    }
    let mut grouped: IndexMap<O, Vec<O>> = IndexMap::new();
    for entry in entries.iter() {
        let original = cx.f(cx.g(entry, "original")?)?;
        grouped.entry(original.at("subject")?.clone()).or_default().push(entry.clone());
        let associations = group(&s.source_associations, entry);
        let mut causes = Vec::new();
        for r in associations {
            if cx.g(r, "kind")?.is("authored_cause") {
                causes.push(r.clone());
            }
        }
        let mut expanded = Vec::new();
        for r in associations {
            if cx.g(r, "kind")?.is_any(EXPANDED) {
                expanded.push(r.clone());
            }
        }
        let expected_predicate: &[Route] = s.predicate_sources.get(original.at("cause")?).map_or(&[], Vec::as_slice);
        let mut expected_expanded = expected_predicate.to_vec();
        expected_expanded.extend(
            composition_source_routes.get(original.at("subject")?).map_or(&[][..], Vec::as_slice).iter().cloned(),
        );
        let found = expanded
            .iter()
            .map(|a| {
                Ok((
                    cx.g(a, "kind")?.clone(),
                    cx.g(cx.g(a, "site")?, "occurrence")?.clone(),
                    cx.g(a, "evidence")?.clone(),
                ))
            })
            .collect::<P<Vec<Route>>>()?;
        req(found == expected_expanded)?;
        req(all(&expanded, |a| {
            Ok(cx.g(a, "observed")? == original.at("cause")? && cx.g(a, "path")?.none() && cx.g(a, "hop")?.none())
        })?)?;
        req(causes.is_empty() != expected_predicate.is_empty())?;
        for cause in &causes {
            let (a, b) = (cx.g(cause, "observed")?, original.at("cause")?);
            req(a == b && b == cx.g(cx.g(cause, "site")?, "occurrence")?)?;
            req(cx.g(cause, "evidence")? == original.at("evidence")?)?;
        }
    }
    let subjects = source_map.at("subjects")?.items()?;
    req(column(cx, &subjects, "ref")? == grouped.keys().cloned().collect::<Vec<_>>())?;
    let mut subject_entries: IndexMap<O, O> = IndexMap::new();
    for r in subjects.iter() {
        subject_entries.insert(cx.g(r, "ref")?.clone(), r.clone());
    }
    for r in subjects.iter() {
        let origins = grouped.get(cx.g(r, "ref")?).ok_or(EXC)?;
        req(*cx.g(r, "origins")? == O::tup(origins.clone()))?;
    }
    let mut link_cursor = 0usize;
    for entry in entries.iter() {
        for (ordinal, antecedent) in cx.g(cx.g(entry, "original")?, "antecedents")?.items()?.iter().enumerate() {
            req(link_cursor < source_map.at("links")?.size()?)?;
            let link = cx.f(&source_map.at("links")?.at(isize::try_from(link_cursor).map_err(|_| EXC)?)?)?;
            let origin_endpoint = cx.g(antecedent, "kind")?.is("origin");
            req(link.at("origin")? == entry && link.at("ordinal")?.int()? == PInt::of(ordinal))?;
            req(link.at("kind")?.is(if origin_endpoint { "origin_ref" } else { "subject_ref" }))?;
            let targets = if origin_endpoint { &origin_entries } else { &subject_entries };
            req(link.at("target")? == targets.get(antecedent).ok_or(EXC)?)?;
            link_cursor += 1;
        }
    }
    req(link_cursor == source_map.at("links")?.size()?)?;

    let assessment = cx.g(&s.root, "assessment")?;
    req(cx.k("project_sql_target_assessment").is_empty() == assessment.none())?;
    if !assessment.none() {
        Assessment { cx, cache: HashMap::new() }.check(assessment, s)?;
    }

    // The format has one deterministic traversal order, including legitimate
    // source and result backreferences. Reachability also rejects extra records.
    let records = &cx.doc.records;
    let mut pending: Vec<usize> = vec![0];
    let mut reached: HashSet<usize> = HashSet::from([0]);
    let mut at = 0;
    while at < pending.len() {
        let mut values: Vec<&Value> = records[pending[at]].fields.iter().rev().map(|f| &f.value).collect();
        while let Some(value) = values.pop() {
            match (&value.tag, &value.data) {
                (Tag::Ref, data @ Data::Ref(_)) => {
                    if let O::Ref(target) = cx.reference(data)
                        && reached.insert(target)
                    {
                        pending.push(target);
                    }
                }
                (Tag::Sequence | Tag::Mapping, Data::Items(items)) => values.extend(items.iter().rev()),
                _ => {}
            }
        }
        at += 1;
    }
    req(pending.iter().copied().eq(0..records.len()))
}

fn join(cx: &Cx<'_>, r: &O, primary: &IndexMap<O, O>) -> P<()> {
    let join = cx.f(r)?;
    let kind = join.at("kind")?;
    let rows = [
        ("inner", "matched_pairs"),
        ("left", "left_preserved"),
        ("cross", "cartesian_pairs"),
        ("right", "right_preserved"),
        ("full", "both_preserved"),
        ("semi", "left_exists"),
        ("anti", "left_not_exists"),
    ]
    .iter()
    .find(|(name, _)| kind.is(name))
    .map(|(_, rows)| *rows)
    .ok_or(EXC)?;
    req(join.at("rows")?.is(rows))?;
    req(join.at("inputs")?.size()? == 2)?;
    let inputs = join.at("inputs")?.items()?.iter().map(|x| pr(primary, x).cloned()).collect::<P<Vec<_>>>()?;
    let ordinals = ints(cx, &inputs, "ordinal")?;
    req(ordinals == [PInt::of(0), PInt::of(1)])?;
    req(all(&inputs, |x| Ok(cx.g(x, "join")? == join.at("ref")?))?)?;
    for input in &inputs {
        let item = cx.f(input)?;
        req(item.at("producer")?.none() != item.at("predecessor")?.none())?;
        let sources = if item.at("producer")?.none() {
            req(item.at("binding_use")?.none())?;
            req(cx.g(item.at("predecessor")?, "kind")?.is("join"))?;
            cx.g(pr(primary, item.at("predecessor")?)?, "outputs")?.clone()
        } else {
            if !item.at("binding_use")?.none() {
                req(cx.g(pr(primary, item.at("binding_use")?)?, "producer")? == item.at("producer")?)?;
            }
            O::tup(column(cx, &cx.g(pr(primary, item.at("producer")?)?, "exports")?.items()?, "ref")?)
        };
        let ports = item.at("ports")?.items()?;
        let port_sources = ports.iter().map(|x| cx.g(pr(primary, x)?, "source").cloned()).collect::<P<Vec<_>>>()?;
        req(O::tup(port_sources) == sources)?;
        for port in ports.iter() {
            let member = cx.f(pr(primary, port)?)?;
            req(member.at("kind")?.is("match") && member.at("input")? == item.at("ref")?)?;
            let field = cx.f(member.at("field")?)?;
            let expected_nulling =
                if field.has("nulling_joins") { field.get("nulling_joins").clone() } else { O::tup(Vec::new()) };
            req(*member.at("nulling")? == expected_nulling)?;
        }
    }
    let left_width = cx.g(&inputs[0], "ports")?.size()?;
    let expected_width = if join.at("kind")?.is_any(&["semi", "anti"]) {
        left_width
    } else {
        left_width + cx.g(&inputs[1], "ports")?.size()?
    };
    req(join.at("outputs")?.size()? == expected_width)?;
    let original = cx.f(cx.g(join.at("source")?, "source")?)?;
    req(original.at("kind")? == join.at("kind")?)?;
    let node = cx.g(cx.g(join.at("source")?, "node")?, "ref")?;
    for (position, output) in join.at("outputs")?.items()?.iter().enumerate() {
        let port = cx.f(pr(primary, output)?)?;
        req(port.at("block")? == join.at("ref")? && port.at("kind")?.is("output"))?;
        req(port.at("position")?.int()? == PInt::of(position))?;
        let kind = join.at("kind")?;
        let null_extended = kind.is("full")
            || (kind.is("left") && position >= left_width)
            || (kind.is("right") && position < left_width);
        req(port.at("nulling")?.contains(node)? == null_extended)?;
    }
    Ok(())
}

fn single_match_proof(cx: &Cx<'_>, r: &O, primary: &IndexMap<O, O>) -> P<()> {
    let proof = cx.f(r)?;
    let image = cx.f(proof.at("source")?)?;
    req(proof.at("joins")?.size()? == image.at("boundaries")?.size()?)?;
    let (joins, boundaries) = (proof.at("joins")?.items()?, image.at("boundaries")?.items()?);
    for (join, boundary) in joins.iter().zip(boundaries.iter()) {
        let source = cx.g(pr(primary, join)?, "source")?;
        let mapped = if cx.kind(boundary)? == "project_ir_composed_join" { source } else { cx.g(source, "source")? };
        req(mapped == boundary)?;
    }
    if joins.len() != boundaries.len() {
        return exc();
    }
    let producers = proof.at("producers")?.items()?;
    let entries = producers.iter().map(|x| cx.g(pr(primary, x)?, "entry").cloned()).collect::<P<Vec<_>>>()?;
    req(O::tup(entries) == *image.at("producers")?)?;
    let kind = cx.g(image.at("source")?, "kind")?;
    let roots = cx.g(image.at("source")?, "roots")?;
    let mut premise_nodes = Vec::new();
    for producer in image.at("producers")?.items()?.iter() {
        let entry = cx.f(producer)?;
        match cx.kind(producer)? {
            "project_ir_completed_query_block_output" => {
                for op in entry.at("operators")?.items()?.iter() {
                    if roots.contains(cx.g(op, "evidence")?)? {
                        premise_nodes.push(cx.g(op, "node")?.clone());
                    }
                }
            }
            "project_ir_reused_effective_output" => {
                for op in entry.at("operators")?.items()?.iter() {
                    if roots.contains(op)? {
                        premise_nodes.push(cx.g(op, "node")?.clone());
                    }
                }
            }
            "project_ir_rebound_existing_output" => {
                req(entry.at("operators")?.size()? == entry.at("original_operators")?.size()?)?;
                let (old, new) = (entry.at("original_operators")?.items()?, entry.at("operators")?.items()?);
                for (old, new) in old.iter().zip(new.iter()) {
                    if roots.contains(old)? {
                        premise_nodes.push(cx.g(new, "node")?.clone());
                    }
                }
            }
            _ => {}
        }
    }
    req(O::tup(premise_nodes) == *image.at("premise_nodes")?)?;
    if kind.is_any(&["right_limit", "right_global"]) {
        req(image.at("premise_nodes")?.truthy() && proof.at("producers")?.truthy() && !proof.at("children")?.truthy())?;
    }
    let children = proof.at("children")?.items()?;
    if kind.is("whole_path") {
        req(proof.at("children")?.truthy())?;
        let mut covered: HashSet<O> = HashSet::new();
        for child in children.iter() {
            covered.extend(cx.g(pr(primary, child)?, "joins")?.items()?.iter().cloned());
        }
        req(joins.iter().cloned().collect::<HashSet<_>>() == covered)?;
    }
    for child in children.iter() {
        req(cx.g(pr(primary, child)?, "parent")? == proof.at("ref")?)?;
        req(cx.g(pr(primary, child)?, "obligation")? == proof.at("obligation")?)?;
    }
    let sources = children.iter().map(|x| cx.g(pr(primary, x)?, "source").cloned()).collect::<P<Vec<_>>>()?;
    req(O::tup(sources) == *image.at("children")?)
}

fn source_site(cx: &Cx<'_>, site: &O, source_map: &Rec) -> P<()> {
    let item = cx.f(site)?;
    req(source_map.at("sources")?.contains(item.at("source")?)?)?;
    let location = cx.f(item.at("location")?)?;
    req(location.at("original")? == cx.g(item.at("occurrence")?, "span")?)?;
    req(location.at("path")? == cx.g(cx.g(item.at("source")?, "module")?, "path")?)?;
    req(CONTAINERS.contains(&base(cx.kind(item.at("container")?)?)))?;
    let container = cx.f(cx.g(item.at("container")?, "span")?)?;
    req(container.at("path")? == location.at("path")?)?;
    let pair = |record: &Rec, a: &str, b: &str| -> P<(PInt, PInt)> { Ok((record.at(a)?.int()?, record.at(b)?.int()?)) };
    req(pair(container, "line", "column")? <= pair(location, "line", "column")?)?;
    req(pair(location, "end_line", "end_column")? <= pair(container, "end_line", "end_column")?)?;
    if !item.at("declaration")?.none() {
        req(cx.g(item.at("declaration")?, "module_position")?
            == cx.g(cx.g(item.at("source")?, "module")?, "position")?)?;
    }
    if location.at("availability")?.is("complete") {
        let mut complete = true;
        for k in ["line", "column", "end_line", "end_column"] {
            let value = location.at(k)?;
            if !(!value.none() && value.int()? >= PInt::of(1)) {
                complete = false;
                break;
            }
        }
        req(complete)?;
        req(pair(location, "line", "column")? <= pair(location, "end_line", "end_column")?)?;
    }
    if !location.at("original")?.none() {
        let mut same = true;
        for k in ["path", "line", "column", "end_line", "end_column"] {
            if location.at(k)? != cx.g(location.at("original")?, k)? {
                same = false;
                break;
            }
        }
        req(same)?;
    }
    Ok(())
}

/// `composition_source_routes`, inherited down literal sites, slots, fixed
/// values and bind uses.
fn composition_routes(cx: &Cx<'_>, s: &Shared<'_>) -> P<IndexMap<O, Vec<Route>>> {
    let p = s.p;
    let mut routes: IndexMap<O, Vec<Route>> = IndexMap::new();
    for expression_ref in p.at("expressions")?.items()?.iter() {
        let expression = cx.f(expression_ref)?;
        let current_site = cx.f(expression.at("site")?)?;
        if cx.kind(expression.at("site")?)? != "project_sql_aggregate_site"
            || !current_site.at("role")?.is("satisfying")
        {
            continue;
        }
        for reference in current_site.at("references")?.items()?.iter() {
            let evidence = cx.f(reference)?;
            let mut fact = evidence.get("aggregate_result_fact");
            let mut authored = evidence.get("source_occurrence");
            if cx.kind(reference)? == "project_joined_satisfying_output_reference" {
                let output = cx.f(evidence.at("output")?)?;
                fact = output.get("composition");
                authored = evidence.at("expression")?;
            }
            let Some(nodes) = s.composition_nodes.get(fact) else { continue };
            if !nodes.contains(expression.at("expression")?) {
                continue;
            }
            req(!authored.none())?;
            routes.entry(expression.at("ref")?.clone()).or_default().push((
                O::s("normalized_expression"),
                authored.clone(),
                reference.clone(),
            ));
        }
    }
    let mut inherit = |collection: &O, source: &dyn Fn(&Rec) -> P<O>| -> P<()> {
        for r in collection.items()?.iter() {
            let data = cx.f(r)?;
            let inherited = routes.get(&source(data)?).cloned().unwrap_or_default();
            if !inherited.is_empty() {
                routes.insert(data.at("ref")?.clone(), inherited);
            }
        }
        Ok(())
    };
    inherit(p.at("literal_sites")?, &|d| Ok(cx.g(d.at("position")?, "expression")?.clone()))?;
    inherit(p.at("literal_slots")?, &|d| Ok(cx.g(d.at("site")?, "ref")?.clone()))?;
    inherit(s.envelope.at("values")?, &|d| Ok(cx.g(d.at("slot")?, "ref")?.clone()))?;
    inherit(p.at("bind_uses")?, &|d| Ok(d.at("expression")?.clone()))?;
    Ok(routes)
}

/// A capability record as `cap_cache` holds it: its kind and named values.
type CapRecord = Rc<(String, Vec<(Vec<u8>, Cap)>)>;

/// A capability value as `cap_value` reads it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Cap {
    Record(CapRecord),
    Items(Tag, Vec<Cap>),
    Leaf(Tag, Data),
}

/// Python frames below the first `cap_value` of the deepest caller
/// (`raw_lookup` under `parse_project_sql_plan_document`).
// shortcut: CPython's recursion limit counts the caller's frames too, so the
// exact depth at which a capability chain raises RecursionError depends on
// who called the evaluator; this fixes the parse path's ten frames. Only a
// crafted chain of about 495 capability records reaches it.
const CALLER_FRAMES: usize = 10;
const RECURSION_LIMIT: usize = 1000;

struct Assessment<'a, 'd> {
    cx: &'a Cx<'d>,
    cache: HashMap<usize, CapRecord>,
}

impl Assessment<'_, '_> {
    fn cap_value(&mut self, value: &Value, frames: usize) -> P<Cap> {
        if frames > RECURSION_LIMIT {
            return Err(Rej::of(Status::ResourceLimit));
        }
        match (&value.tag, &value.data) {
            (Tag::Ref, data) => {
                let target = self.cx.reference(data);
                self.cap_ref(&target, frames)
            }
            (Tag::Sequence | Tag::Mapping, Data::Items(items)) => {
                let caps = items.iter().map(|item| self.cap_value(item, frames + 2)).collect::<P<Vec<_>>>()?;
                Ok(Cap::Items(value.tag, caps))
            }
            (tag, data) => Ok(Cap::Leaf(*tag, data.clone())),
        }
    }

    fn cap_ref(&mut self, target: &O, frames: usize) -> P<Cap> {
        let kind = self.cx.kind(target)?;
        req(["capability_key", "capability_fact", "capability_evidence", "capability_disposition"].contains(&kind))?;
        let O::Ref(position) = target else { return exc() };
        if let Some(found) = self.cache.get(position) {
            return Ok(Cap::Record(found.clone()));
        }
        let record = self.cx.record(target)?;
        let mut fields = Vec::with_capacity(record.fields.len());
        for field in &record.fields {
            fields.push((field.name.as_surrogatepass_bytes().to_vec(), self.cap_value(&field.value, frames + 2)?));
        }
        let entry = Rc::new((kind.to_owned(), fields));
        self.cache.insert(*position, entry.clone());
        Ok(Cap::Record(entry))
    }

    /// `cap_record(ref)`, called `frames` Python frames deep.
    fn cap_record(&mut self, target: &O, frames: usize) -> P<Cap> {
        self.cap_ref(target, frames + 1)
    }

    #[allow(clippy::fn_params_excessive_bools)]
    fn raw_lookup(&mut self, r: &O, key: &O, facts: &[O], complete: bool, reason: &O) -> P<()> {
        let cx = self.cx;
        let mut matches: IndexMap<Cap, O> = IndexMap::new();
        for fact in facts {
            if self.cap_record(cx.g(fact, "key")?, CALLER_FRAMES)? == self.cap_record(key, CALLER_FRAMES)? {
                let cap = self.cap_record(fact, CALLER_FRAMES)?;
                matches.entry(cap).or_insert_with(|| fact.clone());
            }
        }
        let matching: Vec<O> = matches.into_values().collect();
        let (kind, result) = (cx.kind(r)?, cx.f(r)?);
        if matching.len() == 1 {
            req(kind == "found" && *result.at("fact")? == matching[0])
        } else if !matching.is_empty() {
            req(kind == "conflict"
                && *result.at("evidence")? == O::tup(matching)
                && result.at("reason")?.is("conflicting_evidence"))
        } else if complete {
            req(kind == "absent"
                && self.cap_record(result.at("key")?, CALLER_FRAMES)? == self.cap_record(key, CALLER_FRAMES)?
                && result.at("reason")?.is("no_catalog_entry"))
        } else {
            req(kind == "unknown"
                && *result.at("reason")? == if reason.none() { O::s("not_evidenced") } else { reason.clone() })
        }
    }

    #[allow(clippy::too_many_lines)]
    fn check(&mut self, assessment: &O, s: &Shared<'_>) -> P<()> {
        let cx = self.cx;
        let p = s.p;
        let a = cx.f(assessment)?;
        let assessed_report = cx.f(a.at("report")?)?;
        req(assessed_report.at("plan")? == cx.g(&s.root, "plan")?)?;
        let (request, summary) = (cx.f(a.at("request")?)?, cx.f(a.at("summary")?)?);
        let demands = a.at("demands")?.items()?;
        req(O::tup(column(cx, &demands, "entry")?) == *assessed_report.at("entries")?)?;
        req(O::tup(column(cx, &assessed_report.at("entries")?.items()?, "demand")?) == *p.at("demands")?)?;
        let mut aspects = Vec::new();
        for d in demands.iter() {
            aspects.extend(cx.g(d, "aspects")?.items()?.iter().cloned());
        }
        req(O::tup(aspects) == *a.at("aspects")?)?;
        let mut residuals = Vec::new();

        let composition = request.at("composition")?;
        let occurrences = if !composition.none() && cx.kind(composition)? == "capability_profile_composition_success" {
            cx.g(composition, "effective_occurrences")?.clone()
        } else {
            O::tup(Vec::new())
        };
        if !composition.none() {
            let composed = cx.f(composition)?;
            req(composed.at("base")? == request.at("base")? && composed.at("overlays")? == request.at("overlays")?)?;
            if cx.kind(composition)? == "capability_profile_composition_success" {
                let profiles = composed.at("dependency_order")?;
                req(profiles.size()? == request.at("overlays")?.size()? + 1 && {
                    let mut expected: HashSet<O> = HashSet::from([request.at("base")?.clone()]);
                    expected.extend(request.at("overlays")?.items()?.iter().cloned());
                    profiles.items()?.iter().cloned().collect::<HashSet<_>>() == expected
                })?;
                let mut expected = Vec::new();
                for profile in profiles.items()?.iter() {
                    for occurrence in cx.g(profile, "capability_occurrences")?.items()?.iter() {
                        expected.push((profile.clone(), occurrence.clone()));
                    }
                }
                let actual = occurrences
                    .items()?
                    .iter()
                    .map(|r| Ok((cx.g(r, "profile")?.clone(), cx.g(r, "occurrence")?.clone())))
                    .collect::<P<Vec<_>>>()?;
                req(actual == expected)?;
            } else {
                req(composed.at("blockers")?.truthy())?;
            }
        }
        if request.at("catalog_context")?.none() {
            req(!request.at("catalog_residuals")?.truthy())?;
        } else {
            let catalog = cx.f(request.at("catalog_context")?)?;
            let selectors = cx.g(catalog.at("selectors")?, "occurrences")?;
            req({
                let (x, y) = (request.at("catalog_residuals")?.size()?, catalog.at("selections")?.size()?);
                x == y && y == selectors.size()?
            })?;
            for (i, residual) in request.at("catalog_residuals")?.items()?.iter().enumerate() {
                let value = cx.f(residual)?;
                let at = isize::try_from(i).map_err(|_| EXC)?;
                req(value.at("context")? == request.at("catalog_context")?
                    && *value.at("selector")? == selectors.at(at)?
                    && *value.at("selection")? == catalog.at("selections")?.at(at)?)?;
                req(value.at("position")?.int()? == PInt::of(i)
                    && value.at("issues")?.contains(&O::s("no_plan_extension_selector_mapping"))?)?;
            }
        }
        let unresolved = |issues: &O| -> P<bool> {
            for issue in UNRESOLVED_ISSUES {
                if issues.contains(&O::s(issue))? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        for r in a.at("lookups")?.items()?.iter() {
            let lookup = cx.f(r)?;
            let inputs = cx.f(lookup.at("inputs")?)?;
            req(lookup.at("request")? == a.at("request")?)?;
            req(self.cap_record(inputs.at("key")?, CALLER_FRAMES - 1)?
                == self.cap_record(lookup.at("key")?, CALLER_FRAMES - 1)?)?;
            req(*lookup.at("profile_occurrences")? == occurrences)?;
            self.raw_lookup(
                lookup.at("provider_result")?,
                lookup.at("key")?,
                &inputs.at("facts")?.items()?,
                inputs.at("domain_complete")?.truthy(),
                inputs.at("unknown_reason")?,
            )?;
            let facts = occurrences
                .items()?
                .iter()
                .map(|r| cx.g(cx.g(r, "occurrence")?, "fact").cloned())
                .collect::<P<Vec<_>>>()?;
            self.raw_lookup(lookup.at("profile_result")?, lookup.at("key")?, &facts, false, &O::None)?;
            let mut applicable = !unresolved(request.at("issues")?)?;
            let result = cx.f(lookup.at("profile_result")?)?;
            let fact_refs = match cx.kind(lookup.at("profile_result")?)? {
                "found" => vec![result.at("fact")?.clone()],
                "conflict" => result.at("evidence")?.items()?.into_owned(),
                _ => Vec::new(),
            };
            for fact in &fact_refs {
                let evidence = cx.g(fact, "evidence")?.items()?;
                for e in evidence.iter() {
                    cx.f(e)?;
                }
                applicable = applicable
                    && all(&evidence, |e| {
                        // `e["extension"] in (None, ...)` builds the tuple first.
                        let extension = cx.g(e, "extension")?;
                        let declared = cx.g(cx.g(fact, "key")?, "extension")?;
                        Ok(extension.none() || extension == declared)
                    })?
                    && (any(&evidence, |e| Ok(cx.g(e, "dialect")?.none()))?
                        || all(&evidence, |e| Ok(cx.g(e, "dialect")? == cx.g(request.at("target")?, "family")?))?);
            }
            req(*lookup.at("profile_applicable")? == O::Bool(applicable))?;
        }
        for (position, demand) in demands.iter().enumerate() {
            let local = cx.f(demand)?;
            let entry = cx.f(local.at("entry")?)?;
            req(local.at("position")?.int()? == PInt::of(position) && local.at("aspects")?.truthy())?;
            let (family, subkind) = (entry.at("family")?, entry.at("subkind")?);
            let mut layout = Vec::new();
            if family.is("source_realization") {
                layout.push("source_family");
            }
            if family.is_any(&["export_representation", "stage_value", "fixed_literal_transport"])
                || (family.is("window") && subkind.is("argument"))
            {
                layout.push("compiler_type_identity");
            }
            if family.is("expression") {
                layout.push("compiler_expression_result");
            }
            if family.is("aggregation") && subkind.is("aggregate_operation") {
                layout.push("compiler_aggregate_signature");
            }
            if family.is("window") && subkind.is("input_bag_and_result") {
                layout.push("compiler_window_signature");
            }
            if family.is("fixed_literal_transport") {
                layout.push("compiler_literal_result");
            }
            let remaining = if family.is("fixed_literal_transport") { 5 } else { 1 };
            layout.extend(std::iter::repeat_n("remaining_original_requirement", remaining));
            let local_aspects = local.at("aspects")?.items()?;
            let actual =
                local_aspects.iter().map(|r| cx.g(cx.g(r, "proposition")?, "kind").cloned()).collect::<P<Vec<_>>>()?;
            req(actual.len() == layout.len() && actual.iter().zip(&layout).all(|(x, y)| x.is(y)))?;
            for (ordinal, aspect) in local_aspects.iter().enumerate() {
                self.aspect(aspect, ordinal, local, entry, request, a, &mut residuals)?;
            }
            let posture =
                if request.at("target")?.none() { "not_assessed" } else { "incomplete_requirement_assessment" };
            req(local.at("posture")?.is(posture))?;
        }
        let posture = if request.at("target")?.none() { "not_assessed" } else { "incomplete_requirement_assessment" };
        req(summary.at("posture")?.is(posture))?;
        req(*summary.at("pending_realizations")? == O::tup(residuals))?;
        req(summary.at("original_obligations")? == assessed_report.at("summary")?)?;
        req(summary.at("input_issues")? == request.at("issues")?
            && summary.at("catalog_residuals")? == request.at("catalog_residuals")?)?;
        req(summary.at("demand_count")?.int()? == PInt::of(a.at("demands")?.size()?)
            && summary.at("aspect_count")?.int()? == PInt::of(a.at("aspects")?.size()?)
            && summary.at("query_count")?.int()? == PInt::of(a.at("lookups")?.size()?))?;
        let categories = dict(summary.at("categories")?)?;
        for (category, members) in &categories {
            let mut expected = Vec::new();
            for r in a.at("aspects")?.items()?.iter() {
                if cx.g(r, "outcomes")?.contains(category)? {
                    expected.push(r.clone());
                }
            }
            req(*members == O::tup(expected))?;
        }
        let names: HashSet<O> = OUTCOME_ORDER.iter().map(|name| O::s(name)).collect();
        req(categories.keys().cloned().collect::<HashSet<_>>() == names)
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn aspect(
        &mut self,
        aspect: &O,
        ordinal: usize,
        local: &Rec,
        entry: &Rec,
        request: &Rec,
        a: &Rec,
        residuals: &mut Vec<O>,
    ) -> P<()> {
        let cx = self.cx;
        let item = cx.f(aspect)?;
        let proposition = cx.f(item.at("proposition")?)?;
        req(item.at("entry")? == local.at("entry")? && item.at("ordinal")?.int()? == PInt::of(ordinal))?;
        req(proposition.at("witness")? == entry.at("demand")?)?;
        let untargeted = || -> P<bool> { Ok(request.at("target")?.none()) };
        if proposition.at("kind")?.is("remaining_original_requirement") {
            req(proposition.at("key")?.none() && !proposition.at("gap")?.none())?;
            residuals.push(aspect.clone());
            let expected = if untargeted()? { "not_assessed" } else { "unmapped_proposition" };
            req(*item.at("outcomes")? == O::tup(vec![O::s(expected)]))?;
        }
        req(!item.at("lookup")?.none() == (!proposition.at("key")?.none() && !request.at("target")?.none()))?;
        if !item.at("lookup")?.none() {
            let lookup = cx.f(item.at("lookup")?)?;
            req(lookup.at("request")? == a.at("request")? && lookup.at("kind")? == proposition.at("kind")?)?;
            req(cx.record(lookup.at("key")?)?.fields == cx.record(proposition.at("key")?)?.fields)?;
            let raw = [lookup.at("provider_result")?, lookup.at("profile_result")?];
            let outcomes_value = item.at("outcomes")?;
            let mut conflict = false;
            for r in raw {
                if cx.kind(r)? == "conflict" {
                    conflict = true;
                    break;
                }
            }
            if conflict {
                req(outcomes_value.contains(&O::s("conflicting_facts"))?
                    && !outcomes_value.contains(&O::s("satisfied_exact_subproposition"))?)?;
            }
            if !lookup.at("profile_applicable")?.truthy() {
                req(outcomes_value.contains(&O::s("inapplicable_declared_evidence"))?)?;
            }
            let mut outcomes: HashSet<&str> = HashSet::new();
            for raw_ref in raw {
                let raw_kind = cx.kind(raw_ref)?;
                match raw_kind {
                    "conflict" => {
                        outcomes.insert("conflicting_facts");
                    }
                    "absent" => {
                        outcomes.insert("complete_provider_domain_absent");
                    }
                    "unknown" => {
                        outcomes.insert("incomplete_lookup_unknown");
                    }
                    _ => {}
                }
                if raw_kind == "found" && cx.g(cx.g(raw_ref, "fact")?, "support")?.is("explicitly_unsupported") {
                    outcomes.insert("exact_negative");
                }
            }
            let mut unresolved = false;
            for issue in UNRESOLVED_ISSUES {
                if request.at("issues")?.contains(&O::s(issue))? {
                    unresolved = true;
                    break;
                }
            }
            if unresolved {
                outcomes.insert("explicit_input_unresolved");
            }
            if !lookup.at("profile_applicable")?.truthy() {
                outcomes.insert("inapplicable_declared_evidence");
            }
            if outcomes.is_empty() && {
                let mut supported = true;
                for r in raw {
                    if !(cx.kind(r)? == "found" && cx.g(cx.g(r, "fact")?, "support")?.is("supported")) {
                        supported = false;
                        break;
                    }
                }
                supported
            } {
                outcomes.insert("satisfied_exact_subproposition");
            }
            let ordered = OUTCOME_ORDER.iter().filter(|o| outcomes.contains(*o)).map(|o| O::s(o)).collect();
            req(*outcomes_value == O::tup(ordered))?;
        } else if untargeted()? {
            req(*item.at("outcomes")? == O::tup(vec![O::s("not_assessed")]))?;
        } else if proposition.at("kind")?.is("source_family") {
            let source = cx.f(cx.g(entry.at("demand")?, "source")?)?;
            let callee = cx.f(cx.g(source.at("connector")?, "callee")?)?;
            let spelling = if callee.has("parts") {
                let mut joined = pyvalue::PyStr::new();
                for (i, part) in callee.at("parts")?.items()?.iter().enumerate() {
                    let O::Str(part) = part else { return exc() };
                    if i > 0 {
                        joined.push_str(".");
                    }
                    joined.push_pystr(part);
                }
                O::Str(joined)
            } else {
                callee.at("name")?.clone()
            };
            let family = [
                ("postgres.table", "postgresql"),
                ("mysql.table", "mysql"),
                ("duckdb.arrow", "duckdb"),
                ("sqlite.table", "sqlite"),
            ]
            .iter()
            .find(|(name, _)| spelling.is(name))
            .map_or(O::None, |(_, family)| O::s(family));
            let expected = if family == *cx.g(request.at("target")?, "family")? {
                "satisfied_exact_subproposition"
            } else {
                "exact_negative"
            };
            req(*item.at("outcomes")? == O::tup(vec![O::s(expected)]))?;
        } else {
            req(*item.at("outcomes")? == O::tup(vec![O::s("unmapped_proposition")]))?;
        }
        Ok(())
    }
}
