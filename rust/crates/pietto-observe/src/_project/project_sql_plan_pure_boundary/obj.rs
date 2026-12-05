//! Python object semantics for the `fields` view `_relationships` reads:
//! each record becomes `{name: _data(value)}`, so its values are `None`,
//! `bool`, `str`, `Ref` and nested tuples, and the checks build `int`s and
//! tuples of their own. Every Python exception the checks can raise maps to
//! `INVALID_DOCUMENT` and every `require` to `INVALID_RELATION`, so only the
//! point where Python raises matters, never the exception class.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use indexmap::IndexMap;
use pyvalue::PyStr;
use pyvalue::unicode;

use super::Status;
use crate::_project::project_sql_plan_portable_schema::{self as schema, Data, Document, Record, Ref, Value};

/// A `_Reject`, or a Python exception already mapped to its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rej {
    pub(super) status: Status,
    pub(super) record: Option<usize>,
    pub(super) field: Option<usize>,
}

impl Rej {
    pub(super) const fn of(status: Status) -> Self {
        Self { status, record: None, field: None }
    }
}

pub(super) type P<T> = Result<T, Rej>;

/// An exception the evaluator's `except` answers with `INVALID_DOCUMENT`.
pub(super) const EXC: Rej = Rej::of(Status::InvalidDocument);

pub(super) const fn exc<T>() -> P<T> {
    Err(EXC)
}

/// `_require(condition, status)`.
pub(super) const fn need(condition: bool, status: Status) -> P<()> {
    if condition { Ok(()) } else { Err(Rej::of(status)) }
}

/// `require(condition)` inside `_relationships`.
pub(super) const fn req(condition: bool) -> P<()> {
    need(condition, Status::InvalidRelation)
}

/// A Python `int`, exact: a sign and its decimal magnitude.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct PInt {
    neg: bool,
    mag: String,
}

impl PInt {
    fn new(neg: bool, digits: &str) -> Self {
        let mag = digits.trim_start_matches('0');
        let mag = if mag.is_empty() { "0" } else { mag };
        Self { neg: neg && mag != "0", mag: mag.to_owned() }
    }

    pub(super) fn of(n: usize) -> Self {
        Self { neg: false, mag: n.to_string() }
    }

    /// The value as an index, when it is one.
    pub(super) fn index(&self) -> Option<isize> {
        let magnitude: isize = self.mag.parse().ok()?;
        Some(if self.neg { -magnitude } else { magnitude })
    }

    /// `self + 1`.
    pub(super) fn succ(&self) -> Self {
        if self.neg { Self::new(true, &decrement(&self.mag)) } else { Self { neg: false, mag: increment(&self.mag) } }
    }

    /// `self - 1`.
    pub(super) fn pred(&self) -> Self {
        if self.neg {
            Self { neg: true, mag: increment(&self.mag) }
        } else if self.mag == "0" {
            Self { neg: true, mag: "1".to_owned() }
        } else {
            Self::new(false, &decrement(&self.mag))
        }
    }

    /// `int(text)` for a `str`: CPython's base-10 grammar (surrounding
    /// whitespace, a sign, Unicode decimal digits, single underscores
    /// between digits) and its 4300-digit limit.
    fn parse(text: &PyStr) -> Option<Self> {
        let cps: Vec<u32> = text.code_points().collect();
        let (mut start, mut end) = (0, cps.len());
        while start < end && unicode::is_space(cps[start]) {
            start += 1;
        }
        while end > start && unicode::is_space(cps[end - 1]) {
            end -= 1;
        }
        let mut body = &cps[start..end];
        let neg = body.first() == Some(&u32::from('-'));
        if neg || body.first() == Some(&u32::from('+')) {
            body = &body[1..];
        }
        let mut digits = String::new();
        let mut after_underscore = true;
        for &cp in body {
            if cp == u32::from('_') {
                if after_underscore {
                    return None;
                }
                after_underscore = true;
                continue;
            }
            digits.push(char::from(b'0' + decimal_value(cp)?));
            after_underscore = false;
        }
        (!digits.is_empty() && !after_underscore && digits.len() <= 4300).then(|| Self::new(neg, &digits))
    }
}

/// The value of a Unicode decimal digit: Unicode keeps each run of ten
/// digits contiguous and in order, and adjacent runs start at a zero.
fn decimal_value(cp: u32) -> Option<u8> {
    if !unicode::is_decimal(cp) {
        return None;
    }
    let mut first = cp;
    while first > 0 && unicode::is_decimal(first - 1) {
        first -= 1;
    }
    u8::try_from((cp - first) % 10).ok()
}

