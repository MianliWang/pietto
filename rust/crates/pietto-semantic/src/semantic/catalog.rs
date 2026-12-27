//! Mirror of `pietto.semantic.catalog` (`src/pietto/semantic/catalog.py`, 95 lines; Pietto 191f0eed).

use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;

/// py: `semantic/catalog.py:7` (a frozenset: membership only)
pub const BUILTIN_TYPE_NAMES: &[&str] = &[
    "Any",
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Duration",
    "Float",
    "Instant",
    "Int",
    "Json",
    "Text",
    "Timestamp",
    "UUID",
];

/// The built-in types that a `type`, `enum` or `shape` of the same name replaces: a program could
/// declare one before they were built in, and read as the built-in it would change without an error.
pub const REPLACEABLE_TYPE_NAMES: &[&str] = &["Duration", "Instant"];

/// py: `semantic/catalog.py:25`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BuiltinFunction {
    pub name: String,
    pub parameter_types: Vec<String>,
    pub return_type: String,
}

impl BuiltinFunction {
    fn of(name: &str, parameter_types: &[&str], return_type: &str) -> Arc<Self> {
        Arc::new(Self {
            name: name.to_owned(),
            parameter_types: parameter_types.iter().map(|&t| t.to_owned()).collect(),
            return_type: return_type.to_owned(),
        })
    }
}

/// The functions that make a `Duration` of a count, each with the microseconds of one unit.
pub const DURATION_UNITS: &[(&str, i128)] = &[
    ("microseconds", 1),
    ("milliseconds", 1_000),
    ("seconds", 1_000_000),
    ("minutes", 60_000_000),
    ("hours", 3_600_000_000),
    ("days", 86_400_000_000),
    ("weeks", 604_800_000_000),
];

/// py: `semantic/catalog.py:33`
pub static BUILTIN_FUNCTIONS: LazyLock<IndexMap<String, Arc<BuiltinFunction>>> =
    LazyLock::new(|| {
        [
            BuiltinFunction::of("lower", &["Text"], "Text"),
            BuiltinFunction::of("upper", &["Text"], "Text"),
            BuiltinFunction::of("trim", &["Text"], "Text"),
            BuiltinFunction::of("len", &["Text"], "Int"),
            BuiltinFunction::of("substr", &["Text", "Int", "Int"], "Text"),
            BuiltinFunction::of("replace", &["Text", "Text", "Text"], "Text"),
            BuiltinFunction::of("lpad", &["Text", "Int", "Text"], "Text"),
            BuiltinFunction::of("contains", &["Text", "Text"], "Bool"),
            BuiltinFunction::of("starts_with", &["Text", "Text"], "Bool"),
            BuiltinFunction::of("ends_with", &["Text", "Text"], "Bool"),
            BuiltinFunction::of("abs", &["Decimal"], "Decimal"),
            BuiltinFunction::of("date_of", &["Timestamp"], "Date"),
            BuiltinFunction::of("hour", &["Timestamp"], "Int"),
            BuiltinFunction::of("minute", &["Timestamp"], "Int"),
            BuiltinFunction::of("second", &["Timestamp"], "Int"),
            BuiltinFunction::of("microsecond", &["Timestamp"], "Int"),
            BuiltinFunction::of("add_months", &["Date", "Int"], "Date"),
            BuiltinFunction::of("matches", &["Text", "Text"], "Bool"),
            BuiltinFunction::of("microseconds", &["Int"], "Duration"),
            BuiltinFunction::of("milliseconds", &["Int"], "Duration"),
            BuiltinFunction::of("seconds", &["Int"], "Duration"),
            BuiltinFunction::of("minutes", &["Int"], "Duration"),
            BuiltinFunction::of("hours", &["Int"], "Duration"),
            BuiltinFunction::of("days", &["Int"], "Duration"),
            BuiltinFunction::of("weeks", &["Int"], "Duration"),
            BuiltinFunction::of("total_seconds", &["Duration"], "Decimal"),
            BuiltinFunction::of("local", &["Instant", "Text"], "Timestamp"),
        ]
        .into_iter()
        .map(|function| (function.name.clone(), function))
        .collect()
    });

