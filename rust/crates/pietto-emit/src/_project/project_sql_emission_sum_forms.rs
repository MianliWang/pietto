//! Mirror of `pietto._project.project_sql_emission_sum_forms` (`src/pietto/_project/project_sql_emission_sum_forms.py`, 506 lines; Pietto 191f0eed).
//!
//! The readers build levels from Python tuples, strings, ints, bools and
//! None; [`Lv`] is that value, with Python's `==` and `hash` (numbers compare
//! by value, so `1 == True == 1.0`).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;

use pyvalue::json::{DumpsOptions, Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyErrorKind, PyStr};

/// A Python value of a level: `None`, `bool`, `int`, `float`, `str` or a tuple.
// shortcut: `Int` is i64 where Python's is unbounded; no reader hands a level
// an int past 64 bits (authored literals past i64 fail earlier).
#[derive(Clone, Debug)]
pub enum Lv {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Tuple(Vec<Lv>),
}

impl Lv {
    #[must_use]
    pub fn s(text: &str) -> Self {
        Self::Str(text.to_owned())
    }

    #[must_use]
    pub fn t<const N: usize>(items: [Self; N]) -> Self {
        Self::Tuple(items.into())
    }

    /// The items of a tuple, or None for any other value.
    #[must_use]
    pub fn tuple(&self) -> Option<&[Self]> {
        match self {
            Self::Tuple(items) => Some(items),
            _ => None,
        }
    }

    /// The items of a value the code indexes or measures.
    // shortcut: Python would also index or measure a str; no reader puts one
    // where a tuple belongs, so anything but a tuple panics (TypeError).
    pub(crate) fn items(&self) -> &[Self] {
        self.tuple()
            .unwrap_or_else(|| panic!("TypeError: {self:?} is not a tuple"))
    }

    /// `x[index]` of a tuple or a `str` (a one-character `str`); Python raises
    /// (here: panics) for anything else or past the end.
    pub(crate) fn at(&self, index: usize) -> Self {
        match self {
            Self::Tuple(items) => items.get(index).cloned(),
            Self::Str(text) => text.chars().nth(index).map(|c| Self::Str(c.to_string())),
            _ => panic!("TypeError: {self:?} is not subscriptable"),
        }
        .unwrap_or_else(|| panic!("IndexError: {index}"))
    }

    /// `x[start:end]` of a tuple or a `str`, clamped as Python clamps.
    pub(crate) fn slice(&self, start: usize, end: usize) -> Self {
        match self {
            Self::Tuple(items) => Self::Tuple(
                items[start.min(items.len())..end.min(items.len()).max(start.min(items.len()))]
                    .to_vec(),
            ),
            Self::Str(text) => Self::Str(
                text.chars()
                    .skip(start)
                    .take(end.saturating_sub(start))
                    .collect(),
            ),
            _ => panic!("TypeError: {self:?} is not subscriptable"),
        }
    }

