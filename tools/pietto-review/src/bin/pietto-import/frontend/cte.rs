//! Translate closed non-recursive blocks in declaration order. The empty
//! namespace is reserved for local relations and never comes from a contract.
use super::{Candidate, Query, Source, block, declarations, identifier, pietto_name};
use crate::R;
use std::{collections::BTreeSet, fmt::Write};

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
    writeln!(text, "query {query}:").unwrap();
    let mut scope = sources.to_vec();
    let mut bindings = Vec::new();
    let mut used = BTreeSet::new();
    for cte in with.cte_tables {
        if !cte.alias.columns.is_empty()
            || cte.alias.at.is_some()
            || cte.materialized.is_some()
            || cte.from.is_some()
            || cte.query.order_by.is_some()
            || cte.query.with.is_some()
        {
            return Err("sql_unsupported");
        }
        let name = identifier(&cte.alias.name)?;
        pietto_name(&name)?;
        if name == query
            || scope.iter().any(|s| s.name == name)
            || (cte.alias.name.quote_style.is_none()
                && sqlparser::keywords::ALL_KEYWORDS
                    .iter()
                    .any(|kw| kw.eq_ignore_ascii_case(&name)))
        {
            return Err("sql_identifier");
        }
        let body = block(&cte.query, &scope, database)?;
        writeln!(text, "    let {name}:").unwrap();
        for line in body.text.lines() {
            writeln!(text, "    {line}").unwrap();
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
    let body = block(&outer, &scope, database)?;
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
