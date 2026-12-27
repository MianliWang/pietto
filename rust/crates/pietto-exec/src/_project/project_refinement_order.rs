//! Mirror of `pietto._project.project_refinement_order` (`src/pietto/_project/project_refinement_order.py`, 174 lines; Pietto 191f0eed).
//!
//! Structural occurrence coordinates and explicit NULL/direction laws.

use std::cmp::Ordering;
use std::sync::Arc;

use pietto_ast::ast_nodes::NullOrder;
use pietto_emit::_project::project_sql_emission_rows::Realization;
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue};
use pietto_sql::sql::null_order::{NullOrderDialect, NullPlace, null_order_sql};
use pyvalue::json::Value as Json;
use pyvalue::{PyInt, PyStr};

use crate::_project::project_refinement_rendering::{
    Arg, Expr, conjunction, disjunction, null_equal,
};
use crate::py::ValueError;

/// A coordinate's address: Python's nested tuple of `str` and `int` (or a bare `int`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CoordinateAddress {
    Int(i64),
    Str(String),
    Tuple(Vec<CoordinateAddress>),
}

/// py: `_project/project_refinement_order.py:18`
#[derive(Debug, Clone, PartialEq)]
pub struct Coordinate {
    pub address: CoordinateAddress,
    pub tag: String,
    pub nullable: bool,
    /// The sorted `(key, value)` items of the realization domain.
    pub domain: Vec<(String, Json)>,
    pub storage: Vec<(String, Json)>,
    /// Each (index, value) is an enclosing branch/presence condition. Inactive
    /// storage must be NULL, even when its original scalar was non-null.
    pub active: Vec<(i64, i64)>,
}

/// How a statement sorts by one key: its direction, where it puts None, and whether it may
/// meet None, for only then does the SQL state the place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyOrder {
    pub descending: bool,
    pub nulls_first: bool,
    pub nullable: bool,
}

impl KeyOrder {
    /// An order the refinement itself adds: ascending, None last.
    pub const ADDED: Self = Self {
        descending: false,
        nulls_first: false,
        nullable: true,
    };

    /// The added order of `coordinate`; an inactive one is None whatever its scalar is.
    pub fn added(coordinate: &Coordinate) -> Self {
        Self {
            nullable: coordinate.nullable || !coordinate.active.is_empty(),
            ..Self::ADDED
        }
    }

    /// The authored order of a key that `realization` realizes.
    pub fn authored(
        direction: &str,
        nulls: NullOrder,
        realization: &Realization,
    ) -> Result<Self, ValueError> {
        if !["asc", "desc"].contains(&direction) {
            return Err(ValueError::new("REFINEMENT_ORDER_DIRECTION"));
        }
        Ok(Self {
            descending: direction == "desc",
            nulls_first: nulls.is_first(),
            nullable: !realization.nullable_false(),
        })
    }

    /// The SQL that places None beside the key.
    pub fn place(self, mysql: bool) -> NullPlace {
        let dialect = if mysql {
            NullOrderDialect::MySql
        } else {
            NullOrderDialect::PostgreSql
        };
        null_order_sql(dialect, self.descending, self.nulls_first, self.nullable)
    }

    /// The same keys read backwards.
    pub fn reversed(self) -> Self {
        Self {
            descending: !self.descending,
            nulls_first: !self.nulls_first,
            ..self
        }
    }
}

fn text(value: &str) -> Json {
    Json::Str(PyStr::from(value))
}

/// `(("kind", "signed64"),)`, the default storage.
pub fn signed64() -> Vec<(String, Json)> {
    vec![("kind".to_owned(), text("signed64"))]
}

/// `tuple(sorted(mapping.items()))` of a dict with unique `str` keys.
fn sorted_items(mapping: &indexmap::IndexMap<String, Json>) -> Vec<(String, Json)> {
    let mut items: Vec<(String, Json)> = mapping
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items
}

/// py: `_project/project_refinement_order.py:29`
pub fn scalar_coordinate(
    address: CoordinateAddress,
    realization: &Realization,
    nullable: Option<bool>,
) -> Result<Coordinate, ValueError> {
    if !["Int", "Bool", "Text", "Decimal"].contains(&realization.tag.as_str()) {
        return Err(ValueError::new("REFINEMENT_COMPARISON_DOMAIN"));
    }
    Ok(Coordinate {
        address,
        tag: realization.tag.clone(),
        nullable: nullable.unwrap_or(!realization.nullable_false()),
        domain: sorted_items(&realization.domain),
        storage: sorted_items(&realization.storage),
        active: Vec::new(),
    })
}

/// py: `_project/project_refinement_order.py:41` (`lower`/`upper` default to the signed 64-bit range)
pub fn integer_coordinate(address: CoordinateAddress, lower: i64, upper: i64) -> Coordinate {
    Coordinate {
        address,
        tag: "Int".to_owned(),
        nullable: false,
        domain: vec![
            ("kind".to_owned(), text("int_range")),
            ("max".to_owned(), text(&upper.to_string())),
            ("min".to_owned(), text(&lower.to_string())),
        ],
        storage: signed64(),
        active: Vec::new(),
    }
}

