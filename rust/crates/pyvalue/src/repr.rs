//! `repr(str)` and `ascii(str)` (CPython's `unicode_repr`), which Pietto's
//! diagnostics reach through `{x!r}` and `repr(value)`, and `repr` of the
//! composite objects ([`Obj`]) those `!r` fields hold.

use crate::unicode::is_printable;
use crate::{PyError, PyInt, PyStr, float};

fn push_escape(out: &mut String, cp: u32) {
    use std::fmt::Write as _;
    let _ = if cp <= 0xFF {
        write!(out, "\\x{cp:02x}")
    } else if cp <= 0xFFFF {
        write!(out, "\\u{cp:04x}")
    } else {
        write!(out, "\\U{cp:08x}")
    };
}

fn quote_of(s: &PyStr) -> char {
    let b = s.as_surrogatepass_bytes();
    if b.contains(&b'\'') && !b.contains(&b'"') { '"' } else { '\'' }
}

/// `repr(s)`. The result never holds a surrogate (they are not printable).
///
/// ```
/// use pyvalue::{repr::repr_str, PyStr};
/// assert_eq!(repr_str(&PyStr::from("it's")), "\"it's\"");
/// assert_eq!(repr_str(&PyStr::from("a\tb\u{7f}\u{a0}é")), "'a\\tb\\x7f\\xa0é'");
/// assert_eq!(repr_str(&PyStr::from_code_points([0xDC80, 0x10FFFF]).unwrap()), "'\\udc80\\U0010ffff'");
/// ```
#[must_use]
pub fn repr_str(s: &PyStr) -> String {
    render(s, false)
}

/// `ascii(s)`: `repr(s)` with every non-ASCII code point escaped.
///
/// ```
/// use pyvalue::{repr::ascii_str, PyStr};
/// assert_eq!(ascii_str(&PyStr::from("é😀")), "'\\xe9\\U0001f600'");
/// ```
#[must_use]
pub fn ascii_str(s: &PyStr) -> String {
    render(s, true)
}

fn render(s: &PyStr, ascii_only: bool) -> String {
    let quote = quote_of(s);
    let mut out = String::with_capacity(s.as_surrogatepass_bytes().len() + 2);
    out.push(quote);
    for cp in s.code_points() {
        match cp {
            0x5C => out.push_str("\\\\"),
            0x09 => out.push_str("\\t"),
            0x0A => out.push_str("\\n"),
            0x0D => out.push_str("\\r"),
            _ if cp == quote as u32 => {
                out.push('\\');
                out.push(quote);
            }
            0..=0x1F | 0x7F => push_escape(&mut out, cp),
            0x20..=0x7E => out.push(char::from(cp as u8)),
            _ if !ascii_only && is_printable(cp) => out.push(char::from_u32(cp).unwrap_or('\u{FFFD}')),
            _ => push_escape(&mut out, cp),
        }
    }
    out.push(quote);
    out
}

/// A Python object as `repr()` sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum Obj {
    /// `None`.
    None,
    /// `True` / `False`.
    Bool(bool),
    /// An `int`.
    Int(PyInt),
    /// A `float`.
    Float(f64),
    /// A `str`.
    Str(PyStr),
    /// A `tuple`.
    Tuple(Vec<Obj>),
    /// A `list`.
    List(Vec<Obj>),
    /// A `dict`, in insertion order.
    Dict(Vec<(Obj, Obj)>),
    /// A `@dataclass` instance with the generated `__repr__`: the class
    /// `__qualname__` and its `repr=True` fields in declaration order.
    Dataclass {
        /// `type(x).__qualname__`.
        name: String,
        /// `(field name, value)`.
        fields: Vec<(String, Obj)>,
    },
    /// An `enum.Enum` member (plain, `str` or `int` mixin): `<Class.NAME: repr(value)>`.
    Enum {
        /// `type(x).__name__`.
        class: String,
        /// The member's `_name_`.
        name: String,
        /// The member's `_value_`.
        value: Box<Obj>,
    },
}

/// `repr(obj)`; nesting depth is not limited here.
///
/// ```
/// use pyvalue::repr::{repr_obj, Obj};
/// use pyvalue::PyStr;
/// let one = Obj::Tuple(vec![Obj::Str(PyStr::from("a"))]);
/// assert_eq!(repr_obj(&one).unwrap(), "('a',)");
/// let member = Obj::Enum { class: "Kind".into(), name: "A".into(), value: Box::new(Obj::Str(PyStr::from("a"))) };
/// let dc = Obj::Dataclass { name: "P".into(), fields: vec![("k".into(), member), ("n".into(), Obj::None)] };
/// assert_eq!(repr_obj(&dc).unwrap(), "P(k=<Kind.A: 'a'>, n=None)");
/// ```
///
/// # Errors
/// `ValueError` for an `int` over the 4300-digit limit.
pub fn repr_obj(obj: &Obj) -> Result<String, PyError> {
    let mut out = String::new();
    write_obj(obj, &mut out)?;
    Ok(out)
}

fn write_seq(items: &[Obj], open: &str, close: &str, out: &mut String) -> Result<(), PyError> {
    out.push_str(open);
    for (k, item) in items.iter().enumerate() {
        if k > 0 {
            out.push_str(", ");
        }
        write_obj(item, out)?;
    }
    out.push_str(close);
    Ok(())
}

fn write_obj(obj: &Obj, out: &mut String) -> Result<(), PyError> {
    match obj {
        Obj::None => out.push_str("None"),
        Obj::Bool(b) => out.push_str(if *b { "True" } else { "False" }),
        Obj::Int(n) => out.push_str(&n.repr()?),
        Obj::Float(x) => out.push_str(&float::repr(*x)),
        Obj::Str(s) => out.push_str(&repr_str(s)),
        Obj::Tuple(items) if items.len() == 1 => write_seq(items, "(", ",)", out)?,
        Obj::Tuple(items) => write_seq(items, "(", ")", out)?,
        Obj::List(items) => write_seq(items, "[", "]", out)?,
        Obj::Dict(pairs) => {
            out.push('{');
            for (k, (key, value)) in pairs.iter().enumerate() {
                if k > 0 {
                    out.push_str(", ");
                }
                write_obj(key, out)?;
                out.push_str(": ");
                write_obj(value, out)?;
            }
            out.push('}');
        }
        Obj::Dataclass { name, fields } => {
            out.push_str(name);
            out.push('(');
            for (k, (field, value)) in fields.iter().enumerate() {
                if k > 0 {
                    out.push_str(", ");
                }
                out.push_str(field);
                out.push('=');
                write_obj(value, out)?;
            }
            out.push(')');
        }
        Obj::Enum { class, name, value } => {
            out.push('<');
            out.push_str(class);
            out.push('.');
            out.push_str(name);
            out.push_str(": ");
            write_obj(value, out)?;
            out.push('>');
        }
    }
    Ok(())
}
