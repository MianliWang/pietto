//! The six `pietto.interop` functions against the oracle: the records of
//! `tools/interop/dump_interop.py` (oracle 191f0eed over a stand-in PyArrow and fake target
//! libraries, no PyArrow exists on this host). Each record's call is replayed through a
//! [`Host`] that behaves as that record's environment did; the outcome (return type, or the
//! exception class, `str()` and `name`) must be equal byte for byte. `PIETTO_INTEROP_DUMP=<file>`
//! replays another dump instead of the fixture.

use std::collections::HashMap;

use pietto_interop::interop::_common::{Conversion, Host, Import, InteropError, Object};
use pietto_interop::interop::_polars::PolarsType;
use pietto_interop::interop::{self, _numpy, _pandas, _polars, _scipy};
use pietto_interop::pyarrow::{DataType, Field, Schema};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::repr::repr_str;
use pyvalue::{PyInt, PyStr};

type Raised = (String, String, Option<String>);

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|pair| &pair.1)
}

fn at<'a>(value: &'a Value, name: &str) -> &'a Value {
    get(value, name).unwrap_or_else(|| panic!("no {name}"))
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().expect("UTF-8").to_owned(),
        _ => panic!("not a str: {value:?}"),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        _ => panic!("not a list: {value:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.repr().expect("small").parse().expect("i64"),
        _ => panic!("not an int: {value:?}"),
    }
}

fn data_type(code: &Value) -> DataType {
    if let Value::Str(_) = code {
        return match text(code).as_str() {
            "int16" => DataType::Int16,
            "int32" => DataType::Int32,
            "int64" => DataType::Int64,
            "bool" => DataType::Bool,
            "double" => DataType::Float64,
            "string" => DataType::Utf8,
            "large_string" => DataType::LargeUtf8,
            "date32" => DataType::Date32,
            "uuid" => DataType::Uuid,
            other => panic!("type {other}"),
        };
    }
    let code = items(code);
    let number = |i: usize| i32::try_from(int(&code[i])).expect("i32");
    match text(&code[0]).as_str() {
        "decimal128" => DataType::Decimal128(number(1), number(2)),
        "decimal256" => DataType::Decimal256(number(1), number(2)),
        "timestamp" => DataType::Timestamp(
            text(&code[1]),
            match &code[2] {
                Value::Null => None,
                tz => Some(text(tz)),
            },
        ),
        "fsb" => DataType::FixedSizeBinary(number(1)),
        "list" => DataType::List(Box::new(field(&code[1]))),
        "struct" => DataType::Struct(items(&code[1]).iter().map(field).collect()),
        "other" => DataType::Other(text(&code[1])),
        other => panic!("type {other}"),
    }
}

fn field(code: &Value) -> Field {
    let code = items(code);
    Field {
        name: text(&code[0]),
        data_type: data_type(&code[1]),
        nullable: code[2] == Value::Bool(true),
    }
}

fn object(arg: &Value) -> Object {
    match text(at(arg, "t")).as_str() {
        "batch" => Object::ResultBatch,
        "int" => Object::Int(match get(arg, "pow10") {
            Some(power) => {
                PyInt::from_decimal(false, &format!("1{}", "0".repeat(int(power) as usize)))
                    .expect("int")
            }
            None => {
                let digits = text(at(arg, "v"));
                match digits.strip_prefix('-') {
                    Some(magnitude) => PyInt::from_decimal(true, magnitude),
                    None => PyInt::from_decimal(false, &digits),
                }
                .expect("int")
            }
        }),
        "tuple" => Object::Tuple(items(at(arg, "v")).iter().map(object).collect()),
        "bool" => Object::Other("bool".into()),
        "float" => Object::Other("float".into()),
        "str" => Object::Other("str".into()),
        "none" => Object::Other("NoneType".into()),
        "list" => Object::Other("list".into()),
        "named" => Object::Other("Shape".into()),
        "axes" => Object::Other("Axes".into()),
        other => panic!("arg {other}"),
    }
}

