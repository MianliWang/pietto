//! Set operations of a single file: one SELECT for each operand, by the places of its columns.
//! Ordinary sets fold to the left. A recursive UNION computes a fixed point on its vertex.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use pietto_ast::syntax_admission::EDGE_KEY;
use pietto_ir::ir::model::{
    CastIR, ExpressionIR, FieldId, FieldRefIR, LiteralIR, NullabilityIR, ProjectionIR, RelationIR,
    RelationSourceIR, RowFieldIR, RowSchemaIR, SetIR, SetKindIR, SetOperandIR, SourceIR,
    StaticValue, SymbolId, TypeKindIR, TypeRefIR, WindowCallIR, WindowFunctionIdentityIR,
    WindowFunctionRoleIR, WindowSpecIR,
};

use crate::sql::mysql_ctes::called;
use crate::sql::mysql_expressions::render_mysql_expression;
use crate::sql::mysql_lookups::Declared;
use crate::sql::mysql_render::{mysql_error, quote};
use crate::sql::relations::{
    _relation_input_name, _render_input, Relations, Sources, casefold, generated, int_type,
    row_marker, taken,
};
use crate::sql::render::{FILE_ONE_ZERO, SqlResultOf, quote_identifier, value_error};
use crate::sql::sqlite_relations::{_value_type, cast as sqlite_cast};
use crate::sql::sqlite_render;

mod recursive;

/// The most SELECTs of one compound SELECT of SQLite.
const SQLITE_COMPOUND: usize = 500;

/// The most operands of an INTERSECT on MySQL. Its HAVING reads the operand of each row once for each
/// operand, and `server_limits` counts such a read in every SELECT of the UNION: 141 pass the limit
/// of `MAX_NODES`.
const MYSQL_INTERSECT: usize = 128;

fn keyword(set: &SetIR) -> &'static str {
    match set.kind {
        SetKindIR::Union | SetKindIR::RecursiveUnion => "UNION",
        SetKindIR::Intersect => "INTERSECT",
        SetKindIR::Except => "EXCEPT",
    }
}

fn is_float(field: &RowFieldIR) -> bool {
    field.type_ref.canonical_name == "Float"
}

/// The PostgreSQL type of a set column, None for one that a file cannot name, such as an enum. A
/// Decimal has the digits that hold every operand's.
fn postgres_type(column: &TypeRefIR) -> Option<String> {
    Some(match (column.canonical_name.as_str(), column.digits.0) {
        ("Int", _) => "BIGINT".to_owned(),
        ("Text", _) => "TEXT".to_owned(),
        ("Float", _) => "DOUBLE PRECISION".to_owned(),
        ("Bool", _) => "BOOLEAN".to_owned(),
        ("Date", _) => "DATE".to_owned(),
        ("Timestamp", _) => "TIMESTAMP".to_owned(),
        ("Duration", _) => "BIGINT".to_owned(),
        ("Instant", _) => "TIMESTAMPTZ".to_owned(),
        ("Bytes", _) => "BYTEA".to_owned(),
        ("UUID", _) => "UUID".to_owned(),
        ("Decimal", Some(digits)) => {
            let (precision, scale) = (digits.precision, digits.scale);
            format!("pg_catalog.numeric({precision}, {scale})")
        }
        ("Decimal", None) => "pg_catalog.numeric".to_owned(),
        _ => return None,
    })
}

/// The column at `place` of an operand as PostgreSQL gives it to the set.
fn postgres_value(
    set: &SetIR,
    (place, column): (usize, &RowFieldIR),
    own: Option<&RowFieldIR>,
) -> SqlResultOf<String> {
    let kind = postgres_type(&column.type_ref);
    let Some(own) = own else {
        // PostgreSQL types a column by its first two SELECTs, and two bare NULLs as text.
        let typed = |operand: &SetOperandIR| matches!(operand.columns.get(place), Some(Some(_)));
        return match kind {
            Some(kind) => Ok(format!("CAST(NULL AS {kind})")),
            None if set.operands.iter().take(2).any(typed) => Ok("NULL".to_owned()),
            None => Err(value_error(format!(
                "PostgreSQL knows the type of column {} of a set operation from its first two operands, which are None there; write an operand that has its values before them",
                column.name
            ))),
        };
    };
    let name = quote_identifier(&own.name)?;
    Ok(match kind {
        Some(kind) if converts(column, own) => format!("CAST({name} AS {kind})"),
        _ if set.compares() && is_float(column) => format!("{name}{FILE_ONE_ZERO}"),
        _ => name,
    })
}

