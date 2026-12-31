//! What the texts of declarations say of a value before types are known: whether it is None in no
//! row, and whether it is a time or a Duration.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, LiteralExpr, LiteralValue, NameExpr, NameOrDotted, Nullability,
    ShapeDef, Span, TypeDef, TypeExpr,
};
use pyvalue::PyInt;

use crate::semantic::aggregates::{
    aggregates_rows, expressions_below, is_null_literal, is_semantic_aggregate_call,
    quantile_places, simple_callee,
};
use crate::semantic::catalog::{CIVIL_DATE_PART_NAMES, builtin_signature};
use crate::semantic::decimal_quotients::{self, Core, Part};
use crate::semantic::decimal_rounding::Rounding;
use crate::semantic::decimal_types::{self, DecimalType};
use crate::semantic::expressions::{
    _decimal_part, _literal_value_type, _rounding_mode, _static_literal, NameExprs, StaticLiteral,
};
use crate::semantic::window_analysis::_WINDOW_AGGREGATE_NAMES;

/// What a value is, as far as the texts of the declarations say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// It is None in no row.
    pub never_none: bool,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Other,
    /// Integer division truncates even inside a Decimal expression.
    Integer,
    /// A Float promotes a literal with a dot.
    Float,
    /// A declared Decimal, whose average can be rounded as a fraction.
    Decimal(Option<DecimalType>),
    /// A date or a time of day: the difference of two is a Duration.
    Time,
    Duration,
    /// A `Bytes` or `Json`, which not every target counts.
    Uncounted,
    /// A collected relation, whole.
    List,
}

/// The declaration of a type that another type names so; `None` for a built-in one.
pub type TypeNames<'a> = &'a dyn Fn(&str) -> Option<Id<TypeDef>>;

/// How many declarations of types name one another. A type behind more of them may be anything.
const DEEPEST_TYPE: usize = 100;

/// The fields of the source that has the shape `shape`.
#[must_use]
pub fn shape_fields(
    ast: &Ast,
    shape: Id<ShapeDef>,
    types: TypeNames<'_>,
) -> IndexMap<String, Known> {
    (ast.get(shape).fields().into_iter())
        .map(|field| {
            let field = ast.get(field);
            (field.name.clone(), of_type(ast, field.type_expr, types))
        })
        .collect()
}

/// The columns of a set operation over `operands`, which it matches by place; the first one names them.
#[must_use]
pub fn set_fields(operands: Vec<IndexMap<String, Known>>) -> IndexMap<String, Known> {
    let mut operands = operands.into_iter();
    let mut fields = operands.next().unwrap_or_default();
    for operand in operands {
        for (place, field) in fields.values_mut().enumerate() {
            let other = operand.get_index(place).map(|(_, known)| *known);
            let other = other.unwrap_or_default();
            *field = Known {
                never_none: field.never_none && other.never_none,
                kind: field.kind.or(other.kind),
            };
        }
    }
    fields
}

/// What a value of the type `declared` is.
#[must_use]
pub fn of_type(ast: &Ast, declared: Id<TypeExpr>, types: TypeNames<'_>) -> Known {
    let written = ast.get(declared);
    let (mut current, mut nullable) = (declared, false);
    for _ in 0..DEEPEST_TYPE {
        let named = ast.get(current);
        nullable |= named.nullability == Nullability::Nullable;
        match types(&named.name) {
            Some(alias) => current = ast.get(alias).base,
            None => break,
        }
    }
    let named = ast.get(current);
    // The name of another type may stand for one that allows None.
    let never_none = written.nullability == Nullability::NotNull
        || !nullable && SCALARS.contains(&named.name.as_str());
    Known {
        never_none,
        kind: Kind::declared(ast, current),
    }
}

/// The types whose name alone says that a field is never None.
const SCALARS: [&str; 10] = [
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Float",
    "Instant",
    "Int",
    "Text",
    "Timestamp",
    "UUID",
];

