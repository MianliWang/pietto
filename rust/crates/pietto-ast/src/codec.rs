//! The S-P AST codec `pietto-ast-1`: the bytes `tools/oracle-dumps/dump_ast.py`
//! writes for the oracle parser's AST, read and written again here.
//!
//! A document is `{"pietto-ast":1,"root":<Script or null>}` and a newline,
//! as `json.dumps(..., ensure_ascii=True, separators=(",", ":"))` writes it.
//! A node is `{"$": class, <field>: <value>, ...}` in dataclass field order,
//! then `"$inlined": [...]` for an expression with inlined arguments; its id
//! is its position in the preorder of first visits, and a later visit is
//! `{"$ref": id}`. A [`Span`] is `[path, line, column, end_line, end_column,
//! occurrence]`; a `date`/`datetime` is `{"date": iso}`/`{"datetime": iso}`,
//! and a number written with a dot is `{"decimal": digits}`;
//! a tuple is an array and an enum member its value. A field newer than the
//! recorded documents ([`Field::NEWER`]) is written only when it holds a
//! value. Reading is strict: any other key, order or type is an error, so a
//! document that reads back writes the same bytes.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use pyvalue::PyStr;
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{self, DumpsOptions, Key, Value};
use pyvalue::json_read::{self, Hooks};

use crate::ast_nodes::{
    Ast, AstNode, ConstantQuotient, Date, DateTime, DecimalLiteral, FieldValue, Id, LiteralValue,
    NodeId, NodeKind, Span, check,
};
use crate::inline_argument::InlinedArgument;
use crate::window_identity::WindowFunctionIdentity;

/// The format version this codec reads and writes.
pub const FORMAT: i64 = 1;

/// Why a document does not read as `pietto-ast-1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecError {
    message: String,
}

impl CodecError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    fn at(self, place: &str) -> Self {
        Self {
            message: format!("{place}: {}", self.message),
        }
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CodecError {}

/// Write `root` of `ast` as a `pietto-ast-1` document.
///
/// # Errors
/// What `json.dumps` raises for the same value (nesting deeper than its
/// recursion budget, an int over 4300 digits).
pub fn encode_document(ast: &Ast, root: Option<NodeId>) -> Result<String, CodecError> {
    encode(ast, root, true)
}

/// [`encode_document`] of one node without its places and the `def` parameters it is an argument
/// of: two nodes written alike in two places have one shape. It is a comparison key, which
/// nothing reads back.
///
/// # Errors
/// As [`encode_document`].
pub fn encode_shape(ast: &Ast, root: NodeId) -> Result<String, CodecError> {
    encode(ast, Some(root), false)
}

fn encode(ast: &Ast, root: Option<NodeId>, spans: bool) -> Result<String, CodecError> {
    let mut encoder = Encoder {
        ast,
        seen: HashMap::new(),
        spans,
    };
    let root = root.map_or(Value::Null, |raw| encode_node(&mut encoder, raw));
    let document = Value::Object(vec![
        (key("pietto-ast"), Value::Int(FORMAT.into())),
        (key("root"), root),
    ]);
    let options = DumpsOptions {
        ensure_ascii: true,
        sort_keys: false,
        allow_nan: true,
        compact: true,
    };
    let text =
        json::dumps(&document, &options).map_err(|error| CodecError::new(error.to_string()))?;
    let mut text = text
        .as_str()
        .ok_or_else(|| CodecError::new("ensure_ascii output is ASCII"))?
        .to_owned();
    text.push('\n');
    Ok(text)
}

/// Read a `pietto-ast-1` document into a new arena; the root is any node
/// (a parse writes a `Script`, or `null` when it failed).
///
/// # Errors
/// Anything but a document [`encode_document`] writes, or a node whose
/// `__post_init__` would raise.
pub fn decode_document(text: &str) -> Result<(Ast, Option<NodeId>), CodecError> {
    let body = text
        .strip_suffix('\n')
        .ok_or_else(|| CodecError::new("a document ends with one newline"))?;
    let value = json_read::loads(&PyStr::from(body), &mut Hooks::default())
        .map_err(|error| CodecError::new(error.to_string()))?;
    decode_value(&value)
}

/// Read a `pietto-ast-1` document already parsed to a JSON value (a parse
/// builds one: its AST can be deeper than the JSON reader reads).
///
/// # Errors
/// As [`decode_document`].
pub fn decode_value(value: &Value) -> Result<(Ast, Option<NodeId>), CodecError> {
    let mut decoder = Decoder {
        ast: Ast::new(),
        ids: Vec::new(),
    };
    let mut reader = ObjectReader::new(value)?;
    let version: i64 = reader.field("pietto-ast", &mut decoder)?;
    if version != FORMAT {
        return Err(CodecError::new(format!(
            "unknown pietto-ast version {version}"
        )));
    }
    let root = match reader.take("root")? {
        Value::Null => None,
        value => Some(
            decoder
                .kind_of(value)?
                .decode(value, &mut decoder)
                .map_err(|error| error.at("root"))?,
        ),
    };
    reader.finish()?;
    Ok((decoder.ast, root))
}

/// Writes nodes with preorder ids.
pub struct Encoder<'a> {
    ast: &'a Ast,
    seen: HashMap<NodeId, u32>,
    /// Whether a span is written: a shape has none.
    spans: bool,
}

