//! The syntax-replaying validators: relationship predicates, inter-JOIN
//! ANY filters, scalar ANY scopes and predicate ANY binding images. Each
//! Python helper raises on lost authority; every raise is one `Raise`.

use std::collections::{HashMap, HashSet};

use pyvalue::json::{Key, Value as Json};

use super::*;
use crate::pyobj::{self, contains, eq, eq_nested, get, get_is, index, int_value, is_dict, is_text, item, need};

const RECURSION_BUDGET: usize = 900;

fn deeper(depth: usize) -> Py<usize> {
    if depth >= RECURSION_BUDGET { Err(Raise) } else { Ok(depth + 1) }
}

/// `value in {literals}`: hashing a list or dict raises.
fn in_set(value: &Json, literals: &[&str]) -> Py<bool> {
    if matches!(value, Json::Array(_) | Json::Object(_)) {
        return Err(Raise);
    }
    Ok(literals.iter().any(|literal| is_text(value, literal)))
}

/// py: `_keeps_key_distinctions`: `pietto.semantic.join_fanout.keeps_key_distinctions`, restated
/// so this evaluator stays standard-library only: one type but `Any`, Int with Decimal, or Date
/// with Timestamp.
fn _keeps_key_distinctions(left: Option<&Json>, right: Option<&Json>) -> Py<bool> {
    let null = Json::Null;
    let (left, right) = (left.unwrap_or(&null), right.unwrap_or(&null));
    if matches!(left, Json::Null) || is_text(left, "Any") {
        return Ok(false);
    }
    if eq(left, right) {
        return Ok(true);
    }
    // `{left, right}` hashes both.
    if [left, right].iter().any(|value| matches!(value, Json::Array(_) | Json::Object(_))) {
        return Err(pyobj::Raise);
    }
    let pair = |a: &str, b: &str| (is_text(left, a) && is_text(right, b)) || (is_text(left, b) && is_text(right, a));
    Ok(pair("Int", "Decimal") || pair("Date", "Timestamp"))
}

fn str_of(text: Option<&PyStr>) -> Json {
    text.map_or(Json::Null, |t| Json::Str(t.clone()))
}

/// `conjuncts`: the `and` operands, left to right.
fn conjuncts(value: &Json) -> Py<Vec<&Json>> {
    let mut found = Vec::new();
    conjuncts_into(value, 0, &mut found)?;
    Ok(found)
}

fn conjuncts_into<'a>(value: &'a Json, depth: usize, found: &mut Vec<&'a Json>) -> Py<()> {
    let depth = deeper(depth)?;
    if get_is(value, "node", "BinaryExpr")? && get_is(value, "operator", "and")? {
        conjuncts_into(item(value, "left")?, depth, found)?;
        conjuncts_into(item(value, "right")?, depth, found)
    } else {
        found.push(value);
        Ok(())
    }
}

/// `strip(value, spans)`: drop `occurrence` keys (and `span` keys).
fn strip(value: &Json, spans: bool, depth: usize) -> Py<Json> {
    let depth = deeper(depth)?;
    Ok(match value {
        Json::Array(items) => Json::Array(items.iter().map(|v| strip(v, spans, depth)).collect::<Py<_>>()?),
        Json::Object(pairs) => Json::Object(
            pairs
                .iter()
                .filter(|(k, _)| !matches!(k, Key::Str(k) if is(k, "occurrence") || (spans && is(k, "span"))))
                .map(|(k, v)| Ok((k.clone(), strip(v, spans, depth)?)))
                .collect::<Py<_>>()?,
        ),
        other => other.clone(),
    })
}

/// A Python dict keyed by hashable loaded values.
struct Names(Vec<(Json, Json)>);

impl Names {
    fn find(&self, key: &Json) -> Py<Option<&Json>> {
        if matches!(key, Json::Array(_) | Json::Object(_)) {
            return Err(Raise);
        }
        Ok(self.0.iter().find(|(k, _)| eq_nested(k, key)).map(|(_, v)| v))
    }

    fn insert(&mut self, key: Json, value: Json) -> Py<()> {
        if matches!(key, Json::Array(_) | Json::Object(_)) {
            return Err(Raise);
        }
        match self.0.iter_mut().find(|(k, _)| eq_nested(k, &key)) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key, value)),
        }
        Ok(())
    }
}

/// `value[1:]` unpacked into a list (`*value[1:]`).
fn rest(value: &Json) -> Py<Vec<Json>> {
    match value {
        Json::Array(items) => Ok(items.iter().skip(1).cloned().collect()),
        Json::Str(_) => Ok(pyobj::iterate(value)?.into_iter().skip(1).map(std::borrow::Cow::into_owned).collect()),
        _ => Err(Raise),
    }
}

/// `substituted(value, names)`: drop spans and rename dotted heads.
fn substituted(value: &Json, names: &Names, depth: usize) -> Py<Json> {
    let depth = deeper(depth)?;
    match value {
        Json::Array(items) => Ok(Json::Array(items.iter().map(|v| substituted(v, names, depth)).collect::<Py<_>>()?)),
        Json::Object(pairs) => {
            let mut result: Vec<(Key, Json)> = pairs
                .iter()
                .filter(|(k, _)| !matches!(k, Key::Str(k) if is(k, "span")))
                .map(|(k, v)| Ok((k.clone(), substituted(v, names, depth)?)))
                .collect::<Py<_>>()?;
            let object = Json::Object(result.clone());
            if get_is(&object, "node", "DottedNameExpr")? {
                let parts = item(&object, "parts")?;
                let head = index(parts, 0)?;
                if let Some(renamed) = names.find(&head)? {
                    let mut replaced = vec![renamed.clone()];
                    replaced.extend(rest(parts)?);
                    for (k, v) in &mut result {
                        if matches!(k, Key::Str(k) if is(k, "parts")) {
                            *v = Json::Array(replaced.clone());
                        }
                    }
                }
            }
            Ok(Json::Object(result))
        }
        other => Ok(other.clone()),
    }
}

/// `mandatory(value)`: the top-level dotted `==` conjuncts.
fn mandatory(value: &Json) -> Py<Vec<&Json>> {
    let mut found = Vec::new();
    for part in conjuncts(value)? {
        if get_is(part, "node", "ComparisonExpr")? && get_is(part, "operator", "==")? {
            let left = get(item(part, "left")?, "node")?;
            let right = get(item(part, "right")?, "node")?;
            if eq(left, right) && is_text(right, "DottedNameExpr") {
                found.push(part);
            }
        }
    }
    Ok(found)
}

fn eq_seq(a: &[&Json], b: &[Json]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| eq_nested(x, y))
}

/// `normalized_copy`: the normalized syntax is the authored one with each
/// call replaced by its expansion, in order.
fn normalized_copy(before: &Json, after: &Json, calls: &[(Json, Json)], cursor: &mut usize, depth: usize) -> Py<()> {
    let depth = deeper(depth)?;
    if let Some((original, expanded)) = calls.get(*cursor)
        && eq(before, original)
    {
        need(eq(after, expanded))?;
        *cursor += 1;
        return Ok(());
    }
    need(std::mem::discriminant(before) == std::mem::discriminant(after))?;
    match (before, after) {
        (Json::Object(left), Json::Object(right)) => {
            need(pyobj::keys(left) == pyobj::keys(right))?;
            for key in pyobj::keys(left) {
                normalized_copy(pyobj::item_by(before, key)?, pyobj::item_by(after, key)?, calls, cursor, depth)?;
            }
            Ok(())
        }
        (Json::Array(left), Json::Array(right)) => {
            need(left.len() == right.len())?;
            left.iter().zip(right).try_for_each(|(l, r)| normalized_copy(l, r, calls, cursor, depth))
        }
        _ => need(eq(before, after)),
    }
}