    /// `len(x)` of a tuple or a `str`.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Tuple(items) => items.len(),
            Self::Str(text) => text.chars().count(),
            _ => panic!("TypeError: {self:?} has no len()"),
        }
    }

    /// `self == text` for a `str` constant.
    pub(crate) fn is(&self, text: &str) -> bool {
        matches!(self, Self::Str(value) if value == text)
    }

    pub(crate) fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// The value of an `int` (`type(x) is int`, so not a `bool`).
    pub(crate) fn int(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// `x[:n] == prefix` for a tuple `x` and a tuple of `str`.
    pub(crate) fn starts(&self, prefix: &[&str]) -> bool {
        self.slice(0, prefix.len())
            == Self::Tuple(prefix.iter().map(|text| Self::s(text)).collect())
    }

    fn number(&self) -> Option<Number> {
        match self {
            Self::Bool(value) => Some(Number::Int(i64::from(*value))),
            Self::Int(value) => Some(Number::Int(*value)),
            Self::Float(value) => Some(Number::Float(*value)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Number {
    Int(i64),
    Float(f64),
}

impl PartialEq for Lv {
    fn eq(&self, other: &Self) -> bool {
        match (self.number(), other.number()) {
            (Some(Number::Int(a)), Some(Number::Int(b))) => a == b,
            (Some(Number::Float(a)), Some(Number::Float(b))) => a == b,
            (Some(Number::Int(i)), Some(Number::Float(f)))
            | (Some(Number::Float(f)), Some(Number::Int(i))) => {
                // shortcut: exact below 2**53; level literals never pass it.
                f.fract() == 0.0 && f == i as f64 && f as i64 == i
            }
            (None, None) => match (self, other) {
                (Self::None, Self::None) => true,
                (Self::Str(a), Self::Str(b)) => a == b,
                (Self::Tuple(a), Self::Tuple(b)) => a == b,
                _ => false,
            },
            _ => false,
        }
    }
}

impl Eq for Lv {}

impl Hash for Lv {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match (self, self.number()) {
            (_, Some(Number::Int(value))) => value.hash(state),
            (_, Some(Number::Float(f))) if f.fract() == 0.0 && f.abs() < 9.2e18 => {
                (f as i64).hash(state);
            }
            (_, Some(Number::Float(f))) => f.to_bits().hash(state),
            (Self::None, _) => 0u8.hash(state),
            (Self::Str(text), _) => text.hash(state),
            (Self::Tuple(items), _) => items.hash(state),
            _ => unreachable!(),
        }
    }
}

pub(crate) fn set(items: &[Lv]) -> HashSet<&Lv> {
    items.iter().collect()
}

pub(crate) fn distinct(items: &[Lv]) -> bool {
    set(items).len() == items.len()
}

/// `json.loads(text)`, None where Python raises `ValueError` (a
/// `JSONDecodeError` or an int past the digit limit).
pub(crate) fn json_loads(text: &str) -> Option<Value> {
    match loads(&PyStr::from(text), &mut Hooks::default()) {
        Ok(value) => Some(value),
        Err(error) if error.kind == PyErrorKind::RecursionError => panic!("{error:?}"),
        Err(_) => None,
    }
}

/// `json.dumps(value, sort_keys=True, separators=(",", ":"))`.
pub(crate) fn json_canonical(value: &Value) -> String {
    let options = DumpsOptions {
        sort_keys: true,
        compact: true,
        ..DumpsOptions::default()
    };
    let text = pyvalue::json::dumps(value, &options).expect("a loaded document dumps");
    text.as_str().expect("ensure_ascii writes ASCII").to_owned()
}

/// py: `_project/project_sql_emission_sum_forms.py:45`
///
/// A contract representation (a `str`, None for any other value), canonical,
/// or None for any other value.
#[must_use]
pub fn carrier(representation: Option<&str>) -> Option<String> {
    let value = json_loads(representation?)?;
    let Value::Object(pairs) = &value else {
        return None;
    };
    // A dict's keys are distinct, so three that name the three are the set.
    let named = |name: &str| {
        pairs
            .iter()
            .any(|(key, _)| *key == Key::Str(PyStr::from(name)))
    };
    if pairs.len() != 3 || !["domain", "nullable", "storage"].into_iter().all(named) {
        return None;
    }
    Some(json_canonical(&value))
}

/// py: `_project/project_sql_emission_sum_forms.py:68` (`_carrier("my_bigint", False, _BIGINT)`)
pub const WIDE: &str = r#"{"domain":{"kind":"int_range","max":"9223372036854775807","min":"-9223372036854775808"},"nullable":false,"storage":{"kind":"my_bigint"}}"#;
/// py: `_project/project_sql_emission_sum_forms.py:69`
pub const WIDE_NULL: &str = r#"{"domain":{"kind":"int_range","max":"9223372036854775807","min":"-9223372036854775808"},"nullable":true,"storage":{"kind":"my_bigint"}}"#;
/// py: `_project/project_sql_emission_sum_forms.py:70`
pub const NARROW: &str = r#"{"domain":{"kind":"int_range","max":"2147483647","min":"-2147483648"},"nullable":false,"storage":{"kind":"my_int"}}"#;
/// py: `_project/project_sql_emission_sum_forms.py:73`
pub const FLAG: &str =
    r#"{"domain":{"kind":"bool01"},"nullable":true,"storage":{"kind":"my_bool01"}}"#;

fn carriers(items: &[&str]) -> Lv {
    Lv::Tuple(items.iter().map(|text| Lv::s(text)).collect())
}

/// py: `_project/project_sql_emission_sum_forms.py:76`
pub static ORDERS: LazyLock<Lv> =
    LazyLock::new(|| carriers(&[WIDE, NARROW, WIDE_NULL, WIDE, FLAG]));
/// py: `_project/project_sql_emission_sum_forms.py:77`
pub static ITEMS: LazyLock<Lv> = LazyLock::new(|| carriers(&[WIDE, WIDE, WIDE_NULL]));
/// py: `_project/project_sql_emission_sum_forms.py:79`
pub static WIDER: LazyLock<Lv> =
    LazyLock::new(|| carriers(&[WIDE, NARROW, WIDE_NULL, WIDE, FLAG, WIDE_NULL]));

/// `join[3:5] == (from_fields, joined_fields)`.
fn sources(join: &Lv, from: &Lv, joined: &Lv) -> bool {
    join.slice(3, 5) == Lv::t([from.clone(), joined.clone()])
}

/// py: `_project/project_sql_emission_sum_forms.py:82`
#[must_use]
pub fn _left(join: &Lv, orders: &Lv) -> bool {
    !join.is_none()
        && join.len() == 6
        && join.at(0).is("left")
        && sources(join, orders, &ITEMS)
        && join.at(1).at(0).is("B")
        && join.at(1).at(2).is(WIDE)
        && join.at(2).at(0).is("A")
        && join.at(2).at(2).is(WIDE)
}

/// py: `_project/project_sql_emission_sum_forms.py:99`
#[must_use]
pub fn _single(level: &Lv, preserve: bool) -> bool {
    let [join, keys, items] = level.items() else {
        panic!("ValueError: a level has three parts")
    };
    let items = items.items();
    let sums: Vec<&Lv> = items
        .iter()
        .filter(|item| item.at(0).is("sum") || item.at(0).is("fsum"))
        .collect();
    if sums.is_empty()
        || !distinct(items)
        || items.iter().any(|item| {
            !(item.at(0).is("sum") || item.at(0).is("fsum"))
                && (!item.at(0).is("key") || !keys.items().contains(&item.at(1)))
        })
        || sums
            .iter()
            .map(|item| item.at(1))
            .collect::<HashSet<_>>()
            .len()
            != 1
    {
        return false;
    }
    let x = sums[0].at(1);
    let keys = keys.items();
    if join.is_none() {
        if sums.iter().any(|item| !item.at(0).is("fsum")) || !x.at(0).is("A") {
            return false;
        }
        let tests: Vec<Lv> = sums.iter().map(|item| item.at(2)).collect();
        let flag = tests[0].at(1);
        if !keys.is_empty() {
            // C1 (x nullable) and C4 (x non-null): one INT key, `if F`.
            return keys.len() == 1
                && keys[0].at(0).is("A")
                && keys[0].at(2).is(NARROW)
                && sums.len() == 1
                && tests[0].at(0).is("is")
                && flag.at(0).is("A")
                && flag.at(2).is(FLAG)
                && (x.at(2).is(WIDE_NULL) || x.at(2).is(WIDE));
        }
        if tests
            .iter()
            .all(|test| test.at(0).is("not") || test.at(0).is("none"))
        {
            // C2: `if not F` and `if F is None`, over one x and one F.
            return x.at(2).is(WIDE_NULL)
                && tests
                    .iter()
                    .map(|test| test.at(0))
                    .collect::<HashSet<_>>()
                    .len()
                    == tests.len()
                && tests
                    .iter()
                    .map(|test| test.at(1))
                    .collect::<HashSet<_>>()
                    .len()
                    == 1
                && flag.at(0).is("A")
                && flag.at(2).is(FLAG);
        }
        // C3: `if I > L`, L a non-negative Int literal, only preserved.
        return preserve
            && tests.len() == 1
            && tests[0].at(0).is(">")
            && flag.at(0).is("A")
            && flag.at(2).is(WIDE)
            && tests[0].at(2).int().is_some_and(|literal| literal >= 0)
            && x.at(2).is(WIDE_NULL);
    }
    if sums.len() != 1 || !sums[0].at(0).is("sum") || !x.at(2).is(WIDE_NULL) {
        return false;
    }
    if join.at(0).is("inner") {
        // J1: ON B.K == A.R over non-null BIGINT fields, one INT key of B,
        // the sum of an A field.
        return sources(join, &ITEMS, &ORDERS)
            && join.at(1).at(0).is("B")
            && join.at(1).at(2).is(WIDE)
            && join.at(2).at(0).is("A")
            && join.at(2).at(2).is(WIDE)
            && keys.len() == 1
            && keys[0].at(0).is("B")
            && keys[0].at(2).is(NARROW)
            && x.at(0).is("A");
    }
    // J2 and J3: keys A.K and, for J3, an INT field of A; the sum of a B field.
    _left(join, &ORDERS)
        && keys.get(..1.min(keys.len())) == Some(std::slice::from_ref(&join.at(2)))
        && (keys.len() == 1 || keys.len() == 2 && keys[1].at(0).is("A") && keys[1].at(2).is(NARROW))
        && x.at(0).is("B")
}

/// py: `_project/project_sql_emission_sum_forms.py:183`
///
/// `organized` is None, `"alias"` or `"import"` as Python passes it.
#[must_use]
pub fn paired(levels: &Lv, preserve: bool, clauses: &Lv, organized: &Lv) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<fn(&Lv, bool, &Lv, &Lv) -> bool>("sum_forms.paired")
    {
        return replaced(levels, preserve, clauses, organized);
    }
    let Some(all) = levels.tuple() else {
        return false;
    };
    if all.is_empty() || clauses.tuple().is_none() || !all.iter().all(_shaped) {
        return false;
    }
    (clauses.len() == 0 && organized.is_none() && _form(levels, preserve))
        || _neighbour(levels, clauses, organized)
}

/// py: `_project/project_sql_emission_sum_forms.py:200`
#[must_use]
pub fn _shaped(level: &Lv) -> bool {
    let Some([_, keys, items]) = level.tuple() else {
        return false;
    };
    (keys.is_none() || keys.tuple().is_some())
        && items.tuple().is_some_and(|items| {
            items.iter().all(|item| {
                item.tuple()
                    .is_some_and(|parts| matches!(parts.len(), 2 | 3))
            })
        })
}

/// py: `_project/project_sql_emission_sum_forms.py:212`
#[must_use]
pub fn _form(levels: &Lv, preserve: bool) -> bool {
    let all = levels.items();
    if all.iter().any(|level| {
        level.at(1).is_none() || level.at(2).items().iter().any(|item| item.at(1).is_none())
    }) {
        return false;
    }
    if all.len() == 1 {
        return _single(&all[0], preserve);
    }
    if all.len() != 2 {
        return false;
    }
    let [join, keys, items] = all[0].items() else {
        unreachable!()
    };
    let [top_join, top_keys, top_items] = all[1].items() else {
        unreachable!()
    };
    let (keys, items, top_items) = (keys.items(), items.items(), top_items.items());
    let counts: Vec<&Lv> = items.iter().filter(|item| item.at(0).is("count")).collect();
    let summed: HashSet<Lv> = if counts.len() == 1 {
        // T1's per_order: J2's JOIN, keys A.K, an INT and a nullable BIGINT
        // field of A, those keys and the count of another non-null BIGINT
        // field of B.
        let count = counts[0];
        let mut expected: HashSet<Lv> = keys
            .iter()
            .map(|key| Lv::t([Lv::s("key"), key.clone()]))
            .collect();
        expected.insert(count.clone());
        if !(_left(join, &ORDERS)
            && keys.len() == 3
            && keys[0] == join.at(2)
            && keys[1].at(0).is("A")
            && keys[1].at(2).is(NARROW)
            && keys[2].at(0).is("A")
            && keys[2].at(2).is(WIDE_NULL)
            && items.len() == 4
            && set(items).len() == expected.len()
            && items.iter().all(|item| expected.contains(item))
            && count.at(1).at(0).is("B")
            && count.at(1).at(2).is(WIDE)
            && count.at(1).at(1) != join.at(1).at(1))
        {
            return false;
        }
        [Lv::t([Lv::s("key"), keys[2].clone()]), count.clone()].into()
    } else if keys.len() == 2 && items.len() == 3 && _single(&all[0], true) {
        // T2's per_order: exactly J3.
        items
            .iter()
            .filter(|item| item.at(0).is("sum"))
            .cloned()
            .collect()
    } else {
        return false;
    };
    let key = Lv::t([Lv::s("U"), Lv::t([Lv::s("key"), keys[1].clone()]), Lv::None]);
    let key_item = Lv::t([Lv::s("key"), key.clone()]);
    top_join.is_none()
        && top_keys.tuple() == Some(std::slice::from_ref(&key))
        && distinct(top_items)
        && top_items.iter().any(|item| item.at(0).is("sum"))
        && top_items.iter().all(|item| {
            *item == key_item
                || item.at(0).is("sum")
                    && item.at(1).at(0).is("U")
                    && summed.contains(&item.at(1).at(1))
        })
}

/// py: `_project/project_sql_emission_sum_forms.py:273`
pub const _BASES: &[(&str, &[&str])] = &[
    ("order", &["C1", "G7T1"]),
    ("alias", &["C1", "R6"]),
    ("import", &["C1", "G7T1"]),
    ("upstream", &["C1", "R7"]),
    ("having", &["C1"]),
];

fn bases(name: &Lv) -> &'static [&'static str] {
    _BASES
        .iter()
        .find(|(key, _)| name.is(key))
        .map_or(&[], |(_, found)| found)
}

/// py: `_project/project_sql_emission_sum_forms.py:282`
#[must_use]
pub fn _neighbour(levels: &Lv, clauses: &Lv, organized: &Lv) -> bool {
    let all = levels.items();
    let written = clauses;
    let clauses = clauses.items();
    if let [level] = all {
        let Some(base) = _base(level, _direct) else {
            return false;
        };
        if !organized.is_none() {
            return clauses.is_empty() && bases(organized).contains(&base);
        }
        let key = Lv::t([Lv::s("key"), level.at(1).at(0).clone()]);
        let items = level.at(2);
        let fsums: Vec<&Lv> = items
            .items()
            .iter()
            .filter(|item| item.at(0).is("fsum"))
            .collect();
        let [summed] = fsums[..] else {
            panic!("ValueError: one conditional sum")
        };
        return (clauses == [Lv::t([Lv::s("order"), key, Lv::s("asc")])]
            && bases(&Lv::s("order")).contains(&base))
            || (clauses == [Lv::t([Lv::s(">="), summed.clone(), Lv::Int(0)])]
                && bases(&Lv::s("having")).contains(&base));
    }
    if !organized.is_none() {
        return false;
    }
    if let [upstream, top] = all
        && upstream.at(1).is_none()
    {
        return clauses.is_empty()
            && _plain(upstream)
            && _base(top, _through).is_some_and(|base| bases(&Lv::s("upstream")).contains(&base));
    }
    _chain(levels, written)
}

/// py: `_project/project_sql_emission_sum_forms.py:318`
///
/// The carrier of a column of the FROM source (`Lv::None` for None).
#[must_use]
pub fn _direct(column: &Lv) -> Lv {
    if column.tuple().is_some() && column.starts(&["A"]) {
        column.at(2).clone()
    } else {
        Lv::None
    }
}

/// py: `_project/project_sql_emission_sum_forms.py:324`
#[must_use]
pub fn _through(column: &Lv) -> Lv {
    match column.tuple() {
        Some([side, item, _]) if side.is("U") => {
            if item.tuple().is_some() && item.starts(&["read"]) {
                _direct(&item.at(1))
            } else {
                Lv::None
            }
        }
        _ => Lv::None,
    }
}

/// py: `_project/project_sql_emission_sum_forms.py:333`
#[must_use]
pub fn _base(level: &Lv, carrier: fn(&Lv) -> Lv) -> Option<&'static str> {
    let [join, keys, items] = level.items() else {
        panic!("ValueError: a level has three parts")
    };
    let items = items.items();
    if !join.is_none() || keys.is_none() || keys.len() != 1 || items.len() != 2 {
        return None;
    }
    let sums: Vec<&Lv> = items
        .iter()
        .filter(|item| item.at(0).is("fsum") && item.len() == 3)
        .collect();
    let key = keys.at(0);
    if sums.len() != 1
        || !items.contains(&Lv::t([Lv::s("key"), key.clone()]))
        || !carrier(&key).is(NARROW)
        || !carrier(&sums[0].at(1)).is(WIDE_NULL)
    {
        return None;
    }
    let test = sums[0].at(2);
    let flag = |read: &Lv| {
        read.tuple().is_some_and(|parts| {
            parts.len() == 2 && parts[0].is("is") && carrier(&parts[1]).is(FLAG)
        })
    };
    let parts = test.tuple()?;
    if flag(&test) {
        return Some("C1");
    }
    if parts.len() == 2 && parts[0].is("not") && flag(&Lv::t([Lv::s("is"), parts[1].clone()])) {
        return Some("R7");
    }
    let [operator, read, above] = parts else {
        return None;
    };
    if !(operator.is("and") || operator.is("or"))
        || !(flag(read)
            && above.tuple().is_some_and(|above| {
                above.len() == 3
                    && above[0].is(">")
                    && carrier(&above[1]).is(WIDE)
                    && above[2].int() == Some(3)
            }))
    {
        return None;
    }
    Some(if operator.is("and") { "G7T1" } else { "R6" })
}