/// Reads nodes into a fresh arena.
pub struct Decoder {
    ast: Ast,
    /// Codec id to arena id; `None` while the node's fields are being read.
    ids: Vec<Option<NodeId>>,
}

impl Decoder {
    /// The class of the node `value` writes or refers to.
    pub(crate) fn kind_of(&self, value: &Value) -> Result<NodeKind, CodecError> {
        let pairs = as_object(value)?;
        match pairs.first() {
            Some((Key::Str(name), tag)) if name.as_str() == Some("$") => {
                let name = as_text(tag)?;
                NodeKind::from_name(name)
                    .ok_or_else(|| CodecError::new(format!("unknown node class {name:?}")))
            }
            Some((Key::Str(name), target)) if name.as_str() == Some("$ref") && pairs.len() == 1 => {
                Ok(self.ast.kind(self.resolve(target)?))
            }
            _ => Err(CodecError::new(
                "a node starts with \"$\" or is one \"$ref\"",
            )),
        }
    }

    fn resolve(&self, target: &Value) -> Result<NodeId, CodecError> {
        let index = usize::try_from(int::<u32>(target)?)
            .map_err(|_| CodecError::new("$ref out of range"))?;
        match self.ids.get(index) {
            Some(Some(raw)) => Ok(*raw),
            Some(None) => Err(CodecError::new(format!(
                "$ref {index} names an enclosing node"
            ))),
            None => Err(CodecError::new(format!(
                "$ref {index} names no earlier node"
            ))),
        }
    }
}