fn dict_syntax(record: &Record, key: &str) -> Py<Json> {
    let value = syntax(record, key)?;
    need(is_dict(&value))?;
    Ok(value)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_predicates` statement for statement")]
pub(super) fn validate_predicates<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let expressions = records(document, K::PredicateExpression);
    let calls = records(document, K::PredicateCall);
    let arguments = records(document, K::PredicateArgument);
    let joins = records(document, K::PredicateJoin);
    let equalities = records(document, K::PredicateEquality);
    let keys = records(document, K::PredicateInputKey);
    let matches = records(document, K::PredicateKeyMatch);
    if [&expressions, &calls, &arguments, &joins, &equalities, &keys, &matches].iter().all(|v| v.is_empty()) {
        return Ok(None);
    }
    let mut retained: Vec<&Record> = Vec::new();
    let mut ordinals: HashMap<Option<Ref>, Vec<i128>> = HashMap::new();
    let mut argument_cursor = 0_usize;
    for expression in &expressions {
        let owner = r(expression, "owner")?;
        let authored = dict_syntax(expression, "authored")?;
        let normalized = dict_syntax(expression, "normalized")?;
        let context = dict_syntax(expression, "context")?;
        let role = en(expression, "role")?;
        let role_is = |literal: &str| role.is_some_and(|role| is(role, literal));
        let expected_node =
            [("on", "JoinOnClause"), ("where", "WhereClause"), ("select", "SelectItem"), ("let", "LetBinding")]
                .iter()
                .find(|(name, _)| role_is(name))
                .map_or(Json::Null, |(_, node)| pyobj::text_value(node));
        need(eq(get(&context, "node")?, &expected_node))?;
        need(eq(item(&context, "expression")?, &authored))?;
        let local = rs(expression, "calls")?.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        retained.extend(&local);
        let mut call_data: Vec<(Json, Json)> = Vec::new();
        for call in &local {
            need(r(call, "expression")? == r(expression, "ref")?)?;
            ordinals.entry(owner).or_default().push(int(call, "ordinal")?);
            let original = dict_syntax(call, "call")?;
            let template = dict_syntax(call, "template")?;
            let expanded = dict_syntax(call, "expanded")?;
            need(get_is(&original, "node", "CallExpr")? && get_is(&template, "node", "RelationshipTemplate")?)?;
            let shapes = field(call, "shapes")?.texts.iter().map(pyobj::json).collect::<Py<Vec<_>>>()?;
            let parameters = item(&template, "parameters")?;
            need(
                pyobj::len(parameters)? == shapes.len() && shapes.len() == pyobj::len(item(&original, "arguments")?)?,
            )?;
            let mut names = Names(Vec::new());
            let parameter_items = pyobj::iterate(parameters)?;
            let actual_items = pyobj::iterate(item(&original, "arguments")?)?;
            for (i, ((parameter, shape), actual)) in parameter_items.iter().zip(&shapes).zip(&actual_items).enumerate()
            {
                let argument = arguments.get(argument_cursor).ok_or(Raise)?;
                argument_cursor += 1;
                need(
                    r(argument, "call")? == r(call, "ref")?
                        && int(argument, "ordinal")? == i128::try_from(i).map_err(|_| Raise)?,
                )?;
                need(
                    eq(&dict_syntax(argument, "parameter")?, parameter)
                        && eq(&dict_syntax(argument, "shape")?, shape)
                        && eq(&dict_syntax(argument, "argument")?, actual),
                )?;
                let occurrence = dict_syntax(argument, "occurrence")?;
                let relation = dict_syntax(argument, "relation")?;
                let binding = int(argument, "binding")?;
                need(binding >= 0 && get_is(actual, "node", "NameExpr")?)?;
                let name = item(actual, "name")?;
                if get_is(&occurrence, "node", "FromClause")? {
                    need(
                        binding == 0
                            && eq(
                                name,
                                pyobj::or(get(&occurrence, "binding_name")?, || item(&occurrence, "source_name"))?,
                            ),
                    )?;
                } else if get_is(&occurrence, "node", "AnyExpr")? {
                    need(binding == 0 && eq(name, item(&occurrence, "binding_name")?))?;
                } else {
                    need(
                        get_is(&occurrence, "node", "JoinClause")?
                            && binding > 0
                            && eq(name, item(&occurrence, "target_binding_name")?),
                    )?;
                }
                let target = declared.get(r(argument, "target")?)?;
                need(eq(item(&relation, "name")?, &str_of(text(target, "declared_name")?)))?;
                need(eq(item(item(&relation, "span")?, "path")?, &str_of(text(target, "module_path")?)))?;
                names.insert(item(parameter, "name")?.clone(), item(actual, "name")?.clone())?;
            }
            need(eq(&substituted(item(&template, "body")?, &names, 0)?, &strip(&expanded, true, 0)?))?;
            let required = field(call, "mandatory")?.texts.iter().map(pyobj::json).collect::<Py<Vec<_>>>()?;
            let expected = if (role_is("on") || role_is("where"))
                && conjuncts(&authored)?.iter().any(|part| eq_nested(part, &original))
            {
                mandatory(&expanded)?
            } else {
                Vec::new()
            };
            need(eq_seq(&expected, &required))?;
            call_data.push((original, expanded));
        }
        let mut cursor = 0;
        normalized_copy(&authored, &normalized, &call_data, &mut cursor, 0)?;
        need(cursor == call_data.len())?;
    }
    need(retained == calls && argument_cursor == arguments.len())?;
    need(ordinals.values().all(|values| is_range(values.iter().copied())))?;
    let mut represented_on = Vec::new();
    for expression in &expressions {
        if en_is(expression, "role", "on")? && !en_is(declared.get(r(expression, "owner")?)?, "variant", "terminal")? {
            represented_on.push(r(expression, "ref")?);
        }
    }
    let mut observed_on = Vec::new();
    for join in &joins {
        if let Some(reference) = r(join, "expression")? {
            observed_on.push(Some(reference));
        }
    }
    need(
        observed_on.len() == represented_on.len()
            && observed_on.iter().collect::<HashSet<_>>() == represented_on.iter().collect::<HashSet<_>>(),
    )?;
    let positions = joins.iter().map(|join| Ok(rq(join, "node")?.position)).collect::<Py<Vec<_>>>()?;
    need(positions.windows(2).all(|pair| pair[0] < pair[1]))?;
    let (mut equality_cursor, mut key_cursor, mut match_cursor) = (0_usize, 0_i128, 0_usize);
    let mut conditions: HashMap<Option<Ref>, &Record> = HashMap::new();
    for condition in records(document, K::Condition) {
        conditions.insert(r(condition, "node")?, condition);
    }
    let mut algebra: HashMap<Option<Ref>, &Record> = HashMap::new();
    for operator in records(document, K::Algebra) {
        algebra.insert(r(operator, "node")?, operator);
    }
    for join in &joins {
        let node = r(join, "node")?;
        need(algebra.contains_key(&node) && conditions.contains_key(&node))?;
        let (condition, operator) = (conditions[&node], algebra[&node]);
        let join_expression = r(join, "expression")?;
        let (normalized, local_calls) = match join_expression {
            None => (dict_syntax(condition, "expression")?, Vec::new()),
            Some(reference) => {
                let expression = declared.at(reference)?;
                need(r(expression, "owner")? == r(operator, "owner")?)?;
                need(en_is(expression, "role", "on")?)?;
                let normalized = dict_syntax(expression, "normalized")?;
                need(eq(&strip(&normalized, false, 0)?, &dict_syntax(condition, "expression")?))?;
                let local_calls =
                    rs(expression, "calls")?.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
                (normalized, local_calls)
            }
        };
        let references = field(condition, "references")?.texts.iter().map(pyobj::json).collect::<Py<Vec<_>>>()?;
        let leaves = relational::authored_field_leaves(&normalized)?;
        // The exactly resolved field reference an operand reads, if any.
        let exact_read = |operand: &Json| -> Py<Option<&Json>> {
            if !in_set(get(operand, "node")?, &["NameExpr", "DottedNameExpr"])? {
                return Ok(None);
            }
            let found: Vec<usize> =
                leaves.iter().enumerate().filter(|(_, leaf)| eq(leaf, operand)).map(|(i, _)| i).collect();
            need(found.len() == 1 && found[0] < references.len())?;
            let reference = &references[found[0]];
            Ok((!matches!(item(reference, "target")?, Json::Null)).then_some(reference))
        };
        // The type of the field an exactly resolved operand reads, if any.
        let read_type = |operand: &Json| -> Py<Option<Json>> {
            let Some(reference) = exact_read(operand)? else {
                return Ok(None);
            };
            let Json::Array(candidates) = item(reference, "candidates")? else {
                return Err(pyobj::Raise);
            };
            let target = item(reference, "target")?;
            let mut found = Vec::new();
            for candidate in candidates {
                if eq(item(candidate, "position")?, target) {
                    found.push(item(candidate, "type")?.clone());
                }
            }
            need(found.len() == 1)?;
            Ok(found.pop())
        };
        // Every top-level equality of two exactly resolved field reads, written
        // by hand or in a mandatory call's body, is a match equality where it
        // keeps a key's distinctions (PL.134).
        let mut required: Vec<(usize, &Json)> = Vec::new();
        for (i, value) in conjuncts(&normalized)?.into_iter().enumerate() {
            if get_is(value, "node", "ComparisonExpr")?
                && get_is(value, "operator", "==")?
                && _keeps_key_distinctions(
                    read_type(item(value, "left")?)?.as_ref(),
                    read_type(item(value, "right")?)?.as_ref(),
                )?
            {
                required.push((i, value));
            }
        }
        need(join_expression.is_some() || !required.is_empty())?;
        let local_equalities = &equalities
            [equality_cursor.min(equalities.len())..(equality_cursor + required.len()).min(equalities.len())];
        equality_cursor += required.len();
        need(
            rs(join, "equalities")?.iter().map(|e| Some(*e)).collect::<Vec<_>>()
                == local_equalities.iter().map(|e| r(e, "ref")).collect::<Py<Vec<_>>>()?,
        )?;
        need(local_equalities.len() == required.len())?;
        for (equality, (position, value)) in local_equalities.iter().zip(&required) {
            let comparison = dict_syntax(equality, "comparison")?;
            let compared = if join_expression.is_some() { comparison } else { strip(&comparison, false, 0)? };
            need(
                r(equality, "node")? == node
                    && int(equality, "position")? == i128::try_from(*position).map_err(|_| Raise)?
                    && eq(&compared, value),
            )?;
            let mut calling = Vec::new();
            for call in &local_calls {
                let mandatory = field(call, "mandatory")?.texts.iter().map(pyobj::json).collect::<Py<Vec<_>>>()?;
                if mandatory.iter().any(|m| eq_nested(m, value)) {
                    calling.push(rq(call, "ref")?);
                }
            }
            need(rs(equality, "calls")? == calling.as_slice())?;
            for side in ["left", "right"] {
                let operand = item(value, side)?;
                let found: Vec<usize> =
                    leaves.iter().enumerate().filter(|(_, leaf)| eq(leaf, operand)).map(|(i, _)| i).collect();
                need(found.len() == 1 && found[0] < references.len())?;
                let resolved = &references[found[0]];
                need(
                    eq(item(resolved, "expression")?, &strip(operand, false, 0)?)
                        && pyobj::len(item(resolved, "candidates")?)? == 1,
                )?;
                let candidate = index(item(resolved, "candidates")?, 0)?;
                need(
                    eq(&int_value(int(equality, &format!("{side}_binding"))?), item(&candidate, "binding")?)
                        && eq(
                            &int_value(int(equality, &format!("{side}_field"))?),
                            item(&candidate, "field_position")?,
                        ),
                )?;
            }
        }
        let bindings = &field(join, "bindings")?.integers;
        let counts = &field(join, "key_counts")?.integers;
        need(
            bindings.len() == counts.len()
                && bindings.windows(2).all(|pair| pair[0] < pair[1])
                && counts.iter().all(|c| *c >= 0),
        )?;
        let total: i128 = counts.iter().sum();
        let clamp = |n: i128| {
            usize::try_from(n.clamp(0, i128::try_from(keys.len()).unwrap_or(i128::MAX))).unwrap_or(keys.len())
        };
        let local_keys = &keys[clamp(key_cursor)..clamp(key_cursor + total).max(clamp(key_cursor))];
        key_cursor += total;
        need(
            rs(join, "keys")?.iter().map(|k| Some(*k)).collect::<Vec<_>>()
                == local_keys.iter().map(|k| r(k, "ref")).collect::<Py<Vec<_>>>()?,
        )?;
        let mut cursor = 0_usize;
        let mut expected_matches: Vec<(&Record, Vec<&Record>)> = Vec::new();
        let target = bindings.iter().max().copied();
        for (binding, count) in bindings.iter().zip(counts) {
            let mut supporting = Vec::new();
            for equality in local_equalities {
                let mut supports = false;
                for (side, other) in [("left", "right"), ("right", "left")] {
                    let other_binding = Some(int(equality, &format!("{other}_binding"))?);
                    if int(equality, &format!("{side}_binding"))? == *binding
                        && (if Some(*binding) == target { other_binding != target } else { other_binding == target })
                    {
                        supports = true;
                        break;
                    }
                }
                if supports {
                    supporting.push(*equality);
                }
            }
            let mut matched = HashSet::new();
            for equality in &supporting {
                for side in ["left", "right"] {
                    if int(equality, &format!("{side}_binding"))? == *binding {
                        matched.insert(int(equality, &format!("{side}_field"))?);
                    }
                }
            }
            let mut ordinal = 0_i128;
            while ordinal < *count {
                let key = local_keys.get(cursor).ok_or(Raise)?;
                cursor += 1;
                let sizes = &field(key, "class_sizes")?.integers;
                let key_fields = &field(key, "fields")?.integers;
                need(r(key, "node")? == node && int(key, "binding")? == *binding && int(key, "ordinal")? == ordinal)?;
                need(en_in(key, "strength", &["strict", "lax"])?)?;
                need(
                    sizes.iter().all(|size| *size > 0)
                        && i128::try_from(key_fields.len()).ok() == Some(sizes.iter().sum::<i128>()),
                )?;
                let mut offset = 0_usize;
                let mut covered = true;
                for size in sizes {
                    let end = offset.saturating_add(usize::try_from(*size).unwrap_or(usize::MAX)).min(key_fields.len());
                    let start = offset.min(key_fields.len());
                    covered = covered && key_fields[start..end].iter().any(|f| matched.contains(f));
                    offset = end;
                }
                // A key matches only where an `on` equality reads the input, as
                // `key_matches`.
                if covered && !matched.is_empty() {
                    expected_matches.push((key, supporting.clone()));
                }
                ordinal += 1;
            }
        }
        let local_matches =
            &matches[match_cursor.min(matches.len())..(match_cursor + expected_matches.len()).min(matches.len())];
        match_cursor += expected_matches.len();
        need(
            rs(join, "matches")?.iter().map(|m| Some(*m)).collect::<Vec<_>>()
                == local_matches.iter().map(|m| r(m, "ref")).collect::<Py<Vec<_>>>()?,
        )?;
        need(local_matches.len() == expected_matches.len())?;
        for (found, (key, supporting)) in local_matches.iter().zip(&expected_matches) {
            need(
                r(found, "node")? == node
                    && r(found, "key")? == r(key, "ref")?
                    && rs(found, "equalities")?.iter().map(|e| Some(*e)).collect::<Vec<_>>()
                        == supporting.iter().map(|e| r(e, "ref")).collect::<Py<Vec<_>>>()?,
            )?;
            need(en_is(found, "minimum", "zero_allowed")? && en_is(found, "maximum", "at_most_one")?)?;
        }
    }
    need(
        equality_cursor == equalities.len()
            && usize::try_from(key_cursor).ok() == Some(keys.len())
            && match_cursor == matches.len(),
    )?;
    Ok(None)
}

pub(super) fn validate_existence<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let uses = records(document, K::ExistenceUse);
    if uses.is_empty() {
        return Ok(None);
    }
    let mut algebra: HashMap<Option<Ref>, &Record> = HashMap::new();
    for operator in records(document, K::Algebra) {
        algebra.insert(r(operator, "node")?, operator);
    }
    let mut owner_order: Vec<Option<Ref>> = Vec::new();
    let mut owner_counts: HashMap<Option<Ref>, i128> = HashMap::new();
    let mut nodes = HashSet::new();
    for use_record in &uses {
        let owner = syntax(use_record, "authored_owner")?;
        let context = syntax(use_record, "context")?;
        let expression = syntax(use_record, "any")?;
        let clause = syntax(use_record, "clause")?;
        need(
            in_set(get(&owner, "node")?, &["TableDef", "QueryDef"])? && get_is(&context, "node", "JoinFilterClause")?,
        )?;
        need(
            contains(item(&owner, "join_filters")?, &context)?
                && get_is(&expression, "node", "AnyExpr")?
                && get_is(&clause, "node", "JoinClause")?,
        )?;
        let parts = conjuncts(item(&context, "expression")?)?;
        let positive = parts.iter().filter(|part| eq(part, &expression)).count();
        let mut negative = 0;
        for part in &parts {
            if get_is(part, "node", "UnaryExpr")?
                && get_is(part, "operator", "not")?
                && eq(get(part, "operand")?, &expression)
            {
                negative += 1;
            }
        }
        need(
            positive + negative == 1
                && eq(item(&clause, "kind")?, &pyobj::text_value(if negative > 0 { "anti" } else { "semi" })),
        )?;
        let (prefix, ordinal) = (int(use_record, "preceding_join_count")?, int(use_record, "input_ordinal")?);
        let owner_ref = r(use_record, "owner")?;
        if !owner_counts.contains_key(&owner_ref) {
            owner_order.push(owner_ref);
        }
        let count = owner_counts.entry(owner_ref).or_insert(0);
        *count += 1;
        let count = *count;
        need(
            eq(item(&context, "preceding_join_count")?, &int_value(prefix))
                && ordinal == prefix + count
                && i128::try_from(pyobj::len(item(&owner, "join_clauses")?)?).is_ok_and(|n| prefix < n),
        )?;
        if absent(use_record, "node")? {
            need(en_is(declared.get(owner_ref)?, "variant", "terminal")?)?;
        } else {
            let node = r(use_record, "node")?;
            let operator = algebra.get(&node).copied();
            need(match operator {
                Some(operator) if !nodes.contains(&node) => {
                    r(operator, "owner")? == owner_ref && eq(&str_of(en(operator, "kind")?), item(&clause, "kind")?)
                }
                _ => false,
            })?;
            nodes.insert(node);
        }
    }
    for owner_ref in owner_order {
        let mut owned = Vec::new();
        for use_record in &uses {
            if r(use_record, "owner")? == owner_ref {
                owned.push(*use_record);
            }
        }
        let authored = syntax(owned.first().ok_or(Raise)?, "authored_owner")?;
        for use_record in &owned {
            need(eq(&syntax(use_record, "authored_owner")?, &authored))?;
        }
        let mut expected: Vec<(Json, Json)> = Vec::new();
        for context in pyobj::iterate(item(&authored, "join_filters")?)? {
            for term in conjuncts(item(&context, "expression")?)? {
                let expression = if get_is(term, "node", "UnaryExpr")? && get_is(term, "operator", "not")? {
                    item(term, "operand")?
                } else {
                    term
                };
                need(get_is(expression, "node", "AnyExpr")?)?;
                expected.push((context.clone().into_owned(), expression.clone()));
            }
        }
        let actual = owned.iter().map(|u| Ok((syntax(u, "context")?, syntax(u, "any")?))).collect::<Py<Vec<_>>>()?;
        need(
            actual.len() == expected.len()
                && actual.iter().zip(&expected).all(|(a, b)| eq_nested(&a.0, &b.0) && eq_nested(&a.1, &b.1)),
        )?;
    }
    Ok(None)
}

/// `children(node)` of the scalar ANY walk.
fn children(node: &Json) -> Py<Vec<&Json>> {
    let kind = get(node, "node")?;
    if matches!(kind, Json::Array(_) | Json::Object(_)) {
        return Err(Raise);
    }
    let names: &[&str] = match kind {
        Json::Str(k) if is(k, "CallExpr") => &["arguments"],
        Json::Str(k) if is(k, "UnaryExpr") => &["operand"],
        Json::Str(k) if is(k, "ConditionalExpr") => &["when_true", "condition", "when_false"],
        Json::Str(k) if is(k, "MembershipExpr") => &["value", "options"],
        Json::Str(k) if is(k, "RelationMembershipExpr") || is(k, "CastExpr") || is(k, "IsNullExpr") => &["value"],
        Json::Str(k) if is(k, "BinaryExpr") || is(k, "ComparisonExpr") => &["left", "right"],
        Json::Str(k) if is(k, "BetweenExpr") => &["value", "lower", "upper"],
        _ => &[],
    };
    let mut found = Vec::new();
    for name in names {
        match item(node, name)? {
            Json::Array(items) => found.extend(items),
            other => found.push(other),
        }
    }
    Ok(found)
}

/// `direct(predicate)`: the field reads and nested ANYs of one predicate.
fn direct(predicate: &Json) -> Py<(Vec<&Json>, Vec<&Json>)> {
    let (mut found, mut nested) = (Vec::new(), Vec::new());
    let mut pending = vec![predicate];
    while let Some(node) = pending.pop() {
        need(is_dict(node) && contains(node, &pyobj::text_value("node"))?)?;
        let kind = item(node, "node")?;
        if is_text(kind, "AnyExpr") {
            nested.push(node);
        } else if in_set(kind, &["NameExpr", "DottedNameExpr"])? {
            found.push(node);
        } else {
            pending.extend(children(node)?.into_iter().rev());
        }
    }
    Ok((found, nested))
}

/// `contains(root, target)`: `target` is `root` or occurs inside it.
fn occurs(root: &Json, target: &Json) -> bool {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if eq(node, target) {
            return true;
        }
        match node {
            Json::Object(pairs) => pending.extend(pairs.iter().map(|(_, v)| v)),
            Json::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    false
}

struct ScalarAny<'d, 'a> {
    uses: Vec<&'a Record>,
    algebra: Vec<&'a Record>,
    images: Vec<&'a Record>,
    properties: Vec<&'a Record>,
    declared: &'d Declared<'a>,
}

impl<'a> ScalarAny<'_, 'a> {
    /// `root_context(use)`: climb nested ANY contexts to the clause.
    fn root_context(&self, use_record: &Record) -> Py<Json> {
        let mut context = syntax(use_record, "context")?;
        let owner = r(use_record, "owner")?;
        let prefix = int(use_record, "current_prefix")?;
        let mut seen = HashSet::new();
        while get_is(&context, "node", "AnyExpr")? {
            let mut found = Vec::new();
            for parent in &self.uses {
                if r(parent, "owner")? == owner && eq(&syntax(parent, "current")?, &context) {
                    found.push(*parent);
                }
            }
            need(found.len() == 1)?;
            let parent = found[0];
            need(!seen.contains(&r(parent, "ref")?) && int(parent, "current_prefix")? == prefix)?;
            seen.insert(r(parent, "ref")?);
            context = syntax(parent, "context")?;
        }
        Ok(context)
    }

    /// `bound(use, position, context)`: the producer of one FROM/JOIN binding
    /// and its row in scope.
    fn bound(&self, use_record: &Record, position: i128, context: &Json) -> Py<(Option<Ref>, Vec<&'a Record>)> {
        let owner = r(use_record, "owner")?;
        let mut joins = Vec::new();
        for join in &self.algebra {
            if r(join, "owner")? == owner {
                joins.push(*join);
            }
        }
        need(joins.len() == pyobj::len(item(&syntax(use_record, "owner_definition")?, "join_clauses")?)?)?;
        let (producer, output, use_ref) = if joins.is_empty() {
            let producer = field(self.declared.get(owner)?, "relation_input_owner")?.r#ref;
            need(producer.is_some())?;
            (producer, r(self.declared.get(producer)?, "active_output")?, None)
        } else {
            let mut pairs: Vec<Vec<&Record>> = Vec::new();
            for join in &joins {
                let mut pair = Vec::new();
                for image in &self.images {
                    if r(image, "node")? == r(join, "node")? {
                        pair.push(*image);
                    }
                }
                pairs.push(pair);
            }
            let mut flattened = vec![*pairs[0].first().ok_or(Raise)?];
            for pair in &pairs {
                flattened.push(*pair.get(1).ok_or(Raise)?);
            }
            let image = *usize::try_from(position).ok().and_then(|p| flattened.get(p)).ok_or(Raise)?;
            let (producer, use_ref) = (field(image, "producer")?.r#ref, r(image, "use")?);
            let prefix = int(use_record, "current_prefix")?;
            let output = if get_is(context, "node", "JoinOnClause")? {
                let len = i128::try_from(pairs.len()).map_err(|_| Raise)?;
                let at = if prefix - 1 < 0 { prefix - 1 + len } else { prefix - 1 };
                let pair = usize::try_from(at).ok().and_then(|p| pairs.get(p)).ok_or(Raise)?;
                r(pair.get(usize::from(position == prefix)).ok_or(Raise)?, "output")?
            } else {
                r(joins.last().ok_or(Raise)?, "output")?
            };
            (producer, output, use_ref)
        };
        let mut rows = Vec::new();
        for property in &self.properties {
            if r(property, "output")? == output {
                rows.push(*property);
            }
        }
        need(rows.len() == 1)?;
        let row = rows[0];
        let mut row_fields =
            rs(row, "fields")?.iter().map(|reference| self.declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        if r(row, "owner")? == owner {
            let mut kept = Vec::new();
            for record in row_fields {
                if field(record, "introduction_use")?.r#ref == use_ref {
                    kept.push(record);
                }
            }
            row_fields = kept;
        }
        Ok((producer, row_fields))
    }
}

/// The `binding_name` of a scalar ANY value's expression differs from `name`.
fn binding_differs(scope: &Record, name: Option<&PyStr>) -> Py<bool> {
    Ok(!eq(item(&syntax(scope, "expression")?, "binding_name")?, &str_of(name)))
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_scalar_any` statement for statement")]
pub(super) fn validate_scalar_any<'a>(document: &'a ProjectQueryBlockIRPureDocument, declared: &Declared<'a>) -> Check {
    let uses = records(document, K::ScalarAnyUse);
    let values = records(document, K::ScalarAnyValue);
    let fields = records(document, K::ScalarAnyField);
    let references = records(document, K::ScalarAnyReference);
    let candidates = records(document, K::ScalarAnyCandidate);
    if [&uses, &values, &fields, &references, &candidates].iter().all(|v| v.is_empty()) {
        return Ok(None);
    }
    let dependencies = records(document, K::Dependency);
    let scope = ScalarAny {
        uses: uses.clone(),
        algebra: records(document, K::Algebra),
        images: records(document, K::InputCorrespondence),
        properties: records(document, K::RelationalProperty),
        declared,
    };
    let mut retained: Vec<&Record> = Vec::new();
    for use_record in &uses {
        let authored = syntax(use_record, "authored")?;
        let current = syntax(use_record, "current")?;
        let (left, right) = (get(&authored, "node")?, get(&current, "node")?);
        need(eq(left, right) && is_text(right, "AnyExpr"))?;
        need(is_dict(&syntax(use_record, "authored_context")?) && is_dict(&syntax(use_record, "context")?))?;
        let owner = syntax(use_record, "owner_definition")?;
        let context = syntax(use_record, "context")?;
        let authored_owner = syntax(use_record, "authored_owner")?;
        need(in_set(get(&owner, "node")?, &["TableDef", "QueryDef"])?)?;
        need(
            in_set(get(&authored_owner, "node")?, &["TableDef", "QueryDef"])?
                && eq(item(&authored_owner, "name")?, item(&owner, "name")?),
        )?;
        need(eq(item(&owner, "name")?, &str_of(text(declared.get(r(use_record, "owner")?)?, "declared_name")?)))?;
        need(occurs(&context, &current) && occurs(&owner, &context))?;
        let joins = item(&owner, "join_clauses")?;
        let context = scope.root_context(use_record)?;
        let prefix = int(use_record, "current_prefix")?;
        if get_is(&context, "node", "JoinOnClause")? {
            let mut found = Vec::new();
            for (i, join) in pyobj::iterate(joins)?.iter().enumerate() {
                if eq(item(join, "on_clause")?, &context) {
                    found.push(i + 1);
                }
            }
            need(found.len() == 1 && i128::try_from(found[0]).ok() == Some(prefix))?;
        } else {
            need(i128::try_from(pyobj::len(joins)?).ok() == Some(prefix))?;
        }
        need(i128::try_from(pyobj::len(item(&owner, "join_clauses")?)?).is_ok_and(|n| prefix <= n))?;
        let local =
            rs(use_record, "values")?.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        for value in &local {
            need(r(value, "use")? == r(use_record, "ref")?)?;
        }
        retained.extend(local);
    }
    need(retained == values)?;
    let expressions = records(document, K::PredicateExpression);
    let (mut all_fields, mut all_references, mut all_candidates) = (Vec::new(), Vec::new(), Vec::new());
    for value in &values {
        let use_record = declared.get(r(value, "use")?)?;
        let expression = syntax(value, "expression")?;
        let current = syntax(use_record, "current")?;
        need(get_is(&expression, "node", "AnyExpr")?)?;
        need(
            eq(item(&expression, "binding_name")?, item(&current, "binding_name")?)
                && eq(item(&expression, "relation_name")?, item(&current, "relation_name")?),
        )?;
        let mut normalized = Vec::new();
        for record in &expressions {
            if r(record, "owner")? == r(use_record, "owner")?
                && eq(&syntax(record, "context")?, &scope.root_context(use_record)?)
            {
                normalized.push(*record);
            }
        }
        need(normalized.len() <= 1)?;
        let mut reached = eq(&expression, &current);
        if !reached {
            for record in &normalized {
                if occurs(&syntax(record, "normalized")?, &expression) {
                    reached = true;
                    break;
                }
            }
        }
        need(reached)?;
        need(
            text(value, "type")?.is_some_and(|t| is(t, "Bool"))
                && en_is(value, "nullability", "non_null")?
                && !absent(value, "target")?,
        )?;
        let local_fields =
            rs(value, "fields")?.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        let local_refs =
            rs(value, "references")?.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        let nested = rs(value, "nested")?.iter().map(|reference| declared.at(*reference)).collect::<Py<Vec<_>>>()?;
        let count = |n: usize| i128::try_from(n).map_err(|_| Raise);
        need(
            count(local_fields.len())? == int(value, "field_count")?
                && count(local_refs.len())? == int(value, "reference_count")?,
        )?;
        for (i, record) in local_fields.iter().enumerate() {
            need(r(record, "value")? == r(value, "ref")? && int(record, "ordinal")? == count(i)?)?;
        }
        for (i, record) in local_refs.iter().enumerate() {
            need(r(record, "value")? == r(value, "ref")? && int(record, "ordinal")? == count(i)?)?;
        }
        let names = local_fields.iter().map(|record| text(record, "name")).collect::<Py<Vec<_>>>()?;
        let input_names = &field(value, "input_names")?.texts;
        need(names.len() == input_names.len() && names.iter().zip(input_names).all(|(a, b)| *a == Some(b)))?;
        need(names.iter().collect::<HashSet<_>>().len() == local_fields.len())?;
        let (leaves, nested_syntax) = direct(item(&expression, "predicate")?)?;
        let reads = local_refs.iter().map(|record| syntax(record, "expression")).collect::<Py<Vec<_>>>()?;
        need(eq_seq(&leaves, &reads))?;
        let nested_reads = nested.iter().map(|record| syntax(record, "expression")).collect::<Py<Vec<_>>>()?;
        need(eq_seq(&nested_syntax, &nested_reads))?;
        for record in &nested {
            need(!absent(record, "parent")? && r(record, "parent")? == r(value, "ref")?)?;
        }
        for record in &nested {
            need(eq(&syntax(record, "context")?, &expression))?;
        }
        if !absent(value, "parent")? {
            let parent = declared.get(r(value, "parent")?)?;
            need(r(value, "ref")?.is_some_and(|reference| rs(parent, "nested").is_ok_and(|n| n.contains(&reference))))?;
        }
        all_fields.extend(local_fields);
        all_references.extend(local_refs.iter().copied());
        for reference in &local_refs {
            let leaf = syntax(reference, "expression")?;
            let options = rs(reference, "candidates")?.iter().map(|r| declared.at(*r)).collect::<Py<Vec<_>>>()?;
            need(count(options.len())? == int(reference, "candidate_count")? && options.len() == 1)?;
            all_candidates.extend(options.iter().copied());
            for (ordinal, candidate) in options.iter().enumerate() {
                need(
                    r(candidate, "reference")? == r(reference, "ref")? && int(candidate, "ordinal")? == count(ordinal)?,
                )?;
                let binding = syntax(candidate, "binding")?;
                let (name, field_name) = (text(candidate, "name")?, text(candidate, "field_name")?);
                need(en_in(candidate, "kind", &["let", "field"])?)?;
                if en_is(candidate, "kind", "let")? {
                    need(
                        get_is(&binding, "node", "LetBinding")?
                            && eq(item(&binding, "name")?, &str_of(name))
                            && name == field_name,
                    )?;
                    let definition = syntax(use_record, "owner_definition")?;
                    let clause = item(&definition, "let_clause")?;
                    let context = scope.root_context(use_record)?;
                    need(!matches!(clause, Json::Null))?;
                    let bindings = item(clause, "bindings")?;
                    need(contains(bindings, &binding)?)?;
                    if get_is(&context, "node", "LetBinding")? {
                        need(
                            contains(bindings, &context)?
                                && pyobj::list_index(bindings, &binding)? < pyobj::list_index(bindings, &context)?,
                        )?;
                    } else {
                        need(in_set(get(&context, "node")?, &["WhereClause", "SelectItem"])?)?;
                    }
                    need(get_is(&leaf, "node", "NameExpr")? && eq(item(&leaf, "name")?, &str_of(name)))?;
                    let mut cursor = *value;
                    let mut seen = HashSet::new();
                    loop {
                        need(!seen.contains(&r(cursor, "ref")?) && binding_differs(cursor, name)?)?;
                        seen.insert(r(cursor, "ref")?);
                        if absent(cursor, "parent")? {
                            break;
                        }
                        cursor = declared.get(r(cursor, "parent")?)?;
                    }
                    need(
                        absent(candidate, "local")?
                            && absent(candidate, "target")?
                            && absent(candidate, "position")?
                            && absent(candidate, "field_position")?
                            && field(candidate, "input_names")?.texts.is_empty()
                            && !absent(candidate, "let_expression")?,
                    )?;
                    continue;
                }
                need(
                    absent(candidate, "let_expression")?
                        && !absent(candidate, "target")?
                        && !absent(candidate, "field_position")?,
                )?;
                let input_names = &field(candidate, "input_names")?.texts;
                let field_position = int(candidate, "field_position")?;
                let at = usize::try_from(field_position).ok().filter(|p| *p < input_names.len());
                need(at.is_some_and(|p| field_name == Some(&input_names[p])))?;
                if get_is(&leaf, "node", "DottedNameExpr")? {
                    need(eq(item(&leaf, "parts")?, &Json::Array(vec![str_of(name), str_of(field_name)])))?;
                } else {
                    need(get_is(&leaf, "node", "NameExpr")? && eq(item(&leaf, "name")?, &str_of(field_name)))?;
                }
                if !absent(candidate, "local")? {
                    let local_use = r(candidate, "local")?;
                    let mut cursor = *value;
                    let mut seen = HashSet::new();
                    while r(cursor, "use")? != local_use {
                        need(
                            !seen.contains(&r(cursor, "ref")?)
                                && !absent(cursor, "parent")?
                                && binding_differs(cursor, name)?,
                        )?;
                        seen.insert(r(cursor, "ref")?);
                        cursor = declared.get(r(cursor, "parent")?)?;
                    }
                    let local_current = syntax(declared.get(local_use)?, "current")?;
                    need(eq(&binding, &local_current) && eq(&str_of(name), item(&local_current, "binding_name")?))?;
                    need(
                        !absent(candidate, "position")? && !absent(candidate, "target")? && !absent(cursor, "target")?,
                    )?;
                    need(r(candidate, "target")? == r(cursor, "target")?)?;
                    let position = int(candidate, "position")?;
                    need(!absent(candidate, "field_position")? && int(candidate, "field_position")? == position)?;
                    let scoped_fields = rs(cursor, "fields")?;
                    let at = usize::try_from(position).ok().filter(|p| *p < scoped_fields.len());
                    need(at.is_some() && *input_names == field(cursor, "input_names")?.texts)?;
                    let source = declared.at(scoped_fields[at.ok_or(Raise)?])?;
                    need(
                        text(source, "name")? == field_name
                            && text(source, "type")? == text(candidate, "type")?
                            && en(source, "nullability")? == en(candidate, "nullability")?
                            && eq(&syntax(source, "definition")?, &syntax(candidate, "field")?),
                    )?;
                } else {
                    need(
                        in_set(get(&binding, "node")?, &["FromClause", "JoinClause"])?
                            && !absent(candidate, "position")?,
                    )?;
                    let bound_name = if is_text(item(&binding, "node")?, "JoinClause") {
                        get(&binding, "target_binding_name")?
                    } else {
                        pyobj::or(get(&binding, "binding_name")?, || item(&binding, "source_name"))?
                    };
                    need(eq(&str_of(name), bound_name))?;
                    let definition = syntax(use_record, "owner_definition")?;
                    let position = int(candidate, "position")?;
                    let mut targets = Vec::new();
                    for edge in &dependencies {
                        if r(edge, "consumer")? == r(use_record, "owner")? && int(edge, "ordinal")? == position {
                            targets.push(r(edge, "target")?);
                        }
                    }
                    need(targets == [r(candidate, "target")?])?;
                    if is_text(item(&binding, "node")?, "FromClause") {
                        need(position == 0 && eq(&binding, item(&definition, "from_clause")?))?;
                    } else {
                        let joins = item(&definition, "join_clauses")?;
                        need(
                            0 < position
                                && position <= int(use_record, "current_prefix")?
                                && i128::try_from(pyobj::len(joins)?).is_ok_and(|n| position <= n)
                                && eq(&binding, index(joins, position - 1)?.as_ref()),
                        )?;
                        if in_set(item(&binding, "kind")?, &["semi", "anti"])? {
                            need(eq(item(&binding, "on_clause")?, &scope.root_context(use_record)?))?;
                        }
                    }
                    let (producer, row) = scope.bound(use_record, position, &scope.root_context(use_record)?)?;
                    let row_names = row.iter().map(|record| text(record, "name")).collect::<Py<Vec<_>>>()?;
                    need(
                        producer == r(candidate, "target")?
                            && row_names.len() == input_names.len()
                            && row_names.iter().zip(input_names).all(|(a, b)| *a == Some(b))
                            && en(
                                row.get(usize::try_from(field_position).map_err(|_| Raise)?).ok_or(Raise)?,
                                "nullability",
                            )? == en(candidate, "nullability")?,
                    )?;
                    let mut cursor = *value;
                    let mut seen = HashSet::new();
                    loop {
                        need(!seen.contains(&r(cursor, "ref")?))?;
                        seen.insert(r(cursor, "ref")?);
                        need(binding_differs(cursor, name)?)?;
                        if absent(cursor, "parent")? {
                            break;
                        }
                        cursor = declared.get(r(cursor, "parent")?)?;
                    }
                }
            }
        }
    }
    need(all_fields == fields && all_references == references && all_candidates == candidates)?;
    Ok(None)
}

