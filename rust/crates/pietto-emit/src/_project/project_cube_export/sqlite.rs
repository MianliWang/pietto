//! SQLite fixed reports use the verified renderer's identifier boundaries.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _EmissionContext, Cube, Dimension, ExportRequest, NO_LINEAGE, Report, RequestMetadata,
    STATEMENT, matches, member, storage, string,
};
use crate::_project::project_export::{ReportQuery, output_lineage, prepare};
use crate::_project::project_sql_emission_cli::{
    _emit_owner_at, _render_failure, EMIT_OWNER_FRAMES, serialize_emission,
};
use crate::_project::project_sqlite_emission::{SQLiteArtifact, json_value};
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::module_graph::REQUEST_MODULE;
use pyvalue::PyStr;
use pyvalue::json::Value;
use std::sync::Arc;

/// Cube treats backticks as template syntax. SQLite brackets delimit
/// identifiers unambiguously. Keep literal bytes and qualifier dots.
fn quoted_sql(artifact: &SQLiteArtifact) -> Option<String> {
    let mut sql = artifact.sql.clone();
    for token in artifact.tokens.iter().filter(|t| t.kind == "identifier") {
        let start = usize::try_from(token.start).ok()?;
        let end = usize::try_from(token.end).ok()?;
        let mut text = sql.get_mut(start..end)?;
        if text.last() == Some(&b'.') {
            text = text.split_last_mut()?.1;
        }
        let [open, name @ .., close] = text else {
            return None;
        };
        if *open != b'`' || *close != b'`' || name.contains(&b'`') || name.contains(&b']') {
            return None;
        }
        *open = b'[';
        *close = b']';
    }
    String::from_utf8(sql).ok()
}

pub(super) fn logical_type(storage: &str) -> Option<&'static str> {
    match storage {
        "sqlite_integer" => Some("Int"),
        "sqlite_decimal_text" => Some("Decimal"),
        "sqlite_date_text" => Some("Date"),
        "sqlite_text" => Some("Text"),
        _ => None,
    }
}

fn dimension(column: &Value) -> Result<Dimension, &'static str> {
    let logical = member(column, "logical_type");
    let storage = storage(member(column, "representation"));
    if string(member(logical, "kind")) != "builtin"
        || logical_type(&storage) != Some(string(member(logical, "name")))
    {
        return Err("SQLite Cube reports require Int, Decimal text, Date text or Text outputs.");
    }
    let name = string(member(column, "label")).to_owned();
    Ok(Dimension {
        column: name.clone(),
        name,
        storage: Some(storage),
        lineage: None,
    })
}

fn verified(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
    query: &ReportQuery,
    artifact: &SQLiteArtifact,
    document: &Value,
    lineage: bool,
) -> Result<Cube, &'static str> {
    let ast = &artifact.ast;
    if !ast.order_by.is_empty() || ast.limit.is_some() {
        return Err("SQLite Cube reports do not support ORDER BY or LIMIT.");
    }
    let plan = artifact.plan().ok_or("Missing verified SQLite plan.")?;
    let Value::Array(columns) = member(document, "columns") else {
        return Err("Missing verified SQLite outputs.");
    };
    let mut dimensions = columns
        .iter()
        .map(dimension)
        .collect::<Result<Vec<_>, _>>()?;
    let mut premises = None;
    if lineage {
        let labels = dimensions.iter().map(|d| &d.name);
        let read = output_lineage(context, owner, labels).ok_or(NO_LINEAGE)?;
        for (dimension, column) in dimensions.iter_mut().zip(read.columns) {
            dimension.lineage = Some(column);
        }
        premises = Some(read.premises);
    }
    Ok(Cube {
        request: Some(RequestMetadata::new(query, document, columns)),
        position: (owner.module_position, owner.declaration_position),
        module: PyStr::from(&query.request.module),
        kind: "request".to_owned(),
        name: format!("{}_report", query.request.model),
        sql: quoted_sql(artifact).ok_or("Cannot quote a SQLite identifier for Cube.")?,
        dimensions,
        issues: Vec::new(),
        parameters: !plan.parameters.is_empty(),
        description: None,
        order: Some(Vec::new()),
        grouping_sets: None,
        premises,
    })
}

pub(super) fn report(
    export: &ExportRequest<'_>,
    report: &mut Report,
) -> Option<(Arc<_EmissionContext>, Cube)> {
    if export.report.is_none() || export.time_dimensions {
        report.rejected(
            "emission_selector",
            "SQLite requires --request or --fixed-member and takes no --time-dimensions.",
        );
        return None;
    }
    let (context, query) = prepare(
        export.project,
        export.contract,
        export.settings,
        export.report.as_ref(),
        (export.module, export.kind, export.name),
        "sqlite",
        report,
    )?;
    let Some(query) = query else {
        report.rejected("emission_selector", "Missing SQLite report request.");
        return None;
    };
    let module = PyStr::from(REQUEST_MODULE);
    let name = PyStr::from(&query.request.name);
    let mut owners = context
        .owners
        .iter()
        .filter(|owner| matches(&context, owner, Some(&module), Some("query"), Some(&name)));
    let (Some(owner), None) = (owners.next(), owners.next()) else {
        report.rejected(
            "emission_selector",
            "Request does not select exactly one query.",
        );
        return None;
    };
    let cube = entry(|| {
        item(|| {
            let outcome = _emit_owner_at(
                EMIT_OWNER_FRAMES - 1,
                &context,
                owner,
                "sqlite",
                ProjectSQLLiteralPolicy::PreserveLiterals,
                "off",
                false,
            );
            let mut document = json_value(&serialize_emission(&outcome));
            let status = string(member(&document, "status")).to_owned();
            if status != "VERIFIED" {
                query.request.describe(&mut document);
                report.failed(&status, &_render_failure(&document, Some("sqlite")));
                return None;
            }
            let artifact = match &outcome {
                Outcome::SQLiteEmission(emission) => emission.artifact.as_deref(),
                _ => None,
            };
            artifact
                .ok_or("Missing verified SQLite artifact.")
                .and_then(|a| verified(&context, owner, &query, a, &document, export.lineage))
                .map_err(|why| report.refuse(STATEMENT, &PyStr::from(why)))
                .ok()
        })
    })?;
    Some((context, cube))
}
