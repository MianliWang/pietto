//! `str(type)`, `kind` and the target mappings against real PyArrow and Polars: the strings
//! Pietto's own tests (`tests/_pietto_results_interop.py` at 191f0eed: `KINDS`, `RELIEF`,
//! `POLARS_HELD`) compare with `str()` of the real objects. The oracle dump runs over a
//! stand-in PyArrow, so these texts are this crate's only check against the real libraries.

use pietto_interop::interop::_common::{Kind, kind};
use pietto_interop::interop::_pandas;
use pietto_interop::interop::_polars::{_mapped, PolarsType};
use pietto_interop::pyarrow::{DataType, Field};

fn field(name: &str, data_type: DataType, nullable: bool) -> Field {
    Field {
        name: name.to_owned(),
        data_type,
        nullable,
    }
}

fn listed(fields: Vec<Field>, name: &str, nullable: bool) -> DataType {
    DataType::List(Box::new(field(name, DataType::Struct(fields), nullable)))
}

fn other(text: &str) -> DataType {
    DataType::Other(text.to_owned())
}

/// `kind_types(pa)` with the `KINDS` row of each: the types this crate does not model are
/// [`DataType::Other`], as the shell passes them.
#[test]
fn kinds() {
    let one = || field("i", DataType::Int64, true);
    let rows: Vec<(DataType, &str, Option<Kind>)> = vec![
        (DataType::Int16, "int16", Some(Kind::Int)),
        (other("int8"), "int8", None),
        (other("uint64"), "uint64", None),
        (other("float"), "float", None),
        (
            DataType::Decimal128(38, 2),
            "decimal128(38, 2)",
            Some(Kind::Decimal),
        ),
        (
            DataType::Decimal256(10, 2),
            "decimal256(10, 2)",
            Some(Kind::Decimal256),
        ),
        (other("date64[ms]"), "date64[ms]", None),
        (
            DataType::Timestamp("us".into(), Some("UTC".into())),
            "timestamp[us, tz=UTC]",
            Some(Kind::Instant),
        ),
        (
            DataType::Timestamp("us".into(), Some("Europe/Paris".into())),
            "timestamp[us, tz=Europe/Paris]",
            None,
        ),
        (
            DataType::Timestamp("ns".into(), None),
            "timestamp[ns]",
            None,
        ),
        (
            DataType::Duration("us".into()),
            "duration[us]",
            Some(Kind::Duration),
        ),
        (DataType::Duration("ns".into()), "duration[ns]", None),
        (DataType::Uuid, "extension<arrow.uuid>", Some(Kind::UUID)),
        (DataType::FixedSizeBinary(16), "fixed_size_binary[16]", None),
        (other("binary"), "binary", None),
        (
            listed(
                vec![
                    field("i", DataType::Int64, false),
                    field("b", DataType::Bool, true),
                    field("t", DataType::Utf8, true),
                ],
                "item",
                false,
            ),
            "list<item: struct<i: int64 not null, b: bool, t: string> not null>",
            Some(Kind::Nested),
        ),
        (
            listed(
                vec![
                    field("u", DataType::Uuid, true),
                    field("d", DataType::Decimal256(40, 2), true),
                ],
                "item",
                false,
            ),
            "list<item: struct<u: extension<arrow.uuid>, d: decimal256(40, 2)> not null>",
            Some(Kind::Nested),
        ),
        (
            listed(vec![one()], "item", true),
            "list<item: struct<i: int64>>",
            None,
        ),
        (
            listed(vec![one()], "element", false),
            "list<element: struct<i: int64> not null>",
            None,
        ),
        (
            other("large_list<item: struct<i: int64> not null>"),
            "large_list<item: struct<i: int64> not null>",
            None,
        ),
        (
            DataType::List(Box::new(field("item", DataType::Int64, false))),
            "list<item: int64 not null>",
            None,
        ),
        (
            listed(vec![], "item", false),
            "list<item: struct<> not null>",
            None,
        ),
        (
            listed(vec![field("f", other("float"), true)], "item", false),
            "list<item: struct<f: float> not null>",
            None,
        ),
        (
            listed(
                vec![field("x", listed(vec![one()], "item", false), true)],
                "item",
                false,
            ),
            "list<item: struct<x: list<item: struct<i: int64> not null>> not null>",
            None,
        ),
        (DataType::Struct(vec![one()]), "struct<i: int64>", None),
        (other("null"), "null", None),
    ];
    for (data_type, text, found) in rows {
        assert_eq!(data_type.to_string(), text);
        assert_eq!(kind(&data_type), found, "{text}");
    }
}

/// `nested_kinds`: a child of each other admitted kind.
fn nested_kinds() -> DataType {
    listed(
        vec![
            field("i", DataType::Int64, false),
            field("r", DataType::Float64, true),
            field("a", DataType::Decimal128(9, 2), true),
            field("s", DataType::Timestamp("us".into(), None), true),
            field("d", DataType::Date32, true),
            field("u", DataType::Uuid, true),
        ],
        "item",
        false,
    )
}

/// `RELIEF`: each field's Arrow type as to_pandas holds it, a UUID, nested too, as its 16
/// bytes.
#[test]
fn pandas_held() {
    assert_eq!(
        _pandas::_mapped(&DataType::Uuid).to_string(),
        "fixed_size_binary[16]"
    );
    assert_eq!(
        _pandas::_mapped(&DataType::Timestamp("us".into(), None)).to_string(),
        "timestamp[us]"
    );
    assert_eq!(
        _pandas::_mapped(&DataType::Decimal256(65, 30)).to_string(),
        "decimal256(65, 30)"
    );
    assert_eq!(
        _pandas::_mapped(&listed(
            vec![
                field("i", DataType::Int64, false),
                field("u", DataType::Uuid, true)
            ],
            "item",
            false
        ))
        .to_string(),
        "list<item: struct<i: int64 not null, u: fixed_size_binary[16]> not null>"
    );
    assert_eq!(
        _pandas::_mapped(&nested_kinds()).to_string(),
        "list<item: struct<i: int64 not null, r: double, a: decimal128(9, 2), s: timestamp[us], \
         d: date32[day], u: fixed_size_binary[16]> not null>"
    );
}

/// `POLARS_HELD`'s mappings, by structure (their texts are the shell's `str()` of the
/// Polars objects).
#[test]
fn polars_held() {
    assert_eq!(
        _mapped(&DataType::Timestamp("us".into(), None)),
        PolarsType::Datetime
    );
    assert_eq!(
        _mapped(&DataType::Duration("us".into())),
        PolarsType::Duration
    );
    assert_eq!(
        _mapped(&DataType::Timestamp("us".into(), Some("UTC".into()))),
        PolarsType::DatetimeUtc
    );
    assert_eq!(_mapped(&DataType::Uuid), PolarsType::Binary);
    assert_eq!(
        _mapped(&nested_kinds()),
        PolarsType::List(Box::new(PolarsType::Struct(vec![
            ("i".into(), PolarsType::Int64),
            ("r".into(), PolarsType::Float64),
            ("a".into(), PolarsType::Decimal(9, 2)),
            ("s".into(), PolarsType::Datetime),
            ("d".into(), PolarsType::Date),
            ("u".into(), PolarsType::Binary),
        ])))
    );
}