/// Whether `value` is None wherever every field of a row is whose binding `row` admits: an operand of
/// it that is one makes it None.
pub(crate) fn is_none_without(ast: &Ast, value: Expr, row: &dyn Fn(&str) -> bool) -> bool {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Expr::DottedNameExpr(id) if row(&ast.get(id).parts[0]) => return true,
            Expr::UnaryExpr(id) => pending.push(ast.get(id).operand),
            Expr::BinaryExpr(id) if !["and", "or"].contains(&ast.get(id).operator.as_str()) => {
                pending.extend([ast.get(id).left, ast.get(id).right]);
            }
            Expr::ComparisonExpr(id) => pending.extend([ast.get(id).left, ast.get(id).right]),
            Expr::CastExpr(id) => pending.push(ast.get(id).value),
            Expr::CallExpr(id) => {
                let node = ast.get(id);
                let strict = matches!(node.callee, NameOrDotted::NameExpr(callee)
                    if STRICT.contains(&ast.get(callee).name.as_str()));
                pending.extend(node.arguments.iter().filter(|_| strict));
            }
            _ => {}
        }
    }
    false
}

/// Functions of one row that give None for a None.
const STRICT: [&str; 13] = [
    "abs",
    "date_trunc",
    "day",
    "hour",
    "lower",
    "minute",
    "month",
    "quarter",
    "round",
    "trim",
    "upper",
    "week",
    "year",
];

/// The literal arguments of a round, after following any local names.
pub(crate) fn round_spec(
    ast: &Ast,
    id: Id<CallExpr>,
    lets: Option<&NameExprs>,
) -> Option<(i64, Rounding)> {
    let arguments = &ast.get(id).arguments;
    if arguments.len() > 3 {
        return None;
    }
    let places = match arguments.get(1) {
        None => 0,
        Some(&value) => {
            let StaticLiteral::Int(Some(n)) = _static_literal(ast, value, lets)? else {
                return None;
            };
            decimal_quotients::round_places(n)?
        }
    };
    let mode = match arguments.get(2) {
        None => Rounding::HalfAwayFromZero,
        Some(&value) => _rounding_mode(ast, value, lets).ok()?,
    };
    Some((places, mode))
}

/// Whether `value` is a `round` that computes with an average, which makes it None for a group without
/// rows whatever it reads beside it.
pub(crate) fn rounds_an_average(ast: &Ast, value: Expr) -> bool {
    let mut pending: Vec<Expr> = match value {
        Expr::CallExpr(id) if simple_callee(ast, id) == Some("round") => {
            ast.get(id).arguments.first().copied().into_iter().collect()
        }
        _ => Vec::new(),
    };
    while let Some(value) = pending.pop() {
        match value {
            Expr::UnaryExpr(id) => pending.push(ast.get(id).operand),
            Expr::BinaryExpr(id) => pending.extend([ast.get(id).left, ast.get(id).right]),
            Expr::CallExpr(id) if simple_callee(ast, id) == Some("avg") => return true,
            _ => {}
        }
    }
    false
}

/// What `value` is, whose names `field` reads.
#[must_use]
pub fn known(ast: &Ast, value: Expr, field: &dyn Fn(&[String]) -> Known) -> Known {
    known_through(ast, value, field, &|_| None, None, None)
}

