//! File-local reachability over the two ordinary, typed input projections.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ir::ir::model::{NullabilityIR, RelationIR, RowFieldIR, SetIR, SetKindIR, TypeKindIR};

use crate::sql::mysql_render::{mysql_error, quote};
use crate::sql::render::{SqlResultOf, quote_identifier, value_error};
use crate::sql::sqlite_render;

#[derive(Clone, Copy)]
pub(super) enum Target {
    Postgres,
    MySql,
    Sqlite,
}

/// Neither the edge key nor an outer row marker can affect the fixed point.
/// The recursive relation holds only the vertex. A NULL vertex is one set
/// member, and ordinary equality never follows an edge with a NULL key.
pub(super) fn render(
    target: Target,
    relation: &RelationIR,
    set: &SetIR,
    selects: &[String],
    marker: &str,
) -> SqlResultOf<String> {
    let invalid = || {
        let message =
            "A recursive set requires a private anchor and edge projection over Int fields";
        match target {
            Target::Postgres => value_error(message),
            Target::MySql => mysql_error(message),
            Target::Sqlite => sqlite_render::sqlite_error(message),
        }
    };
    let ([seeds, edges], [anchor, step]) = (selects, set.operands.as_slice()) else {
        return Err(invalid());
    };
    let [vertex, key] = relation.row_schema.fields.as_slice() else {
        return Err(invalid());
    };
    let integer = |field: &RowFieldIR, name: &str| {
        field.name == name
            && field.type_ref.canonical_name == "Int"
            && field.type_ref.canonical_kind == TypeKindIR::Builtin
            && field.nullability != NullabilityIR::Unknown
    };
    // MySQL has already materialized each operand's typed projection.
    // Other targets keep the anchor's untyped NULL as a missing field.
    let ([Some(start), empty], [Some(end), Some(source)]) =
        (anchor.columns.as_slice(), step.columns.as_slice())
    else {
        return Err(invalid());
    };
    if relation.row_schema.is_unknown
        || !relation.name.starts_with('$')
        || set.kind != SetKindIR::RecursiveUnion
        || !set.distinct
        || !integer(start, "vertex")
        || !integer(end, "vertex")
        || !integer(source, "edge_key")
        || empty
            .as_ref()
            .is_some_and(|field| !integer(field, "edge_key"))
        || !integer(vertex, "vertex")
        || !integer(key, "edge_key")
        || key.nullability != NullabilityIR::Nullable
    {
        return Err(invalid());
    }
    let quoted = |name: &str| match target {
        Target::Postgres => quote_identifier(name),
        Target::MySql => quote(name, "recursive identifier"),
        Target::Sqlite => sqlite_render::quote_identifier(name, "recursive identifier"),
    };
    // The private prefix was reserved against all file literals before
    // lowering. Keep the new WITH local so other file CTEs retain their scope.
    let walk = quoted(&format!("{}$walk", relation.name))?;
    let vertex = quoted(&vertex.name)?;
    let key = quoted(&key.name)?;
    let seed = quoted("s")?;
    let edge = quoted("e")?;
    let cast = |value: &str| match target {
        Target::Postgres => format!("CAST({value} AS pg_catalog.int8)"),
        Target::MySql => format!("CAST({value} AS SIGNED)"),
        Target::Sqlite => value.to_owned(),
    };
    let union = super::keyword(set);
    let anchor = cast(&format!("{seed}.{vertex}"));
    let step = cast(&format!("{edge}.{vertex}"));
    let none = cast("NULL");
    Ok(format!(
        "WITH RECURSIVE {walk} AS (\n\
         SELECT {anchor} AS {vertex}\nFROM (\n{seeds}\n) AS {seed}\n\
         {union}\n\
         SELECT {step} AS {vertex}\nFROM (\n{edges}\n) AS {edge}\n\
         INNER JOIN {walk} ON {walk}.{vertex} = {edge}.{key}\n)\n\
         SELECT {vertex}, {none} AS {key}{marker}\nFROM {walk}"
    ))
}
