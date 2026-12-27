//! Set operations of a single file. `lower_file_relations` writes one as a table or query that
//! selects every column of a private source, whose connector names the operation and its operands
//! ([`FILE_SET`]). The rows of that source follow from those of its operands: a column has the
//! type that a conditional over the operands' values at its place would have.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, LetClause, LiteralExpr, LiteralValue, Script, SelectItem,
    SetOperationKind, SetOperationQuantifier, SourceDef,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use crate::semantic::emission_warnings::_untyped_all_null_output;
use crate::semantic::expressions::{
    _branch_digits, _canonical_resolved_type, _membership_canonical_type, TypeExpansions,
};
use crate::semantic::joins::_field_value_type;
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::relation_schemas::{_projection_output_name, _unknown_row_field};
use crate::semantic::source_connectors::{_callee_name, FILE_SET};

/// The types whose values a set operation other than UNION ALL compares.
const COMPARED: &[&str] = &[
    "Bool",
    "Int",
    "Text",
    "Date",
    "Timestamp",
    "Duration",
    "Instant",
    "UUID",
    "Decimal",
    "Float",
];

/// The set operation that a private source stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetInputs {
    pub kind: SetOperationKind,
    pub quantifier: SetOperationQuantifier,
    pub operands: Vec<SetInput>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetInput {
    /// The operand's name, at the place where it is written.
    pub name: Id<LiteralExpr>,
    pub relation: Option<Relation>,
    /// The places of its outputs that hold only None, which the other operands type.
    pub nulls: Vec<usize>,
    /// The place of the first of its outputs that has no name.
    pub unnamed: Option<usize>,
}

pub type SetSources = IndexMap<Id<SourceDef>, SetInputs>;

/// The first arguments of the connector: the places of the operation and of its quantifier.
#[must_use]
pub fn operation(kind: SetOperationKind, quantifier: SetOperationQuantifier) -> [usize; 2] {
    let kind = (SetOperationKind::ALL.iter()).position(|item| *item == kind);
    let quantifier = (SetOperationQuantifier::ALL.iter()).position(|item| *item == quantifier);
    [kind.unwrap_or_default(), quantifier.unwrap_or_default()]
}

/// The names of the operands of the set operation that `source` stands for; none for another source.
pub fn operand_names(
    ast: &Ast,
    source: Id<SourceDef>,
) -> impl Iterator<Item = (Id<LiteralExpr>, &str)> {
    let arguments: &[Expr] = match ast.get(source).connector {
        Expr::CallExpr(call) if _callee_name(ast, call) == FILE_SET => &ast.get(call).arguments,
        _ => &[],
    };
    (arguments.iter().skip(2)).filter_map(|argument| match argument {
        Expr::LiteralExpr(name) => match &ast.get(*name).value {
            LiteralValue::Str(text) => Some((*name, &**text)),
            _ => None,
        },
        _ => None,
    })
}

/// The set operations of a file with the relations that their operands name, and a PIE-S2301 at
/// each operand that names none.
pub fn resolve_set_inputs(
    ast: &Ast,
    script: Id<Script>,
    relations: &IndexMap<String, Definition>,
) -> (SetSources, Vec<Arc<Diagnostic>>) {
    let (mut found, mut diagnostics) = (SetSources::new(), Vec::new());
    for definition in &ast.get(script).definitions {
        let Definition::SourceDef(source) = *definition else {
            continue;
        };
        let Expr::CallExpr(call) = ast.get(source).connector else {
            continue;
        };
        if _callee_name(ast, call) != FILE_SET {
            continue;
        }
        let place = |argument: Option<&Expr>| match argument {
            Some(Expr::LiteralExpr(id)) => match &ast.get(*id).value {
                LiteralValue::Int(value) => value.decimal_unlimited().parse::<usize>().ok(),
                _ => None,
            },
            _ => None,
        };
        let arguments = &ast.get(call).arguments;
        let kind = place(arguments.first()).and_then(|at| SetOperationKind::ALL.get(at));
        let quantifier = place(arguments.get(1)).and_then(|at| SetOperationQuantifier::ALL.get(at));
        let Some((kind, quantifier)) = kind.zip(quantifier) else {
            continue;
        };
        let mut operands = Vec::new();
        for (name, text) in operand_names(ast, source) {
            let relation = match relations.get(text) {
                Some(Definition::SourceDef(id)) => Some(Relation::SourceDef(*id)),
                Some(Definition::TableDef(id)) => Some(Relation::TableDef(*id)),
                Some(Definition::QueryDef(id)) => Some(Relation::QueryDef(*id)),
                _ => {
                    let message = format!("Unknown relation: {text}");
                    diagnostics.push(at_operand(ast, name, "PIE-S2301", message));
                    None
                }
            };
            let (nulls, unnamed) = relation
                .as_ref()
                .map(|relation| outputs(ast, relation))
                .unwrap_or_default();
            operands.push(SetInput {
                name,
                relation,
                nulls,
                unnamed,
            });
        }
        found.insert(
            source,
            SetInputs {
                kind: *kind,
                quantifier: *quantifier,
                operands,
            },
        );
    }
    (found, diagnostics)
}

