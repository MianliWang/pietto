//! The flat relational validators: JOIN algebra, DISTINCT and its order
//! proofs, type evidence, set operations and single-match requirements.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use pyvalue::json::{Key, Value as Json};

use super::*;
use crate::pyobj::{self, eq, eq_nested, get, has_keys, int_value, is_dict, is_list, is_text, item};

/// Python frames left for the recursive helpers before `RecursionError`.
// shortcut: CPython's budget depends on the caller's stack depth; this fixed
// bound only matters for nesting no inspection produces.
const RECURSION_BUDGET: usize = 900;

fn deeper(depth: usize) -> Py<usize> {
    if depth >= RECURSION_BUDGET { Err(Raise) } else { Ok(depth + 1) }
}

/// `_authored_field_leaves`: ordered name reads, excluding callees.
pub(super) fn authored_field_leaves(value: &Json) -> Py<Vec<&Json>> {
    let mut found = Vec::new();
    leaves_into(value, 0, &mut found)?;
    Ok(found)
}

fn leaves_into<'a>(value: &'a Json, depth: usize, found: &mut Vec<&'a Json>) -> Py<()> {
    let depth = deeper(depth)?;
    match value {
        Json::Object(pairs) => {
            let node = get(value, "node")?;
            if is_text(node, "AnyExpr") {
                return Ok(());
            }
            if matches!(node, Json::Array(_) | Json::Object(_)) {
                return Err(Raise);
            }
            if is_text(node, "NameExpr") || is_text(node, "DottedNameExpr") {
                found.push(value);
                return Ok(());
            }
            for (key, child) in pairs {
                if !matches!(key, Key::Str(k) if is(k, "span") || is(k, "callee")) {
                    leaves_into(child, depth, found)?;
                }
            }
            Ok(())
        }
        Json::Array(items) => items.iter().try_for_each(|child| leaves_into(child, depth, found)),
        _ => Ok(()),
    }
}

/// `type(value) is int and value < bound` style checks on a loaded int.
fn int_of(value: &Json) -> Option<i128> {
    pyobj::as_int(value)
}

fn int_cmp(a: &Json, b: &Json) -> Py<Ordering> {
    pyobj::int_cmp(a, b).ok_or(Raise)
}

fn tuple_cmp(a: [&Json; 2], b: [&Json; 2]) -> Py<Ordering> {
    Ok(match int_cmp(a[0], b[0])? {
        Ordering::Equal => int_cmp(a[1], b[1])?,
        other => other,
    })
}

