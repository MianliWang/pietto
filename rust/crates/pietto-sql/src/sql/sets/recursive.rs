//! File-local reachability over the two ordinary, typed input projections.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ast::syntax_admission::{EDGE_KEY, recursive_width};
use pietto_ir::ir::model::{NullabilityIR, RelationIR, RowFieldIR, SetIR, SetKindIR, TypeKindIR};

use crate::sql::mysql_relations::_EVERY_ROW;
use crate::sql::mysql_render::{mysql_error, quote};
use crate::sql::relations::walk_text;
use crate::sql::render::{SqlResultOf, quote_identifier, value_error};
use crate::sql::sqlite_render;

#[derive(Clone, Copy)]
pub(super) enum Target {
    Postgres,
    MySql,
    Sqlite,
}

/// Neither the edge key nor an outer row marker can affect the fixed point.
/// The recursive relation holds the vertex and, for a shortest walk, the
/// depth. Ordinary equality never follows an edge with a NULL key.
pub(super) fn render(
    target: Target,
    relation: &RelationIR,
    set: &SetIR,
    selects: &[String],
    marker: &str,
) -> SqlResultOf<String> {
    let invalid = || {
        let message = "A recursive set requires a private anchor and edge projection over matching Int or Text fields";
        match target {
            Target::Postgres => value_error(message),
            Target::MySql => mysql_error(message),
            Target::Sqlite => sqlite_render::sqlite_error(message),
        }
    };
    let ([seeds, edges], [anchor, step]) = (selects, set.operands.as_slice()) else {
        return Err(invalid());
    };
    let fields = &relation.row_schema.fields;
    let width = recursive_width(fields.len()).ok_or_else(invalid)?;
    if relation.row_schema.is_unknown
        || !relation.name.starts_with('$')
        || set.kind != SetKindIR::RecursiveUnion
        || !set.distinct
        || anchor.columns.len() != fields.len()
        || step.columns.len() != fields.len()
    {
        return Err(invalid());
    }
    let quoted = |name: &str| match target {
        Target::Postgres => quote_identifier(name),
        Target::MySql => quote(name, "recursive identifier"),
        Target::Sqlite => sqlite_render::quote_identifier(name, "recursive identifier"),
    };
    let walk = quoted(&format!("{}$walk", relation.name))?;
    let seed = quoted("s")?;
    let edge = quoted("e")?;
    let mut initial = Vec::new();
    let mut next = Vec::new();
    let mut equalities = Vec::new();
    let mut output = Vec::new();
    let mut nulls = Vec::new();
    let mut widen = false;
    let indexed = super::is_indexed(&step.source.target);
    let (vertices, keys) = fields.split_at(width);
    for (i, (vertex, key)) in vertices.iter().zip(keys).enumerate() {
        let kind = vertex.type_ref.canonical_name.as_str();
        let check = |field: &RowFieldIR, name: &str| {
            field.name == name
                && field.type_ref.canonical_name == kind
                && field.type_ref.canonical_kind == TypeKindIR::Builtin
                && field.nullability != NullabilityIR::Unknown
        };
        let suffix = if width == 1 {
            String::new()
        } else {
            format!("_{}", i + 1)
        };
        let v = format!("vertex{suffix}");
        let k = format!("{EDGE_KEY}{suffix}");
        if !matches!(kind, "Int" | "Text")
            || !check(vertex, &v)
            || !check(key, &k)
            || key.nullability != NullabilityIR::Nullable
            || !anchor.columns[i].as_ref().is_some_and(|f| check(f, &v))
            || !step.columns[i].as_ref().is_some_and(|f| check(f, &v))
            || !step.columns[i + width]
                .as_ref()
                .is_some_and(|f| check(f, &k))
            || anchor.columns[i + width]
                .as_ref()
                .is_some_and(|f| !check(f, &k))
        {
            return Err(invalid());
        }
        let v = quoted(&v)?;
        let k = quoted(&k)?;
        let text = kind == "Text";
        widen |= text && matches!(target, Target::MySql);
        let cast = |value: &str| match (target, text) {
            (Target::Postgres, false) => format!("CAST({value} AS pg_catalog.int8)"),
            (Target::MySql, false) => format!("CAST({value} AS SIGNED)"),
            (Target::Sqlite, false) => value.to_owned(),
            (Target::Postgres, true) => walk_text(value),
            (Target::MySql, true) => {
                format!("{value}{}", crate::sql::mysql_expressions::BINARY_COLLATE)
            }
            (Target::Sqlite, true) => format!("{value} COLLATE BINARY"),
        };
        initial.push(format!("{} AS {v}", cast(&format!("{seed}.{v}"))));
        next.push(format!("{} AS {v}", cast(&format!("{edge}.{v}"))));
        let read = format!("{walk}.{v}");
        let mut none = cast("NULL");
        match target {
            Target::Postgres if text => {
                // The first test finds the edges by an index of their key, whatever its collation.
                // The second one decides, as a nondeterministic collation has other equal texts.
                equalities.push(format!("{read} = {edge}.{k}"));
                equalities.push(format!("{read} COLLATE \"C\" = {edge}.{k}"));
            }
            Target::MySql if text && indexed => {
                // The first test decides. The second one finds the edges by an index of their key,
                // whatever its collation (`mysql_collations`).
                equalities.push(format!(
                    "{} = {}",
                    cast(&read),
                    cast(&format!("{edge}.{k}"))
                ));
                equalities.push(format!("{edge}.{k} = UNHEX(HEX({read}))"));
                none = "CAST(NULL AS CHAR CHARACTER SET utf8mb4)".to_owned();
            }
            Target::MySql if text => {
                equalities.push(format!("{} = {edge}.{k}", cast(&read)));
                none = "CAST(NULL AS CHAR CHARACTER SET utf8mb4)".to_owned();
            }
            Target::Sqlite if text => equalities.push(format!("{} = {edge}.{k}", cast(&read))),
            _ => equalities.push(format!("{read} = {edge}.{k}")),
        }
        output.push(v);
        nulls.push(format!("{none} AS {k}"));
    }
    let union = super::keyword(set);
    output.extend(nulls);
    let mut extra_distance = String::new();
    if let Some(distance) = fields.get(2 * width) {
        let integer = |field: &RowFieldIR| {
            field.name == "distance"
                && field.type_ref.canonical_name == "Int"
                && field.type_ref.canonical_kind == TypeKindIR::Builtin
                && field.nullability == NullabilityIR::NonNull
        };
        if !integer(distance)
            || !anchor.columns[2 * width].as_ref().is_some_and(integer)
            || !step.columns[2 * width].as_ref().is_some_and(integer)
        {
            return Err(invalid());
        }
        let depth = quoted("distance")?;
        let start = format!("{seed}.{depth}");
        let start = match target {
            Target::Postgres => format!("CAST({start} AS pg_catalog.int8)"),
            Target::MySql => format!("CAST({start} AS SIGNED)"),
            Target::Sqlite => start,
        };
        initial.push(format!("{start} AS {depth}"));
        equalities.push(format!("{walk}.{depth} < {edge}.{depth}"));
        if widen {
            extra_distance = format!(", CAST(0 AS SIGNED) AS {depth}");
        }
        output.push(depth);
    }
    // MySQL infers widths from the nonrecursive terms alone. Include the
    // already-bound destination type without adding even one spurious seed.
    let extra = if widen {
        let columns = next.join(", ");
        format!(
            "{union}\nSELECT {columns}{extra_distance}\nFROM (\n{edges}\n) AS {edge}\nWHERE FALSE\n"
        )
    } else {
        String::new()
    };
    // MySQL stores the edges with a key, by which each step finds its own, unless the table has one
    // (`indexed_walk`). It would read all of them in each step.
    let stored = match target {
        Target::MySql if !indexed => _EVERY_ROW,
        _ => "",
    };
    if let Some(depth) = output.get(2 * width) {
        next.push(format!("{walk}.{depth} + 1 AS {depth}"));
    }
    let initial = initial.join(", ");
    let next = next.join(", ");
    let on = equalities.join(" AND ");
    let output = output.join(", ");
    Ok(format!(
        "WITH RECURSIVE {walk} AS (\n\
         SELECT {initial}\nFROM (\n{seeds}\n) AS {seed}\n\
         {extra}{union}\n\
         SELECT {next}\nFROM (\n{edges}{stored}\n) AS {edge}\n\
         INNER JOIN {walk} ON {on}\n)\n\
         SELECT {output}{marker}\nFROM {walk}"
    ))
}