pub(crate) fn render_postgres_set(
    relation: &RelationIR,
    set: &SetIR,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<String> {
    let columns = &relation.row_schema.fields;
    if columns.is_empty() || relation.row_schema.is_unknown {
        return Err(value_error("A set operation requires a known row schema"));
    }
    let marker = row_marker(relation)?;
    let select = |operand: &SetOperandIR| -> SqlResultOf<String> {
        let own = columns.iter().zip(&operand.columns).enumerate();
        let outputs = own.map(|(place, (column, own))| {
            let value = postgres_value(set, (place, column), own.as_ref())?;
            Ok(format!(
                "    {value} AS {}",
                quote_identifier(&column.name)?
            ))
        });
        let outputs = outputs.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
        let table = _relation_input_name(&operand.source.target, sources, relations)?;
        Ok(format!(
            "SELECT\n{outputs}{marker}\nFROM {}",
            _render_input(&table, None)?
        ))
    };
    let selects = (set.operands.iter()).map(select);
    let all = if set.distinct { "DISTINCT" } else { "ALL" };
    let selects = selects.collect::<SqlResultOf<Vec<_>>>()?;
    if set.kind == SetKindIR::RecursiveUnion {
        return recursive::render(
            recursive::Target::Postgres,
            relation,
            set,
            &selects,
            &marker,
        );
    }
    Ok(selects.join(&format!("\n{} {all}\n", keyword(set))))
}

/// SQLite has no INTERSECT ALL and no EXCEPT ALL. There each row of an operand carries its number
/// among its equals: `a` keeps the numbers that `b` has, or those past the last one of `b`.
/// `tables`: each operand as a SELECT reads it.
pub(crate) fn render_sqlite_set(
    relation: &RelationIR,
    set: &SetIR,
    tables: &[String],
    stored: bool,
    casts: &dyn Fn(&str) -> bool,
) -> SqlResultOf<String> {
    let columns = &relation.row_schema.fields;
    if columns.is_empty() || relation.row_schema.is_unknown {
        return Err(sqlite_render::sqlite_error(
            "A set operation requires a known row schema",
        ));
    }
    if set.operands.len() > SQLITE_COMPOUND {
        return Err(sqlite_render::sqlite_error(format!(
            "SQLite takes at most {SQLITE_COMPOUND} operands in one set operation; combine some of them in another table or query first"
        )));
    }
    let quote = |name: &str| sqlite_render::quote_identifier(name, "output identifier");
    let mut names = Vec::new();
    for column in columns {
        // SQLite hands Bytes on, and `check` lets no other set have them. A `stored` column it hands
        // on too, where the set does not compare it.
        if column.type_ref.canonical_name != "Bytes" && (!stored || set.compares()) {
            _value_type(&column.type_ref, &format!("field {}", column.name))?;
        }
        names.push(quote(&column.name)?);
    }
    let own = |operand: &SetOperandIR| -> SqlResultOf<Vec<String>> {
        (operand.columns.iter())
            .map(|own| {
                own.as_ref()
                    .map_or(Ok("NULL".to_owned()), |own| quote(&own.name))
            })
            .collect()
    };
    let shown = |values: &[String]| {
        let shown = (columns.iter().zip(values).zip(&names)).map(|((column, value), name)| {
            let mut value = value.clone();
            if set.compares() && is_float(column) && value != "NULL" {
                value.push_str(FILE_ONE_ZERO);
            }
            if casts(&column.name) {
                value = sqlite_cast(&value, &column.type_ref);
            }
            format!("    {value} AS {name}")
        });
        shown.collect::<Vec<_>>().join(",\n")
    };
    let operands = set.operands.iter().zip(tables);
    if set.distinct || matches!(set.kind, SetKindIR::Union | SetKindIR::RecursiveUnion) {
        let selects = operands
            .map(|(operand, table)| Ok(format!("SELECT\n{}\nFROM {table}", shown(&own(operand)?))));
        let all = if set.distinct { "" } else { " ALL" };
        let selects = selects.collect::<SqlResultOf<Vec<_>>>()?;
        if set.kind == SetKindIR::RecursiveUnion {
            return recursive::render(recursive::Target::Sqlite, relation, set, &selects, "");
        }
        return Ok(selects.join(&format!("\n{}{all}\n", keyword(set))));
    }
    for column in columns {
        sqlite_render::check_derived_name(&column.name)?;
    }
    let mut used: BTreeSet<String> = columns
        .iter()
        .map(|column| casefold(&column.name))
        .collect();
    let number = generated((1..).map(|n| format!("n{n}")), &mut used);
    let number = quote(&number)?;
    let numbered = |values: &[String], table: &str| {
        format!(
            "SELECT\n{},\n    ROW_NUMBER() OVER (PARTITION BY {}) AS {number}\nFROM {table}",
            shown(values),
            values.join(", ")
        )
    };
    let mut selects = Vec::new();
    let mut rest = Vec::new();
    for (place, (operand, table)) in operands.enumerate() {
        let values = own(operand)?;
        if place > 0 && set.kind == SetKindIR::Except && set.operands.len() > 2 {
            // `a - b - c` takes the copies in `b` and those in `c` away: one number runs over both.
            let bare =
                (values.iter().zip(&names)).map(|(value, name)| format!("{value} AS {name}"));
            let bare = bare.collect::<Vec<_>>().join(", ");
            rest.push(format!("SELECT {bare} FROM {table}"));
        } else {
            selects.push(numbered(&values, table));
        }
    }
    if !rest.is_empty() {
        selects.push(numbered(
            &names,
            &format!("(\n{}\n)", rest.join("\nUNION ALL\n")),
        ));
    }
    let outputs = names.iter().map(|name| format!("    {name} AS {name}"));
    Ok(format!(
        "SELECT\n{}\nFROM (\n{}\n)",
        outputs.collect::<Vec<_>>().join(",\n"),
        selects.join(&format!("\n{}\n", keyword(set)))
    ))
}

/// Where MySQL SQL of a set has the SELECTs of its operands, until `in_place` writes them there. No
/// identifier holds this character (`mysql_render::quote_identifier`).
const OPERANDS: &str = "\0";

/// How the names of the relations begin that `mysql_operands` makes. No file can write one.
const OPERAND: &str = "$operand";

/// How those of an `indexed_walk` begin.
const INDEXED: &str = "$operand$indexed";

/// Whether a relation is an operand's SELECT, which MySQL runs apart from its reader.
pub(crate) fn is_operand(relation: &SymbolId) -> bool {
    relation.name.starts_with(OPERAND)
}

/// Whether a relation is an operand of an `indexed_walk`.
pub(crate) fn is_indexed(relation: &SymbolId) -> bool {
    relation.name.starts_with(INDEXED)
}

/// Whether MySQL finds the edges of each step of a recursive walk in their table: a key or an index
/// that its shape declares begins with the fields of the edge key. MySQL stores the edges of any
/// other walk with a key, for which it reads the whole table once.
fn indexed_walk(
    relation: &RelationIR,
    relations: &Relations,
    declared: &Declared<Arc<SymbolId>>,
) -> bool {
    let walk = (relation.set.as_ref()).filter(|set| set.kind == SetKindIR::RecursiveUnion);
    let edges = walk.and_then(|set| relations.get(&set.operands.get(1)?.source.target));
    let Some(edges) = edges else { return false };
    let key: Option<BTreeSet<&str>> = (edges.projections.iter())
        .filter(|item| (item.name.as_deref()).is_some_and(|name| name.starts_with(EDGE_KEY)))
        .map(|item| match &item.expression {
            ExpressionIR::FieldRefIR(field) => Some(field.name.as_str()),
            _ => None,
        })
        .collect();
    let Some(key) = key.filter(|key| !key.is_empty()) else {
        return false;
    };
    let table = &edges.source.target;
    [&declared.unique, &declared.indexes]
        .into_iter()
        .filter_map(|keys| keys.get(table))
        .flatten()
        .any(|fields| {
            let first = fields.get(..key.len()).unwrap_or_default();
            !first.is_empty() && first.iter().all(|field| key.contains(field.as_str()))
        })
}

/// The names of the two columns that the rows of a comparing set have beside its own: the operand of
/// each row, and its number among its equals there.
fn mysql_names(relation: &RelationIR) -> [String; 2] {
    let mut used: BTreeSet<String> = (relation.row_schema.fields.iter())
        .map(|column| casefold(&column.name))
        .collect();
    ["s", "n"].map(|base| {
        let more = (2..).map(|n| format!("{base}{n}"));
        generated(std::iter::once(base.to_owned()).chain(more), &mut used)
    })
}

/// Give each operand of a set a relation of its own, the SELECT that MySQL reads it by, so that it is
/// described and written as any other. MySQL writes a set that compares rows as the GROUP BY of the
/// UNION ALL of these, in one form for all types: its own INTERSECT and EXCEPT lose copies, read a
/// NULL as 0 and cannot be read twice (`scripts/server_faults.toml`), and tell -0.0 from 0.0.
pub(crate) fn mysql_operands(
    sources: &mut Sources,
    relations: &mut Relations,
    declared: &Declared<Arc<SymbolId>>,
) {
    let mut used = taken(sources, relations);
    let indexed: BTreeSet<_> = (relations.values())
        .filter(|relation| indexed_walk(relation, relations, declared))
        .map(|relation| relation.name.clone())
        .collect();
    let mut count = 0_usize;
    let mut all = Relations::new();
    for (symbol, relation) in std::mem::take(relations) {
        let Some(set) = &relation.set else {
            all.insert(symbol, relation);
            continue;
        };
        let mut set = (**set).clone();
        if set.kind == SetKindIR::Except && !set.distinct && set.operands.len() > 2 {
            // `a - b - c` takes the copies in `b` and those in `c` away: one number runs over both.
            let more = (2..).map(|n| format!("__pietto_rest{n}"));
            let names = std::iter::once("__pietto_rest".to_owned()).chain(more);
            let rest = rest_of(&relation, &mut set, generated(names, &mut used));
            // Whoever asks for the columns of a private source finds one relation that reads it.
            if let Some(source) = sources.get(&relation.source.target) {
                let source = SourceIR {
                    symbol: rest.source.target.clone(),
                    name: rest.source.name.clone(),
                    ..(**source).clone()
                };
                sources.insert(source.symbol.clone(), Arc::new(source));
            }
            all.extend(select_each(rest, &mut count, OPERAND));
        }
        let mut relation = (*relation).clone();
        relation.set = Some(Arc::new(set));
        let begin = if indexed.contains(&relation.name) {
            INDEXED
        } else {
            OPERAND
        };
        all.extend(select_each(relation, &mut count, begin));
    }
    *relations = all;
}

/// The operands after the first of an `except all` as a `union all` of its own, which takes their
/// place, with a private source of its own.
fn rest_of(relation: &RelationIR, set: &mut SetIR, name: String) -> RelationIR {
    let named = |name: &str| {
        Arc::new(SymbolId {
            name: name.to_owned(),
            ..(*relation.symbol).clone()
        })
    };
    let (symbol, source) = (named(&name), format!("$set${name}"));
    let operands = set.operands.split_off(1);
    // A column that all of them give as None alone stays one: MySQL would store it as a binary text.
    let typed = |place: usize| {
        (operands.iter()).any(|operand| matches!(operand.columns.get(place), Some(Some(_))))
    };
    set.operands.push(SetOperandIR {
        source: Arc::new(RelationSourceIR {
            target: symbol.clone(),
            name: name.clone(),
            span: relation.source.span.clone(),
        }),
        columns: (relation.row_schema.fields.iter().enumerate())
            .map(|(place, column)| typed(place).then(|| (**column).clone()))
            .collect(),
    });
    RelationIR {
        symbol,
        name,
        source: Arc::new(RelationSourceIR {
            target: named(&source),
            name: source,
            span: relation.source.span.clone(),
        }),
        set: Some(Arc::new(SetIR {
            kind: SetKindIR::Union,
            distinct: false,
            operands,
        })),
        ..relation.clone()
    }
}

/// The operands of a set as relations whose names begin with `begin`, and the set over these.
fn select_each(
    mut relation: RelationIR,
    count: &mut usize,
    begin: &str,
) -> Vec<(Arc<SymbolId>, Arc<RelationIR>)> {
    let Some(set) = relation.set.take() else {
        return vec![(relation.symbol.clone(), Arc::new(relation))];
    };
    // A fixpoint compares only its vertex in the recursive UNION itself.
    // Its edge key is needed until that join and cannot be a GROUP BY key.
    let compares = set.compares() && set.kind != SetKindIR::RecursiveUnion;
    let numbered = compares && !set.distinct;
    let columns = relation.row_schema.fields.clone();
    let [tag, number] = mysql_names(&relation);
    let span = relation.source.span.clone();
    let output = |name: &str, expression| {
        Arc::new(ProjectionIR {
            name: Some(name.to_owned()),
            expression,
            type_ref: None,
            span: span.clone(),
        })
    };
    let mut found = Vec::new();
    let mut operands = Vec::new();
    for (place, operand) in set.operands.iter().enumerate() {
        let values: Vec<_> = (columns.iter().zip(&operand.columns))
            .map(|(column, own)| operand_value(operand, column, own.as_ref()))
            .collect();
        let mut projections: Vec<_> = (columns.iter().zip(&values))
            .map(|(column, value)| output(&column.name, value.clone()))
            .collect();
        if compares && set.kind != SetKindIR::Union {
            // The operands that an EXCEPT takes away share a tag.
            let tagged = match set.kind {
                SetKindIR::Except => place.min(1),
                _ => place,
            };
            projections.push(output(
                &tag,
                ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span: span.clone(),
                    value_type: int_type(),
                    value: StaticValue::Int(tagged as i128 + 1),
                })),
            ));
        }
        if numbered {
            let keys = operand.columns.iter().flatten();
            let keys = keys.map(|own| operand_field(operand, own)).collect();
            projections.push(output(&number, row_number(keys, &span)));
        }
        *count += 1;
        let name = format!("{begin}{count}");
        let symbol = Arc::new(SymbolId {
            name: name.clone(),
            ..(*relation.symbol).clone()
        });
        operands.push(SetOperandIR {
            source: Arc::new(RelationSourceIR {
                target: symbol.clone(),
                name: name.clone(),
                span: span.clone(),
            }),
            columns: columns
                .iter()
                .map(|column| Some((**column).clone()))
                .collect(),
        });
        let select = RelationIR {
            symbol: symbol.clone(),
            name,
            source: operand.source.clone(),
            projections,
            row_schema: Arc::new(RowSchemaIR {
                fields: columns.clone(),
                is_unknown: false,
            }),
            ..relation.clone()
        };
        found.push((symbol, Arc::new(select)));
    }
    let own = |name: &str, value_type| {
        ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: span.clone(),
            value_type,
            name: name.to_owned(),
            qualifier: Vec::new(),
            field: Some(Arc::new(FieldId {
                owner: Some(relation.source.target.clone()),
                name: name.to_owned(),
                input: None,
            })),
        }))
    };
    relation.projections = (columns.iter())
        .map(|column| output(&column.name, own(&column.name, column.type_ref.clone())))
        .collect();
    if compares {
        // Its GROUP BY needs no aggregate.
        relation.distinct = Some(span.clone());
        relation.group_keys = (relation.projections.iter())
            .map(|item| item.expression.clone())
            .chain(numbered.then(|| own(&number, int_type())))
            .collect();
    }
    relation.set = Some(Arc::new(SetIR {
        operands,
        ..(*set).clone()
    }));
    found.push((relation.symbol.clone(), Arc::new(relation)));
    found
}