/// py: `_project/project_sql_emission_sum_forms.py:384`
#[must_use]
pub fn _plain(level: &Lv) -> bool {
    let [join, keys, items] = level.items() else {
        panic!("ValueError: a level has three parts")
    };
    let items = items.items();
    let sorted = || {
        // `str(...)` of a carrier that is no `str` never equals one: they are JSON objects.
        let mut found: Vec<Option<String>> = items
            .iter()
            .map(|item| match _direct(&item.at(1)) {
                Lv::Str(text) => Some(text),
                _ => None,
            })
            .collect();
        found.sort();
        found
    };
    let mut expected = [NARROW, WIDE_NULL, FLAG].map(|text| Some(text.to_owned()));
    expected.sort();
    join.is_none()
        && keys.is_none()
        && items.len() == 3
        && items.iter().all(|item| item.at(0).is("read"))
        && sorted() == expected
}

/// py: `_project/project_sql_emission_sum_forms.py:400`
#[must_use]
pub fn _chain(levels: &Lv, clauses: &Lv) -> bool {
    let all = levels.items();
    if !matches!(all.len(), 2 | 3) || all.iter().any(|level| level.at(1).is_none()) {
        return false;
    }
    let [join, keys, items] = all[0].items() else {
        unreachable!()
    };
    let (keys, items) = (keys.items(), items.items());
    if !(_left(join, &ORDERS) || _left(join, &WIDER))
        || !matches!(keys.len(), 2 | 3)
        || !distinct(items)
        || keys[0] != join.at(2)
        || !keys[1].at(0).is("A")
        || !keys[1].at(2).is(NARROW)
    {
        return false;
    }
    let customer = Lv::t([Lv::s("key"), keys[1].clone()]);
    let found = set(items);
    let is_found = |expected: &[&Lv]| {
        let expected: HashSet<&Lv> = expected.iter().copied().collect();
        found == expected
    };
    #[allow(clippy::type_complexity)] // the four facts each per-order form sets
    let (sums, mut variant, where_, allowed): (
        Vec<Lv>,
        Option<&str>,
        Option<Lv>,
        &[(usize, &str)],
    );
    if keys.len() == 3 {
        // T1's per_order: keys A.K, an INT field of A and A's third field,
        // a nullable BIGINT, which the second level sums, selecting those
        // keys, A.K but under T-2, and the count of another non-null BIGINT
        // field of B; T-4 over WIDER, whose last field no level reads.
        let amount = Lv::t([Lv::s("key"), keys[2].clone()]);
        let count = items.iter().find(|item| item.at(0).is("count"));
        let Some(count) = count.filter(|_| {
            keys[2].slice(0, 2) == Lv::t([Lv::s("A"), join.at(5).at(2)])
                && keys[2].at(2).is(WIDE_NULL)
        }) else {
            return false;
        };
        if count.at(1).is_none()
            || !count.at(1).at(0).is("B")
            || !count.at(1).at(2).is(WIDE)
            || count.at(1).at(1) == join.at(1).at(1)
        {
            return false;
        }
        let first = Lv::t([Lv::s("key"), keys[0].clone()]);
        variant = if is_found(&[&customer, &amount, count]) {
            Some("T-2")
        } else if is_found(&[&first, &customer, &amount, count]) {
            Some("T1")
        } else {
            None
        };
        if join.at(3) == *WIDER {
            variant = if variant == Some("T1") {
                Some("T-4")
            } else {
                None
            };
        }
        where_ = Some(Lv::t([
            Lv::s("where"),
            Lv::t([
                Lv::s(">"),
                Lv::t([Lv::s("U"), count.clone(), Lv::None]),
                Lv::Int(0),
            ]),
        ]));
        sums = vec![amount, count.clone()];
        allowed = &[(2, "T-1"), (2, "T-2"), (2, "T-4"), (3, "T1")];
    } else {
        // T2's per_order, J3: keys A.K and the INT field, selecting them, A.K
        // but under T-2, beside `count()` under T-3, and the sum of a nullable
        // BIGINT field of B.
        let Some(summed) = items.iter().find(|item| item.at(0).is("sum")) else {
            return false;
        };
        if join.at(3) != *ORDERS || !summed.at(1).at(0).is("B") || !summed.at(1).at(2).is(WIDE_NULL)
        {
            return false;
        }
        let first = Lv::t([Lv::s("key"), keys[0].clone()]);
        let unread = Lv::t([Lv::s("count"), Lv::None]);
        variant = if is_found(&[&customer, summed]) {
            Some("T-2")
        } else if is_found(&[&first, &customer, summed, &unread]) {
            Some("T-3")
        } else if is_found(&[&first, &customer, summed]) {
            Some("T2")
        } else {
            None
        };
        where_ = None;
        sums = vec![summed.clone()];
        allowed = &[(2, "T-2"), (2, "T-3"), (3, "T2")];
    }
    let clauses = clauses.items();
    if !clauses.is_empty() {
        // T-1: T1 with `where C > 0` in its second level, C the bottom's
        // count column and the literal 0 as written, the WHERE's one test.
        variant = (variant == Some("T1")
            && where_
                .as_ref()
                .is_some_and(|where_| clauses == std::slice::from_ref(where_))
            && clauses[0].at(1).at(2).int().is_some())
        .then_some("T-1");
    }
    if !variant.is_some_and(|variant| allowed.contains(&(all.len(), variant))) {
        return false;
    }
    // The second level, T1's or T2's: grouped by the customer column and
    // selecting it and the sum of each of ``sums``, each once.
    let [join, keys, items] = all[1].items() else {
        unreachable!()
    };
    let key = Lv::t([Lv::s("U"), customer, Lv::None]);
    let mut second: HashSet<Lv> = sums
        .iter()
        .map(|item| Lv::t([Lv::s("sum"), Lv::t([Lv::s("U"), item.clone(), Lv::None])]))
        .collect();
    second.insert(Lv::t([Lv::s("key"), key.clone()]));
    let items = items.items();
    let same = |items: &[Lv], expected: &HashSet<Lv>| {
        let found = set(items);
        found.len() == expected.len() && found.iter().all(|item| expected.contains(*item))
    };
    if !join.is_none()
        || keys.tuple() != Some(std::slice::from_ref(&key))
        || !distinct(items)
        || !same(items, &second)
    {
        return false;
    }
    if all.len() == 2 {
        return true;
    }
    // T-5 and T-6: a scalar third level selecting the sum of each sum of the
    // second level, each once.
    let [join, keys, items] = all[2].items() else {
        unreachable!()
    };
    let third: HashSet<Lv> = second
        .iter()
        .filter(|item| item.at(0).is("sum"))
        .map(|item| Lv::t([Lv::s("sum"), Lv::t([Lv::s("U"), item.clone(), Lv::None])]))
        .collect();
    let items = items.items();
    join.is_none() && keys.tuple() == Some(&[][..]) && distinct(items) && same(items, &third)
}
