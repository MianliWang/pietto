//! The Python values `tomllib.loads` returns, as plain Rust data.

use indexmap::IndexMap;

/// `dict[str, Any]`, in insertion order.
pub type Table = IndexMap<String, Value>;

/// One TOML value as tomllib builds it.
#[derive(Clone, Debug)]
pub enum Value {
    /// `str`.
    Str(String),
    /// `int`.
    Int(Int),
    /// `float`.
    Float(f64),
    /// `bool`.
    Bool(bool),
    /// `datetime.datetime`.
    Datetime(Datetime),
    /// `datetime.date`.
    Date(Date),
    /// `datetime.time` (always naive).
    Time(Time),
    /// `list`.
    Array(Vec<Value>),
    /// `dict`.
    Table(Table),
}

/// Dotted keys nest tables without recursing, so a document can be far deeper than the
/// recursion limit (CPython frees it with its trashcan); drop children from a heap stack.
///
/// ```
/// use pietto_toml::value::{Table, Value};
/// let mut value = Value::Table(Table::new());
/// for _ in 0..1_000_000 {
///     value = Value::Table(Table::from([("a".to_owned(), value)]));
/// }
/// std::thread::Builder::new().stack_size(64 * 1024).spawn(move || drop(value)).unwrap().join().unwrap();
/// ```
impl Drop for Value {
    fn drop(&mut self) {
        let children = |value: &mut Self| -> Vec<Self> {
            match value {
                Self::Array(items) => std::mem::take(items),
                Self::Table(table) => std::mem::take(table).into_values().collect(),
                _ => Vec::new(),
            }
        };
        let mut pending = children(self);
        while let Some(mut value) = pending.pop() {
            pending.extend(children(&mut value));
        }
    }
}

/// `datetime.date`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    /// 1..=9999.
    pub year: u16,
    /// 1..=12.
    pub month: u8,
    /// 1..=31, valid for the month.
    pub day: u8,
}

/// `datetime.time` without `tzinfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    /// 0..=23.
    pub hour: u8,
    /// 0..=59.
    pub minute: u8,
    /// 0..=59.
    pub second: u8,
    /// 0..=999999.
    pub microsecond: u32,
}

/// `datetime.datetime`. Python compares aware values by instant, so this
/// type has no `==`; compare the fields the way the caller's Python does.
#[derive(Clone, Copy, Debug)]
pub struct Datetime {
    /// The date part.
    pub date: Date,
    /// The time part.
    pub time: Time,
    /// `utcoffset()` in minutes; `None` for a naive (local) datetime. `Z`,
    /// `+00:00` and `-00:00` are all `timezone.utc`.
    pub offset_minutes: Option<i16>,
}

/// A Python `int` of any size: a sign and a little-endian base-2³² magnitude
/// without high zero limbs, so derived `==` is Python's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Int {
    negative: bool,
    magnitude: Vec<u32>,
}

impl Int {
    fn canonical(negative: bool, mut magnitude: Vec<u32>) -> Self {
        while magnitude.last() == Some(&0) {
            magnitude.pop();
        }
        Self {
            negative: negative && !magnitude.is_empty(),
            magnitude,
        }
    }

    /// From ASCII decimal digits (no sign, no underscores).
    pub(crate) fn from_decimal(negative: bool, digits: &str) -> Self {
        let mut magnitude: Vec<u32> = Vec::new();
        for chunk in digits.as_bytes().chunks(9) {
            let (mut carry, scale) = chunk.iter().fold((0u64, 1u64), |(value, scale), b| {
                (value * 10 + u64::from(b - b'0'), scale * 10)
            });
            for limb in &mut magnitude {
                let wide = u64::from(*limb) * scale + carry;
                *limb = wide as u32;
                carry = wide >> 32;
            }
            if carry != 0 {
                magnitude.push(carry as u32);
            }
        }
        Self::canonical(negative, magnitude)
    }

    /// From ASCII digits of radix `2^bits` (no prefix, no underscores).
    pub(crate) fn from_power_of_two(digits: &str, bits: u32) -> Self {
        let mut magnitude = Vec::new();
        let (mut acc, mut filled) = (0u64, 0u32);
        for c in digits.chars().rev() {
            acc |= u64::from(c.to_digit(1 << bits).expect("digits of the matched radix")) << filled;
            filled += bits;
            if filled >= 32 {
                magnitude.push(acc as u32);
                acc >>= 32;
                filled -= 32;
            }
        }
        magnitude.push(acc as u32);
        Self::canonical(false, magnitude)
    }

    /// The value as an `i64`, if it fits.
    ///
    /// ```
    /// # use pietto_toml::tomllib::loads;
    /// # use pietto_toml::value::Value;
    /// let doc = loads("a = 0xff\nb = 9223372036854775808\nc = -9_223_372_036_854_775_808", 999).unwrap();
    /// let int = |k: &str| match &doc[k] { Value::Int(i) => i.to_i64(), _ => unreachable!() };
    /// assert_eq!((int("a"), int("b"), int("c")), (Some(255), None, Some(i64::MIN)));
    /// ```
    #[must_use]
    pub fn to_i64(&self) -> Option<i64> {
        if self.magnitude.len() > 2 {
            return None;
        }
        let low = self
            .magnitude
            .iter()
            .rev()
            .fold(0i128, |acc, limb| (acc << 32) | i128::from(*limb));
        i64::try_from(if self.negative { -low } else { low }).ok()
    }

    /// `hex(n)`.
    ///
    /// ```
    /// # use pietto_toml::tomllib::loads;
    /// # use pietto_toml::value::Value;
    /// let doc = loads("a = 0\nb = -1_000\nc = 0o777777777777", 999).unwrap();
    /// let hex = |k: &str| match &doc[k] { Value::Int(i) => i.hex(), _ => unreachable!() };
    /// assert_eq!((hex("a"), hex("b"), hex("c")), ("0x0".into(), "-0x3e8".into(), "0xfffffffff".into()));
    /// ```
    #[must_use]
    pub fn hex(&self) -> String {
        let mut limbs = self.magnitude.iter().rev();
        let head = limbs.next().copied().unwrap_or(0);
        let mut out = format!("{}0x{head:x}", if self.negative { "-" } else { "" });
        for limb in limbs {
            out.push_str(&format!("{limb:08x}"));
        }
        out
    }
}