fn increment(mag: &str) -> String {
    let mut digits = mag.as_bytes().to_vec();
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            return String::from_utf8(digits).unwrap_or_default();
        }
    }
    digits.insert(0, b'1');
    String::from_utf8(digits).unwrap_or_default()
}

/// `mag - 1` for a magnitude of at least one.
fn decrement(mag: &str) -> String {
    let mut digits = mag.as_bytes().to_vec();
    for digit in digits.iter_mut().rev() {
        if *digit == b'0' {
            *digit = b'9';
        } else {
            *digit -= 1;
            break;
        }
    }
    let text = String::from_utf8(digits).unwrap_or_default();
    let trimmed = text.trim_start_matches('0');
    if trimmed.is_empty() { "0".to_owned() } else { trimmed.to_owned() }
}

impl Ord for PInt {
    fn cmp(&self, other: &Self) -> Ordering {
        let magnitude = self.mag.len().cmp(&other.mag.len()).then_with(|| self.mag.cmp(&other.mag));
        match (self.neg, other.neg) {
            (false, false) => magnitude,
            (true, true) => magnitude.reverse(),
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
        }
    }
}

impl PartialOrd for PInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A Python object the checks read or build. A `Ref` is its record's
/// position: every reference a checked document holds is declared.
#[derive(Clone, Debug)]
pub(super) enum O {
    None,
    Bool(bool),
    Int(PInt),
    Str(PyStr),
    Ref(usize),
    Tup(Rc<[O]>),
}

impl O {
    pub(super) fn s(text: &str) -> Self {
        Self::Str(PyStr::from(text))
    }

    pub(super) fn tup(items: Vec<Self>) -> Self {
        Self::Tup(items.into())
    }

    pub(super) fn int_of(n: usize) -> Self {
        Self::Int(PInt::of(n))
    }

    fn number(&self) -> Option<Cow<'_, PInt>> {
        match self {
            Self::Bool(b) => Some(Cow::Owned(PInt::of(usize::from(*b)))),
            Self::Int(int) => Some(Cow::Borrowed(int)),
            _ => None,
        }
    }

    /// `self == "literal"`.
    pub(super) fn is(&self, literal: &str) -> bool {
        matches!(self, Self::Str(text) if text.as_surrogatepass_bytes() == literal.as_bytes())
    }

    /// `self in (literals...)`.
    pub(super) fn is_any(&self, literals: &[&str]) -> bool {
        literals.iter().any(|literal| self.is(literal))
    }

    /// `self is None`.
    pub(super) const fn none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// `bool(self)`.
    pub(super) fn truthy(&self) -> bool {
        match self {
            Self::None => false,
            Self::Bool(b) => *b,
            Self::Int(int) => int.mag != "0",
            Self::Str(text) => !text.is_empty(),
            Self::Ref(_) => true,
            Self::Tup(items) => !items.is_empty(),
        }
    }

    fn chars(text: &PyStr) -> Vec<Self> {
        text.code_points().map(|cp| Self::Str(PyStr::from_code_points([cp]).unwrap_or_default())).collect()
    }

    /// `len(self)`.
    pub(super) fn size(&self) -> P<usize> {
        match self {
            Self::Str(text) => Ok(text.code_points().count()),
            Self::Tup(items) => Ok(items.len()),
            _ => exc(),
        }
    }

    /// `iter(self)`: a tuple's items or a `str`'s characters.
    pub(super) fn items(&self) -> P<Cow<'_, [Self]>> {
        match self {
            Self::Tup(items) => Ok(Cow::Borrowed(items)),
            Self::Str(text) => Ok(Cow::Owned(Self::chars(text))),
            _ => exc(),
        }
    }

    /// `self[index]`.
    pub(super) fn at(&self, index: isize) -> P<Self> {
        let resolve = |len: usize| -> P<usize> {
            let len = isize::try_from(len).map_err(|_| EXC)?;
            let at = if index < 0 { index + len } else { index };
            if (0..len).contains(&at) { usize::try_from(at).map_err(|_| EXC) } else { exc() }
        };
        match self {
            Self::Tup(items) => Ok(items[resolve(items.len())?].clone()),
            Self::Str(text) => {
                let chars = Self::chars(text);
                Ok(chars[resolve(chars.len())?].clone())
            }
            _ => exc(),
        }
    }

    /// `self[start:stop]`.
    pub(super) fn slice(&self, start: Option<isize>, stop: Option<isize>) -> P<Self> {
        let bounds = |len: usize| -> (usize, usize) {
            let len = isize::try_from(len).unwrap_or(isize::MAX);
            let clamp = |at: isize| usize::try_from((if at < 0 { at + len } else { at }).clamp(0, len)).unwrap_or(0);
            let (a, b) = (clamp(start.unwrap_or(0)), clamp(stop.unwrap_or(len)));
            (a, b.max(a))
        };
        match self {
            Self::Tup(items) => {
                let (a, b) = bounds(items.len());
                Ok(Self::Tup(items[a..b].into()))
            }
            Self::Str(text) => {
                let cps: Vec<u32> = text.code_points().collect();
                let (a, b) = bounds(cps.len());
                Ok(Self::Str(PyStr::from_code_points(cps[a..b].iter().copied()).unwrap_or_default()))
            }
            _ => exc(),
        }
    }

    /// `needle in self`.
    pub(super) fn contains(&self, needle: &Self) -> P<bool> {
        match self {
            Self::Tup(items) => Ok(items.iter().any(|item| item == needle)),
            Self::Str(text) => match needle {
                Self::Str(part) => {
                    let hay: Vec<u32> = text.code_points().collect();
                    let part: Vec<u32> = part.code_points().collect();
                    Ok(part.is_empty() || hay.windows(part.len()).any(|window| window == part.as_slice()))
                }
                _ => exc(),
            },
            _ => exc(),
        }
    }

    /// `int(self)`.
    pub(super) fn int(&self) -> P<PInt> {
        match self {
            Self::Str(text) => PInt::parse(text).ok_or(EXC),
            _ => self.number().map(Cow::into_owned).ok_or(EXC),
        }
    }

    /// `a, b = self`.
    pub(super) fn pair(&self) -> P<(Self, Self)> {
        match &*self.items()? {
            [a, b] => Ok((a.clone(), b.clone())),
            _ => exc(),
        }
    }
}