/// A dataclass's fields in order, as [`Field`]s.
pub trait NodeFields: Sized {
    /// Append `(name, value)` for every field.
    fn encode_fields(&self, encoder: &mut Encoder<'_>, out: &mut Vec<(Key, Value)>);
    /// Read every field, in order.
    ///
    /// # Errors
    /// A missing, misplaced or ill-typed field.
    fn decode_fields(
        reader: &mut ObjectReader<'_>,
        decoder: &mut Decoder,
    ) -> Result<Self, CodecError>;
    /// Append `(name, walk)` for every field.
    fn walk_fields(&self, out: &mut Vec<(&'static str, FieldValue)>);
    /// `getattr(node, name, None)` when that is a `str`.
    fn text_field(&self, name: &str) -> Option<&str>;
    /// A copy with every node a field holds replaced by `map(field name,
    /// node)`, in [`walk_fields`](Self::walk_fields) order (the fields of
    /// `dataclasses.replace`).
    fn map_fields(&self, ast: &Ast, map: &mut dyn FnMut(&'static str, NodeId) -> NodeId) -> Self;
}

/// One field type's encoding.
pub trait Field: Sized + Clone {
    /// Whether an `Option` or a `Vec` of this type that holds nothing has no key: the
    /// documents recorded before the field came have none either.
    const NEWER: bool = false;
    /// The value of a field that has no key; `None` when it needs one.
    fn absent() -> Option<Self> {
        None
    }
    /// Whether the field is written without a key.
    fn omitted(&self) -> bool {
        false
    }
    /// The JSON value.
    fn encode(&self, encoder: &mut Encoder<'_>) -> Value;
    /// Read the JSON value.
    ///
    /// # Errors
    /// A value of another shape.
    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError>;
    /// What a dataclass walker sees here.
    fn walk(&self) -> FieldValue {
        FieldValue::Leaf
    }
    /// This value when it is a `str` (`isinstance(value, str)`).
    fn text(&self) -> Option<&str> {
        None
    }
    /// A copy with every node held here replaced by `map(node)`, in
    /// [`walk`](Self::walk) order.
    ///
    /// # Panics
    /// When `map` gives a node of a class this field does not admit.
    fn map_nodes(&self, ast: &Ast, map: &mut dyn FnMut(NodeId) -> NodeId) -> Self {
        let _ = (ast, map);
        self.clone()
    }
}

/// Reads one JSON object's keys in their written order.
pub struct ObjectReader<'v> {
    pairs: &'v [(Key, Value)],
    at: usize,
}

impl<'v> ObjectReader<'v> {
    fn new(value: &'v Value) -> Result<Self, CodecError> {
        Ok(Self {
            pairs: as_object(value)?,
            at: 0,
        })
    }

    fn next_is(&self, name: &str) -> bool {
        matches!(self.pairs.get(self.at), Some((Key::Str(key), _)) if key.as_str() == Some(name))
    }

    fn take(&mut self, name: &str) -> Result<&'v Value, CodecError> {
        if !self.next_is(name) {
            return Err(CodecError::new(format!(
                "expected the key {name:?} at position {}",
                self.at
            )));
        }
        self.at += 1;
        Ok(&self.pairs[self.at - 1].1)
    }

    /// Read the next key, which must be `name`.
    ///
    /// # Errors
    /// Another key, or a value `T` does not read.
    pub fn field<T: Field>(&mut self, name: &str, decoder: &mut Decoder) -> Result<T, CodecError> {
        if let Some(absent) = T::absent().filter(|_| !self.next_is(name)) {
            return Ok(absent);
        }
        let value = self.take(name)?;
        T::decode(value, decoder).map_err(|error| error.at(name))
    }

    fn finish(&self) -> Result<(), CodecError> {
        if self.at == self.pairs.len() {
            Ok(())
        } else {
            Err(CodecError::new(format!(
                "unexpected key at position {}",
                self.at
            )))
        }
    }
}

pub(crate) fn key(name: &str) -> Key {
    Key::Str(PyStr::from(name))
}

pub(crate) fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

/// The Python field name of a Rust field (`r#type` is `type`).
pub(crate) fn field_name(rust: &'static str) -> &'static str {
    rust.strip_prefix("r#").unwrap_or(rust)
}

fn as_object(value: &Value) -> Result<&[(Key, Value)], CodecError> {
    match value {
        Value::Object(pairs) => Ok(pairs),
        _ => Err(CodecError::new("expected an object")),
    }
}

fn as_array(value: &Value) -> Result<&[Value], CodecError> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err(CodecError::new("expected an array")),
    }
}

pub(crate) fn as_text(value: &Value) -> Result<&str, CodecError> {
    match value {
        Value::Str(text) => text
            .as_str()
            .ok_or_else(|| CodecError::new("a string holds a lone surrogate")),
        _ => Err(CodecError::new("expected a string")),
    }
}

fn int<T: TryFrom<i64>>(value: &Value) -> Result<T, CodecError> {
    match value {
        Value::Int(number) => number
            .decimal_unlimited()
            .parse::<i64>()
            .ok()
            .and_then(|number| T::try_from(number).ok())
            .ok_or_else(|| CodecError::new("integer out of range")),
        _ => Err(CodecError::new("expected an integer")),
    }
}

impl Field for String {
    fn encode(&self, _: &mut Encoder<'_>) -> Value {
        text(self)
    }

    fn decode(value: &Value, _: &mut Decoder) -> Result<Self, CodecError> {
        as_text(value).map(str::to_owned)
    }

    fn text(&self) -> Option<&str> {
        Some(self)
    }
}

impl Field for bool {
    fn encode(&self, _: &mut Encoder<'_>) -> Value {
        Value::Bool(*self)
    }

    fn decode(value: &Value, _: &mut Decoder) -> Result<Self, CodecError> {
        match value {
            Value::Bool(flag) => Ok(*flag),
            _ => Err(CodecError::new("expected a bool")),
        }
    }
}

impl Field for u32 {
    fn encode(&self, _: &mut Encoder<'_>) -> Value {
        Value::Int((*self).into())
    }

    fn decode(value: &Value, _: &mut Decoder) -> Result<Self, CodecError> {
        int(value)
    }
}

impl Field for i64 {
    fn encode(&self, _: &mut Encoder<'_>) -> Value {
        Value::Int((*self).into())
    }

    fn decode(value: &Value, _: &mut Decoder) -> Result<Self, CodecError> {
        int(value)
    }
}

/// The precision and scale of a Decimal.
impl Field for (i64, i64) {
    const NEWER: bool = true;

    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        vec![self.0, self.1].encode(encoder)
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        match Vec::decode(value, decoder)?[..] {
            [precision, scale] => Ok((precision, scale)),
            _ => Err(CodecError::new("expected a precision and a scale")),
        }
    }
}

impl<T: Field> Field for Option<T> {
    fn absent() -> Option<Self> {
        T::NEWER.then_some(None)
    }

    fn omitted(&self) -> bool {
        T::NEWER && self.is_none()
    }

    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        self.as_ref()
            .map_or(Value::Null, |inner| inner.encode(encoder))
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        match value {
            Value::Null if !T::NEWER => Ok(None),
            _ => T::decode(value, decoder).map(Some),
        }
    }

    fn walk(&self) -> FieldValue {
        self.as_ref().map_or(FieldValue::Leaf, Field::walk)
    }

    fn text(&self) -> Option<&str> {
        self.as_ref().and_then(Field::text)
    }

    fn map_nodes(&self, ast: &Ast, map: &mut dyn FnMut(NodeId) -> NodeId) -> Self {
        self.as_ref().map(|inner| inner.map_nodes(ast, map))
    }
}

impl<T: Field> Field for Vec<T> {
    fn absent() -> Option<Self> {
        T::NEWER.then(Self::new)
    }

