//! Translate closed non-recursive blocks in declaration order. The empty
//! namespace is reserved for local relations and never comes from a contract.
use super::{Candidate, Query, Source, block, declarations, pietto_name, relation_alias};
use crate::R;
use std::collections::BTreeSet;

pub(super) fn translate(
    statement: &Query,
    sources: &[Source],
    query: &str,
    database: &str,
) -> R<Candidate> {
    let mut outer = statement.clone();
    let with = outer.with.take().ok_or("sql_unsupported")?;
    if with.recursive || with.cte_tables.is_empty() || with.cte_tables.len() > 8 {
        return Err("sql_unsupported");
    }
    let mut text = declarations(sources, query)?;
    text.extend(["query ", query, ":\n"]);
    let mut scope = sources.to_vec();
    let mut bindings = Vec::new();
    let mut used = BTreeSet::new();
    for cte in with.cte_tables {
        if cte.alias.at.is_some()
            || cte.materialized.is_some()
            || cte.from.is_some()
            || cte.query.order_by.is_some()
            || cte.query.with.is_some()
        {
            return Err("sql_unsupported");
        }
        let name = relation_alias(&cte.alias.name)?;
        pietto_name(&name)?;
        if name == query || scope.iter().any(|s| s.name == name) {
            return Err("sql_identifier");
        }
        let body = block(&cte.query, &scope, database, &cte.alias.columns, query, &[])?;
        text.extend(["    let ", &name, ":\n"]);
        for line in body.text.lines() {
            text.extend(["    ", line, "\n"]);
        }
        for bound in body.bindings {
            if bound.source_index < sources.len() {
                bindings.push(bound);
            } else {
                used.insert(bound.source_index);
            }
        }
        scope.push(Source {
            name: name.clone(),
            namespace: String::new(),
            relation: name,
            fields: body.fields,
        });
    }
    let body = block(&outer, &scope, database, &[], query, &[])?;
    text.push_str(&body.text);
    for bound in body.bindings {
        if bound.source_index < sources.len() {
            bindings.push(bound);
        } else {
            used.insert(bound.source_index);
        }
    }
    if used.len() != scope.len() - sources.len() {
        return Err("sql_unused_cte");
    }
    Ok(Candidate {
        text,
        source_index: bindings.first().ok_or("sql_source")?.source_index,
        bindings,
    })
}