/// The places of the outputs of a relation that hold only None, and its first without a name.
fn outputs(ast: &Ast, relation: &Relation) -> (Vec<usize>, Option<usize>) {
    let (items, lets): (&Vec<Id<SelectItem>>, Option<Id<LetClause>>) = match relation {
        Relation::SourceDef(_) => return Default::default(),
        Relation::TableDef(id) => (&ast.get(*id).select_items, ast.get(*id).let_clause),
        Relation::QueryDef(id) => (&ast.get(*id).select_items, ast.get(*id).let_clause),
    };
    let lets = (lets.into_iter())
        .flat_map(|clause| &ast.get(clause).bindings)
        .map(|binding| (ast.get(*binding).name.clone(), *binding))
        .collect();
    let nulls = (items.iter().enumerate())
        .filter(|(_, item)| _untyped_all_null_output(ast, ast.get(**item).expression, &lets, &[]))
        .map(|(place, _)| place)
        .collect();
    let unnamed = (items.iter()).position(|item| _projection_output_name(ast, *item).is_none());
    (nulls, unnamed)
}

/// Why a set operation has no rows of a known type.
enum Misfit {
    /// An operand's rows are not known.
    Input(usize),
    /// An output of an operand has no name.
    Unnamed(usize, usize),
    Width,
    /// The type of an operand's column is not known.
    Unknown(usize, usize),
    /// Its type does not go with that of the first typed operand.
    Type(usize, usize, usize),
    /// Every operand has only None there.
    Untyped(usize),
    /// The operation compares rows, and takes no value of this type.
    Equality(usize, usize),
}

/// The columns of a set operation, or everything that keeps it from having them.
fn columns(
    ast: &Ast,
    set: &SetInputs,
    rows: &[Option<Arc<RowSchema>>],
    type_expansions: &TypeExpansions,
) -> Result<Vec<Arc<RowField>>, Vec<Misfit>> {
    let unnamed = (set.operands.iter().enumerate())
        .filter_map(|(operand, input)| Some(Misfit::Unnamed(operand, input.unnamed?)));
    let unnamed: Vec<_> = unnamed.collect();
    if !unnamed.is_empty() {
        return Err(unnamed);
    }
    let known: Vec<&Arc<RowSchema>> = (rows.iter().flatten())
        .filter(|rows| !rows.is_unknown)
        .collect();
    if known.len() != set.operands.len() {
        let missing = (rows.iter().enumerate())
            .filter(|(_, rows)| rows.as_ref().is_none_or(|rows| rows.is_unknown));
        return Err(missing.map(|(place, _)| Misfit::Input(place)).collect());
    }
    let Some(first) = known.first() else {
        return Err(Vec::new());
    };
    if known
        .iter()
        .any(|rows| rows.fields.len() != first.fields.len())
    {
        return Err(vec![Misfit::Width]);
    }
    let compares =
        set.kind != SetOperationKind::Union || set.quantifier == SetOperationQuantifier::Distinct;
    let (mut found, mut misfits) = (Vec::new(), Vec::new());
    for (place, name) in first.fields.keys().enumerate() {
        let before = misfits.len();
        let mut states = Vec::new();
        // The typed operands and the types of their columns.
        let mut typed: Vec<(usize, Arc<ValueType>)> = Vec::new();
        for (operand, rows) in known.iter().enumerate() {
            let Some((_, field)) = rows.fields.get_index(place) else {
                continue;
            };
            if set.operands[operand].nulls.contains(&place) {
                states.push(EffectiveNullability::Nullable);
                continue;
            }
            states.push(field.nullability);
            if field.resolved_type.kind == TypeKind::Unknown {
                misfits.push(Misfit::Unknown(operand, place));
                continue;
            }
            typed.push((
                operand,
                Arc::new(ValueType {
                    resolved_type: Arc::clone(&field.resolved_type),
                    nullability: field.nullability,
                    kind: ValueTypeKind::Known,
                    digits: field.digits,
                }),
            ));
        }
        if misfits.len() > before {
            continue;
        }
        let types: Vec<Arc<ValueType>> = typed.iter().map(|(_, value)| Arc::clone(value)).collect();
        if types.is_empty() {
            misfits.push(Misfit::Untyped(place));
            continue;
        }
        let common = |types: &[Arc<ValueType>]| {
            _membership_canonical_type(ast, types, Some(type_expansions))
        };
        let Some(resolved_type) = common(&types) else {
            // The first operand that does not go with those before it.
            let at = (2..=types.len()).find(|end| common(&types[..*end]).is_none());
            let at = at.unwrap_or(types.len()) - 1;
            misfits.push(Misfit::Type(typed[at].0, typed[0].0, place));
            continue;
        };
        let digits = _branch_digits(ast, &resolved_type, &types, Some(type_expansions));
        if compares
            && !(resolved_type.kind == TypeKind::Builtin
                && COMPARED.contains(&resolved_type.name.as_str()))
        {
            misfits.push(Misfit::Equality(typed[0].0, place));
            continue;
        }
        found.push(Arc::new(RowField {
            name: name.clone(),
            resolved_type,
            nullability: nullability(set.kind, &states),
            definition: None,
            elements: None,
            digits,
        }));
    }
    if misfits.is_empty() {
        Ok(found)
    } else {
        Err(misfits)
    }
}