/// As `known`, looking through a change of rows at any depth in the expression.
pub(crate) fn known_through(
    ast: &Ast,
    value: Expr,
    field: &dyn Fn(&[String]) -> Known,
    inner: &impl Fn(Expr) -> Option<Expr>,
    lets: Option<&NameExprs>,
    mut parts: Option<&mut HashMap<Expr, Kind>>,
) -> Known {
    let mut of = |value: Expr| {
        let known = known_through(ast, value, field, inner, lets, parts.as_deref_mut());
        if let Some(parts) = parts.as_deref_mut() {
            parts.insert(value, known.kind);
        }
        known
    };
    let value = inner(value).unwrap_or(value);
    match value {
        Expr::NameExpr(id) => field(std::slice::from_ref(&ast.get(id).name)),
        Expr::DottedNameExpr(id) => field(&ast.get(id).parts),
        Expr::ParameterRefExpr(id) => {
            let parameter = ast.get(id);
            Known {
                never_none: parameter.nullability == Nullability::NotNull,
                kind: Kind::of(&parameter.type_name),
            }
        }
        Expr::LiteralExpr(id) => Known {
            never_none: !matches!(ast.get(id).value, LiteralValue::None),
            kind: match ast.get(id).value {
                LiteralValue::Int(_) => Kind::Integer,
                LiteralValue::Decimal(_) => Kind::Decimal(_literal_value_type(ast, id).digits.0),
                LiteralValue::Float(_) => Kind::Float,
                _ => Kind::Other,
            },
        },
        Expr::UnaryExpr(id) if ast.get(id).operator != "not" => of(ast.get(id).operand),
        Expr::UnaryExpr(id) => Known {
            never_none: of(ast.get(id).operand).never_none,
            kind: Kind::Other,
        },
        Expr::ComparisonExpr(id) => Known {
            never_none: of(ast.get(id).left).never_none && of(ast.get(id).right).never_none,
            kind: Kind::Other,
        },
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            let (one, other) = (of(node.when_true), of(node.when_false));
            Known {
                never_none: one.never_none && other.never_none,
                kind: one
                    .kind
                    .or(other.kind)
                    .branches(ast, &[(node.when_true, one), (node.when_false, other)]),
            }
        }
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let (left, right) = (of(node.left), of(node.right));
            let kind = match (node.operator.as_str(), left.kind, right.kind) {
                ("-", Kind::Time, Kind::Time) => Kind::Duration,
                ("+" | "-", Kind::Time, _) | ("+", _, Kind::Time) => Kind::Time,
                ("/", Kind::Duration, Kind::Duration) => Kind::Other,
                (op @ ("+" | "-" | "*" | "/" | "%"), a, b) if a.decimal_pair(b) => {
                    let digits = a
                        .digits(ast, node.left)
                        .zip(b.digits(ast, node.right))
                        .and_then(|(a, b)| decimal_quotients::arithmetic(op, a, b)?.ok());
                    Kind::Decimal(digits.map(|result| result.digits))
                }
                ("%", Kind::Integer, Kind::Integer) => Kind::Integer,
                ("+" | "-" | "*" | "/", left, right) => left.or(right),
                _ => Kind::Other,
            };
            Known {
                never_none: left.never_none
                    && right.never_none
                    && matches!(node.operator.as_str(), "+" | "-" | "*" | "and" | "or"),
                kind,
            }
        }
        Expr::CallExpr(id) => {
            let node = ast.get(id);
            let NameOrDotted::NameExpr(callee) = node.callee else {
                return Known::default();
            };
            let name = ast.get(callee).name.as_str();
            if matches!(name, "coalesce" | "nullif") {
                // A literal None takes the common type. An unknown field does not.
                let inputs: Vec<_> = node
                    .arguments
                    .iter()
                    .copied()
                    .filter(|&input| !is_null_literal(ast, input))
                    .map(|input| (input, of(input)))
                    .collect();
                let mut result = inputs
                    .iter()
                    .map(|&(_, value)| value)
                    .reduce(|left, right| Known {
                        never_none: left.never_none || right.never_none,
                        kind: match (left.kind, right.kind) {
                            (one, other) if one.decimal_pair(other) => one.or(other),
                            (one, other) if one == other => one,
                            _ => Kind::Other,
                        },
                    })
                    .unwrap_or_default();
                result.kind = result.kind.branches(ast, &inputs);
                result.never_none &= name == "coalesce";
                return result;
            }
            if name == "round"
                && let Some(&argument) = node.arguments.first()
            {
                // Keep the operand types for rule R without retyping nested rounds.
                let mut kinds = HashMap::new();
                let first = known_through(ast, argument, field, inner, lets, Some(&mut kinds));
                kinds.insert(argument, first.kind);
                let rounded = || {
                    let (places, mode) = round_spec(ast, id, lets)?;
                    let fraction = decimal_quotients::fraction(argument, &|&part| {
                        if matches!(kinds.get(&part), Some(Kind::Decimal(_))) {
                            _decimal_part(ast, inner(part).unwrap_or(part))
                        } else {
                            Part::Whole
                        }
                    });
                    let digits = fraction
                        .read(|&part| {
                            kinds
                                .get(&part)
                                .and_then(|kind| kind.digits(ast, part))
                                .ok_or(())
                        })
                        .ok()?;
                    Some(digits.at(places, mode).ok()?.digits)
                };
                return Known {
                    never_none: false,
                    kind: match first.kind {
                        Kind::Decimal(_) => Kind::Decimal(rounded()),
                        Kind::Float => Kind::Float,
                        _ => Kind::Other,
                    },
                };
            }
            let first = node.arguments.first().map(|value| of(*value));
            let first = first.unwrap_or_default();
            match name {
                // A test of a group.
                "any" | "all" if is_semantic_aggregate_call(ast, value) => Known {
                    never_none: true,
                    kind: Kind::Other,
                },
                "count" | "count_distinct" => Known {
                    never_none: true,
                    kind: Kind::Integer,
                },
                name if (node.arguments.len() == 1
                    && (name == "sign" || CIVIL_DATE_PART_NAMES.contains(&name)))
                    || (name == "months_between" && node.arguments.len() == 2)
                    || (name == "grouping_id" && !node.arguments.is_empty()) =>
                {
                    Known {
                        never_none: false,
                        kind: Kind::Integer,
                    }
                }
                "sum" => Known {
                    never_none: true,
                    kind: match first.kind {
                        Kind::Decimal(digits) => {
                            Kind::Decimal(digits.map(|d| decimal_types::sum(d).digits))
                        }
                        other => other,
                    },
                },
                "abs" => first,
                "days" | "hours" | "microseconds" | "milliseconds" | "minutes" | "seconds"
                | "timedelta" | "weeks" => Known {
                    never_none: false,
                    kind: Kind::Duration,
                },
                "total_seconds" if node.arguments.len() == 1 => Known {
                    never_none: false,
                    kind: Kind::Decimal(crate::semantic::times::SECONDS.0),
                },
                "date_trunc" | "date_bin" | "now" => Known {
                    never_none: false,
                    kind: Kind::Time,
                },
                "avg" | "median" | "quantile" if first.kind == Kind::Integer => Known {
                    never_none: false,
                    kind: Kind::Float,
                },
                "avg" if let Kind::Decimal(digits) = first.kind => Known {
                    never_none: false,
                    kind: Kind::Decimal(
                        digits
                            .and_then(|d| decimal_quotients::unrounded(Core::Average(d)).ok())
                            .map(|v| v.digits),
                    ),
                },
                "median" | "quantile" if let Kind::Decimal(digits) = first.kind => Known {
                    never_none: false,
                    kind: Kind::Decimal(digits.and_then(|value| {
                        Some(
                            decimal_types::quantile(value, quantile_places(ast, id)?)
                                .ok()?
                                .digits,
                        )
                    })),
                },
                "median" | "quantile" if first.kind == Kind::Float => Known {
                    never_none: false,
                    kind: Kind::Float,
                },
                "min" | "max" | "avg" | "first" | "last" => Known {
                    never_none: false,
                    kind: first.kind,
                },
                name => {
                    let arity = i64::try_from(node.arguments.len()).unwrap_or(i64::MAX);
                    let signature = builtin_signature(name, arity);
                    Known {
                        never_none: false,
                        kind: signature.map_or(Kind::Other, |found| Kind::of(&found.return_type)),
                    }
                }
            }
        }
        Expr::WindowExpr(id) => {
            let id = ast.get(id).call;
            let call = ast.get(id);
            let NameOrDotted::NameExpr(callee) = call.callee else {
                return Known::default();
            };
            // Count and average have the same result type over a frame as
            // over a group, even if their input has a different type.
            match ast.get(callee).name.as_str() {
                name if _WINDOW_AGGREGATE_NAMES.contains(&name) => of(Expr::CallExpr(id)),
                "rank" | "dense_rank" | "row_number" | "ntile" => Known {
                    never_none: true,
                    kind: Kind::Integer,
                },
                "percent_rank" | "cume_dist" => Known {
                    never_none: true,
                    kind: Kind::Float,
                },
                "lag" | "lead" | "first_value" | "last_value" | "nth_value" => Known {
                    never_none: false,
                    kind: call
                        .arguments
                        .first()
                        .map_or(Kind::Other, |&arg| of(arg).kind),
                },
                _ => Known::default(),
            }
        }
        Expr::CastExpr(id) => {
            let node = ast.get(id);
            let input = of(node.value);
            let target = ast.get(node.target);
            Known {
                never_none: input.never_none,
                kind: if target.name == "Decimal" && target.arguments.is_empty() {
                    Kind::Decimal(input.kind.digits(ast, node.value))
                } else {
                    Kind::declared(ast, node.target)
                },
            }
        }
        Expr::IsNullExpr(_) => Known {
            never_none: true,
            kind: Kind::Other,
        },
        Expr::CollectRelationExpr(_) => Known {
            never_none: false,
            kind: Kind::List,
        },
        _ => Known::default(),
    }
}