/// py: `_project/project_refinement_order.py:56`
/// Strict lexicographic order with explicit NULL equality and placement.
pub fn before(
    left: &[Arc<Expr>],
    right: &[Arc<Expr>],
    orders: &[KeyOrder],
) -> Result<Arc<Expr>, ValueError> {
    if left.len() != right.len() || left.len() != orders.len() || left.is_empty() {
        return Err(ValueError::new("REFINEMENT_ORDER_ARITY"));
    }
    let one = |kind: &str, a: &Arc<Expr>| Expr::new(kind, vec![Arg::Expr(a.clone())]);
    let mut alternatives = Vec::new();
    let mut prefix: Vec<Arc<Expr>> = Vec::new();
    for ((a, b), order) in left.iter().zip(right).zip(orders) {
        let lower_null = if order.nulls_first { (a, b) } else { (b, a) };
        let strict = disjunction(vec![
            conjunction([
                one("is_null", lower_null.0),
                one("is_not_null", lower_null.1),
            ]),
            conjunction([
                one("is_not_null", a),
                one("is_not_null", b),
                Expr::new(
                    if order.descending { ">" } else { "<" },
                    vec![Arg::Expr(a.clone()), Arg::Expr(b.clone())],
                ),
            ]),
        ]);
        alternatives.push(conjunction(prefix.iter().cloned().chain([strict])));
        prefix.push(null_equal(a, b));
    }
    Ok(disjunction(alternatives))
}

/// py: `_project/project_refinement_order.py:79`
pub fn equality(left: &[Arc<Expr>], right: &[Arc<Expr>]) -> Result<Arc<Expr>, ValueError> {
    if left.len() != right.len() {
        return Err(ValueError::new("REFINEMENT_EQUALITY_ARITY"));
    }
    Ok(conjunction(
        left.iter().zip(right).map(|(a, b)| null_equal(a, b)),
    ))
}

/// `int(x)` of a domain value (a decimal `str` or an `int`).
fn domain_int(domain: &[(String, Json)], key: &str) -> Result<PyInt, ValueError> {
    match domain.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v) {
        Some(Json::Int(i)) => Ok(i.clone()),
        Some(Json::Bool(b)) => Ok(PyInt::from(i64::from(*b))),
        Some(Json::Str(s)) => PyInt::parse(s).map_err(|_| ValueError::new("ValueError")),
        // shortcut: a malformed domain (KeyError/TypeError in Python) is never built by the emitter.
        _ => Err(ValueError::new("KeyError")),
    }
}

/// Python's `int` order.
pub fn int_cmp(a: &PyInt, b: &PyInt) -> Ordering {
    let (a, b) = (a.decimal_unlimited(), b.decimal_unlimited());
    let (an, bn) = (a.starts_with('-'), b.starts_with('-'));
    let magnitude = |x: &str| {
        let d = x.trim_start_matches('-');
        (d.len(), d.to_owned())
    };
    match (an, bn) {
        (false, true) => Ordering::Greater,
        (true, false) => Ordering::Less,
        (false, false) => magnitude(&a).cmp(&magnitude(&b)),
        (true, true) => magnitude(&b).cmp(&magnitude(&a)),
    }
}

/// `value == expected` for an accepted coordinate value and an `int`.
fn equals_int(value: &PyValue, expected: i64) -> bool {
    match value {
        PyValue::Bool(b) => i64::from(*b) == expected,
        PyValue::Int(i) => int_cmp(i, &PyInt::from(expected)).is_eq(),
        PyValue::Decimal(DecimalValue::Finite(d)) => {
            let e = pyvalue::decimal::PyDecimal::from_tuple(
                expected < 0,
                &expected.unsigned_abs().to_string(),
                0,
            )
            .expect("ASCII digits");
            d.num_cmp(&e).is_eq()
        }
        _ => false,
    }
}

