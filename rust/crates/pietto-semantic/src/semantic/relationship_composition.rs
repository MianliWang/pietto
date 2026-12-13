//! Resolve calls in a relationship's defining scope, before binding any query rows.
//! The resulting templates have the same structure as explicitly inlined predicates.
use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, LiteralValue, NameOrDotted, NodeId, RelationshipTemplate, Script,
    ShapeDef, TypeExpr,
};
use pietto_diag::errors::Diagnostic;

use crate::_builtin_shadows::{ShadowScope, imported_node};
use crate::semantic::catalog::is_builtin_function_name;
use crate::semantic::inline_functions::{
    _MAX_EXPANSION_DEPTH, _MAX_EXPANSION_NODES, _children, _last_occurrence, _rebuild, _tree_nodes,
};
use crate::semantic::model::{EffectiveNullability, ResolvedType};
use crate::semantic::relationship_predicates::{
    _diagnostic, _scalar_contracts, check_relationship_templates, copy_body,
};

type Template = Id<RelationshipTemplate>;
type Site = Id<CallExpr>;
const MAX_TEXT: u64 = 8 << 20;

/// Imports already resolve to the declaring module, including re-exports.
pub struct Scope<'a> {
    pub shapes: &'a IndexMap<String, Vec<NodeId>>,
    pub imports: Vec<(&'a str, Id<Script>, &'a str)>,
}

pub type Compositions = HashMap<Template, Result<Template, Arc<Diagnostic>>>;

/// Exact authored occurrences behind a composed project template. Forwarding
/// another call keeps its own site as well as the original body occurrence.
#[derive(Default)]
pub struct Origins(HashMap<NodeId, Vec<NodeId>>);

impl Origins {
    pub fn authored(&self, copy: NodeId) -> Option<&[NodeId]> {
        self.0.get(&copy).map(Vec::as_slice)
    }