/// What the member `value` of a model is, and whether it is a measure; `read` says the same of what
/// it reads.
#[must_use]
pub fn of_member(
    ast: &Ast,
    value: Expr,
    read: &dyn Fn(&[String]) -> (Known, bool),
) -> (Known, bool) {
    let measure = expressions_below(ast, value).any(|part| match part {
        Expr::NameExpr(id) => read(std::slice::from_ref(&ast.get(id).name)).1,
        Expr::DottedNameExpr(id) => read(&ast.get(id).parts).1,
        _ => aggregates_rows(ast, part),
    });
    let known = known(ast, value, &|parts| read(parts).0);
    (known, measure)
}

/// What a member is over a path, whose row may be missing: a measure takes that as no row.
#[must_use]
pub fn over_a_path((known, measure): (Known, bool)) -> (Known, bool) {
    let never_none = known.never_none && measure;
    (
        Known {
            never_none,
            ..known
        },
        measure,
    )
}

impl Kind {
    /// The kind of a built-in type.
    pub(crate) fn of(name: &str) -> Self {
        match name {
            "Date" | "Timestamp" | "Instant" => Self::Time,
            "Duration" => Self::Duration,
            "Decimal" => Self::Decimal(None),
            "Int" => Self::Integer,
            "Float" => Self::Float,
            "Bytes" | "Json" => Self::Uncounted,
            _ => Self::Other,
        }
    }

