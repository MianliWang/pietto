//! The builder's generic tree [`J`] and its `pietto-ast-1` document value.

use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

pub enum J {
    Null,
    Bool(bool),
    /// An integer already rendered in decimal (Python ints are exact).
    Int(String),
    Str(String),
    /// A Python `str` that may hold a lone surrogate (a source path).
    Path(pyvalue::PyStr),
    Arr(Vec<J>),
    Obj(Vec<(&'static str, J)>),
}

impl J {
    pub fn int<T: std::fmt::Display>(v: T) -> J {
        J::Int(v.to_string())
    }
    pub fn s<S: Into<String>>(v: S) -> J {
        J::Str(v.into())
    }
    pub fn opt_s(v: Option<String>) -> J {
        match v {
            Some(s) => J::Str(s),
            None => J::Null,
        }
    }
    pub fn opt_path(v: Option<pyvalue::PyStr>) -> J {
        v.map_or(J::Null, J::Path)
    }
}

/// Python `repr(float)` for a finite, non-negative f64 (Pietto literals have no sign).
pub fn py_float_repr(x: f64) -> String {
    if x == 0.0 {
        return "0.0".to_string();
    }
    // Rust's `{:e}` gives the shortest round-trip digits: "d.ddde[-]N".
    let e = format!("{:e}", x);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1; // position of the decimal point relative to digits
    let n = digits.len() as i32;
    if -4 < decpt && decpt <= 16 {
        if decpt <= 0 {
            let mut s = String::from("0.");
            for _ in 0..(-decpt) {
                s.push('0');
            }
            s.push_str(&digits);
            s
        } else if decpt >= n {
            let mut s = digits.clone();
            for _ in 0..(decpt - n) {
                s.push('0');
            }
            s.push_str(".0");
            s
        } else {
            let (a, b) = digits.split_at(decpt as usize);
            format!("{}.{}", a, b)
        }
    } else {
        let (a, b) = digits.split_at(1);
        let mut s = a.to_string();
        if !b.is_empty() {
            s.push('.');
            s.push_str(b);
        }
        let ee = decpt - 1;
        if ee < 0 {
            s.push_str(&format!("e-{:02}", -ee));
        } else {
            s.push_str(&format!("e+{:02}", ee));
        }
        s
    }
}

/// The builder's tree as the `pietto-ast-1` document value
/// (`tools/oracle-dumps/dump_ast.py`): `{"$": class, ...}` nodes, a `Span` as
/// its six values in field order, an enum member as its value, a float as its
/// `repr`'s value. A value, not text: the AST is as deep as the source's flat
/// chains, past what a JSON reader that counts Python frames reads.
pub fn ast_value(root: &J) -> Value {
    Value::Object(vec![
        (key("pietto-ast"), Value::Int(PyInt::from(1))),
        (key("root"), node_value(root)),
    ])
}

fn key(name: &str) -> Key {
    Key::Str(PyStr::from(name))
}

fn node_value(v: &J) -> Value {
    match v {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Int(digits) => {
            let (negative, digits) = match digits.strip_prefix('-') {
                Some(rest) => (true, rest),
                None => (false, digits.as_str()),
            };
            Value::Int(PyInt::from_decimal(negative, digits).expect("a decimal int"))
        }
        J::Str(text) => Value::Str(PyStr::from(text.as_str())),
        J::Path(text) => Value::Str(text.clone()),
        J::Arr(items) => Value::Array(items.iter().map(node_value).collect()),
        J::Obj(fields) => match fields.first() {
            Some(("$type", J::Str(class))) if class == "Span" => Value::Array(
                fields[1..]
                    .iter()
                    .map(|(_, item)| node_value(item))
                    .collect(),
            ),
            Some(("$enum", _)) => node_value(&fields[2].1),
            Some(("$float", J::Str(repr))) => Value::Float(repr.parse().expect("a float repr")),
            first => {
                let rest = match first {
                    Some(("$type", _)) => &fields[1..],
                    _ => &fields[..],
                };
                let class = match first {
                    Some(("$type", class)) => vec![(key("$"), node_value(class))],
                    _ => Vec::new(),
                };
                Value::Object(
                    class
                        .into_iter()
                        .chain(
                            rest.iter()
                                .map(|(name, item)| (key(name), node_value(item))),
                        )
                        .collect(),
                )
            }
        },
    }
}