/// `replay(record)`: the (before, after) ANY pairs of one predicate.
fn replay(before: &Json, after: &Json, calls: &[(Json, Json)]) -> Py<Vec<(Json, Json)>> {
    let mut pending: Vec<(&Json, &Json)> = vec![(before, after)];
    let (mut cursor, mut pairs) = (0, Vec::new());
    while let Some((before, after)) = pending.pop() {
        if let Some((original, expanded)) = calls.get(cursor)
            && eq(before, original)
        {
            need(eq(after, expanded))?;
            cursor += 1;
        } else if let Json::Object(left) = before {
            let Json::Object(right) = after else { return Err(Raise) };
            need(pyobj::keys(left) == pyobj::keys(right))?;
            if get_is(before, "node", "AnyExpr")? {
                pairs.push((before.clone(), after.clone()));
            }
            for key in pyobj::keys(left).into_iter().rev() {
                pending.push((pyobj::item_by(before, key)?, pyobj::item_by(after, key)?));
            }
        } else if let Json::Array(left) = before {
            let Json::Array(right) = after else { return Err(Raise) };
            need(left.len() == right.len())?;
            pending.extend(left.iter().zip(right).rev());
        } else {
            need(eq(before, after))?;
        }
    }
    need(cursor == calls.len())?;
    Ok(pairs)
}