fn is_decimal(resolved: &ResolvedType) -> bool {
    resolved.kind == TypeKind::Builtin && resolved.name == "Decimal"
}

/// The law of a project's set columns (`resolved_set_nullability`).
fn nullability(kind: SetOperationKind, states: &[EffectiveNullability]) -> EffectiveNullability {
    use EffectiveNullability::{NonNull, Nullable, Unknown};
    match kind {
        SetOperationKind::Except => states.first().copied().unwrap_or(Unknown),
        SetOperationKind::Intersect if states.contains(&NonNull) => NonNull,
        _ if states.iter().all(|state| *state == NonNull) => NonNull,
        _ if states.contains(&Unknown) => Unknown,
        _ => Nullable,
    }
}

/// The rows of a set operation from those of its operands. A column whose type is not known stands
/// for all of them: its readers have no error of their own.
#[must_use]
pub fn set_row(
    ast: &Ast,
    set: &SetInputs,
    rows: &[Option<Arc<RowSchema>>],
    type_expansions: &TypeExpansions,
) -> Arc<RowSchema> {
    let fields = match columns(ast, set, rows, type_expansions) {
        Ok(fields) => fields,
        Err(_) => (rows.iter().flatten().take(1))
            .flat_map(|rows| rows.fields.keys())
            .map(|name| _unknown_row_field(name))
            .collect(),
    };
    Arc::new(RowSchema {
        is_unknown: fields.is_empty(),
        fields: (fields.into_iter())
            .map(|field| (field.name.clone(), field))
            .collect(),
        joined: false,
    })
}

