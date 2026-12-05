//! CPython's Unicode behaviour (its `unicodedata` version, not Rust's):
//! `unicodedata.category`, the `str.is*` predicates, `lower`/`upper`/
//! `casefold` with CPython's Final_Sigma rule, whitespace `split`/`strip`,
//! `splitlines`, and the `re` classes `\w`, `\d`, `\s` for `str` patterns.
//!
//! The tables are generated from the oracle interpreter by
//! `tools/gen_unicode_tables.py`; Rust's own `char` methods follow a newer
//! Unicode release and are never used here.

use crate::PyStr;
use crate::unicode_tables as t;

fn in_ranges(table: &[(u32, u32)], cp: u32) -> bool {
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                std::cmp::Ordering::Less
            } else if lo > cp {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn mapped(table: &[(u32, [u32; 3])], cp: u32) -> Option<&[u32]> {
    let i = table.binary_search_by_key(&cp, |e| e.0).ok()?;
    let m = &table[i].1;
    let n = m.iter().position(|&x| x == 0).unwrap_or(3);
    Some(&m[..n])
}

/// `unicodedata.category(chr(cp))`.
///
/// ```
/// assert_eq!(pyvalue::unicode::category(0x20), "Zs");
/// assert_eq!(pyvalue::unicode::category(0xD800), "Cs");
/// ```
#[must_use]
pub fn category(cp: u32) -> &'static str {
    let i = t::CATEGORY.partition_point(|e| e.1 < cp);
    t::CATEGORY.get(i).map_or("Cn", |e| t::CATEGORY_NAMES[usize::from(e.2)])
}

/// `chr(cp).isprintable()`.
#[must_use]
pub fn is_printable(cp: u32) -> bool {
    in_ranges(t::PRINTABLE, cp)
}

/// `chr(cp).isidentifier()`: XID_Start or `_`.
#[must_use]
pub fn is_xid_start(cp: u32) -> bool {
    in_ranges(t::XID_START, cp)
}

/// XID_Continue, as `str.isidentifier` reads every code point after the first.
#[must_use]
pub fn is_xid_continue(cp: u32) -> bool {
    in_ranges(t::XID_CONTINUE, cp)
}

/// `chr(cp).isspace()` (`Py_UNICODE_ISSPACE`).
#[must_use]
pub fn is_space(cp: u32) -> bool {
    in_ranges(t::SPACE, cp)
}

/// `chr(cp).isdecimal()`.
#[must_use]
pub fn is_decimal(cp: u32) -> bool {
    in_ranges(t::DECIMAL, cp)
}

/// `chr(cp).isdigit()`.
#[must_use]
pub fn is_digit(cp: u32) -> bool {
    in_ranges(t::DIGIT, cp)
}

/// `chr(cp).isnumeric()`.
#[must_use]
pub fn is_numeric(cp: u32) -> bool {
    in_ranges(t::NUMERIC, cp)
}

/// `chr(cp).isalpha()`.
#[must_use]
pub fn is_alpha(cp: u32) -> bool {
    in_ranges(t::ALPHA, cp)
}

/// `chr(cp).isalnum()`: alpha, decimal, digit or numeric.
#[must_use]
pub fn is_alnum(cp: u32) -> bool {
    is_alpha(cp) || is_decimal(cp) || is_digit(cp) || is_numeric(cp)
}

/// A `str.splitlines` boundary (`\r\n` counts once).
#[must_use]
pub fn is_linebreak(cp: u32) -> bool {
    in_ranges(t::LINEBREAK, cp)
}

/// `re` `\w` in a `str` pattern without `re.ASCII`.
#[must_use]
pub fn is_re_word(cp: u32) -> bool {
    cp == 0x5F || is_alnum(cp)
}

/// `re` `\d` in a `str` pattern without `re.ASCII`.
#[must_use]
pub fn is_re_digit(cp: u32) -> bool {
    is_decimal(cp)
}

/// `re` `\s` in a `str` pattern without `re.ASCII`.
#[must_use]
pub fn is_re_space(cp: u32) -> bool {
    is_space(cp)
}

/// `s.isidentifier()`.
///
/// ```
/// use pyvalue::{unicode::is_identifier, PyStr};
/// assert!(is_identifier(&PyStr::from("_é1")));
/// assert!(!is_identifier(&PyStr::from("1a")));
/// assert!(!is_identifier(&PyStr::from("")));
/// ```
#[must_use]
pub fn is_identifier(s: &PyStr) -> bool {
    let mut cps = s.code_points();
    cps.next().is_some_and(is_xid_start) && cps.all(is_xid_continue)
}

/// `s.isprintable()` (true for the empty string).
#[must_use]
pub fn str_is_printable(s: &PyStr) -> bool {
    s.code_points().all(is_printable)
}

/// `s.isspace()` (false for the empty string).
#[must_use]
pub fn str_is_space(s: &PyStr) -> bool {
    !s.is_empty() && s.code_points().all(is_space)
}