    fn record(&mut self, copy: NodeId, original: NodeId, site: Option<NodeId>) {
        if copy != original {
            let mut path: Vec<_> = site.into_iter().collect();
            match self.authored(original) {
                Some(sources) => path.extend_from_slice(sources),
                None => path.push(original),
            }
            self.0.insert(copy, path);
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Cost {
    nodes: i64,
    depth: i64,
    chain: i64,
    fields: u64,
    text: u64,
}

fn cost(ast: &Ast, body: Expr, children: &HashMap<Site, Cost>) -> Cost {
    let mut pending = vec![(body.raw(), 1)];
    let mut total = Cost {
        chain: 1,
        ..Cost::default()
    };
    while let Some((node, depth)) = pending.pop() {
        if let Some(expr) = Expr::of(ast, node) {
            for slot in ast.inlined_arguments(expr) {
                total.text +=
                    (slot.function.len() + slot.parameter.len() + slot.type_name.len()) as u64;
            }
            match expr {
                Expr::DottedNameExpr(read) => {
                    total.fields += 1;
                    total.text += ast
                        .get(read)
                        .parts
                        .iter()
                        .skip(1)
                        .map(|part| part.len() as u64)
                        .sum::<u64>();
                }
                Expr::LiteralExpr(literal)
                    if let LiteralValue::Str(value) = &ast.get(literal).value =>
                {
                    total.text += value.len() as u64;
                }
                _ => {}
            }
        }
        if let Some(nested) = ast
            .cast::<CallExpr>(node)
            .and_then(|site| children.get(&site))
        {
            total.nodes += nested.nodes;
            total.text += nested.text;
            total.fields += nested.fields;
            total.chain = total.chain.max(nested.chain + 1);
            total.depth = total.depth.max(depth - 1 + nested.depth);
        } else {
            total.nodes += 1;
            total.depth = total.depth.max(depth);
            pending.extend(
                _children(ast, node)
                    .into_iter()
                    .map(|child| (child, depth + 1)),
            );
        }
    }
    total
}

/// A body cannot capture a source, a column, or a row from a caller.
fn arguments(
    ast: &Ast,
    site: Site,
    caller: Template,
    target: Template,
    shapes: &HashMap<Template, HashMap<String, Id<ShapeDef>>>,
    text: &mut u64,
) -> Result<HashMap<String, String>, Arc<Diagnostic>> {
    let call = ast.get(site);
    let callee = ast.get(target);
    if !call.aggregate_order_by.is_empty() {
        return Err(_diagnostic(
            ast,
            site.raw(),
            "A relationship call cannot order rows",
        ));
    }
    if callee.parameters.len() != call.arguments.len() {
        return Err(_diagnostic(
            ast,
            site.raw(),
            format!(
                "Invalid arguments for relationship {}: expected {}, got {}",
                callee.name,
                callee.parameters.len(),
                call.arguments.len()
            ),
        ));
    }
    let mut aliases = HashMap::new();
    for (&parameter, &argument) in callee.parameters.iter().zip(&call.arguments) {
        let parameter = &ast.get(parameter).name;
        let actual = match argument {
            Expr::NameExpr(id) if ast.inlined_arguments(argument).is_empty() => {
                Some(&ast.get(id).name)
            }
            _ => None,
        };
        let Some(actual) = actual.filter(|name| shapes[&caller].contains_key(*name)) else {
            return Err(_diagnostic(
                ast,
                argument.raw(),
                format!(
                    "Relationship {} parameter {parameter} requires a row parameter of {}",
                    callee.name,
                    ast.get(caller).name
                ),
            ));
        };
        if shapes[&target].get(parameter) != shapes[&caller].get(actual) {
            return Err(_diagnostic(
                ast,
                argument.raw(),
                format!(
                    "Relationship {} parameter {parameter} and row {actual} have different shape identity",
                    callee.name
                ),
            ));
        }
        // A short call can repeat the callee's long parameter names. Charge
        // the binding itself before copying either spelling.
        let bytes = (parameter.len() + actual.len()) as u64;
        if bytes > MAX_TEXT - *text {
            return Err(_diagnostic(
                ast,
                site.raw(),
                "Relationship expansions exceed 8 MiB of text in this input",
            ));
        }
        *text += bytes;
        aliases.insert(parameter.clone(), actual.clone());
    }
    Ok(aliases)
}

/// Resolve complete candidate sets first. Visit the acyclic part bottom up
/// without using the host call stack, even for an arbitrarily long chain.
pub fn compose(
    ast: &mut Ast,
    scopes: &IndexMap<Id<Script>, Scope<'_>>,
    resolutions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    expansions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    nullability: &IndexMap<Id<TypeExpr>, EffectiveNullability>,
    mut origins: Option<&mut Origins>,
) -> Compositions {
    let mut owners = HashMap::new();
    let mut local = HashMap::new();
    let mut shapes = HashMap::new();
    for (&script, scope) in scopes {
        let mut names = HashMap::<String, Vec<Template>>::new();
        for &template in &ast.get(script).relationship_templates {
            let node = ast.get(template);
            names.entry(node.name.clone()).or_default().push(template);
            let mut parameters = HashMap::new();
            for &parameter in &node.parameters {
                let row = ast.get(parameter);
                if let Some([only]) = scope.shapes.get(&row.shape_name).map(Vec::as_slice)
                    && let Some(shape) = ast.cast::<ShapeDef>(*only)
                {
                    parameters.insert(row.name.clone(), shape);
                }
            }
            shapes.insert(template, parameters);
            owners.insert(template, scope.shapes);
        }
        local.insert(script, names);
    }
    let shadows = ShadowScope::current();
    let mut calls = IndexMap::<Template, Vec<(Site, Template)>>::new();
    let mut dependents = HashMap::<Template, Vec<Template>>::new();
    let mut uses = HashMap::<Template, Vec<Site>>::new();
    let mut result = Compositions::new();
    for (&script, scope) in scopes {
        let mut names = local[&script].clone();
        for &(alias, module, name) in &scope.imports {
            let imported = local.get(&module).and_then(|items| items.get(name));
            names
                .entry(alias.to_owned())
                .or_default()
                .extend(imported.into_iter().flatten());
        }
        if names.is_empty() {
            continue;
        }
        let resolve = |node| {
            let site = ast.cast::<CallExpr>(node)?;
            let call = ast.get(site);
            let NameOrDotted::NameExpr(id) = call.callee else {
                return None;
            };
            let name = &ast.get(id).name;
            let found = names.get(name)?;
            if imported_node(&shadows, ast, node)
                || (is_builtin_function_name(name)
                    && !call
                        .arguments
                        .iter()
                        .any(|arg| matches!(arg, Expr::NameExpr(_))))
            {
                return None;
            }
            Some((site, found.as_slice()))
        };
        let input = ast.get(script);
        for &caller in &input.relationship_templates {
            let sites = calls.entry(caller).or_default();
            for (site, found) in _tree_nodes(ast, ast.get(caller).body.raw())
                .into_iter()
                .filter_map(resolve)
            {
                let [target] = found else {
                    result.insert(
                        caller,
                        Err(_diagnostic(ast, site.raw(), "Ambiguous relationship call")),
                    );
                    break;
                };
                sites.push((site, *target));
                dependents.entry(*target).or_default().push(caller);
            }
        }
        for definition in &input.definitions {
            for (site, found) in _tree_nodes(ast, definition.raw())
                .into_iter()
                .filter_map(resolve)
            {
                if let [target] = found {
                    uses.entry(*target).or_default().push(site);
                }
            }
        }
    }
    if dependents.is_empty() {
        return result;
    }

    let mut pending = Vec::new();
    let mut waiting = HashMap::new();
    for (&template, children) in &calls {
        if children.is_empty() {
            pending.push(template);
        }
        waiting.insert(template, children.len());
    }
    let mut costs = HashMap::new();
    let mut copies = 0;
    let mut text = 0;
    let mut occurrence = scopes
        .keys()
        .map(|script| _last_occurrence(ast, script.raw()))
        .max()
        .unwrap_or(0);
    while let Some(template) = pending.pop() {
        let body = ast.get(template).body;
        let sites = &calls[&template];
        if sites.is_empty() {
            costs.insert(template, cost(ast, body, &HashMap::new()));
        } else if !result.contains_key(&template) {
            let mut expand = || {
                let mut children = HashMap::new();
                let mut bindings = HashMap::new();
                for &(site, target) in sites {
                    let Some(&size) = costs.get(&target) else {
                        return Err(_diagnostic(
                            ast,
                            site.raw(),
                            format!(
                                "Cannot compose invalid relationship {}",
                                ast.get(target).name
                            ),
                        ));
                    };
                    children.insert(site, size);
                    let aliases = arguments(ast, site, template, target, &shapes, &mut text)?;
                    let inner = result.get(&target).cloned().unwrap_or(Ok(target))?;
                    bindings.insert(site, (ast.get(inner).body, aliases));
                }
                let total = cost(ast, body, &children);
                let at = sites[0].0.raw();
                if total.chain > _MAX_EXPANSION_DEPTH || total.depth > _MAX_EXPANSION_DEPTH {
                    return Err(_diagnostic(
                        ast,
                        at,
                        format!("Relationship expansion exceeds depth {_MAX_EXPANSION_DEPTH}"),
                    ));
                }
                if total.nodes > _MAX_EXPANSION_NODES {
                    return Err(_diagnostic(
                        ast,
                        at,
                        format!("Relationship expansion exceeds {_MAX_EXPANSION_NODES} nodes"),
                    ));
                }
                let reads = uses.get(&template).map(Vec::as_slice).unwrap_or_default();
                let work = total.nodes * (1 + reads.len() as i64);
                if copies + work > 100_000 {
                    return Err(_diagnostic(
                        ast,
                        at,
                        "Relationship expansions exceed 100000 nodes in this input",
                    ));
                }
                // Even a very small body can duplicate a long literal or row name.
                // Bound each field by the longest role at that particular site.
                let longest = ast
                    .get(template)
                    .parameters
                    .iter()
                    .map(|id| ast.get(*id).name.len())
                    .max()
                    .unwrap_or(0);
                let charge = |n: usize| {
                    total
                        .text
                        .saturating_add(total.fields.saturating_mul(n as u64))
                };
                let parameters = ast
                    .get(template)
                    .parameters
                    .iter()
                    .map(|id| ast.get(*id).name.len() as u64)
                    .sum::<u64>();
                let mut bytes = charge(longest);
                for site in reads {
                    let mut name = 0;
                    for len in ast
                        .get(*site)
                        .arguments
                        .iter()
                        .filter_map(|argument| match argument {
                            Expr::NameExpr(id) => Some(ast.get(*id).name.len()),
                            _ => None,
                        })
                    {
                        name = name.max(len);
                        bytes = bytes.saturating_add(len as u64);
                    }
                    // Binding a use copies both sides of the role map, even
                    // when its body only reads one short argument.
                    bytes = bytes
                        .saturating_add(parameters)
                        .saturating_add(charge(name));
                }
                if bytes > MAX_TEXT - text {
                    return Err(_diagnostic(
                        ast,
                        at,
                        "Relationship expansions exceed 8 MiB of text in this input",
                    ));
                }
                text += bytes;
                copies += work;
                costs.insert(template, total);
                let mut substitute = |ast: &mut Ast, before, after| {
                    let Some((nested, aliases)) = ast
                        .cast::<CallExpr>(before)
                        .and_then(|site| bindings.get(&site))
                    else {
                        let result = _scalar_contracts(ast, before, after);
                        if let Some(trace) = origins.as_deref_mut() {
                            trace.record(result, before, None);
                        }
                        return result;
                    };
                    let mut replace = |ast: &mut Ast, original, rebuilt| {
                        let Some(mut span) = ast.node(original).span().cloned() else {
                            return rebuilt;
                        };
                        occurrence += 1;
                        let foreign = span.path != ast.get(template).span.path;
                        span.occurrence = occurrence;
                        let result =
                            copy_body(ast, &shadows, original, rebuilt, span, aliases, foreign);
                        if let Some(trace) = origins.as_deref_mut() {
                            trace.record(
                                result,
                                original,
                                (original == nested.raw()).then_some(before),
                            );
                        }
                        result
                    };
                    let copy = _rebuild(ast, nested.raw(), &mut replace, None);
                    let result = _scalar_contracts(ast, before, copy);
                    if let Some(trace) = origins.as_deref_mut() {
                        trace.record(result, copy, None);
                    }
                    result
                };
                let expanded = _rebuild(ast, body.raw(), &mut substitute, None);
                let mut node = ast.get(template).clone();
                node.body = Expr::of(ast, expanded).expect("a relationship body is an expression");
                Ok(ast.push_checked(node).expect("a normalized relationship"))
            };
            let expanded = expand();
            result.insert(template, expanded);
        }
        let Some(callers) = dependents.get(&template) else {
            continue;
        };
        // Check within the callee's own scope before renaming any of its
        // rows. Otherwise an unknown field could be reported under each
        // caller's alias, or accidentally become valid after substitution.
        if costs.contains_key(&template)
            && !check_relationship_templates(
                ast,
                &[template],
                &result,
                owners[&template],
                resolutions,
                expansions,
                nullability,
            )
            .1
            .is_empty()
        {
            costs.remove(&template);
        }
        for &caller in callers {
            let count = waiting.get_mut(&caller).expect("a recorded caller");
            *count -= 1;
            if *count == 0 {
                pending.push(caller);
            }
        }
    }
    for (template, sites) in calls {
        if let Some((site, _)) = sites.iter().find(|(_, target)| waiting[target] != 0) {
            result.insert(
                template,
                Err(_diagnostic(
                    ast,
                    site.raw(),
                    "Relationship call depends on a cycle",
                )),
            );
        }
    }
    result
}