/// The columns of the source that a set reads, as outputs that MySQL types like those of the UNION: a
/// COALESCE too has the most digits before the point and the most after it of its values. No SQL
/// holds it.
pub(crate) fn mysql_columns(relation: &RelationIR) -> Option<Arc<RelationIR>> {
    let set = relation.set.as_ref()?;
    let projections = relation.projections.iter().map(|item| {
        let name = item.name.clone()?;
        let values = set.operands.iter().map(|operand| {
            let own = operand
                .columns
                .iter()
                .flatten()
                .find(|own| own.name == name);
            own.map(|own| operand_field(operand, own))
        });
        let expression = called("coalesce", values.collect::<Option<_>>()?, &item.expression);
        Some(Arc::new(ProjectionIR {
            expression,
            ..(**item).clone()
        }))
    });
    Some(Arc::new(RelationIR {
        symbol: relation.source.target.clone(),
        name: relation.source.target.name.clone(),
        projections: projections.collect::<Option<_>>()?,
        distinct: None,
        group_keys: Vec::new(),
        set: None,
        ..relation.clone()
    }))
}

fn operand_field(operand: &SetOperandIR, own: &RowFieldIR) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: operand.source.span.clone(),
        value_type: own.type_ref.clone(),
        name: own.name.clone(),
        qualifier: Vec::new(),
        field: Some(Arc::new(FieldId {
            owner: Some(operand.source.target.clone()),
            name: own.name.clone(),
            input: None,
        })),
    }))
}

