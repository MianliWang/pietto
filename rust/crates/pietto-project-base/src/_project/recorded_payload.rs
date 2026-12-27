//! Test seam (`forge-records`, dev-dependencies only; no release build has it): the text in which
//! 0.2.3 wrote a compiled description, a `pietto.compiled-execution.v1` or `.v2` payload. The
//! fixtures that hold the oracle's descriptions keep it.

use std::sync::Arc;

use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value as Json};

use super::project_compiled_schema::{
    _read, _wire, Address, CompiledError, Description, Record, address_read, json_value,
};

fn refused(category: &str) -> CompiledError {
    CompiledError::new(category)
}

/// The recorded text of `description`, with the producer that the recording names.
///
/// # Errors
/// A value that JSON does not hold.
pub fn encode(description: &Description, producer: &str) -> Result<Vec<u8>, CompiledError> {
    let text = |s: &str| Json::Str(PyStr::from(s));
    let wire = |values: &[_]| {
        (values.iter().map(_wire))
            .collect::<Result<_, _>>()
            .map(Json::Array)
    };
    let address = |a: &Address| vec![text(&a.kind), Json::Int(a.position.into())];
    let mut members = Vec::with_capacity(description.members.len());
    for (name, records) in &description.members {
        let mut wired = Vec::with_capacity(records.len());
        for record in records {
            let mut parts = address(&record.address);
            parts.push(wire(&record.values)?);
            wired.push(Json::Array(parts));
        }
        members.push(Json::Array(vec![text(name), Json::Array(wired)]));
    }
    let parameterized = description.records().any(|r| r.address.kind == "parameter");
    let version = if parameterized { "v2" } else { "v1" };
    let document = [
        (
            "format",
            text(&format!("pietto.compiled-execution.{version}")),
        ),
        ("compatibility", wire(&description.compatibility)?),
        ("producer", text(producer)),
        ("query", Json::Array(address(&description.query))),
        ("members", Json::Array(members)),
    ];
    let document = Json::Object(
        (document.into_iter())
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    );
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: false,
        allow_nan: false,
        compact: true,
    };
    let dumped = pyvalue::json::dumps(&document, &options);
    (dumped.ok().as_ref().and_then(|text| text.as_str()))
        .map(|text| text.as_bytes().to_vec())
        .ok_or_else(|| refused("COMPILED_ENCODING"))
}

/// The description and the producer of a recorded payload.
///
/// # Errors
/// What is not such a payload.
pub fn decode(raw: &[u8]) -> Result<(Description, String), CompiledError> {
    let Json::Object(header) = json_value(raw)? else {
        return Err(refused("COMPILED_HEADER"));
    };
    let fields: Vec<&Json> = header.iter().map(|(_, value)| value).collect();
    let [
        _,
        Json::Array(compatibility),
        Json::Str(producer),
        Json::Array(query),
        Json::Array(members),
    ] = fields[..]
    else {
        return Err(refused("COMPILED_HEADER"));
    };
    let read = |values: &[Json]| values.iter().map(_read).collect::<Result<Vec<_>, _>>();
    let mut groups = Vec::with_capacity(members.len());
    for member in members {
        let Json::Array(member) = member else {
            return Err(refused("COMPILED_MEMBERS"));
        };
        let [Json::Str(name), Json::Array(items)] = member.as_slice() else {
            return Err(refused("COMPILED_MEMBERS"));
        };
        let mut records = Vec::with_capacity(items.len());
        for item in items {
            let Json::Array(parts) = item else {
                return Err(refused("COMPILED_RECORD"));
            };
            let [address @ .., Json::Array(values)] = parts.as_slice() else {
                return Err(refused("COMPILED_RECORD"));
            };
            records.push(Arc::new(Record {
                address: address_read(address)?,
                values: read(values)?,
            }));
        }
        groups.push((name.as_str().unwrap_or_default().to_owned(), records));
    }
    let description = Description {
        compatibility: read(compatibility)?,
        query: address_read(query)?,
        members: groups,
    };
    Ok((
        description,
        producer.as_str().unwrap_or_default().to_owned(),
    ))
}
