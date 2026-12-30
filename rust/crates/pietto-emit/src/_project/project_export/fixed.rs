//! Build a fixed report from catalog facts. Only the normal request compiler
//! and the selected exporter can decide whether the report is publishable.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ast::ast_nodes::Definition;
use pietto_project::_project::describe::{CatalogKey, catalog_keys};
use pyvalue::PyStr;
use pyvalue::json::Value;

use super::{_EmissionContext, _dependency_module, object};
use crate::_project::project_sql_emission_contract::MAX_INPUT_BYTES;

const NO_KEY: &str = "A fixed member needs a non-empty, non-null key on its model.";

fn grain(keys: &[CatalogKey]) -> Option<&[String]> {
    keys.iter()
        .find(|key| key.strict && !key.fields.is_empty())
        .map(|key| key.fields.as_slice())
}

pub(super) fn document(
    context: &_EmissionContext,
    module: &PyStr,
    model: &PyStr,
    member: &PyStr,
) -> Result<Value, &'static str> {
    let ast = &context.ast;
    let mut models = context
        .models
        .iter()
        .filter(|fact| fact.module.as_ref() == Some(module) && ast.get(fact.node).name == *model);
    let Some(fact) = models.next() else {
        return Err("No model matches --module and --name.");
    };
    if !fact.exported
        || models.next().is_some()
        || _dependency_module(context.package_compilation.as_deref(), module).is_some()
    {
        return Err("A fixed member needs one exported model of the root project.");
    }
    let source = |node| match Definition::of(ast, node) {
        Some(Definition::SourceDef(source)) => Some(source),
        _ => None,
    };
    let keys = catalog_keys(ast, &fact.rows, source(fact.relation.1));
    let mut named = keys
        .iter()
        .filter(|key| key.name.as_ref().is_some_and(|name| *member == *name));
    let key = named.next();
    let path = fact
        .paths
        .iter()
        .find(|path| ast.get(path.item).name == *member);
    let item = fact
        .members
        .iter()
        .find(|m| ast.get(m.item).name == *member);
    if named.next().is_some() || (key.is_some() && (path.is_some() || item.is_some())) {
        return Err("The fixed member name is ambiguous. Use an explicit --request.");
    }
    let mut measures = Vec::new();
    let dimensions = if let Some(key) = key {
        if !key.strict || key.fields.is_empty() {
            return Err("A fixed key needs at least one field and no nullable fields.");
        }
        key.fields.clone()
    } else if let Some(item) = item {
        let mut fields = grain(&keys).ok_or(NO_KEY)?.to_vec();
        let name = ast.get(item.item).name.clone();
        if item.measure {
            measures.push(name);
        } else {
            fields.push(name);
        }
        fields
    } else if let Some(path) = path {
        let mut fields = grain(&keys).ok_or(NO_KEY)?.to_vec();
        let target = catalog_keys(ast, &path.rows, source(path.target.1));
        let Some(key @ [first, ..]) = grain(&target) else {
            return Err("A fixed path needs a non-empty, non-null key on its target.");
        };
        let name = &ast.get(path.item).name;
        // The path occurs twice per key field. Bound this expansion before
        // allocating the request, whose complete byte limit is checked on read.
        let mut left = MAX_INPUT_BYTES as usize;
        for field in key {
            left = left
                .checked_sub(2 * (name.len() + field.len()) + 5)
                .ok_or("The generated path exceeds the request size limit.")?;
            fields.push(format!("{name}_{field} = {name}.{field}"));
        }
        // A missing target has no non-null key field. count() would count
        // the preserved left row too and can repeat model rows on a many path.
        measures.push(format!("matched_rows = count({name}.{first})"));
        fields
    } else {
        return Err("No measure, dimension, path or named key matches --fixed-member.");
    };
    let list = |items: Vec<String>| {
        Value::Array(
            items
                .into_iter()
                .map(|item| Value::Str(PyStr::from(item)))
                .collect(),
        )
    };
    Ok(object(vec![
        ("format", Value::Str("pietto.request.v1".into())),
        ("module", Value::Str(module.clone())),
        ("model", Value::Str(model.clone())),
        ("dimensions", list(dimensions)),
        ("measures", list(measures)),
    ]))
}