/// A column of an operand as the set has it: a Decimal with its places. MySQL gives the column of a
/// UNION the digits before the point that each operand's needs.
fn operand_value(
    operand: &SetOperandIR,
    column: &RowFieldIR,
    own: Option<&RowFieldIR>,
) -> ExpressionIR {
    let span = operand.source.span.clone();
    let Some(own) = own else {
        return ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span,
            value_type: Arc::new(TypeRefIR {
                symbol: None,
                canonical_symbol: None,
                declared_name: "Unknown".to_owned(),
                canonical_name: "Unknown".to_owned(),
                kind: TypeKindIR::Unknown,
                canonical_kind: TypeKindIR::Unknown,
                nullability: NullabilityIR::Nullable,
                digits: Default::default(),
            }),
            value: StaticValue::None,
        }));
    };
    let field = operand_field(operand, own);
    if converts(column, own) {
        ExpressionIR::CastIR(Arc::new(CastIR {
            span,
            value_type: column.type_ref.clone(),
            value: field,
            target: column.type_ref.clone(),
        }))
    } else {
        field
    }
}

/// Whether an operand's value is another number for the server than that of the set's column: an Int
/// beside Decimals, or a Decimal of other places. More digits before the point change none, and a
/// column without digits has none to give.
fn converts(column: &RowFieldIR, own: &RowFieldIR) -> bool {
    let scale = |field: &RowFieldIR| field.type_ref.digits.0.map(|digits| digits.scale);
    column.type_ref.canonical_name == "Decimal"
        && scale(column).is_some()
        && (own.type_ref.canonical_name != "Decimal" || scale(own) != scale(column))
}