impl PartialEq for O {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::Ref(a), Self::Ref(b)) => a == b,
            (Self::Tup(a), Self::Tup(b)) => a == b,
            _ => matches!((self.number(), other.number()), (Some(a), Some(b)) if a == b),
        }
    }
}

impl Eq for O {}

impl Hash for O {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::None => 0u8.hash(state),
            Self::Bool(_) | Self::Int(_) => {
                1u8.hash(state);
                self.number().hash(state);
            }
            Self::Str(text) => {
                2u8.hash(state);
                text.hash(state);
            }
            Self::Ref(position) => {
                3u8.hash(state);
                position.hash(state);
            }
            Self::Tup(items) => {
                4u8.hash(state);
                items.hash(state);
            }
        }
    }
}

/// `dict(value)` over a sequence of pairs.
pub(super) fn dict(value: &O) -> P<IndexMap<O, O>> {
    let mut out = IndexMap::new();
    for item in value.items()?.iter() {
        let (key, value) = item.pair()?;
        out.insert(key, value);
    }
    Ok(out)
}

/// `Counter(items)`.
pub(super) fn counter<T: Eq + Hash>(items: impl IntoIterator<Item = T>) -> HashMap<T, usize> {
    let mut out = HashMap::new();
    for item in items {
        *out.entry(item).or_insert(0) += 1;
    }
    out
}

/// One record's `{f.name: _data(f.value)}`.
pub(super) struct Rec(Vec<(&'static str, O)>);

const NONE: &O = &O::None;

impl Rec {
    /// `record[name]`.
    pub(super) fn at(&self, name: &str) -> P<&O> {
        self.0.iter().find(|(key, _)| *key == name).map(|(_, value)| value).ok_or(EXC)
    }

    /// `record.get(name)`.
    pub(super) fn get(&self, name: &str) -> &O {
        self.0.iter().find(|(key, _)| *key == name).map_or(NONE, |(_, value)| value)
    }

    /// `name in record`.
    pub(super) fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(key, _)| *key == name)
    }

    /// `record.items()`.
    pub(super) fn items(&self) -> &[(&'static str, O)] {
        &self.0
    }
}

/// Dict equality: the same keys, each with an equal value.
impl PartialEq for Rec {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().all(|(key, value)| other.has(key) && other.get(key) == value)
    }
}

/// `PREDICATE_VARIANT_BASES.get(kind, kind)`.
pub(super) fn base(kind: &str) -> &str {
    schema::predicate_variant_base(kind).unwrap_or(kind)
}