    fn omitted(&self) -> bool {
        T::NEWER && self.is_empty()
    }

    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        Value::Array(self.iter().map(|item| item.encode(encoder)).collect())
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        as_array(value)?
            .iter()
            .map(|item| T::decode(item, decoder))
            .collect()
    }

    fn walk(&self) -> FieldValue {
        FieldValue::Tuple(self.iter().map(Field::walk).collect())
    }

    fn map_nodes(&self, ast: &Ast, map: &mut dyn FnMut(NodeId) -> NodeId) -> Self {
        self.iter().map(|item| item.map_nodes(ast, map)).collect()
    }
}

impl<T: Field> Field for [T; 2] {
    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        Value::Array(self.iter().map(|item| item.encode(encoder)).collect())
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        match as_array(value)? {
            [first, second] => Ok([T::decode(first, decoder)?, T::decode(second, decoder)?]),
            _ => Err(CodecError::new("expected a pair")),
        }
    }

    fn walk(&self) -> FieldValue {
        FieldValue::Tuple(self.iter().map(Field::walk).collect())
    }

    fn map_nodes(&self, ast: &Ast, map: &mut dyn FnMut(NodeId) -> NodeId) -> Self {
        let [first, second] = self;
        let first = first.map_nodes(ast, map);
        [first, second.map_nodes(ast, map)]
    }
}

impl Field for Span {
    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        if !encoder.spans {
            return Value::Null;
        }
        Value::Array(vec![
            self.path
                .as_deref()
                .map_or(Value::Null, |path| Value::Str(path.clone())),
            Value::Int(self.line.into()),
            Value::Int(self.column.into()),
            Value::Int(self.end_line.into()),
            Value::Int(self.end_column.into()),
            Value::Int(self.occurrence.into()),
        ])
    }

    fn decode(value: &Value, _: &mut Decoder) -> Result<Self, CodecError> {
        let [path, line, column, end_line, end_column, occurrence] = as_array(value)? else {
            return Err(CodecError::new("a span has six items"));
        };
        Ok(Self {
            path: match path {
                Value::Null => None,
                Value::Str(text) => Some(Arc::new(text.clone())),
                _ => return Err(CodecError::new("expected a string")),
            },
            line: int(line)?,
            column: int(column)?,
            end_line: int(end_line)?,
            end_column: int(end_column)?,
            occurrence: int(occurrence)?,
        })
    }
}

