//! `pietto/ast_nodes.py`: ANTLR-independent abstract syntax tree nodes for
//! Pietto source.
//!
//! Every dataclass of `ast_nodes.py` except [`Span`] is a node kept in one
//! [`Ast`] arena and named by a typed [`Id`]: the arena index is the node's
//! identity (Python's `id()`/`is`, blueprint 3.6), so sharing one node at two
//! places is two copies of one id. A field whose Python type is a union of
//! node classes is a `Copy` enum of ids ([`Expr`], [`NameOrDotted`], ...),
//! so `type(x) is C` is a `match` that needs no arena.
//!
//! Python's `==` on these frozen dataclasses compares field values; the Rust
//! structs derive no `PartialEq`, so an id comparison is never mistaken for
//! it. [`Span`] and the value dataclasses of `_window_identity` and
//! `_inline_argument` are plain values.
//!
//! The `_inlined_arguments` slot of an expression lives beside the arena
//! ([`Ast::inlined_arguments`]); the `_nodes_below` cache of a script is a
//! reader's cache and is not kept here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use pyvalue::PyInt;
use pyvalue::decimal::PyDecimal;

use crate::inline_argument::InlinedArgument;
use crate::window_identity::WindowFunctionIdentity;

/// The exception a dataclass `__post_init__` raises, with Python's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AstError {
    /// `TypeError` or `ValueError`.
    pub kind: AstErrorKind,
    /// The exception message.
    pub message: &'static str,
}

/// The Python exception class of an [`AstError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AstErrorKind {
    /// `TypeError`.
    TypeError,
    /// `ValueError`.
    ValueError,
}

impl AstError {
    pub(crate) const fn type_error(message: &'static str) -> Self {
        Self {
            kind: AstErrorKind::TypeError,
            message,
        }
    }

    pub(crate) const fn value(message: &'static str) -> Self {
        Self {
            kind: AstErrorKind::ValueError,
            message,
        }
    }
}

impl fmt::Display for AstError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            AstErrorKind::TypeError => "TypeError",
            AstErrorKind::ValueError => "ValueError",
        };
        write!(f, "{kind}: {}", self.message)
    }
}

impl std::error::Error for AstError {}

/// A closed `StrEnum`: each variant has its Python value.
macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident { $( $variant:ident = $value:literal ),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $(
                #[doc = concat!("`", $value, "`")]
                $variant,
            )*
        }

        impl $name {
            /// Every member in definition order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The member's value (`member.value`, also its `str`).
            #[must_use]
            pub const fn value(self) -> &'static str {
                match self {
                    $(Self::$variant => $value,)*
                }
            }

            /// The member with this value (`Enum(value)`), if any.
            #[must_use]
            pub fn from_value(value: &str) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }

        impl $crate::codec::Field for $name {
            fn encode(&self, _: &mut $crate::codec::Encoder<'_>) -> pyvalue::json::Value {
                $crate::codec::text(self.value())
            }

            fn decode(
                value: &pyvalue::json::Value,
                _: &mut $crate::codec::Decoder,
            ) -> Result<Self, $crate::codec::CodecError> {
                let text = $crate::codec::as_text(value)?;
                Self::from_value(text).ok_or_else(|| {
                    $crate::codec::CodecError::new(format!(
                        "{text:?} is not a {}",
                        stringify!($name)
                    ))
                })
            }
        }
    };
}
pub(crate) use str_enum;

/// A 1-based, half-open source range: `[line:column, end_line:end_column)`.
///
/// `occurrence` tells apart the copies of one source range that the AST
/// holds more than once: the inner operand `b` of a comparison chain such as
/// `a < b < c`, built again for its second comparison, and, inlining a `def`
/// call, the body at each call and an argument the body uses again. Text
/// read once keeps 0, and locations shown to users are only the range.
/// The order (field by field) only keys sets of spans, such as a parsed
/// input's `imported_nodes`, which Python keeps in a `frozenset`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    /// The source path as the parser was given it (`source_path`).
    pub path: Option<Arc<pyvalue::PyStr>>,
    /// First line, 1-based.
    pub line: u32,
    /// First column, 1-based.
    pub column: u32,
    /// End line.
    pub end_line: u32,
    /// Exclusive end column.
    pub end_column: u32,
    /// Which copy of the range this is; 0 for text read once.
    pub occurrence: u32,
}

/// A node's identity: its index in its [`Ast`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u32);

impl NodeId {
    /// The arena index.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// This identity in the arena another was appended to with
    /// [`Ast::append`], which returned `offset`.
    ///
    /// # Panics
    /// When the sum is over `u32::MAX`.
    #[must_use]
    pub const fn rebased(self, offset: u32) -> Self {
        Self(
            self.0
                .checked_add(offset)
                .expect("an AST arena holds under 2**32 nodes"),
        )
    }
}

/// A [`NodeId`] known to name a `T`.
pub struct Id<T> {
    raw: NodeId,
    kind: PhantomData<fn() -> T>,
}

impl<T> Id<T> {
    pub(crate) const fn new(raw: NodeId) -> Self {
        Self {
            raw,
            kind: PhantomData,
        }
    }

    /// The untyped identity.
    #[must_use]
    pub const fn raw(self) -> NodeId {
        self.raw
    }

    /// As [`NodeId::rebased`].
    #[must_use]
    pub const fn rebased(self, offset: u32) -> Self {
        Self::new(self.raw.rebased(offset))
    }
}

impl<T> Clone for Id<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Id<T> {}
impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}
impl<T> Eq for Id<T> {}
impl<T> std::hash::Hash for Id<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}
impl<T> PartialOrd for Id<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for Id<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.raw.cmp(&other.raw)
    }
}
impl<T: AstNode> fmt::Debug for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", T::KIND.name(), self.raw.0)
    }
}

/// A node class of `ast_nodes.py`.
pub trait AstNode: Sized + crate::codec::NodeFields {
    /// The class.
    const KIND: NodeKind;
    /// Wrap into the arena's node enum.
    fn wrap(self) -> Node;
    /// The `T` inside `node`, if it is one.
    fn of(node: &Node) -> Option<&Self>;
    /// The `span` field; `None` for the two classes that are not a `Node`.
    fn span(&self) -> Option<&Span>;
}

/// What a dataclass walker (`fields()` plus `getattr`) sees in one field:
/// a node, a tuple of further values, or anything it skips (`None`, a
/// `str`, an enum member, a [`Span`], a `_window_identity` value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    /// A value no walker descends into.
    Leaf,
    /// A node.
    Node(NodeId),
    /// A tuple, in order.
    Tuple(Vec<FieldValue>),
}