/// A Polars dtype's `str()`, as Polars (and the fake) writes it.
fn polars_text(dtype: &PolarsType) -> String {
    match dtype {
        PolarsType::Int16 => "Int16".into(),
        PolarsType::Int32 => "Int32".into(),
        PolarsType::Int64 => "Int64".into(),
        PolarsType::Boolean => "Boolean".into(),
        PolarsType::Float64 => "Float64".into(),
        PolarsType::String => "String".into(),
        PolarsType::Date => "Date".into(),
        PolarsType::Datetime => "Datetime(time_unit='us', time_zone=None)".into(),
        PolarsType::DatetimeUtc => "Datetime(time_unit='us', time_zone='UTC')".into(),
        PolarsType::Duration => "Duration(time_unit='us')".into(),
        PolarsType::Binary => "Binary".into(),
        PolarsType::Decimal(precision, scale) => {
            format!("Decimal(precision={precision}, scale={scale})")
        }
        PolarsType::List(inner) => format!("List({})", polars_text(inner)),
        PolarsType::Struct(fields) => format!(
            "Struct({{{}}})",
            fields
                .iter()
                .map(|(name, dtype)| format!(
                    "{}: {}",
                    repr_str(&PyStr::from(name.as_str())),
                    polars_text(dtype)
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// One record's environment, as `dump_interop.environment` set it up.
struct Case<'a> {
    env: String,
    closed: Option<Raised>,
    schema: Schema,
    ints: HashMap<usize, Vec<Option<i64>>>,
    script: &'a Value,
    ax_is_axes: bool,
}

impl Case<'_> {
    fn scripted(&self, key: &str) -> Option<&Value> {
        get(self.script, key)
    }

    fn drift(&self, ordinal: usize) -> Option<&Value> {
        self.scripted("drift")
            .and_then(|drift| get(drift, &ordinal.to_string()))
    }
}

fn missing(name: &str) -> Raised {
    (
        "ModuleNotFoundError".into(),
        format!("No module named '{name}'"),
        Some(name.into()),
    )
}

impl Host for Case<'_> {
    type Data = ();
    type Module = ();
    type Object = String;
    type Error = Raised;

    fn read(&mut self) -> Result<((), Schema), Raised> {
        if self.env == "nopa" {
            return Err(missing("pyarrow"));
        }
        if let Some(closed) = &self.closed {
            return Err(closed.clone());
        }
        Ok(((), self.schema.clone()))
    }

    fn ints(&mut self, _data: &(), ordinal: usize) -> Vec<Option<i64>> {
        self.ints[&ordinal].clone()
    }

    fn import(&mut self, module: &str) -> Result<(), Import<Raised>> {
        let top = module.split('.').next().expect("top");
        let name = match self.env.as_str() {
            "fake" => return Ok(()),
            "broken" if module == "scipy.sparse" => module,
            "broken" => "pietto_interop_missing_dependency",
            _ => top,
        };
        Err(Import {
            missing: Some(name.into()),
            error: missing(name),
        })
    }

    fn axes(&mut self) -> Result<Option<bool>, Raised> {
        Ok(match self.env.as_str() {
            "fake" => Some(self.ax_is_axes),
            "spec" | "broken" => Some(false),
            _ => None,
        })
    }

    fn convert(
        &mut self,
        name: &str,
        _module: (),
        _data: (),
        schema: &Schema,
        conversion: Conversion,
    ) -> Result<String, InteropError<Raised>> {
        let rows = schema.num_rows;
        match conversion {
            Conversion::Pandas { schema: cast } => {
                let index = self
                    .scripted("index")
                    .map_or_else(|| "range".to_owned(), text);
                let length = if index == "short" { rows + 1 } else { rows };
                _pandas::check_index(name, index != "other", length, rows)?;
                for (ordinal, item) in cast.iter().enumerate() {
                    let wanted = format!("{}[pyarrow]", item.data_type);
                    let dtype = self.drift(ordinal).map_or_else(|| wanted.clone(), text);
                    _pandas::check_dtype(name, ordinal, item, &dtype, &wanted, dtype == wanted)?;
                }
                Ok("Frame".into())
            }
            Conversion::Polars { mapped } => {
                for (ordinal, (item, mapped)) in schema.fields.iter().zip(&mapped).enumerate() {
                    let mapped = polars_text(mapped);
                    let (dtype, equal) = match self.drift(ordinal).map(items) {
                        Some([how, _]) if text(how) == "subclass" => ("Int64".to_owned(), false),
                        Some([_, other]) => (text(other), false),
                        _ => (mapped.clone(), true),
                    };
                    _polars::check_dtype(name, ordinal, item, &dtype, &mapped, equal)?;
                }
                Ok("Frame".into())
            }
            Conversion::Numpy { column, dtype } => {
                let found = self
                    .scripted("dtype")
                    .map_or_else(|| dtype.to_owned(), text);
                _numpy::check_dtype(name, column, &schema.fields[column], &found, found == dtype)?;
                Ok("NumpyArray".into())
            }
            Conversion::ScipyCsr { value, shape, .. } => {
                let class = self
                    .scripted("class")
                    .map_or_else(|| "csr_array".to_owned(), text);
                _scipy::check_class(name, &class, "csr_array", class == "csr_array")?;
                let built = self.scripted("shape").map_or_else(
                    || vec![shape.0 as i64, shape.1 as i64],
                    |built| items(built).iter().map(int).collect(),
                );
                _scipy::check_shape(name, &built, shape)?;
                let value_type = &schema.fields[value].data_type;
                let found = |key: &str, default: &str| {
                    self.scripted(key).map_or_else(|| default.to_owned(), text)
                };
                let (indices, indptr, data) = (
                    found("indices", "int32"),
                    found("indptr", "int32"),
                    found("data", _scipy::data_dtype(value_type)),
                );
                let found = [indices.as_str(), &indptr, &data];
                _scipy::check_dtypes(name, _scipy::CSR_ARRAYS, found, value_type)?;
                let nnz = self.scripted("nnz").map_or(rows, |nnz| int(nnz) as usize);
                let canonical = self
                    .scripted("canonical")
                    .is_none_or(|canonical| *canonical == Value::Bool(true));
                _scipy::check_canonical(name, nnz, || canonical, rows)?;
                Ok(class)
            }
            Conversion::ScipyCoo { .. } => unreachable!("0.2.3 has no to_scipy_coo"),
            Conversion::Line { .. } => Ok("Line2D".into()),
            Conversion::Scatter { .. } => Ok("PathCollection".into()),
        }
    }
}

fn outcome(result: Result<String, InteropError<Raised>>) -> Result<String, Raised> {
    result.map_err(|error| match error {
        InteropError::Type(message) => ("TypeError".into(), message, None),
        InteropError::Value(message) => ("ValueError".into(), message, None),
        InteropError::ModuleNotFound { message, name } => {
            ("ModuleNotFoundError".into(), message, Some(name))
        }
        InteropError::Host(raised) => raised,
    })
}

fn expected(record: &Value) -> Result<String, Raised> {
    let r = at(record, "r");
    if let Some(ok) = get(r, "ok") {
        return Ok(text(ok));
    }
    let raised = items(at(r, "raise"));
    let name = match &raised[2] {
        Value::Null => None,
        name => Some(text(name)),
    };
    Err((text(&raised[0]), text(&raised[1]), name))
}

#[test]
fn interop_oracle() {
    let path = std::env::var("PIETTO_INTEROP_DUMP").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/interop.jsonl").to_owned()
    });
    let dump = std::fs::read_to_string(&path).expect("dump");
    let mut lines = dump.lines();
    let header = loads(
        &PyStr::from(lines.next().expect("header")),
        &mut Hooks::default(),
    )
    .expect("JSON");
    let closed = items(at(&header, "closed"));
    let closed: Raised = (text(&closed[0]), text(&closed[1]), None);
    let (mut equal, mut total, mut shown, mut instants) = (0, 0, 0, 0);
    for line in lines {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let batch = at(&record, "batch");
        let mut case = Case {
            env: text(at(&record, "env")),
            closed: (*at(batch, "closed") == Value::Bool(true)).then(|| closed.clone()),
            schema: Schema {
                fields: items(at(batch, "fields")).iter().map(field).collect(),
                num_rows: int(at(batch, "rows")) as usize,
            },
            ints: match at(batch, "ints") {
                Value::Object(pairs) => pairs
                    .iter()
                    .map(|(key, values)| {
                        let Key::Str(key) = key else { panic!("key") };
                        let values = items(values)
                            .iter()
                            .map(|value| {
                                if *value == Value::Null {
                                    None
                                } else {
                                    Some(int(value))
                                }
                            })
                            .collect();
                        (key.as_str().expect("key").parse().expect("ordinal"), values)
                    })
                    .collect(),
                other => panic!("ints {other:?}"),
            },
            script: at(&record, "script"),
            ax_is_axes: get(at(&record, "args"), "ax")
                .is_some_and(|ax| text(at(ax, "t")) == "axes"),
        };
        let args = at(&record, "args");
        let arg = |name: &str| object(at(args, name));
        let batch = arg("batch");
        let mut got = outcome(match text(at(&record, "f")).as_str() {
            "to_pandas" => interop::to_pandas(&mut case, &batch),
            "to_polars" => interop::to_polars(&mut case, &batch),
            "to_numpy" => interop::to_numpy(&mut case, &batch, &arg("column")),
            "to_scipy_csr" => interop::to_scipy_csr(
                &mut case,
                &batch,
                &arg("row"),
                &arg("column"),
                &arg("value"),
                &arg("shape"),
            ),
            "plot_line" => interop::plot_line(&mut case, &batch, &arg("x"), &arg("y"), &arg("ax")),
            "plot_scatter" => {
                interop::plot_scatter(&mut case, &batch, &arg("x"), &arg("y"), &arg("ax"))
            }
            other => panic!("function {other}"),
        });
        // The recorded messages are older than `Instant` and `Duration`.
        if let Err((_, message, _)) = &mut got {
            *message = message.replace("Timestamp, Instant, Duration, UUID", "Timestamp, UUID");
        }
        let recorded = expected(&record);
        // They refuse `timestamp[us, tz=UTC]`, the type of an `Instant`.
        if got != recorded && line.contains(r#"["timestamp", "us", "UTC"]"#) {
            instants += 1;
            continue;
        }
        total += 1;
        if got == recorded {
            equal += 1;
        } else if shown < 10 {
            shown += 1;
            eprintln!("DIFF {line}\n  rust: {got:?}");
        }
    }
    eprintln!("interop oracle: {equal} / {total} equal");
    assert_eq!((equal, instants), (total, 20));
}