fn path_ok(path: &Json, allow_empty: bool) -> bool {
    match path {
        Json::Str(text) => {
            let bytes = text.as_surrogatepass_bytes();
            (allow_empty || !bytes.is_empty()) && !bytes.starts_with(b"/") && !bytes.contains(&b'\\')
        }
        _ => false,
    }
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_algebra` statement for statement")]
pub(super) fn validate_algebra<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let algebra = records(document, K::Algebra);
    let conditions = records(document, K::Condition);
    let inputs = records(document, K::InputCorrespondence);
    let mut pending = Vec::new();
    for owner in records(document, K::OwnerEntry) {
        if let Some(reference) = field(owner, "active_output")?.r#ref {
            pending.push(r(declared.at(reference)?, "producer")?);
        }
    }
    let mut by_consumer: HashMap<Option<Ref>, Vec<&Record>> = HashMap::new();
    for use_record in records(document, K::Use) {
        by_consumer.entry(r(declared.get(r(use_record, "slot")?)?, "consumer")?).or_default().push(use_record);
    }
    let mut active_nodes = HashSet::new();
    while let Some(node) = pending.pop() {
        if !active_nodes.insert(node) {
            continue;
        }
        for use_record in by_consumer.get(&node).map_or(&[][..], Vec::as_slice) {
            pending.push(r(declared.get(r(use_record, "output")?)?, "producer")?);
        }
    }
    let mut nodes = Vec::new();
    for record in records(document, K::Node) {
        let reference = r(record, "ref")?;
        if active_nodes.contains(&reference) {
            let mut joined = false;
            for use_record in by_consumer.get(&reference).map_or(&[][..], Vec::as_slice) {
                if en_is(use_record, "kind", "join_input")? {
                    joined = true;
                    break;
                }
            }
            if joined {
                nodes.push(reference);
            }
        }
    }
    if is(&document.format_marker, PROJECT_QUERY_BLOCK_IR_INSPECTION_FORMAT) {
        let any = !algebra.is_empty() || !conditions.is_empty() || !inputs.is_empty();
        return if any { reject(S::InvalidRecordKind) } else { Ok(None) };
    }
    let algebra_nodes = algebra.iter().map(|record| r(record, "node")).collect::<Py<Vec<_>>>()?;
    let condition_nodes = conditions.iter().map(|record| r(record, "node")).collect::<Py<Vec<_>>>()?;
    if algebra_nodes != nodes || condition_nodes != nodes {
        return reject(S::InvalidOperator);
    }
    if inputs.len() != 2 * algebra.len() {
        return reject(S::InvalidTopology);
    }
    let uses_all = records(document, K::Use);
    let mut previous_by_owner: HashMap<Option<Ref>, &Record> = HashMap::new();
    for (index, (operator, condition)) in algebra.iter().zip(&conditions).enumerate() {
        let (node, owner, output) = (r(operator, "node")?, r(operator, "owner")?, r(operator, "output")?);
        let uses = rs(operator, "inputs")?;
        if !en_in(operator, "kind", &["inner", "left", "right", "full", "cross", "semi", "anti"])?
            || uses.len() != 2
            || uses[0] == uses[1]
            || r(declared.get(output)?, "producer")? != node
            || r(declared.get(output)?, "owner")? != owner
        {
            return reject(S::InvalidOperator);
        }
        let mut actual_uses = Vec::new();
        for use_record in &uses_all {
            if r(declared.get(r(use_record, "slot")?)?, "consumer")? == node {
                actual_uses.push(rq(use_record, "ref")?);
            }
        }
        if actual_uses != uses {
            return reject(S::InvalidTopology);
        }
        for (ordinal, image) in inputs[2 * index..2 * index + 2].iter().enumerate() {
            let use_record = declared.at(uses[ordinal])?;
            let slot = declared.get(r(use_record, "slot")?)?;
            let ordinal_i = i128::try_from(ordinal).map_err(|_| Raise)?;
            if r(image, "node")? != node
                || int(image, "ordinal")? != ordinal_i
                || r(image, "use")? != Some(uses[ordinal])
                || r(image, "output")? != r(use_record, "output")?
                || int(slot, "ordinal")? != ordinal_i
                || r(slot, "consumer")? != node
                || field(use_record, "owner")?.r#ref != owner
                || !en_is(use_record, "kind", "join_input")?
            {
                return reject(S::InvalidTopology);
            }
            let producer = field(image, "producer")?.r#ref;
            let incoming_ref = r(image, "output")?;
            let incoming = declared.get(incoming_ref)?;
            let previous = previous_by_owner.get(&owner);
            if let (0, Some(previous)) = (ordinal, previous) {
                if producer.is_some()
                    || incoming_ref != r(previous, "output")?
                    || r(incoming, "producer")? != r(previous, "node")?
                    || field(incoming, "owner")?.r#ref != owner
                {
                    return reject(S::InvalidActiveMapping);
                }
            } else {
                if producer.is_none()
                    || producer == owner
                    || field(incoming, "owner")?.r#ref != producer
                    || en_is(declared.get(producer)?, "variant", "terminal")?
                    || field(declared.get(producer)?, "active_output")?.r#ref != incoming_ref
                {
                    return reject(S::InvalidActiveMapping);
                }
                let property = declared.get(r(declared.get(producer)?, "active_property")?)?;
                if r(property, "owner")? != producer || r(property, "output")? != incoming_ref {
                    return reject(S::InvalidActiveMapping);
                }
            }
        }
        let mode = en(condition, "mode")?;
        let mode_is = |literal: &str| mode.is_some_and(|mode| is(mode, literal));
        let expression = field(condition, "expression")?;
        let scope = field(condition, "scope")?;
        let base = &field(condition, "base")?.texts;
        let conjuncts = &field(condition, "conjuncts")?.texts;
        let references = &field(condition, "references")?.texts;
        if en_is(operator, "kind", "cross")? {
            if !mode_is("M5")
                || expression.tag != T::Absent
                || scope.tag != T::Absent
                || !base.is_empty()
                || !conjuncts.is_empty()
                || !references.is_empty()
            {
                return reject(S::InvalidOperator);
            }
        } else if !(mode_is("M1") || mode_is("M2") || mode_is("M3") || mode_is("M4"))
            || (mode_is("M3") || mode_is("M4")) != (expression.tag == T::Text)
            || (mode_is("M1") || mode_is("M2") || mode_is("M4")) != !base.is_empty()
        {
            return reject(S::InvalidOperator);
        }
        let expected_scope = if mode_is("M3") {
            Some("generic_join_match")
        } else if mode_is("M4") {
            Some("join_local_on_refinement")
        } else {
            None
        };
        let scope_matches = match (&scope.enumeration, expected_scope) {
            (None, None) => true,
            (Some(actual), Some(expected)) => is(actual, expected),
            _ => false,
        };
        if !scope_matches {
            return reject(S::InvalidOperator);
        }
        let span = syntax(operator, "span")?;
        let span_ok = has_keys(&span, &["path", "line", "column", "end_line", "end_column"])
            && matches!(item(&span, "path")?, Json::Str(path) if !path.as_surrogatepass_bytes().starts_with(b"/"))
            && ["line", "column", "end_line", "end_column"]
                .iter()
                .all(|key| item(&span, key).ok().and_then(int_of).is_some_and(|n| n >= 1));
        if !span_ok {
            return reject(S::InvalidValue);
        }
        let expression_data = match &expression.text {
            None => Json::Null,
            Some(encoded) => pyobj::json(encoded)?,
        };
        let mut read = Vec::with_capacity(references.len());
        for reference in references {
            read.push(item(&pyobj::json(reference)?, "expression")?.clone());
        }
        let leaves = authored_field_leaves(&expression_data)?;
        if read.len() != leaves.len() || read.iter().zip(&leaves).any(|(a, b)| !eq_nested(a, b)) {
            return reject(S::InvalidValue);
        }
        for (ordinal, reference) in references.iter().enumerate() {
            let data = pyobj::json(reference)?;
            let valid =
                has_keys(&data, &["position", "expression", "state", "binding_candidates", "candidates", "target"])
                    && eq(item(&data, "position")?, &int_value(i128::try_from(ordinal).map_err(|_| Raise)?))
                    && is_text(item(&data, "state")?, "resolved")
                    && is_list(item(&data, "candidates")?)
                    && pyobj::len(item(&data, "candidates")?)? == 1
                    && eq(
                        item(&data, "target")?,
                        item(pyobj::index(item(&data, "candidates")?, 0)?.as_ref(), "position")?,
                    );
            if !valid {
                return reject(S::InvalidValue);
            }
        }
        let expression_text = expression.text.iter();
        for encoded in base.iter().chain(conjuncts).chain(expression_text) {
            if !is_dict(&pyobj::json(encoded)?) {
                return reject(S::InvalidValue);
            }
        }
        previous_by_owner.insert(owner, operator);
    }
    Ok(None)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_distincts` statement for statement")]
pub(super) fn validate_distincts<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let all_operators = records(document, K::Operator);
    let mut operators = Vec::new();
    for operator in &all_operators {
        if en_is(operator, "kind", "distinct")? {
            operators.push(*operator);
        }
    }
    let distincts = records(document, K::Distinct);
    let types = records(document, K::TypeEquivalence);
    let lets = let_positions(document)?;
    if !flat(document) {
        let any = !distincts.is_empty()
            || !types.is_empty()
            || [K::TypeParameterSource, K::OrderSource, K::OrderBinding, K::OrderProof]
                .iter()
                .any(|kind| !records(document, *kind).is_empty());
        return if any { reject(S::InvalidRecordKind) } else { Ok(None) };
    }
    if distincts.iter().map(|d| r(d, "node")).collect::<Py<Vec<_>>>()?
        != operators.iter().map(|o| r(o, "node")).collect::<Py<Vec<_>>>()?
    {
        return reject(S::InvalidOperator);
    }
    let mut roots = Vec::new();
    for record in distincts.iter().chain(&records(document, K::SetOperand)) {
        roots.extend_from_slice(rs(record, "types")?);
    }
    if let Some(problem) = validate_type_evidence(document, declared, &roots)? {
        return Ok(Some(problem));
    }
    let uses_all = records(document, K::Use);
    let properties = records(document, K::RelationalProperty);
    for (operator, record) in operators.iter().zip(&distincts) {
        let node = r(record, "node")?;
        let mut uses = Vec::new();
        for use_record in &uses_all {
            if r(declared.get(r(use_record, "slot")?)?, "consumer")? == node {
                uses.push(*use_record);
            }
        }
        if uses.len() != 1
            || r(uses[0], "output")? != r(record, "input")?
            || !boolean(record, "nulls_equal")?
            || !boolean(record, "full_row_unique")?
        {
            return reject(S::InvalidOperator);
        }
        let mut inputs = Vec::new();
        for property in &properties {
            if r(property, "output")? == r(record, "input")? {
                inputs.push(*property);
            }
        }
        if inputs.len() != 1
            || rs(record, "fields")? != rs(inputs[0], "fields")?
            || rs(record, "fields")?.len() != rs(record, "types")?.len()
        {
            return reject(S::InvalidProperty);
        }
        let input_node = r(declared.get(r(record, "input")?)?, "producer")?;
        let mut projections = 0;
        for candidate in &all_operators {
            if r(candidate, "node")? == input_node
                && en_is(candidate, "kind", "final_projection")?
                && r(candidate, "owner")? == r(operator, "owner")?
            {
                projections += 1;
            }
        }
        if projections != 1 {
            return reject(S::InvalidOperator);
        }
        let origin = declared.get(r(record, "origin")?)?;
        if origin.kind != K::GrainOrigin
            || r(origin, "operator")? != node
            || !en_is(origin, "kind", "distinct_quotient")?
        {
            return reject(S::InvalidGrain);
        }
        for (field_ref, type_ref) in rs(record, "fields")?.iter().zip(rs(record, "types")?) {
            let evidence = declared.at(*type_ref)?;
            if evidence.kind != K::TypeEquivalence || r(evidence, "field")? != Some(*field_ref) {
                return reject(S::InvalidRef);
            }
            let data = syntax(evidence, "capability")?;
            type_capability_key(evidence, declared, true, 0)?;
            if !capability_field_matches(&data, *field_ref, declared, &lets)? {
                return reject(S::InvalidRef);
            }
        }
        if !is_dict(&syntax(record, "clause")?) {
            return reject(S::InvalidValue);
        }
        let owner_ref = r(operator, "owner")?;
        let mut orderings = Vec::new();
        for candidate in &all_operators {
            if r(candidate, "owner")? == owner_ref && en_is(candidate, "kind", "relation_ordering")? {
                orderings.push(*candidate);
            }
        }
        let mut ordering_properties = Vec::new();
        if let Some(first) = orderings.first() {
            for property in &properties {
                if r(property, "output")? == r(first, "row_output")? {
                    ordering_properties.push(*property);
                }
            }
        }
        let expected_count = if orderings.len() == 1 && ordering_properties.len() == 1 {
            ens(ordering_properties[0], "order_directions")?.len()
        } else {
            0
        };
        if orderings.len() > 1
            || (!orderings.is_empty() && ordering_properties.len() != 1)
            || rs(record, "order_proofs")?.len() != expected_count
        {
            return reject(S::InvalidProperty);
        }
        let ordering_node = if orderings.len() == 1 { r(orderings[0], "node")? } else { None };
        for (ordinal, reference) in rs(record, "order_proofs")?.iter().enumerate() {
            let proof = declared.at(*reference)?;
            let binding = declared.get(r(proof, "binding")?)?;
            if int(binding, "ordinal")? != i128::try_from(ordinal).map_err(|_| Raise)?
                || r(binding, "owner")? != owner_ref
                || r(binding, "ordering")? != ordering_node
            {
                return reject(S::InvalidRef);
            }
        }
    }
    validate_order_proofs(document, declared)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_order_proofs` statement for statement")]
fn validate_order_proofs<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let proofs = records(document, K::OrderProof);
    let bindings = records(document, K::OrderBinding);
    let sources = records(document, K::OrderSource);
    let mut listed = Vec::new();
    for record in records(document, K::Distinct) {
        listed.extend(rs(record, "order_proofs")?.iter().map(|r| Some(*r)));
    }
    if listed != proofs.iter().map(|p| r(p, "ref")).collect::<Py<Vec<_>>>()? {
        return reject(S::InvalidRef);
    }
    if proofs.iter().map(|p| r(p, "binding")).collect::<Py<Vec<_>>>()?
        != bindings.iter().map(|b| r(b, "ref")).collect::<Py<Vec<_>>>()?
    {
        return reject(S::InvalidRef);
    }
    let mut seen_sources: Vec<Ref> = Vec::new();
    for (proof, binding) in proofs.iter().zip(&bindings) {
        let mode_ok = en_in(proof, "mode", &["visible", "strict_fd"])?;
        let mut differs = false;
        if mode_ok {
            for key in ["mode", "visible", "targets", "property", "seed", "requested"] {
                if field(proof, key)? != field(binding, key)? {
                    differs = true;
                    break;
                }
            }
        }
        if !mode_ok || differs {
            return reject(S::InvalidRef);
        }
        if !is_dict(&syntax(binding, "item")?) {
            return reject(S::InvalidValue);
        }
        let (visible, targets) = (rs(proof, "visible")?, rs(proof, "targets")?);
        for reference in visible.iter().chain(targets) {
            if r(declared.at(*reference)?, "owner")? != r(binding, "owner")? {
                return reject(S::InvalidRef);
            }
            if !seen_sources.contains(reference) {
                seen_sources.push(*reference);
            }
        }
        if en_is(proof, "mode", "visible")? {
            let mut extra = targets.iter().any(|reference| !visible.contains(reference));
            if !extra {
                for key in ["property", "seed", "requested", "closure", "steps"] {
                    if !absent(proof, key)? {
                        extra = true;
                        break;
                    }
                }
            }
            if extra {
                return reject(S::InvalidProperty);
            }
            continue;
        }
        if !visible.is_empty() || !targets.is_empty() || field(proof, "property")?.r#ref.is_none() {
            return reject(S::InvalidProperty);
        }
        let prop_ref = r(proof, "property")?;
        let prop = declared.get(prop_ref)?;
        let producer = r(declared.get(r(prop, "output")?)?, "producer")?;
        let proof_ref = rq(proof, "ref")?;
        let mut projections = Vec::new();
        for distinct in records(document, K::Distinct) {
            if rs(distinct, "order_proofs")?.contains(&proof_ref) {
                projections.push(r(declared.get(r(distinct, "input")?)?, "producer")?);
            }
        }
        let mut reachability = Vec::new();
        for analysis in records(document, K::AnalysisReachability) {
            if r(analysis, "source")? == producer {
                reachability.push(rs(analysis, "reachable")?);
            }
        }
        if projections.len() != 1 || reachability.len() != 1 {
            return reject(S::InvalidProperty);
        }
        if projections[0] != producer && !projections[0].is_some_and(|p| reachability[0].contains(&p)) {
            return reject(S::InvalidProperty);
        }
        let universe = rs(prop, "value_classes")?;
        let (seed, requested, closure) = (rs(proof, "seed")?, rs(proof, "requested")?, rs(proof, "closure")?);
        let ordered =
            |values: &[Ref]| universe.iter().filter(|u| values.contains(u)).copied().collect::<Vec<_>>() == values;
        if seed.iter().chain(requested).chain(closure).any(|reference| !universe.contains(reference))
            || !ordered(seed)
            || !ordered(requested)
            || !ordered(closure)
        {
            return reject(S::InvalidRef);
        }
        let mut known: HashSet<Ref> = seed.iter().copied().collect();
        for encoded in &field(proof, "steps")?.texts {
            let step = pyobj::json(encoded)?;
            let shaped = has_keys(&step, &["fact", "derived"])
                && matches!(item(&step, "fact")?, Json::Int(_))
                && matches!(item(&step, "derived")?, Json::Array(items) if items.iter().all(|i| matches!(i, Json::Int(_))));
            if !shaped {
                return reject(S::InvalidValue);
            }
            let fact_ref = portable_ref(D::ValueFd, int_of(item(&step, "fact")?).ok_or(Raise)?)?;
            let derived = pyobj::iterate(item(&step, "derived")?)?
                .iter()
                .map(|i| portable_ref(D::ValueClass, int_of(i).ok_or(Raise)?))
                .collect::<Py<Vec<_>>>()?;
            if !rs(prop, "value_fds")?.contains(&fact_ref) {
                return reject(S::InvalidRef);
            }
            let fact = declared.at(fact_ref)?;
            let fresh: Vec<Ref> = rs(fact, "dependents")?.iter().filter(|r| !known.contains(r)).copied().collect();
            if r(fact, "property")? != prop_ref
                || !en_is(fact, "strength", "strict")?
                || rs(fact, "determinants")?.iter().any(|reference| !known.contains(reference))
                || derived != fresh
                || derived.is_empty()
            {
                return reject(S::InvalidProperty);
            }
            known.extend(derived);
        }
        let closed: Vec<Ref> = universe.iter().filter(|u| known.contains(u)).copied().collect();
        if closure != closed.as_slice() || requested.iter().any(|reference| !known.contains(reference)) {
            return reject(S::InvalidProperty);
        }
    }
    if seen_sources.iter().map(|s| Some(*s)).collect::<Vec<_>>()
        != sources.iter().map(|s| r(s, "ref")).collect::<Py<Vec<_>>>()?
    {
        return reject(S::InvalidRef);
    }
    Ok(None)
}

/// `_field_identity_valid`.
fn field_identity_valid(value: &Json) -> Py<bool> {
    if !has_keys(value, &["owner", "kind", "field_position", "name"]) {
        return Ok(false);
    }
    let owner = item(value, "owner")?;
    let Json::Object(owner_pairs) = owner else { return Ok(false) };
    let owner_keys: Vec<&PyStr> = pyobj::keys(owner_pairs).into_iter().filter(|k| !is(k, "let_position")).collect();
    if owner_keys.len() != 3
        || !["identity", "module_position", "declaration_position"].iter().all(|n| owner_keys.iter().any(|k| is(k, n)))
    {
        return Ok(false);
    }
    let identity = item(owner, "identity")?;
    if !has_keys(identity, &["module_path", "namespace", "declaration_kind", "declared_name"]) {
        return Ok(false);
    }
    let Json::Object(identity_pairs) = identity else { return Ok(false) };
    if !identity_pairs.iter().all(|(_, v)| matches!(v, Json::Str(s) if !s.is_empty())) {
        return Ok(false);
    }
    let module_path = item(identity, "module_path")?;
    if !path_ok(module_path, true) {
        return Ok(false);
    }
    for (key, v) in owner_pairs {
        if !matches!(key, Key::Str(k) if is(k, "identity")) && !int_of(v).is_some_and(|n| n >= 0) {
            return Ok(false);
        }
    }
    if !int_of(item(value, "field_position")?).is_some_and(|n| n >= 0) {
        return Ok(false);
    }
    if !matches!(item(value, "name")?, Json::Str(s) if !s.is_empty()) {
        return Ok(false);
    }
    let kind = item(value, "kind")?;
    if matches!(kind, Json::Array(_) | Json::Object(_)) {
        return Err(Raise);
    }
    Ok(is_text(kind, "shape_field") || is_text(kind, "source_field") || is_text(kind, "relation_output"))
}

fn str_or_none(text: Option<&PyStr>) -> Json {
    text.map_or(Json::Null, |t| Json::Str(t.clone()))
}

fn int_or_none(value: Option<i128>) -> Json {
    value.map_or(Json::Null, int_value)
}

fn object(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(k, v)| (Key::Str(PyStr::from(k)), v)).collect())
}

/// `_capability_field_matches`.
fn capability_field_matches(
    data: &Json,
    field_ref: Ref,
    declared: &Declared<'_>,
    lets: &HashMap<Option<Ref>, i128>,
) -> Py<bool> {
    let field_record = declared.at(field_ref)?;
    let Some(owner_ref) = field(field_record, "final_owner")?.r#ref else { return Ok(false) };
    let owner = declared.at(owner_ref)?;
    let identity = object(vec![
        ("module_path", str_or_none(text(owner, "module_path")?)),
        ("namespace", str_or_none(en(owner, "namespace")?)),
        ("declaration_kind", str_or_none(en(owner, "declaration_kind")?)),
        ("declared_name", str_or_none(text(owner, "declared_name")?)),
    ]);
    let mut expected_owner = vec![
        ("identity", identity),
        ("module_position", int_or_none(field(owner, "module_position")?.integer)),
        ("declaration_position", int_or_none(field(owner, "declaration_position")?.integer)),
    ];
    if let Some(position) = lets.get(&Some(owner_ref)) {
        expected_owner.push(("let_position", int_value(*position)));
    }
    let expected = object(vec![
        ("owner", object(expected_owner)),
        ("kind", str_or_none(en(field_record, "final_kind")?)),
        ("field_position", int_or_none(field(field_record, "final_position")?.integer)),
        ("name", str_or_none(text(field_record, "final_name")?)),
    ]);
    Ok(eq(item(data, "selected")?, &expected))
}

/// `_capability_key`: `(kind, name, nominal, decimal)` as one list value.
fn capability_key(data: &Json, requires_equivalence: bool, parents: &[Json]) -> Py<Json> {
    let keys = [
        "selected",
        "kind",
        "name",
        "nominal",
        "declared",
        "aliases",
        "decimal",
        "reason",
        "declaration_owner",
        "declaration_role",
    ];
    if !has_keys(data, &keys) || !field_identity_valid(item(data, "selected")?)? {
        return Err(Raise);
    }
    let (kind, name, reason) = (item(data, "kind")?, item(data, "name")?, item(data, "reason")?);
    let Json::Str(name_text) = name else { return Err(Raise) };
    let builtin = is_text(kind, "builtin");
    if !(builtin || is_text(kind, "enum")) || !(matches!(reason, Json::Null) || is_text(reason, "unsupported_type")) {
        return Err(Raise);
    }
    if requires_equivalence && !matches!(reason, Json::Null) {
        return Err(Raise);
    }
    let builtins = ["Bool", "Int", "Text", "Date", "Timestamp", "UUID", "Decimal", "Float", "Any", "Bytes", "Json"];
    if builtin && !builtins.iter().any(|b| is(name_text, b)) {
        return Err(Raise);
    }
    if requires_equivalence && builtin && ["Any", "Bytes", "Json"].iter().any(|b| is(name_text, b)) {
        return Err(Raise);
    }
    let decimal = item(data, "decimal")?;
    if is(name_text, "Decimal") {
        let valid = match decimal {
            Json::Array(values) if values.len() == 2 && values.iter().all(|v| matches!(v, Json::Int(_))) => {
                let (precision, scale) = (int_of(&values[0]), int_of(&values[1]));
                matches!((precision, scale), (Some(p), Some(s)) if 0 <= s && p >= 1)
                    && pyobj::int_cmp(&values[1], &values[0]).is_some_and(|o| o != Ordering::Greater)
            }
            _ => false,
        };
        if !valid {
            return Err(Raise);
        }
    } else if !matches!(decimal, Json::Null) {
        return Err(Raise);
    }
    if !is_list(item(data, "aliases")?) || !is_dict(item(data, "selected")?) {
        return Err(Raise);
    }
    let mut nominal = item(data, "nominal")?.clone();
    if is_text(kind, "enum") && matches!(nominal, Json::Null) {
        let Some(Json::Array(first)) = parents.first() else { return Err(Raise) };
        nominal = first.get(2).cloned().ok_or(Raise)?;
    }
    let key = Json::Array(vec![kind.clone(), name.clone(), nominal, decimal.clone()]);
    if parents.iter().any(|parent| !eq(parent, &key)) {
        return Err(Raise);
    }
    Ok(key)
}

/// `_type_capability_key`.
fn type_capability_key(record: &Record, declared: &Declared<'_>, requires: bool, depth: usize) -> Py<Json> {
    let depth = deeper(depth)?;
    let parents = rs(record, "parents")?
        .iter()
        .map(|reference| type_capability_key(declared.at(*reference)?, declared, requires, depth))
        .collect::<Py<Vec<_>>>()?;
    capability_key(&syntax(record, "capability")?, requires, &parents)
}

// A missing type is insufficient. Only the recursive seed's hidden keys
// consume this proof. Every other use goes through type_capability_key.
fn untyped_none(record: &Record, data: &Json, declared: &Declared<'_>) -> Py<bool> {
    if !matches!(get(data, "untyped_none")?, Json::Bool(true)) {
        return Ok(false);
    }
    let keys = [
        "selected",
        "kind",
        "name",
        "nominal",
        "declared",
        "aliases",
        "decimal",
        "reason",
        "declaration_owner",
        "declaration_role",
        "untyped_none",
    ];
    Ok(has_keys(data, &keys)
        && field_identity_valid(item(data, "selected")?)?
        && pyobj::get_is(data, "kind", "unknown")?
        && pyobj::get_is(data, "name", "<unknown>")?
        && pyobj::get_is(data, "reason", "unknown_type")?
        && matches!(item(data, "aliases")?, Json::Array(aliases) if aliases.is_empty())
        && ["nominal", "declared", "decimal", "declaration_owner", "declaration_role"]
            .iter()
            .all(|key| matches!(item(data, key), Ok(Json::Null)))
        && rs(record, "parents")?.is_empty()
        && r(record, "parameter_source")?.is_none()
        && en_is(declared.get(r(record, "field")?)?, "nullability", "nullable")?)
}

/// `_source_site_valid`.
fn source_site_valid(value: &Json) -> Py<bool> {
    if !has_keys(value, &["path", "line", "column", "end_line", "end_column"]) || !path_ok(item(value, "path")?, false)
    {
        return Ok(false);
    }
    if !["line", "column", "end_line", "end_column"]
        .iter()
        .all(|key| item(value, key).ok().and_then(int_of).is_some_and(|n| n >= 1))
    {
        return Ok(false);
    }
    Ok(tuple_cmp(
        [item(value, "line")?, item(value, "column")?],
        [item(value, "end_line")?, item(value, "end_column")?],
    )? != Ordering::Greater)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_type_evidence` statement for statement")]
fn validate_type_evidence<'a>(
    document: &'a ProjectQueryBlockIRPureDocument,
    declared: &Declared<'a>,
    roots: &[Ref],
) -> Check {
    let types = records(document, K::TypeEquivalence);
    let lets = let_positions(document)?;
    let sources = records(document, K::TypeParameterSource);
    let refs = types.iter().map(|record| r(record, "ref")).collect::<Py<Vec<_>>>()?;
    let mut expected: Vec<Option<Ref>> = roots.iter().map(|r| Some(*r)).collect();
    for record in &types {
        expected.extend(rs(record, "parents")?.iter().map(|r| Some(*r)));
    }
    if expected != refs {
        return reject(S::InvalidRef);
    }
    let mut linked_sources = Vec::new();
    for record in &types {
        let reference = rq(record, "ref")?;
        if rs(record, "parents")?.iter().any(|parent| parent.position <= reference.position) {
            return reject(S::InvalidRef);
        }
        let data = syntax(record, "capability")?;
        if !untyped_none(record, &data, declared)? {
            type_capability_key(record, declared, false, 0)?;
        }
        if !capability_field_matches(&data, rq(record, "field")?, declared, &lets)? {
            return reject(S::InvalidRef);
        }
        let source_ref = field(record, "parameter_source")?.r#ref;
        let has_parents = !rs(record, "parents")?.is_empty();
        let decimal = item(&data, "decimal")?;
        if matches!(decimal, Json::Null) || has_parents {
            if source_ref.is_some() {
                return reject(S::InvalidRef);
            }
            continue;
        }
        let Some(source_ref) = source_ref else { return reject(S::InvalidRef) };
        let source = declared.at(source_ref)?;
        linked_sources.push(Some(source_ref));
        let parameters = Json::Array(field(source, "parameters")?.integers.iter().map(|i| int_value(*i)).collect());
        if r(source, "capability")? != Some(reference)
            || !en_is(source, "type_name", "Decimal")?
            || !eq(&parameters, decimal)
        {
            return reject(S::InvalidValue);
        }
        let owner = syntax(source, "owner")?;
        let site = syntax(source, "site")?;
        if !has_keys(&owner, &["identity", "module_position", "declaration_position"])
            || !is_dict(item(&owner, "identity")?)
        {
            return reject(S::InvalidValue);
        }
        let identity = item(&owner, "identity")?;
        let role = en(source, "role")?;
        let role_is = |literal: &str| role.is_some_and(|role| is(role, literal));
        let declaration_kind = if role_is("type_alias_base") {
            Some("type")
        } else if role_is("shape_field_type") {
            Some("shape")
        } else {
            None
        };
        let Some(declaration_kind) = declaration_kind else { return reject(S::InvalidValue) };
        if !has_keys(identity, &["module_path", "namespace", "declaration_kind", "declared_name"])
            || !is_text(item(identity, "namespace")?, "type")
            || !is_text(item(identity, "declaration_kind")?, declaration_kind)
            || !matches!(item(identity, "declared_name")?, Json::Str(s) if !s.is_empty())
            || !["module_position", "declaration_position"]
                .iter()
                .all(|key| item(&owner, key).ok().and_then(int_of).is_some_and(|n| n >= 0))
        {
            return reject(S::InvalidValue);
        }
        let aliases = item(&data, "aliases")?;
        let role_value = str_or_none(role);
        if pyobj::truthy(aliases) {
            if !eq(item(&owner, "identity")?, pyobj::index(aliases, -1)?.as_ref()) || !role_is("type_alias_base") {
                return reject(S::InvalidValue);
            }
        } else if !eq(&owner, item(&data, "declaration_owner")?) || !eq(&role_value, item(&data, "declaration_role")?) {
            return reject(S::InvalidValue);
        }
        if !source_site_valid(&site)? || !eq(get(&site, "path")?, item(identity, "module_path")?) {
            return reject(S::InvalidValue);
        }
        let argument_sites = field(source, "argument_sites")?.texts.iter().map(pyobj::json).collect::<Py<Vec<_>>>()?;
        if argument_sites.len() != 2 {
            return reject(S::InvalidValue);
        }
        for argument in &argument_sites {
            if !source_site_valid(argument)?
                || !eq(get(argument, "path")?, get(&site, "path")?)
                || tuple_cmp(
                    [item(argument, "line")?, item(argument, "column")?],
                    [item(&site, "line")?, item(&site, "column")?],
                )? == Ordering::Less
                || tuple_cmp(
                    [item(argument, "end_line")?, item(argument, "end_column")?],
                    [item(&site, "end_line")?, item(&site, "end_column")?],
                )? == Ordering::Greater
            {
                return reject(S::InvalidValue);
            }
        }
        let starts = |a: &Json| -> Py<[Json; 2]> { Ok([item(a, "line")?.clone(), item(a, "column")?.clone()]) };
        let (first, second) = (starts(&argument_sites[0])?, starts(&argument_sites[1])?);
        if tuple_cmp([&first[0], &first[1]], [&second[0], &second[1]])? != Ordering::Less {
            return reject(S::InvalidValue);
        }
    }
    if linked_sources != sources.iter().map(|s| r(s, "ref")).collect::<Py<Vec<_>>>()? {
        return reject(S::InvalidRef);
    }
    Ok(None)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_sets` statement for statement")]
pub(super) fn validate_sets<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let sets = records(document, K::Set);
    let operands = records(document, K::SetOperand);
    let mappings = records(document, K::SetFieldMap);
    let lets = let_positions(document)?;
    if !flat(document) {
        let any = !sets.is_empty() || !operands.is_empty() || !mappings.is_empty();
        return if any { reject(S::InvalidRecordKind) } else { Ok(None) };
    }
    let mut operators = Vec::new();
    for operator in records(document, K::Operator) {
        if en_is(operator, "kind", "set_operation")? {
            operators.push(operator);
        }
    }
    if sets.iter().map(|s| r(s, "node")).collect::<Py<Vec<_>>>()?
        != operators.iter().map(|o| r(o, "node")).collect::<Py<Vec<_>>>()?
    {
        return reject(S::InvalidOperator);
    }
    let mut total: i128 = 0;
    for record in &sets {
        total = total.checked_add(int(record, "operand_count")?).ok_or(Raise)?;
    }
    if i128::try_from(operands.len()).ok() != Some(total) {
        return reject(S::InvalidCount);
    }
    let uses_all = records(document, K::Use);
    let properties = records(document, K::RelationalProperty);
    let dependencies = records(document, K::Dependency);
    let mut seen_operands: Vec<&Record> = Vec::new();
    let mut seen_mappings: Vec<&Record> = Vec::new();
    for (operator, record) in operators.iter().zip(&sets) {
        let (node, owner) = (r(record, "node")?, r(operator, "owner")?);
        let kind_is = |literal: &str| en_is(record, "kind", literal);
        let quantifier_is = |literal: &str| en_is(record, "quantifier", literal);
        let count = int(record, "operand_count")?;
        let requires = !(kind_is("union")? && quantifier_is("all")?);
        if !en_in(record, "kind", &["union", "intersect", "except", "recursive_union"])?
            || kind_is("recursive_union")? && (count != 2 || !quantifier_is("distinct")?)
            || !en_in(record, "quantifier", &["all", "distinct"])?
            || count < 2
            || boolean(record, "requires_equivalence")? != requires
            || boolean(record, "full_row_unique")? != quantifier_is("distinct")?
        {
            return reject(S::InvalidOperator);
        }
        let mut result = Vec::new();
        for property in &properties {
            if r(property, "output")? == r(record, "output")? {
                result.push(*property);
            }
        }
        if result.len() != 1 || r(result[0], "owner")? != owner {
            return reject(S::InvalidProperty);
        }
        let fields = rs(result[0], "fields")?;
        let recursive = kind_is("recursive_union")?;
        if recursive && !(2..=9).contains(&fields.len()) {
            return reject(S::InvalidProperty);
        }
        let mut local = Vec::new();
        for operand in &operands {
            if r(operand, "node")? == node {
                local.push(*operand);
            }
        }
        seen_operands.extend(&local);
        if i128::try_from(local.len()).ok() != Some(count)
            || !is_range(local.iter().map(|operand| int(operand, "ordinal")).collect::<Py<Vec<_>>>()?)
        {
            return reject(S::InvalidTopology);
        }
        let uses = local.iter().map(|operand| r(operand, "use")).collect::<Py<Vec<_>>>()?;
        let mut actual_uses = Vec::new();
        for use_record in &uses_all {
            if r(declared.get(r(use_record, "slot")?)?, "consumer")? == node {
                actual_uses.push(r(use_record, "ref")?);
            }
        }
        if uses != actual_uses || uses.iter().collect::<HashSet<_>>().len() != uses.len() {
            return reject(S::InvalidTopology);
        }
        let mut type_keys: Vec<Vec<Json>> = Vec::new();
        for (ordinal, operand) in local.iter().enumerate() {
            let ordinal_i = i128::try_from(ordinal).map_err(|_| Raise)?;
            let use_record = declared.get(r(operand, "use")?)?;
            let producer = declared.get(r(operand, "producer")?)?;
            if !en_is(use_record, "kind", "set_input")?
                || int(declared.get(r(use_record, "slot")?)?, "ordinal")? != ordinal_i
                || r(use_record, "output")? != r(operand, "output")?
                || field(producer, "active_output")?.r#ref != r(operand, "output")?
            {
                return reject(S::InvalidActiveMapping);
            }
            let provided = declared.get(r(producer, "active_property")?)?;
            let input_fields = rs(operand, "fields")?;
            let input_types = rs(operand, "types")?;
            if input_fields.len() != fields.len()
                || input_types.len() != fields.len()
                || input_fields != rs(provided, "fields")?
            {
                return reject(S::InvalidProperty);
            }
            let mut linked = false;
            for dependency in &dependencies {
                if r(dependency, "consumer")? == owner
                    && r(dependency, "target")? == r(operand, "producer")?
                    && int(dependency, "ordinal")? == ordinal_i
                    && en_is(dependency, "evidence_kind", "ProjectResolvedSetOperand")?
                {
                    linked = true;
                    break;
                }
            }
            if !linked {
                return reject(S::InvalidEntry);
            }
            let mut keys: Vec<Json> = Vec::new();
            for (field_ref, cap) in input_fields.iter().zip(input_types) {
                let evidence = declared.at(*cap)?;
                if evidence.kind != K::TypeEquivalence || r(evidence, "field")? != Some(*field_ref) {
                    return reject(S::InvalidRef);
                }
                let data = syntax(evidence, "capability")?;
                if !capability_field_matches(&data, *field_ref, declared, &lets)? {
                    return reject(S::InvalidRef);
                }
                let width = fields.len() / 2;
                let position = keys.len();
                if recursive && ordinal == 0 && (width..2 * width).contains(&position) {
                    // A seed has no incoming edge. Its typed vertex fixes
                    // the key type that the opposite input must provide.
                    if !untyped_none(evidence, &data, declared)? {
                        return reject(S::InvalidValue);
                    }
                    keys.push(keys.get(position - width).ok_or(Raise)?.clone());
                } else {
                    keys.push(type_capability_key(evidence, declared, requires, 0)?);
                }
            }
            type_keys.push(keys);
        }
        let first = type_keys.first().ok_or(Raise)?;
        if recursive && !fields.len().is_multiple_of(2) {
            let distance = declared.at(*fields.last().ok_or(Raise)?)?;
            let Some(Json::Array(kind)) = first.last() else { return reject(S::InvalidValue) };
            if !text(distance, "name")?.is_some_and(|name| is(name, "distance"))
                || !en_is(distance, "nullability", "non_null")?
                || !kind.first().is_some_and(|tag| is_text(tag, "builtin"))
                || !kind.get(1).is_some_and(|name| is_text(name, "Int"))
            {
                return reject(S::InvalidValue);
            }
        }
        if type_keys
            .iter()
            .any(|keys| keys.len() != first.len() || keys.iter().zip(first).any(|(a, b)| !eq_nested(a, b)))
        {
            return reject(S::InvalidValue);
        }
        let mut local_maps = Vec::new();
        for mapping in &mappings {
            if r(mapping, "node")? == node {
                local_maps.push(*mapping);
            }
        }
        seen_mappings.extend(&local_maps);
        if local_maps.len() != fields.len() {
            return reject(S::InvalidProperty);
        }
        let except = kind_is("except")?;
        for (position, image) in local_maps.iter().enumerate() {
            let expected_inputs = local
                .iter()
                .map(|operand| rs(operand, "fields")?.get(position).copied().ok_or(Raise))
                .collect::<Py<Vec<_>>>()?;
            let output = declared.at(fields[position])?;
            let value_uses: &[Option<Ref>] = if except { &uses[..1] } else { &uses };
            let image_inputs = rs(image, "inputs")?;
            if int(image, "position")? != i128::try_from(position).map_err(|_| Raise)?
                || r(image, "output")? != Some(fields[position])
                || image_inputs != expected_inputs.as_slice()
                || rs(image, "membership_uses")?.iter().map(|u| Some(*u)).collect::<Vec<_>>() != uses
                || rs(image, "value_uses")?.iter().map(|u| Some(*u)).collect::<Vec<_>>() != value_uses
                || text(output, "name")? != text(declared.at(*expected_inputs.first().ok_or(Raise)?)?, "name")?
                || r(output, "final_owner")? != owner
            {
                return reject(S::InvalidProperty);
            }
        }
        let origin = declared.get(r(record, "origin")?)?;
        let expected_origin = if quantifier_is("distinct")? {
            "set_quotient"
        } else if kind_is("union")? {
            "set_alternatives"
        } else {
            "set_subset"
        };
        if origin.kind != K::GrainOrigin || r(origin, "operator")? != node || !en_is(origin, "kind", expected_origin)? {
            return reject(S::InvalidGrain);
        }
        if !is_dict(&syntax(record, "span")?) {
            return reject(S::InvalidValue);
        }
    }
    if seen_operands != operands || seen_mappings != mappings {
        return reject(S::InvalidSectionOrder);
    }
    Ok(None)
}

/// `position not in {ref.position for ref in refs}` for a loaded int.
fn position_in(position: &Json, refs: &[Ref]) -> bool {
    int_of(position).is_some_and(|p| refs.iter().any(|r| r.position == p))
}

#[allow(clippy::too_many_lines, reason = "mirrors `_proof_root_valid` statement for statement")]
fn proof_root_valid(
    data: &Json,
    proof: &Record,
    requirement: &Record,
    declared: &Declared<'_>,
    depth: usize,
) -> Py<bool> {
    let depth = deeper(depth)?;
    const SCHEMAS: &[(&str, &[&str])] = &[
        ("ProjectExistingEffectiveOutput", &["owner"]),
        ("ProjectCompletedEffectiveOutput", &["owner"]),
        ("ProjectCompletedSetOutput", &["owner"]),
        ("ProjectSingleMatchProof", &["child", "proof_kind"]),
        ("ProjectRelationshipPath", &["steps"]),
        ("ProjectRelationshipPathStep", &["position", "guarantee"]),
        ("ProjectRefinedMatchBounds", &["base", "maximum", "minimum"]),
        (
            "ProjectDirectionalRelationshipMatchGuarantee",
            &[
                "module",
                "relationship_position",
                "source_endpoint",
                "target_endpoint",
                "maximum",
                "minimum",
                "maximum_evidence",
                "source_matched",
                "target_matched",
            ],
        ),
        ("ProjectJoinCondition", &["mode", "clause"]),
        ("ProjectJoinConditionKeyMatch", &["key_match"]),
        ("ProjectJoinConditionEquality", &["equality"]),
        ("ProjectIROutputCandidateKey", &["key_matches"]),
        ("ProjectRelationLimit", &["owner", "bound", "clause"]),
        ("ProjectIRBinaryJoinOccurrence", &["nodes"]),
        ("ProjectCurrentBinaryJoin", &["nodes"]),
        ("ProjectIRJoinInputUseOccurrence", &["uses"]),
        ("ProjectIRLogicalOperatorOccurrence", &["operator_kind", "premise_nodes"]),
        ("ProjectConcreteNoJoinReplay", &["owner", "mode"]),
        ("ProjectConcreteJoinedAggregation", &["owner", "mode"]),
    ];
    let Json::Object(pairs) = data else { return Ok(false) };
    let Json::Str(kind) = get(data, "kind")? else { return Ok(false) };
    let Some((_, fields)) = SCHEMAS.iter().find(|(name, _)| is(kind, name)) else { return Ok(false) };
    let mut names: Vec<&str> = fields.to_vec();
    names.push("kind");
    if pairs.len() != names.len() || !has_keys(data, &names) {
        return Ok(false);
    }
    let has = |name: &str| pyobj::contains(data, &pyobj::text_value(name));
    let joins = rs(proof, "joins")?;
    for (name, domain) in [("key_match", D::PredicateKeyMatch), ("equality", D::PredicateEquality)] {
        if has(name)? {
            let Some(position) = int_of(item(data, name)?).filter(|p| *p >= 0) else { return Ok(false) };
            let reference = portable_ref(domain, position)?;
            if !declared.contains(reference)
                || !r(declared.at(reference)?, "node")?.is_some_and(|node| joins.contains(&node))
            {
                return Ok(false);
            }
        }
    }
    if has("key_matches")? {
        let Json::Array(values) = item(data, "key_matches")? else { return Ok(false) };
        if values.is_empty() || values.iter().any(|v| !int_of(v).is_some_and(|p| p >= 0)) {
            return Ok(false);
        }
        for value in values {
            let reference = portable_ref(D::PredicateKeyMatch, int_of(value).ok_or(Raise)?)?;
            if !declared.contains(reference)
                || !r(declared.at(reference)?, "node")?.is_some_and(|node| joins.contains(&node))
            {
                return Ok(false);
            }
        }
    }
    if has("owner")? {
        let owner = item(data, "owner")?;
        if int_of(owner).is_none() {
            return Ok(false);
        }
        let mut allowed: Vec<Ref> = rs(proof, "producers")?.to_vec();
        allowed.push(r(requirement, "owner")?.ok_or(Raise)?);
        if !position_in(owner, &allowed) {
            return Ok(false);
        }
    }
    for (key, refs_key) in [("nodes", "joins"), ("uses", "inputs"), ("premise_nodes", "premise_nodes")] {
        if has(key)? {
            let refs = rs(proof, refs_key)?;
            let Json::Array(values) = item(data, key)? else { return Ok(false) };
            if values.iter().any(|v| !position_in(v, refs)) {
                return Ok(false);
            }
        }
    }
    if is(kind, "ProjectSingleMatchProof") {
        let children = rs(proof, "children")?;
        let child = item(data, "child")?;
        let Some(index) =
            int_of(child).filter(|c| *c >= 0).and_then(|c| usize::try_from(c).ok()).filter(|c| *c < children.len())
        else {
            return Ok(false);
        };
        if !eq(&str_or_none(en(declared.at(children[index])?, "kind")?), item(data, "proof_kind")?) {
            return Ok(false);
        }
    }
    for key in ["base", "guarantee"] {
        if has(key)? && !proof_root_valid(item(data, key)?, proof, requirement, declared, depth)? {
            return Ok(false);
        }
    }
    if is(kind, "ProjectRelationshipPath") {
        let Json::Array(steps) = item(data, "steps")? else { return Ok(false) };
        if steps.is_empty() {
            return Ok(false);
        }
        for (position, step) in steps.iter().enumerate() {
            if !proof_root_valid(step, proof, requirement, declared, depth)?
                || !is_text(item(step, "kind")?, "ProjectRelationshipPathStep")
                || !eq(item(step, "position")?, &int_value(i128::try_from(position).map_err(|_| Raise)?))
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_requirements` statement for statement")]
pub(super) fn validate_requirements<'a>(
    document: &'a ProjectQueryBlockIRPureDocument,
    declared: &Declared<'a>,
) -> Check {
    let requirements = records(document, K::Requirement);
    let proofs = records(document, K::Proof);
    let diagnostics = records(document, K::Diagnostic);
    let failures = records(document, K::TerminalInput);
    if !flat(document) {
        let any = !requirements.is_empty() || !proofs.is_empty() || !diagnostics.is_empty() || !failures.is_empty();
        return if any { reject(S::InvalidRecordKind) } else { Ok(None) };
    }
    for diagnostic in &diagnostics {
        if !en_in(diagnostic, "severity", &["warning", "error"])?
            || int(diagnostic, "line")? < 1
            || int(diagnostic, "column")? < 1
        {
            return reject(S::InvalidValue);
        }
        if let Some(path) = &field(diagnostic, "path")?.text {
            let bytes = path.as_surrogatepass_bytes();
            if bytes.starts_with(b"/") || bytes.contains(&b'\\') {
                return reject(S::InvalidValue);
            }
        }
    }
    let mut incoming: HashMap<Option<Ref>, &[Ref]> = HashMap::new();
    for operator in records(document, K::Algebra) {
        incoming.insert(r(operator, "node")?, rs(operator, "inputs")?);
    }
    let incoming_of = |joins: &[Ref]| -> Vec<Ref> {
        joins.iter().flat_map(|node| incoming.get(&Some(*node)).copied().unwrap_or(&[]).iter().copied()).collect()
    };
    let mut roots: Vec<Ref> = Vec::new();
    for requirement in &requirements {
        let Some(owner_ref) = field(requirement, "owner")?.r#ref else { return reject(S::InvalidEntry) };
        let owner = declared.at(owner_ref)?;
        let state_is = |literal: &str| en_is(requirement, "state", literal);
        let represented = boolean(requirement, "represented")?;
        let (joins, inputs, source_proofs) =
            (rs(requirement, "joins")?, rs(requirement, "inputs")?, rs(requirement, "proofs")?);
        roots.extend_from_slice(source_proofs);
        if !en_in(requirement, "state", &["proved", "legal_unproved", "invalid"])?
            || boolean(requirement, "enforcement_required")? != state_is("legal_unproved")?
        {
            return reject(S::InvalidValue);
        }
        if !state_is("invalid")?
            && (!en_in(requirement, "scope", &["direct_binary", "path_hop", "whole_path"])?
                || !en_is(requirement, "unit", "actual_matched_bag_occurrence")?)
        {
            return reject(S::InvalidValue);
        }
        let terminal_owner = en_is(owner, "variant", "terminal")?;
        if represented != (!terminal_owner && !state_is("invalid")?) || state_is("proved")? != !source_proofs.is_empty()
        {
            return reject(S::InvalidEntry);
        }
        if represented {
            if joins.is_empty()
                || (!en_is(requirement, "scope", "whole_path")? && joins.len() != 1)
                || inputs != incoming_of(joins).as_slice()
            {
                return reject(S::InvalidTopology);
            }
            if inputs.len() != 2 * joins.len() || joins.iter().collect::<HashSet<_>>().len() != joins.len() {
                return reject(S::InvalidTopology);
            }
        } else if !joins.is_empty() || !inputs.is_empty() {
            return reject(S::InvalidEntry);
        }
        let diagnostic = field(requirement, "diagnostic")?.r#ref;
        if state_is("proved")? {
            if diagnostic.is_some() {
                return reject(S::InvalidValue);
            }
        } else {
            let invalid = state_is("invalid")?;
            let mismatched = match diagnostic {
                None => true,
                Some(reference) => {
                    let record = declared.at(reference)?;
                    !text(record, "code")?.is_some_and(|code| is(code, if invalid { "PIE-S2338" } else { "PIE-S2337" }))
                        || !en_is(record, "severity", if invalid { "error" } else { "warning" })?
                }
            };
            if mismatched {
                return reject(S::InvalidValue);
            }
        }
        if state_is("invalid")? && !terminal_owner {
            return reject(S::InvalidTerminal);
        }
        for proof_ref in source_proofs {
            if r(declared.at(*proof_ref)?, "requirement")? != r(requirement, "ref")? {
                return reject(S::InvalidRef);
            }
        }
    }
    let mut reached: HashSet<Ref> = HashSet::new();
    let mut pending = roots;
    while let Some(proof_ref) = pending.pop() {
        if !reached.insert(proof_ref) {
            return reject(S::InvalidRef);
        }
        let proof = declared.at(proof_ref)?;
        if proof.kind != K::Proof {
            return reject(S::InvalidRef);
        }
        let requirement = declared.get(r(proof, "requirement")?)?;
        let kind_is = |literal: &str| en_is(proof, "kind", literal);
        let joins = rs(proof, "joins")?;
        if !en_in(
            proof,
            "kind",
            &["relationship", "refinement", "matched_key", "whole_path", "right_limit", "right_global"],
        )? {
            return reject(S::InvalidValue);
        }
        let represented = boolean(requirement, "represented")?;
        if represented {
            let required = rs(requirement, "joins")?;
            if joins.is_empty()
                || joins.iter().any(|node| !required.contains(node))
                || (!kind_is("whole_path")? && joins.len() != 1)
                || rs(proof, "inputs")? != incoming_of(joins).as_slice()
            {
                return reject(S::InvalidTopology);
            }
            if kind_is("whole_path")? && joins != required {
                return reject(S::InvalidTopology);
            }
        } else if !joins.is_empty() || !rs(proof, "inputs")?.is_empty() {
            return reject(S::InvalidTopology);
        }
        let children = rs(proof, "children")?;
        let mut foreign = false;
        if kind_is("whole_path")? == !children.is_empty() {
            for child in children {
                if r(declared.at(*child)?, "requirement")? != r(proof, "requirement")? {
                    foreign = true;
                    break;
                }
            }
        }
        if kind_is("whole_path")? != !children.is_empty() || foreign {
            return reject(S::InvalidRef);
        }
        if !children.is_empty() && represented {
            let mut covered = HashSet::new();
            for child in children {
                covered.extend(rs(declared.at(*child)?, "joins")?.iter().copied());
            }
            if covered != joins.iter().copied().collect() {
                return reject(S::InvalidRef);
            }
        }
        pending.extend_from_slice(children);
        if (kind_is("right_limit")? || kind_is("right_global")?)
            && represented
            && (rs(proof, "producers")?.is_empty() || rs(proof, "premise_nodes")?.is_empty())
        {
            return reject(S::InvalidRef);
        }
        if let Some(first_join) = joins.iter().map(|join| join.position).min()
            && rs(proof, "premise_nodes")?.iter().any(|node| node.position >= first_join)
        {
            return reject(S::InvalidTopology);
        }
        let root_data = field(proof, "roots")?.texts.iter().map(pyobj::json).collect::<Py<Vec<_>>>()?;
        if kind_is("matched_key")? {
            let heads = ["ProjectJoinCondition", "ProjectJoinConditionKeyMatch", "ProjectIROutputCandidateKey"];
            if root_data.len() < 4 {
                return reject(S::InvalidValue);
            }
            let mut kinds = Vec::new();
            for data in &root_data[..3] {
                kinds.push(get(data, "kind")?);
            }
            if !kinds.iter().zip(heads).all(|(kind, head)| is_text(kind, head)) {
                return reject(S::InvalidValue);
            }
            let position = get(&root_data[1], "key_match")?;
            let Some(position) = int_of(position).filter(|p| *p >= 0) else { return reject(S::InvalidValue) };
            let match_ref = portable_ref(D::PredicateKeyMatch, position)?;
            let mismatched = match declared.map.get(&match_ref) {
                None => true,
                Some(found) => 'check: {
                    if !eq(get(&root_data[2], "key_matches")?, &Json::Array(vec![int_value(position)])) {
                        break 'check true;
                    }
                    let mut equalities = Vec::new();
                    for data in &root_data[3..] {
                        equalities.push(get(data, "equality")?.clone());
                    }
                    let positions = rs(found, "equalities")?;
                    if equalities.len() != positions.len()
                        || equalities.iter().zip(positions).any(|(e, p)| !eq_nested(e, &int_value(p.position)))
                    {
                        break 'check true;
                    }
                    for data in &root_data[3..] {
                        if !is_text(get(data, "kind")?, "ProjectJoinConditionEquality") {
                            break 'check true;
                        }
                    }
                    false
                }
            };
            if mismatched {
                return reject(S::InvalidValue);
            }
        }
        let mut valid = !root_data.is_empty();
        if valid {
            for data in &root_data {
                if !proof_root_valid(data, proof, requirement, declared, 0)? {
                    valid = false;
                    break;
                }
            }
        }
        if !valid {
            return reject(S::InvalidValue);
        }
    }
    let proof_refs = proofs.iter().map(|proof| rq(proof, "ref")).collect::<Py<HashSet<_>>>()?;
    if reached != proof_refs {
        return reject(S::InvalidRef);
    }
    let mut coded = HashSet::new();
    for diagnostic in &diagnostics {
        if text(diagnostic, "code")?.is_some_and(|code| is(code, "PIE-S2337") || is(code, "PIE-S2338")) {
            coded.insert(r(diagnostic, "ref")?);
        }
    }
    let mut linked = HashSet::new();
    for requirement in &requirements {
        if let Some(reference) = field(requirement, "diagnostic")?.r#ref {
            linked.insert(Some(reference));
        }
    }
    if coded != linked {
        return reject(S::InvalidRef);
    }
    let dependencies = records(document, K::Dependency);
    let mut observed: Vec<&Record> = Vec::new();
    for owner in records(document, K::OwnerEntry) {
        if !en_is(owner, "variant", "terminal")? {
            continue;
        }
        let owner_ref = r(owner, "ref")?;
        if en_is(owner, "terminal_reason", "invalid_single_match")? {
            let mut found = false;
            for requirement in &requirements {
                if field(requirement, "owner")?.r#ref == owner_ref && en_is(requirement, "state", "invalid")? {
                    found = true;
                    break;
                }
            }
            if !found {
                return reject(S::InvalidTerminal);
            }
        }
        if en_is(owner, "terminal_reason", "active_inputs_ir_non_concrete")? {
            let mut local = Vec::new();
            for failure in &failures {
                if r(failure, "owner")? == owner_ref {
                    local.push(*failure);
                }
            }
            let mut expected = Vec::new();
            for dependency in &dependencies {
                if r(dependency, "consumer")? == owner_ref
                    && en_is(declared.get(r(dependency, "target")?)?, "variant", "terminal")?
                {
                    expected.push(r(dependency, "target")?);
                }
            }
            if expected.is_empty()
                || !is_range(local.iter().map(|failure| int(failure, "ordinal")).collect::<Py<Vec<_>>>()?)
                || local.iter().map(|failure| r(failure, "blocker")).collect::<Py<Vec<_>>>()? != expected
            {
                return reject(S::InvalidTerminal);
            }
            observed.extend(local);
        }
    }
    if observed != failures {
        return reject(S::InvalidTerminal);
    }
    Ok(None)
}