impl Field for LiteralValue {
    fn encode(&self, _: &mut Encoder<'_>) -> Value {
        match self {
            Self::None => Value::Null,
            Self::Bool(flag) => Value::Bool(*flag),
            Self::Int(number) => Value::Int(number.clone()),
            Self::Float(number) => Value::Float(*number),
            Self::Decimal(number) => {
                let mut pairs = vec![(key("decimal"), text(&number.format_f()))];
                if let Some(quotient) = number.quotient() {
                    pairs.extend([
                        (key("dividend"), text(&quotient.dividend.format_f())),
                        (key("divisor"), text(&quotient.divisor.format_f())),
                    ]);
                }
                if let Some(value) = number.own_binary64() {
                    pairs.push((key("binary64"), Value::Float(value)));
                }
                Value::Object(pairs)
            }
            Self::Str(value) => text(value),
            Self::Date(date) => Value::Object(vec![(key("date"), text(&date.isoformat()))]),
            Self::DateTime(moment) => {
                Value::Object(vec![(key("datetime"), text(&moment.isoformat()))])
            }
        }
    }

    fn decode(value: &Value, _: &mut Decoder) -> Result<Self, CodecError> {
        Ok(match value {
            Value::Null => Self::None,
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Int(number) => Self::Int(number.clone()),
            Value::Float(number) => Self::Float(*number),
            Value::Str(_) => Self::Str(as_text(value)?.into()),
            Value::Object(pairs) => match pairs.as_slice() {
                [(Key::Str(tag), iso)] if tag.as_str() == Some("date") => Self::Date(
                    Date::from_isoformat(as_text(iso)?)
                        .ok_or_else(|| CodecError::new("bad date"))?,
                ),
                [(Key::Str(tag), iso)] if tag.as_str() == Some("datetime") => Self::DateTime(
                    DateTime::from_isoformat(as_text(iso)?)
                        .ok_or_else(|| CodecError::new("bad datetime"))?,
                ),
                [(Key::Str(tag), digits), read @ ..] if tag.as_str() == Some("decimal") => {
                    let decimal = |digits: &Value| {
                        let digits = as_text(digits)?;
                        PyDecimal::from_literal(digits)
                            .filter(|number| number.format_f() == digits)
                            .ok_or_else(|| CodecError::new("bad decimal"))
                    };
                    let digits = decimal(digits)?;
                    Self::Decimal(match read {
                        [] => digits.into(),
                        [(Key::Str(tag), Value::Float(value))]
                            if tag.as_str() == Some("binary64") =>
                        {
                            DecimalLiteral::read_as(digits, *value)
                        }
                        [
                            (Key::Str(dividend), dividend_digits),
                            (Key::Str(divisor), divisor_digits),
                            (Key::Str(binary64), Value::Float(value)),
                        ] if [dividend, divisor, binary64].map(|key| key.as_str())
                            == [Some("dividend"), Some("divisor"), Some("binary64")] =>
                        {
                            DecimalLiteral::rounded(
                                digits,
                                ConstantQuotient {
                                    dividend: decimal(dividend_digits)?,
                                    divisor: decimal(divisor_digits)?,
                                },
                                *value,
                            )
                        }
                        _ => return Err(CodecError::new("bad quotient")),
                    })
                }
                _ => {
                    return Err(CodecError::new(
                        "a literal object is one date, datetime or decimal",
                    ));
                }
            },
            Value::Array(_) => return Err(CodecError::new("a literal is never an array")),
        })
    }
}

impl Field for WindowFunctionIdentity {
    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        Value::Object(vec![
            (key("$"), text("WindowFunctionIdentity")),
            (key("namespace"), self.namespace.encode(encoder)),
            (key("name"), self.name.encode(encoder)),
            (key("role"), self.role.encode(encoder)),
        ])
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        let mut reader = ObjectReader::new(value)?;
        if as_text(reader.take("$")?)? != "WindowFunctionIdentity" {
            return Err(CodecError::new("expected a WindowFunctionIdentity"));
        }
        let identity = Self {
            namespace: reader.field("namespace", decoder)?,
            name: reader.field("name", decoder)?,
            role: reader.field("role", decoder)?,
        };
        reader.finish()?;
        identity
            .check()
            .map_err(|error| CodecError::new(error.to_string()))?;
        Ok(identity)
    }
}

impl Field for InlinedArgument {
    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        Value::Object(vec![
            (key("$"), text("InlinedArgument")),
            (key("call"), self.call.encode(encoder)),
            (key("function"), self.function.encode(encoder)),
            (key("position"), self.position.encode(encoder)),
            (key("parameter"), self.parameter.encode(encoder)),
            (key("type_name"), self.type_name.encode(encoder)),
            (key("nullable"), self.nullable.encode(encoder)),
        ])
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        let mut reader = ObjectReader::new(value)?;
        if as_text(reader.take("$")?)? != "InlinedArgument" {
            return Err(CodecError::new("expected an InlinedArgument"));
        }
        let argument = Self {
            call: reader.field("call", decoder)?,
            function: reader.field("function", decoder)?,
            position: reader.field("position", decoder)?,
            parameter: reader.field("parameter", decoder)?,
            type_name: reader.field("type_name", decoder)?,
            nullable: reader.field("nullable", decoder)?,
        };
        reader.finish()?;
        Ok(argument)
    }
}