    fn declared(ast: &Ast, ty: Id<TypeExpr>) -> Self {
        if ast.get(ty).name != "Decimal" {
            return Self::of(&ast.get(ty).name);
        }
        Self::Decimal(crate::semantic::analyzer::declared_digits(ast, ty, &Default::default()).0)
    }

    fn decimal_pair(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Decimal(_), Self::Decimal(_) | Self::Integer)
                | (Self::Integer, Self::Decimal(_))
        )
    }

    /// The digits of a known operand beside a Decimal (T1).
    pub(crate) fn digits(self, ast: &Ast, mut value: Expr) -> Option<DecimalType> {
        match self {
            Self::Decimal(digits) => digits,
            Self::Integer => {
                while let Expr::UnaryExpr(id) = value {
                    value = ast.get(id).operand;
                }
                if let Expr::LiteralExpr(id) = value {
                    return _literal_value_type(ast, id)
                        .digits
                        .0
                        .or(Some(decimal_types::INT));
                }
                Some(decimal_types::INT)
            }
            _ => None,
        }
    }

    /// A mixed branch can have an Int literal with fewer than 19 digits.
    fn branches(self, ast: &Ast, inputs: &[(Expr, Known)]) -> Self {
        if !matches!(self, Self::Decimal(None)) {
            return self;
        }
        let digits = inputs
            .iter()
            .filter(|(part, _)| !is_null_literal(ast, *part))
            .map(|(part, value)| value.kind.digits(ast, *part))
            .collect::<Option<Vec<_>>>();
        Self::Decimal(digits.map(|values| decimal_types::branches(&values).digits))
    }

    fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Decimal(one), Self::Decimal(other)) => Self::Decimal(
                one.zip(other)
                    .map(|(a, b)| decimal_types::branches(&[a, b]).digits),
            ),
            (Self::Integer, Self::Decimal(_)) | (Self::Decimal(_), Self::Integer) => {
                Self::Decimal(None)
            }
            (Self::Other, _) | (Self::Integer | Self::Decimal(_), Self::Float) => other,
            (
                Self::Integer | Self::Float | Self::Decimal(_),
                Self::Duration | Self::Time | Self::List | Self::Uncounted,
            ) => other,
            _ => self,
        }
    }
}

/// What the `sum` `call` is over no rows: 0, of its type.
pub fn sum_zero(
    ast: &mut Ast,
    call: Id<CallExpr>,
    field: &dyn Fn(&[String]) -> Known,
    place: &dyn Fn() -> Span,
) -> Expr {
    let value = (ast.get(call).arguments.first()).map(|value| known(ast, *value, field));
    let zero = Expr::LiteralExpr(ast.push(LiteralExpr {
        span: place(),
        value: LiteralValue::Int(PyInt::from(0)),
    }));
    if value.unwrap_or_default().kind == Kind::Duration {
        written(ast, "seconds", vec![zero], place)
    } else {
        zero
    }
}

/// The call of the function `name` with `arguments`.
pub(crate) fn written(
    ast: &mut Ast,
    name: &str,
    arguments: Vec<Expr>,
    place: &dyn Fn() -> Span,
) -> Expr {
    let callee = ast.push(NameExpr {
        span: place(),
        name: name.to_owned(),
    });
    Expr::CallExpr(ast.push(CallExpr {
        span: place(),
        callee: NameOrDotted::NameExpr(callee),
        arguments,
        aggregate_order_by: Vec::new(),
        by: None,
    }))
}
