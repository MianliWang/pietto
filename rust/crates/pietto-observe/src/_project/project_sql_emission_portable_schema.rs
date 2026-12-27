//! Closed private schema of `pietto.sql-emission-observation.v1`; data only
//! (`pietto._project.project_sql_emission_portable_schema`).
//!
//! The constants are generated from the oracle (`data.rs`); the five
//! primitive encoders are ported here. Python's `KeyError` for an unknown
//! family, set kind or quantifier is `None`.

use pyvalue::codec::{Errors, encode_utf8};
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::{PyError, PyInt, PyStr, float};

mod data;
pub use data::*;

/// One fixed Bool/Int/Float/Text value with its tag: the `(tag, value)`
/// pair `fixed_wire` and `literal_token` take.
#[derive(Clone, Debug, PartialEq)]
pub enum Fixed {
    Bool(bool),
    Int(PyInt),
    Float(f64),
    Text(PyStr),
}

impl Fixed {
    /// The fixed value's tag.
    #[must_use]
    pub const fn tag(&self) -> &'static str {
        match self {
            Self::Bool(_) => "Bool",
            Self::Int(_) => "Int",
            Self::Float(_) => "Float",
            Self::Text(_) => "Text",
        }
    }
}

/// `fixed_wire(tag, value)`: the exact typed wire form of one fixed value.
///
/// # Errors
/// `ValueError` from `str(int)` past CPython's 4300-digit limit.
pub fn fixed_wire(value: &Fixed) -> Result<Value, PyError> {
    let wire = match value {
        Fixed::Bool(flag) => Value::Bool(*flag),
        Fixed::Int(number) => Value::Str(PyStr::from(number.repr()?)),
        Fixed::Float(number) => Value::Str(PyStr::from(float::hex(*number))),
        Fixed::Text(text) => Value::Str(text.clone()),
    };
    Ok(Value::Object(vec![
        (Key::Str(PyStr::from("tag")), Value::Str(PyStr::from(value.tag()))),
        (Key::Str(PyStr::from("value")), wire),
    ]))
}

/// `literal_token(tag, value, family)`: the emitted SQL lexeme of one inline
/// fixed literal leaf. Any family but `"postgres"` spells MySQL's lexeme.
///
/// # Errors
/// `ValueError` from `str(int)` past 4300 digits; `UnicodeEncodeError` for a
/// Text value holding a lone surrogate.
pub fn literal_token(value: &Fixed, family: &str) -> Result<String, PyError> {
    let postgres = family == "postgres";
    Ok(match value {
        Fixed::Bool(flag) => (if *flag { "TRUE" } else { "FALSE" }).to_owned(),
        Fixed::Int(number) => number.repr()?,
        Fixed::Float(number) => {
            let text = float::repr(*number);
            if postgres {
                format!("'{text}'")
            } else if text.contains('e') {
                text
            } else {
                text + "e0"
            }
        }
        Fixed::Text(text) => {
            let bytes = encode_utf8(text, Errors::Strict)?;
            let plain = |b: &u8| b.is_ascii_alphanumeric() || b" _-.,/+()&#=".contains(b);
            if bytes.iter().all(plain) {
                // Two such texts are one under some collation of a MySQL connection.
                let twins = bytes.iter().any(u8::is_ascii_alphabetic) || bytes.ends_with(b" ");
                let introducer = if twins && family == "mysql" { "_binary" } else { "" };
                format!("{introducer}'{}'", String::from_utf8_lossy(&bytes))
            } else if postgres {
                let octal: String = bytes.iter().map(|b| format!("\\{b:03o}")).collect();
                format!("E'{octal}'")
            } else {
                let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                format!("X'{hex}'")
            }
        }
    })
}

fn lookup<V: Copy>(table: &[(&str, V)], key: &str) -> Option<V> {
    table.iter().find(|(name, _)| *name == key).map(|(_, value)| *value)
}

/// `quoted(name, family)`: the family's quoted identifier.
#[must_use]
pub fn quoted(name: &PyStr, family: &str) -> Option<PyStr> {
    let quote = u32::from(lookup(QUOTES, family)?.as_bytes()[0]);
    let mut out = PyStr::new();
    out.push(quote);
    for cp in name.code_points() {
        out.push(cp);
        if cp == quote {
            out.push(cp);
        }
    }
    out.push(quote);
    Some(out)
}

/// `set_spelling(kind, quantifier)`.
#[must_use]
pub fn set_spelling(kind: &str, quantifier: &str) -> Option<String> {
    Some(format!(" {} {} ", lookup(SET_KINDS, kind)?, lookup(SET_QUANTIFIERS, quantifier)?))
}

/// `canonical_bytes(document)`: compact UTF-8 JSON in the document's own key
/// order and one final LF.
///
/// # Errors
/// What `json.dumps(..., allow_nan=False)` or the UTF-8 encode raises.
pub fn canonical_bytes(document: &Value) -> Result<Vec<u8>, PyError> {
    let options = DumpsOptions { ensure_ascii: false, sort_keys: false, allow_nan: false, compact: true };
    let mut text = dumps(document, &options)?;
    text.push(0x0A);
    encode_utf8(&text, Errors::Strict)
}