/// py: `_project/project_refinement_order.py:85`
pub fn check_value(value: &PyValue, coordinate: &Coordinate) -> Result<PyValue, ValueError> {
    if matches!(value, PyValue::None) {
        if !coordinate.nullable {
            return Err(ValueError::new("REFINEMENT_NULL_COORDINATE"));
        }
        return Ok(PyValue::None);
    }
    let domain = &coordinate.domain;
    let mut accepted = value.clone();
    let valid = match (coordinate.tag.as_str(), value) {
        ("Int", PyValue::Int(i)) => {
            int_cmp(&domain_int(domain, "min")?, i).is_le()
                && int_cmp(i, &domain_int(domain, "max")?).is_le()
        }
        ("Int", _) => false,
        ("Bool", PyValue::Bool(_)) => true,
        ("Bool", PyValue::Int(i)) => {
            let bit = ["0", "1"].iter().position(|d| i.decimal_unlimited() == *d);
            if let Some(bit) = bit {
                accepted = PyValue::Bool(bit == 1);
            }
            bit.is_some()
        }
        ("Bool", _) => false,
        ("Text", PyValue::Str(s)) => {
            if s.has_surrogates() {
                return Err(ValueError::new("UnicodeEncodeError"));
            }
            match domain.iter().rev().find(|(k, _)| k == "max_characters") {
                None | Some((_, Json::Null)) => true,
                Some(_) => {
                    let maximum = domain_int(domain, "max_characters")?;
                    int_cmp(&PyInt::from(s.len()), &maximum).is_le()
                }
            }
        }
        ("Text", _) => false,
        ("Decimal", PyValue::Decimal(DecimalValue::Finite(d))) => {
            let (_sign, digits, exponent) = d.as_tuple();
            let scale = domain_int(domain, "scale")?;
            let precision = domain_int(domain, "precision")?;
            let as_i128 = |i: &PyInt| i.decimal_unlimited().parse::<i128>().ok();
            match (as_i128(&scale), as_i128(&precision)) {
                (Some(scale), Some(precision)) => {
                    // Test exponent/digit lengths before powers or large integer
                    // conversion (a tiny hostile exponent must not allocate).
                    let shift = i128::from(exponent) + scale;
                    let n = digits.len() as i128;
                    if digits.iter().all(|&d| d == 0) {
                        true
                    } else if shift < 0 {
                        let removed = -shift;
                        removed < n
                            && digits[(n - removed) as usize..].iter().all(|&d| d == 0)
                            && n - removed <= precision
                    } else {
                        n + shift <= precision
                    }
                }
                // shortcut: a domain scale or precision past i128 is never emitted.
                _ => return Err(ValueError::new("OverflowError")),
            }
        }
        _ => false,
    };
    if !valid {
        return Err(ValueError::new("REFINEMENT_COORDINATE_DOMAIN"));
    }
    Ok(accepted)
}

/// py: `_project/project_refinement_order.py:129`
pub fn check_coordinates(
    values: &[PyValue],
    coordinates: &[Coordinate],
) -> Result<Vec<PyValue>, ValueError> {
    if values.len() != coordinates.len() {
        return Err(ValueError::new("REFINEMENT_COORDINATE_ARITY"));
    }
    let mut accepted: Vec<PyValue> = Vec::with_capacity(values.len());
    for (value, coordinate) in values.iter().zip(coordinates) {
        if coordinate
            .active
            .iter()
            .any(|&(i, _)| i < 0 || i as usize >= accepted.len())
        {
            return Err(ValueError::new("REFINEMENT_COORDINATE_DEPENDENCY"));
        }
        let active = coordinate
            .active
            .iter()
            .all(|&(i, expected)| equals_int(&accepted[i as usize], expected));
        if !active {
            if !matches!(value, PyValue::None) {
                return Err(ValueError::new("REFINEMENT_INACTIVE_COORDINATE"));
            }
            accepted.push(PyValue::None);
        } else {
            accepted.push(check_value(value, coordinate)?);
        }
    }
    Ok(accepted)
}

/// The order of two accepted values of one coordinate (`a < b`, `a == b`).
fn value_cmp(a: &PyValue, b: &PyValue) -> Ordering {
    match (a, b) {
        (PyValue::Int(a), PyValue::Int(b)) => int_cmp(a, b),
        (PyValue::Bool(a), PyValue::Bool(b)) => a.cmp(b),
        // The SQL compares under the binary collation, also a column with another one: exact
        // UTF-8/codepoint order; no normalization or trimming.
        (PyValue::Str(a), PyValue::Str(b)) => {
            a.as_surrogatepass_bytes().cmp(b.as_surrogatepass_bytes())
        }
        (PyValue::Decimal(DecimalValue::Finite(a)), PyValue::Decimal(DecimalValue::Finite(b))) => {
            a.num_cmp(b)
        }
        _ => unreachable!("check_coordinates gives one type per coordinate"),
    }
}

/// py: `_project/project_refinement_order.py:152`
/// Compare already typed components; never compare a Python tuple or hash.
pub fn compare(
    left: &[PyValue],
    right: &[PyValue],
    coordinates: &[Coordinate],
    orders: &[KeyOrder],
) -> Result<i32, ValueError> {
    let left = check_coordinates(left, coordinates)?;
    let right = check_coordinates(right, coordinates)?;
    if orders.len() != coordinates.len() {
        return Err(ValueError::new("REFINEMENT_ORDER_ARITY"));
    }
    for ((a, b), order) in left.iter().zip(&right).zip(orders) {
        let (a_none, b_none) = (matches!(a, PyValue::None), matches!(b, PyValue::None));
        if a_none || b_none {
            if a_none && b_none {
                continue;
            }
            return Ok(if a_none == order.nulls_first { -1 } else { 1 });
        }
        let result = match value_cmp(a, b) {
            Ordering::Equal => continue,
            Ordering::Less => -1,
            Ordering::Greater => 1,
        };
        return Ok(if order.descending { -result } else { result });
    }
    Ok(0)
}