macro_rules! nodes {
    (
        spanned { $( $(#[$m:meta])* $name:ident { $( $(#[$fm:meta])* $field:ident : $ty:ty ),* $(,)? } )* }
        plain { $( $(#[$pm:meta])* $pname:ident { $( $(#[$pfm:meta])* $pfield:ident : $pty:ty ),* $(,)? } )* }
    ) => {
        $( nodes!(@struct [$(#[$m])*] $name [span] { $( [$(#[$fm])*] $field : $ty ),* }); )*
        $( nodes!(@struct [$(#[$pm])*] $pname [] { $( [$(#[$pfm])*] $pfield : $pty ),* }); )*

        /// Any node, as the arena keeps it.
        #[derive(Clone, Debug)]
        pub enum Node {
            $( #[doc = concat!("A [`", stringify!($name), "`].")] $name($name), )*
            $( #[doc = concat!("A [`", stringify!($pname), "`].")] $pname($pname), )*
        }

        /// A node class (`type(node)`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum NodeKind {
            $( #[doc = concat!("`", stringify!($name), "`")] $name, )*
            $( #[doc = concat!("`", stringify!($pname), "`")] $pname, )*
        }

        impl NodeKind {
            /// Every class in `ast_nodes.py` order, the two plain ones last.
            pub const ALL: &'static [Self] = &[$(Self::$name,)* $(Self::$pname,)*];

            /// The class name (`__name__`).
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $( Self::$name => stringify!($name), )*
                    $( Self::$pname => stringify!($pname), )*
                }
            }

            /// The class with this name, if any.
            #[must_use]
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $( stringify!($name) => Some(Self::$name), )*
                    $( stringify!($pname) => Some(Self::$pname), )*
                    _ => None,
                }
            }

            /// Read a node of this class.
            pub(crate) fn decode(
                self,
                value: &pyvalue::json::Value,
                decoder: &mut $crate::codec::Decoder,
            ) -> Result<NodeId, $crate::codec::CodecError> {
                use $crate::codec::Field;
                match self {
                    $( Self::$name => Id::<$name>::decode(value, decoder).map(Id::raw), )*
                    $( Self::$pname => Id::<$pname>::decode(value, decoder).map(Id::raw), )*
                }
            }
        }

        impl Node {
            /// The node's class.
            #[must_use]
            pub const fn kind(&self) -> NodeKind {
                match self {
                    $( Self::$name(_) => NodeKind::$name, )*
                    $( Self::$pname(_) => NodeKind::$pname, )*
                }
            }

            /// The `span` field; `None` for `WindowFrameBound` and
            /// `AuthoredWindowFrame`, which are not a `Node`.
            #[must_use]
            pub fn span(&self) -> Option<&Span> {
                match self {
                    $( Self::$name(node) => Some(&node.span), )*
                    $( Self::$pname(_) => None, )*
                }
            }

            /// The `span` field to change; `None` as for [`span`](Self::span).
            pub fn span_mut(&mut self) -> Option<&mut Span> {
                match self {
                    $( Self::$name(node) => Some(&mut node.span), )*
                    $( Self::$pname(_) => None, )*
                }
            }

            /// `getattr(node, name, None)` when that is a `str`.
            #[must_use]
            pub fn text_field(&self, name: &str) -> Option<&str> {
                use $crate::codec::NodeFields;
                match self {
                    $( Self::$name(node) => node.text_field(name), )*
                    $( Self::$pname(node) => node.text_field(name), )*
                }
            }

            /// `(field name, value)` for every dataclass field, in order.
            #[must_use]
            pub fn fields(&self) -> Vec<(&'static str, FieldValue)> {
                use $crate::codec::NodeFields;
                let mut out = Vec::new();
                match self {
                    $( Self::$name(node) => node.walk_fields(&mut out), )*
                    $( Self::$pname(node) => node.walk_fields(&mut out), )*
                }
                out
            }

            /// A copy with every node a field holds replaced by `map(field
            /// name, node)`, in [`fields`](Self::fields) order.
            #[must_use]
            pub fn map_fields(
                &self,
                ast: &Ast,
                map: &mut dyn FnMut(&'static str, NodeId) -> NodeId,
            ) -> Self {
                use $crate::codec::NodeFields;
                match self {
                    $( Self::$name(node) => Self::$name(node.map_fields(ast, map)), )*
                    $( Self::$pname(node) => Self::$pname(node.map_fields(ast, map)), )*
                }
            }

            pub(crate) fn encode_fields(
                &self,
                encoder: &mut $crate::codec::Encoder<'_>,
                out: &mut Vec<(pyvalue::json::Key, pyvalue::json::Value)>,
            ) {
                use $crate::codec::NodeFields;
                match self {
                    $( Self::$name(node) => node.encode_fields(encoder, out), )*
                    $( Self::$pname(node) => node.encode_fields(encoder, out), )*
                }
            }
        }
    };

    (@struct [$(#[$m:meta])*] $name:ident [$($span:ident)?] { $( [$(#[$fm:meta])*] $field:ident : $ty:ty ),* }) => {
        $(#[$m])*
        #[derive(Clone, Debug)]
        pub struct $name {
            $(
                /// The node's source range (`Node.span`).
                pub $span: Span,
            )?
            $( $(#[$fm])* pub $field: $ty, )*
        }

        impl AstNode for $name {
            const KIND: NodeKind = NodeKind::$name;

            fn wrap(self) -> Node {
                Node::$name(self)
            }

            fn of(node: &Node) -> Option<&Self> {
                match node {
                    Node::$name(inner) => Some(inner),
                    _ => None,
                }
            }

            fn span(&self) -> Option<&Span> {
                let spans: &[&Span] = &[$(&self.$span)?];
                spans.first().copied()
            }
        }

        impl $crate::codec::NodeFields for $name {
            fn encode_fields(
                &self,
                encoder: &mut $crate::codec::Encoder<'_>,
                out: &mut Vec<(pyvalue::json::Key, pyvalue::json::Value)>,
            ) {
                use $crate::codec::Field;
                $( out.push(($crate::codec::key("span"), self.$span.encode(encoder))); )?
                $( out.push((
                    $crate::codec::key($crate::codec::field_name(stringify!($field))),
                    self.$field.encode(encoder),
                )); )*
            }

            fn decode_fields(
                reader: &mut $crate::codec::ObjectReader<'_>,
                decoder: &mut $crate::codec::Decoder,
            ) -> Result<Self, $crate::codec::CodecError> {
                Ok(Self {
                    $( $span: reader.field("span", decoder)?, )?
                    $( $field: reader.field($crate::codec::field_name(stringify!($field)), decoder)?, )*
                })
            }

            #[allow(unused_variables, unused_imports)] // a node without fields
            fn text_field(&self, name: &str) -> Option<&str> {
                use $crate::codec::Field;
                $( if $crate::codec::field_name(stringify!($field)) == name {
                    return self.$field.text();
                } )*
                None
            }

            fn walk_fields(&self, out: &mut Vec<(&'static str, FieldValue)>) {
                use $crate::codec::Field;
                $( out.push(("span", self.$span.walk())); )?
                $( out.push(($crate::codec::field_name(stringify!($field)), self.$field.walk())); )*
            }

            #[allow(unused_variables, unused_imports)] // a node without fields
            fn map_fields(
                &self,
                ast: &Ast,
                map: &mut dyn FnMut(&'static str, NodeId) -> NodeId,
            ) -> Self {
                use $crate::codec::Field;
                Self {
                    $( $span: self.$span.clone(), )?
                    $( $field: self.$field.map_nodes(ast, &mut |raw| {
                        map($crate::codec::field_name(stringify!($field)), raw)
                    }), )*
                }
            }
        }
    };
}

/// A field whose Python type is a union of node classes.
macro_rules! category {
    ($(#[$m:meta])* $name:ident { $( $variant:ident ),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name {
            $( #[doc = concat!("A [`", stringify!($variant), "`].")] $variant(Id<$variant>), )*
        }

        impl $name {
            /// The node's identity.
            #[must_use]
            pub const fn raw(self) -> NodeId {
                match self {
                    $( Self::$variant(id) => id.raw(), )*
                }
            }

            /// The node's class.
            #[must_use]
            pub const fn kind(self) -> NodeKind {
                match self {
                    $( Self::$variant(_) => NodeKind::$variant, )*
                }
            }

            /// Whether this union admits `kind`.
            #[must_use]
            pub const fn admits(kind: NodeKind) -> bool {
                matches!(kind, $( NodeKind::$variant )|*)
            }

            /// The member of this union that `raw` in `ast` is, if any.
            #[must_use]
            pub fn of(ast: &Ast, raw: NodeId) -> Option<Self> {
                match ast.kind(raw) {
                    $( NodeKind::$variant => Some(Self::$variant(Id::new(raw))), )*
                    _ => None,
                }
            }
        }

        $(
            impl From<Id<$variant>> for $name {
                fn from(id: Id<$variant>) -> Self {
                    Self::$variant(id)
                }
            }
        )*

        impl $crate::codec::Field for $name {
            fn encode(&self, encoder: &mut $crate::codec::Encoder<'_>) -> pyvalue::json::Value {
                match self {
                    $( Self::$variant(id) => id.encode(encoder), )*
                }
            }

            fn decode(
                value: &pyvalue::json::Value,
                decoder: &mut $crate::codec::Decoder,
            ) -> Result<Self, $crate::codec::CodecError> {
                match decoder.kind_of(value)? {
                    $( NodeKind::$variant => Ok(Self::$variant(Id::decode(value, decoder)?)), )*
                    other => Err($crate::codec::CodecError::new(format!(
                        "a {} is not a {}",
                        other.name(),
                        stringify!($name)
                    ))),
                }
            }

            fn walk(&self) -> $crate::ast_nodes::FieldValue {
                $crate::ast_nodes::FieldValue::Node(self.raw())
            }

            fn map_nodes(&self, ast: &Ast, map: &mut dyn FnMut(NodeId) -> NodeId) -> Self {
                let raw = map(self.raw());
                Self::of(ast, raw).unwrap_or_else(|| {
                    panic!("a {} field holds a {}", stringify!($name), ast.kind(raw).name())
                })
            }
        }
    };
}

pub(crate) use category;

/// The value of a [`LiteralExpr`]: `str | int | float | bool | date | None`
/// (`date` includes `datetime`), and the digits of a number written with a dot.
/// Parsed source writes `str`, `int`, `Decimal`, `bool` and `None`; a read of a
/// constant and a bound value hold the others.
#[derive(Clone, Debug)]
pub enum LiteralValue {
    /// `None`.
    None,
    /// `bool`.
    Bool(bool),
    /// `int`.
    Int(PyInt),
    /// `float`.
    Float(f64),
    /// A number written with a dot, its digits and scale as written: `0.10` is (10, 2).
    /// Its type is `Float`, and its value [`LiteralValue::binary64`].
    Decimal(PyDecimal),
    /// `str`, which every read of one constant and every copy of a `def` body share.
    Str(Arc<str>),
    /// `datetime.date`.
    Date(Date),
    /// `datetime.datetime` (naive).
    DateTime(DateTime),
}

impl LiteralValue {
    /// The value of a literal of type `Float`: for written digits, the nearest binary64,
    /// ties to even.
    #[must_use]
    pub fn binary64(&self) -> Option<f64> {
        match self {
            Self::Float(value) => Some(*value),
            Self::Decimal(value) => Some(value.to_f64()),
            _ => None,
        }
    }
}

/// A `datetime.date`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Date {
    /// 1..=9999.
    pub year: u16,
    /// 1..=12.
    pub month: u8,
    /// 1..=the month's length.
    pub day: u8,
}

/// A naive `datetime.datetime`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateTime {
    /// The date part.
    pub date: Date,
    /// 0..=23.
    pub hour: u8,
    /// 0..=59.
    pub minute: u8,
    /// 0..=59.
    pub second: u8,
    /// 0..=999999.
    pub microsecond: u32,
}

impl Date {
    /// A valid date, or `None`.
    #[must_use]
    pub const fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let length = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        if year == 0 || year > 9999 || day == 0 || day > length {
            return None;
        }
        Some(Self { year, month, day })
    }

    /// `date.isoformat()`.
    #[must_use]
    pub fn isoformat(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// The inverse of [`Date::isoformat`]; nothing else is accepted.
    #[must_use]
    pub fn from_isoformat(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        Self::new(
            digits(&text[0..4])?.try_into().ok()?,
            digits(&text[5..7])?.try_into().ok()?,
            digits(&text[8..10])?.try_into().ok()?,
        )
    }
}

impl DateTime {
    /// `datetime.isoformat()`: microseconds only when not zero.
    #[must_use]
    pub fn isoformat(&self) -> String {
        let base = format!(
            "{}T{:02}:{:02}:{:02}",
            self.date.isoformat(),
            self.hour,
            self.minute,
            self.second
        );
        if self.microsecond == 0 {
            base
        } else {
            format!("{base}.{:06}", self.microsecond)
        }
    }

    /// The inverse of [`DateTime::isoformat`]; nothing else is accepted.
    #[must_use]
    pub fn from_isoformat(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if !(bytes.len() == 19 || bytes.len() == 26)
            || bytes[10] != b'T'
            || bytes[13] != b':'
            || bytes[16] != b':'
        {
            return None;
        }
        let microsecond = if bytes.len() == 26 {
            if bytes[19] != b'.' {
                return None;
            }
            match digits(&text[20..26])? {
                0 => return None, // isoformat() leaves a zero fraction out
                value => value,
            }
        } else {
            0
        };
        let value = Self {
            date: Date::from_isoformat(&text[0..10])?,
            hour: digits(&text[11..13])?.try_into().ok()?,
            minute: digits(&text[14..16])?.try_into().ok()?,
            second: digits(&text[17..19])?.try_into().ok()?,
            microsecond,
        };
        (value.hour < 24 && value.minute < 60 && value.second < 60).then_some(value)
    }
}

fn digits(text: &str) -> Option<u32> {
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

str_enum! {
    /// Closed frame units shared by authored AST and semantic stages.
    WindowFrameUnit { Rows = "rows", Range = "range", Groups = "groups" }
}

str_enum! {
    /// Closed structural frame-bound variants without legality semantics.
    WindowFrameBoundKind {
        UnboundedPreceding = "unbounded_preceding",
        OffsetPreceding = "offset_preceding",
        CurrentRow = "current_row",
        OffsetFollowing = "offset_following",
        UnboundedFollowing = "unbounded_following",
    }
}

str_enum! {
    /// Omitted or explicit source exclusion without collapsing authorship.
    AuthoredWindowFrameExclusion {
        Omitted = "omitted",
        NoOthers = "no_others",
        CurrentRow = "current_row",
        Group = "group",
        Ties = "ties",
    }
}

str_enum! {
    /// Closed authored frame-clause forms.
    AuthoredWindowFrameKind { Omitted = "omitted", Shorthand = "shorthand", Between = "between" }
}

str_enum! {
    /// Closed authored inline, direct-name, and extended-name use forms.
    WindowUseKind {
        Inline = "inline",
        NamedDirect = "named_direct",
        NamedExtended = "named_extended",
    }
}

str_enum! {
    /// Closed explicit NULL-treatment spellings on one function use.
    WindowNullTreatmentKind { Respect = "respect", Ignore = "ignore" }
}

str_enum! {
    /// Closed explicit nth-value traversal-direction spellings.
    WindowNthDirectionKind { First = "first", Last = "last" }
}

str_enum! {
    /// Nullability recorded for a parsed type expression.
    ///
    /// A modern bare type is `NotNull` and `T | None` is `Nullable`.
    /// `Implicit` comes only from the private 0.1.4 legacy reader and from
    /// the target of a `Float(value)` constructor call.
    Nullability { Implicit = "implicit", Nullable = "nullable", NotNull = "not_null" }
}

str_enum! {
    /// The closed declaration-kind vocabulary accepted by module items.
    ModuleDeclarationKind {
        Type = "type",
        Enum = "enum",
        Shape = "shape",
        Source = "source",
        Table = "table",
        Query = "query",
        Def = "def",
        Relationship = "relationship",
        Constant = "constant",
    }
}

str_enum! {
    /// Authored JOIN kinds; parsing does not imply semantic availability.
    AuthoredJoinKind {
        Inner = "inner",
        Left = "left",
        Cross = "cross",
        Right = "right",
        Full = "full",
        Semi = "semi",
        Anti = "anti",
    }
}

str_enum! {
    /// `SetOperationKind`.
    SetOperationKind { Union = "union", Intersect = "intersect", Except = "except" }
}

str_enum! {
    /// `SetOperationQuantifier`.
    SetOperationQuantifier { All = "all", Distinct = "distinct" }
}

nodes! {
    spanned {
        /// A scalar literal expression.
        ///
        /// Only a read of a `Date` or `Timestamp` constant holds a `date` or a
        /// `datetime`; parsed source writes those values as Text literals.
        LiteralExpr {
            /// `value`.
            value: LiteralValue,
        }
        /// A reference to one identifier.
        NameExpr {
            /// `name`.
            name: String,
        }
        /// A qualified identifier reference such as `user.email`.
        DottedNameExpr {
            /// `parts`.
            parts: Vec<String>,
        }
        /// A call whose callee is a name or dotted name.
        CallExpr {
            /// `callee`.
            callee: NameOrDotted,
            /// `arguments`.
            arguments: Vec<Expr>,
            /// `aggregate_order_by` (default `()`).
            aggregate_order_by: Vec<Id<OrderItem>>,
        }
        /// Contextual SELECT-only read of an authored relation name.
        CollectRelationExpr {
            /// `relation_name`.
            relation_name: String,
        }
        /// A prefix arithmetic expression.
        UnaryExpr {
            /// `operator`.
            operator: String,
            /// `operand`.
            operand: Expr,
        }
        /// A source-ordered conditional expression.
        ConditionalExpr {
            /// `when_true`.
            when_true: Expr,
            /// `condition`.
            condition: Expr,
            /// `when_false`.
            when_false: Expr,
        }
        /// One fixed authored scalar membership predicate.
        MembershipExpr {
            /// `value`.
            value: Expr,
            /// `options`.
            options: Vec<Expr>,
            /// `negated`.
            negated: bool,
        }
        /// An `in`/`not in` test against a named relation, not a literal list.
        RelationMembershipExpr {
            /// `value`.
            value: Expr,
            /// `relation_name`.
            relation_name: String,
            /// `negated`.
            negated: bool,
        }
        /// An `exists` test against a named relation.
        RelationExistsExpr {
            /// `relation_name`.
            relation_name: String,
        }
        /// One correlated existence predicate with a parentheses-local row binder.
        AnyExpr {
            /// `predicate`.
            predicate: Expr,
            /// `binding_name`.
            binding_name: String,
            /// `binding_span`.
            binding_span: Span,
            /// `relation_name`.
            relation_name: String,
            /// `relation_span`.
            relation_span: Span,
        }
        /// `body for binding in source [if condition]`, the only argument of a call.
        ///
        /// `source` holds the dotted parts as written: a relation name, `group`
        /// or a row's collected field. A dotted source is also `source_read`,
        /// the read of that field, which is the generator's one row read.
        GeneratorExpr {
            /// `body`.
            body: Expr,
            /// `binding_name`.
            binding_name: String,
            /// `binding_span`.
            binding_span: Span,
            /// `source`.
            source: Vec<String>,
            /// `source_span`.
            source_span: Span,
            /// `condition`.
            condition: Option<Expr>,
            /// `source_read` (default `None`).
            source_read: Option<Id<DottedNameExpr>>,
        }
        /// A `scalar` read of one named column from a named relation.
        RelationScalarExpr {
            /// `relation_name`.
            relation_name: String,
            /// `column_name`.
            column_name: String,
        }
        /// A bare-name read of one header parameter of the enclosing entry query.
        ///
        /// `ordinal` is the header position of the first parameter with `name`;
        /// `type_name` and `nullability` repeat that declaration's authored
        /// type, so a reader types the read without a scope lookup.
        ParameterRefExpr {
            /// `name`.
            name: String,
            /// `ordinal`.
            ordinal: u32,
            /// `type_name`.
            type_name: String,
            /// `nullability`.
            nullability: Nullability,
        }
        /// A qualified read `capture.field` of one captured outer row input.
        ///
        /// Built only inside a let body whose capture lines name `capture`;
        /// `ordinal` is the position of the first such capture line.
        CapturedFieldExpr {
            /// `capture`.
            capture: String,
            /// `field`.
            field: String,
            /// `ordinal`.
            ordinal: u32,
        }
        /// An explicit source-level conversion to a parsed type expression.
        CastExpr {
            /// `value`.
            value: Expr,
            /// `target`.
            target: Id<TypeExpr>,
        }
        /// A binary arithmetic or Boolean expression.
        BinaryExpr {
            /// `left`.
            left: Expr,
            /// `operator`.
            operator: String,
            /// `right`.
            right: Expr,
        }
        /// A comparison between two expressions.
        ComparisonExpr {
            /// `left`.
            left: Expr,
            /// `operator`.
            operator: String,
            /// `right`.
            right: Expr,
        }
        /// An inclusive `between` comparison.
        BetweenExpr {
            /// `value`.
            value: Expr,
            /// `lower`.
            lower: Expr,
            /// `upper`.
            upper: Expr,
        }
        /// An `is null` or `is not null` predicate.
        IsNullExpr {
            /// `value`.
            value: Expr,
            /// `negated`.
            negated: bool,
        }
        /// One explicit source-located NULL-treatment modifier.
        AuthoredWindowNullTreatment {
            /// `kind`.
            kind: WindowNullTreatmentKind,
        }
        /// One explicit source-located nth-value traversal modifier.
        AuthoredWindowNthDirection {
            /// `kind`.
            kind: WindowNthDirectionKind,
        }
        /// One exact source occurrence of a query-local named-window lookup.
        NamedWindowReference {
            /// `name`.
            name: String,
        }
        /// A positional or named argument in a type expression.
        TypeArgument {
            /// `name`.
            name: Option<String>,
            /// `value`.
            value: Expr,
        }
        /// A parsed type reference with arguments and its nullability.
        TypeExpr {
            /// `name`.
            name: String,
            /// `arguments`.
            arguments: Vec<Id<TypeArgument>>,
            /// `nullability`.
            nullability: Nullability,
        }
        /// A named parameter with its declared type.
        Parameter {
            /// `name`.
            name: String,
            /// `type`.
            r#type: Id<TypeExpr>,
        }
        /// A parsed value guarantee attached to a type or field.
        EnsureClause {
            /// `expression`.
            expression: Expr,
        }
        /// A parse-only bare annotation attached to a declaration.
        Annotation {
            /// `name`.
            name: String,
        }
        /// A named type definition and its parsed guarantees.
        TypeDef {
            /// `name`.
            name: String,
            /// `base`.
            base: Id<TypeExpr>,
            /// `ensures`.
            ensures: Vec<Id<EnsureClause>>,
        }
        /// A named enumeration definition.
        EnumDef {
            /// `name`.
            name: String,
            /// `members`.
            members: Vec<String>,
        }
        /// A parse-only shape field with an optional derived value expression.
        FieldDef {
            /// `name`.
            name: String,
            /// `type_expr`.
            type_expr: Id<TypeExpr>,
            /// `derive_expression`.
            derive_expression: Option<Expr>,
            /// `annotations`.
            annotations: Vec<Id<Annotation>>,
            /// `ensure_clauses`.
            ensure_clauses: Vec<Id<EnsureClause>>,
        }
        /// A named, parse-only shape invariant containing one expression.
        CheckDef {
            /// `name`.
            name: String,
            /// `expression`.
            expression: Expr,
        }
        /// A named, parse-only uniqueness clause over ordered field names.
        UniqueDef {
            /// `name`.
            name: String,
            /// `field_names`.
            field_names: Vec<String>,
        }
        /// A named, parse-only index hint with an optional predicate.
        IndexDef {
            /// `name`.
            name: String,
            /// `field_names`.
            field_names: Vec<String>,
            /// `predicate`.
            predicate: Option<Expr>,
        }
        /// A parse-only shape definition containing source-ordered items.
        ShapeDef {
            /// `name`.
            name: String,
            /// `items`.
            items: Vec<ShapeItem>,
        }
        /// A parse-only constraint whose return type remains a syntax-level TypeExpr.
        ConstraintDef {
            /// `name`.
            name: String,
            /// `parameters`.
            parameters: Vec<Id<Parameter>>,
            /// `return_type`.
            return_type: Id<TypeExpr>,
            /// `body`.
            body: Expr,
        }
        /// A parse-only derive whose return type remains a syntax-level TypeExpr.
        DeriveDef {
            /// `name`.
            name: String,
            /// `parameters`.
            parameters: Vec<Id<Parameter>>,
            /// `return_type`.
            return_type: Id<TypeExpr>,
            /// `body`.
            body: Expr,
        }
        /// A pure inline function `def name(parameters) -> type: return body`.
        ///
        /// A bare parameter or return type is never None; `T | None` may be None.
        FunctionDef {
            /// `name`.
            name: String,
            /// `parameters`.
            parameters: Vec<Id<Parameter>>,
            /// `return_type`.
            return_type: Id<TypeExpr>,
            /// `body`.
            body: Expr,
        }
        /// A parse-only binding from a Pietto name to a connector expression.
        SourceDef {
            /// `name`.
            name: String,
            /// `shape_name`.
            shape_name: Option<String>,
            /// `connector`.
            connector: Expr,
        }
        /// One parse-only endpoint in a relationship metadata declaration.
        RelationshipEndpoint {
            /// `local_name`.
            local_name: String,
            /// `relation_name`.
            relation_name: String,
        }
        /// One optional authored relationship base-match expression.
        RelationshipMatchClause {
            /// `expression`.
            expression: Expr,
        }
        /// Retired source-bound relationship metadata kept for legacy reading.
        RelationshipMetadata {
            /// `name`.
            name: String,
            /// `endpoints`.
            endpoints: [Id<RelationshipEndpoint>; 2],
            /// `base_match` (default `None`).
            base_match: Option<Id<RelationshipMatchClause>>,
        }
        /// One ordered row role with an explicitly named declared shape.
        RelationshipParameter {
            /// `name`.
            name: String,
            /// `shape_name`.
            shape_name: String,
        }
        /// A reusable shape-typed row predicate, separate from source metadata.
        RelationshipTemplate {
            /// `name`.
            name: String,
            /// `parameters`.
            parameters: Vec<Id<RelationshipParameter>>,
            /// `body`.
            body: Expr,
        }
        /// One source-ordered declaration requested from an import target.
        ImportItem {
            /// `declaration_kind`.
            declaration_kind: ModuleDeclarationKind,
            /// `exported_name`.
            exported_name: String,
            /// `local_name`.
            local_name: Option<String>,
            /// `declaration_kind_span`.
            declaration_kind_span: Span,
            /// `exported_name_span`.
            exported_name_span: Span,
            /// `local_name_span`.
            local_name_span: Option<Span>,
        }
        /// One parser-only import block without resolution or binding facts.
        ImportStatement {
            /// `target`.
            target: String,
            /// `target_span`.
            target_span: Span,
            /// `items`.
            items: Vec<Id<ImportItem>>,
        }
        /// One source-ordered local declaration named by an export block.
        ExportItem {
            /// `declaration_kind`.
            declaration_kind: ModuleDeclarationKind,
            /// `local_name`.
            local_name: String,
            /// `declaration_kind_span`.
            declaration_kind_span: Span,
            /// `local_name_span`.
            local_name_span: Span,
        }
        /// One parser-only export block without visibility or binding facts.
        ExportStatement {
            /// `items`.
            items: Vec<Id<ExportItem>>,
        }
        /// A parse-only relation input reference.
        FromClause {
            /// `source_name`.
            source_name: String,
            /// `binding_name` (default `None`).
            binding_name: Option<String>,
        }
        /// One JOIN-local predicate, separate from VIA and relationship metadata.
        JoinOnClause {
            /// `expression`.
            expression: Expr,
        }
        /// One exact authored relationship traversal step.
        ///
        /// `via r` without `: source -> target` leaves both roles absent (None)
        /// for semantic inference; the roles are authored together or not at all.
        JoinTraversalStep {
            /// `relationship_name`.
            relationship_name: String,
            /// `source_endpoint_role`.
            source_endpoint_role: Option<String>,
            /// `target_endpoint_role`.
            target_endpoint_role: Option<String>,
        }
        /// One modern named-input JOIN or retired legacy JOIN kept for refusal.
        ///
        /// `source_binding_name` and `traversal_steps` belong to the retired
        /// `from`/`via` form. Modern parsed JOINs set `uses_named_input` and
        /// leave both absent; a hand-built clause may leave
        /// `target_binding_span` absent. `asof` marks a modern
        /// `asof <kind> join`: the latest joined row whose time test holds, at
        /// most one per earlier row.
        JoinClause {
            /// `kind`.
            kind: AuthoredJoinKind,
            /// `target_relation_name`.
            target_relation_name: String,
            /// `target_binding_name`.
            target_binding_name: String,
            /// `source_binding_name`.
            source_binding_name: Option<String>,
            /// `traversal_steps` (default `()`).
            traversal_steps: Vec<Id<JoinTraversalStep>>,
            /// `on_clause` (default `None`).
            on_clause: Option<Id<JoinOnClause>>,
            /// `target_binding_span` (default `None`).
            target_binding_span: Option<Span>,
            /// `uses_named_input` (default `False`).
            uses_named_input: bool,
            /// `asof` (default `False`).
            asof: bool,
        }
        /// An authored WHERE filter at an exact prefix of the authored JOINs.
        JoinFilterClause {
            /// `expression`.
            expression: Expr,
            /// `preceding_join_count`.
            preceding_join_count: u32,
        }
        /// One ordered query name; semantic resolution determines its role.
        QueryLetDeclaration {
            /// `name`.
            name: String,
            /// `expression`.
            expression: Expr,
            /// `name_span`.
            name_span: Span,
        }
        /// One parse-only relation-local let binding.
        LetBinding {
            /// `name`.
            name: String,
            /// `expression`.
            expression: Expr,
        }
        /// A parse-only relation let block with source-ordered bindings.
        LetClause {
            /// `bindings`.
            bindings: Vec<Id<LetBinding>>,
        }
        /// A parse-only relation row filter.
        WhereClause {
            /// `expression`.
            expression: Expr,
        }
        /// One source-ordered parse-only grouping key.
        GroupByItem {
            /// `key`.
            key: NameOrDotted,
        }
        /// A non-empty parse-only relation grouping block.
        GroupByClause {
            /// `items`.
            items: Vec<Id<GroupByItem>>,
        }
        /// An ordered relation projection with an optional local alias.
        SelectItem {
            /// `alias`.
            alias: Option<String>,
            /// `expression`.
            expression: Expr,
        }
        /// A parse-only relation result predicate.
        SatisfyingClause {
            /// `expression`.
            expression: Expr,
        }
        /// A parse-only post-window relation predicate.
        QualifyClause {
            /// `expression`.
            expression: Expr,
        }
        /// One source-ordered sorting expression and optional direction.
        OrderItem {
            /// `expression`.
            expression: Expr,
            /// `direction`.
            direction: Option<String>,
        }
        /// A source-located authored window-component bundle.
        WindowSpec {
            /// `partition_by`.
            partition_by: Vec<Expr>,
            /// `order_by`.
            order_by: Vec<Id<OrderItem>>,
            /// `frame` (default: a fresh omitted `AuthoredWindowFrame`).
            frame: Id<AuthoredWindowFrame>,
        }
        /// One query-local named-window declaration in exact source order.
        NamedWindowDeclaration {
            /// `name`.
            name: String,
            /// `base`.
            base: Option<Id<NamedWindowReference>>,
            /// `spec`.
            spec: Option<Id<WindowSpec>>,
        }
        /// A direct call paired with one authored inline or named window use.
        WindowExpr {
            /// `call`.
            call: Id<CallExpr>,
            /// `spec`.
            spec: Id<WindowSpec>,
            /// `identity`.
            identity: WindowFunctionIdentity,
            /// `use_kind` (default `INLINE`).
            use_kind: WindowUseKind,
            /// `base` (default `None`).
            base: Option<Id<NamedWindowReference>>,
            /// `nth_direction` (default `None`).
            nth_direction: Option<Id<AuthoredWindowNthDirection>>,
            /// `null_treatment` (default `None`).
            null_treatment: Option<Id<AuthoredWindowNullTreatment>>,
        }
        /// A non-empty relation sorting block.
        OrderByClause {
            /// `items`.
            items: Vec<Id<OrderItem>>,
        }
        /// A relation row-count clause whose operand awaits semantic validation.
        LimitClause {
            /// `expression`.
            expression: Expr,
        }
        /// The exact authored relational DISTINCT token occurrence.
        DistinctClause {}
        /// A parse-only table definition.
        TableDef {
            /// `name`.
            name: String,
            /// `from_clause`.
            from_clause: Id<FromClause>,
            /// `where_clause`.
            where_clause: Option<Id<WhereClause>>,
            /// `group_by_clause`.
            group_by_clause: Option<Id<GroupByClause>>,
            /// `select_items`.
            select_items: Vec<Id<SelectItem>>,
            /// `order_by_clause` (default `None`).
            order_by_clause: Option<Id<OrderByClause>>,
            /// `limit_clause` (default `None`).
            limit_clause: Option<Id<LimitClause>>,
            /// `satisfying_clause` (default `None`).
            satisfying_clause: Option<Id<SatisfyingClause>>,
            /// `qualify_clause` (default `None`).
            qualify_clause: Option<Id<QualifyClause>>,
            /// `let_clause` (default `None`).
            let_clause: Option<Id<LetClause>>,
            /// `named_windows` (default `()`).
            named_windows: Vec<Id<NamedWindowDeclaration>>,
            /// `join_clauses` (default `()`).
            join_clauses: Vec<Id<JoinClause>>,
            /// `distinct_clause` (default `None`).
            distinct_clause: Option<Id<DistinctClause>>,
            /// `naming_declarations` (default `()`).
            naming_declarations: Vec<Id<QueryLetDeclaration>>,
            /// `join_filters` (default `()`).
            join_filters: Vec<Id<JoinFilterClause>>,
        }
        /// A parse-only query definition.
        ///
        /// `parameters` holds an entry-query header; bare body names equal to
        /// one of them are built as `ParameterRefExpr`.
        QueryDef {
            /// `name`.
            name: String,
            /// `from_clause`.
            from_clause: Id<FromClause>,
            /// `where_clause`.
            where_clause: Option<Id<WhereClause>>,
            /// `group_by_clause`.
            group_by_clause: Option<Id<GroupByClause>>,
            /// `select_items`.
            select_items: Vec<Id<SelectItem>>,
            /// `order_by_clause` (default `None`).
            order_by_clause: Option<Id<OrderByClause>>,
            /// `limit_clause` (default `None`).
            limit_clause: Option<Id<LimitClause>>,
            /// `satisfying_clause` (default `None`).
            satisfying_clause: Option<Id<SatisfyingClause>>,
            /// `qualify_clause` (default `None`).
            qualify_clause: Option<Id<QualifyClause>>,
            /// `let_clause` (default `None`).
            let_clause: Option<Id<LetClause>>,
            /// `named_windows` (default `()`).
            named_windows: Vec<Id<NamedWindowDeclaration>>,
            /// `join_clauses` (default `()`).
            join_clauses: Vec<Id<JoinClause>>,
            /// `distinct_clause` (default `None`).
            distinct_clause: Option<Id<DistinctClause>>,
            /// `naming_declarations` (default `()`).
            naming_declarations: Vec<Id<QueryLetDeclaration>>,
            /// `join_filters` (default `()`).
            join_filters: Vec<Id<JoinFilterClause>>,
            /// `parameters` (default `()`).
            parameters: Vec<Id<QueryParameter>>,
        }
        /// A data rule `check NAME:`: each row of its body must make `ensure` true.
        ///
        /// `body` holds the clauses before `ensure`; its `select_items` may be empty.
        CheckRuleDef {
            /// `name`.
            name: String,
            /// `body`.
            body: Id<SelectBody>,
            /// `ensure`.
            ensure: Expr,
        }
        /// One authored named operand occurrence; no relation resolution.
        SetOperand {
            /// `relation_name`.
            relation_name: String,
        }
        /// Alternate complete relation body; omission never supplies a quantifier.
        SetOperationBody {
            /// `kind`.
            kind: SetOperationKind,
            /// `operator_span`.
            operator_span: Span,
            /// `quantifier`.
            quantifier: Option<SetOperationQuantifier>,
            /// `quantifier_span`.
            quantifier_span: Option<Span>,
            /// `operands`.
            operands: Vec<Id<SetOperand>>,
        }
        /// TABLE/QUERY declaration with a set body and no SELECT-only fields.
        SetRelationDef {
            /// `name`.
            name: String,
            /// `kind`.
            kind: ModuleDeclarationKind,
            /// `body`.
            body: Id<SetOperationBody>,
        }
        /// One entry-query header parameter and its declared type.
        QueryParameter {
            /// `name`.
            name: String,
            /// `type`.
            r#type: Id<TypeExpr>,
        }
        /// One `capture` line naming an outer input of a local relation.
        CaptureClause {
            /// `name`.
            name: String,
        }
        /// One typed column of a VALUES header.
        ValuesColumn {
            /// `name`.
            name: String,
            /// `type`.
            r#type: Id<TypeExpr>,
        }
        /// One source-ordered VALUES row written on its own line.
        ValuesRow {
            /// `values`.
            values: Vec<Expr>,
        }
        /// A typed VALUES complete body; a header without rows has zero rows.
        ValuesBody {
            /// `columns`.
            columns: Vec<Id<ValuesColumn>>,
            /// `rows`.
            rows: Vec<Id<ValuesRow>>,
        }
        /// A FROM input produced by a function call and bound to its own name.
        TableFunctionFromClause {
            /// `call`.
            call: Id<CallExpr>,
            /// `binding_name`.
            binding_name: String,
        }
        /// A SELECT-form block body whose input may be any authored FROM form.
        SelectBody {
            /// `from_clause`.
            from_clause: SelectFrom,
            /// `where_clause`.
            where_clause: Option<Id<WhereClause>>,
            /// `group_by_clause`.
            group_by_clause: Option<Id<GroupByClause>>,
            /// `select_items`.
            select_items: Vec<Id<SelectItem>>,
            /// `order_by_clause` (default `None`).
            order_by_clause: Option<Id<OrderByClause>>,
            /// `limit_clause` (default `None`).
            limit_clause: Option<Id<LimitClause>>,
            /// `satisfying_clause` (default `None`).
            satisfying_clause: Option<Id<SatisfyingClause>>,
            /// `qualify_clause` (default `None`).
            qualify_clause: Option<Id<QualifyClause>>,
            /// `let_clause` (default `None`).
            let_clause: Option<Id<LetClause>>,
            /// `named_windows` (default `()`).
            named_windows: Vec<Id<NamedWindowDeclaration>>,
            /// `join_clauses` (default `()`).
            join_clauses: Vec<Id<JoinClause>>,
            /// `distinct_clause` (default `None`).
            distinct_clause: Option<Id<DistinctClause>>,
            /// `naming_declarations` (default `()`).
            naming_declarations: Vec<Id<QueryLetDeclaration>>,
            /// `join_filters` (default `()`).
            join_filters: Vec<Id<JoinFilterClause>>,
        }
        /// TABLE/QUERY relation view of one typed VALUES body (never parsed).
        ValuesRelationDef {
            /// `name`.
            name: String,
            /// `kind`.
            kind: ModuleDeclarationKind,
            /// `body`.
            body: Id<ValuesBody>,
        }
        /// QUERY relation view of one table-function FROM input (never parsed).
        TableFunctionRelationDef {
            /// `name`.
            name: String,
            /// `kind`.
            kind: ModuleDeclarationKind,
            /// `source`.
            source: Id<TableFunctionFromClause>,
        }
        /// QUERY relation view of one Unnest let (never parsed).
        UnnestRelationDef {
            /// `name`.
            name: String,
            /// `kind`.
            kind: ModuleDeclarationKind,
            /// `source`.
            source: Id<QueryLetDeclaration>,
        }
        /// A one-level `let NAME:` relation binding at the start of a body.
        LetRelationDef {
            /// `name`.
            name: String,
            /// `captures`.
            captures: Vec<Id<CaptureClause>>,
            /// `body`.
            body: RelationBody,
        }
        /// TABLE/QUERY declaration using parameters, relation lets or a block body.
        BlockRelationDef {
            /// `name`.
            name: String,
            /// `kind`.
            kind: ModuleDeclarationKind,
            /// `parameters`.
            parameters: Vec<Id<QueryParameter>>,
            /// `let_relations`.
            let_relations: Vec<Id<LetRelationDef>>,
            /// `body`.
            body: RelationBody,
        }
        /// A single-file top-level constant `name: Type = literal`.
        ConstantDef {
            /// `name`.
            name: String,
            /// `type`.
            r#type: Id<TypeExpr>,
            /// `value`.
            value: Expr,
        }
        /// The root node for one parsed Pietto source file.
        Script {
            /// `definitions`.
            definitions: Vec<Definition>,
            /// `relationships` (default `()`).
            relationships: Vec<Id<RelationshipMetadata>>,
            /// `module_statements` (default `()`).
            module_statements: Vec<ModuleStatement>,
            /// `relationship_templates` (default `()`).
            relationship_templates: Vec<Id<RelationshipTemplate>>,
            /// `constants` (default `()`).
            constants: Vec<Id<ConstantDef>>,
        }
    }
    plain {
        /// One typed bound retaining the exact existing expression authority.
        WindowFrameBound {
            /// `kind`.
            kind: WindowFrameBoundKind,
            /// `offset` (default `None`).
            offset: Option<Expr>,
        }
        /// One exact authored frame form with explicit omission evidence.
        AuthoredWindowFrame {
            /// `kind`.
            kind: AuthoredWindowFrameKind,
            /// `unit` (default `None`).
            unit: Option<WindowFrameUnit>,
            /// `start` (default `None`).
            start: Option<Id<WindowFrameBound>>,
            /// `end` (default `None`).
            end: Option<Id<WindowFrameBound>>,
            /// `exclusion` (default `OMITTED`).
            exclusion: AuthoredWindowFrameExclusion,
        }
    }
}

category! {
    /// `Expression`: every parsed expression class.
    Expr {
        LiteralExpr,
        NameExpr,
        DottedNameExpr,
        CallExpr,
        CollectRelationExpr,
        UnaryExpr,
        ConditionalExpr,
        MembershipExpr,
        RelationMembershipExpr,
        RelationExistsExpr,
        AnyExpr,
        GeneratorExpr,
        RelationScalarExpr,
        ParameterRefExpr,
        CapturedFieldExpr,
        CastExpr,
        BinaryExpr,
        ComparisonExpr,
        BetweenExpr,
        IsNullExpr,
        WindowExpr,
    }
}

category! {
    /// `NameExpr | DottedNameExpr` (a callee or a grouping key).
    NameOrDotted { NameExpr, DottedNameExpr }
}

category! {
    /// `ShapeItem = FieldDef | CheckDef | UniqueDef | IndexDef`.
    ShapeItem { FieldDef, CheckDef, UniqueDef, IndexDef }
}

category! {
    /// `ModuleStatement = ImportStatement | ExportStatement`.
    ModuleStatement { ImportStatement, ExportStatement }
}

category! {
    /// `FromClause | TableFunctionFromClause` (a `SelectBody` input).
    SelectFrom { FromClause, TableFunctionFromClause }
}

category! {
    /// `RelationBody = SelectBody | SetOperationBody | ValuesBody`.
    RelationBody { SelectBody, SetOperationBody, ValuesBody }
}

category! {
    /// `Definition`: the top-level declarations a `Script` holds.
    Definition {
        TypeDef,
        EnumDef,
        ConstraintDef,
        DeriveDef,
        ShapeDef,
        SourceDef,
        TableDef,
        QueryDef,
        SetRelationDef,
        BlockRelationDef,
        FunctionDef,
        CheckRuleDef,
    }
}

impl NodeKind {
    /// Whether the class is an `Expression` subclass.
    #[must_use]
    pub const fn is_expression(self) -> bool {
        Expr::admits(self)
    }
}

/// The arena that owns a tree's nodes; one per public call (blueprint 3.6). A clone shares the
/// nodes until either arena pushes one: an arena only grows (each change pushes a node, whose
/// inlined arguments are set as it is pushed), and most clones, the scratch arenas of type
/// inference, push none, so cloning no longer copies the whole arena each time (X1).
#[derive(Clone, Debug, Default)]
pub struct Ast {
    nodes: Arc<Vec<Node>>,
    inlined: Arc<BTreeMap<NodeId, Vec<InlinedArgument>>>,
    // Only execution images replace a literal's value. Source arenas allocate
    // nothing for this map. A matching span or value does not identify a slot.
    replacements: Option<Arc<BTreeMap<NodeId, Id<LiteralExpr>>>>,
    /// The literals that stand where the source reads a constant.
    constant_reads: Option<Arc<BTreeSet<NodeId>>>,
}

#[cfg(feature = "forge-counters")]
thread_local! {
    static NODES_COPIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The nodes that arenas have copied on this thread so far, each shared arena's on its first push:
/// the work count that tests compare at two input sizes (X1).
#[cfg(feature = "forge-counters")]
#[must_use]
pub fn nodes_copied() -> usize {
    NODES_COPIED.get()
}

impl Ast {
    /// The nodes, to push to: copied first while another arena shares them.
    fn own_nodes(&mut self) -> &mut Vec<Node> {
        #[cfg(feature = "forge-counters")]
        if Arc::get_mut(&mut self.nodes).is_none() {
            NODES_COPIED.set(nodes_copied() + self.nodes.len());
        }
        Arc::make_mut(&mut self.nodes)
    }

    /// The inlined arguments, to insert into: copied first while another arena shares them.
    fn own_inlined(&mut self) -> &mut BTreeMap<NodeId, Vec<InlinedArgument>> {
        Arc::make_mut(&mut self.inlined)
    }
}

impl Ast {
    /// An empty arena.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of nodes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Every node's identity, in arena order.
    pub fn ids(&self) -> impl Iterator<Item = NodeId> + use<> {
        (0..u32::try_from(self.nodes.len()).expect("an AST arena holds under 2**32 nodes"))
            .map(NodeId)
    }

    /// Whether the arena holds no node.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Add a node whose `__post_init__` checks are known to hold.
    ///
    /// # Panics
    /// When the arena holds `u32::MAX` nodes.
    pub fn push<T: AstNode>(&mut self, node: T) -> Id<T> {
        Id::new(self.push_node(node.wrap()))
    }

    /// Add a node after its `__post_init__` checks, as constructing the
    /// Python dataclass does.
    ///
    /// # Errors
    /// The exception the Python constructor raises.
    pub fn push_checked<T: AstNode>(&mut self, node: T) -> Result<Id<T>, AstError> {
        let node = node.wrap();
        check(&node, self)?;
        Ok(Id::new(self.push_node(node)))
    }

    /// Build a checked literal for a binding while retaining the exact input
    /// literal. Both identities belong to this arena, including after a clone.
    pub fn replace_literal(
        &mut self,
        original: Id<LiteralExpr>,
        value: LiteralValue,
    ) -> Result<Id<LiteralExpr>, AstError> {
        let replacement = self.push_checked(LiteralExpr {
            span: self.get(original).span.clone(),
            value,
        })?;
        Arc::make_mut(self.replacements.get_or_insert_with(Arc::default))
            .insert(replacement.raw(), original);
        Ok(replacement)
    }

    /// The source of a value replacement, if any. Ordinary literals, including
    /// signed constants lowered during compilation, have no replacement source.
    #[must_use]
    pub fn replaced_literal(&self, raw: NodeId) -> Option<Id<LiteralExpr>> {
        self.replacements.as_ref()?.get(&raw).copied()
    }

    /// Record that `literal` stands where the source reads a constant.
    pub fn mark_constant_read(&mut self, literal: Id<LiteralExpr>) {
        Arc::make_mut(self.constant_reads.get_or_insert_with(Arc::default)).insert(literal.raw());
    }

    /// Whether `literal`, or the literal that it copies, stands where the source reads a constant.
    #[must_use]
    pub fn reads_constant(&self, literal: Id<LiteralExpr>) -> bool {
        (self.constant_reads.as_ref()).is_some_and(|reads| reads.contains(&literal.raw()))
    }

    fn push_copy(&mut self, original: NodeId, node: Node) -> NodeId {
        let copy = self.push_node(node);
        if let Some(reads) = &mut self.constant_reads
            && reads.contains(&original)
        {
            Arc::make_mut(reads).insert(copy);
        }
        if let Some(map) = &mut self.replacements
            && let Some(&source) = map.get(&original)
        {
            Arc::make_mut(map).insert(copy, source);
        }
        copy
    }

    /// `dataclasses.replace(node, **changed)`: a new node (with no inlined
    /// arguments) whose fields hold `map(field name, child)` for each child
    /// node, in [`fields`](Self::fields) order.
    ///
    /// # Errors
    /// What the node's `__post_init__` raises.
    ///
    /// # Panics
    /// When `map` gives a node of a class the field does not admit.
    pub fn replace_children(
        &mut self,
        raw: NodeId,
        map: &mut dyn FnMut(&'static str, NodeId) -> NodeId,
    ) -> Result<NodeId, AstError> {
        let node = self.node(raw).map_fields(self, map);
        check(&node, self)?;
        Ok(self.push_copy(raw, node))
    }

    /// `dataclasses.replace(node, span=span)`: a new node (with no inlined
    /// arguments) whose fields are `raw`'s but for its span.
    ///
    /// # Errors
    /// What the node's `__post_init__` raises.
    ///
    /// # Panics
    /// When `raw` is one of the two classes that are not a `Node`.
    pub fn replace_span(&mut self, raw: NodeId, span: Span) -> Result<NodeId, AstError> {
        let mut node = self.node(raw).clone();
        *node.span_mut().expect("a Node has a span") = span;
        check(&node, self)?;
        Ok(self.push_copy(raw, node))
    }

    /// Move every node of `other` after this arena's own, in `other`'s
    /// order (each child still before its parent), with its inlined
    /// arguments; returns the offset that [`Id::rebased`] adds to each
    /// identity `other` gave out. The project check builds one arena per
    /// call from each module's parse this way.
    ///
    /// # Panics
    /// When the arenas together hold `u32::MAX` nodes or more.
    pub fn append(&mut self, other: Self) -> u32 {
        let offset = u32::try_from(self.nodes.len()).expect("an AST arena holds under 2**32 nodes");
        self.own_nodes().reserve(other.nodes.len());
        for node in other.nodes.iter() {
            let node = node.map_fields(self, &mut |_, raw| raw.rebased(offset));
            self.push_node(node);
        }
        for (raw, arguments) in Arc::unwrap_or_clone(other.inlined) {
            self.own_inlined().insert(raw.rebased(offset), arguments);
        }
        if let Some(map) = other.replacements {
            let dest = Arc::make_mut(self.replacements.get_or_insert_with(Arc::default));
            for (raw, source) in Arc::unwrap_or_clone(map) {
                dest.insert(raw.rebased(offset), source.rebased(offset));
            }
        }
        if let Some(reads) = other.constant_reads {
            let dest = Arc::make_mut(self.constant_reads.get_or_insert_with(Arc::default));
            dest.extend(reads.iter().map(|raw| raw.rebased(offset)));
        }
        offset
    }

    pub(crate) fn push_node(&mut self, node: Node) -> NodeId {
        let index = u32::try_from(self.nodes.len()).expect("an AST arena holds under 2**32 nodes");
        self.own_nodes().push(node);
        NodeId(index)
    }

    /// The node `id` names.
    ///
    /// # Panics
    /// When `id` comes from another arena.
    #[must_use]
    pub fn get<T: AstNode>(&self, id: Id<T>) -> &T {
        T::of(self.node(id.raw)).expect("a typed id names a node of its type")
    }

    /// The node `raw` names.
    ///
    /// # Panics
    /// When `raw` comes from another arena.
    #[must_use]
    pub fn node(&self, raw: NodeId) -> &Node {
        &self.nodes[raw.index()]
    }

    /// `raw` as a `T`, when it names one (`type(node) is T`).
    #[must_use]
    pub fn cast<T: AstNode>(&self, raw: NodeId) -> Option<Id<T>> {
        (self.kind(raw) == T::KIND).then(|| Id::new(raw))
    }

    /// The class of the node `raw` names.
    #[must_use]
    pub fn kind(&self, raw: NodeId) -> NodeKind {
        self.node(raw).kind()
    }

    /// `(name, value)` for every dataclass field of `raw`, in order.
    #[must_use]
    pub fn fields(&self, raw: NodeId) -> Vec<(&'static str, FieldValue)> {
        self.node(raw).fields()
    }

    /// `inlined_arguments`: the `def` parameters `expression` is the inlined
    /// argument of; empty for parsed source and for every node `replace()`
    /// builds.
    #[must_use]
    pub fn inlined_arguments(&self, expression: Expr) -> &[InlinedArgument] {
        self.inlined
            .get(&expression.raw())
            .map_or(&[], Vec::as_slice)
    }

    /// `with_inlined_argument`: a new expression equal to `expression` (its
    /// fields shared, as `replace()` shares them) that must also fit
    /// `argument`; `expression` itself is never changed.
    pub fn with_inlined_argument(&mut self, expression: Expr, argument: InlinedArgument) -> Expr {
        let mut arguments = self.inlined_arguments(expression).to_vec();
        arguments.push(argument);
        let copy = self.node(expression.raw()).clone();
        let raw = self.push_copy(expression.raw(), copy);
        self.own_inlined().insert(raw, arguments);
        Expr::of(self, raw).expect("a copy of an expression is an expression")
    }

    pub(crate) fn set_inlined_arguments(&mut self, raw: NodeId, arguments: Vec<InlinedArgument>) {
        self.own_inlined().insert(raw, arguments);
    }

    pub(crate) fn inlined_arguments_raw(&self, raw: NodeId) -> &[InlinedArgument] {
        self.inlined.get(&raw).map_or(&[], Vec::as_slice)
    }
}

impl GeneratorExpr {
    /// `operands`: the body, then the test when there is one.
    #[must_use]
    pub fn operands(&self) -> Vec<Expr> {
        std::iter::once(self.body).chain(self.condition).collect()
    }
}

impl ShapeDef {
    /// `fields`: the fields in source order.
    #[must_use]
    pub fn fields(&self) -> Vec<Id<FieldDef>> {
        self.items
            .iter()
            .filter_map(|item| {
                if let ShapeItem::FieldDef(id) = item {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect()
    }

    /// `checks`: the shape checks in source order.
    #[must_use]
    pub fn checks(&self) -> Vec<Id<CheckDef>> {
        self.items
            .iter()
            .filter_map(|item| {
                if let ShapeItem::CheckDef(id) = item {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect()
    }

    /// `uniques`: the unique clauses in source order.
    #[must_use]
    pub fn uniques(&self) -> Vec<Id<UniqueDef>> {
        self.items
            .iter()
            .filter_map(|item| {
                if let ShapeItem::UniqueDef(id) = item {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect()
    }

    /// `indexes`: the index clauses in source order.
    #[must_use]
    pub fn indexes(&self) -> Vec<Id<IndexDef>> {
        self.items
            .iter()
            .filter_map(|item| {
                if let ShapeItem::IndexDef(id) = item {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect()
    }
}

impl WindowSpec {
    /// `has_components`: whether this bundle explicitly authors any component.
    #[must_use]
    pub fn has_components(&self, ast: &Ast) -> bool {
        !self.partition_by.is_empty()
            || !self.order_by.is_empty()
            || ast.get(self.frame).kind != AuthoredWindowFrameKind::Omitted
    }
}

/// The `__post_init__` checks that Rust's types do not already make, with
/// Python's exception and text, in Python's order.
///
/// # Errors
/// The exception the Python constructor raises.
pub fn check(node: &Node, ast: &Ast) -> Result<(), AstError> {
    use AuthoredWindowFrameKind as Frame;
    use ModuleDeclarationKind as Kind;
    match node {
        Node::WindowFrameBound(bound) => {
            let offset = matches!(
                bound.kind,
                WindowFrameBoundKind::OffsetPreceding | WindowFrameBoundKind::OffsetFollowing
            );
            if offset && bound.offset.is_none() {
                return Err(AstError::type_error(
                    "offset frame bounds require an Expression",
                ));
            }
            if !offset && bound.offset.is_some() {
                return Err(AstError::value(
                    "non-offset frame bounds forbid an offset expression",
                ));
            }
        }
        Node::AuthoredWindowFrame(frame) => {
            if frame.kind == Frame::Omitted {
                if frame.unit.is_some()
                    || frame.start.is_some()
                    || frame.end.is_some()
                    || frame.exclusion != AuthoredWindowFrameExclusion::Omitted
                {
                    return Err(AstError::value(
                        "omitted frames forbid authored frame components",
                    ));
                }
            } else if frame.unit.is_none() || frame.start.is_none() {
                return Err(AstError::value(
                    "explicit frames require a unit and start bound",
                ));
            } else if frame.kind == Frame::Shorthand && frame.end.is_some() {
                return Err(AstError::value(
                    "shorthand frames require an omitted end bound",
                ));
            } else if frame.kind == Frame::Between && frame.end.is_none() {
                return Err(AstError::value(
                    "BETWEEN frames require an explicit end bound",
                ));
            }
        }
        Node::NamedWindowReference(reference) if reference.name.is_empty() => {
            return Err(AstError::value(
                "named-window reference name must be nonempty",
            ));
        }
        Node::JoinTraversalStep(step)
            if step.source_endpoint_role.is_none() != step.target_endpoint_role.is_none() =>
        {
            return Err(AstError::value(
                "join traversal roles are authored together or not",
            ));
        }
        Node::JoinClause(join) if join.asof && !join.uses_named_input => {
            return Err(AstError::type_error(
                "an asof JOIN marker is an exact bool of a named input",
            ));
        }
        Node::NamedWindowDeclaration(declaration) if declaration.name.is_empty() => {
            return Err(AstError::value(
                "named-window declaration name must be nonempty",
            ));
        }
        Node::WindowExpr(window) => {
            if window.use_kind == WindowUseKind::Inline {
                if window.base.is_some() {
                    return Err(AstError::value(
                        "inline window uses require only local components",
                    ));
                }
            } else if window.base.is_none() {
                return Err(AstError::value(
                    "named window uses require one exact base reference",
                ));
            } else if window.use_kind == WindowUseKind::NamedDirect
                && ast.get(window.spec).has_components(ast)
            {
                return Err(AstError::value(
                    "direct named-window uses forbid local components",
                ));
            }
        }
        Node::SetOperand(operand) if operand.relation_name.is_empty() => {
            return Err(AstError::type_error(
                "set operand requires a nonempty relation name",
            ));
        }
        Node::SetOperationBody(body) => {
            if body.quantifier.is_none() && body.quantifier_span.is_some() {
                return Err(AstError::value(
                    "omitted set quantifier cannot invent a span",
                ));
            }
            if body.quantifier.is_some() && body.quantifier_span.is_none() {
                return Err(AstError::type_error(
                    "set quantifier requires exact authored evidence",
                ));
            }
            if body.operands.is_empty() {
                return Err(AstError::type_error(
                    "set operands require a nonempty exact occurrence tuple",
                ));
            }
        }
        Node::SetRelationDef(relation) => {
            if !matches!(relation.kind, Kind::Table | Kind::Query) {
                return Err(AstError::type_error(
                    "set relation requires TABLE or QUERY declaration kind",
                ));
            }
            if relation.name.is_empty() {
                return Err(AstError::type_error(
                    "set relation requires a name and exact set body",
                ));
            }
        }
        Node::ValuesRelationDef(relation) => {
            if !matches!(relation.kind, Kind::Table | Kind::Query) {
                return Err(AstError::type_error(
                    "VALUES relation requires TABLE or QUERY declaration kind",
                ));
            }
            if relation.name.is_empty() {
                return Err(AstError::type_error(
                    "VALUES relation requires a name and exact VALUES body",
                ));
            }
        }
        Node::TableFunctionRelationDef(relation) => {
            let source = ast.get(relation.source);
            if relation.kind != Kind::Query
                || relation.name != source.binding_name
                || relation.span != source.span
            {
                return Err(AstError::type_error(
                    "Table-function relation requires its exact FROM input",
                ));
            }
        }
        Node::UnnestRelationDef(relation) => {
            let source = ast.get(relation.source);
            if relation.kind != Kind::Query
                || relation.name != source.name
                || relation.span != source.span
            {
                return Err(AstError::type_error(
                    "Unnest relation requires its exact let",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}