/// `s.lower()`, with CPython's Final_Sigma rule for U+03A3.
///
/// ```
/// use pyvalue::{unicode::lower, PyStr};
/// assert_eq!(lower(&PyStr::from("ΟΔΟΣ Σ")).as_str(), Some("οδος σ"));
/// assert_eq!(lower(&PyStr::from("İ")).as_str(), Some("i\u{307}"));
/// ```
#[must_use]
pub fn lower(s: &PyStr) -> PyStr {
    let cps: Vec<u32> = s.code_points().collect();
    let mut out = PyStr::new();
    for (i, &cp) in cps.iter().enumerate() {
        if cp == 0x3A3 {
            out.push(if final_sigma(&cps, i) { 0x3C2 } else { 0x3C3 });
        } else if let Some(m) = mapped(t::LOWER, cp) {
            m.iter().for_each(|&c| out.push(c));
        } else {
            out.push(cp);
        }
    }
    out
}

/// CPython's `handle_capital_sigma`.
fn final_sigma(cps: &[u32], i: usize) -> bool {
    let ignorable = |cp: u32| in_ranges(t::CASE_IGNORABLE, cp);
    let cased = |cp: u32| in_ranges(t::CASED, cp);
    let before = cps[..i].iter().rev().copied().find(|&c| !ignorable(c));
    if !before.is_some_and(cased) {
        return false;
    }
    cps[i + 1..].iter().copied().find(|&c| !ignorable(c)).is_none_or(|c| !cased(c))
}

fn map_each(s: &PyStr, table: &[(u32, [u32; 3])]) -> PyStr {
    let mut out = PyStr::new();
    for cp in s.code_points() {
        match mapped(table, cp) {
            Some(m) => m.iter().for_each(|&c| out.push(c)),
            None => out.push(cp),
        }
    }
    out
}

/// `s.upper()`.
///
/// ```
/// use pyvalue::{unicode::upper, PyStr};
/// assert_eq!(upper(&PyStr::from("straße")).as_str(), Some("STRASSE"));
/// ```
#[must_use]
pub fn upper(s: &PyStr) -> PyStr {
    map_each(s, t::UPPER)
}

/// `s.casefold()`.
///
/// ```
/// use pyvalue::{unicode::casefold, PyStr};
/// assert_eq!(casefold(&PyStr::from("Straße")).as_str(), Some("strasse"));
/// ```
#[must_use]
pub fn casefold(s: &PyStr) -> PyStr {
    map_each(s, t::CASEFOLD)
}

fn collect(cps: &[u32]) -> PyStr {
    cps.iter().copied().collect()
}

/// `s.split()`: runs of `str.isspace` code points separate, empty parts drop.
#[must_use]
pub fn split_whitespace(s: &PyStr) -> Vec<PyStr> {
    let cps: Vec<u32> = s.code_points().collect();
    cps.split(|&c| is_space(c)).filter(|p| !p.is_empty()).map(collect).collect()
}

/// `s.strip()`.
#[must_use]
pub fn strip(s: &PyStr) -> PyStr {
    let cps: Vec<u32> = s.code_points().collect();
    let start = cps.iter().position(|&c| !is_space(c)).unwrap_or(cps.len());
    let end = cps.iter().rposition(|&c| !is_space(c)).map_or(start, |e| e + 1);
    collect(&cps[start..end.max(start)])
}

/// `s.splitlines()` (without `keepends`).
///
/// ```
/// use pyvalue::{unicode::splitlines, PyStr};
/// let parts = splitlines(&PyStr::from("a\r\nb\u{2028}\n"));
/// assert_eq!(parts, [PyStr::from("a"), PyStr::from("b"), PyStr::from("")]);
/// ```
#[must_use]
pub fn splitlines(s: &PyStr) -> Vec<PyStr> {
    let cps: Vec<u32> = s.code_points().collect();
    let mut parts = Vec::new();
    let mut i = 0;
    while i < cps.len() {
        let j = i;
        while i < cps.len() && !is_linebreak(cps[i]) {
            i += 1;
        }
        let eol = i;
        if i < cps.len() {
            i += if cps[i] == 0x0D && cps.get(i + 1) == Some(&0x0A) { 2 } else { 1 };
        }
        parts.push(collect(&cps[j..eol]));
    }
    parts
}

/// `s.title()` for an ASCII `s` (Pietto's one call site titles an internal
/// ASCII subject name: `semantic/capability_inventory.py:681`).
///
/// ```
/// use pyvalue::{unicode::title_ascii, PyStr};
/// assert_eq!(title_ascii(&PyStr::from("type_alias 2nd")).unwrap(), PyStr::from("Type_Alias 2Nd"));
/// ```
///
/// # Errors
/// `KitUnsupported` for a non-ASCII `s` (titlecase and cased tables are not
/// in this crate).
pub fn title_ascii(s: &PyStr) -> Result<PyStr, crate::PyError> {
    let Some(text) = s.as_str().filter(|t| t.is_ascii()) else {
        return Err(crate::PyError::new(crate::PyErrorKind::KitUnsupported, "str.title of non-ASCII text"));
    };
    let mut previous_cased = false;
    let titled: String = text
        .chars()
        .map(|c| {
            let out = if previous_cased { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() };
            previous_cased = c.is_ascii_alphabetic();
            out
        })
        .collect();
    Ok(PyStr::from(titled))
}