/// The number of each row among those with its `keys`. Which of these has which number shows nowhere.
fn row_number(
    partition_by: Vec<ExpressionIR>,
    span: &Arc<pietto_ir::ir::model::SourceSpan>,
) -> ExpressionIR {
    ExpressionIR::WindowCallIR(Arc::new(WindowCallIR {
        span: span.clone(),
        value_type: int_type(),
        identity: Arc::new(WindowFunctionIdentityIR {
            namespace: Vec::new(),
            name: "row_number".to_owned(),
            role: WindowFunctionRoleIR::WindowFunction,
        }),
        arguments: Vec::new(),
        spec: Arc::new(WindowSpecIR {
            partition_by,
            order_by: Vec::new(),
            span: span.clone(),
            frame: None,
        }),
        null_treatment: None,
        null_treatment_is_explicit: false,
        nth_direction: None,
        nth_direction_is_explicit: false,
        named_use: None,
    }))
}

/// The rows that a set which compares them groups, as a derived table, and its name.
pub(crate) fn mysql_rows() -> (String, String) {
    (format!("(\n{OPERANDS}\n) AS `u`"), "u".to_owned())
}

/// The SQL of a set that MySQL's own UNION computes: the SELECTs of its operands alone. A UNION
/// DISTINCT can keep -0.0 beside 0.0. In the table of one that is `read`, an index lookup finds no
/// NULL, and a semijoin takes different rows for one.
// server fault: null-missed-in-a-distinct-union, rows-of-a-distinct-union-taken-for-one
pub(crate) fn mysql_union(relation: &RelationIR, read: bool) -> SqlResultOf<Option<String>> {
    let Some(set) = &relation.set else {
        return Ok(None);
    };
    let fields = &relation.row_schema.fields;
    // MySQL cuts a value that the common type of the operands' columns, which is a DECIMAL of 65
    // digits at most, does not hold, without an error or a warning.
    let unsized_column = (fields.iter()).find(|column| {
        column.type_ref.canonical_name == "Decimal" && column.type_ref.digits.0.is_none()
    });
    if let Some(column) = unsized_column {
        return Err(mysql_error(format!(
            "The column {} of a set operation is a Decimal without a known precision and scale, whose values MySQL can cut without an error; declare the field that it reads as Decimal(p, s) in its shape",
            column.name
        )));
    }
    if set.kind == SetKindIR::Intersect && set.operands.len() > MYSQL_INTERSECT {
        return Err(mysql_error(format!(
            "An `intersect` takes at most {MYSQL_INTERSECT} operands; combine some of them in another table or query first"
        )));
    }
    let own = set.kind == SetKindIR::RecursiveUnion
        || set.kind == SetKindIR::Union
            && !(set.distinct && (read || fields.iter().any(|column| is_float(column))));
    Ok(own.then(|| OPERANDS.to_owned()))
}