fn kind_of(record: &Record) -> &str {
    record.kind.as_str().unwrap_or("")
}

/// `_relationships`' `fields`, `kinds` and `declared` views.
pub(super) struct Cx<'d> {
    pub(super) doc: &'d Document,
    index: HashMap<&'d Ref, usize>,
    recs: Vec<Rec>,
    kinds: HashMap<&'d str, Vec<O>>,
}

impl<'d> Cx<'d> {
    /// Build the views of a document `_check` has validated.
    pub(super) fn new(doc: &'d Document) -> Self {
        let index: HashMap<&Ref, usize> = doc.records.iter().enumerate().map(|(i, r)| (&r.r#ref, i)).collect();
        let recs = doc
            .records
            .iter()
            .map(|record| {
                let names = schema::record_rule(&record.kind).map_or(&[][..], |rule| rule.fields);
                Rec(record
                    .fields
                    .iter()
                    .zip(names)
                    .map(|(field, rule)| (rule.name, data(&field.value, &index)))
                    .collect())
            })
            .collect();
        let mut kinds: HashMap<&str, Vec<O>> = HashMap::new();
        for (position, record) in doc.records.iter().enumerate() {
            let kind = kind_of(record);
            kinds.entry(kind).or_default().push(O::Ref(position));
            if let Some(base) = schema::predicate_variant_base(kind) {
                kinds.entry(base).or_default().push(O::Ref(position));
            }
        }
        Self { doc, index, recs, kinds }
    }

    /// `fields[x]`.
    pub(super) fn f(&self, x: &O) -> P<&Rec> {
        match x {
            O::Ref(position) => Ok(&self.recs[*position]),
            _ => exc(),
        }
    }

    /// `fields[x][name]`.
    pub(super) fn g(&self, x: &O, name: &str) -> P<&O> {
        self.f(x)?.at(name)
    }

    /// `declared[x]`.
    pub(super) fn record(&self, x: &O) -> P<&'d Record> {
        match x {
            O::Ref(position) => Ok(&self.doc.records[*position]),
            _ => exc(),
        }
    }

    /// `declared[x].kind`.
    pub(super) fn kind(&self, x: &O) -> P<&'d str> {
        Ok(kind_of(self.record(x)?))
    }

    /// `kinds.get(kind, ())`.
    pub(super) fn k(&self, kind: &str) -> &[O] {
        self.kinds.get(kind).map_or(&[], Vec::as_slice)
    }

    /// The `Ref` a schema reference names.
    pub(super) fn reference(&self, data: &Data) -> O {
        match data {
            Data::Ref(r) => self.index.get(r).map_or(O::None, |&position| O::Ref(position)),
            _ => O::None,
        }
    }
}

/// `_data(value)` with each `Ref` as its record's position.
fn data(value: &Value, index: &HashMap<&Ref, usize>) -> O {
    match &value.data {
        Data::Bool(b) => O::Bool(*b),
        Data::Text(text) => O::Str(text.clone()),
        Data::Ref(r) => index.get(r).map_or(O::None, |&position| O::Ref(position)),
        Data::Items(items) => O::tup(items.iter().map(|item| data(item, index)).collect()),
        // `_check` admits no other payload.
        Data::None | Data::Other => O::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(text: &str) -> Option<PInt> {
        PInt::parse(&PyStr::from(text))
    }

    #[test]
    fn python_int() {
        assert_eq!(int(" 0012 "), Some(PInt::of(12)));
        assert_eq!(int("-0"), Some(PInt::of(0)));
        assert_eq!(int("1_000"), Some(PInt::of(1000)));
        assert_eq!(int("\u{0661}\u{0662}"), Some(PInt::of(12)));
        assert_eq!(int("1__0"), None);
        assert_eq!(int("_1"), None);
        assert_eq!(int("- 1"), None);
        assert_eq!(int(""), None);
        assert_eq!(int(&"9".repeat(4301)), None);
        assert_eq!(PInt::of(9).succ(), PInt::of(10));
        assert_eq!(PInt::of(0).pred().succ(), PInt::of(0));
        assert!(int("-5") < int("3") && int("100") > int("99"));
        assert_eq!(O::Bool(true), O::int_of(1));
        assert_eq!(O::s("ab").pair(), Ok((O::s("a"), O::s("b"))));
        assert_eq!(O::s("abc").slice(Some(1), None), Ok(O::s("bc")));
    }
}
