//! The structural validators: entries, topology, operators, properties,
//! grain, windows and the analysis graph.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::*;

/// Records grouped by their `owner` ref, in first-seen order.
fn grouped_by_owner<'a>(items: &[&'a Record]) -> Py<Vec<Vec<&'a Record>>> {
    let mut order: Vec<Option<Ref>> = Vec::new();
    let mut groups: HashMap<Option<Ref>, Vec<&'a Record>> = HashMap::new();
    for record in items {
        let owner = r(record, "owner")?;
        if !groups.contains_key(&owner) {
            order.push(owner);
        }
        groups.entry(owner).or_default().push(record);
    }
    Ok(order.into_iter().filter_map(|owner| groups.remove(&owner)).collect())
}

fn ints(items: &[&Record], key: &str) -> Py<Vec<i128>> {
    items.iter().map(|record| int(record, key)).collect()
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_entries` statement for statement")]
pub(super) fn validate_entries<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let owners = records(document, K::OwnerEntry);
    let owner_refs = owners.iter().map(|record| rq(record, "ref")).collect::<Py<Vec<_>>>()?;
    let let_owners =
        records(document, K::OwnerLet).into_iter().map(|record| rq(record, "owner")).collect::<Py<Vec<_>>>()?;
    if let_owners.windows(2).any(|pair| pair[1].position <= pair[0].position) {
        return reject(S::InvalidRef);
    }
    let lets = let_positions(document)?;
    let mut identities = HashSet::new();
    for record in &owners {
        identities.insert((
            text(record, "module_path")?,
            field(record, "module_position")?.integer,
            field(record, "declaration_position")?.integer,
            lets.get(&r(record, "ref")?).copied(),
        ));
    }
    if identities.len() != owners.len() {
        return reject(S::InvalidEntry);
    }
    let schedule = rs(&document.records[0], "schedule")?;
    let dependencies = records(document, K::Dependency);
    let mut remaining: HashSet<Ref> = owner_refs.iter().copied().collect();
    let mut indegree: HashMap<Ref, usize> = owner_refs.iter().map(|owner| (*owner, 0)).collect();
    let mut successors: HashMap<Ref, Vec<Ref>> = owner_refs.iter().map(|owner| (*owner, Vec::new())).collect();
    for edge in &dependencies {
        let (consumer, target) = (rq(edge, "consumer")?, rq(edge, "target")?);
        *indegree.get_mut(&consumer).ok_or(Raise)? += 1;
        successors.get_mut(&target).ok_or(Raise)?.push(consumer);
    }
    let mut ready: Vec<Ref> = owner_refs.iter().copied().filter(|owner| indegree.get(owner) == Some(&0)).collect();
    let mut available: HashSet<Ref> = HashSet::new();
    while let Some(owner) = ready.pop() {
        available.insert(owner);
        if !remaining.remove(&owner) {
            return Err(Raise);
        }
        for consumer in successors.get(&owner).ok_or(Raise)? {
            let degree = indegree.get_mut(consumer).ok_or(Raise)?;
            *degree -= 1;
            if *degree == 0 {
                ready.push(*consumer);
            }
        }
    }
    let mut blocked = false;
    for owner in &remaining {
        let record = declared.at(*owner)?;
        if !en_is(record, "variant", "terminal")?
            || !en_is(record, "terminal_reason", "semantic_output_non_concrete")?
            || !en_is(record, "blocker_kind", "ProjectEffectiveOutputTerminal")?
        {
            blocked = true;
            break;
        }
    }
    if schedule.len() != available.len() || schedule.iter().copied().collect::<HashSet<_>>() != available || blocked {
        return Ok(reject_at(S::InvalidEntry, 0, 10));
    }
    let positions: HashMap<Ref, usize> =
        schedule.iter().enumerate().map(|(position, owner)| (*owner, position)).collect();
    for edge in &dependencies {
        let consumer = rq(edge, "consumer")?;
        if available.contains(&consumer) {
            let target = positions.get(&rq(edge, "target")?).ok_or(Raise)?;
            if target >= positions.get(&consumer).ok_or(Raise)? {
                return Ok(reject_at(S::InvalidEntry, 0, 10));
            }
        }
    }
    let flat = flat(document);
    let mut variants = vec!["reused", "rebound", "completed", "terminal"];
    let mut terminal_reasons = vec![
        "semantic_output_non_concrete",
        "active_upstream_ir_non_concrete",
        "active_upstream_row_incompatible",
        "effective_join_input_rebind_unsupported",
    ];
    if flat {
        variants.push("set");
        terminal_reasons.extend(["invalid_single_match", "active_inputs_ir_non_concrete"]);
    }
    for record in &owners {
        let owner_ref = r(record, "ref")?;
        let active_output = field(record, "active_output")?;
        let active_property = field(record, "active_property")?;
        let terminal_reason = field(record, "terminal_reason")?;
        let blocker_kind = field(record, "blocker_kind")?;
        let relation_fields = [
            field(record, "relation_input_owner")?,
            field(record, "relation_input_use")?,
            field(record, "compatibility")?,
        ];
        if !en_in(record, "variant", &variants)?
            || !en_is(record, "namespace", "relation")?
            || !en_in(record, "declaration_kind", &["source", "table", "query"])?
        {
            return reject(S::InvalidEntry);
        }
        let kind_is = |literal: &str| blocker_kind.enumeration.as_ref().is_some_and(|kind| is(kind, literal));
        if en_is(record, "variant", "terminal")? {
            if active_output.tag != T::Absent
                || active_property.tag != T::Absent
                || relation_fields.iter().any(|value| value.tag != T::Absent)
                || terminal_reason.tag != T::Enumeration
                || !terminal_reason
                    .enumeration
                    .as_ref()
                    .is_some_and(|reason| terminal_reasons.iter().any(|t| is(reason, t)))
                || blocker_kind.tag != T::Enumeration
            {
                return reject(S::InvalidTerminal);
            }
            let reason = terminal_reason.enumeration.as_ref().ok_or(Raise)?;
            let blocker_entry = field(record, "blocker_entry")?;
            let blocker_uses = field(record, "blocker_uses")?;
            let valid = if is(reason, "invalid_single_match") || is(reason, "active_inputs_ir_non_concrete") {
                kind_is("tuple") && blocker_entry.tag == T::Absent && blocker_uses.tag == T::Absent
            } else if is(reason, "semantic_output_non_concrete") {
                blocker_entry.tag == T::Absent
                    && blocker_uses.tag == T::Absent
                    && (kind_is("ProjectEffectiveOutputTerminal")
                        || kind_is("ProjectEffectiveOutputCompletionTerminal"))
            } else if is(reason, "active_upstream_ir_non_concrete") {
                blocker_entry.tag == T::Ref
                    && blocker_uses.tag == T::Absent
                    && kind_is("ProjectIRQueryBlockTerminal")
                    && en_is(declared.get(blocker_entry.r#ref)?, "variant", "terminal")?
            } else if is(reason, "active_upstream_row_incompatible") {
                blocker_entry.tag == T::Absent
                    && blocker_uses.tag == T::Absent
                    && kind_is("ProjectIRQueryBlockRowCompatibility")
            } else {
                let mut join_inputs = true;
                if blocker_entry.tag == T::Absent && blocker_uses.tag == T::Refs && kind_is("tuple") {
                    for reference in &blocker_uses.refs {
                        if !en_is(declared.at(*reference)?, "kind", "join_input")? {
                            join_inputs = false;
                            break;
                        }
                    }
                } else {
                    join_inputs = false;
                }
                join_inputs
            };
            if !valid {
                return reject(S::InvalidTerminal);
            }
        } else {
            if active_output.tag != T::Ref
                || active_property.tag != T::Ref
                || terminal_reason.tag != T::Absent
                || blocker_kind.tag != T::Absent
                || field(record, "blocker_entry")?.tag != T::Absent
                || field(record, "blocker_uses")?.tag != T::Absent
            {
                return reject(S::InvalidActiveMapping);
            }
            let property_record = declared.get(active_property.r#ref)?;
            let output_ref = active_output.r#ref;
            if r(property_record, "owner")? != owner_ref
                || r(property_record, "output")? != output_ref
                || field(declared.get(output_ref)?, "row_field")?.tag != T::Absent
            {
                return reject(S::InvalidActiveMapping);
            }
        }
        let present = relation_fields.map(|value| value.tag != T::Absent);
        if present.iter().any(|p| *p) && !present.iter().all(|p| *p) {
            return reject(S::InvalidEntry);
        }
        if present.iter().all(|p| *p) {
            let upstream = relation_fields[0].r#ref;
            let use_ref = relation_fields[1].r#ref;
            if !relation_fields[2].enumeration.as_ref().is_some_and(|value| is(value, "satisfied")) {
                return reject(S::InvalidEntry);
            }
            let upstream_output = field(declared.get(upstream)?, "active_output")?.r#ref;
            let mismatched = match upstream_output {
                None => true,
                Some(_) => {
                    r(declared.get(use_ref)?, "output")? != upstream_output
                        || field(declared.get(use_ref)?, "owner")?.r#ref != owner_ref
                        || !dependencies.iter().try_fold(false, |found, dependency| {
                            Ok::<_, Raise>(
                                found
                                    || (r(dependency, "consumer")? == owner_ref
                                        && r(dependency, "target")? == upstream),
                            )
                        })?
                }
            };
            if mismatched {
                return reject(S::InvalidActiveMapping);
            }
        }
    }
    let mut evidence = vec!["ProjectResolvedModuleRelationReference", "ProjectRelationBindingOccurrence"];
    if flat {
        evidence.push("ProjectResolvedSetOperand");
    }
    let mut by_consumer: HashMap<Option<Ref>, Vec<i128>> = HashMap::new();
    for dependency in &dependencies {
        if !en_in(dependency, "evidence_kind", &evidence)? {
            return reject(S::InvalidEntry);
        }
        by_consumer.entry(r(dependency, "consumer")?).or_default().push(int(dependency, "ordinal")?);
    }
    if by_consumer.values().any(|values| values.windows(2).any(|pair| pair[0] >= pair[1])) {
        return reject(S::InvalidEntry);
    }
    Ok(None)
}

pub(super) fn validate_topology<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let flat = flat(document);
    let stages: &[&str] =
        if flat { &["phase61", "phase62", "phase63", "phase64"] } else { &["phase61", "phase62", "phase63"] };
    for node in records(document, K::Node) {
        if !en_in(node, "stage", stages)? {
            return reject(S::InvalidTopology);
        }
    }
    let output_kinds = [
        "phase61_output",
        "phase62_output",
        "relation_row",
        "query_block_row",
        "query_block_scalar",
        "rebound_auxiliary",
    ];
    for output in records(document, K::Output) {
        if !en_in(output, "kind", &output_kinds)? {
            return reject(S::InvalidTopology);
        }
    }
    let mut use_kinds = vec![
        "join_input",
        "operator_flow",
        "relation_input",
        "let_value",
        "select_value",
        "group_key",
        "satisfying",
        "grouped_order",
        "window_partition",
        "window_order",
        "window_argument",
        "window_default",
    ];
    if flat {
        use_kinds.push("set_input");
    }
    for use_record in records(document, K::Use) {
        if !en_in(use_record, "kind", &use_kinds)? {
            return reject(S::InvalidTopology);
        }
    }
    for output in records(document, K::Output) {
        if !declared.contains(rq(output, "producer")?) {
            return reject(S::InvalidTopology);
        }
    }
    for slot in records(document, K::InputSlot) {
        if !declared.contains(rq(slot, "consumer")?) {
            return reject(S::InvalidTopology);
        }
    }
    for use_record in records(document, K::Use) {
        let output = declared.get(r(use_record, "output")?)?;
        let slot = declared.get(r(use_record, "slot")?)?;
        if output.kind != K::Output || slot.kind != K::InputSlot {
            return reject(S::InvalidTopology);
        }
    }
    Ok(None)
}

pub(super) fn validate_operators<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let operators = records(document, K::Operator);
    let flat = flat(document);
    let mut allowed = vec![
        "relation_input",
        "row_filter",
        "group_aggregate",
        "result_filter",
        "window_evaluation",
        "qualify",
        "final_projection",
        "relation_ordering",
        "limit",
    ];
    let mut provenances = vec!["joined", "no_join_replay", "rebound_historical"];
    if flat {
        allowed.extend(["distinct", "set_operation"]);
        provenances.push("set_operation");
    }
    let mut phase63_nodes = HashSet::new();
    for node in records(document, K::Node) {
        if en_is(node, "stage", "phase63")? {
            phase63_nodes.insert(r(node, "ref")?);
        }
    }
    let operator_nodes = operators.iter().map(|operator| r(operator, "node")).collect::<Py<HashSet<_>>>()?;
    if operator_nodes != phase63_nodes {
        return reject(S::InvalidOperator);
    }
    for operator in &operators {
        let node_ref = r(operator, "node")?;
        let output = declared.get(r(operator, "row_output")?)?;
        if !en_in(operator, "kind", &allowed)?
            || !en_in(operator, "provenance", &provenances)?
            || r(output, "producer")? != node_ref
            || field(output, "row_field")?.tag != T::Absent
            || field(output, "owner")?.r#ref != r(operator, "owner")?
        {
            return reject(S::InvalidOperator);
        }
        if !en_is(operator, "kind", "window_evaluation")?
            && (int(operator, "selected_count")? != 0 || int(operator, "hidden_count")? != 0)
        {
            return reject(S::InvalidOperator);
        }
    }
    for values in grouped_by_owner(&operators)? {
        if !is_range(ints(&values, "ordinal")?) {
            return reject(S::InvalidOperator);
        }
        let kinds = values.iter().map(|record| en(record, "kind")).collect::<Py<Vec<_>>>()?;
        let kind_is = |kind: Option<&PyStr>, literal: &str| kind.is_some_and(|kind| is(kind, literal));
        for (position, kind) in kinds.iter().enumerate() {
            if !kind_is(*kind, "qualify") {
                continue;
            }
            if position + 1 >= kinds.len() || !kind_is(kinds[position + 1], "final_projection") {
                return reject(S::InvalidOperator);
            }
            let windows: Vec<usize> = kinds
                .iter()
                .enumerate()
                .filter(|(_, kind)| kind_is(**kind, "window_evaluation"))
                .map(|(i, _)| i)
                .collect();
            if !windows.is_empty() && (position == 0 || windows != [position - 1]) {
                return reject(S::InvalidOperator);
            }
        }
    }
    Ok(None)
}

fn local_refs(document: &ProjectQueryBlockIRPureDocument, kind: K, property_ref: Option<Ref>) -> Py<Vec<Ref>> {
    let mut found = Vec::new();
    for record in records(document, kind) {
        if r(record, "property")? == property_ref {
            found.push(rq(record, "ref")?);
        }
    }
    Ok(found)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_properties` statement for statement")]
pub(super) fn validate_properties<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let properties = records(document, K::RelationalProperty);
    let flat = flat(document);
    for values in grouped_by_owner(&properties)? {
        if !is_range(ints(&values, "ordinal")?) {
            return reject(S::InvalidProperty);
        }
    }
    let mut source_kinds = vec![
        "ProjectIROutputFieldOccurrence",
        "ProjectJoinedRowFieldSemantics",
        "ProjectJoinedStageOutputOccurrence",
        "ProjectSelectedWindowResultBinding",
        "ProjectNoJoinGroupedOutput",
        "ProjectModuleWindowOutputFact",
        "ProjectCompletedOutputField",
        "ProjectIRRowField",
        "ProjectIRStageRowField",
    ];
    let mut grain_states = vec!["factorized", "global"];
    if flat {
        source_kinds.extend(["ProjectIRJoinedRowField", "ProjectCompletedSetOutputField"]);
        grain_states.push("unknown");
    }
    for property in &properties {
        let property_ref = r(property, "ref")?;
        let owner_ref = r(property, "owner")?;
        let output_ref = r(property, "output")?;
        if field(declared.get(output_ref)?, "owner")?.r#ref != owner_ref || !en_is(property, "multiplicity", "bag")? {
            return reject(S::InvalidProperty);
        }
        for (kind, key) in [
            (K::RowField, "fields"),
            (K::ValueClass, "value_classes"),
            (K::CandidateKey, "candidate_keys"),
            (K::ValueFd, "value_fds"),
        ] {
            if rs(property, key)? != local_refs(document, kind, property_ref)?.as_slice() {
                return reject(S::InvalidProperty);
            }
        }
        if rs(property, "fd_index_universe")? != rs(property, "value_classes")?
            || rs(property, "fd_index_facts")? != rs(property, "value_fds")?
        {
            return reject(S::InvalidProperty);
        }
        let fields = rs(property, "fields")?;
        let field_records = fields.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        if !is_range(ints(&field_records, "field_position")?) {
            return reject(S::InvalidProperty);
        }
        for field_record in &field_records {
            if !en_in(field_record, "nullability", &["non_null", "nullable", "unknown"])?
                || !en_in(
                    field_record,
                    "provenance",
                    &[
                        "source_field",
                        "direct_projection",
                        "derived_expression",
                        "let_derived",
                        "expression",
                        "aggregate",
                        "unknown",
                        "absent",
                    ],
                )?
                || !en_in(field_record, "semantic_source_kind", &source_kinds)?
            {
                return reject(S::InvalidProperty);
            }
            if !rs(field_record, "nulling_joins")?.is_empty() && !en_is(field_record, "nullability", "nullable")? {
                return reject(S::InvalidProperty);
            }
            let finals = [
                field(field_record, "final_owner")?,
                field(field_record, "final_kind")?,
                field(field_record, "final_position")?,
                field(field_record, "final_name")?,
            ];
            let present = finals.map(|value| value.tag != T::Absent);
            let final_kind_is = |literal: &str| finals[1].enumeration.as_ref().is_some_and(|kind| is(kind, literal));
            if flat {
                let mut canonical = Vec::new();
                for operator in records(document, K::Operator) {
                    if r(operator, "row_output")? == output_ref
                        && en_in(operator, "kind", &["final_projection", "set_operation"])?
                    {
                        canonical.push(operator);
                    }
                }
                if let Some(first) = canonical.first()
                    && (canonical.len() != 1
                        || !present.iter().all(|p| *p)
                        || !final_kind_is("relation_output")
                        || r(first, "owner")? != owner_ref
                        || r(first, "node")? != r(declared.get(output_ref)?, "producer")?)
                {
                    return reject(S::InvalidProperty);
                }
            }
            if present.iter().any(|p| *p) && !present.iter().all(|p| *p) {
                return reject(S::InvalidProperty);
            }
            if present.iter().all(|p| *p)
                && (finals[0].r#ref != owner_ref
                    || !(final_kind_is("shape_field")
                        || final_kind_is("source_field")
                        || final_kind_is("relation_output"))
                    || finals[2].integer != field(field_record, "field_position")?.integer
                    || finals[3].text.as_ref() != text(field_record, "name")?)
            {
                return reject(S::InvalidProperty);
            }
        }
        for class_ref in rs(property, "value_classes")? {
            let value_class = declared.at(*class_ref)?;
            if r(value_class, "property")? != property_ref
                || rs(value_class, "members")?.iter().any(|member| !fields.contains(member))
            {
                return reject(S::InvalidProperty);
            }
        }
        let classes = rs(property, "value_classes")?;
        for key in ["candidate_keys", "value_fds"] {
            for item_ref in rs(property, key)? {
                let item = declared.at(*item_ref)?;
                if r(item, "property")? != property_ref
                    || !en_in(item, "strength", &["strict", "lax"])?
                    || rs(item, "determinants")?.iter().any(|reference| !classes.contains(reference))
                {
                    return reject(S::InvalidProperty);
                }
                if item.kind == K::ValueFd
                    && rs(item, "dependents")?.iter().any(|reference| !classes.contains(reference))
                {
                    return reject(S::InvalidProperty);
                }
            }
        }
        let ordering_absent = en_is(property, "ordering_kind", "absent")?;
        if ordering_absent != (field(property, "order_directions")?.tag == T::Absent) {
            return reject(S::InvalidProperty);
        }
        if !en_in(property, "ordering_kind", &["absent", "historical", "relation"])? {
            return reject(S::InvalidProperty);
        }
        if ens(property, "order_directions")?.iter().any(|direction| !(is(direction, "asc") || is(direction, "desc"))) {
            return reject(S::InvalidProperty);
        }
        if !en_in(property, "grain_state", &grain_states)? {
            return reject(S::InvalidProperty);
        }
        for key in ["determinism", "error_behavior", "side_effects", "evaluation_count"] {
            if !en_is(property, key, "unknown")? {
                return reject(S::InvalidProperty);
            }
        }
    }
    Ok(None)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_grain` statement for statement")]
pub(super) fn validate_grain<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let flat = flat(document);
    for factor in records(document, K::GrainFactor) {
        let properties = declared.get(r(factor, "property")?)?;
        let factor_ref = rq(factor, "ref")?;
        if !rs(properties, "grain_factors")?.contains(&factor_ref) {
            return reject(S::InvalidGrain);
        }
        if boolean(factor, "active")? != rs(properties, "active_grain_factors")?.contains(&factor_ref) {
            return reject(S::InvalidGrain);
        }
        let join = en_is(factor, "use_kind", "join")?;
        if join != (field(factor, "introduction_use")?.tag == T::Ref)
            || !en_in(factor, "use_kind", &["direct", "join"])?
        {
            return reject(S::InvalidGrain);
        }
        let kinds: &[&str] = if flat {
            &["source_domain", "group_domain", "distinct_domain", "set_domain", "relation_domain"]
        } else {
            &["source_domain", "group_domain"]
        };
        if !en_in(factor, "kind", kinds)?
            || field(factor, "owner")?.tag != T::Ref
            || en_is(factor, "kind", "group_domain")? != (field(factor, "operator")?.tag == T::Ref)
            || (en_is(factor, "use_kind", "direct")? && field(factor, "nulling_joins")?.tag != T::Absent)
        {
            return reject(S::InvalidGrain);
        }
    }
    for dependency in records(document, K::GrainDependency) {
        let local: HashSet<Ref> =
            rs(declared.get(r(dependency, "property")?)?, "grain_factors")?.iter().copied().collect();
        let determinants = rs(dependency, "determinants")?;
        let dependents = rs(dependency, "dependents")?;
        if determinants.is_empty()
            || dependents.is_empty()
            || !determinants.iter().chain(dependents).all(|reference| local.contains(reference))
            || determinants.iter().any(|reference| dependents.contains(reference))
        {
            return reject(S::InvalidGrain);
        }
    }
    let operators = records(document, K::Operator);
    for origin in records(document, K::GrainOrigin) {
        let kind = en(origin, "kind")?;
        let kind_is = |literal: &str| kind.is_some_and(|kind| is(kind, literal));
        let factor_refs = rs(origin, "factors")?;
        if kind_is("grouped_result") {
            if factor_refs.is_empty() {
                return reject(S::InvalidGrain);
            }
            for reference in factor_refs {
                let factor = declared.at(*reference)?;
                if !en_is(factor, "kind", "group_domain")? || field(factor, "operator")?.r#ref != r(origin, "operator")?
                {
                    return reject(S::InvalidGrain);
                }
            }
        } else if kind_is("global_aggregate") {
            if !factor_refs.is_empty() {
                return reject(S::InvalidGrain);
            }
        } else if (kind_is("set_alternatives") || kind_is("set_quotient") || kind_is("set_subset")) && flat {
            if kind_is("set_subset") && !factor_refs.is_empty() {
                return reject(S::InvalidGrain);
            }
            for reference in factor_refs {
                if !en_is(declared.at(*reference)?, "kind", "set_domain")? {
                    return reject(S::InvalidGrain);
                }
            }
        } else if kind_is("distinct_quotient") && flat {
            for reference in factor_refs {
                if !en_is(declared.at(*reference)?, "kind", "distinct_domain")? {
                    return reject(S::InvalidGrain);
                }
            }
        } else {
            return reject(S::InvalidGrain);
        }
        let expected = if kind_is("distinct_quotient") {
            "distinct"
        } else if kind.is_some_and(|kind| kind.as_surrogatepass_bytes().starts_with(b"set_")) {
            "set_operation"
        } else {
            "group_aggregate"
        };
        let mut matching = 0;
        for operator in &operators {
            if r(operator, "node")? == r(origin, "operator")? && en_is(operator, "kind", expected)? {
                matching += 1;
            }
        }
        if matching != 1 {
            return reject(S::InvalidGrain);
        }
    }
    let all_origins =
        records(document, K::GrainOrigin).into_iter().map(|origin| rq(origin, "ref")).collect::<Py<Vec<_>>>()?;
    for properties in records(document, K::RelationalProperty) {
        for reference in rs(properties, "grain_factors")? {
            if r(declared.at(*reference)?, "property")? != r(properties, "ref")? {
                return reject(S::InvalidGrain);
            }
        }
        if en_is(properties, "grain_state", "global")? && !rs(properties, "active_grain_factors")?.is_empty() {
            return reject(S::InvalidGrain);
        }
        let origins = rs(properties, "grain_origins")?;
        if !origins.is_empty() && origins != all_origins.as_slice() {
            return reject(S::InvalidGrain);
        }
    }
    Ok(None)
}

pub(super) fn validate_windows<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let selected = records(document, K::WindowSelected);
    let hidden = records(document, K::WindowHidden);
    for operator in records(document, K::Operator) {
        let operator_ref = r(operator, "ref")?;
        let mut selected_for = Vec::new();
        for record in &selected {
            if r(record, "operator")? == operator_ref {
                selected_for.push(*record);
            }
        }
        let mut hidden_for = Vec::new();
        for record in &hidden {
            if r(record, "operator")? == operator_ref {
                hidden_for.push(*record);
            }
        }
        let count = |n: usize| i128::try_from(n).map_err(|_| Raise);
        if count(selected_for.len())? != int(operator, "selected_count")?
            || count(hidden_for.len())? != int(operator, "hidden_count")?
            || !is_range(ints(&selected_for, "ordinal")?)
            || !is_range(ints(&hidden_for, "ordinal")?)
        {
            return reject(S::InvalidWindow);
        }
        if (!selected_for.is_empty() || !hidden_for.is_empty()) && !en_is(operator, "kind", "window_evaluation")? {
            return reject(S::InvalidWindow);
        }
    }
    let value_classes = records(document, K::ValueClass);
    for record in &selected {
        let owner_ref = r(record, "owner")?;
        let row_field_ref = r(record, "row_field")?;
        let output = declared.get(r(record, "output")?)?;
        let row_field = declared.get(row_field_ref)?;
        if !en_is(output, "kind", "query_block_scalar")?
            || !en_in(record, "evidence_kind", &["ProjectConcreteWindowComputation", "ProjectModuleWindowOutputFact"])?
            || field(output, "owner")?.r#ref != owner_ref
            || field(output, "row_field")?.r#ref != row_field_ref
            || r(declared.get(r(row_field, "property")?)?, "owner")? != owner_ref
        {
            return reject(S::InvalidWindow);
        }
        let mut singleton = false;
        for value_class in &value_classes {
            if r(value_class, "property")? == r(row_field, "property")?
                && row_field_ref.is_some_and(|reference| rs(value_class, "members").is_ok_and(|m| m == [reference]))
            {
                singleton = true;
                break;
            }
        }
        if !singleton {
            return reject(S::InvalidWindow);
        }
    }
    for record in &hidden {
        if !en_in(
            record,
            "evidence_kind",
            &["ProjectConcreteWindowComputation", "ProjectNoJoinHiddenWindowComputation"],
        )? {
            return reject(S::InvalidWindow);
        }
    }
    let selected_outputs = selected.iter().map(|record| r(record, "output")).collect::<Py<Vec<_>>>()?;
    for output in records(document, K::Output) {
        if !en_is(output, "kind", "query_block_scalar")? {
            continue;
        }
        let row_field = declared.get(field(output, "row_field")?.r#ref)?;
        let is_final = field(row_field, "final_owner")?.tag == T::Ref;
        if selected_outputs.contains(&r(output, "ref")?) == is_final {
            return reject(S::InvalidWindow);
        }
    }
    Ok(None)
}

/// Node refs, their topological order and each node's reachable refs.
type Graph = (Vec<Ref>, Vec<Ref>, Vec<Vec<Ref>>);

/// `_graph`: node refs, a deterministic topological order and each node's
/// reachable set; `None` for a use outside the nodes or a cycle.
fn graph<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Py<Option<Graph>> {
    let nodes = records(document, K::Node).into_iter().map(|record| rq(record, "ref")).collect::<Py<Vec<_>>>()?;
    let positions: HashMap<Ref, usize> = nodes.iter().enumerate().map(|(position, node)| (*node, position)).collect();
    let mut successors: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut indegree = vec![0_usize; nodes.len()];
    for use_record in records(document, K::Use) {
        let output = declared.get(r(use_record, "output")?)?;
        let slot = declared.get(r(use_record, "slot")?)?;
        let producer = r(output, "producer")?.and_then(|p| positions.get(&p).copied());
        let consumer = r(slot, "consumer")?.and_then(|c| positions.get(&c).copied());
        let (Some(producer), Some(consumer)) = (producer, consumer) else { return Ok(None) };
        successors[producer].push(consumer);
        indegree[consumer] += 1;
    }
    let mut ready = BinaryHeap::new();
    for (position, (node, degree)) in nodes.iter().zip(&indegree).enumerate() {
        if *degree == 0 {
            ready.push(Reverse((node.position, position)));
        }
    }
    let mut order = Vec::new();
    while let Some(Reverse((_, position))) = ready.pop() {
        order.push(nodes[position]);
        for target in &successors[position] {
            indegree[*target] -= 1;
            if indegree[*target] == 0 {
                ready.push(Reverse((nodes[*target].position, *target)));
            }
        }
    }
    if order.len() != nodes.len() {
        return Ok(None);
    }
    let mut reachability = Vec::with_capacity(nodes.len());
    for start in &successors {
        let mut seen = vec![false; nodes.len()];
        let mut pending = start.clone();
        while let Some(position) = pending.pop() {
            if seen[position] {
                continue;
            }
            seen[position] = true;
            pending.extend(&successors[position]);
        }
        reachability.push(nodes.iter().zip(&seen).filter(|(_, s)| **s).map(|(node, _)| *node).collect());
    }
    Ok(Some((nodes, order, reachability)))
}

pub(super) fn validate_analysis<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let outputs = records(document, K::Output);
    let uses = records(document, K::Use);
    let reverse = records(document, K::AnalysisReverseUse);
    if reverse.len() != outputs.len() {
        return reject(S::InvalidAnalysis);
    }
    for (output, analysis) in outputs.iter().zip(&reverse) {
        let output_ref = r(output, "ref")?;
        let mut expected_uses = Vec::new();
        for use_record in &uses {
            if r(use_record, "output")? == output_ref {
                expected_uses.push(rq(use_record, "ref")?);
            }
        }
        if r(analysis, "output")? != output_ref || rs(analysis, "uses")? != expected_uses.as_slice() {
            return reject(S::InvalidAnalysis);
        }
    }
    let Some((nodes, expected_order, expected_reachability)) = graph(document, declared)? else {
        return reject(S::InvalidAnalysis);
    };
    let topological = records(document, K::AnalysisTopological);
    if topological.len() != expected_order.len() {
        return reject(S::InvalidAnalysis);
    }
    for (position, (record, node)) in topological.iter().zip(&expected_order).enumerate() {
        if i128::try_from(position).ok() != Some(int(record, "position")?) || r(record, "node")? != Some(*node) {
            return reject(S::InvalidAnalysis);
        }
    }
    let reachability = records(document, K::AnalysisReachability);
    if reachability.len() != nodes.len() {
        return reject(S::InvalidAnalysis);
    }
    for ((record, node), reachable) in reachability.iter().zip(&nodes).zip(&expected_reachability) {
        if r(record, "source")? != Some(*node) || rs(record, "reachable")? != reachable.as_slice() {
            return reject(S::InvalidAnalysis);
        }
    }
    Ok(None)
}