/// The HAVING of a set that compares rows, by the operands that its groups have rows of.
pub(crate) fn mysql_having(relation: &RelationIR, set: &SetIR) -> SqlResultOf<Option<String>> {
    let [tag, _] = mysql_names(relation);
    let tag = quote(&tag, "column identifier")?;
    let last = set.operands.len();
    let tests: Vec<String> = match set.kind {
        SetKindIR::Union | SetKindIR::RecursiveUnion => return Ok(None),
        SetKindIR::Except => vec![format!("MAX({tag}) = 1")],
        SetKindIR::Intersect => (1..=last)
            .map(|place| match place {
                1 => format!("MIN({tag}) = 1"),
                _ if place == last => format!("MAX({tag}) = {last}"),
                _ => format!("MAX({tag} = {place}) = 1"),
            })
            .collect(),
    };
    Ok(Some(tests.join(" AND ")))
}

/// Write the SELECTs of the operands of each set in its SQL. `relations` are those of a statement, and
/// `bodies` the SQL of each, `sql` that of the last one, whose place none of `bodies` has.
pub(crate) fn in_place(
    relations: &[Arc<RelationIR>],
    bodies: &mut [String],
    sql: &mut String,
) -> SqlResultOf<()> {
    let symbols = relations.iter().map(|item| &item.symbol);
    let places: HashMap<&Arc<SymbolId>, usize> = symbols.zip(0..).collect();
    for (at, relation) in relations.iter().enumerate() {
        let Some(set) = &relation.set else { continue };
        let selects = set.operands.iter().map(|operand| {
            let place = places
                .get(&operand.source.target)
                .filter(|place| **place < at);
            place
                .and_then(|place| bodies.get_mut(*place))
                .map(std::mem::take)
                .ok_or_else(|| mysql_error("A set operation is written after its operands"))
        });
        let selects = selects.collect::<SqlResultOf<Vec<_>>>()?;
        let body = bodies.get_mut(at).unwrap_or(&mut *sql);
        if set.kind == SetKindIR::RecursiveUnion {
            let tail = body
                .strip_prefix(OPERANDS)
                .ok_or_else(|| mysql_error("A recursive set requires its own statement"))?;
            // As `row_marker`: what a guard of a reader asks of the walk stands after its columns.
            let asked = relation.projections.iter();
            let asked = asked.skip(relation.row_schema.fields.len()).map(|item| {
                let name = quote(
                    item.name.as_deref().unwrap_or_default(),
                    "column identifier",
                )?;
                let value = render_mysql_expression(&item.expression)?;
                Ok(format!(", {value} AS {name}"))
            });
            let marker = asked.collect::<SqlResultOf<String>>()?;
            let rows =
                recursive::render(recursive::Target::MySql, relation, set, &selects, &marker)?;
            *body = format!("{rows}{tail}");
            continue;
        }
        let own = set.distinct && body.starts_with(OPERANDS);
        let union = if own { "DISTINCT" } else { "ALL" };
        *body = body.replacen(OPERANDS, &selects.join(&format!("\nUNION {union}\n")), 1);
    }
    Ok(())
}