/// What keeps a set operation from having its columns. `clean`: nothing else in the file is wrong;
/// an operand of unknown rows or types has its own error otherwise.
pub fn set_diagnostics(
    ast: &Ast,
    set: &SetInputs,
    rows: &[Option<Arc<RowSchema>>],
    type_expansions: &TypeExpansions,
    source: Id<SourceDef>,
    clean: bool,
) -> Vec<Arc<Diagnostic>> {
    let Err(misfits) = columns(ast, set, rows, type_expansions) else {
        return Vec::new();
    };
    let name = |operand: usize, place: usize| {
        let rows = rows.get(operand).and_then(Option::as_ref)?;
        Some(rows.fields.get_index(place)?.0)
    };
    let builtin = |operand: usize, place: usize| {
        let (name, field) = rows.get(operand)?.as_ref()?.fields.get_index(place)?;
        let value = _field_value_type(field);
        let resolved = _canonical_resolved_type(ast, &value, Some(type_expansions))?;
        let builtin = resolved.kind == TypeKind::Builtin;
        builtin.then(|| (operand, name.clone(), resolved.name.clone()))
    };
    let shown = |operand: usize, place: usize| {
        let field = (rows.get(operand).and_then(Option::as_ref))
            .and_then(|rows| rows.fields.get_index(place));
        field.map_or_else(String::new, |(name, field)| {
            let kind = match (is_decimal(&field.resolved_type), field.digits.0) {
                (true, Some(digits)) => format!("Decimal({}, {})", digits.precision, digits.scale),
                (true, None) => "a Decimal without a known precision and scale".to_owned(),
                _ => field.resolved_type.name.clone(),
            };
            format!("`{name}` is {kind}")
        })
    };
    let at = |operand: usize, code: &str, message: String| {
        let name = set.operands.get(operand).map(|operand| operand.name);
        name.map(|name| at_operand(ast, name, code, message))
    };
    let found = misfits.into_iter().filter_map(|misfit| match misfit {
        Misfit::Input(operand) => clean
            .then(|| {
                let message = format!(
                    "Set operand {} has no output whose names and types are all known; bind its \
                     source to a shape",
                    operand + 1
                );
                at(operand, "PIE-S2342", message)
            })
            .flatten(),
        Misfit::Unnamed(operand, place) => clean
            .then(|| {
                let message = format!(
                    "Set operand {}, field {} has no name; write `name = ...` for that output",
                    operand + 1,
                    place + 1
                );
                at(operand, "PIE-S2342", message)
            })
            .flatten(),
        Misfit::Width => {
            let widths = (rows.iter().flatten()).map(|rows| rows.fields.len().to_string());
            let widths: Vec<_> = widths.collect();
            Some(Arc::new(crate::py::diagnostic(
                &ast.get(source).span,
                "PIE-S2342",
                Severity::Error,
                format!("Set operand widths differ: ({}).", widths.join(", ")),
                None,
            )))
        }
        Misfit::Unknown(operand, place) => clean
            .then(|| {
                let message = format!(
                    "Set operand {}, field {}: the type of `{}` is not known, as where it comes \
                     from a None of an earlier query; give it a typed value there, such as `x if \
                     test else None`",
                    operand + 1,
                    place + 1,
                    name(operand, place)?
                );
                at(operand, "PIE-S2343", message)
            })
            .flatten(),
        Misfit::Type(operand, first, place) => {
            let mut message = format!(
                "Set operand {}, field {} needs a type that goes with the others: {} in operand \
                 {}, and {} in operand {}",
                operand + 1,
                place + 1,
                shown(first, place),
                first + 1,
                shown(operand, place),
                operand + 1
            );
            if let Some((one, other)) = builtin(first, place).zip(builtin(operand, place)) {
                message.push_str(&conversion(one, other));
            }
            at(operand, "PIE-S2343", message)
        }
        Misfit::Untyped(place) => {
            let message = format!(
                "Field {} of the set operation is None in every operand, which gives it no type; \
                 select a typed value in one of them, such as `x if test else None`",
                place + 1
            );
            at(0, "PIE-S2343", message)
        }
        Misfit::Equality(operand, place) => {
            let message = format!(
                "Set operand {}, field {}: {}, a type that only `union all` takes: the other set \
                 operations compare rows",
                operand + 1,
                place + 1,
                shown(operand, place)
            );
            at(operand, "PIE-S2344", message)
        }
    });
    found.collect()
}

fn at_operand(ast: &Ast, name: Id<LiteralExpr>, code: &str, message: String) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        &ast.get(name).span,
        code,
        Severity::Error,
        message,
        None,
    ))
}

/// How the message on two columns without a common type ends: with the conversion that gives them
/// one, or with nothing. Each is its operand, its name and its built-in type.
#[must_use]
pub fn conversion(one: (usize, String, String), other: (usize, String, String)) -> String {
    let way = |(operand, name, from): &(usize, String, String), to: &str| {
        let takes = match to {
            "Float" => matches!(from.as_str(), "Int" | "Decimal"),
            "Text" => from == "Int",
            _ => false,
        };
        let operand = operand + 1;
        takes.then(|| {
            format!("; convert the value of `{name}` in operand {operand}, `{name} = {to}(...)`")
        })
    };
    way(&one, &other.2)
        .or_else(|| way(&other, &one.2))
        .unwrap_or_default()
}

/// The table or query that an operand names, if it is one.
#[must_use]
pub fn derived(relation: &Relation) -> Option<TableDefOrQueryDef> {
    match relation {
        Relation::SourceDef(_) => None,
        Relation::TableDef(id) => Some(TableDefOrQueryDef::TableDef(*id)),
        Relation::QueryDef(id) => Some(TableDefOrQueryDef::QueryDef(*id)),
    }
}
