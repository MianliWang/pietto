//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PostgresAccessOrMySQLAccess {
    PostgresAccess(std::sync::Arc<crate::execution::_access::PostgresAccess>),
    MySQLAccess(std::sync::Arc<crate::execution::_access::MySQLAccess>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PostgresAccessOrMySQLAccessEtc947ed4 {
    PostgresAccess(std::sync::Arc<crate::execution::_access::PostgresAccess>),
    MySQLAccess(std::sync::Arc<crate::execution::_access::MySQLAccess>),
    DuckDBArrowInput(std::sync::Arc<crate::execution::_access::DuckDBArrowInput>),
    List(Vec<std::sync::Arc<crate::execution::_access::DuckDBArrowInput>>),
    SQLiteFileInput(std::sync::Arc<crate::execution::_access::SQLiteFileInput>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PostgresDeploymentPremiseOrMySQLDeploymentPremise {
    PostgresDeploymentPremise(std::sync::Arc<crate::execution::_access::PostgresDeploymentPremise>),
    MySQLDeploymentPremise(std::sync::Arc<crate::execution::_access::MySQLDeploymentPremise>),
}

#[cfg(unix)]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SavedBatchOrSavedReadEnd {
    SavedBatch(std::sync::Arc<crate::execution::_saved_read::SavedBatch>),
    SavedReadEnd(std::sync::Arc<crate::execution::_saved_read::SavedReadEnd>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrOsPathLike {
    Str(String),
    OsPathLike(crate::py::OsPathLike),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `Finalize`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Finalize;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// Python `OsPathLike`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OsPathLike;

/// A value a caller passed through the Python API (`pietto.execution` takes any object where its
/// annotations name a type, and its calls refuse the wrong ones by exact type). The shell converts
/// the plain types and this crate's own classes; any other object arrives as its type name and
/// `repr()`, which only the interpreter computes.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `None`.
    None,
    /// `bool`.
    Bool(bool),
    /// `int`.
    Int(pyvalue::PyInt),
    /// `float`.
    Float(f64),
    /// `str`.
    Str(pyvalue::PyStr),
    /// `bytes`.
    Bytes(Vec<u8>),
    /// `tuple`.
    Tuple(Vec<Value>),
    /// `dict`, in insertion order.
    Dict(Vec<(Value, Value)>),
    /// An `os.PathLike` that is not a `str`: `os.fspath(value)` (a `str` or `bytes`).
    PathLike {
        type_name: String,
        repr: String,
        fspath: Box<Value>,
    },
    /// An exact `decimal.Decimal`, `datetime.date`, `datetime.datetime` or `uuid.UUID`.
    Scalar(Scalar),
    /// An instance of exactly one of this crate's public classes.
    Object(Instance),
    /// An exact `pyarrow.Table` (a `DuckDBArrowInput`'s table).
    Table(crate::execution::_access::ArrowTable),
    /// Any other object.
    Other { type_name: String, repr: String },
}

/// A scalar a binding reads: its value, with the type name and `repr()` the interpreter gives.
#[derive(Debug, Clone)]
pub struct Scalar {
    pub value: pietto_project_core::ports::PyValue,
    pub type_name: String,
    pub repr: String,
}
impl PartialEq for Scalar {
    /// The same type and `repr()` (`PyValue` has no `==`; the repr of these four types is exact).
    fn eq(&self, other: &Self) -> bool {
        self.type_name == other.type_name && self.repr == other.repr
    }
}

/// An instance of exactly one of this crate's public classes (a subclass instance is `Other`).
#[derive(Debug, Clone, PartialEq)]
pub enum Instance {
    CompiledQuery(std::sync::Arc<crate::execution::_query::CompiledQuery>),
    PostgresAccess(std::sync::Arc<crate::execution::_access::PostgresAccess>),
    PostgresDeploymentPremise(std::sync::Arc<crate::execution::_access::PostgresDeploymentPremise>),
    MySQLAccess(std::sync::Arc<crate::execution::_access::MySQLAccess>),
    MySQLDeploymentPremise(std::sync::Arc<crate::execution::_access::MySQLDeploymentPremise>),
    DuckDBArrowInput(std::sync::Arc<crate::execution::_access::DuckDBArrowInput>),
    SQLiteFileInput(std::sync::Arc<crate::execution::_access::SQLiteFileInput>),
    DuckDBArrowResources(std::sync::Arc<crate::execution::_access::DuckDBArrowResources>),
    ExecutionLimits(std::sync::Arc<crate::execution::_access::ExecutionLimits>),
    #[cfg(unix)]
    WorkspaceRef(std::sync::Arc<crate::execution::_workspace::WorkspaceRef>),
    /// `pietto.execution.R2SourceInput` (pietto-exec's). It holds `str` fields only: the shell
    /// answers an instance with another field type as Python's checks of it do.
    R2SourceInput(std::sync::Arc<pietto_exec::_project::project_public_r2_proposal::R2SourceInput>),
}

impl Value {
    /// `type(value).__name__`.
    pub fn type_name(&self) -> &str {
        match self {
            Self::None => "NoneType",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Str(_) => "str",
            Self::Bytes(_) => "bytes",
            Self::Tuple(_) => "tuple",
            Self::Dict(_) => "dict",
            Self::Object(object) => match object {
                Instance::CompiledQuery(_) => "CompiledQuery",
                Instance::PostgresAccess(_) => "PostgresAccess",
                Instance::PostgresDeploymentPremise(_) => "PostgresDeploymentPremise",
                Instance::MySQLAccess(_) => "MySQLAccess",
                Instance::MySQLDeploymentPremise(_) => "MySQLDeploymentPremise",
                Instance::DuckDBArrowInput(_) => "DuckDBArrowInput",
                Instance::DuckDBArrowResources(_) => "DuckDBArrowResources",
                Instance::SQLiteFileInput(_) => "SQLiteFileInput",
                Instance::ExecutionLimits(_) => "ExecutionLimits",
                #[cfg(unix)]
                Instance::WorkspaceRef(_) => "WorkspaceRef",
                Instance::R2SourceInput(_) => "R2SourceInput",
            },
            Self::Scalar(scalar) => &scalar.type_name,
            Self::Table(_) => "Table",
            Self::PathLike { type_name, .. } | Self::Other { type_name, .. } => type_name,
        }
    }

    /// `isinstance(value, (str, os.PathLike))`.
    pub fn is_path(&self) -> bool {
        matches!(self, Self::Str(_) | Self::PathLike { .. })
    }

    /// The value as a header parameter's binding reads it (`PyValue::Other` for any type it
    /// never accepts).
    pub fn py_value(&self) -> pietto_project_core::ports::PyValue {
        use pietto_project_core::ports::PyValue;
        match self {
            Self::None => PyValue::None,
            Self::Bool(value) => PyValue::Bool(*value),
            Self::Int(value) => PyValue::Int(value.clone()),
            Self::Float(value) => PyValue::Float(*value),
            Self::Str(value) => PyValue::Str(value.clone()),
            Self::Scalar(scalar) => scalar.value.clone(),
            _ => PyValue::Other,
        }
    }

    /// An exact `int` (never `bool`) that fits `i64`.
    pub fn small_int(&self) -> Option<i64> {
        match self {
            Self::Int(n) => n.decimal_unlimited().parse().ok(),
            _ => None,
        }
    }

    /// The text of a `str` that has no lone surrogate.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Str(text) => text.as_str(),
            _ => None,
        }
    }

    /// `float(value)` of an exact `int` or `float`; `Err` is the `OverflowError` text.
    pub fn float(&self) -> Option<Result<f64, &'static str>> {
        match self {
            Self::Float(f) => Some(Ok(*f)),
            // Rust's parse rounds half to even like CPython's int-to-float and gives inf exactly
            // where CPython overflows.
            Self::Int(n) => Some(
                n.decimal_unlimited()
                    .parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite())
                    .ok_or("int too large to convert to float"),
            ),
            _ => None,
        }
    }

    /// `project_job_workspace.valid_identity(value, kind)`: a `str` of the identity pattern with
    /// the `kind-` prefix.
    pub fn valid_identity(&self, kind: &str) -> bool {
        matches!(self, Self::Str(text) if text.as_str().is_some_and(|text| {
            pietto_jobs::_project::project_job_workspace::valid_identity(text, kind)
        }))
    }

    /// `repr(value)`.
    ///
    /// # Errors
    /// `ValueError` for an `int` over the 4300-digit limit.
    pub fn repr(&self) -> Result<String, pyvalue::PyError> {
        Ok(match self {
            Self::None => "None".to_owned(),
            Self::Bool(true) => "True".to_owned(),
            Self::Bool(false) => "False".to_owned(),
            Self::Int(n) => n.repr()?,
            Self::Float(x) => pyvalue::float::repr(*x),
            Self::Str(s) => pyvalue::repr::repr_str(s),
            Self::Bytes(b) => bytes_repr(b),
            Self::Tuple(items) => {
                let items = items
                    .iter()
                    .map(Self::repr)
                    .collect::<Result<Vec<_>, _>>()?;
                match items.as_slice() {
                    [one] => format!("({one},)"),
                    _ => format!("({})", items.join(", ")),
                }
            }
            Self::Dict(pairs) => {
                let pairs = pairs
                    .iter()
                    .map(|(k, v)| Ok(format!("{}: {}", k.repr()?, v.repr()?)))
                    .collect::<Result<Vec<_>, pyvalue::PyError>>()?;
                format!("{{{}}}", pairs.join(", "))
            }
            Self::Object(object) => match object {
                Instance::CompiledQuery(q) => q.__repr__()?,
                Instance::PostgresAccess(a) => a.__repr__()?,
                Instance::MySQLAccess(a) => a.__repr__()?,
                Instance::DuckDBArrowInput(a) => a.__repr__()?,
                Instance::DuckDBArrowResources(r) => r.__repr__()?,
                Instance::ExecutionLimits(l) => l.__repr__()?,
                #[cfg(unix)]
                Instance::WorkspaceRef(w) => w.__repr__(),
                Instance::PostgresDeploymentPremise(p) => p.__repr__()?,
                Instance::MySQLDeploymentPremise(p) => p.__repr__()?,
                Instance::SQLiteFileInput(i) => format!("SQLiteFileInput(path={})", i.path.repr()?),
                // The dataclass repr; `definition` is `repr=False`.
                Instance::R2SourceInput(i) => {
                    let text = |t: &str| pyvalue::repr::repr_str(&pyvalue::PyStr::from(t));
                    let columns = (i.token_columns.iter())
                        .map(|c| Self::Str(pyvalue::PyStr::from(c.as_str())))
                        .collect();
                    format!(
                        "R2SourceInput(namespace={}, name={}, provider={}, version={}, \
                         revision={}, registry_namespace={}, registry_name={}, \
                         token_columns={}, role={}, provider_guarantee={})",
                        text(&i.namespace),
                        text(&i.name),
                        text(&i.provider),
                        text(&i.version),
                        text(&i.revision),
                        text(&i.registry_namespace),
                        text(&i.registry_name),
                        Self::Tuple(columns).repr()?,
                        text(&i.role),
                        text(&i.provider_guarantee),
                    )
                }
            },
            Self::Table(table) => table.0.repr(),
            Self::Scalar(Scalar { repr, .. })
            | Self::PathLike { repr, .. }
            | Self::Other { repr, .. } => repr.clone(),
        })
    }
}

/// `repr(bytes)`: single quotes unless the bytes hold `'` and no `"`.
fn bytes_repr(bytes: &[u8]) -> String {
    let quote = if bytes.contains(&b'\'') && !bytes.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut out = format!("b{quote}");
    for &b in bytes {
        match b {
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\\' => out.push_str("\\\\"),
            _ if char::from(b) == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(char::from(b)),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push(quote);
    out
}
