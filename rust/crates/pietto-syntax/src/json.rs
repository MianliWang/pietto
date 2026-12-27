#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! The builder's generic tree [`J`] and its `pietto-ast-1` document value.

use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

#[derive(Clone)]
pub enum J {
    Null,
    Bool(bool),
    Int(PyInt),
    /// A number written with a dot.
    Decimal(PyDecimal),
    Str(String),
    /// A Python `str` that may hold a lone surrogate (a source path).
    Path(pyvalue::PyStr),
    Arr(Vec<J>),
    Obj(Vec<(&'static str, J)>),
}

impl J {
    pub fn int<T: Into<PyInt>>(v: T) -> J {
        J::Int(v.into())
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

/// The builder's tree as the `pietto-ast-1` document value
/// (`tools/oracle-dumps/dump_ast.py`): `{"$": class, ...}` nodes, a `Span` as
/// its six values in field order, an enum member as its value, an int as its
/// value and a number with a dot as `{"decimal": digits}`. Keep the tree in
/// memory: the AST is as deep as the source's flat chains, past what a JSON
/// reader that counts Python frames reads.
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
        J::Int(n) => Value::Int(n.clone()),
        #[cfg(feature = "forge-float-literals")]
        J::Decimal(n) if crate::forge_float_literals::reads() => Value::Float(n.to_f64()),
        J::Decimal(n) => Value::Object(vec![(
            key("decimal"),
            Value::Str(PyStr::from(n.format_f().as_str())),
        )]),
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