/// py: `semantic/catalog.py:60` (a frozenset: membership only)
pub const SPECIAL_BUILTIN_FUNCTION_NAMES: &[&str] = &[
    "coalesce",
    "nullif",
    "sign",
    "year",
    "month",
    "day",
    "quarter",
    "weekday",
    "day_of_year",
    "iso_year",
    "iso_week",
    "months_between",
    "round",
    "date_trunc",
    "concat",
    "same_value",
    "now",
    "instant",
    "date_bin",
    "grouping",
    "grouping_id",
];

/// The flags of a GROUP BY key that a row totals away. A `def` of the same name keeps its calls,
/// as it is written out before any call is read.
pub const GROUPING_FLAG_NAMES: &[&str] = &["grouping", "grouping_id"];

/// The calendar parts of a Date or a Timestamp, each an Int (Python's meanings: `weekday` is
/// Monday 0 to Sunday 6, `iso_year` and `iso_week` are `isocalendar()`'s year and week).
pub const CIVIL_DATE_PART_NAMES: &[&str] = &[
    "year",
    "month",
    "day",
    "quarter",
    "weekday",
    "day_of_year",
    "iso_year",
    "iso_week",
];

/// py: `semantic/catalog.py:77`
pub static _NOW: LazyLock<Arc<BuiltinFunction>> =
    LazyLock::new(|| BuiltinFunction::of("now", &[], "Timestamp"));

/// `add_months` of a Timestamp keeps its time of day; the catalog's signature is the Date one,
/// which also types a None argument.
pub static _ADD_MONTHS_TIMESTAMP: LazyLock<Arc<BuiltinFunction>> =
    LazyLock::new(|| BuiltinFunction::of("add_months", &["Timestamp", "Int"], "Timestamp"));

/// Every closed signature of a call of `name` with `arity` arguments: `add_months` also takes a
/// Timestamp.
pub fn builtin_signatures(name: &str, arity: i64) -> Vec<Arc<BuiltinFunction>> {
    let mut found: Vec<_> = builtin_signature(name, arity).into_iter().collect();
    if name == "add_months" {
        found.push(_ADD_MONTHS_TIMESTAMP.clone());
    }
    found
}

/// py: `semantic/catalog.py:80` — the closed signature of a call of `name`
/// with `arity` arguments.
pub fn builtin_signature(name: &str, arity: i64) -> Option<Arc<BuiltinFunction>> {
    if name == "now" {
        return Some(_NOW.clone());
    }
    if name == "concat" {
        let arity = usize::try_from(arity).ok().filter(|&arity| arity >= 2)?;
        return Some(Arc::new(BuiltinFunction {
            name: name.to_owned(),
            parameter_types: vec!["Text".to_owned(); arity],
            return_type: "Text".to_owned(),
        }));
    }
    // The policy of `instant` and the origin of `date_bin` may be left out.
    let optional = match name {
        "instant" => Some((["Timestamp", "Text", "Text"], "Instant")),
        "date_bin" => Some((["Duration", "Timestamp", "Timestamp"], "Timestamp")),
        _ => None,
    };
    if let Some((parameters, result)) = optional {
        let count = if arity >= 3 { 3 } else { 2 };
        return Some(BuiltinFunction::of(name, &parameters[..count], result));
    }
    BUILTIN_FUNCTIONS.get(name).cloned()
}

/// py: `semantic/catalog.py:92`
pub fn is_builtin_function_name(name: &str) -> bool {
    BUILTIN_FUNCTIONS.contains_key(name) || SPECIAL_BUILTIN_FUNCTION_NAMES.contains(&name)
}