#[allow(clippy::too_many_lines, reason = "mirrors `_validate_predicate_any_scopes` statement for statement")]
pub(super) fn validate_predicate_any_scopes<'a>(
    document: &'a ProjectQueryBlockIRPureDocument,
    declared: &Declared<'a>,
) -> Check {
    let scopes = records(document, K::PredicateAnyScope);
    let active = records(document, K::PredicateExpression);
    if scopes.is_empty() && active.is_empty() {
        return Ok(None);
    }
    let any_uses = records(document, K::ScalarAnyUse);
    let root_context = |use_record: &Record| -> Py<Json> {
        let mut context = syntax(use_record, "context")?;
        let mut seen = HashSet::new();
        while get_is(&context, "node", "AnyExpr")? {
            let mut parents = Vec::new();
            for parent in &any_uses {
                if r(parent, "owner")? == r(use_record, "owner")? && eq(&syntax(parent, "current")?, &context) {
                    parents.push(*parent);
                }
            }
            need(parents.len() == 1)?;
            need(!seen.contains(&r(parents[0], "ref")?))?;
            seen.insert(r(parents[0], "ref")?);
            context = syntax(parents[0], "context")?;
        }
        Ok(context)
    };
    let own_of = |record: &Record| -> Py<Vec<&'a Record>> {
        let mut own = Vec::new();
        for scope in &scopes {
            if r(scope, "expression")? == r(record, "ref")? {
                own.push(*scope);
            }
        }
        Ok(own)
    };
    let mut retained: Vec<&Record> = Vec::new();
    for record in &active {
        let own = own_of(record)?;
        retained.extend(&own);
        let observed =
            own.iter().map(|scope| Ok((syntax(scope, "before")?, syntax(scope, "after")?))).collect::<Py<Vec<_>>>()?;
        let authored = syntax(record, "authored")?;
        let normalized = syntax(record, "normalized")?;
        let calls = rs(record, "calls")?
            .iter()
            .map(|reference| {
                Ok((syntax(declared.at(*reference)?, "call")?, syntax(declared.at(*reference)?, "expanded")?))
            })
            .collect::<Py<Vec<_>>>()?;
        let replayed = replay(&authored, &normalized, &calls)?;
        need(
            observed.len() == replayed.len()
                && observed.iter().zip(&replayed).all(|(a, b)| eq_nested(&a.0, &b.0) && eq_nested(&a.1, &b.1)),
        )?;
        let ordinals = own.iter().map(|scope| int(scope, "read_ordinal")).collect::<Py<Vec<_>>>()?;
        need(ordinals.iter().collect::<HashSet<_>>().len() == ordinals.len())?;
        for (ordinal, scope) in own.iter().enumerate() {
            let use_record = declared.get(r(scope, "use")?)?;
            let (before, after) = (syntax(scope, "before")?, syntax(scope, "after")?);
            need(
                int(scope, "ordinal")? == i128::try_from(ordinal).map_err(|_| Raise)?
                    && r(use_record, "owner")? == r(record, "owner")?
                    && eq(&before, &syntax(use_record, "current")?),
            )?;
            need(
                eq(item(&after, "binding_name")?, item(&before, "binding_name")?)
                    && eq(item(&after, "relation_name")?, item(&before, "relation_name")?),
            )?;
            let context = root_context(use_record)?;
            let node = get(&context, "node")?;
            if matches!(node, Json::Array(_) | Json::Object(_)) {
                return Err(Raise);
            }
            let expected = [
                ("JoinOnClause", "join_on"),
                ("WhereClause", "where"),
                ("SelectItem", "select"),
                ("LetBinding", "let"),
            ]
            .iter()
            .find(|(clause, _)| is_text(node, clause))
            .map(|(_, position)| *position);
            need(match expected {
                Some(expected) => en_is(scope, "position", expected)? && eq(&syntax(record, "context")?, &context),
                None => false,
            })?;
            let definition = syntax(use_record, "owner_definition")?;
            let containers: Vec<Json> = match expected {
                Some("join_on") => pyobj::iterate(item(&definition, "join_clauses")?)?
                    .iter()
                    .map(|join| item(join, "on_clause").cloned())
                    .collect::<Py<_>>()?,
                Some("select") => pyobj::iterate(item(&definition, "select_items")?)?
                    .into_iter()
                    .map(std::borrow::Cow::into_owned)
                    .collect(),
                Some("let") => {
                    let clause = item(&definition, "let_clause")?;
                    if matches!(clause, Json::Null) {
                        Vec::new()
                    } else {
                        pyobj::iterate(item(clause, "bindings")?)?
                            .into_iter()
                            .map(std::borrow::Cow::into_owned)
                            .collect()
                    }
                }
                _ => vec![item(&definition, "where_clause")?.clone()],
            };
            let position = int(scope, "container_ordinal")?;
            need(usize::try_from(position).ok().and_then(|p| containers.get(p)).is_some_and(|c| eq(c, &context)))?;
            if absent(scope, "target")? {
                need(absent(scope, "relation")?)?;
            } else {
                need(!absent(scope, "relation")?)?;
                let relation = syntax(scope, "relation")?;
                let target = declared.get(r(scope, "target")?)?;
                need(
                    eq(item(&relation, "name")?, &str_of(text(target, "declared_name")?))
                        && eq(item(item(&relation, "span")?, "path")?, &str_of(text(target, "module_path")?)),
                )?;
                let related = rs(use_record, "values")?
                    .iter()
                    .map(|reference| declared.at(*reference))
                    .collect::<Py<Vec<_>>>()?;
                let mut targeted = related.is_empty();
                for value in &related {
                    if !absent(value, "target")? && r(value, "target")? == r(scope, "target")? {
                        targeted = true;
                        break;
                    }
                }
                need(targeted)?;
            }
        }
    }
    need(retained == scopes)?;
    let arguments = records(document, K::PredicateArgument);
    for record in &active {
        let own = own_of(record)?;
        if own.is_empty() {
            continue;
        }
        let authored = syntax(record, "authored")?;
        let mut pending: Vec<(&Json, Vec<&Json>)> = vec![(&authored, Vec::new())];
        let mut lexical: Vec<(&Json, Vec<&Json>)> = Vec::new();
        while let Some((node, visible)) = pending.pop() {
            match node {
                Json::Array(items) => pending.extend(items.iter().rev().map(|child| (child, visible.clone()))),
                Json::Object(pairs) if contains(node, &pyobj::text_value("node"))? => {
                    let kind = item(node, "node")?;
                    let call = is_text(kind, "CallExpr");
                    if call {
                        lexical.push((node, visible.clone()));
                    }
                    let mut visible = visible;
                    if is_text(kind, "AnyExpr") {
                        visible.push(node);
                    }
                    for (key, child) in pairs.iter().rev() {
                        let skip = matches!(key, Key::Str(k) if is(k, "span") || (call && is(k, "callee")));
                        if !skip {
                            pending.push((child, visible.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        for call_ref in rs(record, "calls")? {
            let call = declared.at(*call_ref)?;
            let mut found = Vec::new();
            for (node, visible) in &lexical {
                if eq(node, &syntax(call, "call")?) {
                    found.push(visible);
                }
            }
            need(found.len() == 1)?;
            for argument in &arguments {
                if r(argument, "call")? != Some(*call_ref) {
                    continue;
                }
                let actual = syntax(argument, "argument")?;
                let occurrence = syntax(argument, "occurrence")?;
                let mut visible = Vec::new();
                for candidate in found[0].iter().rev() {
                    if eq(item(candidate, "binding_name")?, item(&actual, "name")?) {
                        visible.push(*candidate);
                    }
                }
                if get_is(&occurrence, "node", "AnyExpr")? {
                    need(visible.first().is_some_and(|first| eq(first, &occurrence)))?;
                    let mut target_scopes = Vec::new();
                    for scope in &own {
                        if eq(&syntax(scope, "before")?, &occurrence) {
                            target_scopes.push(*scope);
                        }
                    }
                    need(
                        target_scopes.len() == 1
                            && !absent(target_scopes[0], "target")?
                            && r(target_scopes[0], "target")? == r(argument, "target")?,
                    )?;
                } else {
                    need(visible.is_empty())?;
                }
            }
        }
    }
    Ok(None)
}