/// A node, or `{"$ref": id}` when the encoder has written it already.
fn encode_node(encoder: &mut Encoder<'_>, raw: NodeId) -> Value {
    if let Some(&id) = encoder.seen.get(&raw) {
        return Value::Object(vec![(key("$ref"), Value::Int(id.into()))]);
    }
    let next = u32::try_from(encoder.seen.len()).expect("an arena holds under 2**32 nodes");
    encoder.seen.insert(raw, next);
    let ast = encoder.ast;
    let mut out = vec![(key("$"), text(ast.kind(raw).name()))];
    ast.node(raw).encode_fields(encoder, &mut out);
    let inlined = ast.inlined_arguments_raw(raw);
    if encoder.spans && !inlined.is_empty() {
        out.push((
            key("$inlined"),
            Value::Array(inlined.iter().map(|item| item.encode(encoder)).collect()),
        ));
    }
    Value::Object(out)
}

impl<T: AstNode> Field for Id<T> {
    const NEWER: bool = matches!(
        T::KIND,
        NodeKind::CallKeys | NodeKind::ModelDef | NodeKind::GroupingSets
    );

    fn encode(&self, encoder: &mut Encoder<'_>) -> Value {
        encode_node(encoder, self.raw())
    }

    fn decode(value: &Value, decoder: &mut Decoder) -> Result<Self, CodecError> {
        let kind = decoder.kind_of(value)?;
        if kind != T::KIND {
            return Err(CodecError::new(format!(
                "expected a {}, found a {}",
                T::KIND.name(),
                kind.name()
            )));
        }
        // 191f0eed documents, which other crates' fixtures hold, write `Script.header` (Pietto
        // 13eda9c7 removed it); they are read while it is null.
        if T::KIND == NodeKind::Script
            && let Value::Object(pairs) = value
            && let Some(at) = pairs.iter().position(
                |(name, _)| matches!(name, Key::Str(name) if name.as_str() == Some("header")),
            )
        {
            if pairs[at].1 != Value::Null {
                return Err(
                    CodecError::new("a Script's header is read only when null").at("Script")
                );
            }
            let mut pairs = pairs.clone();
            pairs.remove(at);
            return Self::decode(&Value::Object(pairs), decoder);
        }
        let mut reader = ObjectReader::new(value)?;
        if reader.next_is("$ref") {
            let raw = decoder.resolve(reader.take("$ref")?)?;
            return Ok(Self::new(raw));
        }
        reader.take("$")?;
        let id = decoder.ids.len();
        decoder.ids.push(None);
        let node =
            T::decode_fields(&mut reader, decoder).map_err(|error| error.at(T::KIND.name()))?;
        let inlined = if T::KIND.is_expression() && reader.next_is("$inlined") {
            let arguments: Vec<InlinedArgument> = reader.field("$inlined", decoder)?;
            if arguments.is_empty() {
                return Err(CodecError::new(
                    "\"$inlined\" is written only when not empty",
                ));
            }
            arguments
        } else {
            Vec::new()
        };
        reader.finish().map_err(|error| error.at(T::KIND.name()))?;
        let node = node.wrap();
        check(&node, &decoder.ast)
            .map_err(|error| CodecError::new(error.to_string()).at(T::KIND.name()))?;
        let raw = decoder.ast.push_node(node);
        if !inlined.is_empty() {
            decoder.ast.set_inlined_arguments(raw, inlined);
        }
        decoder.ids[id] = Some(raw);
        Ok(Self::new(raw))
    }

    fn walk(&self) -> FieldValue {
        FieldValue::Node(self.raw())
    }

    fn map_nodes(&self, ast: &Ast, map: &mut dyn FnMut(NodeId) -> NodeId) -> Self {
        let raw = map(self.raw());
        ast.cast::<T>(raw).unwrap_or_else(|| {
            panic!(
                "a {} field holds a {}",
                T::KIND.name(),
                ast.kind(raw).name()
            )
        })
    }
}
